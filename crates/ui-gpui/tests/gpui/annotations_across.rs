//! Annotations across Bibles on GPUI (#63, #382): open-text fixtures of four Bibles as real
//! `.obr` files, a real User database, and what each reading pane paints. A Highlight made in
//! one Bible shows in every other Bible that has its Passage: whole Verses when it covered
//! whole Verses, else only a margin mark on the line of each touched Verse's number; Notes
//! show their marker in the same margin. Each test names the egui test it ports
//! (`crates/ui-egui/src/annotations_across_tests.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{Entity, TestAppContext, point, px};
use obs_engine::testing::bibles::{bible, paragraphed_bible};
use obs_engine::{Anchor, Content, TabId};
use obs_model::{Direction, Resource};
use obs_reading::{DocPos, HighlightLooks, ReadingDoc, TonePalette, marks_for, range_rects};
use obs_scripture::{Book, Passage, Verse};
use obs_ui_gpui::reading::ReadingPane;
use serde_json::json;
use support::marks::{self as m, Rect};
use support::pane::{self, Open};

const JOHN_KJV: [&str; 3] = [
    "That whosoever believeth in him should not perish, but have eternal life.",
    "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.",
    "For God sent not his Son into the world to condemn the world; but that the world through him might be saved.",
];
const JOHN_WEB: [&str; 3] = [
    "that whoever believes in him should not perish, but have eternal life.",
    "For God so loved the world, that he gave his one and only Son, that whoever believes in him should not perish, but have eternal life.",
    "For God didn’t send his Son into the world to judge the world, but that the world should be saved through him.",
];
const JOHN_BSB: [&str; 3] = [
    "that everyone who believes in Him may have eternal life.",
    "For God so loved the world that He gave His one and only Son, that everyone who believes in Him shall not perish but have eternal life.",
    "For God did not send His Son into the world to condemn the world, but to save the world through Him.",
];
/// The Greek of Jn 3:15-17 as printed in public-domain editions (TAGNT-like fixture).
const JOHN_GRC: [&str; 3] = [
    "ἵνα πᾶς ὁ πιστεύων εἰς αὐτὸν μὴ ἀπόληται, ἀλλ’ ἔχῃ ζωὴν αἰώνιον.",
    "Οὕτω γὰρ ἠγάπησεν ὁ Θεὸς τὸν κόσμον, ὥστε τὸν υἱὸν αὐτοῦ τὸν μονογενῆ ἔδωκεν, ἵνα πᾶς ὁ πιστεύων εἰς αὐτὸν μὴ ἀπόληται, ἀλλ’ ἔχῃ ζωὴν αἰώνιον.",
    "οὐ γὰρ ἀπέστειλεν ὁ Θεὸς τὸν υἱὸν αὐτοῦ εἰς τὸν κόσμον ἵνα κρίνῃ τὸν κόσμον, ἀλλ’ ἵνα σωθῇ ὁ κόσμος δι’ αὐτοῦ.",
];
const PSALM_KJV: [&str; 3] = [
    "Have mercy upon me, O God, according to thy lovingkindness: according unto the multitude of thy tender mercies blot out my transgressions.",
    "Wash me throughly from mine iniquity, and cleanse me from my sin.",
    "For I acknowledge my transgressions: and my sin is ever before me.",
];

fn jn(n: u16) -> Verse {
    Verse::new(Book::John, 3, n)
}

fn ps(n: u16) -> Verse {
    Verse::new(Book::Psalms, 51, n)
}

/// A Bible of Ps 51:1-3 (Standard numbering) and Jn 3:15-17.
fn english(id: &str, abbrev: &str, john: [&str; 3]) -> Resource {
    let mut verses: Vec<(Verse, &str)> = (1..=3)
        .map(|n| (ps(n), PSALM_KJV[n as usize - 1]))
        .collect();
    verses.extend((15..=17).map(|n| (jn(n), john[n as usize - 15])));
    bible(id, abbrev, &verses, None, &[])
}

/// KJV, WEB, BSB and a TAGNT-like Greek New Testament: open texts only. Ids of their own,
/// apart from the fixtures' Starter subset.
fn four_bibles() -> Vec<Resource> {
    let mut greek = bible(
        "x-tagnt",
        "TAGNT",
        &(15..=17)
            .map(|n| (jn(n), JOHN_GRC[n as usize - 15]))
            .collect::<Vec<_>>(),
        None,
        &[],
    );
    greek.manifest.language = "grc".into();
    vec![
        english("x-kjv", "KJV", JOHN_KJV),
        english("x-web", "WEB", JOHN_WEB),
        english("x-bsb", "BSB", JOHN_BSB),
        greek,
    ]
}

/// Ps 51 numbered the Hebrew way: 51:1-2 are the title (Standard 51:0), 51:3 is Standard
/// 51:1, and so on, with the Verse map that says so.
fn hebrew_numbered() -> Resource {
    let text = [
        "To the chief Musician, A Psalm of David,",
        "when Nathan the prophet came unto him, after he had gone in to Bathsheba.",
        PSALM_KJV[0],
        PSALM_KJV[1],
        PSALM_KJV[2],
    ];
    let verses: Vec<(Verse, &str)> = (1..=5).map(|n| (ps(n), text[n as usize - 1])).collect();
    let standard = [
        Some(ps(0)),
        Some(ps(0)),
        Some(ps(1)),
        Some(ps(2)),
        Some(ps(3)),
    ];
    bible("x-hpsa", "HPSA", &verses, Some(&standard), &[])
}

/// The Bibles open side by side, each in its Panel, all at one reference.
struct Across {
    o: Open,
    /// By abbreviation: the Tab and its pane.
    tabs: Vec<(String, TabId, Entity<ReadingPane>)>,
}

impl Across {
    fn pane(&self, title: &str) -> &Entity<ReadingPane> {
        &self
            .tabs
            .iter()
            .find(|(t, ..)| t == title)
            .unwrap_or_else(|| panic!("no {title}"))
            .2
    }
}

/// The egui Harness's window (`screen`), which the egui tests lay the four Panels out in:
/// each a quarter of the row (#455).
const HARNESS_WINDOW: (f32, f32) = (1400.0, 900.0);

/// `resources` in the fixtures' Library, each open in its own Panel (the first leftmost), all
/// at `at`, their layouts settled.
fn launch_with(cx: &mut TestAppContext, name: &str, resources: &[Resource], at: &str) -> Across {
    let first = &resources[0].manifest.resource_id;
    let (mut session, lab) = support::session(name);
    for r in resources {
        support::add_resource(&mut session, &lab, r);
    }
    session.appearance.reduce_motion = true;
    let o = pane::open_session_in(cx, session, lab, first, at, HARNESS_WINDOW);
    let mut tabs = vec![(
        resources[0].manifest.abbreviation.clone(),
        o.tab,
        o.pane.clone(),
    )];
    for r in &resources[1..] {
        let id = &r.manifest.resource_id;
        let tab = o.shell.update(cx, |s, cx| {
            let tab = s
                .run("resource.open", &json!({ "id": id, "split": true }))
                .unwrap()["tab"]
                .as_u64()
                .unwrap();
            s.run("tab.go", &json!({ "tab": tab, "text": at })).unwrap();
            cx.notify();
            TabId(tab)
        });
        pane::frames(cx, o.handle, 2);
        let p = o.shell.read_with(cx, |s, _| s.pane(tab).unwrap().clone());
        tabs.push((r.manifest.abbreviation.clone(), tab, p));
    }
    settle_all(cx, &o, &tabs);
    Across { o, tabs }
}

fn settle_all(cx: &mut TestAppContext, o: &Open, tabs: &[(String, TabId, Entity<ReadingPane>)]) {
    for _ in 0..400 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        let busy = tabs.iter().any(|(_, _, p)| {
            p.read_with(cx, |p, _| {
                p.view().has_pending() || p.view().is_gliding() || p.filters().is_pending()
            })
        });
        if !busy {
            pane::frames(cx, o.handle, 1);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the panes never settled");
}

fn run(cx: &mut TestAppContext, a: &Across, id: &str, params: serde_json::Value) {
    pane::run(cx, &a.o, id, params);
    settle_all(cx, &a.o, &a.tabs);
}

/// Where a Bible Verse (own numbering) is drawn in a pane: its line rects in the window.
fn verse_rects(cx: &mut TestAppContext, pane: &Entity<ReadingPane>, verse: Verse) -> Vec<Rect> {
    pane.read_with(cx, |p, _| {
        let v = p.view();
        let (unit, start) = v.doc.verse_position(verse).unwrap();
        let range = v.doc.verse_range_at(unit, start).unwrap();
        let [ox, oy] = v.text_origin;
        let a = DocPos {
            unit,
            byte: range.start,
        };
        let b = DocPos {
            unit,
            byte: range.end,
        };
        let height = f32::from(p.bounds().size.height);
        range_rects(v, &[(a, b)], height)
            .remove(0)
            .into_iter()
            .map(|[x0, y0, x1, y1]| [ox + x0, oy + y0, ox + x1, oy + y1])
            .collect()
    })
}

fn palette(cx: &mut TestAppContext, a: &Across) -> TonePalette {
    m::palette(cx, &a.o)
}

/// Backgrounds painted in `color` in the pane of `title`.
fn painted_in(
    cx: &mut TestAppContext,
    a: &Across,
    title: &str,
    color: obs_engine::Rgb,
) -> Vec<Rect> {
    m::backgrounds(&m::layer_of(cx, a.pane(title)), color)
}

/// Margin marks painted in `color` in the pane of `title`.
fn margins_in(
    cx: &mut TestAppContext,
    a: &Across,
    title: &str,
    color: obs_engine::Rgb,
) -> Vec<Rect> {
    m::margins(&m::layer_of(cx, a.pane(title)), color)
}

/// Note markers in the pane of `title`.
fn notes_in(cx: &mut TestAppContext, a: &Across, title: &str) -> Vec<Rect> {
    m::layer_of(cx, a.pane(title))
        .notes
        .iter()
        .map(|n| m::rect(&n.bounds))
        .collect()
}

/// The Highlight rects of a pane are exactly its Verse's lines: one per line, the same
/// columns, within the line.
fn assert_verse_highlighted(
    cx: &mut TestAppContext,
    a: &Across,
    title: &str,
    verse: Verse,
    color: obs_engine::Rgb,
) {
    let lines = verse_rects(cx, a.pane(title), verse);
    let painted = painted_in(cx, a, title, color);
    assert!(!lines.is_empty(), "{title} {verse:?} is not in view");
    assert_eq!(
        painted.len(),
        lines.len(),
        "{title}: painted {painted:?} for the lines {lines:?}"
    );
    for line in &lines {
        assert!(
            painted.iter().any(|p| (p[0] - line[0]).abs() < 0.6
                && (p[2] - line[2]).abs() < 0.6
                && p[1] >= line[1] - 0.1
                && p[3] <= line[3] + 0.1),
            "{title}: line {line:?} of {verse:?} not covered by {painted:?}"
        );
    }
}

/// A pane's text column in the window: its left and right edges.
fn column(cx: &mut TestAppContext, pane: &Entity<ReadingPane>) -> (f32, f32) {
    pane.read_with(cx, |p, _| {
        let v = p.view();
        (v.text_origin[0], v.text_origin[0] + v.width())
    })
}

fn is_rtl(cx: &mut TestAppContext, pane: &Entity<ReadingPane>) -> bool {
    pane.read_with(cx, |p, _| p.view().doc.direction() == Direction::Rtl)
}

/// Marks beside a verse number sit in the column's margin (left of it in left-to-right
/// text, right of it in right-to-left text) on the line where the Verse starts, inside the
/// pane and clear of its scroll bar.
fn assert_in_margin(cx: &mut TestAppContext, a: &Across, title: &str, verse: Verse, mk: Rect) {
    let pane = a.pane(title).clone();
    let first = verse_rects(cx, &pane, verse)[0];
    let (left, right) = column(cx, &pane);
    let panel = pane.read_with(cx, |p, _| m::rect(&p.bounds()));
    if is_rtl(cx, &pane) {
        assert!(
            mk[0] >= right && mk[2] <= panel[2] - 10.0,
            "{title}: {mk:?} is not in the right margin of {left}..{right} in {panel:?}"
        );
    } else {
        assert!(
            mk[2] <= left && mk[0] >= panel[0],
            "{title}: {mk:?} is not in the left margin of {left}..{right} in {panel:?}"
        );
    }
    assert!(
        mk[1] >= first[1] - 0.1 && mk[3] <= first[3] + 0.1,
        "{title}: {mk:?} is not on the line of {verse:?} at {first:?}"
    );
}

/// One margin mark for the Verse: thin, just outside the text column, on the line of its
/// verse number.
fn assert_margin_mark(
    cx: &mut TestAppContext,
    a: &Across,
    title: &str,
    verse: Verse,
    color: obs_engine::Rgb,
) {
    let marks = margins_in(cx, a, title, color);
    assert_eq!(marks.len(), 1, "{title}: margin marks {marks:?}");
    let mk = marks[0];
    assert_in_margin(cx, a, title, verse, mk);
    let pane = a.pane(title).clone();
    let (left, right) = column(cx, &pane);
    let outside = if is_rtl(cx, &pane) {
        mk[0] - right
    } else {
        left - mk[2]
    };
    assert!(
        (0.0..6.0).contains(&outside),
        "{title}: {mk:?} is not just outside {left}..{right}"
    );
    assert!(mk[2] - mk[0] < 6.0 && mk[3] - mk[1] > 10.0, "{mk:?}");
}

/// The KJV Verse's bytes, as `annotation.highlight` params over `words` inside it (the whole
/// Verse when `None`).
fn kjv_selection(
    cx: &mut TestAppContext,
    a: &Across,
    verse: Verse,
    words: Option<&str>,
) -> serde_json::Value {
    a.pane("KJV").read_with(cx, |p, _| {
        let doc = &p.view().doc;
        let (unit, start) = doc.verse_position(verse).unwrap();
        let range = doc.verse_range_at(unit, start).unwrap();
        let text = &doc.units[unit].text;
        let (s, e) = match words {
            None => (range.start, range.end),
            Some(w) => {
                let at = range.start + text[range.clone()].find(w).unwrap();
                (at, at + w.len())
            }
        };
        json!({
            "resource": doc.manifest.resource_id,
            "start_unit": doc.units[unit].id.as_str(),
            "start": s,
            "end": e,
        })
    })
}

fn annotations(cx: &mut TestAppContext, a: &Across) -> Vec<obs_engine::Annotation> {
    a.o.shell
        .read_with(cx, |s, _| s.session().annotations(None).unwrap())
}

const FOUR: [&str; 4] = ["KJV", "WEB", "BSB", "TAGNT"];

#[gpui_kit::test]
fn a_kjv_highlight_of_john_3_16_shows_in_web_bsb_and_tagnt(cx: &mut TestAppContext) {
    let a = launch_with(cx, "across-jn316", &four_bibles(), "Jn 3:15");
    let yellow = m::built_in_color(&palette(cx, &a), "yellow");
    for t in FOUR {
        assert!(painted_in(cx, &a, t, yellow).is_empty(), "{t}");
    }
    // Triple-click selects the whole Verse; Alt+1 highlights it in yellow.
    let line = verse_rects(cx, a.pane("KJV"), jn(16))[0];
    let (x, y) = m::center(line);
    pane::multi_click(cx, &a.o, point(px(x), px(y)), 3);
    pane::press(cx, &a.o, "alt-1");
    settle_all(cx, &a.o, &a.tabs);
    let stored = annotations(cx, &a);
    assert_eq!(stored.len(), 1, "{stored:?}");
    let Some(Anchor::Passage { passage, origin }) = &stored[0].anchor else {
        panic!("{:?}", stored[0].anchor);
    };
    assert_eq!(*passage, Passage::verse(jn(16)));
    assert!(origin.as_ref().unwrap().whole_verses);

    // The whole of Jn 3:16, and nothing else, in all four Bibles.
    let mark = m::built_in_mark(&palette(cx, &a), "yellow");
    for t in FOUR {
        assert_verse_highlighted(cx, &a, t, jn(16), yellow);
        assert!(margins_in(cx, &a, t, mark).is_empty());
    }

    // View → Show Highlights hides them everywhere, and shows them again.
    run(cx, &a, "view.highlights", json!({}));
    for t in FOUR {
        assert!(
            painted_in(cx, &a, t, yellow).is_empty(),
            "{t} still highlighted"
        );
    }
    run(cx, &a, "view.highlights", json!({}));
    for t in FOUR {
        assert_verse_highlighted(cx, &a, t, jn(16), yellow);
    }

    // The Notebook's Show in text (View → Notebooks in text) hides them too.
    let notebook =
        a.o.shell
            .read_with(cx, |s, _| s.session().default_notebook().unwrap().id);
    run(cx, &a, "notebook.show_in_text", json!({ "id": notebook }));
    assert!(!a.o.shell.read_with(cx, |s, _| {
        s.session().default_notebook().unwrap().show_in_text
    }));
    for t in FOUR {
        assert!(
            painted_in(cx, &a, t, yellow).is_empty(),
            "{t} still highlighted"
        );
    }
    // Undo is a Notebook change like any other.
    run(cx, &a, "edit.undo", json!({}));
    for t in FOUR {
        assert_verse_highlighted(cx, &a, t, jn(16), yellow);
    }
    pane::close(cx, a.o);
}

#[gpui_kit::test]
fn a_partial_verse_highlight_shows_only_a_margin_mark_in_other_bibles(cx: &mut TestAppContext) {
    let a = launch_with(cx, "across-partial", &four_bibles(), "Jn 3:15");
    let p = palette(cx, &a);
    let params = kjv_selection(cx, &a, jn(16), Some("so loved the world"));
    let mut with_style = params.clone();
    with_style["style"] = json!("green");
    run(cx, &a, "annotation.highlight", with_style);
    let stored = annotations(cx, &a);
    assert!(
        !stored[0]
            .anchor
            .as_ref()
            .unwrap()
            .text_range()
            .unwrap()
            .whole_verses
    );
    let green = m::built_in_color(&p, "green");
    let green_mark = m::built_in_mark(&p, "green");
    // The KJV: exactly the words, no margin mark.
    let kjv = painted_in(cx, &a, "KJV", green);
    let words = m::union(&kjv);
    let first_line = verse_rects(cx, a.pane("KJV"), jn(16))[0];
    // "16 For God" comes before the words, on the same line.
    assert!(
        words[0] > first_line[0] + 10.0
            && words[1] >= first_line[1] - 0.1
            && words[3] <= first_line[3] + 0.1,
        "{kjv:?} vs {first_line:?}"
    );
    assert!(margins_in(cx, &a, "KJV", green_mark).is_empty());
    // The others: no green background, one green margin mark beside the 16.
    for t in ["WEB", "BSB", "TAGNT"] {
        assert!(
            painted_in(cx, &a, t, green).is_empty(),
            "{t} has a background"
        );
        assert_margin_mark(cx, &a, t, jn(16), green_mark);
    }

    // A Note made in the KJV: its marker at the end of its words there, at the verse number
    // elsewhere (outside the margin mark), previewed on hover.
    let mut note = params;
    note["body"] = json!("Agape, God's love");
    run(cx, &a, "annotation.note", note);
    for t in ["WEB", "BSB", "TAGNT"] {
        let markers = notes_in(cx, &a, t);
        assert_eq!(markers.len(), 1, "{t}: {markers:?}");
        let mk = margins_in(cx, &a, t, green_mark)[0];
        assert!(markers[0][2] <= mk[0], "{t}: {markers:?} vs {mk:?}");
        let first = verse_rects(cx, a.pane(t), jn(16))[0];
        assert!(markers[0][1] >= first[1] - 0.1 && markers[0][3] <= first[3]);
    }
    let n = notes_in(cx, &a, "WEB")[0];
    let (x, y) = m::center(n);
    pane::pointer_move(cx, &a.o, point(px(x), px(y)));
    pane::frames(cx, a.o.handle, 2);
    assert!(
        pane::shows(cx, &a.o, "Agape, God's love"),
        "{:?}",
        pane::labels(cx, &a.o)
    );
    // Beside a verse number it only previews, as in egui: a click opens nothing.
    pane::click(cx, &a.o, point(px(x), px(y)));
    let notes_open = a.o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .tabs()
            .any(|t| t.kind == obs_engine::TabKind::Tool(obs_engine::Tool::Notes))
    });
    assert!(!notes_open, "a click on the WEB's marker opened the Note");

    // In the dark tone the marks take that tone's colours (#21).
    run(cx, &a, "view.page_tone", json!({ "value": "dark" }));
    let dark = TonePalette::DARK;
    for t in ["WEB", "BSB", "TAGNT"] {
        assert_margin_mark(cx, &a, t, jn(16), m::built_in_mark(&dark, "green"));
    }
    assert_eq!(
        painted_in(cx, &a, "KJV", m::built_in_color(&dark, "green")).len(),
        kjv.len()
    );
    pane::close(cx, a.o);
}

#[gpui_kit::test]
fn an_annotation_on_hebrew_numbered_ps_51_3_maps_to_standard_ps_51_1(cx: &mut TestAppContext) {
    let resources = vec![hebrew_numbered(), english("x-kjv", "KJV", JOHN_KJV)];
    let a = launch_with(cx, "across-ps51", &resources, "Ps 51:1");
    let p = palette(cx, &a);
    let yellow = m::built_in_color(&p, "yellow");
    // Highlight Ps 51:3 as the Hebrew-numbered Bible numbers it, whole.
    let params = a.pane("HPSA").read_with(cx, |pn, _| {
        let doc = &pn.view().doc;
        let (unit, start) = doc.verse_position(ps(3)).unwrap();
        let range = doc.verse_range_at(unit, start).unwrap();
        json!({ "resource": "x-hpsa", "start_unit": doc.units[unit].id.as_str(),
                "start": range.start, "end": range.end })
    });
    run(cx, &a, "annotation.highlight", params);
    let stored = annotations(cx, &a);
    assert_eq!(
        stored[0].anchor.as_ref().unwrap().passage(),
        Some(Passage::verse(ps(1))),
        "Hebrew Ps 51:3 is Standard Ps 51:1"
    );
    assert_verse_highlighted(cx, &a, "HPSA", ps(3), yellow);
    assert_verse_highlighted(cx, &a, "KJV", ps(1), yellow);

    // The other way: a few words of KJV Ps 51:2 are a margin mark at Hebrew 51:4.
    run(cx, &a, "edit.undo", json!({}));
    let params = kjv_selection(cx, &a, ps(2), Some("cleanse me"));
    run(cx, &a, "annotation.highlight", params);
    assert_eq!(
        annotations(cx, &a)[0].anchor.as_ref().unwrap().passage(),
        Some(Passage::verse(ps(2)))
    );
    assert!(painted_in(cx, &a, "HPSA", yellow).is_empty());
    assert_margin_mark(cx, &a, "HPSA", ps(4), m::built_in_mark(&p, "yellow"));
    // And a Note on the KJV's 51:1 shows at the Hebrew 51:3.
    run(cx, &a, "edit.undo", json!({}));
    run(
        cx,
        &a,
        "annotation.note",
        json!({ "body": "Miserere", "passage": "Ps 51:1" }),
    );
    let markers = notes_in(cx, &a, "HPSA");
    assert_eq!(markers.len(), 1, "{markers:?}");
    let first = verse_rects(cx, a.pane("HPSA"), ps(3))[0];
    assert!(markers[0][2] <= first[0] && markers[0][1] >= first[1] - 0.1);
    pane::close(cx, a.o);
}

/// Real paragraphed Bibles (the WEB, the BSB) start most verses mid-line, right after the
/// previous verse's last word. Marks for a verse number go in the margin on the number's
/// line, not over that word; a partial Highlight over several Verses marks each of them.
#[gpui_kit::test]
fn marks_in_a_paragraphed_bible_sit_on_the_verse_numbers_line(cx: &mut TestAppContext) {
    let john: Vec<(Verse, &str)> = (15..=17)
        .map(|n| (jn(n), JOHN_BSB[n as usize - 15]))
        .collect();
    let resources = vec![
        english("x-kjv", "KJV", JOHN_KJV),
        paragraphed_bible("x-bsb", "BSB", &john, Direction::Ltr),
    ];
    let a = launch_with(cx, "across-paragraphed", &resources, "Jn 3:15");
    let bsb = a.pane("BSB").clone();
    let (left, _) = column(cx, &bsb);
    // The 16 comes mid-line, after the end of 15.
    let first = verse_rects(cx, &bsb, jn(16))[0];
    assert!(first[0] > left + 20.0, "16 starts its line: {first:?}");
    // Part of the KJV's 3:16, through part of 3:17.
    let mut params = kjv_selection(cx, &a, jn(16), Some("so loved the world"));
    params["end"] = kjv_selection(cx, &a, jn(17), Some("condemn the world"))["end"].clone();
    params["style"] = json!("green");
    run(cx, &a, "annotation.highlight", params);
    let stored = annotations(cx, &a);
    let anchor = stored[0].anchor.as_ref().unwrap();
    assert_eq!(
        anchor.passage(),
        Some(Passage::new(jn(16), jn(17)).unwrap())
    );
    assert!(!anchor.text_range().unwrap().whole_verses);
    let p = palette(cx, &a);
    let green = m::built_in_mark(&p, "green");
    assert!(painted_in(cx, &a, "BSB", m::built_in_color(&p, "green")).is_empty());
    let mut marks = margins_in(cx, &a, "BSB", green);
    assert_eq!(marks.len(), 2, "{marks:?}");
    marks.sort_by(|x, y| x[1].total_cmp(&y[1]));
    assert_in_margin(cx, &a, "BSB", jn(16), marks[0]);
    assert_in_margin(cx, &a, "BSB", jn(17), marks[1]);
    // Never over the words before the verse number.
    let before = verse_rects(cx, &bsb, jn(15));
    let intersects = |x: &Rect, y: &Rect| x[0] < y[2] && y[0] < x[2] && x[1] < y[3] && y[1] < x[3];
    for mk in &marks {
        assert!(
            !before.iter().any(|r| intersects(r, mk)),
            "{mk:?} over {before:?}"
        );
    }

    // A Note on 3:16 from elsewhere: its marker on the 16's line too, outside the mark.
    run(
        cx,
        &a,
        "annotation.note",
        json!({ "body": "Agape", "passage": "Jn 3:16" }),
    );
    let markers = notes_in(cx, &a, "BSB");
    assert_eq!(markers.len(), 1, "{markers:?}");
    assert_in_margin(cx, &a, "BSB", jn(16), markers[0]);
    assert!(markers[0][2] <= marks[0][0], "{markers:?} vs {marks:?}");
    assert!(!before.iter().any(|r| intersects(r, &markers[0])));
    pane::close(cx, a.o);
}

/// In a right-to-left Bible (the TAHOT) the marks go in the margin right of the column, on
/// the verse number's line, and stay inside the pane, clear of its scroll bar.
#[gpui_kit::test]
fn marks_in_a_right_to_left_bible_stay_inside_the_pane(cx: &mut TestAppContext) {
    let gn = |n| Verse::new(Book::Genesis, 1, n);
    let kjv = bible(
        "x-kjv",
        "KJV",
        &[
            (
                gn(1),
                "In the beginning God created the heaven and the earth.",
            ),
            (
                gn(2),
                "And the earth was without form, and void; and darkness was upon the face of the deep. And the Spirit of God moved upon the face of the waters.",
            ),
            (
                gn(3),
                "And God said, Let there be light: and there was light.",
            ),
        ],
        None,
        &[],
    );
    let mut hebrew = paragraphed_bible(
        "x-heb",
        "HEB",
        &[
            (gn(1), "בְּרֵאשִׁית בָּרָא אֱלֹהִים אֵת הַשָּׁמַיִם וְאֵת הָאָרֶץ׃"),
            (
                gn(2),
                "וְהָאָרֶץ הָיְתָה תֹהוּ וָבֹהוּ וְחֹשֶׁךְ עַל־פְּנֵי תְהוֹם וְרוּחַ אֱלֹהִים מְרַחֶפֶת עַל־פְּנֵי הַמָּיִם׃",
            ),
            (gn(3), "וַיֹּאמֶר אֱלֹהִים יְהִי אוֹר וַיְהִי־אוֹר׃"),
        ],
        Direction::Rtl,
    );
    hebrew.manifest.language = "hbo".into();
    let a = launch_with(cx, "across-rtl", &[kjv, hebrew], "Gen 1:1");
    let heb = a.pane("HEB").clone();
    let (_, right) = column(cx, &heb);
    // Its first line's rect reaches the column's right edge.
    let first = verse_rects(cx, &heb, gn(2))[0];
    assert!(first[2] > right - 1.0, "1:2 starts its line: {first:?}");

    let params = a.pane("KJV").read_with(cx, |p, _| {
        let doc = &p.view().doc;
        let (unit, start) = doc.verse_position(gn(2)).unwrap();
        let range = doc.verse_range_at(unit, start).unwrap();
        let at = range.start + doc.units[unit].text[range].find("without form").unwrap();
        json!({ "resource": "x-kjv", "start_unit": doc.units[unit].id.as_str(),
                "start": at, "end": at + 12 })
    });
    run(cx, &a, "annotation.highlight", params);
    run(
        cx,
        &a,
        "annotation.note",
        json!({ "body": "Tohu wa-bohu", "passage": "Gen 1:2" }),
    );
    let p = palette(cx, &a);
    let yellow = m::built_in_mark(&p, "yellow");
    assert_margin_mark(cx, &a, "HEB", gn(2), yellow);
    let mk = margins_in(cx, &a, "HEB", yellow)[0];
    let markers = notes_in(cx, &a, "HEB");
    assert_eq!(markers.len(), 1, "{markers:?}");
    assert_in_margin(cx, &a, "HEB", gn(2), markers[0]);
    // Laid outward from the column: the Note's marker right of the margin mark.
    assert!(markers[0][0] >= mk[2], "{markers:?} vs {mk:?}");
    // Hovering it previews the Note.
    let (x, y) = m::center(markers[0]);
    pane::pointer_move(cx, &a.o, point(px(x), px(y)));
    pane::frames(cx, a.o.handle, 2);
    assert!(
        pane::shows(cx, &a.o, "Tohu wa-bohu"),
        "{:?}",
        pane::labels(cx, &a.o)
    );
    pane::close(cx, a.o);
}

/// Text-range anchors show only in their own Resource: an Unmapped verse's Highlight, or one
/// in a Commentary, never reaches another Bible. (The marks pipeline itself.)
#[test]
fn text_range_anchors_show_only_in_their_resource() {
    let kjv = ReadingDoc::from_resource(english("kjv", "KJV", JOHN_KJV));
    let web = ReadingDoc::from_resource(english("web", "WEB", JOHN_WEB));
    let unit = kjv.verses[0].unit.clone();
    let text = &kjv.units.iter().find(|u| u.id == unit).unwrap().text;
    let range = obs_engine::TextRange {
        resource_id: "kjv".into(),
        unit: unit.clone(),
        start: 0,
        end: 4,
        quote: text[..4].into(),
        prefix: String::new(),
        suffix: text[4..20].into(),
        content_hash: kjv.manifest.content_hash.clone(),
        native_ref: Some("Ps.51.1".into()),
        whole_verses: false,
        orphaned: false,
        checked_hash: None,
    };
    let a = obs_engine::Annotation {
        id: "a".into(),
        notebook_id: "n".into(),
        content: Content::Highlight {
            style: "blue".into(),
        },
        anchor: Some(Anchor::TextRange { range }),
        created_at: 1,
        modified_at: 1,
    };
    let looks = HighlightLooks::built_in();
    assert_eq!(marks_for(&kjv, std::slice::from_ref(&a), &looks).len(), 1);
    assert!(marks_for(&web, &[a], &looks).is_empty());
}
