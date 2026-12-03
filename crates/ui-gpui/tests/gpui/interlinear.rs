//! Interlinear lines in GPUI Bible Tabs (#143, #243, #382): the Tab header's toggle and line
//! picker, Greek Lemmas under KJV John 3:16, glosses under TAHOT Genesis 1:1 right to left,
//! the Current location kept across toggles, a click on a line opening the right-click menu of
//! its whole (even multiword) Tagged word, selecting and copying the lines (which Annotations
//! never anchor to), a replaced Lexicon looked up again, the built-in Strong's index and the
//! hint for an empty line. Each test names the egui test it ports
//! (`crates/ui-egui/src/interlinear_tests.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::sync::Arc;

use gpui_kit::{AppContext as _, Entity, TestAppContext, point, px};
use obs_engine::{InterlinearLine, TabId, TabKind};
use obs_layout::{LaidBlock, LaidCell};
use obs_reading::DocPos;
use obs_scripture::{Book, Verse};
use obs_ui_gpui::reading::ReadingPane;
use serde_json::json;
use support::marks as m;
use support::pane::{self, Open};

/// The Greek Lemmas of the KJV John 3:16 words checked below, as a Lexicon gives them.
const JOHN_3_16_LEMMAS: &[(&str, &str, &str)] = &[
    ("For", "G1063", "γάρ"),
    ("God", "G2316", "θεός"),
    ("so", "G3779", "οὕτω"),
    ("loved", "G25", "ἀγαπάω"),
    ("world", "G2889", "κόσμος"),
    ("that", "G5620", "ὥστε"),
    ("he gave", "G1325", "δίδωμι"),
    ("his", "G846", "αὐτός"),
    ("only begotten", "G3439", "μονογενής"),
    ("Son", "G5207", "υἱός"),
];

fn greek_lexicon(revision: u32, g25: (&str, &str)) -> obs_model::Resource {
    let entries: Vec<(&str, &str, &str)> = JOHN_3_16_LEMMAS
        .iter()
        .map(|(_, n, lemma)| {
            if *n == "G25" {
                (*n, g25.0, g25.1)
            } else {
                (*n, *lemma, "a gloss")
            }
        })
        .collect();
    let mut r = obs_engine::testing::lexicon("greek", "GRK", &entries);
    r.manifest.revision = revision;
    r
}

/// A library of KJV John with Strong's numbers, TAHOT Genesis 1:1 and a Greek Lexicon with the
/// John 3:16 Lemmas only; `id` open at `reference`.
fn setup(cx: &mut TestAppContext, name: &str, id: &str, reference: &str) -> Open {
    setup_with(
        cx,
        name,
        &[
            obs_engine::testing::kjv_john(),
            obs_engine::testing::bibles::tahot(),
            greek_lexicon(1, ("ἀγαπάω", "a gloss")),
        ],
        id,
        reference,
    )
}

fn setup_with(
    cx: &mut TestAppContext,
    name: &str,
    resources: &[obs_model::Resource],
    id: &str,
    reference: &str,
) -> Open {
    let (mut session, lab) = support::session(name);
    support::only(&mut session, &lab, resources);
    session.appearance.reduce_motion = true;
    pane::open_session(cx, session, lab, id, reference)
}

/// Run `tab.interlinear` on the Tab and let its text lay out again.
fn lines(cx: &mut TestAppContext, o: &Open, params: serde_json::Value) {
    pane::run(cx, o, "tab.interlinear", params);
    pane::settle(cx, o);
}

fn interlinear(cx: &mut TestAppContext, o: &Open) -> Option<Arc<obs_reading::InterlinearSource>> {
    o.pane.read_with(cx, |p, _| p.view().interlinear().cloned())
}

/// Unit bytes of a Verse's text (in unit 0).
fn verse_range(cx: &mut TestAppContext, o: &Open, verse: Verse) -> std::ops::Range<usize> {
    o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        let (unit, byte) = doc.verse_position(verse).unwrap();
        assert_eq!(unit, 0);
        doc.verse_range_at(unit, byte).unwrap()
    })
}

/// The laid-out block holding unit bytes `at` of the pane, with its top (viewport y).
fn block_at(
    pane: &Entity<ReadingPane>,
    cx: &mut TestAppContext,
    unit: usize,
    at: usize,
) -> (f32, Arc<LaidBlock>) {
    pane.read_with(cx, |p, _| {
        let v = p.view();
        let height = f32::from(p.bounds().size.height);
        v.laid_in_view(height)
            .into_iter()
            .find(|(i, _, _)| {
                let b = &v.doc.blocks[*i];
                b.unit == unit && b.source.range.contains(&at)
            })
            .map(|(_, top, laid)| (top, laid))
            .expect("the block is laid out in view")
    })
}

/// Unit bytes of `word` (the first match at or after byte `from`) in unit 0.
fn word_range(
    cx: &mut TestAppContext,
    o: &Open,
    word: &str,
    from: usize,
) -> std::ops::Range<usize> {
    o.pane.read_with(cx, |p, _| {
        let text = &p.view().doc.units[0].text;
        let at = text[from..].find(word).unwrap() + from;
        at..at + word.len()
    })
}

/// The interlinear cell of row `row` under the Tagged word at unit bytes `word`.
fn cell(laid: &LaidBlock, word: &std::ops::Range<usize>, row: usize) -> LaidCell {
    laid.cells
        .iter()
        .find(|c| c.word == *word && c.row == row)
        .cloned()
        .unwrap_or_else(|| panic!("no row {row} under {word:?}"))
}

/// The word's text box `[x0, y0, x1, y1]`, relative to the text's left edge and the viewport:
/// its own glyphs (not the verse number anchored at its first byte).
fn word_box(cx: &mut TestAppContext, o: &Open, word: &std::ops::Range<usize>) -> [f32; 4] {
    let (top, laid) = block_at(&o.pane, cx, 0, word.start);
    let mut out: Option<[f32; 4]> = None;
    for line in &laid.lines {
        for item in &line.items {
            for (bytes, x0, x1) in item.clusters() {
                if let Some(obs_layout::UnitPos::Text(b)) = laid.to_unit(bytes.start)
                    && word.contains(&b)
                {
                    let r = [x0, top + line.top, x1, top + line.text_bottom];
                    out = Some(match out {
                        None => r,
                        Some(o) => {
                            assert_eq!(o[1], r[1], "{word:?} is on one line");
                            [o[0].min(x0), o[1], o[2].max(x1), o[3]]
                        }
                    });
                }
            }
        }
    }
    out.unwrap_or_else(|| panic!("{word:?} is not laid out"))
}

/// Where a cell is in the window.
fn cell_spot(
    cx: &mut TestAppContext,
    o: &Open,
    top: f32,
    c: &LaidCell,
) -> gpui_kit::Point<gpui_kit::Pixels> {
    let [ox, oy] = o.pane.read_with(cx, |p, _| p.view().text_origin);
    point(
        px(ox + c.x + c.width / 2.0),
        px(oy + top + (c.top + c.bottom) / 2.0),
    )
}

/// Click the Tab's header control labelled `label` (`Interlinear`, `Choose the interlinear
/// lines`).
fn click_header(cx: &mut TestAppContext, o: &Open, tab: TabId, label: &str, id: &str) {
    let at = cx
        .update_window(o.handle, |_, window, cx| {
            use support::Driver;
            window.frame(cx);
            let path = format!("NamedInteger(\"{id}\", {})", tab.0);
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some(label) && format!("{:?}", e.path()).contains(&path))
                .unwrap_or_else(|| panic!("no {label:?} in {tab:?}'s header"))
                .bounds()
                .center()
        })
        .unwrap();
    pane::click(cx, o, at);
    pane::settle(cx, o);
}

fn menu_open(cx: &mut TestAppContext, o: &Open) -> bool {
    o.shell.read_with(cx, |s, _| s.context_menu().is_some())
}

#[gpui_kit::test]
fn kjv_john_3_16_shows_greek_lemmas_under_its_english_words_aligned(cx: &mut TestAppContext) {
    let o = setup(cx, "interlinear-kjv", "kjv", "Jn 3:16");
    assert!(interlinear(cx, &o).is_none());
    // The Tab header's toggle turns the lines on: the reverse interlinear's default lines,
    // the Greek word and its Gloss without the number (#243).
    click_header(cx, &o, o.tab, "Interlinear", "interlinear");
    let source = interlinear(cx, &o).expect("lines shown");
    assert_eq!(
        source.lines,
        [
            InterlinearLine::Lemma,
            InterlinearLine::Transliteration,
            InterlinearLine::Gloss
        ]
    );
    let verse = verse_range(cx, &o, Verse::new(Book::John, 3, 16));
    let (top, laid) = block_at(&o.pane, cx, 0, verse.start);
    let mut from = verse.start;
    let mut last_x = (usize::MAX, f32::MIN);
    for (word, _, lemma) in JOHN_3_16_LEMMAS {
        let range = word_range(cx, &o, word, from);
        from = range.end;
        let [x0, y0, x1, y1] = word_box(cx, &o, &range);
        let lemma_cell = cell(&laid, &range, 0);
        assert_eq!(lemma_cell.text, *lemma, "under {word}");
        assert_eq!(cell(&laid, &range, 2).text, "a gloss", "under {word}");
        assert!(!cell(&laid, &range, 1).text.is_empty(), "under {word}");
        for row in 0..3 {
            let c = cell(&laid, &range, row);
            let centre = c.x + c.width / 2.0;
            assert!(
                (centre - (x0 + x1) / 2.0).abs() < 1.0,
                "row {row} under {word}: {centre} vs {x0}..{x1}"
            );
            assert!(
                top + c.top >= y1 - 0.5,
                "row {row} under {word} is below it"
            );
            if c.line == last_x.0 {
                assert!(
                    c.x >= last_x.1 - 0.01,
                    "{word}'s column overlaps the one before: row {row} {} at {} vs {}",
                    c.text,
                    c.x,
                    last_x.1
                );
            }
        }
        assert!(y0 < top + lemma_cell.top);
        last_x = (
            lemma_cell.line,
            (0..3)
                .map(|row| {
                    let c = cell(&laid, &range, row);
                    c.x + c.width
                })
                .fold(x1, f32::max),
        );
    }
    // The Greek is painted in the interlinear colour.
    let colour = m::palette(cx, &o).color(obs_layout::ColorRole::Interlinear);
    assert!(
        m::glyph_colors().iter().any(|(_, c)| *c == colour),
        "no interlinear glyphs painted"
    );
    // The lines menu (⏷) picks the lines: adding the Strong's number puts it in its place,
    // above the Gloss.
    click_header(
        cx,
        &o,
        o.tab,
        "Choose the interlinear lines",
        "interlinear-lines",
    );
    assert!(
        pane::shows(cx, &o, "Interlinear lines"),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::click_label(cx, &o, "Strong's number");
    pane::settle(cx, &o);
    let source = interlinear(cx, &o).unwrap();
    assert_eq!(source.lines[2], InterlinearLine::Strongs);
    let (_, laid) = block_at(&o.pane, cx, 0, verse.start);
    let loved = word_range(cx, &o, "loved", verse.start);
    assert_eq!(cell(&laid, &loved, 2).text, "G25");
    assert_eq!(cell(&laid, &loved, 3).text, "a gloss");
    // And off again: no lines.
    pane::press(cx, &o, "escape");
    click_header(cx, &o, o.tab, "Interlinear", "interlinear");
    assert!(interlinear(cx, &o).is_none());
    let (_, laid) = block_at(&o.pane, cx, 0, verse.start);
    assert!(laid.cells.is_empty());
    pane::close(cx, o);
}

#[gpui_kit::test]
fn tahot_genesis_1_1_shows_glosses_right_to_left_under_the_hebrew(cx: &mut TestAppContext) {
    let o = setup(cx, "interlinear-tahot", "tahot", "Gn 1:1");
    // Hebrew's interlinear: Gloss first, then the transliteration.
    click_header(cx, &o, o.tab, "Interlinear", "interlinear");
    let source = interlinear(cx, &o).expect("lines shown");
    assert_eq!(
        source.lines,
        [InterlinearLine::Gloss, InterlinearLine::Transliteration]
    );
    let doc = o.pane.read_with(cx, |p, _| Arc::clone(&p.view().doc));
    let verse = verse_range(cx, &o, Verse::new(Book::Genesis, 1, 1));
    let (_, laid) = block_at(&o.pane, cx, 0, verse.start);
    let words: Vec<std::ops::Range<usize>> = obs_layout::tagged_words(
        &doc.units[0],
        &obs_layout::BlockSource {
            kind: obs_layout::BlockKind::Plain,
            range: verse.clone(),
        },
    )
    .into_iter()
    .map(|(r, _)| r)
    .collect();
    assert_eq!(words.len(), 7, "Gen 1:1 has seven words");
    let glosses: Vec<String> = words.iter().map(|w| cell(&laid, w, 0).text).collect();
    assert_eq!(
        glosses,
        [
            "in beginning",
            "he created",
            "God",
            "<obj.>",
            "the heavens",
            "and <obj.>",
            "the earth"
        ]
    );
    // Right to left: each word's column is left of the one before, and the English inside a
    // cell still reads left to right.
    let mut right = (usize::MAX, f32::MAX);
    for w in &words {
        let [x0, _, x1, _] = word_box(cx, &o, w);
        let c = cell(&laid, w, 0);
        assert!(
            (c.x + c.width / 2.0 - (x0 + x1) / 2.0).abs() < 1.0,
            "the gloss is centred under its word"
        );
        if c.line == right.0 {
            assert!(c.x + c.width <= right.1 + 0.5, "{} is out of order", c.text);
        }
        right = (c.line, c.x);
        assert!(
            c.items.iter().all(|i| !i.rtl),
            "{} reads left to right",
            c.text
        );
        assert!(!cell(&laid, w, 1).text.is_empty(), "a transliteration");
    }
    pane::close(cx, o);
}

/// The egui test opens the bench's synthetic Bible (Genesis to Deuteronomy); here the
/// fixtures' tagged Psalm 119 (60 paragraphs, each with a Tagged word) at its 30th Verse.
#[gpui_kit::test]
fn toggling_and_picking_lines_keeps_the_current_location(cx: &mut TestAppContext) {
    let o = setup_with(
        cx,
        "interlinear-keep",
        &[support::tagged_psalm_119()],
        "tagged-psalm",
        "Ps 119:30",
    );
    let here = Verse::new(Book::Psalms, 119, 30);
    let current =
        |cx: &mut TestAppContext| o.pane.update(cx, |p, _| p.view_mut().current_location());
    assert_eq!(current(cx), Some(here));
    let tab = o.tab;
    for params in [
        json!({ "tab": tab.0, "on": true }),
        json!({ "tab": tab.0, "line": "gloss" }),
        json!({ "tab": tab.0, "line": "lemma", "shown": false }),
        json!({ "tab": tab.0, "on": false }),
        json!({ "tab": tab.0 }),
    ] {
        lines(cx, &o, params.clone());
        assert_eq!(current(cx), Some(here), "after {params}");
        let history = o.shell.read_with(cx, |s, _| {
            s.session().workspace.tab(tab).unwrap().history.current()
        });
        assert_eq!(history, Some(here), "after {params}");
    }
    assert!(interlinear(cx, &o).is_some());
    pane::close(cx, o);
}

/// Review of #382: a wide KJV Tab's header shows its controls in egui's order (egui lays
/// `resource_controls` out right to left, the lines menu after Interlinear): the parallel
/// resources' dropdown, Interlinear, the lines menu (⌄), Filters, Aa, then the Favorites star
/// and ⋯ (#397); Tab follows them.
#[gpui_kit::test]
fn the_header_controls_follow_egui_order_parallel_interlinear_lines_filters_aa(
    cx: &mut TestAppContext,
) {
    let o = setup(cx, "interlinear-header-order", "kjv", "Jn 3:16");
    let title = o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(o.tab).unwrap().title.clone()
    });
    let order = [
        obs_ui_gpui::workspace::parallel_labels("Bibles")[1].clone(),
        "Interlinear".to_string(),
        "Choose the interlinear lines".to_string(),
        obs_ui_gpui::filters::FILTERS_IN_TAB.to_string(),
        // The egui `text_size_button`'s name (#396).
        obs_ui_gpui::text_size::aa_name(&title),
        // Then the Favorites star and the Tab menu, as egui's right-to-left `tab_menu`,
        // `favorite_star`, `text_size_button` (#397).
        obs_ui_gpui::favorites::star_label(None, &title),
        format!("More for {title}"),
    ];
    let lefts: Vec<f32> = cx
        .update_window(o.handle, |_, window, cx| {
            use support::Driver;
            window.frame(cx);
            order
                .iter()
                .map(|l| f32::from(window.find_by_label(l).bounds().left()))
                .collect()
        })
        .unwrap();
    assert!(
        lefts.windows(2).all(|w| w[0] < w[1]),
        "left to right {order:?}: {lefts:?}"
    );
    pane::tab_to(cx, &o, "Interlinear");
    for label in &order[2..] {
        pane::press(cx, &o, "tab");
        assert_eq!(pane::focused_label(cx, &o).as_deref(), Some(label.as_str()));
    }
    pane::close(cx, o);
}

/// Review of #382: as egui syncs only the panes it draws, a Bible Tab behind another in its
/// Panel builds no lines (reads no Lexicon) until it is shown.
#[gpui_kit::test]
fn a_tab_behind_another_builds_its_interlinear_lines_only_when_shown(cx: &mut TestAppContext) {
    let o = setup(cx, "interlinear-behind", "kjv", "Jn 3:16");
    // TAHOT in a new Tab of the same Panel: the KJV goes behind it.
    o.shell.update(cx, |s, cx| {
        s.run("resource.open", &json!({ "id": "tahot" })).unwrap();
        cx.notify();
    });
    pane::settle(cx, &o);
    lines(cx, &o, json!({ "tab": o.tab.0, "on": true }));
    pane::frames(cx, o.handle, 3);
    assert!(
        interlinear(cx, &o).is_none(),
        "behind TAHOT, the KJV's lines wait"
    );
    pane::click_label(cx, &o, "KJV");
    pane::settle(cx, &o);
    assert!(
        interlinear(cx, &o).is_some(),
        "shown, the KJV has its lines"
    );
    pane::close(cx, o);
}

#[gpui_kit::test]
fn clicking_an_interlinear_line_opens_the_words_right_click_menu(cx: &mut TestAppContext) {
    let o = setup(cx, "interlinear-click", "kjv", "Jn 3:16");
    lines(cx, &o, json!({ "tab": o.tab.0, "on": true }));
    let verse = verse_range(cx, &o, Verse::new(Book::John, 3, 16));
    let loved = word_range(cx, &o, "loved", verse.start);
    let (top, laid) = block_at(&o.pane, cx, 0, verse.start);
    let spot = cell_spot(cx, &o, top, &cell(&laid, &loved, 2));
    pane::click(cx, &o, spot);
    assert!(menu_open(cx, &o), "the menu opened");
    let targets = o
        .shell
        .read_with(cx, |s, _| s.context_menu().unwrap().targets.clone());
    assert_eq!(targets.selection.as_deref(), Some("loved"));
    let word = targets.word.as_ref().expect("the Tagged word");
    assert_eq!(word.lemma.as_deref(), Some("ἀγαπάω"));
    assert_eq!(word.strongs.to_string(), "G25");
    assert!(targets.verse.is_some(), "and its Verse");
    // The word is what the menu acts on.
    let (a, b) = o.pane.read_with(cx, |p, _| {
        let v = p.view();
        v.selection.unwrap().range(&v.doc)
    });
    assert_eq!((a.byte, b.byte), (loved.start, loved.end));
    pane::close(cx, o);
}

/// A cell stands for its whole Tagged word: a click under "he gave" (one Strong's number on
/// two English words) makes the menu act on "he gave", not on "he".
#[gpui_kit::test]
fn clicking_the_line_under_a_multiword_tagged_word_acts_on_the_whole_word(cx: &mut TestAppContext) {
    let o = setup(cx, "interlinear-multiword", "kjv", "Jn 3:16");
    lines(cx, &o, json!({ "tab": o.tab.0, "on": true }));
    let verse = verse_range(cx, &o, Verse::new(Book::John, 3, 16));
    for (n, (words, strongs, lemma)) in [
        ("he gave", "G1325", "δίδωμι"),
        ("only begotten", "G3439", "μονογενής"),
    ]
    .into_iter()
    .enumerate()
    {
        let word = word_range(cx, &o, words, verse.start);
        let (top, laid) = block_at(&o.pane, cx, 0, word.start);
        assert_eq!(cell(&laid, &word, 0).text, lemma);
        let spot = cell_spot(cx, &o, top, &cell(&laid, &word, 2));

        // The menu: the whole Tagged word is the selection, with its Strong's number.
        pane::click(cx, &o, spot);
        assert!(menu_open(cx, &o), "the menu opened");
        let targets = o
            .shell
            .read_with(cx, |s, _| s.context_menu().unwrap().targets.clone());
        assert_eq!(targets.selection.as_deref(), Some(words));
        let w = targets.word.as_ref().unwrap();
        assert_eq!(w.lemma.as_deref(), Some(lemma));
        assert_eq!(w.strongs.to_string(), strongs);
        let (a, b) = o.pane.read_with(cx, |p, _| {
            let v = p.view();
            v.selection.unwrap().range(&v.doc)
        });
        assert_eq!((a.byte, b.byte), (word.start, word.end), "{words}");

        // Copy from the menu's Selection: the whole word, its lines, then the reference.
        let title = format!("Selection: “{words}”");
        pane::click_label(cx, &o, &title);
        pane::click_label(cx, &o, "Copy");
        let copied = pane::clipboard(cx).unwrap_or_default();
        let rows: Vec<&str> = copied.lines().collect();
        assert_eq!(rows[0], words, "{copied}");
        let row = format!("{words}\t{lemma}\t");
        assert!(rows.iter().any(|l| l.starts_with(&row)), "{copied}");
        assert!(
            rows[1..]
                .iter()
                .all(|l| !l.starts_with("he\t") && !l.starts_with("only\t"))
        );
        assert_eq!(rows.last(), Some(&"John 3:16 (KJV)"), "{copied}");

        // A Highlight from the menu anchors on the whole word.
        pane::click(cx, &o, spot);
        pane::click_label(cx, &o, &title);
        pane::click_label(cx, &o, "Yellow");
        let stored = o
            .shell
            .read_with(cx, |s, _| s.session().annotations(None).unwrap());
        assert_eq!(stored.len(), n + 1);
        let range = stored
            .iter()
            .filter_map(|a| a.anchor.as_ref()?.text_range())
            .find(|r| r.start as usize == word.start)
            .unwrap_or_else(|| panic!("no Highlight on {words}"));
        assert_eq!(range.end as usize, word.end);
        assert_eq!(range.quote, words);
    }
    pane::close(cx, o);
}

#[gpui_kit::test]
fn interlinear_lines_are_selected_and_copied_with_their_words_but_never_anchored(
    cx: &mut TestAppContext,
) {
    let o = setup(cx, "interlinear-copy", "kjv", "Jn 3:16");
    lines(cx, &o, json!({ "tab": o.tab.0, "on": true }));
    let verse = verse_range(cx, &o, Verse::new(Book::John, 3, 16));
    let first = word_range(cx, &o, "For", verse.start);
    let loved = word_range(cx, &o, "loved", verse.start);
    let (top, laid) = block_at(&o.pane, cx, 0, verse.start);
    // Drag along the Lemma line, from under "loved" back to just left of "For".
    let from = cell(&laid, &first, 0);
    let to = cell(&laid, &loved, 0);
    let [ox, oy] = o.pane.read_with(cx, |p, _| p.view().text_origin);
    let y = oy + top + (from.top + from.bottom) / 2.0;
    let [x0, ..] = word_box(cx, &o, &first);
    pane::drag(
        cx,
        &o,
        point(px(ox + to.x + to.width - 0.5), px(y)),
        point(px(ox + x0 - 4.0), px(y)),
    );
    pane::frames(cx, o.handle, 1);
    // The selection is of the text: it starts and ends on the words, never in a line.
    let (a, b) = o.pane.read_with(cx, |p, _| {
        let v = p.view();
        v.selection.unwrap().range(&v.doc)
    });
    assert_eq!(a.byte, first.start);
    assert!(
        b.byte >= loved.start && b.byte <= loved.end,
        "{b:?} vs {loved:?}"
    );
    // The selected words' lines are drawn selected too.
    let painted: Vec<m::Rect> = obs_ui_gpui::reading::observed::overlays()[0]
        .selection
        .iter()
        .map(m::rect)
        .collect();
    let lemma_spot = cell_spot(cx, &o, top, &cell(&laid, &first, 0));
    let spot = (f32::from(lemma_spot.x), f32::from(lemma_spot.y));
    assert!(
        painted.iter().any(|r| m::contains(*r, spot)),
        "the Lemma under For is not drawn selected"
    );
    // Copy: the words, then a row per word with its lines, then the reference.
    pane::press(cx, &o, "secondary-c");
    let copied = pane::clipboard(cx).unwrap_or_default();
    let rows: Vec<&str> = copied.lines().collect();
    assert!(rows[0].starts_with("For God so lov"), "{copied}");
    assert!(rows.contains(&"For\tγάρ\tgar\ta gloss"), "{copied}");
    assert!(rows.contains(&"God\tθεός\ttheos\ta gloss"), "{copied}");
    assert_eq!(rows.last(), Some(&"John 3:16 (KJV)"), "{copied}");
    // A Highlight made from it anchors on the text only.
    pane::press(cx, &o, "alt-2");
    let stored = o
        .shell
        .read_with(cx, |s, _| s.session().annotations(None).unwrap());
    assert_eq!(stored.len(), 1);
    let range = stored[0].anchor.as_ref().unwrap().text_range().unwrap();
    assert_eq!(range.start as usize, first.start);
    let text = o.pane.read_with(cx, |p, _| {
        p.view().doc.units[0].text[a.byte..b.byte].to_string()
    });
    assert_eq!(range.quote, text);
    assert!(!range.quote.contains('γ'));
    pane::close(cx, o);
}

/// An updated Lexicon keeps its resource id (and maybe its revision): the open Bible's lines
/// look its words up again, on screen and in what is copied, without the lines being turned
/// off and on.
#[gpui_kit::test]
fn a_replaced_lexicon_updates_the_lines_of_open_bibles(cx: &mut TestAppContext) {
    let o = setup(cx, "interlinear-replaced", "kjv", "Jn 3:16");
    lines(
        cx,
        &o,
        json!({ "tab": o.tab.0, "on": true, "line": "gloss" }),
    );
    let verse = verse_range(cx, &o, Verse::new(Book::John, 3, 16));
    let loved = word_range(cx, &o, "loved", verse.start);
    let shown = |cx: &mut TestAppContext| {
        let lines = interlinear(cx, &o).unwrap().lines.clone();
        let at = |line| lines.iter().position(|l| *l == line).unwrap();
        let (_, laid) = block_at(&o.pane, cx, 0, loved.start);
        (
            cell(&laid, &loved, at(InterlinearLine::Lemma)).text,
            cell(&laid, &loved, at(InterlinearLine::Gloss)).text,
        )
    };
    let copied = |cx: &mut TestAppContext| {
        o.pane.read_with(cx, |p, _| {
            p.view().copy_text(&obs_reading::Selection {
                anchor: DocPos {
                    unit: 0,
                    byte: loved.start,
                },
                head: DocPos {
                    unit: 0,
                    byte: loved.end,
                },
                granularity: Default::default(),
            })
        })
    };
    assert_eq!(shown(cx), ("ἀγαπάω".into(), "a gloss".into()));

    // The update: the same Lexicon, a new revision with a new Lemma and Gloss for G25,
    // installed the way an Import or the Starter library replaces one.
    let root = o.lab.root.clone();
    let replace = |cx: &mut TestAppContext, revision: u32, lemma: &str, gloss: &str| {
        let r = greek_lexicon(revision, (lemma, gloss));
        let path = root.join(format!("greek-{revision}-{gloss}.obr"));
        obs_store::write_obr(&r, &path).unwrap();
        o.shell.update(cx, |s, cx| {
            let session = s.session_mut();
            session.library.add_file(&path).unwrap();
            session
                .workspace
                .push_effect(obs_engine::Effect::Replaced("greek".into()));
            cx.notify();
        });
        pane::frames(cx, o.handle, 2);
        pane::settle(cx, &o);
    };
    let before = interlinear(cx, &o).unwrap().lines.clone();
    replace(cx, 2, "ἀγαπῶ", "to love");
    assert_eq!(interlinear(cx, &o).unwrap().lines, before);
    assert_eq!(shown(cx), ("ἀγαπῶ".into(), "to love".into()));
    assert!(copied(cx).contains("loved\tἀγαπῶ\t"), "{}", copied(cx));
    assert!(copied(cx).contains("\tto love"), "{}", copied(cx));

    // Replaced again without a new revision: still looked up afresh.
    replace(cx, 2, "ἀγαπάω", "to cherish");
    assert_eq!(shown(cx), ("ἀγαπάω".into(), "to cherish".into()));
    assert!(copied(cx).contains("\tto cherish"), "{}", copied(cx));
    pane::close(cx, o);
}

/// The lines under each Tagged word of a laid block, in text order: (word, its lines).
fn rows_of(cx: &mut TestAppContext, o: &Open, laid: &LaidBlock) -> Vec<(String, Vec<String>)> {
    let text = o
        .pane
        .read_with(cx, |p, _| p.view().doc.units[0].text.clone());
    let mut cells: Vec<&LaidCell> = laid.cells.iter().collect();
    cells.sort_by_key(|c| (c.word.start, c.row));
    let mut rows: Vec<(String, Vec<String>)> = Vec::new();
    for c in cells {
        let word = text[c.word.clone()].to_string();
        match rows.last_mut() {
            Some((w, lines)) if *w == word && lines.len() == c.row => lines.push(c.text.clone()),
            _ => rows.push((word, vec![c.text.clone()])),
        }
    }
    rows
}

/// The interlinear hint's message, if it shows.
fn hint_shown(cx: &mut TestAppContext, o: &Open) -> Option<m::Rect> {
    cx.update_window(o.handle, |_, window, cx| {
        use support::Driver;
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .find(|e| e.label().is_some_and(|l| l.contains("line is empty")))
            .map(|e| m::rect(&e.bounds()))
    })
    .unwrap()
}

/// #243 acceptance: with only the BSB installed, Gen 1:1 shows בְּרֵאשִׁית / bᵊrēʾšîṯ /
/// "beginning" under "In the beginning" — the default lines, read from the Bible and the
/// built-in Strong's index — and no hint, since every line reads.
#[gpui_kit::test]
fn bsb_alone_shows_the_hebrew_word_its_transliteration_and_gloss_under_in_the_beginning(
    cx: &mut TestAppContext,
) {
    let o = setup_with(
        cx,
        "interlinear-bsb-alone",
        &[obs_engine::testing::bsb_gen_1_john_1()],
        "bsb",
        "Gn 1:1",
    );
    click_header(cx, &o, o.tab, "Interlinear", "interlinear");
    let verse = verse_range(cx, &o, Verse::new(Book::Genesis, 1, 1));
    let (_, laid) = block_at(&o.pane, cx, 0, verse.start);
    let rows = rows_of(cx, &o, &laid);
    assert_eq!(
        rows[0],
        (
            "In the beginning".to_string(),
            vec!["בְּרֵאשִׁית".into(), "bᵊrēʾšîṯ".into(), "beginning".into()]
        )
    );
    let created = rows.iter().find(|(w, _)| w == "created").unwrap();
    assert_eq!(created.1, ["בָּרָא", "bārāʾ", "to create"]);
    let earth = rows.iter().find(|(w, _)| w == "the earth").unwrap();
    assert_eq!(
        earth.1,
        ["הָאָרֶץ", "hāʾāreṣ", "land"],
        "no sof pasuq in the word"
    );
    for (word, lines) in &rows {
        assert!(lines.iter().all(|l| !l.is_empty()), "{word}: {lines:?}");
    }
    pane::frames(cx, o.handle, 2);
    assert!(
        hint_shown(cx, &o).is_none(),
        "no hint when every line reads"
    );
    pane::close(cx, o);
}

/// #243 review: a Hebrew Bible whose words carry no Gloss reads an installed Lexicon's Gloss
/// before the built-in Strong's index's, and the index's where the Lexicon has none.
#[gpui_kit::test]
fn an_original_text_reads_an_installed_lexicon_gloss_before_the_built_in_index(
    cx: &mut TestAppContext,
) {
    let o = setup_with(
        cx,
        "interlinear-hebrew-lexicon",
        &[
            obs_engine::testing::hebrew_bara(),
            obs_engine::testing::lexicon(
                "hebrew",
                "HEB",
                &[("H1254", "בָּרָא", "to bring into being")],
            ),
        ],
        "heb-bara",
        "Gn 1:1",
    );
    click_header(cx, &o, o.tab, "Interlinear", "interlinear");
    let source = interlinear(cx, &o).expect("lines shown");
    assert_eq!(
        source.lines,
        [InterlinearLine::Gloss, InterlinearLine::Transliteration]
    );
    assert!(source.looks_up_in("hebrew"), "the Gloss is looked up");
    let verse = verse_range(cx, &o, Verse::new(Book::Genesis, 1, 1));
    let (_, laid) = block_at(&o.pane, cx, 0, verse.start);
    let rows = rows_of(cx, &o, &laid);
    assert_eq!(
        rows[..2],
        [
            (
                "בָּרָא".to_string(),
                vec!["to bring into being".to_string(), "bārāʾ".into()]
            ),
            (
                "אֱלֹהִים".to_string(),
                vec!["God".to_string(), "ʾĕlōhîm".into()]
            ),
        ]
    );
    pane::close(cx, o);
}

/// #243: a line with nothing to show under any word (Morphology: the BSB's words carry
/// none) brings a hint with the #135 buttons; Close keeps it closed on that Tab.
#[gpui_kit::test]
fn an_empty_line_brings_a_hint_that_closes_for_good(cx: &mut TestAppContext) {
    let o = setup_with(
        cx,
        "interlinear-hint",
        &[obs_engine::testing::bsb_gen_1_john_1()],
        "bsb",
        "Gn 1:1",
    );
    let bsb = o.tab;
    lines(cx, &o, json!({ "tab": bsb.0, "line": "morphology" }));
    pane::frames(cx, o.handle, 2);
    let message =
        hint_shown(cx, &o).unwrap_or_else(|| panic!("no hint: {:?}", pane::labels(cx, &o)));
    assert!(
        pane::shows(cx, &o, "Get Hebrew & Greek texts…"),
        "{:?}",
        pane::labels(cx, &o)
    );
    // The text moved down under it, and the lines still read.
    let [_, oy] = o.pane.read_with(cx, |p, _| p.view().text_origin);
    assert!(oy > message[3], "{oy} vs {message:?}");
    // Get Hebrew & Greek texts… opens Get Resources at that filter.
    pane::click_label(cx, &o, "Get Hebrew & Greek texts…");
    pane::frames(cx, o.handle, 2);
    o.shell.read_with(cx, |s, _| {
        assert!(
            s.session()
                .workspace
                .tabs()
                .any(|t| t.kind == TabKind::GetBibles),
            "Get Resources opened"
        );
        assert_eq!(
            s.session().get_bibles.filter(),
            obs_engine::get_bibles::ResourceFilter::HebrewAndGreek
        );
    });
    // Back in the Bible: Close.
    o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.focus(bsb);
        cx.notify();
    });
    pane::frames(cx, o.handle, 3);
    assert!(hint_shown(cx, &o).is_some(), "the hint is still there");
    pane::click_label(cx, &o, obs_ui_gpui::interlinear::CLOSE_HINT);
    pane::settle(cx, &o);
    assert!(hint_shown(cx, &o).is_none(), "closed");
    assert!(o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .tab(bsb)
            .unwrap()
            .interlinear
            .hint_dismissed
    }));
    // Turning the lines off and on again does not bring it back.
    for on in [false, true] {
        lines(cx, &o, json!({ "tab": bsb.0, "on": on }));
    }
    pane::frames(cx, o.handle, 2);
    assert!(hint_shown(cx, &o).is_none(), "it stays closed on this Tab");
    pane::close(cx, o);
}

/// #243 on #389: the hint draws the shared missing-resource state (`missing::missing_resource`,
/// egui's hint draws `missing_resource_ui`): its message drawn as text, over the Import a
/// file… link, drawn too, which asks for a file.
#[gpui_kit::test]
fn the_interlinear_hint_is_the_shared_missing_resource_state(cx: &mut TestAppContext) {
    let o = setup_with(
        cx,
        "interlinear-hint-missing",
        &[obs_engine::testing::bsb_gen_1_john_1()],
        "bsb",
        "Gn 1:1",
    );
    let bsb = o.tab;
    lines(cx, &o, json!({ "tab": bsb.0, "line": "morphology" }));
    pane::frames(cx, o.handle, 2);
    assert!(hint_shown(cx, &o).is_some(), "no hint");
    // Screen readers read the message once, as egui's AccessKit tree has it: one Label (its
    // `ui.label`), the card around it no node of its own.
    let named: Vec<Option<gpui_kit::Role>> = cx
        .update_window(o.handle, |_, window, _| {
            use support::Driver;
            window
                .elements()
                .into_iter()
                .filter(|e| e.label().is_some_and(|l| l.contains("line is empty")))
                .map(|e| e.role())
                .collect()
        })
        .unwrap();
    assert_eq!(named, [Some(gpui_kit::Role::Label)]);
    let drawn: Vec<(String, f32)> = cx
        .update_window(o.handle, |_, window, _| {
            gpui_base::test_support::texts(window)
                .into_iter()
                .filter(|t| t.visible())
                .map(|t| (t.text().to_string(), f32::from(t.bounds().top())))
                .collect()
        })
        .unwrap();
    let at = |want: &dyn Fn(&str) -> bool| {
        (drawn.iter().find(|(t, _)| want(t)))
            .map(|(_, y)| *y)
            .unwrap_or_else(|| panic!("not drawn: {drawn:?}"))
    };
    let message = at(&|t| t.starts_with("The Morphology line is empty"));
    let import = at(&|t| t == obs_ui_gpui::missing::IMPORT_FILE);
    assert!(import > message, "the offers under the message");
    pane::click_label(cx, &o, obs_ui_gpui::missing::IMPORT_FILE);
    pane::frames(cx, o.handle, 2);
    assert!(
        o.shell.read_with(cx, |s, _| s.library_ui().pick_import),
        "Import a file… did not ask for a file"
    );
    pane::close(cx, o);
}

/// One laid block as a spacing snapshot: each line's items (text and x) and its cells (row,
/// text, x and width), in px rounded to 0.1.
fn spacing_snapshot(laid: &LaidBlock) -> serde_json::Value {
    let r = |v: f32| (v * 10.0).round() / 10.0;
    let lines: Vec<serde_json::Value> = laid
        .lines
        .iter()
        .enumerate()
        .map(|(li, l)| {
            let items: Vec<serde_json::Value> = l
                .items
                .iter()
                .map(|i| json!([&laid.text[i.bytes.clone()], r(i.x), r(i.width)]))
                .collect();
            let mut cells: Vec<&LaidCell> = laid.cells.iter().filter(|c| c.line == li).collect();
            cells.sort_by(|a, b| (a.row, a.x).partial_cmp(&(b.row, b.x)).unwrap());
            let cells: Vec<serde_json::Value> = cells
                .iter()
                .map(|c| json!([c.row, c.text, r(c.x), r(c.width)]))
                .collect();
            json!({ "items": items, "cells": cells })
        })
        .collect();
    json!(lines)
}

/// The spacing rules every interlinear line keeps (#243): punctuation stays against its
/// word, a gap opens between two pieces of text only beside a word with a line wider than
/// itself, cells never come closer than the column gap, and never stand under an untagged
/// word.
fn check_spacing(laid: &LaidBlock, size: f32) {
    // Each Tagged word on each line: its x extent and whether a line under it is wider.
    for (li, line) in laid.lines.iter().enumerate() {
        let mut words: Vec<(f32, f32, bool)> = Vec::new();
        let mut seen: Vec<std::ops::Range<usize>> = Vec::new();
        for c in laid.cells.iter().filter(|c| c.line == li) {
            if seen.contains(&c.word) {
                continue;
            }
            seen.push(c.word.clone());
            let p = laid.from_unit(c.word.start).unwrap()..laid.from_unit(c.word.end).unwrap();
            let (l, r) = line
                .items
                .iter()
                .filter(|i| i.bytes.start >= p.start && i.bytes.end <= p.end)
                .fold((f32::MAX, f32::MIN), |(l, r), i| {
                    (l.min(i.x), r.max(i.x + i.width))
                });
            let widest = laid
                .cells
                .iter()
                .filter(|o| o.line == li && o.word == c.word)
                .map(|o| o.width)
                .fold(0.0, f32::max);
            words.push((l, r, widest > r - l + 0.01));
        }
        for pair in line.items.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let gap = b.x - (a.x + a.width);
            let text = &laid.text[b.bytes.clone()];
            if text.starts_with([',', '.', '”', '’', ';', ':', '!', '?', '—']) {
                assert!(gap.abs() < 0.01, "{text:?} is pushed {gap} from its word");
            }
            if gap > 0.01 {
                let at = a.x + a.width;
                let left = words
                    .iter()
                    .filter(|w| w.1 <= at + 0.01)
                    .max_by(|x, y| x.1.total_cmp(&y.1));
                let right = words
                    .iter()
                    .filter(|w| w.0 >= b.x - 0.01)
                    .min_by(|x, y| x.0.total_cmp(&y.0));
                assert!(
                    left.is_some_and(|w| w.2) || right.is_some_and(|w| w.2),
                    "a {gap} px gap before {text:?} with no wide line beside it: line {li} at {at} words {words:?}",
                );
            }
        }
        for row in 0..3 {
            let mut cells: Vec<&LaidCell> = laid
                .cells
                .iter()
                .filter(|c| c.line == li && c.row == row)
                .collect();
            cells.sort_by(|a, b| a.x.total_cmp(&b.x));
            for w in cells.windows(2) {
                let gap = w[1].x - (w[0].x + w[0].width);
                assert!(
                    gap >= size * 0.6 - 0.05,
                    "{} / {}: {gap}",
                    w[0].text,
                    w[1].text
                );
            }
        }
        // No cell stands under an untagged word (#243 review).
        let tagged: Vec<std::ops::Range<usize>> = laid
            .cells
            .iter()
            .map(|c| laid.from_unit(c.word.start).unwrap()..laid.from_unit(c.word.end).unwrap())
            .collect();
        for (b, x0, x1) in line.items.iter().flat_map(|i| i.clusters()) {
            let cluster = &laid.text[b.clone()];
            if tagged.iter().any(|w| w.contains(&b.start))
                || !cluster.chars().any(char::is_alphanumeric)
            {
                continue;
            }
            let (left, right) = (x0.min(x1), x0.max(x1));
            for c in laid.cells.iter().filter(|c| c.line == li) {
                assert!(
                    c.x >= right - 0.01 || c.x + c.width <= left + 0.01,
                    "{:?} at {}..{} reaches under untagged {cluster:?} at {left}..{right}",
                    c.text,
                    c.x,
                    c.x + c.width
                );
            }
        }
    }
}

/// #243 spacing goldens: the BSB's Gen 1:1-5 and John 1:1 with the default lines from the
/// built-in Strong's index, laid out at a reading width, as the GPUI pane lays them out
/// (the same `obs-reading` core). Compared with the egui crate's goldens
/// (`crates/ui-egui/tests/golden/`), which this test only reads: both UIs must lay the lines
/// out alike.
#[test]
fn bsb_interlinear_spacing_goldens() {
    use obs_engine::InterlinearKind;
    let doc = obs_reading::ReadingDoc::from_resource(obs_engine::testing::bsb_gen_1_john_1());
    let kind = InterlinearKind::Reverse;
    let source =
        obs_reading::InterlinearSource::new(kind, kind.default_lines().to_vec(), vec![], vec![])
            .unwrap();
    let settings = obs_layout::TextSettings::default();
    let size = settings.size * obs_layout::INTERLINEAR_SCALE;
    for (name, book) in [
        ("interlinear-bsb-gen-1-1-5", "GEN"),
        ("interlinear-bsb-john-1-1", "JHN"),
    ] {
        let unit = doc
            .units
            .iter()
            .position(|u| u.id.as_str() == book)
            .unwrap();
        let mut blocks = Vec::new();
        for (i, b) in doc.blocks.iter().enumerate() {
            if b.unit != unit {
                continue;
            }
            let para = source.paragraph(&doc, i, &settings, &[], false).unwrap();
            let laid = obs_layout::layout(&para, 620.0, obs_fonts::ShapeCache::shared());
            if laid.cells.is_empty() {
                continue;
            }
            check_spacing(&laid, size);
            blocks.push(spacing_snapshot(&laid));
        }
        assert!(!blocks.is_empty(), "{name}");
        check_golden(name, &json!(blocks));
    }
}

fn check_golden(name: &str, actual: &serde_json::Value) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../ui-egui/tests/golden")
        .join(format!("{name}.json"));
    let text = serde_json::to_string_pretty(&obs_model::canonical_json(actual)).unwrap() + "\n";
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .replace("\r\n", "\n");
    assert!(
        expected == text,
        "golden {} differs from the GPUI layout",
        path.display()
    );
}

/// The egui accessibility audit's `keyboard_only_interlinear` (#143): a tagged Bible's lines
/// turned on from the keyboard alone, Tab to its header's Interlinear toggle and Space.
#[gpui_kit::test]
fn keyboard_only_interlinear(cx: &mut TestAppContext) {
    let o = pane::open(cx, "kb-interlinear", &[], "tagnt-grace", "Lk 1:30");
    pane::tab_to(cx, &o, "Interlinear");
    pane::press(cx, &o, "space");
    pane::settle(cx, &o);
    assert!(o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(o.tab).unwrap().interlinear.on
    }));
    assert!(interlinear(cx, &o).is_some(), "the lines show");
    // The lines menu from the keyboard too: Tab to ⏷, Enter opens it with the keyboard in
    // it, Esc closes it.
    pane::tab_to(cx, &o, "Choose the interlinear lines");
    pane::press(cx, &o, "enter");
    assert!(pane::shows(cx, &o, "Interlinear lines"));
    pane::press(cx, &o, "escape");
    assert!(!pane::shows(cx, &o, "Interlinear lines"));
    pane::close(cx, o);
}
