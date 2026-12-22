//! Reading layout (#209) on GPUI, ported from the egui `reading_layout_tests` (each test names
//! the one it ports), on BSB John 3 as its USFM download has it: View → Reading layout sets a
//! Tab's own Paragraphs or One verse per line, Large chapter numbers, Section headings, Reading
//! column width and Justified text; each changes the text as it should and the Tab keeps its
//! Current location. The pane lays its text out in its Tab's Reading layout, as the egui
//! Shell's `session.reading_layout(tab)` does. `reading.rs` has the Hebrew test.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support::{self, Driver, pane};

use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext};
use obs_engine::TabId;
use obs_layout::{
    ColumnWidth, InlineObject, LaidBlock, LaidLine, ReadingLayout, TextFlow, TextSettings, UnitPos,
};
use obs_reading::selection::{DocPos, range_rects};
use obs_scripture::{Book, Verse};
use serde_json::json;

const JN_3_16: Verse = Verse::new(Book::John, 3, 16);

/// BSB John 3 as its USFM download marks it up (public domain): two section headings, a
/// cross-reference line, footnotes and words of Jesus (the egui test's `bsb_john_3`).
fn bsb_john_3() -> obs_model::Resource {
    let mut import = obs_formats::UsfmImport::new(obs_formats::UsfmOptions {
        resource_id: "bsb".into(),
        title: "Berean Standard Bible (test)".into(),
        abbreviation: "BSB".into(),
        language: "en".into(),
        source_file: "JHN.usfm".into(),
        tool_version: "test".into(),
        ..Default::default()
    });
    import
        .add_book(
            "JHN.usfm",
            include_str!("../../../formats/tests/assets/usfm/bsb/JHN-3.usfm").into(),
        )
        .unwrap();
    let mut bsb = import.finish().unwrap().0;
    bsb.manifest.license = "LicenseRef-PublicDomain".into();
    bsb
}

/// The Shell over a Library of BSB John 3 alone, in a window `window` points in size, the BSB
/// open at John 3:16 in a Panel of its own, then scrolled by a point, as a reader would: the
/// Current location is worked out from the text in view, not kept from the jump (the egui
/// test's `launch` and `open_bsb`).
fn open_bsb(cx: &mut TestAppContext, name: &str, window: (f32, f32)) -> pane::Open {
    let (mut session, lab) = support::session(&format!("reading-layout-{name}"));
    support::only(&mut session, &lab, &[bsb_john_3()]);
    session.appearance.reduce_motion = true;
    let o = pane::open_session_in(cx, session, lab, "bsb", "Jn 3:16", window);
    scroll_a_point(cx, &o);
    o
}

fn scroll_a_point(cx: &mut TestAppContext, o: &pane::Open) {
    o.pane.update(cx, |p, _| p.view_mut().scroll_by(1.0));
    pane::settle(cx, o);
}

fn height(cx: &mut TestAppContext, o: &pane::Open) -> f32 {
    o.pane
        .read_with(cx, |p, _| f32::from(p.bounds().size.height))
}

/// The Current location, and where John 3:16's line is drawn from the top of the view.
fn location(cx: &mut TestAppContext, o: &pane::Open) -> (Option<Verse>, f32) {
    let h = height(cx, o);
    o.pane.update(cx, |p, _| {
        let v = p.view_mut();
        (v.current_location(), v.verse_top(JN_3_16, h).unwrap())
    })
}

/// Set Tab `tab`'s own Reading layout as View → Reading layout does, and draw.
fn set(cx: &mut TestAppContext, o: &pane::Open, tab: TabId, mut params: serde_json::Value) {
    params["tab"] = json!(tab.0);
    pane::run(cx, o, "tab.reading_layout", params);
    pane::settle(cx, o);
}

/// The Current location is still John 3:16, with its line at the top of the view.
fn assert_kept(cx: &mut TestAppContext, o: &pane::Open, what: &str) {
    let (at, top) = location(cx, o);
    assert_eq!(at, Some(JN_3_16), "{what}: the Current location moved");
    let size = o.pane.read_with(cx, |p, _| p.view().settings().size);
    assert!(
        top <= 0.5 && top > -2.0 * size,
        "{what}: John 3:16's line is at {top}, not the top of the view"
    );
}

fn width(cx: &mut TestAppContext, o: &pane::Open) -> f32 {
    o.pane.read_with(cx, |p, _| p.view().width())
}

fn layout(cx: &mut TestAppContext, o: &pane::Open) -> ReadingLayout {
    o.pane.read_with(cx, |p, _| p.view().settings().layout)
}

/// The line holding the start of `verse`, in its laid block, and that block.
fn verse_line(
    cx: &mut TestAppContext,
    o: &pane::Open,
    verse: Verse,
) -> (std::sync::Arc<LaidBlock>, usize) {
    o.pane.update(cx, |p, _| {
        let v = p.view_mut();
        let (unit, byte) = v.doc.verse_position(verse).unwrap();
        let block = v.doc.block_at(unit, byte).unwrap();
        let laid = v.laid(block).unwrap();
        let at = laid.from_unit(byte).unwrap();
        let line = laid.lines.iter().position(|l| l.bytes.end > at).unwrap();
        (laid, line)
    })
}

/// Whether a line begins with `verse`'s number.
fn starts_with_verse(laid: &LaidBlock, line: &LaidLine, verse: Verse) -> bool {
    matches!(
        laid.to_unit(line.bytes.start),
        Some(UnitPos::Object {
            object: InlineObject::VerseNumber(v),
            ..
        }) if v == verse
    )
}

/// Doc blocks that are a section heading.
fn headings(cx: &mut TestAppContext, o: &pane::Open) -> Vec<usize> {
    o.pane.read_with(cx, |p, _| {
        (p.view().doc.blocks.iter().enumerate())
            .filter(|(_, b)| matches!(b.source.kind, obs_layout::BlockKind::Heading(_)))
            .map(|(i, _)| i)
            .collect()
    })
}

fn laid(cx: &mut TestAppContext, o: &pane::Open, block: usize) -> std::sync::Arc<LaidBlock> {
    o.pane.update(cx, |p, _| p.view_mut().laid(block).unwrap())
}

/// A line's right edge, without the space hanging at its end.
fn right_edge(line: &LaidLine) -> f32 {
    let mut right = (line.items.iter())
        .map(|i| i.x + i.width)
        .fold(f32::MIN, f32::max);
    if let Some(last) = line.items.iter().find(|i| i.bytes.end == line.bytes.end) {
        right -= last.shaped.trailing_space;
    }
    right
}

/// Jump the pane to `verse` and draw.
fn jump(cx: &mut TestAppContext, o: &pane::Open, verse: Verse) {
    o.pane.update(cx, |p, _| p.jump_to(verse));
    pane::settle(cx, o);
}

/// egui `reading_layout_tests::each_option_changes_bsb_john_3_and_keeps_the_current_location`
/// (#209 acceptance): each Reading layout option changes BSB John 3 as expected, and the Tab
/// keeps its Current location (John 3:16, its line at the top) through every change.
#[gpui_kit::test]
fn each_option_changes_bsb_john_3_and_keeps_the_current_location(cx: &mut TestAppContext) {
    // Room for a full-width column wider than Wide.
    let o = open_bsb(cx, "options", (2000.0, 900.0));
    let tab = o.tab;
    let pane_width = o
        .pane
        .read_with(cx, |p, _| f32::from(p.bounds().size.width));
    let size = o.pane.read_with(cx, |p, _| p.view().settings().size);
    let wide = 50.0 * size;
    assert!(pane_width > wide + 200.0, "{pane_width}");
    assert_kept(cx, &o, "opening");
    let medium = width(cx, &o);

    // Paragraphs (the default): verses 16-18 run on in one paragraph.
    let jn_3_17 = Verse::new(Book::John, 3, 17);
    let (block, line) = verse_line(cx, &o, jn_3_17);
    assert!(!starts_with_verse(&block, &block.lines[line], jn_3_17));

    // One verse per line: every verse in view starts a line of its own.
    set(cx, &o, tab, json!({ "flow": "verse_per_line" }));
    assert_kept(cx, &o, "One verse per line");
    for n in 16..=21 {
        let verse = Verse::new(Book::John, 3, n);
        let (block, line) = verse_line(cx, &o, verse);
        assert!(
            starts_with_verse(&block, &block.lines[line], verse),
            "verse {n} does not start its line"
        );
    }
    set(cx, &o, tab, json!({ "flow": "paragraphs" }));
    assert_kept(cx, &o, "Paragraphs");

    // Large chapter numbers: the chapter opens with a numeral beside two lines.
    set(cx, &o, tab, json!({ "large_chapter_numbers": true }));
    assert_kept(cx, &o, "Large chapter numbers");
    let (block, line) = verse_line(cx, &o, Verse::new(Book::John, 3, 1));
    assert_eq!(line, 0);
    let numeral = &block.lines[0].items[0];
    assert_eq!(block.text.get(numeral.bytes.clone()), Some("3"));
    assert!(numeral.style.size > 2.5 * TextSettings::default().size);
    assert!(block.lines[1].items[0].x >= numeral.x + numeral.width);
    jump(cx, &o, JN_3_16);
    scroll_a_point(cx, &o);
    set(cx, &o, tab, json!({ "large_chapter_numbers": false }));
    assert_kept(cx, &o, "inline chapter numbers");

    // Section headings: hidden, the two headings take no room; shown, they are back.
    let heading_blocks = headings(cx, &o);
    assert_eq!(
        heading_blocks.len(),
        2,
        "Jesus and Nicodemus; John's Testimony"
    );
    set(cx, &o, tab, json!({ "section_headings": false }));
    assert_kept(cx, &o, "Section headings hidden");
    for &b in &heading_blocks {
        assert_eq!(laid(cx, &o, b).height, 0.0, "a hidden heading takes room");
    }
    // "John’s Testimony about Jesus" (after 3:21) is not drawn.
    jump(cx, &o, Verse::new(Book::John, 3, 20));
    pane::frames(cx, o.handle, 1);
    let drawn = obs_ui_gpui::reading::observed::paragraphs();
    assert!(
        drawn.iter().any(|p| p.value.contains("Jesus")),
        "John 3:20 onwards is drawn"
    );
    assert!(
        !drawn.iter().any(|p| p.value.contains("Testimony")),
        "the heading is not in the text either"
    );
    jump(cx, &o, JN_3_16);
    scroll_a_point(cx, &o);
    set(cx, &o, tab, json!({ "section_headings": true }));
    assert_kept(cx, &o, "Section headings shown");
    assert!(laid(cx, &o, heading_blocks[0]).height > 10.0);

    // Reading column width: narrow < medium < wide < full, which is the pane's width.
    let mut widths = Vec::new();
    for column in ["narrow", "medium", "wide", "full"] {
        set(cx, &o, tab, json!({ "column": column }));
        assert_kept(cx, &o, column);
        widths.push(width(cx, &o));
    }
    assert_eq!(widths[1], medium, "medium is the default");
    assert!(widths.windows(2).all(|w| w[0] < w[1]), "{widths:?}");
    assert!(
        widths[3] > pane_width - 2.0 * obs_reading::view::MARGIN - 20.0,
        "{widths:?} in {pane_width}"
    );
    set(cx, &o, tab, json!({ "column": "medium" }));

    // Justified text: every full line of John 3:16's paragraph reaches the right edge; its
    // last line does not.
    set(cx, &o, tab, json!({ "justified": true }));
    assert_kept(cx, &o, "Justified text");
    let text_width = width(cx, &o);
    let (block, _) = verse_line(cx, &o, JN_3_16);
    let (last, full) = block.lines.split_last().unwrap();
    assert!(full.len() >= 3);
    for line in full {
        assert!(
            (right_edge(line) - text_width).abs() < 0.5,
            "{}",
            right_edge(line)
        );
    }
    assert!(right_edge(last) < text_width - 10.0);

    // Every option at once, then back to the defaults: still John 3:16.
    set(
        cx,
        &o,
        tab,
        json!({ "flow": "verse_per_line", "large_chapter_numbers": true, "section_headings": false, "column": "narrow" }),
    );
    assert_kept(cx, &o, "every option");
    set(cx, &o, tab, json!({ "reset": true }));
    assert_kept(cx, &o, "Use defaults");
    let shown = o
        .shell
        .read_with(cx, |s, _| s.session().reading_layout(tab));
    assert_eq!(shown, ReadingLayout::default());
    assert_eq!(layout(cx, &o), ReadingLayout::default());
    assert_eq!(width(cx, &o), medium);
    pane::close(cx, o);
}

/// egui `reading_layout_tests::a_range_over_the_first_verse_marks_its_whole_drop_numeral`: a
/// Highlight (or selection) over a chapter's first verse marks its drop numeral over the
/// numeral's whole height, not only the first line's band.
#[gpui_kit::test]
fn a_range_over_the_first_verse_marks_its_whole_drop_numeral(cx: &mut TestAppContext) {
    let o = open_bsb(
        cx,
        "drop-range",
        (
            obs_ui_gpui::tokens::WINDOW_WIDTH,
            obs_ui_gpui::tokens::WINDOW_HEIGHT,
        ),
    );
    set(cx, &o, o.tab, json!({ "large_chapter_numbers": true }));
    let jn_3_1 = Verse::new(Book::John, 3, 1);
    jump(cx, &o, jn_3_1);
    let h = height(cx, &o);
    o.pane.update(cx, |p, _| {
        let v = p.view_mut();
        let (unit, byte) = v.doc.verse_position(jn_3_1).unwrap();
        let block = v.doc.block_at(unit, byte).unwrap();
        let top = (v.visible(h).into_iter())
            .find(|b| b.index == block)
            .unwrap()
            .top;
        let laid = v.laid(block).unwrap();
        let first = &laid.lines[0];
        let numeral = &first.items[0];
        assert_eq!(laid.text.get(numeral.bytes.clone()), Some("3"));
        let range = (
            DocPos { unit, byte },
            DocPos {
                unit,
                byte: byte + 20,
            },
        );
        let rects = range_rects(v, &[range], h).remove(0);
        let x = numeral.x + numeral.width / 2.0;
        let marked = (rects.iter())
            .find(|r| r[0] <= x && x <= r[2])
            .expect("the numeral is marked");
        let baseline = first.baseline - numeral.style.raise;
        assert!(marked[1] <= top + first.top + 0.5, "{marked:?}");
        assert!(
            marked[3] >= top + baseline,
            "{marked:?} stops above its baseline {}",
            top + baseline
        );
        // The text beside it is marked in its own line's band.
        let beside = (rects.iter())
            .find(|r| r[0] >= numeral.x + numeral.width)
            .unwrap();
        assert_eq!(beside[3], top + first.text_bottom);
    });
    pane::close(cx, o);
}

/// egui `reading_layout_tests::justified_bsb_hyphenates_long_words_without_changing_the_text`:
/// narrow justified columns hyphenate English words; a hyphen is drawn, not added to the text,
/// so copying and finding read the words whole.
#[gpui_kit::test]
fn justified_bsb_hyphenates_long_words_without_changing_the_text(cx: &mut TestAppContext) {
    let o = open_bsb(
        cx,
        "hyphens",
        (
            obs_ui_gpui::tokens::WINDOW_WIDTH,
            obs_ui_gpui::tokens::WINDOW_HEIGHT,
        ),
    );
    set(
        cx,
        &o,
        o.tab,
        json!({ "justified": true, "column": "narrow" }),
    );
    assert_kept(cx, &o, "narrow justified");
    let h = height(cx, &o);
    o.pane.update(cx, |p, _| {
        let v = p.view_mut();
        let blocks: Vec<(usize, std::sync::Arc<LaidBlock>)> = (v.visible(h).into_iter())
            .map(|b| (b.index, b.laid))
            .collect();
        let hyphens: Vec<String> = blocks
            .iter()
            .flat_map(|(_, laid)| {
                (laid.lines.iter())
                    .filter(|l| l.items.iter().any(|i| i.bytes.is_empty()))
                    .map(|l| {
                        laid.text[l.bytes.clone()]
                            .split_whitespace()
                            .last()
                            .unwrap_or_default()
                            .to_string()
                    })
            })
            .collect();
        assert!(!hyphens.is_empty(), "no word was hyphenated in view");
        // The text of every block is the unit's own: the hyphen is drawn only.
        for (i, laid) in &blocks {
            let b = &v.doc.blocks[*i];
            let unit = &v.doc.units[b.unit].text;
            for line in &laid.lines {
                for item in &line.items {
                    if let Some(UnitPos::Text(u)) = laid.to_unit(item.bytes.start)
                        && !item.bytes.is_empty()
                    {
                        let shown = &laid.text[item.bytes.clone()];
                        assert!(unit[u..].starts_with(shown), "{shown:?}");
                    }
                }
            }
        }
    });
    pane::close(cx, o);
}

/// Click the element labelled `label` whose GPUI path names `id` (the menu bar's trigger), or
/// the one element labelled `label` when `id` is `None`, and draw.
fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str, id: Option<&str>) {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let target = match id {
            None => window.find_by_label(label),
            Some(id) => {
                let found: Vec<_> = (window.elements().into_iter())
                    .filter(|e| e.label() == Some(label))
                    .filter(|e| format!("{:?}", e.path()).contains(id))
                    .collect();
                assert_eq!(found.len(), 1, "{label:?} in {id}");
                found.into_iter().next().unwrap()
            }
        };
        let at = target.bounds().center();
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane::frames(cx, handle, 2);
}

/// View → Reading layout → `item`.
fn choose(cx: &mut TestAppContext, o: &pane::Open, item: &str) {
    click(cx, o.handle, "View", Some("menu-View"));
    click(cx, o.handle, "Reading layout", None);
    click(cx, o.handle, item, None);
    pane::settle(cx, o);
}

/// egui `reading_layout_tests::view_reading_layout_sets_the_focused_tab_and_settings_set_the_defaults`:
/// View → Reading layout acts on the focused Tab, and only on it; Settings' defaults reach every
/// Tab that has not chosen.
#[gpui_kit::test]
fn view_reading_layout_sets_the_focused_tab_and_settings_set_the_defaults(cx: &mut TestAppContext) {
    let o = open_bsb(
        cx,
        "menu",
        (
            obs_ui_gpui::tokens::WINDOW_WIDTH,
            obs_ui_gpui::tokens::WINDOW_HEIGHT,
        ),
    );
    let tab = o.tab;
    o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.user_focused(tab);
        cx.notify();
    });
    pane::frames(cx, o.handle, 2);
    choose(cx, &o, "One verse per line");
    let own = o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(tab).unwrap().reading_layout
    });
    assert_eq!(own.flow, Some(TextFlow::VersePerLine));
    assert_eq!(layout(cx, &o).flow, TextFlow::VersePerLine);
    assert_kept(cx, &o, "the menu");
    // Choosing closed the menu, as menus do: it opens again for the next choice.
    choose(cx, &o, "Justified text");
    assert!(layout(cx, &o).justified);
    assert_kept(cx, &o, "Justified from the menu");

    // A second BSB Tab follows the defaults.
    let other = o.shell.update(cx, |s, cx| {
        let out = s.run("resource.open", &json!({ "id": "bsb", "split": true }));
        cx.notify();
        TabId(out.unwrap()["tab"].as_u64().unwrap())
    });
    pane::frames(cx, o.handle, 3);
    let other_pane = o
        .shell
        .read_with(cx, |s, _| s.pane(other).cloned())
        .expect("the second Tab's pane");
    let other_layout =
        |cx: &mut TestAppContext| other_pane.read_with(cx, |p, _| p.view().settings().layout);
    assert_eq!(other_layout(cx), ReadingLayout::default());
    pane::run(cx, &o, "view.column_width", json!({ "value": "wide" }));
    pane::settle(cx, &o);
    assert_eq!(other_layout(cx).column, ColumnWidth::Wide);
    assert_eq!(layout(cx, &o).column, ColumnWidth::Wide);
    assert_eq!(
        layout(cx, &o).flow,
        TextFlow::VersePerLine,
        "the Tab's own choice stays"
    );
    drop(other_pane);
    pane::close(cx, o);
}
