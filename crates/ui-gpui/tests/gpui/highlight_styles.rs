//! Custom Highlight styles drawn on GPUI (#181, #382): a style made by command ("Promises", a
//! gold box) on Rom 8:28 survives a restart and is drawn in every Page tone in a colour that
//! reads there; Alt+1…9 and the right-click menu follow the active palette; a text colour
//! over a background is deepened to read on it. Each test names the egui test it ports
//! (`crates/ui-egui/src/highlight_styles_tests.rs`); the styles window itself is #396.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AppContext as _, TestAppContext};
use obs_engine::{Content, HighlightLook, Rgb, StyleAppearance, StyleTone};
use obs_reading::palette::MARK_CONTRAST;
use obs_reading::{DocPos, TonePalette, contrast};
use obs_scripture::{Book, Verse};
use serde_json::{Value, json};
use support::marks::{self as m, Rect};
use support::pane::{self, Open};

const ROM_8: [&str; 3] = [
    "And he that searcheth the hearts knoweth what is the mind of the Spirit, because he maketh intercession for the saints according to the will of God.",
    "And we know that all things work together for good to them that love God, to them who are the called according to his purpose.",
    "For whom he did foreknow, he also did predestinate to be conformed to the image of his Son, that he might be the firstborn among many brethren.",
];

fn rom(n: u16) -> Verse {
    Verse::new(Book::Romans, 8, n)
}

/// The egui tests' KJV of Rom 8:27-29.
fn kjv() -> obs_model::Resource {
    let verses: Vec<(Verse, &str)> = (27..=29)
        .map(|n| (rom(n), ROM_8[n as usize - 27]))
        .collect();
    obs_engine::testing::bibles::bible("kjv-rom", "KJV", &verses, None, &[])
}

/// Launch on a fresh User database with the KJV open at Rom 8:28.
fn launch(cx: &mut TestAppContext, name: &str) -> Open {
    pane::open(cx, name, &[kjv()], "kjv-rom", "Rom 8:28")
}

/// Close the window but keep the Lab (its User database), for a relaunch.
fn close_keeping_lab(cx: &mut TestAppContext, o: Open) -> support::Lab {
    let Open {
        handle,
        shell,
        pane,
        lab,
        ..
    } = o;
    drop(pane);
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    lab
}

/// The app launched again on `lab`'s Library and User database, the KJV at Rom 8:28.
fn relaunch(cx: &mut TestAppContext, lab: support::Lab) -> Open {
    let mut session = support::reopen(&lab);
    session.appearance.reduce_motion = true;
    pane::open_session(cx, session, lab, "kjv-rom", "Rom 8:28")
}

/// Rom 8:28 as `annotation.highlight` params, and its line rects in the window.
fn rom_8_28(cx: &mut TestAppContext, o: &Open) -> (Value, Vec<Rect>) {
    let (params, a, b) = o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        let (unit, start) = doc.verse_position(rom(28)).unwrap();
        let range = doc.verse_range_at(unit, start).unwrap();
        let unit_id = doc.units[unit].id.as_str();
        (
            json!({
                "resource": "kjv-rom", "start_unit": unit_id, "start": range.start,
                "end_unit": unit_id, "end": range.end,
            }),
            DocPos {
                unit,
                byte: range.start,
            },
            DocPos {
                unit,
                byte: range.end,
            },
        )
    });
    (params, m::screen_rects(cx, o, a, b))
}

/// Everything the pane painted in `color` this frame: backgrounds, underlines and boxes.
fn painted(color: Rgb) -> Vec<Rect> {
    let layer = m::layer(0);
    let mut out = m::backgrounds(&layer, color);
    out.extend(m::underlines(&layer, color));
    out.extend(m::boxes(&layer, color));
    out
}

/// Whether every piece of `verse` is marked by a rect painted in `color` spanning its columns
/// on its line (a box runs round a line's run of words).
fn marks_each(color: Rgb, verse: &[Rect]) -> bool {
    let painted = painted(color);
    verse.iter().all(|piece| {
        let mid = m::center(*piece).1;
        painted
            .iter()
            .any(|r| r[0] <= piece[0] + 0.6 && r[2] >= piece[2] - 0.6 && r[1] < mid && r[3] > mid)
    })
}

fn create_promises(cx: &mut TestAppContext, o: &Open) -> String {
    o.shell.update(cx, |s, _| {
        s.run(
            "highlight_style.create",
            &json!({ "name": "Promises", "look": "box", "color": "#c9a227" }),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    })
}

/// Acceptance criterion 1: "Promises" (gold box) made, Rom 8:28 highlighted with it, the app
/// restarted: it is drawn as a box around the verse in Paper, Sepia and Dark, each time in a
/// colour that meets WCAG AA against that tone's page.
#[gpui_kit::test]
fn promises_as_a_gold_box_on_rom_8_28_renders_in_every_page_tone_after_a_restart(
    cx: &mut TestAppContext,
) {
    let o = launch(cx, "styles-promises");
    let style = create_promises(cx, &o);
    let (mut params, _) = rom_8_28(cx, &o);
    params["style"] = json!(style);
    let highlight = o.shell.update(cx, |s, _| {
        s.run("annotation.highlight", &params).unwrap()["ids"][0]
            .as_str()
            .unwrap()
            .to_string()
    });
    let lab = close_keeping_lab(cx, o);
    let o = relaunch(cx, lab);
    let (kept, promises) = o.shell.read_with(cx, |s, _| {
        let content = s.session().annotation(&highlight).unwrap().content;
        (content, s.session().highlight_style(&style).unwrap())
    });
    assert_eq!(
        kept,
        Content::Highlight {
            style: style.clone()
        },
        "the Highlight kept its style"
    );
    assert_eq!(promises.name, "Promises");
    let mut colours = Vec::new();
    for tone in StyleTone::ALL {
        pane::run(cx, &o, "view.page_tone", json!({ "value": tone.id() }));
        pane::frames(cx, o.handle, 2);
        let palette = m::palette(cx, &o);
        assert_eq!(palette.tone, tone);
        let paint = palette.paint(&promises.appearance);
        assert_eq!(paint.look, HighlightLook::Box);
        assert_eq!(palette.check(HighlightLook::Box, paint.color), Ok(()));
        assert!(contrast(paint.color, palette.page) >= MARK_CONTRAST);
        let (_, verse) = rom_8_28(cx, &o);
        assert!(
            marks_each(paint.color, &verse),
            "{tone:?}: {:?} around {verse:?}",
            painted(paint.color)
        );
        colours.push(paint.color);
    }
    // Gold is too faint for a line on light paper: there it deepens; on Dark it is itself.
    assert_ne!(colours[0], promises.appearance.color);
    assert_eq!(colours[2], promises.appearance.color);
    pane::close(cx, o);
}

/// Alt+6 is the sixth style of the active palette; the right-click menu lists the active
/// palette; switching to an empty palette leaves Alt+1 to nothing.
#[gpui_kit::test]
fn the_keys_and_the_right_click_menu_follow_the_active_palette(cx: &mut TestAppContext) {
    let o = launch(cx, "styles-keys");
    let style = create_promises(cx, &o);
    pane::frames(cx, o.handle, 1);
    let at = pane::word_spot(cx, &o, "know", 1);
    pane::multi_click(cx, &o, at, 2);
    assert!(o.shell.read_with(cx, |s, cx| s.has_selection(o.tab, cx)));
    pane::press(cx, &o, "alt-6");
    let made = o
        .shell
        .read_with(cx, |s, _| s.session().annotations(None).unwrap());
    assert_eq!(made.len(), 1);
    assert_eq!(
        made[0].content,
        Content::Highlight {
            style: style.clone()
        }
    );

    // The right-click menu lists the palette, Promises last.
    pane::right_click(cx, &o, at);
    for label in ["Yellow", "Red underline", "Promises", "Highlight styles"] {
        assert!(
            pane::shows(cx, &o, label),
            "{label}: {:?}",
            pane::labels(cx, &o)
        );
    }
    // Each style after its swatch.
    let swatch = obs_ui_gpui::icons::Icon::Swatch.alt_text();
    let (swatches, items) = cx
        .update_window(o.handle, |_, window, cx| {
            use support::Driver;
            window.frame(cx);
            let swatches: Vec<_> = gpui_base::test_support::texts(window)
                .into_iter()
                .filter(|t| t.visible() && t.text() == swatch)
                .map(|t| t.bounds())
                .collect();
            let items: Vec<_> = ["Yellow", "Red underline", "Promises"]
                .into_iter()
                .map(|l| (l, window.find_by_label(l).bounds()))
                .collect();
            (swatches, items)
        })
        .unwrap();
    assert!(swatches.len() >= 3, "{swatches:?}");
    // Highlight styles opens its window (#396): it is enabled.
    let styles = cx
        .update_window(o.handle, |_, window, _| {
            use support::Driver;
            window.find_by_label("Highlight styles")
        })
        .unwrap();
    assert_ne!(styles.disabled(), Some(true));
    for (label, item) in items {
        assert!(
            swatches
                .iter()
                .any(|s| item.contains(&s.center()) && s.right() < item.center().x),
            "{label} at {item:?} starts with its swatch: {swatches:?}"
        );
    }
    pane::press(cx, &o, "escape");

    // A new palette, made active: no styles, so Alt+1 highlights nothing.
    let out = o.shell.update(cx, |s, _| {
        s.run("highlight_palette.create", &json!({ "name": "Themes" }))
            .unwrap()
    });
    pane::run(
        cx,
        &o,
        "highlight_palette.activate",
        json!({ "id": out["id"] }),
    );
    pane::multi_click(cx, &o, at, 2);
    pane::press(cx, &o, "alt-1");
    assert_eq!(
        o.shell
            .read_with(cx, |s, _| s.session().annotations(None).unwrap().len()),
        1
    );
    pane::close(cx, o);
}

/// A tone colour stored past the styles window (#396 refuses one that fails WCAG AA) is drawn
/// derived instead, never the failing colour; one that passes is drawn as stored. (The
/// window's half of the egui test comes with the window.)
#[test]
fn a_tone_adjustment_that_fails_aa_is_refused_and_never_drawn() {
    let base = StyleAppearance::new(HighlightLook::Background, Rgb::new(0xff, 0xe0, 0x66));
    let rose = StyleAppearance {
        paper: Some(Rgb::new(0xff, 0xe0, 0xf0)),
        ..base
    };
    assert_eq!(
        TonePalette::PAPER.paint(&rose).color,
        Rgb::new(0xff, 0xe0, 0xf0)
    );
    let faint = StyleAppearance {
        paper: Some(Rgb::new(0x20, 0x20, 0x20)),
        ..base
    };
    let drawn = TonePalette::PAPER.paint(&faint).color;
    assert_ne!(drawn, Rgb::new(0x20, 0x20, 0x20));
    assert_eq!(
        TonePalette::PAPER.check(HighlightLook::Background, drawn),
        Ok(())
    );
}

/// A text-colour Highlight over a background Highlight: each passes WCAG AA alone on Paper,
/// but grey on grey does not, so the glyphs are drawn deepened until they read on the
/// background actually under them (#21).
#[gpui_kit::test]
fn text_coloured_over_a_background_highlight_still_meets_wcag_aa(cx: &mut TestAppContext) {
    let o = launch(cx, "styles-overlap");
    let make = |cx: &mut TestAppContext, look: &str, color: &str| {
        o.shell.update(cx, |s, _| {
            s.run(
                "highlight_style.create",
                &json!({ "look": look, "color": color }),
            )
            .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        })
    };
    let grey = make(cx, "background", "#d0d0d0");
    let slate = make(cx, "text_color", "#5e5e5e");
    let palette = m::palette(cx, &o);
    assert_eq!(palette.tone, StyleTone::Paper);
    let appearance = |cx: &mut TestAppContext, id: &str| {
        o.shell.read_with(cx, |s, _| {
            s.session().highlight_style(id).unwrap().appearance
        })
    };
    let ground = palette.paint(&appearance(cx, &grey)).color;
    let text = palette.paint(&appearance(cx, &slate)).color;
    assert_eq!(ground, Rgb::new(0xd0, 0xd0, 0xd0), "passes alone");
    assert_eq!(text, Rgb::new(0x5e, 0x5e, 0x5e), "passes alone");
    assert!(contrast(text, ground) < 4.5, "but not together");

    let (mut params, verse) = rom_8_28(cx, &o);
    for style in [&grey, &slate] {
        params["style"] = json!(style);
        pane::run(cx, &o, "annotation.highlight", params.clone());
    }
    pane::frames(cx, o.handle, 2);
    assert!(marks_each(ground, &verse));
    let drawn: Vec<Rgb> = m::glyph_colors()
        .into_iter()
        .filter(|(at, _)| verse.iter().any(|r| m::contains(*r, *at)))
        .map(|(_, c)| c)
        .collect();
    assert!(drawn.len() > 50, "{} glyphs", drawn.len());
    for c in &drawn {
        let ratio = contrast(*c, ground);
        assert!(ratio >= 4.5, "{c:?} on {ground:?}: {ratio:.2}:1");
        assert_ne!(*c, palette.ink, "still a text colour, not the ink");
    }
    assert!(drawn.iter().all(|c| *c == drawn[0]), "{drawn:?}");
    pane::close(cx, o);
}

/// Whatever colour a user picks, each look's derived colour meets WCAG AA in every tone, and
/// its margin mark shows against the page (#21).
#[test]
fn derived_colours_meet_wcag_aa_for_any_colour_look_and_tone() {
    let steps = [0u8, 51, 102, 153, 204, 255];
    let mut checked = 0;
    for tone in StyleTone::ALL {
        let palette = TonePalette::for_style_tone(tone, false);
        for r in steps {
            for g in steps {
                for b in steps {
                    for look in HighlightLook::ALL {
                        let a = StyleAppearance::new(look, Rgb::new(r, g, b));
                        let paint = palette.paint(&a);
                        assert_eq!(
                            palette.check(look, paint.color),
                            Ok(()),
                            "{tone:?} {look:?} {r},{g},{b} → {:?}",
                            paint.color
                        );
                        let mark = contrast(paint.mark, palette.page);
                        assert!(mark >= MARK_CONTRAST, "{tone:?} {look:?} mark {mark:.2}");
                        checked += 1;
                    }
                }
            }
        }
    }
    assert_eq!(checked, 3 * 216 * 4);
    // A colour that already passes is kept as chosen.
    let gold = StyleAppearance::new(HighlightLook::Box, Rgb::new(0xc9, 0xa2, 0x27));
    assert_eq!(
        TonePalette::DARK.paint(&gold).color,
        Rgb::new(0xc9, 0xa2, 0x27)
    );
}

/// The egui toolbar's … and right-click menu's Highlight styles (`Annotate::Styles`) open the
/// Highlight styles window (#181, #396).
#[gpui_kit::test]
fn the_toolbar_and_the_right_click_menu_open_the_highlight_styles_window(cx: &mut TestAppContext) {
    let o = launch(cx, "styles-open");
    let styles_open = |cx: &mut TestAppContext, o: &Open| {
        o.shell.read_with(cx, |s, _| s.styles_window().is_some())
    };
    let at = pane::word_spot(cx, &o, "know", 1);
    pane::multi_click(cx, &o, at, 2);
    pane::frames(cx, o.handle, 1);
    assert!(!styles_open(cx, &o));
    pane::click_label(cx, &o, "Highlight styles");
    pane::frames(cx, o.handle, 2);
    assert!(styles_open(cx, &o), "the toolbar's … opens the window");
    pane::click_label(cx, &o, "Close Highlight styles");
    pane::frames(cx, o.handle, 1);
    assert!(!styles_open(cx, &o));
    pane::right_click(cx, &o, at);
    pane::click_label(cx, &o, "Highlight styles");
    pane::frames(cx, o.handle, 2);
    assert!(styles_open(cx, &o), "the right-click menu opens the window");
    pane::close(cx, o);
}
