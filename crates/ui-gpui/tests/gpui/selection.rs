//! Selection, copy and Word Info hover in the GPUI reading pane (#381), on GPUI's
//! TestPlatform, driven through the pane's own pointer and keyboard input. Each test names
//! the egui test it ports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::time::Duration;

use gpui_kit::{AppContext as _, Bounds, Pixels, Point, TestAppContext, point, px};
use obs_reading::{Granularity, selected_text};
use support::pane::{self, Open};

fn selection_text(cx: &mut TestAppContext, o: &Open) -> Option<String> {
    o.pane.read_with(cx, |p, _| {
        let sel = p.selection()?;
        Some(selected_text(&p.view().doc, &sel))
    })
}

fn lit(rects: &[Bounds<Pixels>], at: Point<Pixels>) -> bool {
    rects.iter().any(|r| r.contains(&at))
}

fn selection_rects() -> Vec<Bounds<Pixels>> {
    obs_ui_gpui::reading::observed::overlays()
        .into_iter()
        .flat_map(|o| o.selection)
        .collect()
}

/// The pane's part of `crates/ui-egui/src/tests.rs::a_selection_made_across_a_scroll_copies_the_exact_source`
/// in view: a drag from Genesis 1:1 into Genesis 1:3 selects in document coordinates, is
/// painted in the Page tone's selection colour, and Ctrl+C copies the exact source with its
/// reference. (Across blocks and a scroll:
/// `a_selection_dragged_past_the_bottom_edge_scrolls_and_copies_the_exact_source`.)
#[gpui_kit::test]
fn a_drag_selects_and_ctrl_c_copies_the_exact_source(cx: &mut TestAppContext) {
    let o = pane::open(cx, "drag-select", &[], "bsb", "Gen 1:1");
    let from = pane::word_spot(cx, &o, "beginning", 0);
    let to = pane::word_spot(cx, &o, "light", 0);
    pane::drag(cx, &o, from, to);
    pane::frames(cx, o.handle, 1);
    let (sel, doc) = o.pane.read_with(cx, |p, _| {
        (p.selection().unwrap(), std::sync::Arc::clone(&p.view().doc))
    });
    let (a, b) = sel.range(&doc);
    assert!(a < b);
    let text = selection_text(cx, &o).unwrap();
    assert!(text.starts_with("eginning God created"), "{text:?}");
    assert!(text.contains("formless and void"), "{text:?}");
    assert!(text.contains("Let there be l"), "{text:?}");
    // Painted under the glyphs, over the words it covers.
    let rects = selection_rects();
    assert!(
        lit(&rects, pane::word_spot(cx, &o, "created", 0)),
        "{rects:?}"
    );
    assert!(
        lit(&rects, pane::word_spot(cx, &o, "formless", 0)),
        "{rects:?}"
    );
    // Ctrl+C: the text with its reference and the Bible's abbreviation.
    pane::press(cx, &o, "ctrl-c");
    let copied = pane::clipboard(cx).expect("copied");
    assert!(copied.starts_with(text.trim()), "{copied}");
    // Genesis 1:1-3 is the whole of the fixture's Genesis, so the reference is the book's.
    let label = copied.lines().last().unwrap();
    assert_eq!(label, "Genesis (BSB)");
    // A click clears it.
    let earth = pane::word_spot(cx, &o, "earth", 0);
    pane::click(cx, &o, earth);
    assert!(o.pane.read_with(cx, |p, _| p.selection()).is_none());
    pane::close(cx, o);
}

/// Ports `crates/ui-egui/src/tests.rs::a_selection_made_across_a_scroll_copies_the_exact_source`
/// through the pane's pointer, and the egui pane's drag past its edge (`pane.rs`,
/// `handle_selection`): a selection dragged from John 3:1 to below the pane's bottom edge,
/// outside it, keeps following the pointer and scrolls the text through two chapters. Its
/// start scrolls out of view; the selection keeps document coordinates, runs across blocks,
/// and copies the exact source with its reference.
#[gpui_kit::test]
fn a_selection_dragged_past_the_bottom_edge_scrolls_and_copies_the_exact_source(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent};
    use obs_scripture::{Book, Verse};
    let o = pane::open(
        cx,
        "drag-scroll",
        &[support::full_kjv_john()],
        "kjv-john",
        "John 3:1",
    );
    let (unit, byte) = o.pane.read_with(cx, |p, _| {
        p.view()
            .doc
            .verse_position(Verse::new(Book::John, 3, 1))
            .unwrap()
    });
    let from = pane::spot_of(cx, &o, unit, byte..byte + 1);
    let bounds = o.pane.read_with(cx, |p, _| p.bounds());
    let below = point(
        from.x + px(80.0),
        bounds.origin.y + bounds.size.height + px(150.0),
    );
    let moved = |at| {
        MouseMoveEvent {
            position: at,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }
        .to_platform_input()
    };
    cx.update_window(o.handle, |_, window, cx| {
        use support::Driver;
        window.pointer_move(from, cx);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: from,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        // Down the pane, then out of it, below its bottom edge.
        for k in 1..=4 {
            let y = from.y + (below.y - from.y) * (k as f32 / 4.0);
            window.dispatch_event(moved(point(below.x, y)), cx);
            window.frame(cx);
        }
    })
    .unwrap();
    // The pointer rests outside: the text keeps scrolling, frame by frame, in the frames the
    // pane itself asks for (no forced redraws).
    let target = Verse::new(Book::John, 5, 4);
    let mut frames = 0;
    while o
        .pane
        .update(cx, |p, _| p.view_mut().current_location())
        .is_none_or(|v| v < target)
    {
        assert!(frames < 600, "a drag held below the pane never scrolled it");
        let asked = cx
            .update_window(o.handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        assert!(
            asked > 0,
            "a drag held below the pane asks for the next frame"
        );
        cx.run_until_parked();
        frames += 1;
    }
    pane::dispatch(
        cx,
        &o,
        gpui_kit::MouseUpEvent {
            button: MouseButton::Left,
            position: below,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .to_platform_input(),
    );
    let (sel, doc) = o.pane.read_with(cx, |p, _| {
        (p.selection().unwrap(), std::sync::Arc::clone(&p.view().doc))
    });
    assert!(sel.head > sel.anchor);
    assert!(
        (byte..=byte + 1).contains(&sel.anchor.byte),
        "it starts where the drag went down"
    );
    assert_ne!(
        doc.block_at(sel.anchor.unit, sel.anchor.byte),
        doc.block_at(sel.head.unit, sel.head.byte),
        "the selection runs across blocks"
    );
    let text = selected_text(&doc, &sel);
    assert_eq!(text, &doc.units[unit].text[sel.anchor.byte..sel.head.byte]);
    pane::press(cx, &o, "ctrl-c");
    let copied = pane::clipboard(cx).unwrap();
    assert!(copied.starts_with(text.trim()), "{copied}");
    let label = copied.lines().last().unwrap();
    assert!(label.starts_with("John 3:1"), "{label}");
    assert!(
        label.contains("-5:") && label.ends_with("(KJVJ)"),
        "{label}"
    );
    pane::close(cx, o);
}

/// Ports `crates/ui-egui/src/tests.rs::word_and_verse_granularity`: a double-click selects the
/// word, a triple-click its Verse, and Copy cites the Verse.
#[gpui_kit::test]
fn a_double_click_selects_a_word_and_a_triple_click_its_verse(cx: &mut TestAppContext) {
    let o = pane::open(cx, "granularity", &[], "bsb", "Gen 1:1");
    let at = pane::word_spot(cx, &o, "formless", 0);
    pane::multi_click(cx, &o, at, 2);
    let sel = o.pane.read_with(cx, |p, _| p.selection()).unwrap();
    assert_eq!(sel.granularity, Granularity::Word);
    assert_eq!(selection_text(cx, &o).as_deref(), Some("formless"));
    assert!(lit(&selection_rects(), at));
    pane::multi_click(cx, &o, at, 3);
    let sel = o.pane.read_with(cx, |p, _| p.selection()).unwrap();
    assert_eq!(sel.granularity, Granularity::Verse);
    let verse = selection_text(cx, &o).unwrap();
    assert!(
        verse.contains("Now the earth was formless and void"),
        "{verse:?}"
    );
    assert!(!verse.contains("Let there be light"), "{verse:?}");
    pane::press(cx, &o, "ctrl-c");
    let copied = pane::clipboard(cx).unwrap();
    assert!(copied.ends_with("Genesis 1:2 (BSB)"), "{copied}");
    pane::close(cx, o);
}

/// Ports `crates/ui-egui/src/tests.rs::selecting_mixed_hebrew_and_ltr_text_highlights_the_right_glyphs`
/// through the pane: in right-to-left Hebrew a double-click selects the word under the pointer,
/// its band is painted over that word's glyphs and not its neighbours', and a triple-click
/// selects its Verse; Greek words select whole.
#[gpui_kit::test]
fn hebrew_and_greek_words_and_verses_select_under_the_pointer(cx: &mut TestAppContext) {
    let o = pane::open(
        cx,
        "hebrew-select",
        &[support::hebrew_genesis_1()],
        "tahot-test",
        "Gen 1:1",
    );
    let bara = "בָּרָ֣א";
    let at = pane::word_spot(cx, &o, bara, 0);
    pane::multi_click(cx, &o, at, 2);
    assert_eq!(selection_text(cx, &o).as_deref(), Some(bara));
    let rects = selection_rects();
    assert!(lit(&rects, at), "{rects:?}");
    let neighbour = pane::word_spot(cx, &o, "אֱלֹהִ֑ים", 0);
    assert!(!lit(&rects, neighbour), "only בָּרָא is painted");
    pane::multi_click(cx, &o, at, 3);
    let verse = selection_text(cx, &o).unwrap();
    assert!(
        verse.starts_with("בְּרֵאשִׁ֖ית") && verse.contains("הָאָֽרֶץ׃"),
        "{verse:?}"
    );
    pane::press(cx, &o, "ctrl-c");
    assert!(
        pane::clipboard(cx)
            .unwrap()
            .ends_with("Genesis 1:1 (TAHOT)")
    );
    pane::close(cx, o);

    let o = pane::open(
        cx,
        "greek-select",
        &[support::greek_john_1()],
        "tagnt-test",
        "John 1:1",
    );
    let at = pane::word_spot(cx, &o, "λόγος", 1);
    pane::multi_click(cx, &o, at, 2);
    assert_eq!(selection_text(cx, &o).as_deref(), Some("λόγος"));
    assert!(lit(&selection_rects(), at));
    pane::close(cx, o);
}

fn shown_strongs(cx: &mut TestAppContext, o: &Open) -> Option<String> {
    o.shell.read_with(cx, |s, _| {
        s.session()
            .word_info
            .shown
            .as_ref()
            .map(|w| w.main.strongs.to_string())
    })
}

fn rest(cx: &mut TestAppContext, o: &Open, for_: Duration) {
    cx.executor().advance_clock(for_);
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
}

fn tahot(cx: &mut TestAppContext, name: &str) -> Open {
    pane::open(
        cx,
        name,
        &[obs_engine::testing::bibles::tahot()],
        "tahot",
        "Gen 1:1",
    )
}

/// Ports `crates/ui-egui/src/word_info_tests.rs::word_info_follows_hover_only_after_the_dwell_and_is_sticky`:
/// moving onto a Tagged word underlines it at once, but Word Info follows only after the
/// pointer has rested 150 ms; moving off keeps what it last showed.
#[gpui_kit::test]
fn word_info_follows_hover_only_after_the_dwell_and_is_sticky(cx: &mut TestAppContext) {
    let o = tahot(cx, "dwell");
    let spot = pane::tagged_spot(cx, &o, "H1254A");
    pane::pointer_move(cx, &o, spot);
    pane::frames(cx, o.handle, 1);
    assert!(o.pane.read_with(cx, |p, _| p.hovered_word().is_some()));
    let underlined: Vec<_> = obs_ui_gpui::reading::observed::overlays()
        .into_iter()
        .flat_map(|o| o.underline)
        .collect();
    assert!(
        underlined
            .iter()
            .any(|r| r.origin.x <= spot.x && spot.x <= r.origin.x + r.size.width),
        "the hovered word is underlined at once: {underlined:?}"
    );
    rest(cx, &o, Duration::from_millis(50));
    assert_eq!(shown_strongs(cx, &o), None, "50 ms is less than the dwell");
    rest(cx, &o, Duration::from_millis(120));
    assert_eq!(shown_strongs(cx, &o).as_deref(), Some("H1254A"));
    // Off every word: Word Info keeps the word (sticky).
    let off = point(spot.x, spot.y + px(300.0));
    pane::pointer_move(cx, &o, off);
    rest(cx, &o, Duration::from_millis(300));
    assert_eq!(shown_strongs(cx, &o).as_deref(), Some("H1254A"));
    pane::close(cx, o);
}

/// Ports `crates/ui-egui/src/word_info_tests.rs::pinning_holds_the_panel_while_hovering_elsewhere`:
/// a click pins the word at once; hovering another word past the dwell leaves Word Info on
/// it; Esc unpins, and Word Info follows hover again. Named for Word Info, not egui's "the
/// panel": the GPUI Word Info is a Tab (#390), so search for either name.
#[gpui_kit::test]
fn pinning_holds_word_info_while_hovering_elsewhere(cx: &mut TestAppContext) {
    let o = tahot(cx, "pin");
    let bara = pane::tagged_spot(cx, &o, "H1254A");
    pane::click(cx, &o, bara);
    let pinned = o.shell.read_with(cx, |s, _| s.session().word_info.pinned);
    assert!(pinned, "a click pins at once");
    assert_eq!(shown_strongs(cx, &o).as_deref(), Some("H1254A"));
    let (unit, range) = pane::tagged(cx, &o, "H0430G");
    let elohim = pane::spot_of(cx, &o, unit, range);
    pane::pointer_move(cx, &o, elohim);
    rest(cx, &o, Duration::from_millis(300));
    assert!(o.pane.read_with(cx, |p, _| p.hovered_word().is_some()));
    assert_eq!(
        shown_strongs(cx, &o).as_deref(),
        Some("H1254A"),
        "pinned: Word Info holds while hovering elsewhere"
    );
    pane::press(cx, &o, "escape");
    let pinned = o.shell.read_with(cx, |s, _| s.session().word_info.pinned);
    assert!(!pinned, "Esc unpins");
    pane::pointer_move(cx, &o, bara);
    rest(cx, &o, Duration::from_millis(300));
    pane::pointer_move(cx, &o, elohim);
    rest(cx, &o, Duration::from_millis(300));
    let shown = shown_strongs(cx, &o).unwrap();
    assert_ne!(shown, "H1254A", "unpinned: Word Info follows hover again");
    pane::close(cx, o);
}

/// Ports the egui Shell's reference popup (`references.rs::reference_popup`, covered there by
/// `crates/ui-egui/src/reference_tests.rs`): resting the pointer on a Scripture reference shows
/// the ★ Bible's text of it, laid out by our pipeline; moving off hides it.
#[gpui_kit::test]
fn hovering_a_scripture_reference_previews_its_text(cx: &mut TestAppContext) {
    let o = pane::open(
        cx,
        "reference-preview",
        &[support::commentary_citing_genesis_1_1()],
        "refs-test",
        "John 1:1",
    );
    let at = pane::word_spot(cx, &o, "Genesis", 0);
    pane::dispatch_move(cx, &o, at);
    pane::scheduled_frames(cx, &o);
    let preview = o
        .shell
        .read_with(cx, |s, _| s.reference_preview().cloned())
        .expect("a preview");
    assert_eq!(preview.parts.len(), 1);
    assert_eq!(preview.parts[0].label, "Gen 1:1");
    let text = &preview.parts[0].preview.as_ref().unwrap().text;
    assert!(text.starts_with("In the beginning God created"), "{text}");
    assert!(pane::shows(cx, &o, "Reference preview"));
    let off = pane::word_spot(cx, &o, "verse", 0);
    pane::pointer_move(cx, &o, off);
    pane::frames(cx, o.handle, 1);
    assert!(
        o.shell
            .read_with(cx, |s, _| s.reference_preview().is_none())
    );
    pane::close(cx, o);
}

/// The preview in the frames GPUI itself draws (no forced redraws): the pointer onto a
/// reference shows its preview in the frame drawn for that move, its text laid out by the
/// layout workers (a placeholder bar in that first frame, ADR 0004), then painted once laid
/// out; the pointer off it hides the preview in the frame drawn for that move.
#[gpui_kit::test]
fn a_reference_preview_follows_the_pointer_in_the_frames_gpui_draws(cx: &mut TestAppContext) {
    use gpui_kit::{InputEvent as _, Modifiers, MouseMoveEvent};
    let o = pane::open(
        cx,
        "reference-preview-frames",
        &[support::commentary_citing_genesis_1_1()],
        "refs-test",
        "John 1:1",
    );
    let at = pane::word_spot(cx, &o, "Genesis", 0);
    let off = pane::word_spot(cx, &o, "verse", 0);
    // One move, one frame: the frame GPUI draws for it (the window it made dirty).
    cx.update_window(o.handle, |_, window, cx| {
        window.dispatch_event(
            MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    let labels = pane::drawn_labels(cx, &o);
    assert!(
        labels.iter().any(|l| l == "Reference preview"),
        "the preview shows in the frame drawn for the move: {labels:?}"
    );
    assert!(
        obs_ui_gpui::reading::observed::snippets().is_empty(),
        "its text is not laid out on the UI thread"
    );
    // The frames GPUI asks for until the workers have laid it out.
    pane::scheduled_frames(cx, &o);
    let painted = obs_ui_gpui::reading::observed::snippets();
    assert!(
        painted
            .iter()
            .any(|t| t.starts_with("In the beginning God created")),
        "{painted:?}"
    );
    pane::dispatch_move(cx, &o, off);
    let labels = pane::drawn_labels(cx, &o);
    assert!(
        !labels.iter().any(|l| l == "Reference preview"),
        "the preview goes in the frame drawn for the move off it: {labels:?}"
    );
    pane::close(cx, o);
}

/// The library changing under a resting pointer (the #494 review's P2 3): the preview already
/// read is dropped with the old library's results (`Shell::poll_jobs_now`), so the pane's next
/// hit-test makes it again and the ★ Bible is read again, its new text shown rather than the
/// old library's, as egui's `References::refresh` clears its previews.
#[gpui_kit::test]
fn a_resting_reference_preview_is_read_again_when_the_library_changes(cx: &mut TestAppContext) {
    use obs_engine::testing::bibles::bible;
    use obs_scripture::{Book, Verse};
    let gen_1_1 = Verse::new(Book::Genesis, 1, 1);
    let before = bible(
        "star",
        "STAR",
        &[(
            gen_1_1,
            "In the beginning God created the heaven and the earth.",
        )],
        None,
        &[],
    );
    let (mut session, lab) = support::session("reference-preview-library");
    support::only(
        &mut session,
        &lab,
        &[before.clone(), support::commentary_citing_genesis_1_1()],
    );
    session.appearance.reduce_motion = true;
    let o = pane::open_session(cx, session, lab, "refs-test", "John 1:1");
    let reads =
        |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.passage_previews().reads());
    let shown = |text: &str| {
        obs_ui_gpui::reading::observed::snippets()
            .iter()
            .any(|t| t.starts_with(text))
    };
    let at = pane::word_spot(cx, &o, "Genesis", 0);
    pane::dispatch_move(cx, &o, at);
    pane::scheduled_frames(cx, &o);
    assert!(shown("In the beginning God created"));
    assert_eq!(reads(cx), 1);
    // A new revision of the ★ Bible, with other words, joins the library; the pointer rests.
    let mut after = bible(
        "star",
        "STAR",
        &[(gen_1_1, "At first the Lord made the sky and the land.")],
        None,
        &[],
    );
    after.manifest.revision = before.manifest.revision + 1;
    after.manifest.content_hash = after.content_hash();
    let path = o.lab.root.join("star-update.obr");
    obs_store::write_obr(&after, &path).unwrap();
    o.shell.update(cx, |s, cx| {
        s.session_mut().library.add_file(&path).unwrap();
        cx.notify();
    });
    // Only the frames GPUI asks for: the change's, then the preview's own.
    pane::scheduled_frames(cx, &o);
    assert_eq!(reads(cx), 2, "read again from the new library");
    assert!(
        shown("At first the Lord made"),
        "{:?}",
        obs_ui_gpui::reading::observed::snippets()
    );
    assert!(!shown("In the beginning God created"));
    pane::close(cx, o);
}

/// The Strong's number of the Tagged word `w` of `o`'s pane.
fn strongs_of(cx: &mut TestAppContext, o: &Open, w: &obs_ui_gpui::reading::WordHit) -> String {
    o.pane.read_with(cx, |p, _| {
        let (_, parts) = p.view().doc.tagged_word_at(w.unit, w.range.start).unwrap();
        parts[0].strongs.to_string()
    })
}

/// The egui pane hit-tests the pointer each frame (`pane.rs`, `response.hover_pos()`), so a
/// word scrolled out from under a pointer that rests is no longer the hovered one: the wheel
/// moves the text, and in the frames GPUI draws for it the underline is on the word now under
/// the pointer and Word Info, after its dwell, shows that word, not the one scrolled away.
#[gpui_kit::test]
fn the_hovered_word_follows_text_scrolled_under_a_still_pointer(cx: &mut TestAppContext) {
    use gpui_kit::{InputEvent as _, Modifiers, ScrollDelta, ScrollEvent, TouchPhase};
    let o = pane::open(
        cx,
        "hover-scroll",
        &[support::tagged_psalm_119()],
        "tagged-psalm",
        "Ps 119:1",
    );
    let spot = pane::tagged_spot(cx, &o, "H3");
    // Scrolled by as much as Verse 5's first word is below Verse 3's, it comes under the
    // pointer.
    let wheeled = pane::tagged_spot(cx, &o, "H5").y - spot.y;
    pane::dispatch_move(cx, &o, spot);
    rest(cx, &o, Duration::from_millis(200));
    assert_eq!(shown_strongs(cx, &o).as_deref(), Some("H3"));
    let before = o
        .pane
        .read_with(cx, |p, _| p.hovered_word().cloned())
        .unwrap();
    pane::dispatch(
        cx,
        &o,
        ScrollEvent {
            position: spot,
            delta: ScrollDelta::Pixels(point(px(0.0), -wheeled)),
            modifiers: Modifiers::default(),
            touch_phase: TouchPhase::Moved,
            source: Default::default(),
        }
        .to_platform_input(),
    );
    let after = o.pane.read_with(cx, |p, _| p.hovered_word().cloned());
    let after = after.expect("the pointer rests on the Tagged word scrolled under it");
    assert_ne!(after, before, "the word scrolled away is no longer hovered");
    let underlined: Vec<_> = obs_ui_gpui::reading::observed::overlays()
        .into_iter()
        .flat_map(|o| o.underline)
        .collect();
    assert!(
        !underlined.is_empty()
            && underlined.iter().all(|r| {
                r.origin.x <= spot.x
                    && spot.x <= r.origin.x + r.size.width
                    && (r.origin.y - spot.y).abs() < px(40.0)
            }),
        "the underline is under the pointer, not where the old word went: {underlined:?} at {spot:?}"
    );
    assert_eq!(strongs_of(cx, &o, &after), "H5");
    rest(cx, &o, Duration::from_millis(200));
    assert_eq!(
        shown_strongs(cx, &o).as_deref(),
        Some("H5"),
        "Word Info follows the word now under the pointer"
    );
    pane::close(cx, o);
}

/// The egui pane's wheel (`command` with the wheel is a zoom, never a scroll): Cmd+wheel does
/// not scroll on macOS, and Super+wheel scrolls on Linux and Windows, where Super is not Ctrl.
#[gpui_kit::test]
fn the_wheel_with_cmd_or_super_scrolls_only_where_it_is_not_the_command_key(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{InputEvent as _, Modifiers, ScrollDelta, ScrollEvent, TouchPhase};
    let o = pane::open(
        cx,
        "wheel-super",
        &[support::tagged_psalm_119()],
        "tagged-psalm",
        "Ps 119:1",
    );
    let at = o.pane.read_with(cx, |p, _| p.bounds().center());
    let top = |cx: &mut TestAppContext| o.pane.update(cx, |p, _| p.view_mut().position().0);
    let before = top(cx);
    pane::dispatch(
        cx,
        &o,
        ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
            modifiers: Modifiers {
                platform: true,
                ..Modifiers::default()
            },
            touch_phase: TouchPhase::Moved,
            source: Default::default(),
        }
        .to_platform_input(),
    );
    let scrolled = top(cx) > before;
    assert_eq!(
        scrolled,
        !cfg!(target_os = "macos"),
        "Cmd/Super+wheel scrolled: {scrolled}"
    );
    pane::close(cx, o);
}

/// Ports the egui gallery's long preview (`gallery_tests.rs`, "Ps 119:1-26", #308) and
/// `references.rs::whole_lines_height`: a reference to twenty Verses lays out far taller than
/// a popover, and the preview shows only the whole lines that fit in [`size::POPOVER`], fits
/// in the window, and says it is shortened, though the ★ Bible read every Verse it asked for.
///
/// [`size::POPOVER`]: obs_ui_gpui::tokens::size::POPOVER
#[gpui_kit::test]
fn a_long_reference_preview_shows_whole_lines_within_the_popover(cx: &mut TestAppContext) {
    use obs_engine::testing::bibles::v;
    use obs_scripture::{Book, Passage};
    use obs_ui_gpui::tokens::{WINDOW_HEIGHT, WINDOW_WIDTH, size::POPOVER};
    let (mut session, lab) = support::session("long-reference-preview");
    support::add_resource(&mut session, &lab, &support::tagged_psalm_119());
    let twenty = Passage::new(v(Book::Psalms, 119, 1), v(Book::Psalms, 119, 20)).unwrap();
    let commentary = support::commentary_citing("Ps 119:1-20", twenty);
    support::add_resource(&mut session, &lab, &commentary);
    // The Psalm is the ★ Bible the preview is read from.
    session.library.move_to("tagged-psalm", 0);
    session.appearance.reduce_motion = true;
    let o = pane::open_session(cx, session, lab, "refs-test", "John 1:1");
    let at = pane::word_spot(cx, &o, "Ps 119:1-20", 0);
    pane::dispatch_move(cx, &o, at);
    pane::scheduled_frames(cx, &o);
    let preview = o
        .shell
        .read_with(cx, |s, _| s.reference_preview().cloned())
        .expect("a preview");
    assert_eq!(preview.parts.len(), 1);
    let read = preview.parts[0].preview.as_ref().unwrap();
    assert!(
        read.text.starts_with("W001") && read.text.contains("W020") && !read.truncated,
        "the ★ Bible read all twenty Verses: {read:?}"
    );
    let painted = obs_ui_gpui::reading::observed::snippet_bounds();
    assert_eq!(painted.len(), 1, "{painted:?}");
    let shown = painted[0].size.height;
    assert!(
        px(0.0) < shown && shown <= px(POPOVER),
        "the preview's text is cut to the popover: {shown:?}"
    );
    let popover = cx
        .update_window(o.handle, |_, window, _| {
            use support::Driver as _;
            window.find_by_label("Reference preview").bounds()
        })
        .unwrap();
    assert!(
        popover.origin.x >= px(0.0)
            && popover.origin.y >= px(0.0)
            && popover.origin.x + popover.size.width <= px(WINDOW_WIDTH)
            && popover.origin.y + popover.size.height <= px(WINDOW_HEIGHT),
        "the popover fits in the window: {popover:?}"
    );
    assert!(
        pane::drawn_labels(cx, &o)
            .iter()
            .any(|l| l == obs_ui_gpui::references::PREVIEW_SHORTENED),
        "the preview says it is shortened: {:?}",
        pane::drawn_labels(cx, &o)
    );
    pane::close(cx, o);
}

/// Ports `crates/ui-egui/src/footnotes_tests.rs::a_tall_preview_shows_whole_lines_only`: a
/// preview taller than its popover shows whole lines only (#308).
#[test]
fn a_tall_preview_shows_whole_lines_only() {
    use obs_ui_gpui::references::whole_lines_height;
    let bottoms = [24.0, 48.0, 72.0, 96.0];
    assert_eq!(whole_lines_height(96.0, bottoms, 120.0), 96.0, "all fits");
    assert_eq!(
        whole_lines_height(96.0, bottoms, 80.0),
        72.0,
        "not 80: half a line"
    );
    assert_eq!(whole_lines_height(96.0, bottoms, 72.0), 72.0);
    assert_eq!(
        whole_lines_height(96.0, bottoms, 10.0),
        24.0,
        "at least one line"
    );
}
