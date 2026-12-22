//! Footnote markers and popovers (#208) on GPUI, ported from the egui `footnotes_tests.rs`
//! (and the state machine's tests in the egui `shell/footnotes.rs`), each under its egui name:
//! John 1 of the BSB as its official USFM download marks it up, a raised letter where each
//! Footnote belongs, its popover after Word Info's dwell, pinned by a click, Enter or Space,
//! its Bible references previewed on hover and followed on a click, the View toggle per Tab.
//! Driven headlessly on the TestPlatform; Word Info's dwell runs on its clock.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::sync::Arc;

use gpui_kit::{AppContext as _, Bounds, Entity, Pixels, Point, TestAppContext, point, px};
use obs_engine::TabId;
use obs_model::{Direction, NoteKind, TextUnit, UnitId, UnitKind};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::footnotes::{
    FootnoteBody, FootnoteEvent as E, FootnoteHit, FootnotePhase as P, FootnoteState as S,
    Footnotes, TabFootnote, next,
};
use obs_ui_gpui::reading::ReadingPane;
use serde_json::json;
use support::Driver;
use support::pane::{self, Open};

// ---------------------------------------------------------------------------------------
// The state machine (the egui `shell/footnotes.rs` tests).

/// Marker `a` and `b` of one Resource, and `A`: `a`'s place in another Resource.
fn hit(name: char) -> FootnoteHit {
    let (resource, note) = match name {
        'a' => ("bsb", 1),
        'b' => ("bsb", 2),
        'A' => ("bsb-copy", 1),
        _ => unreachable!(),
    };
    FootnoteHit {
        resource: resource.into(),
        unit: 3,
        anchor: 10 * note as usize,
        note: UnitId::note(note),
        kind: NoteKind::Footnote,
        label: name.to_string(),
        rect: Bounds::default(),
    }
}

/// Every event, a pointer arriving at 2.0.
fn event(name: &str) -> E {
    let marker = |n: &str| hit(n.chars().last().unwrap());
    match name {
        "Enter a" | "Enter b" | "Enter A" => E::PointerEnter {
            marker: marker(name),
            at: 2.0,
        },
        "Leave a" | "Leave b" => E::PointerLeave(marker(name)),
        "DwellElapsed" => E::DwellElapsed,
        "Click a" | "Click b" | "Click A" => E::Click(marker(name)),
        "ClickAway" => E::ClickAway,
        "Esc" => E::Esc,
        "Close" => E::Close,
        "Gone a" | "Gone b" => E::MarkerGone(marker(name)),
        "TabClosed" => E::TabClosed,
        "ResourceChanged" => E::ResourceChanged,
        _ => unreachable!(),
    }
}

/// A state, written "Closed", "Dwelling a 1", "Open a", "Pinned b"…, followed by "/ a b" for
/// the markers dismissed: "Closed / a", "Open b / a".
fn want(text: &str) -> S {
    let (phase, dismissed) = text.split_once(" / ").unwrap_or((text, ""));
    let words: Vec<&str> = phase.split(' ').collect();
    let marker = || hit(words[1].chars().next().unwrap());
    let phase = match words[0] {
        "Closed" => P::Closed,
        "Dwelling" => P::Dwelling {
            marker: marker(),
            since: words[2].parse().unwrap(),
        },
        "Open" => P::Open { marker: marker() },
        "Pinned" => P::Pinned { marker: marker() },
        _ => unreachable!(),
    };
    let dismissed = dismissed
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(|w| hit(w.chars().next().unwrap()))
        .collect();
    S { phase, dismissed }
}

const EVENTS: [&str; 16] = [
    "Enter a",
    "Enter b",
    "Enter A",
    "Leave a",
    "Leave b",
    "DwellElapsed",
    "Click a",
    "Click b",
    "Click A",
    "ClickAway",
    "Esc",
    "Close",
    "Gone a",
    "Gone b",
    "TabClosed",
    "ResourceChanged",
];

/// Each state's next state for each event, in `EVENTS` order: every phase, a marker
/// dismissed with none shown, and a dismissed marker kept while another one's shows.
const TABLE: [(&str, [&str; 16]); 6] = [
    (
        "Closed",
        [
            "Dwelling a 2",
            "Dwelling b 2",
            "Dwelling A 2",
            "Closed",
            "Closed",
            "Closed",
            "Pinned a",
            "Pinned b",
            "Pinned A",
            "Closed",
            "Closed",
            "Closed",
            "Closed",
            "Closed",
            "Closed",
            "Closed",
        ],
    ),
    (
        "Dwelling a 1",
        [
            "Dwelling a 1",
            "Dwelling b 2",
            "Dwelling A 2",
            "Closed",
            "Dwelling a 1",
            "Open a",
            "Pinned a",
            "Pinned b",
            "Pinned A",
            "Closed / a",
            "Closed / a",
            "Closed / a",
            "Closed",
            "Dwelling a 1",
            "Closed",
            "Closed",
        ],
    ),
    (
        "Open a",
        [
            "Open a",
            "Dwelling b 2",
            "Dwelling A 2",
            "Closed",
            "Open a",
            "Open a",
            "Pinned a",
            "Pinned b",
            "Pinned A",
            "Closed / a",
            "Closed / a",
            "Closed / a",
            "Closed",
            "Open a",
            "Closed",
            "Closed",
        ],
    ),
    (
        "Pinned a",
        [
            "Pinned a",
            "Pinned a",
            "Pinned a",
            "Pinned a",
            "Pinned a",
            "Pinned a",
            "Closed / a",
            "Pinned b",
            "Pinned A",
            "Closed / a",
            "Closed / a",
            "Closed / a",
            "Closed",
            "Pinned a",
            "Closed",
            "Closed",
        ],
    ),
    (
        "Closed / a",
        [
            "Closed / a",
            "Dwelling b 2 / a",
            "Dwelling A 2 / a",
            "Closed",
            "Closed / a",
            "Closed / a",
            "Pinned a",
            "Pinned b / a",
            "Pinned A / a",
            "Closed / a",
            "Closed / a",
            "Closed / a",
            "Closed",
            "Closed / a",
            "Closed",
            "Closed",
        ],
    ),
    (
        "Open b / a",
        [
            "Closed / a",
            "Open b / a",
            "Dwelling A 2 / a",
            "Open b",
            "Closed / a",
            "Open b / a",
            "Pinned a",
            "Pinned b / a",
            "Pinned A / a",
            "Closed / a b",
            "Closed / a b",
            "Closed / a b",
            "Open b",
            "Closed / a",
            "Closed",
            "Closed",
        ],
    ),
];

#[test]
fn next_covers_every_phase_and_event() {
    for (state, row) in TABLE {
        for (name, expected) in EVENTS.iter().zip(row) {
            assert_eq!(
                next(want(state), event(name)),
                want(expected),
                "{state} + {name}"
            );
        }
    }
}

/// Run `events` from `state`.
fn run_events(state: S, events: impl IntoIterator<Item = E>) -> S {
    events.into_iter().fold(state, next)
}

fn rest_on(marker: char, frames: usize) -> Vec<E> {
    (0..frames)
        .flat_map(|i| {
            [
                E::PointerEnter {
                    marker: hit(marker),
                    at: 10.0 + i as f64,
                },
                E::DwellElapsed,
            ]
        })
        .collect()
}

/// Review repro: a second click on the marker closes its popover, and the pointer left
/// resting on the marker does not bring it back after the dwell; a further click does.
#[test]
fn a_second_click_keeps_the_popover_closed_past_the_dwell() {
    let mut events = vec![E::Click(hit('a')), E::Click(hit('a'))];
    events.extend(rest_on('a', 30));
    let phase = run_events(S::default(), events);
    assert_eq!(phase, want("Closed / a"));
    assert_eq!(next(phase, E::Click(hit('a'))), want("Pinned a"));
}

/// Esc on a hover popover (or a pinned one) keeps it closed while the pointer or focus
/// rests on the marker; once they leave, the marker dwells again.
#[test]
fn esc_keeps_the_popover_closed_until_the_marker_is_left() {
    for opened in [E::DwellElapsed, E::Click(hit('a'))] {
        let mut events = rest_on('a', 1);
        events.extend([opened, E::Esc]);
        events.extend(rest_on('a', 30));
        let phase = run_events(S::default(), events);
        assert_eq!(phase, want("Closed / a"));
        let phase = run_events(
            phase,
            [
                E::PointerLeave(hit('a')),
                E::PointerEnter {
                    marker: hit('a'),
                    at: 50.0,
                },
            ],
        );
        assert_eq!(phase, want("Dwelling a 50"));
    }
}

/// Review repro: a marker dismissed while it keeps the keyboard focus stays dismissed after
/// the pointer has shown another marker's popover and left it for the text (the focused
/// marker is where the pane rests again); it dwells again only once the focus leaves it too.
#[test]
fn a_dismissed_marker_stays_dismissed_while_focused_after_hovering_another() {
    let mut events = rest_on('a', 1);
    events.extend([E::DwellElapsed, E::Esc]);
    // The pointer onto `b`, whose popover shows: `a` keeps the focus.
    events.extend(rest_on('b', 3));
    let state = run_events(S::default(), events);
    assert_eq!(state, want("Open b / a"));
    // The pointer leaves `b` for the text; the focused `a` is where the pane rests.
    let mut events = vec![E::PointerLeave(hit('b'))];
    events.extend(rest_on('a', 30));
    let state = run_events(state, events);
    assert_eq!(state, want("Closed / a"), "no dwell brings it back");
    let state = run_events(state, [E::PointerLeave(hit('a')), event("Enter a")]);
    assert_eq!(state, want("Dwelling a 2"));
}

/// Pinning in one Tab closes another Tab's popover, and a pinned popover keeps a marker in
/// another Tab from opening one on hover; once its Tab closes, that marker dwells.
#[test]
fn a_pinned_popover_is_the_only_one_until_its_tab_closes() {
    let (one, two) = (TabId(1), TabId(2));
    let mut f = Footnotes::default();
    f.send(two, event("Enter b"));
    f.send(two, E::DwellElapsed);
    f.send(one, E::Click(hit('a')));
    assert_eq!(f.tabs[&one].state, want("Pinned a"));
    assert_eq!(f.tabs[&two].state.phase, P::Closed, "replaced by the pin");
    f.send(two, event("Enter b"));
    assert_eq!(f.tabs[&two].state.phase, P::Closed, "no hover beside a pin");
    f.tab_closed(one);
    assert!(!f.tabs.contains_key(&one), "gone with its Tab");
    f.send(two, event("Enter b"));
    assert_eq!(f.tabs[&two].state, want("Dwelling b 2"));
    f.send(two, E::Click(hit('A')));
    f.retain_tabs(&[one], &[one]);
    assert!(f.tabs.is_empty(), "gone when the Tabs are rebuilt");
}

/// Two panes' Tabs, step by step: a marker focused in the first (`a`) pinned with Space and
/// dismissed with Esc, while the pointer goes over the second's text and markers (`b`), its
/// popover shows, is clicked, dismissed. Each step: the Tab, the event, then the first Tab's
/// state and the second's.
const PANES: [(u64, &str, &str, &str); 16] = [
    (1, "Enter a", "Dwelling a 2", "Closed"),
    (1, "Click a", "Pinned a", "Closed"),
    // A pin leaves no hover beside it, in any pane.
    (2, "Enter b", "Pinned a", "Closed"),
    (2, "ClickAway", "Pinned a", "Closed"),
    (1, "Esc", "Closed / a", "Closed"),
    (2, "Enter b", "Closed / a", "Dwelling b 2"),
    (2, "DwellElapsed", "Closed / a", "Open b"),
    // The first pane rests on its focused marker: it stays dismissed.
    (1, "Enter a", "Closed / a", "Open b"),
    (2, "Leave b", "Closed / a", "Closed"),
    (1, "Enter a", "Closed / a", "Closed"),
    (1, "DwellElapsed", "Closed / a", "Closed"),
    // Pinning in the second pane keeps the first's dismissal.
    (2, "Click b", "Closed / a", "Pinned b"),
    (2, "Esc", "Closed / a", "Closed / b"),
    // Focus and pointer off `a`: it dwells again.
    (1, "Leave a", "Closed", "Closed / b"),
    (1, "Enter a", "Dwelling a 2", "Closed / b"),
    (2, "Leave b", "Dwelling a 2", "Closed"),
];

#[test]
fn markers_in_two_panes_keep_their_dismissals() {
    let mut f = Footnotes::default();
    let state = |f: &Footnotes, t| f.tabs.get(&TabId(t)).map(|f| f.state.clone());
    for (i, (tab, name, one, two)) in PANES.into_iter().enumerate() {
        f.send(TabId(tab), event(name));
        let got = (state(&f, 1), state(&f, 2));
        let want = (want(one), want(two));
        assert_eq!(
            (got.0.unwrap_or_default(), got.1.unwrap_or_default()),
            want,
            "step {i}: Tab {tab} + {name}"
        );
    }
}

/// A note built for a marker serves only that marker of that Resource: the same note id
/// under the same marker in another Resource is built again.
#[test]
fn a_popover_body_belongs_to_its_markers_resource() {
    let unit = TextUnit {
        id: UnitId::note(1),
        kind: UnitKind::Note,
        title: None,
        text: "Or comprehended".into(),
        spans: Vec::new(),
    };
    let body = Arc::new(FootnoteBody {
        unit,
        links: Vec::new(),
        header: "Footnote a".into(),
        direction: Direction::Ltr,
    });
    let mut f = TabFootnote::with_state(want("Open a"));
    f.set_body(hit('a'), body);
    assert!(f.body().is_some());
    f.state = next(std::mem::take(&mut f.state), E::Click(hit('a')));
    assert!(f.body().is_some(), "the hover's note serves its pin");
    f.state = next(std::mem::take(&mut f.state), E::Click(hit('A')));
    assert!(f.body().is_none(), "not another Resource's marker");
    f.state = next(std::mem::take(&mut f.state), E::ResourceChanged);
    assert!(f.body().is_none());
}

// ---------------------------------------------------------------------------------------
// Through the Shell (the egui `footnotes_tests.rs`).

/// A library of `resources` alone, the first one's pane at `at` (the egui tests' `library`).
fn library(
    cx: &mut TestAppContext,
    name: &str,
    resources: &[obs_model::Resource],
    at: &str,
) -> Open {
    let window = (
        obs_ui_gpui::tokens::WINDOW_WIDTH,
        obs_ui_gpui::tokens::WINDOW_HEIGHT,
    );
    library_in(cx, name, resources, at, window)
}

/// [`library`] in a window `window` (width, height) points in size.
fn library_in(
    cx: &mut TestAppContext,
    name: &str,
    resources: &[obs_model::Resource],
    at: &str,
    window: (f32, f32),
) -> Open {
    let (mut session, lab) = support::session(&format!("footnotes-{name}"));
    support::only(&mut session, &lab, resources);
    session.appearance.reduce_motion = true;
    let id = resources[0].manifest.resource_id.clone();
    pane::open_session_in(cx, session, lab, &id, at, window)
}

/// A library of the BSB excerpt alone (Isaiah 40:1-3, John 1:1-23), its pane at `at`.
fn bsb(cx: &mut TestAppContext, name: &str, at: &str) -> Open {
    library(cx, name, &[obs_engine::testing::bibles::bsb_john_1()], at)
}

/// Open Resource `id` in a pane beside Tab `beside`, at `at`: its Tab and pane.
fn split(
    cx: &mut TestAppContext,
    o: &Open,
    beside: TabId,
    id: &str,
    at: &str,
) -> (TabId, Entity<ReadingPane>) {
    let other = o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.focus(beside);
        cx.notify();
        let out = s.run("resource.open", &json!({ "id": id, "split": true }));
        TabId(out.unwrap()["tab"].as_u64().unwrap())
    });
    pane::frames(cx, o.handle, 3);
    pane::run(cx, o, "tab.go", json!({ "tab": other.0, "text": at }));
    let p = o.shell.read_with(cx, |s, _| s.pane(other).unwrap().clone());
    settle_pane(cx, o, &p);
    (other, p)
}

fn settle_pane(cx: &mut TestAppContext, o: &Open, p: &Entity<ReadingPane>) {
    for _ in 0..400 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        if !p.read_with(cx, |p, _| p.view().has_pending() || p.view().is_gliding()) {
            pane::frames(cx, o.handle, 1);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the pane never settled");
}

fn markers(cx: &mut TestAppContext, p: &Entity<ReadingPane>) -> Vec<FootnoteHit> {
    p.read_with(cx, |p, _| p.footnote_markers().to_vec())
}

/// The marker of the Footnote whose text starts with `text`, and its centre in the window.
fn marker(
    cx: &mut TestAppContext,
    p: &Entity<ReadingPane>,
    text: &str,
) -> (FootnoteHit, Point<Pixels>) {
    let m = p.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        p.footnote_markers()
            .iter()
            .find(|m| {
                doc.footnote(&m.note)
                    .is_some_and(|n| n.text.starts_with(text))
            })
            .cloned()
            .unwrap_or_else(|| panic!("no marker for {text:?} in view"))
    });
    let at = m.rect.center();
    (m, at)
}

/// The Footnote popover drawn, as a test looks at it.
struct Shown {
    tab: TabId,
    hit: FootnoteHit,
    pinned: bool,
    bounds: Option<Bounds<Pixels>>,
    body: Option<Arc<FootnoteBody>>,
}

fn popover(cx: &mut TestAppContext, o: &Open) -> Option<Shown> {
    o.shell.read_with(cx, |s, _| {
        let (tab, f) = s.footnotes().shown()?;
        Some(Shown {
            tab,
            hit: f.state.phase.marker()?.clone(),
            pinned: f.state.phase.pinned(),
            bounds: f.bounds,
            body: f.body().cloned(),
        })
    })
}

/// The marker whose popover shows or waits for its dwell.
fn pending(cx: &mut TestAppContext, o: &Open) -> Option<(TabId, FootnoteHit)> {
    o.shell.read_with(cx, |s, _| {
        s.footnotes().pending().map(|(t, m)| (t, m.clone()))
    })
}

fn shown_text(cx: &mut TestAppContext, o: &Open) -> Option<String> {
    popover(cx, o)
        .and_then(|p| p.body)
        .map(|b| b.unit.text.clone())
}

/// Word Info's dwell passes on the TestPlatform's clock; then the frames that show it.
fn dwell(cx: &mut TestAppContext, o: &Open) {
    cx.executor()
        .advance_clock(obs_ui_gpui::word_info::HOVER_DWELL + std::time::Duration::from_millis(20));
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
}

/// Frames until the shown popover's note is laid out by the workers (its links drawn).
fn laid_out(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..300 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        let drawn = cx
            .update_window(o.handle, |_, window, _| {
                window.elements().iter().any(|e| {
                    e.path()
                        .iter()
                        .any(|id| format!("{id:?}").contains("footnote-text"))
                })
            })
            .unwrap();
        if drawn {
            pane::frames(cx, o.handle, 1);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the note was never laid out");
}

/// The element labelled `label` in the last frame, if any, with whether it has the keyboard.
fn element(cx: &mut TestAppContext, o: &Open, label: &str) -> Option<(Bounds<Pixels>, bool)> {
    cx.update_window(o.handle, |_, window, _| {
        window
            .elements()
            .into_iter()
            .find(|e| e.label() == Some(label))
            .map(|e| (e.bounds(), e.focused() == Some(true)))
    })
    .unwrap()
}

/// Whether the keyboard is on marker `m` of pane `p`.
fn marker_focused(
    cx: &mut TestAppContext,
    o: &Open,
    p: &Entity<ReadingPane>,
    m: &FootnoteHit,
) -> bool {
    let focus = p.read_with(cx, |p, _| p.marker_focus(m));
    cx.update_window(o.handle, |_, window, _| {
        focus.is_some_and(|f| f.is_focused(window))
    })
    .unwrap()
}

/// Click the pane's text, then press Tab until the keyboard is on the marker of the Footnote
/// starting with `text` (the egui tests' `focus_marker`).
fn focus_marker(
    cx: &mut TestAppContext,
    o: &Open,
    p: &Entity<ReadingPane>,
    text: &str,
) -> FootnoteHit {
    let (m, at) = marker(cx, p, text);
    pane::click(cx, o, point(at.x - px(40.0), at.y + px(4.0)));
    for _ in 0..40 {
        if marker_focused(cx, o, p, &m) {
            return m;
        }
        pane::press(cx, o, "tab");
    }
    panic!("Tab never reached the marker for {text:?}");
}

/// Whether a Tab goes (or is opening to go) to `verse`.
fn went_to(cx: &mut TestAppContext, o: &Open, verse: Verse) -> bool {
    o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs()).any(|t| t.history.current() == Some(verse))
            || (s.footnotes().pending_navigation.values()).any(|v| *v == verse)
    })
}

/// The scroll position of pane `p`'s text.
fn scrolled(cx: &mut TestAppContext, p: &Entity<ReadingPane>) -> f64 {
    p.update(cx, |p, _| p.view_mut().position().0)
}

/// Acceptance: BSB John 1 shows its Footnote markers, lettered from the chapter's first;
/// hovering one shows its text after Word Info's dwell. (The egui test also checks the
/// letters' colour among the frame's meshes; the GPUI pane paints every role's glyphs in its
/// Page tone colour, as `tests/gpui/reading.rs` checks.)
#[gpui_kit::test]
fn bsb_john_1_shows_footnote_markers_and_hovering_one_shows_its_text_after_the_dwell(
    cx: &mut TestAppContext,
) {
    let o = bsb(cx, "hover", "Jn 1:1");
    let labels: Vec<String> = o.pane.read_with(cx, |p, _| {
        let view = p.view();
        view.footnote_markers(900.0)
            .into_iter()
            .map(|m| m.label)
            .collect()
    });
    assert_eq!(
        labels[..5],
        ["a", "b", "c", "d", "e"],
        "1:5, 1:14 (two), 1:18 (two)"
    );
    let (m, at) = marker(cx, &o.pane, "Or comprehended");
    assert_eq!(m.label, "a");
    pane::pointer_move(cx, &o, at);
    pane::frames(cx, o.handle, 2);
    assert!(shown_text(cx, &o).is_none(), "not before the dwell");
    dwell(cx, &o);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Or comprehended"));
    laid_out(cx, &o);
    assert!(
        element(cx, &o, "Footnote a · John 1:5").is_some(),
        "{:?}",
        pane::labels(cx, &o)
    );
    // The note is Resource text: our pipeline lays it out and paints it.
    assert!(
        obs_ui_gpui::reading::observed::snippets()
            .iter()
            .any(|t| t.contains("Or comprehended")),
        "{:?}",
        obs_ui_gpui::reading::observed::snippets()
    );
    // Off the marker (and the popover), it goes.
    pane::pointer_move(cx, &o, point(at.x, at.y + px(300.0)));
    pane::frames(cx, o.handle, 2);
    assert!(shown_text(cx, &o).is_none());
    pane::close(cx, o);
}

/// The pointer moving from blank text onto a marker in untagged text (the BSB has no Tagged
/// word to hover) redraws the pane, so the popover's dwell starts: GPUI draws no frame for a
/// hit-test change on its own. Raw moves, drawing only the frames GPUI schedules (the harness's
/// `pointer_move` forces one).
#[gpui_kit::test]
fn moving_onto_a_marker_in_untagged_text_starts_its_dwell(cx: &mut TestAppContext) {
    let o = bsb(cx, "raw-move", "Jn 1:1");
    let (m, at) = marker(cx, &o.pane, "Or comprehended");
    assert_eq!(m.label, "a");
    let blank = point(at.x, at.y + px(300.0));
    pane::dispatch_move(cx, &o, blank);
    assert!(pending(cx, &o).is_none());
    let notified = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = notified.clone();
    let _watch = cx.update(|cx| cx.observe(&o.pane, move |_, _| count.set(count.get() + 1)));
    pane::dispatch_move(cx, &o, at);
    assert!(notified.get() >= 1, "onto marker a, the pane notifies");
    let state = o.shell.read_with(cx, |s, _| {
        s.footnotes()
            .tabs
            .get(&o.tab)
            .map(|f| f.state.phase.clone())
    });
    assert!(
        matches!(&state, Some(P::Dwelling { marker, .. }) if marker.label == "a"),
        "{state:?}"
    );
    // A pointer at rest gets the popover when the dwell's timer wakes the Shell.
    cx.executor()
        .advance_clock(obs_ui_gpui::word_info::HOVER_DWELL + std::time::Duration::from_millis(20));
    pane::scheduled_frames(cx, &o);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Or comprehended"));
    // Off it again, the pane notifies, and the popover goes.
    let before = notified.get();
    pane::dispatch_move(cx, &o, blank);
    assert!(notified.get() > before, "off marker a, the pane notifies");
    assert!(pending(cx, &o).is_none());
    pane::close(cx, o);
}

/// Acceptance: a Bible reference in a Footnote is a link; hovering it previews the Passage,
/// clicking it goes there.
#[gpui_kit::test]
fn a_reference_in_a_footnote_previews_its_passage(cx: &mut TestAppContext) {
    let o = bsb(cx, "reference", "Jn 1:19");
    let (_, at) = marker(cx, &o.pane, "Isaiah 40:3");
    pane::pointer_move(cx, &o, at);
    dwell(cx, &o);
    assert_eq!(
        shown_text(cx, &o).as_deref(),
        Some("Isaiah 40:3 (see also LXX)")
    );
    let body = popover(cx, &o).unwrap().body.unwrap();
    assert_eq!(body.links.len(), 1);
    laid_out(cx, &o);
    let preview = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.reference_preview().map(|p| p.parts[0].label.clone())
        })
    };
    assert_eq!(preview(cx), None, "no preview before hovering the link");
    // Into the popover and onto its link: the popover stays and the Passage previews.
    let (link, _) = element(cx, &o, "Isaiah 40:3").expect("the link");
    for p in [at, point(at.x, link.center().y), link.center()] {
        pane::pointer_move(cx, &o, p);
        pane::frames(cx, o.handle, 2);
    }
    assert!(
        popover(cx, &o).is_some(),
        "the pointer may rest on the popover"
    );
    assert_eq!(preview(cx).as_deref(), Some("Isa 40:3"));
    pane::click(cx, &o, link.center());
    pane::frames(cx, o.handle, 4);
    assert!(popover(cx, &o).is_none(), "following the link closes it");
    assert!(
        went_to(cx, &o, Verse::new(Book::Isaiah, 40, 3)),
        "a Tab goes to Isaiah 40:3"
    );
    pane::close(cx, o);
}

/// A Footnote link's preview is read as a reference in the text is (the #494 review's P2 1):
/// on a worker (`PassagePreviews`, egui's `preview_body` reading through its `previews` queue),
/// never on the UI thread, and drawn as egui's: the ★ Bible on a row of its own above the text,
/// not "text (BSB)".
#[gpui_kit::test]
fn a_footnote_link_s_preview_is_read_on_a_worker_under_its_star_bible_row(cx: &mut TestAppContext) {
    let o = bsb(cx, "link-worker", "Jn 1:19");
    let (_, at) = marker(cx, &o.pane, "Isaiah 40:3");
    pane::pointer_move(cx, &o, at);
    dwell(cx, &o);
    laid_out(cx, &o);
    let reads =
        |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.passage_previews().reads());
    assert_eq!(reads(cx), 0);
    let (link, _) = element(cx, &o, "Isaiah 40:3").expect("the link");
    for p in [at, point(at.x, link.center().y), link.center()] {
        pane::pointer_move(cx, &o, p);
    }
    let isaiah = "A voice of one calling";
    let drawn = || {
        obs_ui_gpui::reading::observed::snippets()
            .into_iter()
            .filter(|t| t.contains(isaiah))
            .collect::<Vec<_>>()
    };
    for _ in 0..300 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        if !drawn().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(previewing(cx, &o).as_deref(), Some("Isa 40:3"));
    assert_eq!(reads(cx), 1, "the link's Passage is read on a worker");
    let text = drawn();
    assert_eq!(text.len(), 1, "{text:?}");
    assert!(!text[0].contains("(BSB)"), "{:?}", text[0]);
    assert_eq!(
        pane::preview_star_rows(cx, o.handle),
        ["[star-filled]", "BSB"]
    );
    pane::close(cx, o);
}

/// Clicking a marker pins its popover: it stays when the pointer leaves, until Esc, its ×, a
/// click elsewhere or another click on the marker.
#[gpui_kit::test]
fn clicking_a_marker_pins_its_popover_until_esc_or_another_click(cx: &mut TestAppContext) {
    let o = bsb(cx, "pin", "Jn 1:1");
    let (_, at) = marker(cx, &o.pane, "Or comprehended");
    pane::click(cx, &o, at);
    assert!(
        popover(cx, &o).is_some_and(|p| p.pinned),
        "shown at once, pinned"
    );
    pane::pointer_move(cx, &o, point(at.x + px(200.0), at.y + px(300.0)));
    pane::frames(cx, o.handle, 4);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Or comprehended"));
    // It follows its marker as the text scrolls.
    let before = popover(cx, &o).unwrap().hit.rect;
    o.pane.update(cx, |p, cx| {
        p.view_mut().scroll_by(20.0);
        cx.notify();
    });
    pane::frames(cx, o.handle, 2);
    let after = popover(cx, &o).unwrap().hit.rect;
    assert!(
        (f32::from(after.top()) - (f32::from(before.top()) - 20.0)).abs() < 0.5,
        "{before:?} {after:?}"
    );
    let (_, at) = marker(cx, &o.pane, "Or comprehended");
    pane::press(cx, &o, "escape");
    dwell(cx, &o);
    assert!(popover(cx, &o).is_none(), "Esc closes it, past the dwell");
    pane::click(cx, &o, at);
    assert!(popover(cx, &o).is_some());
    pane::click(cx, &o, at);
    assert!(
        popover(cx, &o).is_none(),
        "a second click on the marker closes it"
    );
    dwell(cx, &o);
    assert!(
        pending(cx, &o).is_none(),
        "it stays closed past the dwell with the pointer still on the marker"
    );
    pane::click(cx, &o, at);
    assert!(
        popover(cx, &o).is_some_and(|p| p.pinned),
        "a further click pins it again"
    );
    pane::click(cx, &o, at);
    pane::click(cx, &o, at);
    laid_out(cx, &o);
    pane::click_label(cx, &o, obs_ui_gpui::footnotes::CLOSE);
    assert!(popover(cx, &o).is_none(), "Close closes it");
    pane::close(cx, o);
}

/// The markers are reachable from the keyboard: Tab focuses one (its popover follows after
/// the dwell), Enter pins it and moves focus to its first link, Esc closes it and gives the
/// marker its focus back. Each marker and link has an accessible name.
#[gpui_kit::test]
fn the_keyboard_reaches_markers_and_the_popovers_links(cx: &mut TestAppContext) {
    let o = bsb(cx, "keys", "Jn 1:19");
    let m = focus_marker(cx, &o, &o.pane.clone(), "Isaiah 40:3");
    dwell(cx, &o);
    assert_eq!(
        shown_text(cx, &o).as_deref(),
        Some("Isaiah 40:3 (see also LXX)")
    );
    assert!(element(cx, &o, "Footnote f").is_some_and(|(_, focused)| focused));
    pane::press(cx, &o, "enter");
    laid_out(cx, &o);
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    assert!(
        !marker_focused(cx, &o, &o.pane.clone(), &m),
        "focus moved into the popover"
    );
    assert!(
        element(cx, &o, "Isaiah 40:3").is_some_and(|(_, focused)| focused),
        "the link has the keyboard"
    );
    let preview = o.shell.read_with(cx, |s, _| {
        s.reference_preview().map(|p| p.parts[0].label.clone())
    });
    assert_eq!(
        preview.as_deref(),
        Some("Isa 40:3"),
        "the focused link previews"
    );
    assert!(element(cx, &o, obs_ui_gpui::footnotes::CLOSE).is_some());
    pane::press(cx, &o, "escape");
    assert!(popover(cx, &o).is_none());
    assert!(
        marker_focused(cx, &o, &o.pane.clone(), &m),
        "focus is back on the marker"
    );
    // The focused marker does not bring it back after the dwell.
    dwell(cx, &o);
    assert!(
        popover(cx, &o).is_none(),
        "Esc keeps it closed past the dwell"
    );
    assert!(
        marker_focused(cx, &o, &o.pane.clone(), &m),
        "the marker keeps its focus"
    );
    // Enter on the marker opens it again.
    pane::press(cx, &o, "enter");
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    pane::close(cx, o);
}

/// Note display must not swallow Bible scroll keys from a focused Footnote marker.
#[gpui_kit::test]
fn a_focused_footnote_marker_still_allows_reading_scroll(cx: &mut TestAppContext) {
    for mode in ["icons", "hidden"] {
        let o = bsb(cx, &format!("marker-scroll-{mode}"), "Jn 1:19");
        pane::run(
            cx,
            &o,
            "view.reduce_motion",
            serde_json::json!({"on": true}),
        );
        pane::run(
            cx,
            &o,
            "view.note_display",
            serde_json::json!({"tab": o.tab.0, "value": mode}),
        );
        let reading = o.pane.clone();
        let marker = focus_marker(cx, &o, &reading, "Isaiah 40:3");
        assert!(marker_focused(cx, &o, &reading, &marker));
        let before = scrolled(cx, &reading);
        pane::press(cx, &o, "down");
        assert!(
            scrolled(cx, &reading) > before,
            "Down from a focused Footnote marker must scroll its Bible in {mode} mode"
        );
        pane::close(cx, o);
    }
}

/// 2 Kings 12:4-5 of the WEB from its USFM download: 12:4 has a cross-reference note
/// (`\x + \xo 12:4 \xt Exodus 30:12\x*`), imported as a note and its zero-width
/// Cross-reference.
fn web_2_kings_12() -> obs_model::Resource {
    let mut import = obs_formats::UsfmImport::new(obs_formats::UsfmOptions {
        resource_id: "web".into(),
        title: "World English Bible (test)".into(),
        abbreviation: "WEB".into(),
        language: "en".into(),
        source_file: "eng-web_usfm.zip".into(),
        tool_version: "test".into(),
        ..Default::default()
    });
    import
        .add_book(
            "2KI.usfm",
            include_str!("../../../formats/tests/assets/usfm/web/2KI.usfm").into(),
        )
        .unwrap();
    import.finish().unwrap().0
}

/// The open popover's links: each one's text in `text` and its Standard targets.
fn popover_links(cx: &mut TestAppContext, o: &Open, text: &str) -> Vec<(String, Vec<String>)> {
    let body = popover(cx, o).unwrap().body.unwrap();
    body.links
        .iter()
        .map(|(r, targets)| {
            (
                text[r.clone()].to_string(),
                targets
                    .iter()
                    .map(|l| {
                        obs_scripture::format_passage_list(
                            l,
                            &obs_scripture::Standard,
                            obs_scripture::RefStyle::Short,
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

/// What the reference preview shows first: its first part's label.
fn previewing(cx: &mut TestAppContext, o: &Open) -> Option<String> {
    o.shell.read_with(cx, |s, _| {
        s.reference_preview()
            .and_then(|p| p.parts.first())
            .map(|p| p.label.clone())
    })
}

/// A cross-reference note is one `↗` marker that works like a Footnote's: its popover
/// (header "Cross-reference note · 2 Kgs 12:4") shows after the dwell with its `\xt` target
/// as a link, a click pins it, and the keyboard reaches it by its accessible name.
#[gpui_kit::test]
fn a_cross_reference_note_is_a_marker_with_its_own_popover(cx: &mut TestAppContext) {
    let o = library(cx, "xref-note", &[web_2_kings_12()], "2 Kings 12:4");
    let (m, at) = marker(cx, &o.pane, "Exodus 30:12");
    assert_eq!(m.kind, NoteKind::CrossReference);
    assert_eq!(
        m.label, "↗",
        "one marker for the note and its Cross-reference"
    );
    let reference = o.pane.read_with(cx, |p, _| {
        let [ox, oy] = p.view().text_origin;
        p.view()
            .reference_at(f32::from(at.x) - ox, f32::from(at.y) - oy)
    });
    assert_eq!(
        reference, None,
        "the ↗ is not a second, reference-only marker"
    );
    // Hover: the popover after the dwell, with the note's reference as a link.
    pane::pointer_move(cx, &o, at);
    pane::frames(cx, o.handle, 2);
    assert!(shown_text(cx, &o).is_none(), "not before the dwell");
    dwell(cx, &o);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Exodus 30:12"));
    laid_out(cx, &o);
    assert!(
        element(cx, &o, "Cross-reference note · 2 Kgs 12:4").is_some(),
        "{:?}",
        pane::labels(cx, &o)
    );
    assert_eq!(
        popover_links(cx, &o, "Exodus 30:12"),
        [("Exodus 30:12".to_string(), vec!["Exod 30:12".to_string()])]
    );
    // Click: pinned, it stays when the pointer leaves; Esc closes it.
    pane::click(cx, &o, at);
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    pane::pointer_move(cx, &o, point(at.x + px(200.0), at.y + px(300.0)));
    pane::frames(cx, o.handle, 4);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Exodus 30:12"));
    pane::press(cx, &o, "escape");
    assert!(popover(cx, &o).is_none());
    // Keyboard: Tab reaches it by its name, Enter pins it and moves focus to its link.
    let focused = focus_marker(cx, &o, &o.pane.clone(), "Exodus 30:12");
    assert!(element(cx, &o, "Cross-reference note").is_some_and(|(_, f)| f));
    pane::press(cx, &o, "enter");
    laid_out(cx, &o);
    assert!(popover(cx, &o).is_some_and(|p| p.pinned && p.hit.note == m.note));
    assert!(!marker_focused(cx, &o, &o.pane.clone(), &focused));
    assert!(
        element(cx, &o, "Exodus 30:12").is_some_and(|(_, f)| f),
        "focus moved to the note's link"
    );
    pane::close(cx, o);
}

/// The note's text fits inside the popover's padding, its page-coloured box reaching past it
/// (the egui popover lays the text out at its width inside the frame's margin and paints the
/// page `XS` beyond it): nothing of the text runs past the box's edge.
#[gpui_kit::test]
fn a_footnotes_text_stays_inside_its_box(cx: &mut TestAppContext) {
    let o = bsb(cx, "note-box", "Jn 1:1");
    let (_, at) = marker(cx, &o.pane, "Or comprehended");
    pane::click(cx, &o, at);
    laid_out(cx, &o);
    let (text, _) = element(cx, &o, "Or comprehended").expect("the note's text");
    let frame = popover(cx, &o).and_then(|p| p.bounds).expect("drawn");
    let space = obs_ui_gpui::tokens::space::M;
    assert!(
        f32::from(text.right()) <= f32::from(frame.right()) - space + 0.5,
        "{text:?} in {frame:?}"
    );
    assert!(
        f32::from(text.left()) >= f32::from(frame.left()) + space - 0.5,
        "{text:?} in {frame:?}"
    );
    pane::close(cx, o);
}

/// Esc while a marker only waits for its dwell dismisses it too (the egui Shell sends Esc to
/// any phase with a marker): no popover opens once the dwell is over.
#[gpui_kit::test]
fn esc_before_the_dwell_keeps_the_popover_closed(cx: &mut TestAppContext) {
    let o = bsb(cx, "esc-dwelling", "Jn 1:1");
    let (_, at) = marker(cx, &o.pane, "Or comprehended");
    pane::pointer_move(cx, &o, at);
    pane::frames(cx, o.handle, 2);
    assert!(pending(cx, &o).is_some(), "dwelling");
    assert!(popover(cx, &o).is_none());
    pane::press(cx, &o, "escape");
    dwell(cx, &o);
    assert!(
        popover(cx, &o).is_none(),
        "Esc keeps it closed past the dwell"
    );
    pane::close(cx, o);
}

/// Esc also closes a popover shown on hover, and it stays closed while the pointer rests on
/// the marker; it shows again once the pointer has left and come back.
#[gpui_kit::test]
fn esc_closes_a_hover_popover_until_the_pointer_leaves_its_marker(cx: &mut TestAppContext) {
    let o = bsb(cx, "esc-hover", "Jn 1:1");
    let (_, at) = marker(cx, &o.pane, "Or comprehended");
    pane::pointer_move(cx, &o, at);
    dwell(cx, &o);
    assert!(popover(cx, &o).is_some_and(|p| !p.pinned), "shown on hover");
    pane::press(cx, &o, "escape");
    dwell(cx, &o);
    assert!(
        popover(cx, &o).is_none(),
        "Esc keeps it closed past the dwell"
    );
    pane::pointer_move(cx, &o, point(at.x + px(200.0), at.y + px(300.0)));
    pane::frames(cx, o.handle, 2);
    pane::pointer_move(cx, &o, at);
    dwell(cx, &o);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Or comprehended"));
    pane::close(cx, o);
}

/// A shown Footnote has first refusal on Esc: with Word Info pinned too, Esc closes the
/// Footnote and gives its marker the focus back, leaving Word Info pinned; the next Esc
/// unpins Word Info.
#[gpui_kit::test]
fn esc_closes_a_pinned_footnote_before_it_unpins_word_info(cx: &mut TestAppContext) {
    let o = bsb(cx, "esc-word-info", "Jn 1:19");
    let m = focus_marker(cx, &o, &o.pane.clone(), "Isaiah 40:3");
    let part = obs_model::MorphemePart::new("G3056".parse().unwrap());
    let word =
        obs_engine::ShownWord::new("λόγος", false, "John 1:1".into(), &[part], |_| None).unwrap();
    o.shell
        .update(cx, |s, _| s.session_mut().word_info.pin(word));
    pane::press(cx, &o, "enter");
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    pane::press(cx, &o, "escape");
    assert!(popover(cx, &o).is_none(), "Esc closes the Footnote first");
    assert!(
        marker_focused(cx, &o, &o.pane.clone(), &m),
        "focus is back on the marker"
    );
    let pinned =
        |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.session().word_info.pinned);
    assert!(pinned(cx), "Word Info stays pinned");
    pane::press(cx, &o, "escape");
    assert!(!pinned(cx), "the next Esc unpins Word Info");
    pane::close(cx, o);
}

/// Review repro: with the Tab's Find bar open, Esc on a pinned Footnote closes the Footnote
/// alone; the next Esc closes the Find bar.
#[gpui_kit::test]
fn esc_closes_a_pinned_footnote_before_the_find_bar(cx: &mut TestAppContext) {
    let o = bsb(cx, "esc-find", "Jn 1:19");
    pane::run(cx, &o, "tab.find", json!({ "tab": o.tab.0 }));
    let find_open = |cx: &mut TestAppContext| o.pane.read_with(cx, |p, _| p.find().is_some());
    assert!(find_open(cx), "the Find bar is open");
    focus_marker(cx, &o, &o.pane.clone(), "Isaiah 40:3");
    pane::press(cx, &o, "enter");
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    pane::press(cx, &o, "escape");
    assert!(popover(cx, &o).is_none(), "Esc closes the Footnote");
    assert!(find_open(cx), "the Find bar stays open");
    pane::press(cx, &o, "escape");
    assert!(!find_open(cx), "the next Esc closes the Find bar");
    pane::close(cx, o);
}

/// Space on a focused marker pins its popover, even with the pointer resting on the text: the
/// text does not page first and carry the marker away.
#[gpui_kit::test]
fn space_on_a_focused_marker_pins_it_without_paging_the_text(cx: &mut TestAppContext) {
    let o = bsb(cx, "keys-space", "Jn 1:19");
    let m = focus_marker(cx, &o, &o.pane.clone(), "Isaiah 40:3");
    let (_, at) = marker(cx, &o.pane, "Isaiah 40:3");
    pane::pointer_move(cx, &o, point(at.x - px(120.0), at.y - px(40.0)));
    let before = scrolled(cx, &o.pane);
    pane::press(cx, &o, "space");
    let p = popover(cx, &o).expect("Space pins it");
    assert!(p.pinned && p.hit.note == m.note);
    let after = scrolled(cx, &o.pane);
    assert!(
        (after - before).abs() < 0.01,
        "the text did not page: {before} → {after}"
    );
    assert_eq!(
        shown_text(cx, &o).as_deref(),
        Some("Isaiah 40:3 (see also LXX)")
    );
    pane::close(cx, o);
}

/// Review repro: Space on a focused marker with the pointer resting on another pane's text
/// pins the marker's Footnote, and neither pane pages; with no marker focused, Space pages
/// the pane with the keyboard. (In egui Space pages the pane under the pointer; in GPUI keys
/// go to the pane with the keyboard, so the pane is clicked first.)
#[gpui_kit::test]
fn space_on_a_focused_marker_pages_no_pane_under_the_pointer(cx: &mut TestAppContext) {
    let o = bsb(cx, "split-space", "Jn 1:1");
    let (other, there) = split(cx, &o, o.tab, "bsb", "Jn 1:1");
    let m = focus_marker(cx, &o, &o.pane.clone(), "Or comprehended");
    assert_eq!(
        pending(cx, &o).map(|(t, _)| t),
        Some(o.tab),
        "the marker focused is in the first pane"
    );
    let text = text_spot(cx, &there);
    pane::pointer_move(cx, &o, text);
    let before = (scrolled(cx, &o.pane), scrolled(cx, &there));
    pane::press(cx, &o, "space");
    let p = popover(cx, &o).expect("Space pins it");
    assert!(p.pinned && p.tab == o.tab && p.hit.note == m.note);
    let after = (scrolled(cx, &o.pane), scrolled(cx, &there));
    assert!(
        (after.0 - before.0).abs() < 0.01 && (after.1 - before.1).abs() < 0.01,
        "no pane paged: {before:?} → {after:?}"
    );
    // With no marker focused, Space pages the pane with the keyboard.
    pane::press(cx, &o, "escape");
    pane::click(cx, &o, text);
    let before = scrolled(cx, &there);
    pane::press(cx, &o, "space");
    assert!(
        scrolled(cx, &there) > before + 1.0,
        "the pane pages ({other:?})"
    );
    pane::close(cx, o);
}

/// A point on pane `p`'s text, away from its markers: 20 points in, 60 down.
fn text_spot(cx: &mut TestAppContext, p: &Entity<ReadingPane>) -> Point<Pixels> {
    p.read_with(cx, |p, _| {
        let [left, top] = p.view().text_origin;
        point(px(left + 20.0), px(top + 60.0))
    })
}

/// Pin the popover of the marker of the Footnote starting with `text` from the keyboard and
/// wait until the keyboard is inside it: the marker.
fn pin_from_keyboard(cx: &mut TestAppContext, o: &Open, text: &str) -> FootnoteHit {
    let m = focus_marker(cx, o, &o.pane.clone(), text);
    pane::press(cx, o, "enter");
    laid_out(cx, o);
    assert!(popover(cx, o).is_some_and(|p| p.pinned && p.tab == o.tab));
    assert!(
        !marker_focused(cx, o, &o.pane.clone(), &m),
        "focus moved into the popover"
    );
    m
}

/// Review repro: once Enter has moved the focus into a pinned popover, Space on its focused
/// link follows the link, with the pointer resting on the text of the marker's pane or of
/// another pane: neither pane pages. The two Tabs are unlinked, so the link opens a new Tab
/// and leaves both where they were.
#[gpui_kit::test]
fn space_on_a_focused_popover_link_follows_it_and_pages_no_pane(cx: &mut TestAppContext) {
    for pointer_on_other in [false, true] {
        let o = bsb(cx, &format!("space-link-{pointer_on_other}"), "Jn 1:19");
        let (other, there) = split(cx, &o, o.tab, "bsb", "Jn 1:19");
        o.shell.update(cx, |s, _| {
            for t in [o.tab, other] {
                s.session_mut().workspace.set_link(t, None);
            }
        });
        pane::frames(cx, o.handle, 2);
        pin_from_keyboard(cx, &o, "Isaiah 40:3");
        assert!(
            element(cx, &o, "Isaiah 40:3").is_some_and(|(_, f)| f),
            "on the link"
        );
        let at = if pointer_on_other {
            text_spot(cx, &there)
        } else {
            let (_, at) = marker(cx, &o.pane, "Isaiah 40:3");
            point(at.x - px(120.0), at.y - px(40.0))
        };
        pane::pointer_move(cx, &o, at);
        assert!(popover(cx, &o).is_some_and(|p| p.pinned), "still pinned");
        let before = (scrolled(cx, &o.pane), scrolled(cx, &there));
        pane::press(cx, &o, "space");
        pane::frames(cx, o.handle, 4);
        assert!(popover(cx, &o).is_none(), "following the link closes it");
        assert!(
            went_to(cx, &o, Verse::new(Book::Isaiah, 40, 3)),
            "Space on the link goes to Isaiah 40:3 (pointer on other pane: {pointer_on_other})"
        );
        let after = (scrolled(cx, &o.pane), scrolled(cx, &there));
        assert!(
            (after.0 - before.0).abs() < 0.01 && (after.1 - before.1).abs() < 0.01,
            "no pane paged: {before:?} → {after:?}"
        );
        pane::close(cx, o);
    }
}

/// Review repro: Space on a pinned popover's focused × (a Footnote with no link to focus)
/// closes it, with the pointer resting on another pane's text, and no pane pages.
#[gpui_kit::test]
fn space_on_a_focused_popover_close_closes_it_and_pages_no_pane(cx: &mut TestAppContext) {
    let o = bsb(cx, "space-close", "Jn 1:1");
    let (_, there) = split(cx, &o, o.tab, "bsb", "Jn 1:1");
    pin_from_keyboard(cx, &o, "Or comprehended");
    assert!(
        element(cx, &o, obs_ui_gpui::footnotes::CLOSE).is_some_and(|(_, f)| f),
        "focus moved onto the popover's ×"
    );
    let at = text_spot(cx, &there);
    pane::pointer_move(cx, &o, at);
    let before = (scrolled(cx, &o.pane), scrolled(cx, &there));
    pane::press(cx, &o, "space");
    assert!(popover(cx, &o).is_none(), "Space on the × closes it");
    let after = (scrolled(cx, &o.pane), scrolled(cx, &there));
    assert!(
        (after.0 - before.0).abs() < 0.01 && (after.1 - before.1).abs() < 0.01,
        "no pane paged: {before:?} → {after:?}"
    );
    pane::close(cx, o);
}

/// Review repro: Esc on a keyboard-pinned popover gives the focus back to its marker, and
/// Space on the very next frame is the marker's: it pins the Footnote again, and no pane
/// under the pointer pages.
#[gpui_kit::test]
fn space_right_after_esc_returns_focus_to_the_marker_pages_no_pane(cx: &mut TestAppContext) {
    for pointer_on_other in [false, true] {
        let o = bsb(cx, &format!("esc-space-{pointer_on_other}"), "Jn 1:19");
        let (_, there) = split(cx, &o, o.tab, "bsb", "Jn 1:19");
        let m = pin_from_keyboard(cx, &o, "Isaiah 40:3");
        let at = if pointer_on_other {
            text_spot(cx, &there)
        } else {
            let (_, at) = marker(cx, &o.pane, "Isaiah 40:3");
            point(at.x - px(120.0), at.y - px(40.0))
        };
        pane::pointer_move(cx, &o, at);
        assert!(popover(cx, &o).is_some_and(|p| p.pinned), "still pinned");
        let before = (scrolled(cx, &o.pane), scrolled(cx, &there));
        // Esc and Space with no frame between them.
        cx.update_window(o.handle, |_, window, cx| {
            window.press("escape", cx);
            window.press("space", cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane::frames(cx, o.handle, 2);
        let p = popover(cx, &o).expect("Space on the marker pins it again");
        assert!(p.pinned && p.tab == o.tab && p.hit.note == m.note);
        let after = (scrolled(cx, &o.pane), scrolled(cx, &there));
        assert!(
            (after.0 - before.0).abs() < 0.01 && (after.1 - before.1).abs() < 0.01,
            "no pane paged (pointer on other pane: {pointer_on_other}): {before:?} → {after:?}"
        );
        pane::close(cx, o);
    }
}

/// Esc on a popover shown on hover leaves the keyboard off every Footnote control, so Space
/// right after it pages the pane. (The pane is clicked first: in GPUI keys go to the pane
/// with the keyboard, not the one under the pointer.)
#[gpui_kit::test]
fn space_right_after_esc_on_a_hover_popover_pages_the_pane(cx: &mut TestAppContext) {
    let o = bsb(cx, "esc-hover-space", "Jn 1:1");
    let (_, at) = marker(cx, &o.pane, "Or comprehended");
    pane::click(cx, &o, point(at.x - px(120.0), at.y + px(40.0)));
    pane::pointer_move(cx, &o, at);
    dwell(cx, &o);
    assert!(popover(cx, &o).is_some_and(|p| !p.pinned), "shown on hover");
    pane::pointer_move(cx, &o, point(at.x - px(120.0), at.y + px(40.0)));
    let before = scrolled(cx, &o.pane);
    cx.update_window(o.handle, |_, window, cx| {
        window.press("escape", cx);
        window.press("space", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
    assert!(popover(cx, &o).is_none());
    assert!(scrolled(cx, &o.pane) > before + 1.0, "the pane pages");
    pane::close(cx, o);
}

/// With a keyboard-pinned popover, a click on another pane's text closes it and takes the
/// keyboard off its controls, so Space then pages that pane, not the marker's.
#[gpui_kit::test]
fn space_after_clicking_another_panes_text_pages_that_pane(cx: &mut TestAppContext) {
    let o = bsb(cx, "click-other-space", "Jn 1:19");
    let (other, there) = split(cx, &o, o.tab, "bsb", "Jn 1:19");
    o.shell.update(cx, |s, _| {
        for t in [o.tab, other] {
            s.session_mut().workspace.set_link(t, None);
        }
    });
    pane::frames(cx, o.handle, 2);
    pin_from_keyboard(cx, &o, "Isaiah 40:3");
    let at = text_spot(cx, &there);
    pane::click(cx, &o, at);
    assert!(popover(cx, &o).is_none(), "the click closes it");
    let before = (scrolled(cx, &o.pane), scrolled(cx, &there));
    pane::press(cx, &o, "space");
    let after = (scrolled(cx, &o.pane), scrolled(cx, &there));
    assert!(
        (after.0 - before.0).abs() < 0.01,
        "the marker's pane stays: {before:?} → {after:?}"
    );
    assert!(
        after.1 > before.1 + 1.0,
        "the clicked pane pages: {before:?} → {after:?}"
    );
    pane::close(cx, o);
}

/// Review repro: a marker whose popover was dismissed while it keeps the keyboard focus stays
/// dismissed after the pointer has shown another marker's popover (in its pane, or another
/// pane) and left it for the text, however long the focus rests on it.
#[gpui_kit::test]
fn a_focused_marker_stays_dismissed_after_hovering_another(cx: &mut TestAppContext) {
    focused_marker_dismissed_after_hovering_b(cx, "focus-dismissed", false);
    focused_marker_dismissed_after_hovering_b(cx, "focus-dismissed-split", true);
}

/// Dismiss focused marker a, then hover marker b of the same pane or, with `split_pane`, the
/// marker of a second pane's Tab (the same Footnote, another marker).
fn focused_marker_dismissed_after_hovering_b(
    cx: &mut TestAppContext,
    name: &str,
    split_pane: bool,
) {
    let o = bsb(cx, name, "Jn 1:1");
    let (hovered, hovered_pane) = if split_pane {
        split(cx, &o, o.tab, "bsb", "Jn 1:1")
    } else {
        (o.tab, o.pane.clone())
    };
    let a = focus_marker(cx, &o, &o.pane.clone(), "Or comprehended");
    pane::press(cx, &o, "enter");
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Or comprehended"));
    pane::press(cx, &o, "escape");
    assert!(popover(cx, &o).is_none(), "Esc closes it");
    assert!(
        marker_focused(cx, &o, &o.pane.clone(), &a),
        "focus is back on a"
    );
    // The pointer onto marker b: its popover shows; a keeps the focus.
    let label = if split_pane { "a" } else { "b" };
    let b = (markers(cx, &hovered_pane).into_iter())
        .find(|m| m.label == label)
        .expect("marker b");
    let b_note = hovered_pane.read_with(cx, |p, _| {
        p.view().doc.footnote(&b.note).unwrap().text.clone()
    });
    let at = b.rect.center();
    pane::pointer_move(cx, &o, at);
    dwell(cx, &o);
    assert_eq!(
        shown_text(cx, &o),
        Some(b_note),
        "b's popover shows on hover"
    );
    assert_eq!(popover(cx, &o).unwrap().tab, hovered);
    assert!(marker_focused(cx, &o, &o.pane.clone(), &a));
    // Off b, onto the text: b's goes, and a's does not come back with the dwell.
    pane::pointer_move(cx, &o, point(at.x, at.y + px(300.0)));
    dwell(cx, &o);
    dwell(cx, &o);
    assert!(
        popover(cx, &o).is_none(),
        "the focused marker stays dismissed"
    );
    assert!(pending(cx, &o).is_none(), "no dwell either");
    assert!(marker_focused(cx, &o, &o.pane.clone(), &a));
    // Enter on it opens it again.
    pane::press(cx, &o, "enter");
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    pane::close(cx, o);
}

/// A wheel step of `dy` points (positive: down the text) at `at`.
fn wheel(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>, dy: f32) {
    use gpui_kit::InputEvent as _;
    cx.update_window(o.handle, |_, window, cx| {
        window.dispatch_event(
            gpui_kit::ScrollEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(-dy))),
                modifiers: gpui_kit::Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: Default::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
}

/// A Bible whose one Footnote, after Ps 3:3's text, is far taller than a short window, its
/// only reference, "Ps 3:3", at its end (the egui test's).
fn long_note_bible() -> obs_model::Resource {
    let verses = [
        (
            Verse::new(Book::Psalms, 3, 1),
            "LORD, how are they increased that trouble me!",
        ),
        (
            Verse::new(Book::Psalms, 3, 2),
            "Many there be which say of my soul,",
        ),
        (
            Verse::new(Book::Psalms, 3, 3),
            "But thou, O LORD, art a shield for me;",
        ),
    ];
    let mut bible = obs_engine::testing::bibles::bible("long-note", "LNB", &verses, None, &[]);
    let note = UnitId::note(1);
    let text = format!(
        "{}See Ps 3:3.",
        "Many words of a long note, more than any window can show at once. ".repeat(60)
    );
    bible.units.push(TextUnit {
        id: note.clone(),
        kind: UnitKind::Note,
        title: None,
        text,
        spans: Vec::new(),
    });
    let psalms = bible
        .units
        .iter_mut()
        .find(|u| u.kind == UnitKind::BibleBook)
        .unwrap();
    let end = u32::try_from(psalms.text.len()).unwrap();
    psalms.spans.push(obs_model::Span {
        start: end,
        end,
        kind: obs_model::SpanKind::NoteRef {
            note,
            note_kind: NoteKind::Footnote,
        },
    });
    bible
}

/// A Footnote taller than the window scrolls inside its popover, which stays on screen: its
/// last words and the reference after them can be scrolled to and followed. The window is
/// short (1000×420, as the egui test's), so its room, not the popover's own cap, bounds the
/// note.
#[gpui_kit::test]
fn a_long_footnote_scrolls_to_its_last_reference(cx: &mut TestAppContext) {
    let bible = long_note_bible();
    let window = (1000.0, 420.0);
    let o = library_in(cx, "long-note", &[bible], "Ps 3:1", window);
    let (_, at) = marker(cx, &o.pane, "Many words");
    pane::click(cx, &o, at);
    laid_out(cx, &o);
    let area = popover(cx, &o).expect("pinned").bounds.unwrap();
    let room = Bounds::from_corners(point(px(0.0), px(0.0)), point(px(window.0), px(window.1)));
    assert!(
        room.contains(&area.origin) && room.contains(&area.bottom_right()),
        "the popover stays in the window: {area:?}"
    );
    // The window's room caps the note (its height less `POPOVER_ROOM`), below the popover's
    // own cap: the whole popover is shorter than that cap.
    assert!(
        f32::from(area.size.height) < obs_ui_gpui::tokens::size::POPOVER,
        "{area:?}"
    );
    let (link, _) = element(cx, &o, "Ps 3:3").expect("the link");
    assert!(
        !area.contains(&link.center()),
        "the reference is below what shows at first"
    );
    // To the end of the note: the reference is its last line.
    pane::pointer_move(cx, &o, area.center());
    for _ in 0..80 {
        wheel(cx, &o, area.center(), 60.0);
    }
    pane::frames(cx, o.handle, 2);
    let p = popover(cx, &o).expect("still pinned");
    assert_eq!(p.bounds, Some(area), "the popover itself did not move");
    let (link, _) = element(cx, &o, "Ps 3:3").expect("the link");
    assert!(
        area.contains(&link.center()),
        "scrolled to the reference: {link:?} in {area:?}"
    );
    pane::pointer_move(cx, &o, link.center());
    pane::frames(cx, o.handle, 2);
    assert_eq!(previewing(cx, &o).as_deref(), Some("Ps 3:3"));
    pane::click(cx, &o, link.center());
    pane::frames(cx, o.handle, 4);
    assert!(popover(cx, &o).is_none(), "following the link closes it");
    assert!(
        went_to(cx, &o, Verse::new(Book::Psalms, 3, 3)),
        "a Tab goes to Ps 3:3"
    );
    pane::close(cx, o);
}

/// #504: a link that takes the keyboard in a Footnote taller than its popover's room is
/// scrolled into view inside the popover, as egui's scroll area brings a focused widget into
/// view: Enter on the marker gives the keyboard to the note's only link, at its end. The
/// popover itself does not move, and the wheel still scrolls the note back up.
#[gpui_kit::test]
fn a_link_focused_in_a_long_footnote_is_scrolled_into_view(cx: &mut TestAppContext) {
    let window = (1000.0, 420.0);
    let o = library_in(cx, "long-note-keys", &[long_note_bible()], "Ps 3:1", window);
    let pane_entity = o.pane.clone();
    focus_marker(cx, &o, &pane_entity, "Many words");
    pane::press(cx, &o, "enter");
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    laid_out(cx, &o);
    pane::frames(cx, o.handle, 2);
    let area = popover(cx, &o).expect("pinned").bounds.unwrap();
    let (link, focused) = element(cx, &o, "Ps 3:3").expect("the link");
    assert!(focused, "the link has the keyboard");
    assert!(
        area.contains(&link.origin) && area.contains(&link.bottom_right()),
        "the focused link is scrolled into view: {link:?} in {area:?}"
    );
    // The wheel still moves the note while the link keeps the keyboard.
    for _ in 0..20 {
        wheel(cx, &o, area.center(), -60.0);
    }
    pane::frames(cx, o.handle, 2);
    let (link, focused) = element(cx, &o, "Ps 3:3").expect("the link");
    assert!(focused);
    assert!(
        !area.contains(&link.center()),
        "wheeled back up, past the link: {link:?} in {area:?}"
    );
    assert_eq!(popover(cx, &o).and_then(|p| p.bounds), Some(area));
    pane::close(cx, o);
}

/// Enter on a marker whose popover has not been laid out yet (pressed before the dwell, the
/// note's text still with the layout worker) still moves focus to its first link once the
/// text is drawn.
#[gpui_kit::test]
fn enter_before_the_dwell_moves_focus_to_the_first_link_once_it_is_drawn(cx: &mut TestAppContext) {
    let o = bsb(cx, "keys-cold", "Jn 1:19");
    let m = focus_marker(cx, &o, &o.pane.clone(), "Isaiah 40:3");
    assert!(
        popover(cx, &o).is_none(),
        "not shown yet: Enter comes before the dwell"
    );
    pane::press(cx, &o, "enter");
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    laid_out(cx, &o);
    assert!(
        !marker_focused(cx, &o, &o.pane.clone(), &m),
        "focus moved into the popover"
    );
    assert!(
        element(cx, &o, "Isaiah 40:3").is_some_and(|(b, f)| f && b.size.width > px(0.0)),
        "the link is drawn and has the keyboard"
    );
    assert_eq!(
        previewing(cx, &o).as_deref(),
        Some("Isa 40:3"),
        "the focused link previews"
    );
    pane::close(cx, o);
}

/// A pinned popover stays when the pointer rests on a marker in another pane; clicking that
/// marker replaces it.
#[gpui_kit::test]
fn a_pinned_popover_stays_when_hovering_a_marker_in_another_pane(cx: &mut TestAppContext) {
    let o = bsb(cx, "split-pin", "Jn 1:1");
    let (other, there_pane) = split(cx, &o, o.tab, "bsb", "Jn 1:1");
    let (_, at) = marker(cx, &o.pane, "Or comprehended");
    pane::click(cx, &o, at);
    assert!(popover(cx, &o).is_some_and(|p| p.pinned && p.tab == o.tab));
    // The same Footnote's marker in the other pane: only its Tab tells them apart.
    let (_, there) = marker(cx, &there_pane, "Or comprehended");
    pane::pointer_move(cx, &o, there);
    dwell(cx, &o);
    let p = popover(cx, &o).expect("still shown");
    assert!(
        p.pinned && p.tab == o.tab && p.hit.rect.contains(&at),
        "hovering another pane's marker leaves the pinned popover"
    );
    pane::click(cx, &o, there);
    let p = popover(cx, &o).expect("replaced");
    assert!(p.pinned && p.tab == other && p.hit.rect.contains(&there));
    pane::close(cx, o);
}

/// Closing the Tab of a pinned popover takes the popover with it: hovering a marker in the
/// pane left shows that marker's popover. Rebuilding the Workspace (a Layout restored) does
/// too.
#[gpui_kit::test]
fn a_pinned_popover_goes_with_its_closed_tab(cx: &mut TestAppContext) {
    let o = bsb(cx, "close-pin", "Jn 1:1");
    let (other, there_pane) = split(cx, &o, o.tab, "bsb", "Jn 1:1");
    let (_, at) = marker(cx, &o.pane, "Or comprehended");
    pane::click(cx, &o, at);
    assert!(popover(cx, &o).is_some_and(|p| p.pinned && p.tab == o.tab));
    pane::pointer_move(cx, &o, point(at.x + px(200.0), at.y + px(300.0)));
    assert!(popover(cx, &o).is_some_and(|p| p.pinned && p.tab == o.tab));
    pane::run(cx, &o, "tab.close", json!({ "tab": o.tab.0 }));
    pane::frames(cx, o.handle, 2);
    assert!(pending(cx, &o).is_none(), "gone with its Tab");
    settle_pane(cx, &o, &there_pane);
    let (_, there) = marker(cx, &there_pane, "Or comprehended");
    pane::pointer_move(cx, &o, there);
    dwell(cx, &o);
    let p = popover(cx, &o).expect("the hovered marker's popover");
    assert!(!p.pinned && p.tab == other);
    pane::click(cx, &o, there);
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    o.shell.update(cx, |s, cx| {
        let snapshot = s.session().workspace.snapshot();
        s.session_mut().workspace.restore(snapshot);
        cx.notify();
    });
    pane::frames(cx, o.handle, 3);
    assert!(pending(cx, &o).is_none(), "gone when the Tabs are rebuilt");
    pane::close(cx, o);
}

/// Two Resources whose text is the same can have different Footnotes under the same marker:
/// pinning one, then the other's, shows the other's note, not the first one's again.
#[gpui_kit::test]
fn a_marker_in_another_resource_shows_that_resources_note(cx: &mut TestAppContext) {
    let first = obs_engine::testing::bibles::bsb_john_1();
    let mut second = first.clone();
    second.manifest.resource_id = "bsb-copy".into();
    second.manifest.title = "BSB copy (test)".into();
    second.manifest.abbreviation = "BSBC".into();
    let note = second
        .units
        .iter_mut()
        .find(|u| u.kind == UnitKind::Note && u.text == "Or comprehended")
        .unwrap();
    note.text = "Or grasped".into();
    note.spans.clear();
    let o = library(cx, "two-resources", &[first, second], "Jn 1:1");
    let (other, there_pane) = split(cx, &o, o.tab, "bsb-copy", "Jn 1:1");
    let (m, at) = marker(cx, &o.pane, "Or comprehended");
    let (n, there) = marker(cx, &there_pane, "Or grasped");
    assert_eq!((m.unit, m.anchor, &m.note), (n.unit, n.anchor, &n.note));
    pane::click(cx, &o, at);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Or comprehended"));
    pane::click(cx, &o, there);
    let p = popover(cx, &o).expect("replaced");
    assert!(p.pinned && p.tab == other);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Or grasped"));
    // The first pinned again, then the second's marker from the keyboard.
    pane::click(cx, &o, at);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Or comprehended"));
    let focus = there_pane.read_with(cx, |p, _| p.marker_focus(&n)).unwrap();
    cx.update_window(o.handle, |_, window, cx| window.focus(&focus, cx))
        .unwrap();
    pane::press(cx, &o, "enter");
    let p = popover(cx, &o).expect("replaced from the keyboard");
    assert!(p.pinned && p.tab == other);
    assert_eq!(shown_text(cx, &o).as_deref(), Some("Or grasped"));
    pane::close(cx, o);
}

/// Enter on a focused marker moves focus into its popover even with the pointer resting on
/// that marker: where the activation came from decides, not where the pointer is.
#[gpui_kit::test]
fn enter_on_a_marker_under_the_pointer_moves_focus_into_its_popover(cx: &mut TestAppContext) {
    let o = bsb(cx, "keys-hovered", "Jn 1:19");
    let m = focus_marker(cx, &o, &o.pane.clone(), "Isaiah 40:3");
    let (_, at) = marker(cx, &o.pane, "Isaiah 40:3");
    pane::pointer_move(cx, &o, at);
    dwell(cx, &o);
    assert!(popover(cx, &o).is_some(), "shown on hover");
    pane::press(cx, &o, "enter");
    laid_out(cx, &o);
    assert!(popover(cx, &o).is_some_and(|p| p.pinned));
    assert!(
        !marker_focused(cx, &o, &o.pane.clone(), &m),
        "focus moved into the popover"
    );
    assert_eq!(
        previewing(cx, &o).as_deref(),
        Some("Isa 40:3"),
        "the focused link previews"
    );
    pane::close(cx, o);
}

/// A Bible with Hebrew-numbered Psalm 3 (the superscription is verse 1, so its Ps 3:9 is the
/// Standard's Ps 3:8) and no other book, with one Footnote of `text` and `spans` after its
/// last verse.
fn hebrew_psalter(text: &str, spans: Vec<obs_model::Span>) -> obs_model::Resource {
    let texts = [
        "A Psalm of David, when he fled from Absalom his son.",
        "LORD, how are they increased that trouble me!",
        "Many there be which say of my soul,",
        "But thou, O LORD, art a shield for me;",
        "I cried unto the LORD with my voice,",
        "I laid me down and slept;",
        "I will not be afraid of ten thousands of people,",
        "Arise, O LORD; save me, O my God:",
        "Salvation belongeth unto the LORD: thy blessing is upon thy people. Selah.",
    ];
    let verses: Vec<(Verse, &str)> = (1..)
        .zip(texts)
        .map(|(n, t)| (Verse::new(Book::Psalms, 3, n), t))
        .collect();
    let standard: Vec<Option<Verse>> = (0..)
        .take(texts.len())
        .map(|n| Some(Verse::new(Book::Psalms, 3, n)))
        .collect();
    let mut bible =
        obs_engine::testing::bibles::bible("heb-ps", "HPS", &verses, Some(&standard), &[]);
    let note = UnitId::note(1);
    bible.units.push(TextUnit {
        id: note.clone(),
        kind: UnitKind::Note,
        title: None,
        text: text.into(),
        spans,
    });
    let psalms = bible
        .units
        .iter_mut()
        .find(|u| u.kind == UnitKind::BibleBook)
        .unwrap();
    let end = u32::try_from(psalms.text.len()).unwrap();
    psalms.spans.push(obs_model::Span {
        start: end,
        end,
        kind: obs_model::SpanKind::NoteRef {
            note,
            note_kind: NoteKind::Footnote,
        },
    });
    bible
}

/// A Bible numbered its own way (Hebrew Psalms: the superscription is verse 1) reads the
/// references written in its Footnotes in that numbering: "Ps 3:9", a verse the Standard
/// lacks, is a link to the Standard's Ps 3:8, previews it and goes there. A book the Bible
/// does not have is read in the Standard, item by item: a list naming both ("Ps 3:8; Rom
/// 3:4; Ps 3:9") keeps every item, each in its own numbering.
#[gpui_kit::test]
fn a_footnote_reference_is_read_in_its_bibles_own_numbering(cx: &mut TestAppContext) {
    let text = "Cited in Ps 3:9; see Rom 3:4. Also Ps 3:8; Rom 3:4; Ps 3:9.";
    let o = library(cx, "native", &[hebrew_psalter(text, Vec::new())], "Ps 3:1");
    let (_, at) = marker(cx, &o.pane, "Cited in");
    pane::click(cx, &o, at);
    laid_out(cx, &o);
    assert_eq!(
        popover_links(cx, &o, text),
        [
            ("Ps 3:9".to_string(), vec!["Ps 3:8".to_string()]),
            ("Rom 3:4".to_string(), vec!["Rom 3:4".to_string()]),
            (
                "Ps 3:8; Rom 3:4; Ps 3:9".to_string(),
                vec![
                    "Ps 3:7".to_string(),
                    "Rom 3:4".to_string(),
                    "Ps 3:8".to_string()
                ]
            ),
        ]
    );
    let native = Verse::new(Book::Psalms, 3, 9);
    let here = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.session().workspace.tab(o.tab).unwrap().history.current()
        })
    };
    assert_ne!(here(cx), Some(native));
    let (link, _) = element(cx, &o, "Ps 3:9").expect("the first link");
    pane::pointer_move(cx, &o, link.center());
    pane::frames(cx, o.handle, 2);
    assert_eq!(previewing(cx, &o).as_deref(), Some("Ps 3:8"));
    pane::click(cx, &o, link.center());
    pane::frames(cx, o.handle, 4);
    assert!(popover(cx, &o).is_none(), "following the link closes it");
    let standard = Verse::new(Book::Psalms, 3, 8);
    let went = went_to(cx, &o, native) || went_to(cx, &o, standard);
    assert!(went, "a Tab goes to Standard Ps 3:8, the Bible's Ps 3:9");
    pane::close(cx, o);
}

/// References the importer marked in a Footnote (`scripture_ref` spans) are read the same way
/// as the ones found in its text: a book the Bible does not have is Standard, item by item, so
/// a marked "Rom 3:4" in a Hebrew Psalter stays a live link instead of an empty one.
#[gpui_kit::test]
fn a_marked_footnote_reference_to_a_book_the_bible_lacks_stays_a_link(cx: &mut TestAppContext) {
    use obs_scripture::{Passage, PassageList};
    let text = "See Rom 3:4. Also Ps 3:9; Rom 3:4.";
    let verse = |b, c, v| Passage::verse(Verse::new(b, c, v));
    let marked = |range: std::ops::Range<usize>, passages: Vec<Passage>| obs_model::Span {
        start: u32::try_from(range.start).unwrap(),
        end: u32::try_from(range.end).unwrap(),
        kind: obs_model::SpanKind::ScriptureRef {
            targets: PassageList::from(passages),
        },
    };
    let rom = text.find("Rom 3:4").unwrap();
    let list = text.find("Ps 3:9").unwrap();
    let spans = vec![
        marked(rom..rom + "Rom 3:4".len(), vec![verse(Book::Romans, 3, 4)]),
        marked(
            list..text.len() - 1,
            vec![verse(Book::Psalms, 3, 9), verse(Book::Romans, 3, 4)],
        ),
    ];
    let o = library(cx, "marked", &[hebrew_psalter(text, spans)], "Ps 3:1");
    let (_, at) = marker(cx, &o.pane, "See Rom");
    pane::click(cx, &o, at);
    laid_out(cx, &o);
    assert_eq!(
        popover_links(cx, &o, text),
        [
            ("Rom 3:4".to_string(), vec!["Rom 3:4".to_string()]),
            (
                "Ps 3:9; Rom 3:4".to_string(),
                vec!["Ps 3:8".to_string(), "Rom 3:4".to_string()]
            ),
        ]
    );
    let links = cx
        .update_window(o.handle, |_, window, _| {
            window.find_all_by_role(gpui_kit::Role::Link).len()
        })
        .unwrap();
    assert!(links >= 2, "both are drawn as links");
    assert!(element(cx, &o, "Rom 3:4").is_some() && element(cx, &o, "Ps 3:9; Rom 3:4").is_some());
    pane::close(cx, o);
}

/// Acceptance: View → Footnote markers hides and shows them in the focused Tab only, and the
/// Tab keeps the choice.
#[gpui_kit::test]
fn view_footnote_markers_toggles_them_per_tab(cx: &mut TestAppContext) {
    let o = bsb(cx, "toggle", "Jn 1:1");
    assert!(!markers(cx, &o.pane).is_empty());
    o.shell
        .update(cx, |s, _| s.session_mut().workspace.focus(o.tab));
    let checked = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, cx| {
            window.click_label("View", cx);
            let item = window.find_by_label("Footnote markers");
            let checked = item.checked();
            window.press("escape", cx);
            checked
        })
        .unwrap()
    };
    assert_eq!(checked(cx), Some(true), "checked in the View menu");
    cx.update_window(o.handle, |_, window, cx| {
        window.click_label("View", cx);
        window.click_label("Footnote markers", cx);
    })
    .unwrap();
    pane::frames(cx, o.handle, 3);
    assert!(markers(cx, &o.pane).is_empty(), "hidden in this Tab");
    assert_eq!(checked(cx), Some(false), "unchecked once hidden");
    let on = o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(o.tab).unwrap().footnote_markers
    });
    assert!(!on);
    // Another Tab of the same Bible still shows them.
    let (_, there) = split(cx, &o, o.tab, "bsb", "Jn 1:1");
    assert!(!markers(cx, &there).is_empty());
    pane::run(
        cx,
        &o,
        "view.footnote_markers",
        json!({ "tab": o.tab.0, "on": true }),
    );
    settle_pane(cx, &o, &o.pane.clone());
    assert!(!markers(cx, &o.pane).is_empty(), "shown again");
    pane::close(cx, o);
}

/// Acceptance: selecting across a marker and copying it (Copy with reference, #34) copies the
/// clean text. (Its Copy verses half needs the Copy verses window, which the GPUI build does
/// not have yet: the engine's `copy_verses` leaves notes out, as its own tests check.)
#[gpui_kit::test]
fn copying_across_a_marker_copies_clean_text(cx: &mut TestAppContext) {
    let o = bsb(cx, "copy", "Jn 1:1");
    let from = pane::word_spot(cx, &o, "overcome", 0);
    let to = pane::word_spot(cx, &o, "it.\n", 0);
    pane::drag(
        cx,
        &o,
        point(from.x - px(30.0), from.y),
        point(to.x + px(30.0), to.y),
    );
    pane::frames(cx, o.handle, 1);
    let selected = o.pane.read_with(cx, |p, _| {
        obs_reading::selection::selected_text(&p.view().doc, &p.selection().unwrap())
    });
    assert!(selected.ends_with("overcome it."), "{selected:?}");
    pane::press(cx, &o, "secondary-c");
    let copied = pane::clipboard(cx).unwrap_or_default();
    assert!(copied.starts_with(&selected), "{copied:?}");
    assert!(copied.ends_with("John 1:5 (BSB)"), "{copied:?}");
    assert!(!copied.contains("comprehended") && !copied.contains("overcomea"));
    pane::close(cx, o);
}

use obs_engine::testing::front_page::long_psalm_119;

/// SEARCH-7 (#308): a reference preview cut both at 20 Verses and at the popup's height says
/// "Preview shortened" once, not once for each cut. A Footnote's link goes there on a click,
/// so it says egui's whole line, "Preview shortened — click the reference to read" (#472).
#[gpui_kit::test]
fn a_shortened_reference_preview_says_so_once(cx: &mut TestAppContext) {
    let o = library(cx, "shortened", &[long_psalm_119()], "Ps 119:1");
    let (_, at) = marker(cx, &o.pane, "Psalm 119:1-26");
    pane::pointer_move(cx, &o, at);
    dwell(cx, &o);
    laid_out(cx, &o);
    let (link, _) = element(cx, &o, "Psalm 119:1-26").expect("the note's link");
    for p in [at, point(at.x, link.center().y), link.center()] {
        pane::pointer_move(cx, &o, p);
    }
    // The preview's text is laid out by the workers.
    for _ in 0..300 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        if obs_ui_gpui::reading::observed::snippets()
            .iter()
            .any(|t| t.starts_with("Verse 1:") && t.contains("Verse 20:"))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(previewing(cx, &o).as_deref(), Some("Ps 119:1-26"));
    let shown = obs_ui_gpui::reading::observed::snippets();
    assert!(
        shown.iter().any(|t| t.starts_with("Verse 1:")
            && t.contains("Verse 20:")
            && !t.contains("Verse 21:")),
        "the preview is drawn: {shown:?}"
    );
    let labels = pane::labels(cx, &o);
    let notices = (labels.iter())
        .filter(|l| *l == obs_ui_gpui::references::PREVIEW_SHORTENED)
        .count();
    assert_eq!(notices, 1, "{labels:?}");
    assert!(
        !labels.iter().any(|l| l == "Preview shortened"),
        "{labels:?}"
    );
    pane::close(cx, o);
}

/// New (#137: egui's `zoom_factor` draws the whole window's points larger, a Footnote's popover
/// and its text with them; `text_size_tests::interface_size_scales_the_chrome_survives_a_restart_and_text_keys_never_change_it`
/// checks the zoom): at Larger a Footnote's text is laid out at the Text size times the zoom.
#[gpui_kit::test]
fn the_interface_size_scales_a_footnotes_text(cx: &mut TestAppContext) {
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let o = bsb(cx, "interface-size", "Jn 1:1");
    let note = |cx: &mut TestAppContext| {
        settle_pane(cx, &o, &o.pane);
        let (_, at) = marker(cx, &o.pane, "Or comprehended");
        pane::pointer_move(cx, &o, at);
        dwell(cx, &o);
        laid_out(cx, &o);
        let height = support::snippet_height("Or comprehended").expect("the note drawn");
        pane::pointer_move(cx, &o, point(at.x, at.y + px(300.0)));
        pane::frames(cx, o.handle, 2);
        assert!(shown_text(cx, &o).is_none());
        height
    };
    let before = note(cx);
    assert!(before < 100.0, "the note's one line: {before}");
    pane::run(cx, &o, "view.interface_size", json!({ "value": "larger" }));
    support::near_scaled(note(cx), before * zoom, "the note's line");
    pane::close(cx, o);
}
