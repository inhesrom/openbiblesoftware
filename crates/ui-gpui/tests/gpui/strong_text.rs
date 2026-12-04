//! egui's strong text (#452): `RichText::strong()` only sets the strong text colour (egui's
//! `widgets.active` lapis, or the colour the caller gives); egui bolds nothing. The Guides',
//! the Word Study's and Word Info's strong texts (a Commentary row's title, a cross-reference
//! group's Verse, a Lexicon entry's title, a Verse in Occurrences, a Strong's number, PARTS…)
//! are drawn in the regular weight, in their colour, as egui draws them.
//!
//! What a frame painted is read as the contrast audit reads it (`support::paint`), in the
//! Page tone tests' window (`page_tone.rs`), with Gentium Plus as the interface font: the bundled
//! Ubuntu Light has no bold face, so a bold weight asked of it draws the same face, where an
//! interface font the user chose with a bold face (#138) draws it bold.

#![cfg(any(target_os = "linux", target_os = "macos"))]

use crate::page_tone::{Open, close, launch, open_guide, page_in, painted, run, settle};
use crate::support;

use gpui_kit::{Bounds, HeadlessAppContext, Hsla};
use obs_engine::{Guide, ShownWord};
use serde_json::json;
use support::Driver as _;
use support::paint::{PaintedFrame, PaintedGlyph};

/// The chrome's glyphs (not Resource text, laid out by the layout workers) painted in `region`.
fn chrome_glyphs<'a>(frame: &'a PaintedFrame, region: &Bounds<f32>) -> Vec<&'a PaintedGlyph> {
    (frame.glyphs.iter())
        .filter(|g| g.ch.is_some() && region.contains(&g.bounds.center()))
        .collect()
}

/// The characters of the bold glyphs in `region`, other than a title's (a Tab's heading, in
/// the display face's bold, as egui's `title_text`).
fn bold_in(frame: &PaintedFrame, region: &Bounds<f32>) -> String {
    let title = obs_ui_gpui::tokens::text::TITLE;
    (chrome_glyphs(frame, region).into_iter())
        .filter(|g| g.bold && g.size < title - 0.5)
        .filter_map(|g| g.ch)
        .collect()
}

fn hsla(c: obs_engine::Rgb) -> Hsla {
    obs_ui_gpui::tokens::rgba(c).into()
}

/// The chrome's colour role `pick` in the current Look.
fn role(
    cx: &mut HeadlessAppContext,
    pick: fn(&obs_ui_gpui::tokens::Chrome) -> obs_engine::Rgb,
) -> Hsla {
    cx.update(|cx| hsla(pick(&obs_ui_gpui::theme::look(cx).chrome)))
}

/// [`launch`], with Gentium Plus (bundled, with its Bold face) as the interface font.
fn launch_in_gentium(cx: &mut HeadlessAppContext, name: &str) -> Open {
    let o = launch(cx, name);
    cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            let gentium = obs_engine::FontChoice {
                family: obs_ui_gpui::theme::DISPLAY_FAMILY.into(),
                style: "Regular".into(),
                missing_noticed: false,
            };
            (s.session_mut().fonts).set(obs_engine::FontSlot::Interface, Some(gentium));
            cx.notify();
        })
    });
    settle(cx, &o);
    let family = cx.update(|cx| obs_ui_gpui::theme::look(cx).interface_family);
    assert_eq!(family, obs_ui_gpui::theme::DISPLAY_FAMILY);
    o
}

/// Every kind of Guide, on its first frame with its sections in: no text on its page is bold
/// but its title. Before #452 the Passage Guide's Commentary titles and cross-reference
/// headings, the Exegetical Guide's Verses, the Word Study's Lexicon titles and Occurrences,
/// and the Topic Guide's and Factbook's article titles were bold.
#[test]
fn the_guides_draw_egui_strong_text_in_the_regular_weight() {
    let mut cx = support::paint::context();
    let o = launch_in_gentium(&mut cx, "strong-text-guides");
    let lapis = role(&mut cx, |c| c.lapis);
    let mut bold = Vec::new();
    for guide in Guide::ALL {
        run(&mut cx, &o, "layout.reset", json!({}));
        let panel = open_guide(&mut cx, &o, guide);
        let frame = painted(&mut cx, &o);
        let (page, _) = page_in(&frame, &panel);
        let shown = bold_in(&frame, &page);
        if !shown.is_empty() {
            bold.push((guide.title(), shown));
        }
        // Their lapis strong texts are on the page (a Commentary's title, a Verse, a Lexicon
        // entry's title).
        if matches!(
            guide,
            Guide::PassageGuide | Guide::ExegeticalGuide | Guide::WordStudy
        ) {
            assert!(
                chrome_glyphs(&frame, &page)
                    .iter()
                    .any(|g| g.color == lapis),
                "{}: lapis text on its page",
                guide.title()
            );
        }
    }
    assert!(bold.is_empty(), "bold: {bold:?}");
    close(&mut cx, o);
}

/// A cross-reference's popover in the Passage Guide names each part it shows in egui's
/// `ui.strong`: lapis, regular, as the link it opens from.
#[test]
fn a_cross_references_popover_names_its_passage_in_lapis_regular() {
    let mut cx = support::paint::context();
    let o = launch_in_gentium(&mut cx, "strong-text-popover");
    let lapis = role(&mut cx, |c| c.lapis);
    open_guide(&mut cx, &o, Guide::PassageGuide);
    // The Cross-references section's first target link.
    let (label, at) = cx
        .update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            let target = (w.elements().into_iter())
                .filter(|e| e.visible())
                .find(|e| {
                    e.path().last().is_some_and(|id| {
                        let id = format!("{id:?}");
                        id.contains("\"xref-")
                            && !["xref-group", "xref-preview", "xref-all"]
                                .iter()
                                .any(|other| id.contains(other))
                    })
                })
                .expect("a cross-reference target");
            (
                target.label().unwrap().to_string(),
                target.bounds().center(),
            )
        })
        .unwrap();
    // Where `label` is an observed text (the popover names its part with one).
    let named = |cx: &mut HeadlessAppContext| -> Vec<Bounds<f32>> {
        cx.update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            (gpui_base::test_support::texts(w).into_iter())
                .filter(|t| t.visible() && t.text() == label)
                .map(|t| {
                    let b = t.bounds();
                    Bounds::new(
                        gpui_kit::point(f32::from(b.origin.x), f32::from(b.origin.y)),
                        gpui_kit::size(f32::from(b.size.width), f32::from(b.size.height)),
                    )
                })
                .collect()
        })
        .unwrap()
    };
    let before = named(&mut cx);
    cx.update_window(o.handle, |_, w, cx| w.pointer_move(at, cx))
        .unwrap();
    settle(&mut cx, &o);
    let parts: Vec<Bounds<f32>> = (named(&mut cx).into_iter())
        .filter(|b| !before.contains(b))
        .collect();
    assert_eq!(parts.len(), 1, "{label:?} named in its popover: {parts:?}");
    let frame = painted(&mut cx, &o);
    let glyphs = chrome_glyphs(&frame, &parts[0]);
    assert!(!glyphs.is_empty(), "{label:?} painted at {:?}", parts[0]);
    for g in glyphs {
        assert!(
            !g.bold && g.color == lapis,
            "{label:?} in its popover: {g:?}"
        );
    }
    close(&mut cx, o);
}

/// Word Info on a word with a prefix: its Strong's numbers and PARTS are in the regular
/// weight (egui's `.strong()` lapis numbers and muted caption).
#[test]
fn word_info_draws_egui_strong_text_in_the_regular_weight() {
    let mut cx = support::paint::context();
    let o = launch_in_gentium(&mut cx, "strong-text-word-info");
    let tab =
        run(&mut cx, &o, "tool.word_info", json!({ "split": true })).expect("Word Info")["tab"]
            .as_u64()
            .unwrap();
    let part = |strongs: &str, gloss: &str| obs_model::MorphemePart {
        strongs: strongs.parse().unwrap(),
        lemma: None,
        morph: None,
        gloss: Some(gloss.into()),
    };
    let word = ShownWord::new(
        "וַיִּבְרָא",
        true,
        "Genesis 1:1 (TAHOT)".into(),
        &[part("H9001", "and"), part("H1254A", "he created")],
        |_| None,
    )
    .unwrap();
    assert_eq!(word.parts.len(), 1, "a prefix");
    cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            s.session_mut().word_info.hover(word);
            cx.notify();
        })
    });
    settle(&mut cx, &o);
    let panel = cx.update(|cx| {
        let s = o.shell.read(cx);
        let tab = obs_engine::TabId(tab);
        let panel = s.session().workspace.panel_of(tab).expect("its Panel");
        let b = s.panel_motion().drawn(panel).expect("its Panel drawn");
        Bounds::new(
            gpui_kit::point(f32::from(b.origin.x), f32::from(b.origin.y)),
            gpui_kit::size(f32::from(b.size.width), f32::from(b.size.height)),
        )
    });
    let labels: Vec<String> = cx
        .update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            (w.elements().into_iter())
                .filter_map(|e| e.label().map(str::to_string))
                .collect()
        })
        .unwrap();
    for shown in ["H1254A", obs_ui_gpui::word_info_tab::PARTS, "H9001"] {
        assert!(
            labels.iter().any(|l| l == shown),
            "{shown} on Word Info's page: {labels:?}"
        );
    }
    let frame = painted(&mut cx, &o);
    let (page, _) = page_in(&frame, &panel);
    let bold = bold_in(&frame, &page);
    assert!(bold.is_empty(), "Word Info: bold {bold:?}");
    close(&mut cx, o);
}
