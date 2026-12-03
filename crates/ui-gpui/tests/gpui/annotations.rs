//! Highlights in the origin Bible on GPUI (#62, #181, #382): made from the selection toolbar,
//! the Selection keys and the right-click menu, drawn at once over exactly their words, kept
//! aligned through scrolling and relayout, undone with Ctrl+Z. Each test names the egui test
//! it ports (`crates/ui-egui/src/annotation_tests.rs`), on the egui tests' TB (Genesis 30–33)
//! in a real `.obr` with a real User database.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AppContext as _, TestAppContext};
use obs_engine::{Content, HighlightLook, TabId};
use obs_reading::{DocPos, TonePalette, contrast};
use obs_scripture::{Book, Verse};
use serde_json::json;
use support::marks::{self as m, Rect};
use support::pane::{self, Open};

/// TB, the egui tests' numbered Bible, at Genesis 30:1 in its reading pane.
fn open_tb(cx: &mut TestAppContext, name: &str) -> Open {
    pane::open(
        cx,
        name,
        &[support::numbered_bible(
            "test-bible",
            "Test Bible",
            "TB",
            false,
        )],
        "test-bible",
        "Gen 30:1",
    )
}

fn annotations(cx: &mut TestAppContext, o: &Open) -> Vec<obs_engine::Annotation> {
    o.shell
        .read_with(cx, |s, _| s.session().annotations(None).unwrap())
}

fn has_selection(cx: &mut TestAppContext, o: &Open) -> bool {
    o.shell.read_with(cx, |s, cx| s.has_selection(o.tab, cx))
}

/// The pane's bounds in window points.
fn pane_rect(cx: &mut TestAppContext, o: &Open) -> Rect {
    o.pane.read_with(cx, |p, _| m::rect(&p.bounds()))
}

/// A word of at least 5 letters (no `f`, which could form a ligature) shown on one line with
/// its top below `min_y` (window points): its range, its text and its rect (the egui tests'
/// `word_in_view`).
fn word_in_view(cx: &mut TestAppContext, o: &Open, min_y: f32) -> (DocPos, DocPos, String, Rect) {
    let bottom = pane_rect(cx, o)[3] - 60.0;
    let (doc, blocks) = o.pane.read_with(cx, |p, _| {
        let v = p.view();
        let height = f32::from(p.bounds().size.height);
        let blocks: Vec<usize> = v.laid_in_view(height).iter().map(|b| b.0).collect();
        (std::sync::Arc::clone(&v.doc), blocks)
    });
    for index in blocks {
        let block = &doc.blocks[index];
        let text = &doc.units[block.unit].text;
        let range = block.source.range.clone();
        let mut at = range.start;
        for w in text[range.clone()].split(|c: char| !c.is_alphabetic()) {
            let start = at;
            at += w.len() + 1;
            if w.chars().count() < 5 || w.contains('f') {
                continue;
            }
            let a = DocPos {
                unit: block.unit,
                byte: start,
            };
            let b = DocPos {
                byte: start + w.len(),
                ..a
            };
            if let [r] = m::screen_rects(cx, o, a, b)[..]
                && r[1] > min_y
                && r[3] < bottom
            {
                return (a, b, w.to_string(), r);
            }
        }
    }
    panic!("no word in view below {min_y}");
}

fn double_click(cx: &mut TestAppContext, o: &Open, r: Rect) {
    let (x, y) = m::center(r);
    pane::multi_click(cx, o, gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y)), 2);
}

fn green(cx: &mut TestAppContext, o: &Open) -> obs_engine::Rgb {
    m::built_in_color(&m::palette(cx, o), "green")
}

/// The backgrounds painted in `color` in the last frame.
fn painted(color: obs_engine::Rgb) -> Vec<Rect> {
    m::backgrounds(&m::layer(0), color)
}

#[gpui_kit::test]
fn ctrl_2_draws_a_green_highlight_at_once_and_ctrl_z_removes_it(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-ctrl2");
    let (a, b, word, r) = word_in_view(cx, &o, 200.0);
    double_click(cx, &o, r);
    assert!(has_selection(cx, &o));
    // Released: the floating toolbar is up, with its actions.
    for label in ["Note", "Copy", "Search this"] {
        assert!(
            pane::shows(cx, &o, label),
            "{label}: {:?}",
            pane::labels(cx, &o)
        );
    }
    let green = green(cx, &o);
    assert!(painted(green).is_empty());
    // Ctrl+Alt+2 (AltGr+2 on Windows) is not Alt+2: no style (nor Ctrl+2, Go to Panel 2).
    pane::press(cx, &o, "secondary-alt-2");
    assert!(annotations(cx, &o).is_empty());
    assert!(has_selection(cx, &o));

    // Alt+2: green on the very frame the key arrives, exactly over the word.
    pane::press(cx, &o, "alt-2");
    let rects = painted(green);
    assert!(!rects.is_empty(), "no green Highlight painted");
    assert!(m::covers(m::union(&rects), r), "{rects:?} vs word {r:?}");
    // The selection and the toolbar make way for it.
    assert!(!has_selection(cx, &o));
    assert!(!pane::shows(cx, &o, "Search this"));
    let stored = annotations(cx, &o);
    assert_eq!(stored.len(), 1);
    assert_eq!(
        stored[0].content,
        Content::Highlight {
            style: "green".into()
        }
    );
    let range = stored[0].anchor.as_ref().unwrap().text_range().unwrap();
    assert_eq!(range.quote, word);
    assert_eq!((range.start as usize, range.end as usize), (a.byte, b.byte));

    // Ctrl+Shift+Z with nothing to redo does nothing: it is never Ctrl+Z.
    pane::press(cx, &o, "secondary-shift-z");
    pane::press(cx, &o, "secondary-shift-z");
    assert_eq!(annotations(cx, &o).len(), 1);
    assert!(m::covers(m::union(&painted(green)), r));

    // Ctrl+Z removes it, again on the same frame; Ctrl+Shift+Z brings it back.
    pane::press(cx, &o, "secondary-z");
    assert!(painted(green).is_empty(), "undo left the Highlight");
    assert!(annotations(cx, &o).is_empty());
    pane::press(cx, &o, "secondary-shift-z");
    assert!(m::covers(m::union(&painted(green)), r));

    // While a text field has the keyboard, Ctrl+Z is the field's: the Highlight stays.
    pane::click_label(cx, &o, "Go to a reference in TB");
    pane::press(cx, &o, "secondary-z");
    assert_eq!(annotations(cx, &o).len(), 1);
    assert!(!painted(green).is_empty());
    pane::close(cx, o);
}

#[gpui_kit::test]
fn keys_that_need_shift_on_some_layouts_still_work_and_ctrl_shift_z_never_undoes(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "ann-layouts");
    let (_, _, _, r) = word_in_view(cx, &o, 200.0);
    double_click(cx, &o, r);
    // Digits need Shift on AZERTY: Alt+1 arrives as 1 with Shift held.
    pane::press(cx, &o, "alt-shift-1");
    let stored = annotations(cx, &o);
    assert_eq!(stored.len(), 1);
    assert_eq!(
        stored[0].content,
        Content::Highlight {
            style: "yellow".into()
        }
    );
    // `+` needs Shift on a US keyboard: Ctrl+Shift+= is Larger text.
    let size = o.shell.read_with(cx, |s, _| s.session().text.size);
    pane::press(cx, &o, "secondary-shift-=");
    assert_eq!(
        o.shell.read_with(cx, |s, _| s.session().text.size),
        size + 1.0
    );
    pane::press(cx, &o, "secondary--");
    assert_eq!(o.shell.read_with(cx, |s, _| s.session().text.size), size);

    // Ctrl+Shift+Z with nothing to redo still never undoes, nor does Ctrl+Alt+Z.
    pane::press(cx, &o, "secondary-shift-z");
    pane::press(cx, &o, "secondary-alt-z");
    assert_eq!(annotations(cx, &o).len(), 1);
    pane::press(cx, &o, "secondary-z");
    assert!(annotations(cx, &o).is_empty());
    pane::close(cx, o);
}

/// A Selection key rebound in Help → Keyboard shortcuts (#177) works at once, its old key no
/// longer does, and the selection toolbar's tooltip names the new key.
#[gpui_kit::test]
fn a_rebound_selection_key_highlights_and_its_old_key_does_not(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-rebound");
    pane::run(
        cx,
        &o,
        "keys.set",
        json!({ "command": "selection.highlight_2", "key": "F7" }),
    );
    let (_, _, _, r) = word_in_view(cx, &o, 200.0);
    double_click(cx, &o, r);
    let keys = o.shell.read_with(cx, |s, _| {
        obs_ui_gpui::annotate::SelectionKeyText::of(s.session())
    });
    assert_eq!(keys.slot(1), "F7");
    assert_eq!(
        keys.note(),
        obs_ui_gpui::workspace::key_label("Ctrl+Shift+N")
    );
    pane::press(cx, &o, "alt-2");
    assert!(annotations(cx, &o).is_empty());
    assert!(has_selection(cx, &o));
    pane::press(cx, &o, "f7");
    let stored = annotations(cx, &o);
    assert_eq!(stored.len(), 1);
    assert_eq!(
        stored[0].content,
        Content::Highlight {
            style: "green".into()
        }
    );

    // Review of #382: an extra Shift still presses it (the egui `extra_held`), unless another
    // binding needs Shift+F7.
    let styles = |cx: &mut TestAppContext| -> Vec<String> {
        let mut out: Vec<String> = annotations(cx, &o)
            .into_iter()
            .filter_map(|a| match a.content {
                Content::Highlight { style } => Some(style),
                _ => None,
            })
            .collect();
        out.sort();
        out
    };
    double_click(cx, &o, r);
    pane::press(cx, &o, "shift-f7");
    assert_eq!(styles(cx), ["green", "green"]);
    pane::run(
        cx,
        &o,
        "keys.set",
        json!({ "command": "selection.highlight_3", "key": "Shift+F7" }),
    );
    double_click(cx, &o, r);
    pane::press(cx, &o, "shift-f7");
    assert_eq!(styles(cx), ["blue", "green", "green"]);
    pane::close(cx, o);
}

/// A Selection key swapped onto Ctrl+Plus (#177) runs on Ctrl+= too, as a command's does
/// (#137): Larger text rebound to Alt+1 and swapped with yellow Highlight.
#[gpui_kit::test]
fn a_selection_key_on_ctrl_plus_also_runs_on_ctrl_equals(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-plus");
    pane::run(
        cx,
        &o,
        "keys.set",
        json!({ "command": "view.text_larger", "key": "Alt+1", "swap": true }),
    );
    assert_eq!(
        o.shell.read_with(cx, |s, _| s
            .session()
            .shortcut("selection.highlight_1")
            .map(str::to_string)),
        Some("Ctrl+Plus".to_string())
    );
    let size = o.shell.read_with(cx, |s, _| s.session().text.size);
    let yellow = Content::Highlight {
        style: "yellow".into(),
    };
    for key in ["secondary-shift-=", "secondary-="] {
        let (_, _, _, r) = word_in_view(cx, &o, 200.0);
        double_click(cx, &o, r);
        assert!(has_selection(cx, &o));
        pane::press(cx, &o, key);
        let stored = annotations(cx, &o);
        assert_eq!(stored.len(), 1, "{key}");
        assert_eq!(stored[0].content, yellow, "{key}");
        assert_eq!(
            o.shell.read_with(cx, |s, _| s.session().text.size),
            size,
            "{key}"
        );
        // Undo it so the next key highlights afresh.
        pane::press(cx, &o, "secondary-z");
        assert!(annotations(cx, &o).is_empty());
    }
    pane::close(cx, o);
}

/// Review of #382: the selection toolbar stays inside its pane on the right too (egui's
/// `constrain_to(pane)`): over a word at the end of a line in the left of two Panels it does
/// not reach into the right one. Esc puts it away with the keyboard anywhere in the Tab.
#[gpui_kit::test]
fn the_selection_toolbar_stays_inside_its_pane_and_esc_in_the_tab_hides_it(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "ann-toolbar-right");
    o.shell.update(cx, |s, cx| {
        s.run(
            "resource.open",
            &json!({ "id": "test-bible", "split": true }),
        )
        .unwrap();
        // The toolbar shows over the focused Tab's selection: the left one.
        s.session_mut().workspace.user_focused(o.tab);
        cx.notify();
    });
    pane::settle(cx, &o);
    let pane = pane_rect(cx, &o);
    let (doc, blocks) = o.pane.read_with(cx, |p, _| {
        let v = p.view();
        let height = f32::from(p.bounds().size.height);
        let blocks: Vec<usize> = v.laid_in_view(height).iter().map(|b| b.0).collect();
        (std::sync::Arc::clone(&v.doc), blocks)
    });
    // The word furthest right in view, below the top of the pane.
    let mut last: Option<Rect> = None;
    for index in blocks {
        let block = &doc.blocks[index];
        let text = &doc.units[block.unit].text;
        let range = block.source.range.clone();
        let mut at = range.start;
        for w in text[range.clone()].split(|c: char| !c.is_alphabetic()) {
            let start = at;
            at += w.len() + 1;
            if w.chars().count() < 4 {
                continue;
            }
            let a = DocPos {
                unit: block.unit,
                byte: start,
            };
            let b = DocPos {
                byte: start + w.len(),
                ..a
            };
            if let [r] = m::screen_rects(cx, &o, a, b)[..]
                && r[1] > 200.0
                && r[3] < pane[3] - 60.0
                && last.is_none_or(|l| r[2] > l[2])
            {
                last = Some(r);
            }
        }
    }
    let r = last.expect("a word in view");
    double_click(cx, &o, r);
    let toolbar = cx
        .update_window(o.handle, |_, window, cx| {
            use support::Driver;
            window.frame(cx);
            m::rect(&window.find_by_label("Selection toolbar").bounds())
        })
        .unwrap();
    assert!(
        toolbar[2] <= pane[2] + 0.5 && toolbar[0] >= pane[0] - 0.5,
        "the toolbar {toolbar:?} is inside the pane {pane:?} (the word at {r:?})"
    );

    // Esc with the keyboard on the Tab's header (Shift+Tab from the pane: its ⋯) hides it.
    let title = o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(o.tab).unwrap().title.clone()
    });
    pane::press(cx, &o, "shift-tab");
    assert_eq!(
        pane::focused_label(cx, &o),
        Some(format!("More for {title}"))
    );
    assert!(pane::shows(cx, &o, "Selection toolbar"));
    pane::press(cx, &o, "escape");
    assert!(
        !pane::shows(cx, &o, "Selection toolbar"),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::close(cx, o);
}

#[gpui_kit::test]
fn toolbar_swatches_and_right_click_apply_styles_and_the_newest_is_drawn_on_top(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "ann-toolbar");
    let palette = m::palette(cx, &o);
    let (_, _, _, r) = word_in_view(cx, &o, 200.0);
    double_click(cx, &o, r);
    // The toolbar sits above the word; its third swatch is blue.
    let swatch = cx
        .update_window(o.handle, |_, window, cx| {
            use support::Driver;
            window.frame(cx);
            m::rect(&window.find_by_label("Highlight: Blue").bounds())
        })
        .unwrap();
    assert!(
        swatch[3] <= r[1],
        "the toolbar is above the word: {swatch:?} {r:?}"
    );
    // Highlight styles opens its window (#396): it is enabled.
    let styles = cx
        .update_window(o.handle, |_, window, _| {
            use support::Driver;
            window.find_by_label("Highlight styles")
        })
        .unwrap();
    assert_ne!(styles.disabled(), Some(true));
    pane::click_label(cx, &o, "Highlight: Blue");
    let blue = m::built_in_color(&palette, "blue");
    assert!(m::covers(m::union(&painted(blue)), r));

    // Right-click on the same word: the menu acts on it. Pink overlaps blue and wins.
    let (x, y) = m::center(r);
    pane::right_click(cx, &o, gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y)));
    assert!(has_selection(cx, &o), "right-click selects the word");
    assert!(
        pane::shows(cx, &o, "Red underline"),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::click_label(cx, &o, "Pink");
    let order: Vec<obs_engine::Rgb> = m::layer(0)
        .backgrounds
        .iter()
        .filter(|(b, _)| m::covers(m::rect(b), r))
        .map(|(_, c)| *c)
        .collect();
    let pink = m::built_in_color(&palette, "pink");
    let at = |c| order.iter().position(|x| *x == c).unwrap();
    assert!(
        at(pink) > at(blue),
        "the newest Highlight is drawn last: {order:?}"
    );

    // The red underline is drawn over the glyphs, along the word's bottom.
    double_click(cx, &o, r);
    pane::press(cx, &o, "alt-5");
    let lines = m::underlines(&m::layer(0), m::built_in_color(&palette, "red_underline"));
    assert!(!lines.is_empty());
    let line = m::union(&lines);
    assert!(
        (line[0] - r[0]).abs() < 0.6 && (line[2] - r[2]).abs() < 0.6,
        "{lines:?} vs {r:?}"
    );
    assert!(line[1] > m::center(r).1 && line[3] <= r[3]);
    assert_eq!(annotations(cx, &o).len(), 3);
    pane::close(cx, o);
}

/// PERSONAL-5 (#305): a Note on a verse's text ends where the next verse's number is. Its
/// marker has room of its own in the text there, clear of that number and of every glyph.
#[gpui_kit::test]
fn a_notes_marker_has_room_of_its_own_before_the_next_verse_number(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-note-room");
    let target = o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        let (unit, byte) = doc
            .verse_position(Verse::new(Book::Genesis, 30, 2))
            .unwrap();
        let range = doc.verse_range_at(unit, byte).unwrap();
        let sel = obs_reading::Selection {
            anchor: DocPos {
                unit,
                byte: range.start,
            },
            head: DocPos {
                unit,
                byte: range.end,
            },
            granularity: Default::default(),
        };
        obs_ui_gpui::annotate::selection_params(doc, &sel).unwrap()
    });
    let mut params = target;
    params["body"] = json!("Room of its own.");
    let notebook = o
        .shell
        .read_with(cx, |s, _| s.session().last_notebook().unwrap().id);
    params["notebook"] = json!(notebook);
    pane::run(cx, &o, "annotation.note", params);
    pane::settle(cx, &o);
    assert_eq!(annotations(cx, &o).len(), 1);
    let layer = m::layer(0);
    let [marker] = &layer.notes[..] else {
        panic!("one Note marker: {:?}", layer.notes);
    };
    let marker = m::rect(&marker.bounds);
    let glyphs = m::clusters(cx, &o);
    // Gen 30:3's number follows on the marker's line.
    let after = glyphs
        .iter()
        .filter(|g| g[0] >= marker[0] && (m::center(**g).1 - m::center(marker).1).abs() < 12.0)
        .count();
    assert!(after > 0, "text follows the marker on its line");
    let covered: Vec<&Rect> = glyphs
        .iter()
        .filter(|g| {
            let w = g[2].min(marker[2]) - g[0].max(marker[0]);
            let h = (g[3] - 4.0).min(marker[3]) - (g[1] + 4.0).max(marker[1]);
            w > 0.5 && h > 0.5
        })
        .collect();
    assert!(covered.is_empty(), "{marker:?} covers glyphs {covered:?}");
    pane::close(cx, o);
}

/// ADR 0006: a Passage anchor whose origin range no longer reads as its quote (the Resource
/// changed) is drawn over its whole Verse(s) rather than disappearing.
#[gpui_kit::test]
fn a_passage_anchor_with_a_stale_origin_falls_back_to_its_whole_verses(cx: &mut TestAppContext) {
    use obs_reading::{HighlightLooks, marks_for};
    let o = open_tb(cx, "ann-stale");
    let (a, _, _, r) = word_in_view(cx, &o, 200.0);
    double_click(cx, &o, r);
    pane::press(cx, &o, "alt-1");
    let mut stored = annotations(cx, &o);
    assert_eq!(stored.len(), 1);
    let doc = o
        .pane
        .read_with(cx, |p, _| std::sync::Arc::clone(&p.view().doc));
    let looks = HighlightLooks::built_in();
    let exact = marks_for(&doc, &stored, &looks);
    assert_eq!(exact.len(), 1);
    assert_eq!(exact[0].start, a);
    // An origin re-anchoring did not find (#65) is kept but not drawn as words: whole Verse.
    let verse = doc.verse_range_at(a.unit, a.byte).unwrap();
    let mut not_found = stored.clone();
    if let Some(obs_engine::Anchor::Passage {
        origin: Some(origin),
        ..
    }) = not_found[0].anchor.as_mut()
    {
        origin.orphaned = true;
    }
    let marks = marks_for(&doc, &not_found, &looks);
    assert_eq!(marks.len(), 1, "still drawn: {marks:?}");
    assert_eq!(
        (marks[0].start.byte, marks[0].end.byte),
        (verse.start, verse.end)
    );
    let Some(obs_engine::Anchor::Passage {
        origin: Some(origin),
        ..
    }) = stored[0].anchor.as_mut()
    else {
        panic!(
            "a Bible selection gets a Passage anchor: {:?}",
            stored[0].anchor
        );
    };
    origin.quote = "no longer here".into();
    let marks = marks_for(&doc, &stored, &looks);
    assert_eq!(marks.len(), 1, "the Highlight is still drawn");
    assert_eq!(
        (marks[0].start, marks[0].end),
        (
            DocPos {
                unit: a.unit,
                byte: verse.start
            },
            DocPos {
                unit: a.unit,
                byte: verse.end
            }
        )
    );
    // A bare Text range has no Verses to fall back to.
    let Some(obs_engine::Anchor::Passage { origin, .. }) = stored[0].anchor.clone() else {
        unreachable!()
    };
    stored[0].anchor = Some(obs_engine::Anchor::TextRange {
        range: origin.unwrap(),
    });
    assert!(marks_for(&doc, &stored, &looks).is_empty());
    pane::close(cx, o);
}

/// The Highlight's painted rects cover exactly the glyphs of its word: as many clusters as
/// the word has letters lie inside, and no cluster straddles an edge.
fn assert_aligned(cx: &mut TestAppContext, o: &Open, color: obs_engine::Rgb, word: &str) -> Rect {
    let rects = painted(color);
    assert!(!rects.is_empty(), "no Highlight painted");
    let glyphs = m::clusters(cx, o);
    let inside = glyphs
        .iter()
        .filter(|g| rects.iter().any(|r| m::contains(*r, m::center(**g))))
        .count();
    assert_eq!(
        inside,
        word.chars().count(),
        "clusters under the Highlight of {word:?} in {rects:?}"
    );
    for g in &glyphs {
        let overlaps = rects.iter().any(|r| {
            let w = r[2].min(g[2]) - r[0].max(g[0]);
            w > 0.75 && m::contains(*r, (g[0].max(r[0]) + 0.1, m::center(*g).1))
        });
        let within = rects
            .iter()
            .any(|r| g[0] >= r[0] - 2.0 && g[2] <= r[2] + 2.0);
        assert!(!overlaps || within, "cluster {g:?} straddles {rects:?}");
    }
    m::union(&rects)
}

/// A block wholly in the pane with text on three lines or more: its range and how many lines
/// it takes.
fn block_of_three_lines(cx: &mut TestAppContext, o: &Open) -> (DocPos, DocPos, usize) {
    let pane = pane_rect(cx, o);
    o.pane.read_with(cx, |p, _| {
        let v = p.view();
        let [_, oy] = v.text_origin;
        let height = f32::from(p.bounds().size.height);
        for (index, top, laid) in v.laid_in_view(height) {
            let lines = laid.lines.iter().filter(|l| !l.items.is_empty()).count();
            if lines < 3 || oy + top < pane[1] || oy + top + laid.height > pane[3] - 60.0 {
                continue;
            }
            let block = &v.doc.blocks[index];
            let at = |byte| DocPos {
                unit: block.unit,
                byte,
            };
            return (
                at(block.source.range.start),
                at(block.source.range.end),
                lines,
            );
        }
        panic!("no block of three lines in view");
    })
}

/// One rect per line top.
fn one_per_line(rects: &[Rect], lines: usize) {
    assert_eq!(rects.len(), lines, "{rects:?}");
    let mut tops: Vec<i32> = rects.iter().map(|r| r[1].round() as i32).collect();
    tops.dedup();
    assert_eq!(tops.len(), lines, "{rects:?}");
}

/// READING-8 (#305): the selection and a Background Highlight over many words are one band
/// per line, not one per word.
#[gpui_kit::test]
fn a_selection_and_highlight_over_many_words_are_one_band_per_line(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-bands");
    let (a, b, lines) = block_of_three_lines(cx, &o);
    one_per_line(&m::screen_rects(cx, &o, a, b), lines);
    o.pane.update(cx, |p, cx| {
        p.view_mut().selection = Some(obs_reading::Selection {
            anchor: a,
            head: b,
            granularity: Default::default(),
        });
        cx.notify();
    });
    pane::frames(cx, o.handle, 1);
    let selection: Vec<Rect> = obs_ui_gpui::reading::observed::overlays()[0]
        .selection
        .iter()
        .map(m::rect)
        .collect();
    one_per_line(&selection, lines);
    pane::press(cx, &o, "alt-1");
    let yellow = m::built_in_color(&m::palette(cx, &o), "yellow");
    one_per_line(&painted(yellow), lines);
    pane::close(cx, o);
}

#[gpui_kit::test]
fn highlights_stay_aligned_with_their_glyphs_while_scrolling_and_after_a_text_size_change(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "ann-aligned");
    let yellow = m::built_in_color(&m::palette(cx, &o), "yellow");
    let (a, b, word, r) = word_in_view(cx, &o, 250.0);
    double_click(cx, &o, r);
    pane::press(cx, &o, "alt-1");
    let at = assert_aligned(cx, &o, yellow, &word);
    let hit = |cx: &mut TestAppContext, (x, y): (f32, f32)| {
        o.pane.update(cx, |p, _| {
            let v = p.view_mut();
            let [ox, oy] = v.text_origin;
            v.pos_at(x - ox, y - oy).unwrap()
        })
    };
    let p = hit(cx, m::center(at));
    assert!(a <= p && p < b, "{p:?} not in {a:?}..{b:?}");

    // Scroll: the Highlight moves with its glyphs, frame by frame.
    let centre = m::center(pane_rect(cx, &o));
    let mid = gpui_kit::point(gpui_kit::px(centre.0), gpui_kit::px(centre.1));
    let mut moved = 0.0;
    for _ in 0..8 {
        cx.update_window(o.handle, |_, window, cx| {
            use gpui_kit::InputEvent as _;
            window.dispatch_event(
                gpui_kit::ScrollEvent {
                    position: mid,
                    delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                        gpui_kit::px(0.0),
                        gpui_kit::px(-9.0),
                    )),
                    modifiers: Default::default(),
                    touch_phase: gpui_kit::TouchPhase::Moved,
                    source: Default::default(),
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
        pane::frames(cx, o.handle, 1);
        let now = assert_aligned(cx, &o, yellow, &word);
        moved = at[1] - now[1];
        assert!((now[0] - at[0]).abs() < 0.6);
    }
    assert!(moved > 20.0, "the view did not scroll: {moved}");

    // Larger text: the text is laid out again and the Highlight with it.
    let before = assert_aligned(cx, &o, yellow, &word);
    pane::run(cx, &o, "view.text_larger", json!({}));
    pane::run(cx, &o, "view.text_larger", json!({}));
    pane::settle(cx, &o);
    let after = assert_aligned(cx, &o, yellow, &word);
    assert!(
        after[2] - after[0] > (before[2] - before[0]) * 1.05,
        "{after:?} vs {before:?}"
    );
    let p = hit(cx, m::center(after));
    assert!(a <= p && p < b, "{p:?} not in {a:?}..{b:?}");
    // And a Page tone switch recolours it without a relayout.
    pane::run(cx, &o, "view.page_tone", json!({ "value": "dark" }));
    assert_aligned(
        cx,
        &o,
        m::built_in_color(&TonePalette::DARK, "yellow"),
        &word,
    );
    pane::close(cx, o);
}

/// Every Highlight style keeps WCAG AA contrast for every ink, in every tone (#21 rule 3);
/// the Note marker stands out from the page.
#[test]
fn highlight_swatches_and_note_markers_are_legible_in_every_tone() {
    for palette in [TonePalette::PAPER, TonePalette::SEPIA, TonePalette::DARK] {
        for style in obs_store::built_in_styles() {
            let paint = palette.paint(&style.appearance);
            assert_eq!(
                palette.check(style.appearance.look, paint.color),
                Ok(()),
                "{style:?}"
            );
            if paint.look == HighlightLook::Background {
                for (_, ink) in palette.inks() {
                    assert!(
                        contrast(ink, paint.color) >= 4.5,
                        "{style:?} in {palette:?}"
                    );
                }
            }
        }
        assert!(contrast(palette.note_marker, palette.page) >= 3.0);
        // Margin marks in other Bibles (#63) are thin bars: WCAG's 3:1 for graphics.
        for style in obs_store::built_in_styles() {
            let c = contrast(palette.paint(&style.appearance).mark, palette.page);
            assert!(c >= 3.0, "{} margin mark {c:.2}:1 in {palette:?}", style.id);
        }
        assert!(contrast(palette.underline, palette.page) >= 3.0);
    }
}

/// #65: while a re-anchoring job for TB is pending, its Marks are not painted (they may point
/// at text that moved); once the job is applied they are, over the same word. The test runs
/// the jobs (`pump`); the Shell applies their events, once a frame (`Shell::poll_jobs`).
#[gpui_kit::test]
fn marks_are_not_painted_while_their_resource_is_being_reanchored(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-reanchor");
    let (_, _, _, r) = word_in_view(cx, &o, 200.0);
    double_click(cx, &o, r);
    pane::press(cx, &o, "alt-2");
    let green = green(cx, &o);
    assert!(m::covers(m::union(&painted(green)), r));
    // Its anchor now says it was made against an older revision of TB.
    o.shell.update(cx, |s, _| {
        let session = s.session_mut();
        let before = session.annotations(None).unwrap().remove(0);
        let mut stale = before.clone();
        match stale.anchor.as_mut() {
            Some(obs_engine::Anchor::Passage {
                origin: Some(range),
                ..
            })
            | Some(obs_engine::Anchor::TextRange { range }) => {
                range.content_hash = "sha256:an-older-revision".into();
            }
            other => panic!("{other:?}"),
        }
        session
            .user
            .as_ref()
            .unwrap()
            .apply_changes(&[obs_engine::Change::update(
                obs_engine::Row::Annotation(before),
                obs_engine::Row::Annotation(stale),
            )])
            .unwrap();
        for _ in 0..3 {
            session
                .jobs()
                .submit_fn("Other work", |_| Ok::<_, String>(()));
        }
        let out = s
            .run("annotation.reanchor", &json!({ "resource": "test-bible" }))
            .unwrap();
        assert_eq!(out["queued"], json!(["test-bible"]));
    });
    for frame in 0..3 {
        pane::frames(cx, o.handle, 1);
        assert!(
            o.shell
                .read_with(cx, |s, _| s.session().is_reanchoring("test-bible")),
            "frame {frame}: still pending"
        );
        assert!(
            painted(green).is_empty(),
            "frame {frame}: not painted while re-anchoring is pending"
        );
    }
    for _ in 0..40 {
        let busy = o.shell.update(cx, |s, cx| {
            let session = s.session_mut();
            if session.reanchoring.is_busy() {
                session.jobs().pump(1);
            }
            cx.notify();
            s.session().reanchoring.is_busy()
        });
        pane::frames(cx, o.handle, 1);
        if !busy {
            break;
        }
    }
    pane::frames(cx, o.handle, 2);
    assert!(
        !o.shell
            .read_with(cx, |s, _| s.session().is_reanchoring("test-bible"))
    );
    assert!(
        m::covers(m::union(&painted(green)), r),
        "painted again once re-anchored"
    );
    pane::close(cx, o);
}

/// The Selection keys never act without a selection: Alt+1 with nothing selected highlights
/// nothing (the egui `annotation_keys`' guard).
#[gpui_kit::test]
fn a_selection_key_without_a_selection_does_nothing(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-no-selection");
    pane::press(cx, &o, "alt-1");
    assert!(annotations(cx, &o).is_empty());
    let _ = TabId(0);
    pane::close(cx, o);
}

/// A Highlight from the keyboard alone (#382): Shift+F10 on the pane selects the Verse at the
/// top and opens the menu; Shift+Tab goes back round the Selection's actions (Tab onward would
/// choose the Verse target) to a Highlight style; Enter highlights the Verse.
#[gpui_kit::test]
fn keyboard_only_highlight(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-keyboard");
    pane::press(cx, &o, "shift-f10");
    assert!(o.shell.read_with(cx, |s, _| s.context_menu().is_some()));
    pane::tab_back_to(cx, &o, "Green");
    pane::press(cx, &o, "enter");
    let stored = annotations(cx, &o);
    assert_eq!(stored.len(), 1);
    assert_eq!(
        stored[0].content,
        Content::Highlight {
            style: "green".into()
        }
    );
    // The keyboard is back in the pane.
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some("Test Bible"),
        "the pane has the keyboard"
    );
    pane::close(cx, o);
}

/// The pointer coming to rest on a Note marker shows its preview with only the frames GPUI
/// schedules for the move (no forced redraw), and a click on it opens the Note in Notes.
#[gpui_kit::test]
fn a_note_markers_preview_shows_with_the_pointer_and_a_click_opens_it(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-note-preview");
    let params = o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        let (unit, byte) = doc
            .verse_position(Verse::new(Book::Genesis, 30, 2))
            .unwrap();
        let range = doc.verse_range_at(unit, byte).unwrap();
        let sel = obs_reading::Selection {
            anchor: DocPos {
                unit,
                byte: range.start,
            },
            head: DocPos {
                unit,
                byte: range.end,
            },
            granularity: Default::default(),
        };
        obs_ui_gpui::annotate::selection_params(doc, &sel).unwrap()
    });
    let mut params = params;
    params["body"] = json!("Seen on hover.");
    pane::run(cx, &o, "annotation.note", params);
    pane::settle(cx, &o);
    let marker = m::rect(&m::layer(0).notes[0].bounds);
    let (x, y) = m::center(marker);
    pane::dispatch_move(cx, &o, gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y)));
    assert!(
        pane::drawn_labels(cx, &o)
            .iter()
            .any(|l| l == "Seen on hover."),
        "{:?}",
        pane::drawn_labels(cx, &o)
    );
    pane::dispatch_click(cx, &o, gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y)));
    let notes_open = o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .tabs()
            .any(|t| t.kind == obs_engine::TabKind::Tool(obs_engine::Tool::Notes))
    });
    assert!(notes_open, "notes.open opened the Notes Tool");
    pane::close(cx, o);
}

/// The popup Note editor's text, if it is open.
fn popup_body(cx: &mut TestAppContext, o: &Open) -> Option<String> {
    o.shell
        .read_with(cx, |s, _| s.popup_note().map(|e| e.body.clone()))
}

/// Whether the popup Note editor is open with its field holding the keyboard.
fn popup_has_keyboard(cx: &mut TestAppContext, o: &Open) -> bool {
    popup_body(cx, o).is_some()
        && pane::focused_label(cx, o).as_deref() == Some(obs_ui_gpui::note_editor::FIELD_NAME)
}

/// A click in the pane, well below the selection: away from the popup editor.
fn click_in_pane_away(cx: &mut TestAppContext, o: &Open) {
    let r = pane_rect(cx, o);
    pane::click(
        cx,
        o,
        gpui_kit::point(gpui_kit::px(r[0] + 30.0), gpui_kit::px(r[3] - 30.0)),
    );
}

/// The Note markers painted in the last frame.
fn note_markers() -> Vec<Rect> {
    m::layer(0)
        .notes
        .iter()
        .map(|n| m::rect(&n.bounds))
        .collect()
}

/// TB, its window active (GPUI tells focus changes only in the active window).
fn open_tb_active(cx: &mut TestAppContext, name: &str) -> Open {
    let o = open_tb(cx, name);
    cx.update_window(o.handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    o
}

/// Ctrl+Shift+N (Cmd+Shift+N on macOS), the Note Selection key.
const NOTE_KEY: &str = "secondary-shift-n";

#[gpui_kit::test]
fn a_note_saves_on_blur_and_survives_restart(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note");
    let study = o.shell.update(cx, |s, _| {
        s.run("notebook.create", &json!({ "name": "Study" }))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    });
    let top = pane_rect(cx, &o)[1];
    let (a, _, _, first) = word_in_view(cx, &o, top + 8.0);
    let (_, b, _, last) = word_in_view(cx, &o, first[3] + 1.0);
    // Drag from the first word to the end of the second: the toolbar comes up on release.
    let from = gpui_kit::point(
        gpui_kit::px(first[0] + 1.0),
        gpui_kit::px(m::center(first).1),
    );
    let to = gpui_kit::point(gpui_kit::px(last[2]), gpui_kit::px(m::center(last).1));
    pane::drag(cx, &o, from, to);
    assert!(pane::shows(cx, &o, "Note"), "{:?}", pane::labels(cx, &o));
    pane::click_label(cx, &o, "Note");
    assert!(popup_has_keyboard(cx, &o), "the editor takes the keyboard");
    // Ctrl+Z inside it is the field's own undo, not the app's (which would undo the new
    // Notebook).
    pane::press(cx, &o, "secondary-z");
    let notebooks = o
        .shell
        .read_with(cx, |s, _| s.session().notebooks().unwrap().len());
    assert_eq!(notebooks, 2);
    pane::type_text(cx, &o, "Jacob and Laban");
    // Pick the Notebook: the editor starts on the last used one (the default).
    pane::click_label(cx, &o, "Notebook: My Notebook");
    pane::click_label(cx, &o, "Study");
    assert!(annotations(cx, &o).is_empty());

    // Blur: a click in the text, away from the editor.
    click_in_pane_away(cx, &o);
    assert!(popup_body(cx, &o).is_none(), "the editor closed");
    let notes = annotations(cx, &o);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].body(), "Jacob and Laban");
    assert_eq!(notes[0].notebook_id, study);
    let range = notes[0].anchor.as_ref().unwrap().text_range().unwrap();
    assert_eq!((range.start as usize, range.end as usize), (a.byte, b.byte));

    // A marker at the end of the range; hovering it previews the Note.
    pane::settle(cx, &o);
    let end = *m::screen_rects(cx, &o, a, b).last().unwrap();
    let mk = note_markers();
    assert_eq!(mk.len(), 1, "{mk:?}");
    assert!(
        mk[0][0] >= end[2] && mk[0][0] - end[2] < 3.0,
        "{mk:?} vs {end:?}"
    );
    let (x, y) = m::center(mk[0]);
    pane::dispatch_move(cx, &o, gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y)));
    assert!(
        pane::drawn_labels(cx, &o)
            .iter()
            .any(|l| l == "Jacob and Laban"),
        "{:?}",
        pane::drawn_labels(cx, &o)
    );

    // Relaunch: the Note, its Notebook and its marker are back.
    let Open {
        handle,
        shell,
        pane: p,
        lab,
        ..
    } = o;
    drop(p);
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let mut session = support::reopen(&lab);
    session.appearance.reduce_motion = true;
    let o = pane::open_session(cx, session, lab, "test-bible", "Gen 30:1");
    cx.update_window(o.handle, |_, window, _| window.activate_window())
        .unwrap();
    let notes = annotations(cx, &o);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].body(), "Jacob and Laban");
    assert_eq!(notes[0].notebook_id, study);
    let end = *m::screen_rects(cx, &o, a, b).last().unwrap();
    let mk = note_markers();
    assert_eq!(mk.len(), 1);
    assert!(mk[0][0] >= end[2] && mk[0][0] - end[2] < 3.0);
    // The next Note starts in the Notebook last used, remembered by the User database.
    let top = pane_rect(cx, &o)[1];
    let (_, _, _, r) = word_in_view(cx, &o, top + 8.0);
    double_click(cx, &o, r);
    pane::press(cx, &o, NOTE_KEY);
    let notebook = o
        .shell
        .read_with(cx, |s, _| s.popup_note().map(|e| e.notebook.clone()));
    assert_eq!(notebook.as_deref(), Some(study.as_str()));
    assert!(pane::shows(cx, &o, "Notebook: Study"));
    // Ctrl+Enter saves.
    pane::type_text(cx, &o, "Second");
    pane::press(cx, &o, "secondary-enter");
    assert!(popup_body(cx, &o).is_none());
    assert_eq!(annotations(cx, &o).len(), 2);
    pane::close(cx, o);
}

#[gpui_kit::test]
fn an_empty_note_is_not_saved_and_esc_saves_a_written_one(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-esc");
    let top = pane_rect(cx, &o)[1];
    let (_, _, _, r) = word_in_view(cx, &o, top + 8.0);
    double_click(cx, &o, r);
    pane::press(cx, &o, NOTE_KEY);
    assert!(popup_body(cx, &o).is_some());
    // Alt+1 while typing is not a Highlight.
    pane::press(cx, &o, "alt-1");
    pane::press(cx, &o, "escape");
    assert!(popup_body(cx, &o).is_none());
    assert!(annotations(cx, &o).is_empty());
    double_click(cx, &o, r);
    pane::press(cx, &o, NOTE_KEY);
    pane::type_text(cx, &o, "kept");
    pane::press(cx, &o, "escape");
    let notes = annotations(cx, &o);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].body(), "kept");
    pane::close(cx, o);
}

/// The Note editor saves its text as typed (#186 review): white space is CommonMark, so four
/// leading spaces make a code block whose `**` shows as typed, and trimming them would turn it
/// bold. The text is pasted, not typed as in egui: Tab in the Note editor's field moves the
/// keyboard on, so the text's tab comes in by pasting (docs/dev/ui-gpui.md, #395's intended
/// differences).
#[gpui_kit::test]
fn the_note_editor_saves_white_space_as_typed(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-indent");
    let top = pane_rect(cx, &o)[1];
    let (_, _, _, r) = word_in_view(cx, &o, top + 8.0);
    double_click(cx, &o, r);
    pane::press(cx, &o, NOTE_KEY);
    let typed = "    **faith**  \n\n\t_hope_  \n";
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(typed.to_string()));
    pane::press(cx, &o, "secondary-v");
    pane::press(cx, &o, "escape");
    let notes = annotations(cx, &o);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].body(), typed);
    let shown = obs_model::parse_note_text(notes[0].body());
    assert_eq!(shown[0].text, "**faith**  ");
    assert!(shown[0].marks.is_empty(), "{:?}", shown[0].marks);
    pane::close(cx, o);
}

/// A Note whose save fails stays in its editor, text and error shown, even when another Note
/// is started; closing the window keeps it open until the Note is discarded.
#[gpui_kit::test]
fn a_note_that_fails_to_save_keeps_its_text(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-fail");
    let top = pane_rect(cx, &o)[1];
    let (_, _, _, r) = word_in_view(cx, &o, top + 8.0);
    double_click(cx, &o, r);
    pane::press(cx, &o, NOTE_KEY);
    pane::type_text(cx, &o, "precious words");
    // Its Notebook goes away underneath it: saving it fails.
    o.shell.update(cx, |s, _| s.set_popup_notebook("gone"));
    pane::press(cx, &o, "secondary-enter");
    assert_eq!(
        popup_body(cx, &o).as_deref(),
        Some("precious words"),
        "the editor stays open"
    );
    let shows_error = |cx: &mut TestAppContext| {
        pane::labels(cx, &o)
            .iter()
            .any(|t| t.ends_with("There is no Notebook gone"))
    };
    assert!(shows_error(cx), "{:?}", pane::labels(cx, &o));
    // Starting a Note again does not replace it.
    o.shell.update(cx, |s, cx| {
        s.annotate(o.tab, obs_ui_gpui::annotate::Annotate::Note, false, cx)
    });
    pane::frames(cx, o.handle, 1);
    assert_eq!(popup_body(cx, &o).as_deref(), Some("precious words"));
    assert!(shows_error(cx));
    assert!(annotations(cx, &o).is_empty());
    // Closing the window keeps it open, with the Note, until it is discarded.
    let mut v = gpui_kit::VisualTestContext::from_window(o.handle, cx);
    assert!(!v.simulate_close(), "the close is cancelled");
    assert_eq!(popup_body(cx, &o).as_deref(), Some("precious words"));
    pane::click_label(cx, &o, obs_ui_gpui::note_popup::DISCARD);
    assert!(popup_body(cx, &o).is_none());
    let mut v = gpui_kit::VisualTestContext::from_window(o.handle, cx);
    assert!(v.simulate_close());
    pane::close(cx, o);
}

/// A new revision of TB in its lab, under a file name of its own, with `edit` applied to the
/// text of unit `unit` (same length, so its spans still fit), put in the library as an Import
/// replacing it would: the library entry, then `Effect::Replaced`.
fn replace_tb(cx: &mut TestAppContext, o: &Open, unit: &str, edit: impl FnOnce(&mut String)) {
    let mut r = support::numbered_bible("test-bible", "Test Bible", "TB", false);
    let u = r.units.iter_mut().find(|u| u.id.as_str() == unit).unwrap();
    let len = u.text.len();
    edit(&mut u.text);
    assert_eq!(u.text.len(), len);
    r.manifest.revision = 2;
    r.manifest.content_hash = r.content_hash();
    let dir = o.lab.root.join("library");
    let path = (2..)
        .map(|n| dir.join(format!("test-bible-{n}.obr")))
        .find(|p| !p.exists())
        .unwrap();
    obs_store::write_obr(&r, &path).unwrap();
    o.shell.update(cx, |s, cx| {
        s.session_mut().library.add_file(&path).unwrap();
        s.session_mut()
            .workspace
            .push_effect(obs_engine::Effect::Replaced("test-bible".into()));
        cx.notify();
    });
    pane::frames(cx, o.handle, 3);
}

/// #259 AUD-UI-SHELL-5: a new revision of the Resource arriving while the popup Note editor is
/// open never makes the Note quote other words. Where the new revision has other text at the
/// selection, saving is refused and the editor keeps the text and says why; where it has the
/// same text there, the Note saves on it as usual, against the new revision.
#[gpui_kit::test]
fn a_revision_arriving_under_an_open_note_never_changes_its_quote(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-revision");
    let top = pane_rect(cx, &o)[1];
    let (a, b, word, r) = word_in_view(cx, &o, top + 8.0);
    let unit = o.pane.read_with(cx, |p, _| {
        p.view().doc.units[a.unit].id.as_str().to_string()
    });
    double_click(cx, &o, r);
    pane::press(cx, &o, NOTE_KEY);
    pane::type_text(cx, &o, "Started on the word");
    assert!(popup_body(cx, &o).is_some());
    // The same bytes now read XXXXX.
    replace_tb(cx, &o, &unit, |t| {
        t.replace_range(a.byte..b.byte, &"X".repeat(b.byte - a.byte));
    });
    pane::press(cx, &o, "secondary-enter");
    let quotes: Vec<String> = annotations(cx, &o)
        .iter()
        .filter_map(|n| Some(n.anchor.as_ref()?.text_range()?.quote.clone()))
        .collect();
    assert!(
        quotes.is_empty(),
        "selected quote={word:?}; saved quote={quotes:?}: a background revision must not \
         silently change a pending Note's selected quote"
    );
    assert_eq!(
        popup_body(cx, &o).as_deref(),
        Some("Started on the word"),
        "the editor stays open, with its text"
    );
    assert!(
        pane::labels(cx, &o)
            .iter()
            .any(|t| t.contains("TB changed")),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::click_label(cx, &o, obs_ui_gpui::note_popup::DISCARD);
    assert!(popup_body(cx, &o).is_none());

    // A word on a later line, and a revision that changes other text only (the X's go back,
    // and one letter before the word changes): the Note saves on it.
    let o = Open {
        pane: o
            .shell
            .read_with(cx, |s, _| s.pane(o.tab).cloned())
            .unwrap(),
        ..o
    };
    pane::settle(cx, &o);
    let (a, b, word, r) = word_in_view(cx, &o, r[3] + 1.0);
    let unit = o.pane.read_with(cx, |p, _| {
        p.view().doc.units[a.unit].id.as_str().to_string()
    });
    double_click(cx, &o, r);
    pane::press(cx, &o, NOTE_KEY);
    pane::type_text(cx, &o, "Still here");
    replace_tb(cx, &o, &unit, |t| {
        let at = if a.byte > 0 { 0 } else { b.byte + 1 };
        let c = t[at..].chars().next().unwrap();
        let to = if c == 'Q' { "Z" } else { "Q" };
        assert!(c.is_ascii(), "{t}");
        t.replace_range(at..at + 1, to);
    });
    pane::press(cx, &o, "secondary-enter");
    assert!(popup_body(cx, &o).is_none(), "saved");
    let notes = annotations(cx, &o);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].body(), "Still here");
    let range = notes[0].anchor.as_ref().unwrap().text_range().unwrap();
    assert_eq!(range.quote, word);
    let hash = o.shell.read_with(cx, |s, _| {
        s.session()
            .library
            .get("test-bible")
            .unwrap()
            .manifest
            .content_hash
            .clone()
    });
    assert_eq!(range.content_hash, hash);
    pane::close(cx, o);
}

/// A new revision arriving under the popup Note editor is read once (#395 review N3): the Note's
/// check of its quote uses the read its Tab has just made (`Shell::resource_doc`, the egui
/// Shell's `doc`).
#[gpui_kit::test]
fn a_revision_arriving_under_an_open_note_is_read_once(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-revision-read-once");
    let top = pane_rect(cx, &o)[1];
    let (a, _, _, r) = word_in_view(cx, &o, top + 8.0);
    let unit = o.pane.read_with(cx, |p, _| {
        p.view().doc.units[a.unit].id.as_str().to_string()
    });
    double_click(cx, &o, r);
    pane::press(cx, &o, NOTE_KEY);
    pane::type_text(cx, &o, "Started on the word");
    let before = obs_ui_gpui::comparison::resource_reads();
    replace_tb(cx, &o, &unit, |t| {
        let c = t[..1].chars().next().unwrap();
        let to = if c == 'Q' { "Z" } else { "Q" };
        assert!(c.is_ascii(), "{t}");
        t.replace_range(0..1, to);
    });
    assert_eq!(
        obs_ui_gpui::comparison::resource_reads() - before,
        1,
        "the new revision read once, for its Tab and the open Note"
    );
    assert_eq!(popup_body(cx, &o).as_deref(), Some("Started on the word"));
    pane::close(cx, o);
}

/// #65: an Orphaned annotation is listed under Needs attention with its quote and is not
/// drawn; selecting text in TB and clicking Re-attach here moves it there (drawn at once) and
/// clears its warning; Ctrl+Z makes it orphaned again.
#[gpui_kit::test]
fn reattach_moves_an_orphaned_annotation_to_the_selection_and_clears_its_warning(
    cx: &mut TestAppContext,
) {
    let o = open_tb_active(cx, "ann-reattach");
    let top = pane_rect(cx, &o)[1];
    let (a, b, word, _) = word_in_view(cx, &o, top + 60.0);
    // A Highlight made against an older revision of TB, on words this one no longer has.
    let unit = o
        .pane
        .read_with(cx, |p, _| p.view().doc.units[a.unit].id.clone());
    let id = o.shell.update(cx, |s, _| {
        let session = s.session_mut();
        let notebook = session.default_notebook().unwrap().id;
        let gone = obs_engine::Annotation {
            id: obs_store::annotation::new_id(),
            notebook_id: notebook,
            content: Content::Highlight {
                style: "yellow".into(),
            },
            anchor: Some(obs_engine::Anchor::TextRange {
                range: obs_engine::TextRange {
                    resource_id: "test-bible".into(),
                    unit,
                    start: a.byte as u32,
                    end: a.byte as u32 + 14,
                    quote: "vanished words".into(),
                    prefix: String::new(),
                    suffix: String::new(),
                    content_hash: "sha256:an-older-revision".into(),
                    native_ref: None,
                    whole_verses: false,
                    orphaned: false,
                    checked_hash: None,
                },
            }),
            created_at: 1,
            modified_at: 1,
        };
        let id = gone.id.clone();
        session
            .user
            .as_ref()
            .unwrap()
            .apply_changes(&[obs_engine::Change::insert(obs_engine::Row::Annotation(
                gone,
            ))])
            .unwrap();
        id
    });
    // Re-anchoring (the library-load job) cannot find it: it is orphaned, and says so.
    pane::run(
        cx,
        &o,
        "annotation.reanchor",
        json!({ "resource": "test-bible" }),
    );
    // Inline jobs run when pumped (the egui harness's frames run them).
    for _ in 0..20 {
        let busy = o.shell.update(cx, |s, cx| {
            let session = s.session_mut();
            if session.reanchoring.is_busy() {
                session.jobs().pump(1);
            }
            cx.notify();
            s.session().reanchoring.is_busy()
        });
        pane::frames(cx, o.handle, 1);
        if !busy {
            break;
        }
    }
    pane::frames(cx, o.handle, 2);
    let orphaned = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.session().annotation(&id).unwrap().is_orphaned()
        })
    };
    assert!(orphaned(cx));
    let toast = o.shell.read_with(cx, |s, _| s.toast().map(str::to_string));
    assert!(
        toast
            .as_deref()
            .is_some_and(|t| t.contains("1 needs attention")),
        "the report toast: {toast:?}"
    );
    let yellow = m::built_in_color(&m::palette(cx, &o), "yellow");
    pane::settle(cx, &o);
    assert!(painted(yellow).is_empty(), "an orphan is not drawn");

    // Notes → Needs attention lists it with its quote and the warning.
    pane::run(cx, &o, "tool.notes", json!({}));
    pane::frames(cx, o.handle, 10);
    pane::click_label(cx, &o, obs_ui_gpui::notes::NEEDS_ATTENTION);
    pane::frames(cx, o.handle, 10);
    let texts = |cx: &mut TestAppContext| {
        pane::frames(cx, o.handle, 1);
        support::windows::all_shown(cx, o.handle)
    };
    let warning =
        |cx: &mut TestAppContext| texts(cx).iter().any(|t| t.contains("was not found in TB"));
    assert!(warning(cx), "{:?}", texts(cx));
    let cards = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, cx| {
            s.notes_view().map_or(0, |v| v.read(cx).cards().len())
        })
    };
    assert_eq!(cards(cx), 1);
    assert!(
        !pane::shows(cx, &o, "Keep without anchor"),
        "a Highlight cannot lose its text"
    );

    // Select the word in TB (where it is now, beside the Notes Tool), then Re-attach here.
    pane::settle(cx, &o);
    let r = m::union(&m::screen_rects(cx, &o, a, b));
    double_click(cx, &o, r);
    assert!(has_selection(cx, &o));
    pane::frames(cx, o.handle, 2);
    pane::click_label(cx, &o, "Re-attach here");
    pane::frames(cx, o.handle, 10);
    let a2 = o
        .shell
        .read_with(cx, |s, _| s.session().annotation(&id).unwrap());
    assert!(!a2.is_orphaned());
    let range = a2.anchor.as_ref().unwrap().text_range().unwrap();
    assert_eq!(range.quote, word);
    assert_eq!((range.start as usize, range.end as usize), (a.byte, b.byte));
    assert!(!warning(cx), "the warning is gone: {:?}", texts(cx));
    assert_eq!(cards(cx), 0);
    assert!(
        texts(cx)
            .iter()
            .any(|t| t.starts_with("Nothing needs attention")),
        "{:?}",
        texts(cx)
    );
    // Drawn over the word at once (the selection made way for it).
    assert!(!has_selection(cx, &o));
    pane::settle(cx, &o);
    let rects = painted(yellow);
    assert!(m::covers(m::union(&rects), r), "{rects:?} vs word {r:?}");

    // One undo step: orphaned again, not drawn, listed again.
    pane::press(cx, &o, "secondary-z");
    pane::frames(cx, o.handle, 5);
    assert!(orphaned(cx));
    pane::settle(cx, &o);
    assert!(painted(yellow).is_empty());
    assert!(warning(cx));
    pane::close(cx, o);
}
