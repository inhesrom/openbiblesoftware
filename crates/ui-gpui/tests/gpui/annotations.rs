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

/// Put a Note on the full text of Genesis 30:2 and show its margin card.
fn show_margin_note(cx: &mut TestAppContext, o: &Open, body: &str) {
    show_margin_note_at(cx, o, 2, body);
}

fn show_margin_note_at(cx: &mut TestAppContext, o: &Open, verse: u16, body: &str) {
    let mut note = o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        let (unit, byte) = doc
            .verse_position(Verse::new(Book::Genesis, 30, verse))
            .unwrap();
        let range = doc.verse_range_at(unit, byte).unwrap();
        let selection = obs_reading::Selection {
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
        obs_ui_gpui::annotate::selection_params(doc, &selection).unwrap()
    });
    note["body"] = json!(body);
    pane::run(cx, o, "annotation.note", note);
    pane::run(
        cx,
        o,
        "view.note_display",
        json!({"tab": o.tab.0, "value": "margin"}),
    );
    pane::settle(cx, o);
}

/// Static text reaches platform accessibility adapters through the Label's value.
fn margin_text_visible(cx: &mut TestAppContext, o: &Open, text: &str) -> bool {
    use crate::support::Driver as _;

    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window.elements().iter().any(|element| {
            element.visible()
                && element.role() == Some(gpui_kit::Role::Label)
                && element.value() == Some(text)
        })
    })
    .unwrap()
}

/// A margin card starts compact, expands to show more of the Note, and disappears in Icons mode.
#[gpui_kit::test]
fn a_margin_card_expands_and_disappears_in_icons_mode(cx: &mut TestAppContext) {
    use gpui_kit::{VisualTestContext, px, size};

    let o = open_tb(cx, "ann-note-margin-card");
    let resize = |cx: &mut TestAppContext, width, height| {
        VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(width), px(height)));
        pane::settle(cx, &o);
    };
    resize(cx, 1400.0, 900.0);
    show_margin_note(
        cx,
        &o,
        "First margin line\nSecond margin line\nThird margin line\nFourth margin line",
    );
    assert!(margin_text_visible(cx, &o, "My Notebook"));
    assert!(!pane::shows(cx, &o, "Open Note in My Notebook"));
    assert!(margin_text_visible(cx, &o, "First margin line"));
    assert!(margin_text_visible(cx, &o, "…"));
    assert!(!margin_text_visible(cx, &o, "Fourth margin line"));
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);
    assert!(pane::shows(cx, &o, "Collapse Note"));
    assert!(margin_text_visible(cx, &o, "Fourth margin line"));
    assert!(!margin_text_visible(cx, &o, "…"));
    pane::click_label(cx, &o, "Collapse Note");
    assert!(!margin_text_visible(cx, &o, "Fourth margin line"));
    pane::click_label(cx, &o, "Note: First margin line");
    assert!(margin_text_visible(cx, &o, "Fourth margin line"));
    resize(cx, 380.0, 580.0);
    o.pane.read_with(cx, |p, _| {
        assert!(p.note_margin_bounds().is_none(), "narrow pane uses Icons");
        assert_eq!(p.mark_layer().notes.len(), 1, "the marker stays visible");
    });
    assert!(!margin_text_visible(cx, &o, "First margin line"));
    o.shell.read_with(cx, |s, _| {
        assert_eq!(
            s.session().workspace.tab(o.tab).unwrap().note_display,
            obs_engine::NoteDisplay::Margin
        );
    });
    resize(cx, 1400.0, 900.0);
    assert!(
        margin_text_visible(cx, &o, "First margin line"),
        "widening restores Margin without another command"
    );
    pane::run(
        cx,
        &o,
        "view.note_display",
        json!({"tab": o.tab.0, "value": "icons"}),
    );
    pane::settle(cx, &o);
    assert!(!margin_text_visible(cx, &o, "First margin line"));
    assert!(!o.pane.read_with(cx, |p, _| p.mark_layer().notes.is_empty()));
    pane::close(cx, o);
}

/// Port of egui's `hidden_draws_no_notes_and_the_view_menu_sets_the_focused_tab`.
#[gpui_kit::test]
fn hidden_draws_no_notes_and_the_view_menu_sets_the_focused_tab(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-margin-view-menu");
    show_margin_note(cx, &o, "A Note on this verse");
    let (_, _, _, word) = word_in_view(cx, &o, 200.0);
    double_click(cx, &o, word);
    pane::press(cx, &o, "alt-2");
    let highlight = green(cx, &o);
    assert!(!painted(highlight).is_empty());
    assert!(margin_text_visible(cx, &o, "A Note on this verse"));

    let choose = |cx: &mut TestAppContext, mode| {
        pane::click_label(cx, &o, "View");
        pane::click_label(cx, &o, "Note display");
        for label in ["Icons", "Margin", "Hidden"] {
            assert!(
                pane::shows(cx, &o, label),
                "missing Note display choice {label}"
            );
        }
        pane::click_label(cx, &o, mode);
        pane::settle(cx, &o);
    };
    let display = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.session().workspace.tab(o.tab).unwrap().note_display
        })
    };
    choose(cx, "Hidden");
    assert_eq!(display(cx), obs_engine::NoteDisplay::Hidden);
    assert!(o.pane.read_with(cx, |p, _| p.mark_layer().notes.is_empty()));
    assert!(!margin_text_visible(cx, &o, "A Note on this verse"));
    assert!(!painted(highlight).is_empty(), "Hidden affects only Notes");

    choose(cx, "Margin");
    assert_eq!(display(cx), obs_engine::NoteDisplay::Margin);
    assert!(margin_text_visible(cx, &o, "A Note on this verse"));
    pane::close(cx, o);
}

#[gpui_kit::test]
fn an_empty_margin_note_has_a_visible_label(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-note-margin-empty");
    show_margin_note(cx, &o, "");
    assert!(margin_text_visible(cx, &o, "Empty Note"));
    pane::close(cx, o);
}

/// As egui's chevron takes the click, a click on a margin card's control keeps the Bible's
/// selection and leaves the keyboard on the control.
#[gpui_kit::test]
fn clicking_a_margin_card_keeps_the_bible_selection(cx: &mut TestAppContext) {
    let o = open_tb(cx, "ann-note-margin-click-keeps-selection");
    show_margin_note(cx, &o, "First margin line\nSecond\nThird\nFourth");
    let (_, _, _, word) = word_in_view(cx, &o, 200.0);
    double_click(cx, &o, word);
    assert!(has_selection(cx, &o));
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);
    assert!(pane::shows(cx, &o, "Collapse Note"));
    assert!(
        has_selection(cx, &o),
        "a click on the card does not clear the selection"
    );
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some("Collapse Note"),
        "the Bible does not take the keyboard from the chevron"
    );
    pane::close(cx, o);
}

/// A double-click on a margin card's chevron does not select a Bible word.
#[gpui_kit::test]
fn double_clicking_a_margin_chevron_selects_no_bible_word(cx: &mut TestAppContext) {
    use crate::support::Driver as _;

    let o = open_tb(cx, "ann-note-margin-double-click-chevron");
    show_margin_note(cx, &o, "First margin line\nSecond\nThird\nFourth");
    let chevron = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window.find_by_label("Expand Note").bounds().center()
        })
        .unwrap();
    assert!(!has_selection(cx, &o));
    pane::multi_click(cx, &o, chevron, 2);
    pane::settle(cx, &o);
    assert!(
        !has_selection(cx, &o),
        "a double-click on the chevron selects no word"
    );
    assert!(!o.pane.read_with(cx, |p, _| p.toolbar()));
    pane::close(cx, o);
}

/// A right-click on a margin card opens no reading menu and selects nothing.
#[gpui_kit::test]
fn right_clicking_a_margin_card_opens_no_reading_menu(cx: &mut TestAppContext) {
    use crate::support::Driver as _;

    let o = open_tb(cx, "ann-note-margin-right-click");
    show_margin_note(cx, &o, "First margin line\nSecond\nThird\nFourth");
    let body = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .find_by_label("Note: First margin line")
                .bounds()
                .center()
        })
        .unwrap();
    pane::right_click(cx, &o, body);
    assert!(
        o.shell.read_with(cx, |s, _| s.context_menu().is_none()),
        "no reading menu: {:?}",
        pane::labels(cx, &o)
    );
    assert!(!has_selection(cx, &o), "nothing is selected for a menu");
    pane::close(cx, o);
}

/// Switching out of Margin mode closes its reference preview without pointer motion.
#[gpui_kit::test]
fn a_margin_reference_preview_closes_when_its_card_disappears(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    let o = open_tb_active(cx, "ann-note-margin-hide-preview");
    show_margin_note(cx, &o, "See Gen 30:8.");
    let at = cx
        .update_window(o.handle, |_, window, _| {
            window
                .elements()
                .iter()
                .find(|e| {
                    e.visible()
                        && e.role() == Some(gpui_kit::Role::Link)
                        && e.label() == Some("Gen 30:8")
                })
                .expect("visible margin link")
                .bounds()
                .center()
        })
        .unwrap();
    pane::dispatch_move(cx, &o, at);
    pane::frames(cx, o.handle, 2);
    assert!(
        o.shell
            .read_with(cx, |s, _| s.reference_preview().is_some())
    );
    pane::run(
        cx,
        &o,
        "view.note_display",
        json!({"tab": o.tab.0, "value": "icons"}),
    );
    pane::settle(cx, &o);
    assert!(
        o.shell
            .read_with(cx, |s, _| s.reference_preview().is_none())
    );
    pane::close(cx, o);
}

/// Leaving one reference must not clear a preview claimed by the next reference.
#[gpui_kit::test]
fn moving_directly_between_margin_links_switches_the_preview(cx: &mut TestAppContext) {
    use crate::support::Driver as _;

    let o = open_tb_active(cx, "ann-note-margin-hover-transfer");
    show_margin_note(cx, &o, "See Gen 30:8.\nSee Gen 30:9.");
    let link_centers = cx
        .update_window(o.handle, |_, window, _| {
            let elements = window.elements();
            ["Gen 30:8", "Gen 30:9"].map(|label| {
                elements
                    .iter()
                    .find(|e| {
                        e.visible()
                            && e.role() == Some(gpui_kit::Role::Link)
                            && e.label() == Some(label)
                    })
                    .expect("visible margin link")
                    .bounds()
                    .center()
            })
        })
        .unwrap();
    let preview = |cx: &mut TestAppContext| {
        o.shell
            .read_with(cx, |s, _| s.reference_preview().map(|p| (p.span, p.at)))
    };
    pane::dispatch_move(cx, &o, link_centers[0]);
    pane::frames(cx, o.handle, 2);
    let (first, at) = preview(cx).expect("first reference preview opens");
    assert_eq!(at, link_centers[0]);

    pane::dispatch_move(cx, &o, link_centers[1]);
    pane::frames(cx, o.handle, 2);
    let (second, at) = preview(cx).expect("second reference preview survives the old link's exit");
    assert_ne!(first, second);
    assert_eq!(at, link_centers[1]);
    pane::close(cx, o);
}

/// A stationary pointer keeps its preview while the link still covers it, not its entry point.
#[gpui_kit::test]
fn a_margin_reference_preview_tracks_the_pointer_while_its_card_scrolls(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    use gpui_kit::{InputEvent as _, Modifiers, ScrollDelta, ScrollEvent, TouchPhase, point, px};

    let o = open_tb_active(cx, "ann-note-margin-scroll-preview");
    let note: String = (2..=60).map(|n| format!("Note line {n}\n")).collect();
    show_margin_note(cx, &o, &format!("See Gen 30:8.\n{note}"));
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);
    let link = cx
        .update_window(o.handle, |_, window, _| {
            window
                .elements()
                .iter()
                .find(|e| {
                    e.visible()
                        && e.role() == Some(gpui_kit::Role::Link)
                        && e.label() == Some("Gen 30:8")
                })
                .expect("visible margin link")
                .bounds()
        })
        .unwrap();
    let point_at = |fraction| point(link.center().x, link.top() + link.size.height * fraction);
    let preview = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.reference_preview()
                .is_some_and(|p| p.parts.iter().any(|p| p.label == "Gen 30:8"))
        })
    };
    pane::dispatch_move(cx, &o, point_at(0.8));
    assert!(preview(cx), "entering the link shows its preview");
    let at = point_at(0.2);
    pane::dispatch_move(cx, &o, at);
    let wheel = |cx: &mut TestAppContext, rows: f32| {
        pane::dispatch(
            cx,
            &o,
            ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.0), -link.size.height * rows)),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: Default::default(),
            }
            .to_platform_input(),
        );
    };
    wheel(cx, 0.45);
    assert!(preview(cx), "the live pointer remains over the link");
    wheel(cx, 1.0);
    assert!(!preview(cx), "the link has passed the stationary pointer");
    pane::close(cx, o);
}

/// As in egui's margin, a reference previews and navigates rather than editing the Note.
#[gpui_kit::test]
fn a_bible_reference_in_a_margin_card_previews_and_navigates(cx: &mut TestAppContext) {
    use crate::support::Driver as _;

    let o = open_tb_active(cx, "ann-note-margin-link");
    pane::run(cx, &o, "library.move", json!({"id": "test-bible", "to": 0}));
    show_margin_note(cx, &o, "See Gen 30:8.");
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);
    let link = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window.elements().into_iter().find_map(|e| {
                (e.visible()
                    && e.role() == Some(gpui_kit::Role::Link)
                    && e.label() == Some("Gen 30:8"))
                .then(|| e.bounds().center())
            })
        })
        .unwrap()
        .expect("the margin reference is a visible link");
    pane::dispatch_move(cx, &o, link);
    pane::frames(cx, o.handle, 2);
    o.shell.read_with(cx, |s, _| {
        let preview = s.reference_preview().expect("reference preview on hover");
        assert_eq!(preview.tab, o.tab);
        assert!(preview.parts.iter().any(|p| p.label == "Gen 30:8"));
    });
    pane::dispatch_click(cx, &o, link);
    pane::settle(cx, &o);
    o.shell.read_with(cx, |s, _| {
        let tab = s.session().workspace.tab(o.tab).unwrap();
        assert_eq!(
            tab.history.current(),
            Some(Verse::new(Book::Genesis, 30, 8))
        );
        assert!(
            s.card_edit().is_none(),
            "following a link must not edit the Note"
        );
    });
    pane::close(cx, o);
}

/// Keyboard activation and scrolling stay inside the Note card, not the Bible.
#[gpui_kit::test]
fn a_margin_note_opens_and_scrolls_from_the_keyboard(cx: &mut TestAppContext) {
    use crate::support::Driver as _;

    let o = open_tb_active(cx, "ann-note-margin-keys");
    let note: String = (1..=60).map(|n| format!("Note line {n}\n")).collect();
    show_margin_note(cx, &o, &note);
    let bible_y = |cx: &mut TestAppContext| o.pane.update(cx, |p, _| p.view_mut().position().0);
    let before = bible_y(cx);
    pane::tab_to(cx, &o, "Expand Note");
    pane::dispatch_key(cx, &o, "space");
    pane::settle(cx, &o);
    assert!(pane::shows(cx, &o, "Collapse Note"));
    assert_eq!(bible_y(cx), before, "Space must not page the Bible");
    pane::dispatch_key(cx, &o, "space");
    assert!(pane::shows(cx, &o, "Expand Note"));
    pane::tab_to(cx, &o, "Note: Note line 1");
    pane::dispatch_key(cx, &o, "enter");
    pane::settle(cx, &o);
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some("Note: Note line 1")
    );

    let last_line_visible = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, _| {
            window
                .elements()
                .iter()
                .any(|e| e.visible() && e.value() == Some("Note line 60"))
        })
        .unwrap()
    };
    assert!(!last_line_visible(cx));
    pane::dispatch_key(cx, &o, "end");
    assert!(
        last_line_visible(cx),
        "End reveals the last line in the card"
    );
    assert_eq!(bible_y(cx), before, "the Bible stays in place");
    pane::dispatch_key(cx, &o, "home");
    assert!(
        !last_line_visible(cx),
        "Home returns to the start of the card"
    );
    pane::close(cx, o);
}

/// Links outside the scroll viewport cannot take keyboard focus.
#[gpui_kit::test]
fn margin_link_tab_stops_follow_the_card_viewport(cx: &mut TestAppContext) {
    use crate::support::Driver as _;

    let o = open_tb_active(cx, "ann-note-margin-link-keys");
    let middle: String = (2..60).map(|n| format!("Note line {n}\n")).collect();
    show_margin_note(cx, &o, &format!("See Gen 30:8.\n{middle}See Gen 30:9."));
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);
    let links = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, _| {
            window
                .elements()
                .iter()
                .filter_map(|e| {
                    let label = e.label()?;
                    (e.role() == Some(gpui_kit::Role::Link)
                        && matches!(label, "Gen 30:8" | "Gen 30:9"))
                    .then(|| label.to_string())
                })
                .collect::<Vec<_>>()
        })
        .unwrap()
    };
    let body = "Note: See Gen 30:8.";
    assert_eq!(links(cx), ["Gen 30:8"]);
    pane::tab_to(cx, &o, "Gen 30:8");
    pane::dispatch_key(cx, &o, "end");
    assert_eq!(links(cx), ["Gen 30:9"]);
    assert_eq!(pane::focused_label(cx, &o).as_deref(), Some(body));
    pane::dispatch_key(cx, &o, "home");
    assert_eq!(links(cx), ["Gen 30:8"]);
    pane::dispatch_key(cx, &o, "end");
    pane::tab_to(cx, &o, "Gen 30:9");
    pane::run(
        cx,
        &o,
        "view.note_display",
        json!({"tab": o.tab.0, "value": "icons"}),
    );
    pane::settle(cx, &o);
    assert!(
        cx.update_window(o.handle, |_, window, cx| {
            o.pane.read(cx).focus_handle().is_focused(window)
        })
        .unwrap(),
        "switching to Icons returns focus from the hidden link to the Bible"
    );
    pane::close(cx, o);
}

/// A margin reference wrapped over two rows keeps its preview as the pointer moves from one
/// row's piece straight onto the next (the Notes Tool's
/// `a_wrapped_note_reference_keeps_its_preview_moving_between_its_lines`).
#[gpui_kit::test]
fn a_wrapped_margin_reference_keeps_its_preview_moving_between_its_rows(cx: &mut TestAppContext) {
    use crate::support::Driver as _;

    let o = open_tb_active(cx, "ann-note-margin-wrapped-hover");
    // References after fillers of every length: at least one of them wraps over two rows.
    let body = (1..30)
        .map(|n| format!("{} Gen 30:8", "x".repeat(n)))
        .collect::<Vec<_>>()
        .join(" ");
    show_margin_note(cx, &o, &body);
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);
    // Each visible piece by its link (`note-margin-link-{body}-{line}-{k}-{start}-{end}-{j}`).
    let pieces = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            let mut by_link = std::collections::BTreeMap::<String, Vec<_>>::new();
            for e in window.elements() {
                let Some(name) = e.path().iter().rev().find_map(|p| match p {
                    gpui_kit::ElementId::Name(n) if n.starts_with("note-margin-link-") => {
                        Some(n.to_string())
                    }
                    _ => None,
                }) else {
                    continue;
                };
                if !e.visible() {
                    continue;
                }
                let link = name.rsplitn(4, '-').nth(3).unwrap().to_string();
                by_link.entry(link).or_default().push(e.bounds());
            }
            by_link
        })
        .unwrap();
    let mut wrapped = pieces
        .into_values()
        .find(|p| p.len() >= 2)
        .expect("a visible reference wrapped over two rows");
    wrapped.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
    let (first, second) = (wrapped[0], wrapped[1]);
    assert!(second.top() >= first.bottom(), "{first:?} then {second:?}");
    let shown = |cx: &mut TestAppContext| {
        o.shell
            .read_with(cx, |s, _| s.reference_preview().is_some())
    };
    pane::dispatch_move(cx, &o, first.center());
    pane::frames(cx, o.handle, 2);
    assert!(shown(cx), "the first row's piece previews the reference");
    // One move, straight onto the second row's piece.
    pane::dispatch_move(cx, &o, second.center());
    pane::frames(cx, o.handle, 2);
    assert!(shown(cx), "the preview hid on the reference's second row");
    // Off the reference (onto the Bible text), it hides.
    let text = o.pane.read_with(cx, |p, _| p.bounds().center());
    pane::dispatch_move(cx, &o, gpui_kit::point(text.x, second.center().y));
    pane::frames(cx, o.handle, 2);
    assert!(!shown(cx), "the preview stays off the reference");
    pane::close(cx, o);
}

/// A single logical link stays focused after its first wrapped fragment scrolls away.
#[gpui_kit::test]
fn a_wrapped_margin_link_keeps_focus_while_it_scrolls(cx: &mut TestAppContext) {
    use crate::support::Driver as _;

    let o = open_tb_active(cx, "ann-note-margin-wrap-link");
    let name = "wrapped reference ".repeat(85);
    let body = format!(
        "[{name}](<Gen 30:8>) {} Gen 30:9. Finalword",
        "ordinary text ".repeat(85)
    );
    show_margin_note(cx, &o, &body);
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);
    let link = format!("{}…", &name[..120]);
    let visible = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, _| {
            window
                .elements()
                .iter()
                .filter_map(|e| {
                    (e.role() == Some(gpui_kit::Role::Link))
                        .then_some(e.label()?)
                        .filter(|l| *l == link || *l == "Gen 30:9")
                        .map(str::to_owned)
                })
                .collect::<Vec<_>>()
        })
        .unwrap()
    };
    let first_fragment = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, _| {
            window
                .elements()
                .iter()
                .find(|e| {
                    e.role() == Some(gpui_kit::Role::Link) && e.label() == Some(link.as_str())
                })
                .expect("visible reference")
                .path()
                .to_vec()
        })
        .unwrap()
    };
    assert_eq!(visible(cx), [link.as_str()]);
    pane::tab_to(cx, &o, &link);
    let focused = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, cx| window.focused(cx))
            .unwrap()
    };
    let original = focused(cx).expect("link holds keyboard focus");
    let at_top = first_fragment(cx);
    pane::dispatch_key(cx, &o, "pagedown");
    assert!(focused(cx).is_some_and(|handle| handle == original));
    assert_eq!(pane::focused_label(cx, &o).as_deref(), Some(link.as_str()));
    assert_eq!(visible(cx), [link.as_str()]);
    assert_ne!(
        first_fragment(cx),
        at_top,
        "a different wrap must not inherit the first fragment's identity"
    );
    pane::dispatch_key(cx, &o, "home");
    assert_eq!(
        first_fragment(cx),
        at_top,
        "the original wrap keeps its identity"
    );
    pane::dispatch_key(cx, &o, "end");
    assert_eq!(visible(cx), ["Gen 30:9"]);
    assert!(
        cx.update_window(o.handle, |_, window, _| {
            window.elements().iter().any(|el| {
                el.visible()
                    && el.role() == Some(gpui_kit::Role::Label)
                    && el.value().is_some_and(|text| text.contains("Finalword"))
            })
        })
        .unwrap(),
        "the last visible wrap must expose its text separately from the link and card summary"
    );
    assert!(
        focused(cx).is_some_and(|handle| handle != original),
        "the scrolled-out link must relinquish keyboard focus"
    );
    assert!(pane::focused_label(cx, &o).is_some_and(|label| label.starts_with("Note: ")));
    pane::press(cx, &o, "tab");
    assert_eq!(pane::focused_label(cx, &o).as_deref(), Some("Gen 30:9"));
    pane::dispatch_key(cx, &o, "enter");
    pane::settle(cx, &o);
    o.shell.read_with(cx, |shell, _| {
        let tab = shell.session().workspace.tab(o.tab).unwrap();
        assert_eq!(
            tab.history.current(),
            Some(Verse::new(Book::Genesis, 30, 9))
        );
        assert!(
            shell.card_edit().is_none(),
            "Enter on a link must not edit the Note"
        );
    });
    pane::close(cx, o);
}

/// Measuring a second expanded Note must not evict the visible link with keyboard focus.
#[gpui_kit::test]
fn a_margin_link_keeps_focus_when_another_note_fills_the_layout_cache(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-margin-cache-focus");
    show_margin_note_at(cx, &o, 2, "See Gen 30:8.\nFirst card ends here.");
    pane::click_label(cx, &o, "Note: See Gen 30:8.");
    pane::settle(cx, &o);

    let long: String = (1..=2150)
        .map(|row| format!("Second Note row {row:04}\n"))
        .collect();
    show_margin_note_at(cx, &o, 4, &long);
    pane::click_label(cx, &o, "Note: Second Note row 0001");
    // The click leaves the keyboard on the second card: the first card's link is before it.
    pane::tab_back_to(cx, &o, "Gen 30:8");
    assert!(
        o.pane.read_with(cx, |p, _| p.margin_layout_pending()),
        "focus the first link while the second Note still has layouts in flight"
    );
    pane::settle(cx, &o);
    assert!(margin_text_visible(cx, &o, "See Gen 30:8."));
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some("Gen 30:8"),
        "measuring the second Note must not steal focus from the first Note's visible link"
    );
    pane::close(cx, o);
}

/// The preview link must keep focus when its own long Note finishes expanding.
#[gpui_kit::test]
fn a_margin_link_keeps_focus_when_its_own_long_note_finishes_expanding(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-margin-own-expansion-focus");
    let mut note = String::from("See Gen 30:8.\n");
    note.extend((1..=2150).map(|row| format!("Expanded Note row {row:04}\n")));
    show_margin_note(cx, &o, &note);
    pane::click_label(cx, &o, "Note: See Gen 30:8.");
    pane::tab_to(cx, &o, "Gen 30:8");
    assert!(
        o.pane.read_with(cx, |p, _| p.margin_layout_pending()),
        "focus the first reference while the same Note is still measuring"
    );
    pane::settle(cx, &o);
    assert!(margin_text_visible(cx, &o, "See Gen 30:8."));
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some("Gen 30:8"),
        "expanding this Note must not steal focus from its own visible reference"
    );
    pane::close(cx, o);
}

/// Preview blank-row compression must not change a visible link's keyboard identity.
#[gpui_kit::test]
fn a_margin_link_keeps_focus_when_expansion_restores_blank_rows(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-margin-blank-row-focus");
    let mut note = String::from("Opening\n\n\nSee Gen 30:8.\n");
    note.extend((1..=2150).map(|row| format!("Expanded Note row {row:04}\n")));
    show_margin_note(cx, &o, &note);
    pane::click_label(cx, &o, "Expand Note");
    let link = "Gen 30:8";
    pane::tab_to(cx, &o, link);
    assert!(
        o.pane.read_with(cx, |p, _| p.margin_layout_pending()),
        "focus the link before the blank rows are restored"
    );
    pane::settle(cx, &o);
    assert!(
        pane::shows(cx, &o, link),
        "link stays visible after expansion"
    );
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some(link),
        "restoring blank rows must not steal focus from the same visible Note link"
    );
    pane::close(cx, o);
}

/// More distinct rows than the pane's snippet cache can hold still settle and remain readable.
#[gpui_kit::test]
fn a_margin_note_larger_than_the_snippet_cache_settles(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-margin-long-layout");
    let note: String = (1..=2050).map(|n| format!("Note row {n:04}\n")).collect();
    show_margin_note(cx, &o, &note);
    pane::tab_to(cx, &o, "Note: Note row 0001");
    // Release Enter to activate the button, then draw one frame, not the whole layout queue.
    use gpui_kit::InputEvent as _;
    cx.update_window(o.handle, |_, window, cx| {
        let enter = gpui_kit::Keystroke::parse_with_os("enter", cx.platform_info().os).unwrap();
        window.dispatch_keystroke(enter.clone(), cx);
        window.dispatch_event(
            gpui_kit::KeyUpEvent { keystroke: enter }.to_platform_input(),
            cx,
        );
    })
    .unwrap();
    use crate::support::Driver as _;
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        assert!(o.pane.read(cx).margin_layout_pending());
        let end = gpui_kit::Keystroke::parse_with_os("end", cx.platform_info().os).unwrap();
        window.dispatch_keystroke(end, cx);
    })
    .unwrap();
    pane::settle(cx, &o);
    assert!(margin_text_visible(cx, &o, "Note row 2050"));
    pane::dispatch_key(cx, &o, "home");
    assert!(
        obs_ui_gpui::reading::observed::snippets()
            .iter()
            .any(|text| text == "Note row 0001")
    );
    pane::close(cx, o);
}

/// A covered Bible stops measuring its expanded Note and resumes when shown again.
#[gpui_kit::test]
fn covering_a_bible_tab_suspends_its_note_margin_measurement(cx: &mut TestAppContext) {
    let o = pane::open(
        cx,
        "ann-note-margin-covered-measurement",
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("cover", "Cover Bible", "CB", false),
        ],
        "test-bible",
        "Gen 30:1",
    );
    let note: String = (1..=2150)
        .map(|row| format!("Covered row {row:04}\n"))
        .collect();
    show_margin_note(cx, &o, &note);
    pane::click_label(cx, &o, "Expand Note");
    assert!(
        o.pane.read_with(cx, |p, _| p.margin_layout_pending()),
        "cover the Bible while Note measurement is still pending"
    );
    pane::run(
        cx,
        &o,
        "resource.open",
        json!({"id": "cover", "split": false}),
    );
    o.shell.read_with(cx, |s, _| {
        let workspace = &s.session().workspace;
        let panel = workspace.panel_of(o.tab).expect("original Bible Panel");
        let active = workspace.active_in(panel).expect("active tab");
        assert_eq!(
            workspace.tab(active).and_then(|tab| tab.kind.resource_id()),
            Some("cover"),
            "Cover Bible must be active in the same Panel"
        );
    });
    assert!(
        !pane::shows(cx, &o, "Collapse Note"),
        "original Tab is covered"
    );
    assert!(
        !o.pane.read_with(cx, |p, _| p.margin_layout_pending()),
        "covering the Bible must suspend its Note margin measurement"
    );
    use crate::support::Driver as _;
    let title = o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(o.tab).unwrap().title.clone()
    });
    let original_tab = cx
        .update_window(o.handle, |_, window, _| {
            window
                .find_all_by_role(gpui_kit::Role::Tab)
                .into_iter()
                .find(|tab| tab.label() == Some(title.as_str()))
                .expect("original Bible tab in its tab strip")
                .bounds()
                .center()
        })
        .unwrap();
    pane::click(cx, &o, original_tab);
    pane::settle(cx, &o);
    assert!(pane::shows(cx, &o, "Collapse Note"), "Note stays expanded");
    pane::tab_to(cx, &o, "Note: Covered row 0001");
    pane::dispatch_key(cx, &o, "end");
    assert!(margin_text_visible(cx, &o, "Covered row 2150"));
    pane::close(cx, o);
}

/// Switching Resources retires Note layouts even if the old pane is still held.
#[gpui_kit::test]
fn switching_a_bible_cancels_its_replaced_panes_note_layouts(cx: &mut TestAppContext) {
    let o = pane::open(
        cx,
        "ann-note-margin-switch-resource",
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("parallel", "Parallel Bible", "PB", false),
        ],
        "test-bible",
        "Gen 30:1",
    );
    cx.update_window(o.handle, |_, window, _| window.activate_window())
        .unwrap();
    let note: String = (1..=2150)
        .map(|row| format!("Old Note row {row:04}\n"))
        .collect();
    show_margin_note(cx, &o, &note);
    pane::click_label(cx, &o, "Expand Note");
    assert!(
        o.pane.read_with(cx, |pane, _| pane.margin_layout_pending()),
        "switch while the old Note still has work pending"
    );
    pane::run(
        cx,
        &o,
        "tab.parallel",
        json!({"tab": o.tab.0, "id": "parallel"}),
    );
    o.shell.read_with(cx, |shell, _| {
        let tab = shell.session().workspace.tab(o.tab).expect("same Tab");
        assert_eq!(tab.kind.resource_id(), Some("parallel"));
        assert!(shell.pane(o.tab).is_some_and(|pane| pane != &o.pane));
    });
    assert!(
        !o.pane.read_with(cx, |pane, _| pane.margin_layout_pending()),
        "switching Resources must retire Note layouts even while the old pane is held"
    );
    pane::close(cx, o);
}

/// Closing a Bible stops Note measurement even if something still holds the reading pane.
#[gpui_kit::test]
fn closing_a_bible_tab_suspends_its_note_margin_measurement(cx: &mut TestAppContext) {
    for close_button in [false, true] {
        let o = pane::open(
            cx,
            &format!("ann-note-margin-close-{close_button}"),
            &[
                support::numbered_bible("test-bible", "Test Bible", "TB", false),
                support::numbered_bible("sibling", "Sibling Bible", "SB", false),
            ],
            "test-bible",
            "Gen 30:1",
        );
        cx.update_window(o.handle, |_, window, _| window.activate_window())
            .unwrap();
        pane::run(
            cx,
            &o,
            "resource.open",
            json!({"id": "sibling", "split": false}),
        );
        let (sibling, title) = o.shell.read_with(cx, |s, _| {
            let ws = &s.session().workspace;
            let panel = ws.panel_of(o.tab).unwrap();
            let sibling = ws.active_in(panel).unwrap();
            assert_eq!(ws.tab(sibling).unwrap().kind.resource_id(), Some("sibling"));
            (sibling, ws.tab(o.tab).unwrap().title.clone())
        });
        use crate::support::Driver as _;
        let at = cx
            .update_window(o.handle, |_, window, _| {
                window
                    .find_all_by_role(gpui_kit::Role::Tab)
                    .into_iter()
                    .find(|tab| tab.label() == Some(title.as_str()))
                    .expect("original Bible tab")
                    .bounds()
                    .center()
            })
            .unwrap();
        pane::click(cx, &o, at);
        pane::settle(cx, &o);
        let note: String = (1..=2150)
            .map(|row| format!("Closing row {row:04}\n"))
            .collect();
        show_margin_note(cx, &o, &note);
        pane::click_label(cx, &o, "Expand Note");
        assert!(
            o.pane.read_with(cx, |p, _| p.margin_layout_pending()),
            "close the Bible while Note measurement is still pending"
        );
        // `o.pane` keeps the entity alive. Closing must not rely exclusively on Drop.
        if close_button {
            pane::click_label(cx, &o, &format!("Close {title}"));
            pane::frames(cx, o.handle, 2);
        } else {
            pane::run(cx, &o, "tab.close", json!({"tab": o.tab.0}));
        }
        o.shell.read_with(cx, |s, _| {
            let ws = &s.session().workspace;
            assert!(
                ws.tab(o.tab).is_none(),
                "Tab closed (close button: {close_button})"
            );
            assert!(ws.tab(sibling).is_some(), "sibling Tab stays open");
            assert!(s.pane(o.tab).is_none(), "Shell released the pane");
        });
        assert!(
            !o.pane.read_with(cx, |p, _| p.margin_layout_pending()),
            "closing the Bible must suspend its Note margin measurement (close button: {close_button})"
        );
        pane::close(cx, o);
    }
}

/// A collapsed Note must still show its elision cue when the pane clips the preview.
#[gpui_kit::test]
fn a_clipped_margin_preview_keeps_its_ellipsis_inside_the_pane(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    use gpui_kit::{VisualTestContext, px, size};

    let o = open_tb_active(cx, "ann-note-margin-clipped-preview");
    let resize = |cx: &mut TestAppContext, height| {
        VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1400.0), height));
        pane::settle(cx, &o);
    };
    let ellipsis = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, _| {
            window
                .elements()
                .iter()
                .find(|e| e.visible() && e.value() == Some("…"))
                .map(|e| e.bounds())
        })
        .unwrap()
    };
    resize(cx, px(900.0));
    for verse in 1..=4 {
        show_margin_note_at(cx, &o, verse, "First row\nSecond row\nThird row");
    }
    assert!(ellipsis(cx).is_none(), "earlier Notes have no cue");
    show_margin_note_at(
        cx,
        &o,
        5,
        "Gen 30:6\nFinal Note second row\nThird row\nHidden row",
    );
    let reference = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, _| {
            window.elements().iter().find_map(|e| {
                (e.visible()
                    && e.role() == Some(gpui_kit::Role::Link)
                    && e.label() == Some("Gen 30:6"))
                .then(|| e.bounds())
            })
        })
        .unwrap()
    };
    let full_link = reference(cx).expect("the final Note's first row contains a link");
    let original = ellipsis(cx).expect("final Note has a preview cue");
    let original_bottom = o
        .pane
        .read_with(cx, |p, _| p.note_margin_bounds().unwrap().bottom());
    resize(cx, px(900.0) - (original_bottom - original.top()) - px(1.0));
    let margin = o.pane.read_with(cx, |p, _| p.note_margin_bounds().unwrap());
    assert!(
        margin.bottom() < original.top(),
        "fixture clips the old cue"
    );
    let last = ellipsis(cx)
        .unwrap_or_else(|| panic!("missing clipped cue: original={original:?}, margin={margin:?}"));
    assert!(
        last.size.height == original.size.height && last.bottom() <= margin.bottom(),
        "the entire cue is visible: original={original:?}, last={last:?}, margin={margin:?}"
    );

    // The stack moves as the pane shrinks. Step until the measured room below
    // the link is smaller than a cue row, rather than assuming fixed card tops.
    let mut height = px(900.0) - (original_bottom - full_link.bottom());
    let mut clipped = false;
    for _ in 0..24 {
        resize(cx, height);
        let link = reference(cx).expect("the first readable row still has its link");
        let margin = o.pane.read_with(cx, |p, _| p.note_margin_bounds().unwrap());
        assert_eq!(
            link.size, full_link.size,
            "the link must remain fully visible"
        );
        let space = margin.bottom() - link.bottom();
        assert!(space >= px(0.0));
        if space < original.size.height {
            clipped = true;
            break;
        }
        height -= px(4.0);
    }
    assert!(
        clipped,
        "fixture must leave less than a cue row below the link"
    );
    assert!(margin_text_visible(cx, &o, "Gen 30:6"));
    assert!(
        ellipsis(cx).is_none(),
        "a separate cue must not take the text's room"
    );
    pane::close(cx, o);
}

/// Clipping the last wrap must not hide the cue when it still fits below the first row.
#[gpui_kit::test]
fn a_clipped_rtl_margin_preview_keeps_its_cue_and_first_link(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    use gpui_kit::{VisualTestContext, px, size};
    use obs_ui_gpui::reading::observed::inline_cue_bounds;

    let o = open_tb_active(cx, "ann-note-margin-clipped-inline-cue");
    let resize = |cx: &mut TestAppContext, height| {
        VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1400.0), height));
        pane::settle(cx, &o);
    };
    resize(cx, px(900.0));
    for verse in 1..=4 {
        show_margin_note_at(cx, &o, verse, "First row\nSecond row\nThird row");
    }
    let note = format!(
        "בראשית Gen 30:6 {}",
        "בראשית ברא אלהים את השמים ואת הארץ. ".repeat(32)
    );
    show_margin_note_at(cx, &o, 5, &note);

    let observe = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            let elements = window.elements();
            let link = elements.iter().find_map(|e| {
                (e.visible()
                    && e.role() == Some(gpui_kit::Role::Link)
                    && e.label() == Some("Gen 30:6"))
                .then(|| e.bounds())
            });
            let separate = elements
                .iter()
                .find_map(|e| (e.visible() && e.value() == Some("…")).then(|| e.bounds()));
            (link, inline_cue_bounds(), separate)
        })
        .unwrap()
    };
    let (link, cues, separate) = observe(cx);
    let original_link = link.expect("the first wrap contains a reference");
    let [original_cue] = cues.as_slice() else {
        panic!("expected one inline cue before resizing: {cues:?}");
    };
    assert!(separate.is_none());
    let original_bottom = o
        .pane
        .read_with(cx, |p, _| p.note_margin_bounds().unwrap().bottom());
    // The replacement is a chrome label, not a shaped Hebrew wrap. Its own full
    // row must fit, while an inline cue must still keep the original wrap height.
    let standalone_height =
        cx.update(|cx| px(obs_ui_gpui::theme::look(cx).pt(obs_ui_gpui::tokens::text::SMALL * 1.4)));
    let room_for_cue = original_cue.size.height.max(standalone_height);
    let old_offset = original_cue.bottom() - original_link.bottom();
    assert!(old_offset > room_for_cue + px(4.0));

    let mut height = px(900.0) - (original_bottom - original_cue.bottom()) - px(2.0);
    for _ in 0..32 {
        resize(cx, height);
        let (link, inline, separate) = observe(cx);
        if let Some(link) = link {
            let bottom = o
                .pane
                .read_with(cx, |p, _| p.note_margin_bounds().unwrap().bottom());
            let room = bottom - link.bottom();
            if link.size == original_link.size
                && room >= room_for_cue
                && room < old_offset - px(1.0)
            {
                assert!(
                    inline.into_iter().any(|cue| {
                        cue.bottom() <= bottom
                            && cue.size.height >= original_cue.size.height - px(1.0)
                    }) || separate.is_some_and(|cue| {
                        cue.top() >= link.bottom()
                            && cue.bottom() <= bottom
                            && cue.size.height >= standalone_height - px(1.0)
                    }),
                    "cue must remain fully visible when the original wrap is clipped but room remains below the intact first link"
                );
                pane::close(cx, o);
                return;
            }
        }
        height -= px(2.0);
    }
    panic!(
        "fixture must clip the original cue without clipping the first link or using up the cue's room"
    );
}

/// A standalone ellipsis may fit even when the clipped shaped wrap is taller.
#[gpui_kit::test]
fn a_clipped_rtl_margin_preview_uses_room_for_a_shorter_cue(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    use gpui_kit::{VisualTestContext, px, size};
    use obs_ui_gpui::reading::observed::inline_cue_bounds;

    let o = open_tb_active(cx, "ann-note-margin-shorter-cue");
    let resize = |cx: &mut TestAppContext, height| {
        VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1400.0), height));
        pane::settle(cx, &o);
    };
    resize(cx, px(900.0));
    // An earlier card gives the standalone cue's height at the same Look and scale.
    show_margin_note_at(cx, &o, 1, "First row\nSecond row\nThird row\nHidden row");
    for verse in 2..=4 {
        show_margin_note_at(cx, &o, verse, "First row\nSecond row\nThird row");
    }
    let note = format!(
        "בראשית Gen 30:6 {}",
        "בראשית ברא אלהים את השמים ואת הארץ. ".repeat(32)
    );
    show_margin_note_at(cx, &o, 5, &note);

    let observe = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            let elements = window.elements();
            let first = elements.iter().find_map(|e| {
                (e.visible()
                    && e.role() == Some(gpui_kit::Role::Label)
                    && e.value()
                        .is_some_and(|text| text.starts_with("בראשית Gen 30:6")))
                .then(|| e.bounds())
            });
            let link = elements.iter().find_map(|e| {
                (e.visible()
                    && e.role() == Some(gpui_kit::Role::Link)
                    && e.label() == Some("Gen 30:6"))
                .then(|| e.bounds())
            });
            let separate = elements
                .iter()
                .filter(|e| e.visible() && e.value() == Some("…"))
                .map(|e| e.bounds())
                .collect::<Vec<_>>();
            (first, link, inline_cue_bounds(), separate)
        })
        .unwrap()
    };
    let (first, link, inline, separate) = observe(cx);
    let first = first.expect("visible first RTL wrap");
    let link_size = link.expect("visible first link").size;
    let ([inline], [separate]) = (inline.as_slice(), separate.as_slice()) else {
        panic!("expected an inline cue on the RTL Note and a standalone calibration cue");
    };
    let step = px(1.0);
    let cue_height = separate.size.height;
    assert!(
        inline.size.height > cue_height + step,
        "fixture needs a taller shaped wrap: inline={:?} standalone={:?}",
        inline.size.height,
        cue_height
    );
    let margin_bottom = |cx: &mut TestAppContext| {
        o.pane
            .read_with(cx, |p, _| p.note_margin_bounds().unwrap().bottom())
    };
    let mut height = px(900.0) - (margin_bottom(cx) - first.bottom()) + inline.size.height;
    // The stack moves upward until its leading card reaches the pane's top.
    // Keep shrinking beyond that point so the clearance below the first wrap changes.
    for _ in 0..128 {
        resize(cx, height);
        let (row, link, _, separate) = observe(cx);
        let bottom = margin_bottom(cx);
        if let (Some(row), Some(link)) = (row, link) {
            let room = bottom - row.bottom();
            if row.size.height == first.size.height
                && link.size == link_size
                && room >= cue_height
                && room < inline.size.height
            {
                assert!(
                    separate.iter().any(|cue| cue.top() >= row.bottom()
                        && cue.bottom() <= bottom
                        && cue.size.height >= cue_height),
                    "standalone ellipsis must fit below first wrap even if discarded wrap is taller"
                );
                pane::close(cx, o);
                return;
            }
        }
        height -= step;
    }
    panic!("fixture never exposed the first wrap with clearance for only the shorter cue");
}

/// When only the header remains, keep keyboard focus on the clipped Note's chevron.
#[gpui_kit::test]
fn a_margin_note_keeps_focus_when_clipped_to_its_header(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    use gpui_kit::{VisualTestContext, px, size};

    let o = open_tb_active(cx, "ann-note-margin-clipped-focus");
    let resize = |cx: &mut TestAppContext, height| {
        VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1400.0), height));
        pane::settle(cx, &o);
    };
    resize(cx, px(900.0));
    for verse in 1..=4 {
        show_margin_note_at(cx, &o, verse, "First row\nSecond row\nThird row");
    }
    show_margin_note_at(cx, &o, 5, "Gen 30:6\nAnother row\nThird row");
    pane::tab_to(cx, &o, "Gen 30:6");
    assert_eq!(pane::focused_label(cx, &o).as_deref(), Some("Gen 30:6"));

    let mut height = px(900.0);
    // Stop while the final Note's header is still visible. The stack shifts as the pane shrinks.
    let seen_header_only = (0..240).any(|_| {
        height -= px(3.0);
        resize(cx, height);
        cx.update_window(o.handle, |_, window, _| {
            let elements = window.elements();
            let chevrons = elements
                .iter()
                .filter(|e| e.visible() && e.label() == Some("Expand Note"))
                .count();
            chevrons == 5
                && !elements.iter().any(|e| e.label() == Some("Note: Gen 30:6"))
                && !elements
                    .iter()
                    .any(|e| e.visible() && e.label() == Some("Gen 30:6"))
        })
        .unwrap()
    });
    assert!(
        seen_header_only,
        "the last Note's header must outlast its body"
    );
    let last_has_focus = cx
        .update_window(o.handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .filter(|e| e.visible() && e.label() == Some("Expand Note"))
                .max_by(|a, b| f32::from(a.bounds().top()).total_cmp(&f32::from(b.bounds().top())))
                .is_some_and(|e| e.focused() == Some(true))
        })
        .unwrap();
    assert!(last_has_focus, "keyboard focus stays on the clipped Note");
    pane::dispatch_key(cx, &o, "enter");
    assert!(
        pane::shows(cx, &o, "Collapse Note"),
        "the visible chevron is operable"
    );
    pane::close(cx, o);
}

/// Like egui, a paragraph that wraps past the preview puts its ellipsis in the third row.
#[gpui_kit::test]
fn a_wrapped_margin_preview_elides_its_third_row_inline(cx: &mut TestAppContext) {
    check_inline_margin_ellipsis(
        cx,
        "ann-note-margin-inline-ellipsis",
        &"A short phrase wraps across the Note margin. ".repeat(32),
    );
}

/// The Note's own paragraph direction applies even in a left-to-right Bible.
#[gpui_kit::test]
fn a_wrapped_rtl_margin_preview_elides_its_third_row_inline(cx: &mut TestAppContext) {
    check_inline_margin_ellipsis(
        cx,
        "ann-note-margin-rtl-ellipsis",
        &"בראשית ברא אלהים את השמים ואת הארץ. ".repeat(32),
    );
}

/// The shortened mixed-direction preview keeps visible links live without expanding the card.
#[gpui_kit::test]
fn a_collapsed_rtl_margin_note_keeps_only_visible_references_live(cx: &mut TestAppContext) {
    use crate::support::Driver as _;

    let o = open_tb_active(cx, "ann-note-margin-rtl-collapsed-link");
    pane::run(cx, &o, "library.move", json!({"id": "test-bible", "to": 0}));
    let link = format!(
        "בראשית Gen 30:3 {}",
        "בראשית ברא אלהים את השמים ואת הארץ. ".repeat(32)
    );
    let note = format!("[{}](<Gen 30:3>) Gen 30:9", link.trim_end());
    let label = format!("{}…", link.chars().take(120).collect::<String>());
    show_margin_note_at(cx, &o, 4, &note);
    let column = o.pane.read_with(cx, |p, _| p.note_margin_bounds().unwrap());
    let (at, cue) = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            let elements = window.elements();
            let inside =
                |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| column.contains(&bounds.center());
            assert!(
                elements.iter().any(|el| {
                    el.visible()
                        && el.role() == Some(gpui_kit::Role::Label)
                        && el.value().is_some_and(|s| s != "…" && s.ends_with('…'))
                        && inside(el.bounds())
                }),
                "fixture must show inline truncation"
            );
            let links: Vec<_> = elements
                .iter()
                .filter(|el| {
                    el.visible() && el.role() == Some(gpui_kit::Role::Link) && inside(el.bounds())
                })
                .collect();
            assert_eq!(
                links.iter().map(|el| el.label()).collect::<Vec<_>>(),
                [Some(label.as_str())]
            );
            let bounds = links[0].bounds();
            assert!(
                bounds.size.width > gpui_kit::px(0.0) && bounds.size.height > gpui_kit::px(0.0)
            );
            let cues = obs_ui_gpui::reading::observed::inline_cue_bounds();
            let [cue] = cues.as_slice() else {
                panic!("expected one painted inline cue: {cues:?}")
            };
            assert!(inside(*cue));
            (bounds.center(), cue.center())
        })
        .unwrap();
    pane::dispatch_move(cx, &o, cue);
    pane::frames(cx, o.handle, 2);
    o.shell.read_with(cx, |s, _| {
        assert!(
            s.reference_preview().is_none(),
            "the cue has no link hitbox"
        );
    });
    pane::dispatch_move(cx, &o, at);
    pane::frames(cx, o.handle, 2);
    o.shell.read_with(cx, |s, _| {
        let preview = s
            .reference_preview()
            .expect("retained reference previews on hover");
        assert!(preview.parts.iter().any(|p| p.label == "Gen 30:3"));
    });
    pane::dispatch_click(cx, &o, at);
    pane::settle(cx, &o);
    o.shell.read_with(cx, |s, _| {
        let tab = s.session().workspace.tab(o.tab).unwrap();
        assert_eq!(
            tab.history.current(),
            Some(Verse::new(Book::Genesis, 30, 3))
        );
        assert!(s.card_edit().is_none());
    });
    assert!(
        pane::shows(cx, &o, "Expand Note"),
        "following a link leaves its card collapsed"
    );
    assert!(!pane::shows(cx, &o, "Collapse Note"));
    pane::close(cx, o);
}

/// The first strong character can be beyond the retained preview prefix.
#[gpui_kit::test]
fn a_numeric_prefix_of_an_rtl_margin_note_elides_inline(cx: &mut TestAppContext) {
    let note = format!("**{}בראשית**", "12345 67890 ".repeat(32));
    check_inline_margin_ellipsis(cx, "ann-note-margin-numeric-rtl-ellipsis", &note);
}

/// A separator-only third wrap still leaves no room for a fourth-row cue.
#[gpui_kit::test]
fn an_rtl_margin_note_with_a_blank_wrap_keeps_its_cue_in_three_rows(cx: &mut TestAppContext) {
    let o = open_tb_active(cx, "ann-note-margin-rtl-blank-wrap");
    show_margin_note(cx, &o, "א\u{2028}ב\u{2028}\u{2028}ג");
    let rows = margin_preview_rows(cx, &o);
    assert!(
        rows.len() <= 3,
        "the cue must stay within three rows: {rows:?}"
    );
    assert!(rows.iter().any(|row| row.contains('א')));
    assert!(rows.last().is_some_and(|row| row.ends_with('…')));
    assert!(rows.iter().all(|row| !row.contains('ג')));
    pane::close(cx, o);
}

fn margin_preview_rows(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    use crate::support::Driver as _;

    let column = o.pane.read_with(cx, |p, _| p.note_margin_bounds().unwrap());
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        let mut rows: Vec<_> = window
            .elements()
            .iter()
            .filter(|e| {
                e.visible()
                        && e.role() == Some(gpui_kit::Role::Label)
                        // The passive Notebook heading is not part of the preview body.
                        && e.value() != Some("My Notebook")
                        && column.contains(&e.bounds().center())
            })
            .filter_map(|e| Some((f32::from(e.bounds().top()), e.value()?.to_owned())))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, text)| text).collect::<Vec<_>>()
    })
    .unwrap()
}

fn check_inline_margin_ellipsis(cx: &mut TestAppContext, fixture: &str, note: &str) {
    let o = open_tb_active(cx, fixture);
    show_margin_note(cx, &o, note);
    let rows = margin_preview_rows(cx, &o);
    assert_eq!(
        rows.len(),
        3,
        "the ellipsis must not add a fourth row: {rows:?}"
    );
    let last = rows.last().unwrap();
    assert!(
        last.ends_with('…')
            && last
                .trim_end_matches('…')
                .chars()
                .any(char::is_alphanumeric),
        "the final preview row contains both text and its ellipsis: {last:?}"
    );
    pane::close(cx, o);
}

/// A width change must not move focus away from a reference that stays visible.
#[gpui_kit::test]
fn a_visible_margin_link_keeps_focus_when_the_note_rewraps(cx: &mut TestAppContext) {
    use gpui_kit::{VisualTestContext, px, size};

    let o = open_tb_active(cx, "ann-note-margin-rewrap-focus");
    pane::run(cx, &o, "view.column_width", json!({"value": "full"}));
    let resize = |cx: &mut TestAppContext, width| {
        VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(width), px(800.0)));
        pane::settle(cx, &o);
        o.pane
            .read_with(cx, |p, _| p.note_margin_bounds().expect("Note margin"))
            .size
            .width
    };
    show_margin_note(cx, &o, "See Gen 30:8.\nAnother line of Note text.");
    let original = resize(cx, 1400.0);
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);
    let link = "Gen 30:8";
    pane::tab_to(cx, &o, link);
    assert_eq!(pane::focused_label(cx, &o).as_deref(), Some(link));
    assert!(resize(cx, 720.0) < original, "the Note must rewrap");
    assert!(pane::shows(cx, &o, link), "link stays visible after reflow");
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some(link),
        "rewrapping must not steal focus from the same visible Note link"
    );
    pane::close(cx, o);
}

/// Changing the wrap width must not send a scrolled expanded Note back to the beginning.
#[gpui_kit::test]
fn an_expanded_margin_note_keeps_its_scroll_when_it_rewraps(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    use gpui_kit::{VisualTestContext, px, size};

    let o = open_tb_active(cx, "ann-note-margin-resize-scroll");
    pane::run(cx, &o, "view.column_width", json!({"value": "full"}));
    let resize = |cx: &mut TestAppContext, width| {
        VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(width), px(800.0)));
        pane::settle(cx, &o);
        o.pane
            .read_with(cx, |p, _| p.note_margin_bounds().expect("Note margin"))
            .size
            .width
    };
    let note = format!(
        "Firstword {} Lastword",
        "a wrapped note paragraph ".repeat(300)
    );
    show_margin_note(cx, &o, &note);
    let original_width = resize(cx, 1400.0);
    let summary = pane::labels(cx, &o)
        .into_iter()
        .find(|label| label.starts_with("Note: Firstword"))
        .expect("collapsed Note body");
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);

    let visible = |cx: &mut TestAppContext, word: &str| {
        cx.update_window(o.handle, |_, window, _| {
            window.elements().iter().any(|element| {
                element.visible()
                    && element.role() == Some(gpui_kit::Role::Label)
                    && element.value().is_some_and(|text| text.contains(word))
            })
        })
        .unwrap()
    };
    assert!(visible(cx, "Firstword"));
    assert!(!visible(cx, "Lastword"));
    // The same name collapsed or expanded (egui's "Note: …").
    pane::tab_to(cx, &o, &summary);
    pane::dispatch_key(cx, &o, "end");
    assert!(visible(cx, "Lastword"), "End reached the Note's last wrap");
    assert!(!visible(cx, "Firstword"));
    assert!(resize(cx, 720.0) < original_width, "the Note must rewrap");
    assert!(pane::shows(cx, &o, "Collapse Note"));
    assert!(
        !visible(cx, "Firstword"),
        "rewrapping the expanded Note must not reset its scroll to the first wrap"
    );
    pane::close(cx, o);
}

/// Stacked cards can clip the expanded card at the pane's foot without hiding its last row.
#[gpui_kit::test]
fn a_clipped_margin_card_can_scroll_to_its_last_row(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    use gpui_kit::{VisualTestContext, px, size};

    let o = open_tb_active(cx, "ann-note-margin-clipped-end");
    for verse in 1..=4 {
        show_margin_note_at(
            cx,
            &o,
            verse,
            &format!("Card {verse}\nSecond row\nThird row\nHidden row"),
        );
    }
    let tail: String = (1..=60).map(|n| format!("Trailing row {n}\n")).collect();
    show_margin_note_at(cx, &o, 5, &tail);
    pane::click_label(cx, &o, "Note: Trailing row 1");
    VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1400.0), px(700.0)));
    pane::settle(cx, &o);
    let visible_bounds = |cx: &mut TestAppContext, label: &str| {
        cx.update_window(o.handle, |_, window, _| {
            window.elements().iter().find_map(|e| {
                ((e.label() == Some(label) || e.value() == Some(label)) && e.visible())
                    .then(|| e.bounds())
            })
        })
        .unwrap()
    };
    assert!(visible_bounds(cx, "Card 4").is_some());
    let first = visible_bounds(cx, "Trailing row 1").expect("the trailing card is partly visible");
    let margin = o.pane.read_with(cx, |p, _| p.note_margin_bounds().unwrap());
    assert!(
        first.top() + margin.size.height / 2.0 > margin.bottom(),
        "fixture must clip the expanded body"
    );
    assert!(visible_bounds(cx, "Trailing row 60").is_none());
    pane::tab_to(cx, &o, "Note: Trailing row 1");
    pane::dispatch_key(cx, &o, "end");
    assert!(
        visible_bounds(cx, "Trailing row 60").is_some_and(|row| row.bottom() <= margin.bottom()),
        "End must bring the entire final row inside the clipped viewport"
    );

    pane::tab_to(cx, &o, "Collapse Note");
    let header = visible_bounds(cx, "Collapse Note").expect("trailing card header is visible");
    // The stack already starts at the pane top. Shorten the pane to end just
    // before the final header, leaving only the card's top padding in view.
    let height = px(700.0) - (margin.bottom() - header.top()) - px(2.0);
    VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1400.0), height));
    pane::settle(cx, &o);
    assert!(visible_bounds(cx, "Card 4").is_some());
    assert!(
        !pane::shows(cx, &o, "Collapse Note"),
        "clipped header must not register a focus stop"
    );
    assert!(
        cx.update_window(o.handle, |_, window, cx| {
            o.pane.read(cx).focus_handle().is_focused(window)
        })
        .unwrap(),
        "clipping the focused chevron must return focus to the Bible"
    );
    pane::close(cx, o);
}

/// Port the parallel-Bible alignment case from egui's `three_notes_in_romans_8_show_as_aligned_margin_cards_that_stay_aligned_while_scrolling`.
#[gpui_kit::test]
fn margin_cards_stay_with_their_markers_in_parallel_bibles(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    use gpui_kit::{
        InputEvent as _, ScrollDelta, ScrollEvent, TouchPhase, VisualTestContext, point, px, size,
    };

    let o = pane::open(
        cx,
        "ann-note-margin-parallel-alignment",
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("parallel", "Parallel Bible", "PB", false),
        ],
        "test-bible",
        "Gen 30:1",
    );
    VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1800.0), px(1200.0)));
    let notes = [(4, "First Note"), (7, "Second Note"), (10, "Third Note")];
    for (verse, text) in notes {
        show_margin_note_at(cx, &o, verse, text);
    }
    pane::run(
        cx,
        &o,
        "resource.open",
        json!({ "id": "parallel", "split": true }),
    );
    let (tab, parallel) = o.shell.read_with(cx, |s, _| {
        let tab = s
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind.resource_id() == Some("parallel"))
            .unwrap()
            .id;
        (tab, s.pane(tab).unwrap().clone())
    });
    pane::run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": tab.0, "text": "Gen 30:1" }),
    );
    pane::run(
        cx,
        &o,
        "view.note_display",
        json!({ "tab": tab.0, "value": "margin" }),
    );
    pane::settle(cx, &o);
    for _ in 0..400 {
        if parallel.read_with(cx, |p, _| {
            p.note_margin_bounds().is_some()
                && !p.view().has_pending()
                && !p.margin_layout_pending()
        }) {
            break;
        }
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let measure = |cx: &mut TestAppContext,
                   pane: &gpui_kit::Entity<obs_ui_gpui::reading::ReadingPane>| {
        let (column, markers) = pane.read_with(cx, |p, _| {
            (
                p.note_margin_bounds().unwrap(),
                p.mark_layer().notes.clone(),
            )
        });
        assert_eq!(markers.len(), notes.len(), "in {column:?}: {markers:?}");
        let rows = cx
            .update_window(o.handle, |_, window, _| {
                let elements = window.elements();
                notes.map(|(_, text)| {
                    elements
                        .iter()
                        .find(|e| {
                            e.visible()
                                && e.value() == Some(text)
                                && column.contains(&e.bounds().center())
                        })
                        .unwrap()
                        .bounds()
                })
            })
            .unwrap();
        assert!(
            rows.windows(2).all(|w| w[0].bottom() <= w[1].top()),
            "cards keep reading order and do not overlap"
        );
        let offsets = std::array::from_fn::<_, 3, _>(|i| rows[i].top() - markers[i].bounds.top());
        (markers, offsets)
    };
    let (first, offsets) = measure(cx, &o.pane);
    let (other, _) = measure(cx, &parallel);
    assert!(
        first
            .iter()
            .zip(&other)
            .all(|(a, b)| a.id == b.id && b.at_verse_number),
        "parallel Bible shows the same Notes beside its verse markers"
    );

    let at = o.pane.read_with(cx, |p, _| p.bounds().center());
    pane::dispatch_move(cx, &o, at);
    pane::dispatch(
        cx,
        &o,
        ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(-20.0))),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        }
        .to_platform_input(),
    );
    pane::settle(cx, &o);
    let (scrolled, scrolled_offsets) = measure(cx, &o.pane);
    assert!(
        scrolled[0].bounds.top() < first[0].bounds.top(),
        "wheel actually moved text"
    );
    assert!(
        scrolled_offsets
            .iter()
            .zip(offsets)
            .all(|(a, b)| f32::from(*a - b).abs() < 1.0),
        "card text stays aligned with its marker"
    );
    pane::run(
        cx,
        &o,
        "view.note_display",
        json!({"tab": o.tab.0, "value": "hidden"}),
    );
    pane::settle(cx, &o);
    o.pane.read_with(cx, |p, _| {
        assert!(p.note_margin_bounds().is_none());
        assert!(p.mark_layer().notes.is_empty());
    });
    let (still_visible, _) = measure(cx, &parallel);
    assert!(still_visible.iter().zip(&other).all(|(a, b)| a.id == b.id));
    pane::close(cx, o);
}

/// Port of egui's `the_wheel_over_a_card_moves_the_text_and_its_link_set`: the wheel over a
/// card, collapsed or being edited, scrolls the Resource text as the user's own scrolling.
#[gpui_kit::test]
fn the_wheel_over_a_margin_card_moves_the_text_and_its_link_set(cx: &mut TestAppContext) {
    use crate::support::Driver as _;
    use gpui_kit::{
        InputEvent as _, ScrollDelta, ScrollEvent, TouchPhase, VisualTestContext, point, px, size,
    };

    let o = pane::open(
        cx,
        "ann-note-margin-wheel-link-set",
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("follower", "Follower Bible", "FB", false),
        ],
        "test-bible",
        "Gen 30:1",
    );
    VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1600.0), px(900.0)));
    pane::run(cx, &o, "tab.link", json!({ "tab": o.tab.0, "set": "A" }));
    pane::run(
        cx,
        &o,
        "resource.open",
        json!({ "id": "follower", "split": true }),
    );
    let follower = o.shell.read_with(cx, |s, _| {
        let tab = s
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind.resource_id() == Some("follower"))
            .unwrap();
        assert_eq!(tab.link, Some('A'));
        s.pane(tab.id).unwrap().clone()
    });
    show_margin_note_at(cx, &o, 4, "A wheel target");
    let at = cx
        .update_window(o.handle, |_, window, _| {
            window
                .elements()
                .iter()
                .find(|e| e.visible() && e.value() == Some("A wheel target"))
                .unwrap()
                .bounds()
                .center()
        })
        .unwrap();
    let source =
        |cx: &mut TestAppContext| o.pane.update(cx, |p, _| p.view_mut().current_location());
    let follow =
        |cx: &mut TestAppContext| follower.update(cx, |p, _| p.view_mut().current_location());
    let start = Some(Verse::new(Book::Genesis, 30, 1));
    assert_eq!(source(cx), start);
    assert_eq!(follow(cx), start);
    pane::dispatch_move(cx, &o, at);
    pane::dispatch(
        cx,
        &o,
        ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(-240.0))),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        }
        .to_platform_input(),
    );
    pane::settle(cx, &o);
    let moved = source(cx).expect("wheel leaves the source at a verse");
    assert_ne!(
        Some(moved),
        start,
        "wheel over a collapsed card moves the source Bible"
    );
    for _ in 0..400 {
        if follow(cx) == Some(moved) && !follower.read_with(cx, |p, _| p.view().is_following()) {
            break;
        }
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        follow(cx),
        Some(moved),
        "the linked Bible follows the margin wheel"
    );
    assert!(!follower.read_with(cx, |p, _| p.view().is_following()));
    // Over a card being edited (its text is short: nothing to scroll inside it).
    pane::run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": o.tab.0, "text": "Gen 30:1" }),
    );
    pane::settle(cx, &o);
    pane::click_label(cx, &o, "Note: A wheel target");
    pane::settle(cx, &o);
    pane::click_label(cx, &o, "Note: A wheel target");
    pane::settle(cx, &o);
    assert!(
        o.shell.read_with(cx, |s, _| s.card_edit().map(|e| e.place))
            == Some(obs_ui_gpui::notes::EditPlace::Margin(o.tab)),
        "the card is edited"
    );
    let card = o.pane.read_with(cx, |p, _| p.margin_cards()[0].1);
    let y = o.pane.update(cx, |p, _| p.view_mut().position().0);
    pane::dispatch_move(cx, &o, card.center());
    pane::dispatch(
        cx,
        &o,
        ScrollEvent {
            position: card.center(),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-160.0))),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        }
        .to_platform_input(),
    );
    pane::settle(cx, &o);
    let after = o.pane.update(cx, |p, _| p.view_mut().position().0);
    assert!(after > y + 10.0, "the wheel over the editor: {y} → {after}");
    let moved = source(cx);
    for _ in 0..400 {
        if follow(cx) == moved && !follower.read_with(cx, |p, _| p.view().is_following()) {
            break;
        }
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(follow(cx), moved, "the linked Bible follows");
    pane::close(cx, o);
}

/// A long expanded Note scrolls first; a step crossing its end sends the remainder to the Bible.
#[gpui_kit::test]
fn an_expanded_margin_note_passes_wheel_overflow_to_the_bible(cx: &mut TestAppContext) {
    use gpui_kit::{
        InputEvent as _, Modifiers, ScrollDelta, ScrollEvent, TouchPhase, VisualTestContext, point,
        px, size,
    };
    let o = pane::open(
        cx,
        "ann-note-margin-wheel",
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("follower", "Follower Bible", "FB", false),
        ],
        "test-bible",
        "Gen 30:1",
    );
    VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1600.0), px(900.0)));
    pane::run(cx, &o, "tab.link", json!({ "tab": o.tab.0, "set": "A" }));
    pane::run(
        cx,
        &o,
        "resource.open",
        json!({ "id": "follower", "split": true }),
    );
    let follower = o.shell.read_with(cx, |s, _| {
        let tab = s
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind.resource_id() == Some("follower"))
            .unwrap();
        assert_eq!(tab.link, Some('A'));
        s.pane(tab.id).unwrap().clone()
    });
    pane::run(cx, &o, "view.scroll_speed", json!({ "value": 2.0 }));
    let note: String = (1..=60).map(|n| format!("Note line {n}\n")).collect();
    show_margin_note_at(cx, &o, 4, &note);
    pane::click_label(cx, &o, "Expand Note");
    pane::settle(cx, &o);
    let line = |cx: &mut TestAppContext, label: &str| {
        use crate::support::Driver as _;
        cx.update_window(o.handle, |_, window, _| {
            window.elements().iter().find_map(|e| {
                (e.visible() && e.value() == Some(label)).then(|| e.bounds().center())
            })
        })
        .unwrap()
    };
    let at = line(cx, "Note line 1").expect("the beginning of the Note is visible");
    assert!(
        !margin_text_visible(cx, &o, "Note line 60"),
        "offscreen rows should not be built"
    );
    let bible_y = |cx: &mut TestAppContext| o.pane.update(cx, |p, _| p.view_mut().position().0);
    let before = bible_y(cx);
    pane::dispatch_move(cx, &o, at);
    let wheel = |cx: &mut TestAppContext, dy| {
        pane::dispatch(
            cx,
            &o,
            ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: Default::default(),
            }
            .to_platform_input(),
        );
    };
    let follow =
        |cx: &mut TestAppContext| follower.update(cx, |p, _| p.view_mut().current_location());
    let start = Some(Verse::new(Book::Genesis, 30, 1));
    assert_eq!(follow(cx), start);
    let row_before = line(cx, "Note line 8").expect("a visible row").y;
    wheel(cx, -40.0);
    let row_after = line(cx, "Note line 8")
        .expect("the same row remains visible")
        .y;
    assert!(
        (f32::from(row_before - row_after) - 80.0).abs() < 1.0,
        "a 40-point wheel step at 2× moves the card 80 points"
    );
    assert_eq!(bible_y(cx), before, "scroll the Note, not the Bible");
    assert_eq!(
        follow(cx),
        start,
        "card-only scrolling does not drive the Link set"
    );
    assert!(line(cx, "Note line 1").is_none(), "wheel moved the Note");
    assert!(
        line(cx, "Note line 60").is_none(),
        "the Note can still scroll"
    );
    // This single input is larger than the remaining Note height. The Bible
    // need not retain the card on screen once it consumes the remaining delta.
    wheel(cx, -600.0);
    assert!(
        bible_y(cx) > before,
        "wheel must pass its remaining delta to the Bible in the same event"
    );
    pane::settle(cx, &o);
    let moved = o.pane.update(cx, |p, _| p.view_mut().current_location());
    assert!(
        moved.is_some() && moved != start,
        "the source moved to another Verse"
    );
    for _ in 0..400 {
        if follow(cx) == moved && !follower.read_with(cx, |p, _| p.view().is_following()) {
            break;
        }
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(follow(cx), moved, "the crossing step drives the Link set");
    assert!(!follower.read_with(cx, |p, _| p.view().is_following()));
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
