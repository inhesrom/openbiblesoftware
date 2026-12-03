//! Find in Resource (#175) in the GPUI reading pane (#381): Ctrl+F through the engine's
//! `tab.find`, the Find bar's field, its count and steps, its options, and the matches painted
//! over the right glyphs, in English, Greek and Hebrew. Each test names the egui test it ports
//! (`crates/ui-egui/src/find_tests.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AppContext as _, Bounds, Pixels, TestAppContext, point, px};
use obs_engine::{TabId, TabKind, Tool};
use obs_scripture::Book;
use obs_ui_gpui::find::{FindStatus, status_text};
use support::pane::{self, Open};

fn kjv(cx: &mut TestAppContext, name: &str) -> Open {
    pane::open(
        cx,
        name,
        &[obs_engine::testing::kjv_john()],
        "kjv",
        "John 1:1",
    )
}

/// The text of every match, in order.
fn found_texts(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        p.find()
            .map(|f| {
                f.matches()
                    .iter()
                    .map(|m| doc.units[m.unit].text[m.range.clone()].to_string())
                    .collect()
            })
            .unwrap_or_default()
    })
}

fn current(cx: &mut TestAppContext, o: &Open) -> Option<usize> {
    o.pane
        .read_with(cx, |p, _| p.find().and_then(|f| f.current))
}

fn status(cx: &mut TestAppContext, o: &Open) -> Option<FindStatus> {
    o.pane.read_with(cx, |p, _| p.find().map(|f| f.status()))
}

/// The Find matches the last frame painted: the current one's rectangles, and the others'.
fn painted() -> (Vec<Bounds<Pixels>>, Vec<Bounds<Pixels>>) {
    let found: Vec<_> = obs_ui_gpui::reading::observed::overlays()
        .into_iter()
        .flat_map(|o| o.found)
        .collect();
    let current = found.iter().filter(|(_, c)| *c).map(|(r, _)| *r).collect();
    let others = found.iter().filter(|(_, c)| !*c).map(|(r, _)| *r).collect();
    (current, others)
}

/// Type `text` into the Find bar's field, which has the keyboard, and wait for the worker.
fn find(cx: &mut TestAppContext, o: &Open, text: &str) {
    pane::press(cx, o, "ctrl-f");
    pane::type_text(cx, o, text);
    pane::settle(cx, o);
}

/// Ports `find_tests.rs::ctrl_f_love_in_kjv_john_counts_every_hit_enter_steps_through_all_in_order_and_esc_clears`
/// on the engine's KJV John fixture: Ctrl+F opens the bar with the keyboard in its field,
/// every "God" is found in document order, the first from the top is current ("1 of 5"),
/// Enter steps through every match in order and wraps, Shift+Enter and Previous go back,
/// Next forward, and Esc closes the bar and clears every match.
#[gpui_kit::test]
fn ctrl_f_god_in_kjv_john_counts_every_hit_enter_steps_through_all_and_esc_clears(
    cx: &mut TestAppContext,
) {
    let o = kjv(cx, "find-god");
    let expected: Vec<(usize, usize)> = o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        doc.units
            .iter()
            .enumerate()
            .flat_map(|(u, unit)| {
                unit.text
                    .to_lowercase()
                    .match_indices("god")
                    .map(move |(b, _)| (u, b))
                    .collect::<Vec<_>>()
            })
            .collect()
    });
    let n = expected.len();
    assert_eq!(n, 5, "the fixture's count");
    assert!(!pane::shows(cx, &o, obs_ui_gpui::find::FIND_HINT));
    find(cx, &o, "god");
    assert!(
        pane::shows(cx, &o, obs_ui_gpui::find::FIND_HINT),
        "{:?}",
        pane::labels(cx, &o)
    );
    let matches: Vec<(usize, usize)> = o.pane.read_with(cx, |p, _| {
        p.find()
            .unwrap()
            .matches()
            .iter()
            .map(|m| (m.unit, m.range.start))
            .collect()
    });
    assert_eq!(
        matches, expected,
        "typed into the field, which had the keyboard"
    );
    assert_eq!(current(cx, &o), Some(0));
    assert!(
        pane::shows(cx, &o, &format!("1 of {n}")),
        "{:?}",
        pane::labels(cx, &o)
    );
    let (now, others) = painted();
    assert_eq!(now.len(), 1, "one current match painted");
    assert!(!others.is_empty(), "the other matches are painted");
    for k in 1..=n {
        pane::press(cx, &o, "enter");
        let want = k % n;
        assert_eq!(current(cx, &o), Some(want), "Enter #{k}");
        assert!(
            pane::shows(cx, &o, &format!("{} of {n}", want + 1)),
            "Enter #{k}"
        );
        let (now, _) = painted();
        assert_eq!(
            now.len(),
            1,
            "Enter #{k}: the current match is in view and painted"
        );
    }
    pane::press(cx, &o, "shift-enter");
    assert_eq!(current(cx, &o), Some(n - 1));
    pane::click_label(cx, &o, "Previous match");
    assert_eq!(current(cx, &o), Some(n - 2));
    pane::click_label(cx, &o, "Next match");
    assert_eq!(current(cx, &o), Some(n - 1));
    // The engine's tab.find_next steps it too.
    pane::run(
        cx,
        &o,
        "tab.find_next",
        serde_json::json!({ "tab": o.tab.0 }),
    );
    assert_eq!(current(cx, &o), Some(0));
    // Esc in the bar closes it and clears every match.
    pane::press(cx, &o, "escape");
    assert!(status(cx, &o).is_none());
    assert!(!pane::shows(cx, &o, obs_ui_gpui::find::FIND_HINT));
    let (now, others) = painted();
    assert!(now.is_empty() && others.is_empty());
    // Ctrl+F opens a new, empty one.
    pane::press(cx, &o, "ctrl-f");
    assert_eq!(status(cx, &o), Some(FindStatus::Empty));
    pane::close(cx, o);
}

/// Ports `find_tests.rs::whole_word_and_match_case_narrow_the_hits`.
#[gpui_kit::test]
fn whole_word_and_match_case_narrow_the_hits(cx: &mut TestAppContext) {
    let o = kjv(cx, "find-options");
    find(cx, &o, "so");
    // "so loved", "Son", "whosoever", "Son".
    assert_eq!(found_texts(cx, &o), ["so", "So", "so", "So"]);
    pane::click_label(cx, &o, "Whole word");
    pane::settle(cx, &o);
    assert_eq!(found_texts(cx, &o), ["so"]);
    assert!(pane::shows(cx, &o, "1 of 1"), "{:?}", pane::labels(cx, &o));
    pane::click_label(cx, &o, "Whole word");
    find(cx, &o, "for");
    assert_eq!(found_texts(cx, &o), ["For", "For"]);
    pane::click_label(cx, &o, "Match case");
    pane::settle(cx, &o);
    assert!(found_texts(cx, &o).is_empty());
    assert!(
        pane::shows(cx, &o, "No matches"),
        "{:?}",
        pane::labels(cx, &o)
    );
    assert_eq!(
        status_text(status(cx, &o).unwrap()),
        "No matches".to_string()
    );
    pane::close(cx, o);
}

/// Hebrew without its points and cantillation marks.
fn unpointed(s: &str) -> String {
    s.chars()
        .filter(|c| !('\u{0591}'..='\u{05C7}').contains(c) || *c == '\u{05BE}')
        .collect()
}

/// Ports `find_tests.rs::ignore_diacritics_finds_greek_and_hebrew_typed_without_accents_or_points`:
/// Greek typed without accents finds the accented words, and not with Ignore diacritics off;
/// Hebrew typed without points finds the pointed words, and the current match is painted over
/// the right-to-left word's glyphs.
#[gpui_kit::test]
fn ignore_diacritics_finds_greek_and_hebrew_typed_without_accents_or_points(
    cx: &mut TestAppContext,
) {
    let o = pane::open(
        cx,
        "find-greek",
        &[support::greek_john_1()],
        "tagnt-test",
        "John 1:1",
    );
    find(cx, &o, "λογος");
    assert_eq!(found_texts(cx, &o), ["λόγος", "λόγος", "λόγος"]);
    find(cx, &o, "θεος");
    assert_eq!(found_texts(cx, &o), ["θεὸς"]);
    let (now, _) = painted();
    let spot = pane::word_spot(cx, &o, "θεὸς", 0);
    assert!(now.iter().any(|r| r.contains(&spot)), "over θεὸς: {now:?}");
    pane::click_label(cx, &o, "Ignore diacritics");
    pane::settle(cx, &o);
    assert!(found_texts(cx, &o).is_empty());
    find(cx, &o, "θεὸς");
    assert_eq!(found_texts(cx, &o), ["θεὸς"]);
    pane::close(cx, o);

    let o = pane::open(
        cx,
        "find-hebrew",
        &[support::hebrew_genesis_1()],
        "tahot-test",
        "Gen 1:1",
    );
    find(cx, &o, "אלהים");
    let found = found_texts(cx, &o);
    assert_eq!(found.len(), 6, "{found:?}");
    assert!(found.iter().all(|w| unpointed(w) == "אלהים"), "{found:?}");
    assert_eq!(current(cx, &o), Some(0));
    let (now, _) = painted();
    let first = pane::word_spot(cx, &o, &found[0], 0);
    assert!(
        now.iter().any(|r| r.contains(&first)),
        "over אֱלֹהִים: {now:?}"
    );
    find(cx, &o, "בראשית");
    assert_eq!(found_texts(cx, &o), ["בְּרֵאשִׁ֖ית"]);
    pane::close(cx, o);
}

/// Ports `find_tests.rs::ctrl_f_with_a_selection_finds_the_selected_words`.
#[gpui_kit::test]
fn ctrl_f_with_a_selection_finds_the_selected_words(cx: &mut TestAppContext) {
    let o = kjv(cx, "find-selection");
    let at = pane::word_spot(cx, &o, "beginning", 0);
    pane::multi_click(cx, &o, at, 2);
    pane::press(cx, &o, "ctrl-f");
    pane::settle(cx, &o);
    let text = o.pane.read_with(cx, |p, _| p.find().unwrap().text.clone());
    assert_eq!(text, "beginning");
    assert_eq!(found_texts(cx, &o), ["beginning", "beginning"]);
    // The engine's tab.find with a text, as the Command box runs it.
    pane::run(
        cx,
        &o,
        "tab.find",
        serde_json::json!({ "tab": o.tab.0, "text": "Word" }),
    );
    pane::settle(cx, &o);
    assert_eq!(found_texts(cx, &o), ["Word", "Word", "Word"]);
    pane::close(cx, o);
}

/// How many clusters (a letter, a ligature, a verse number's digit) the last frame laid out in
/// view have their middle inside `r`, a window rectangle (the egui tests' `glyphs_in`).
fn clusters_in(cx: &mut TestAppContext, o: &Open, r: Bounds<Pixels>) -> usize {
    o.pane.read_with(cx, |p, _| {
        let view = p.view();
        let [ox, oy] = view.text_origin;
        let height = f32::from(p.bounds().size.height);
        let mut n = 0;
        for (_, top, laid) in view.laid_in_view(height) {
            for line in &laid.lines {
                let y = oy + top + (line.top + line.bottom) / 2.0;
                for item in &line.items {
                    for (_, x0, x1) in item.clusters() {
                        if r.contains(&point(px(ox + (x0 + x1) / 2.0), px(y))) {
                            n += 1;
                        }
                    }
                }
            }
        }
        n
    })
}

/// The count and Previous and Next in the frames GPUI itself draws (no forced redraws): the
/// pane finds and steps after the Tab has drawn the bar, so the bar's count is right only
/// when the pane asks for the frame that shows it. When the worker answers, the count is
/// "1 of 5", not "Finding…"; Enter and Next show the match they stepped to.
#[gpui_kit::test]
fn the_find_bars_count_follows_in_the_frames_gpui_draws(cx: &mut TestAppContext) {
    let o = kjv(cx, "find-frames");
    pane::press(cx, &o, "ctrl-f");
    pane::type_text(cx, &o, "god");
    pane::scheduled_frames(cx, &o);
    assert_eq!(
        status(cx, &o),
        Some(FindStatus::Found {
            current: Some(0),
            total: 5
        })
    );
    let shown = |cx: &mut TestAppContext, label: &str| {
        let labels = pane::drawn_labels(cx, &o);
        assert!(labels.iter().any(|l| l == label), "no {label}: {labels:?}");
    };
    shown(cx, "1 of 5");
    pane::dispatch_key(cx, &o, "enter");
    assert_eq!(current(cx, &o), Some(1));
    shown(cx, "2 of 5");
    let next = pane::drawn_center(cx, &o, "Next match");
    pane::dispatch_click(cx, &o, next);
    assert_eq!(current(cx, &o), Some(2));
    shown(cx, "3 of 5");
    pane::close(cx, o);
}

/// The full-length John of the egui Find tests (`find_tests.rs::kjv_john`).
fn full_john(cx: &mut TestAppContext, name: &str) -> Open {
    pane::open(
        cx,
        name,
        &[support::full_kjv_john()],
        "kjv-john",
        "John 1:1",
    )
}

/// Ports `find_tests.rs::real_kjv_john_love_counts_and_enter_visits_every_hit_in_order`
/// (which needs the real KJV, `OBS_KJV_OBR`) and the stepping of
/// `ctrl_f_love_in_kjv_john_counts_every_hit_enter_steps_through_all_in_order_and_esc_clears`
/// on that test's full-length John: every "love" however written is found, the first from
/// John 1:1 is current, and Enter visits every match in order, each scrolled into view (they
/// are chapters apart) and painted over its four letters only; Esc clears them.
#[gpui_kit::test]
fn real_kjv_john_love_counts_and_enter_visits_every_hit_in_order(cx: &mut TestAppContext) {
    let o = full_john(cx, "find-love");
    let expected: Vec<(usize, usize)> = o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        doc.units
            .iter()
            .enumerate()
            .flat_map(|(u, unit)| {
                unit.text
                    .to_lowercase()
                    .match_indices("love")
                    .map(move |(b, _)| (u, b))
                    .collect::<Vec<_>>()
            })
            .collect()
    });
    find(cx, &o, "love");
    let matches: Vec<(usize, usize)> = o.pane.read_with(cx, |p, _| {
        let f = p.find().unwrap();
        f.matches()
            .iter()
            .map(|m| (m.unit, m.range.start))
            .collect()
    });
    assert_eq!(matches, expected);
    let n = matches.len();
    assert!(n > 15, "{n}");
    assert_eq!(current(cx, &o), Some(0), "the first hit from John 1:1");
    assert!(
        pane::shows(cx, &o, &format!("1 of {n}")),
        "{:?}",
        pane::labels(cx, &o)
    );
    for k in 1..=n {
        pane::press(cx, &o, "enter");
        let want = k % n;
        assert_eq!(current(cx, &o), Some(want), "Enter #{k}");
        let (now, _) = painted();
        assert!(
            !now.is_empty(),
            "Enter #{k}: the current hit is scrolled into view and drawn"
        );
        let letters: usize = now.iter().map(|r| clusters_in(cx, &o, *r)).sum();
        assert_eq!(
            letters, 4,
            "Enter #{k}: over “love” ({:?}, {now:?})",
            matches[want]
        );
    }
    pane::press(cx, &o, "escape");
    assert!(status(cx, &o).is_none());
    let (now, others) = painted();
    assert!(now.is_empty() && others.is_empty());
    pane::close(cx, o);
}

/// Ports `find_tests.rs::a_hit_at_a_verse_start_covers_its_letters_not_the_verse_number`.
#[gpui_kit::test]
fn a_hit_at_a_verse_start_covers_its_letters_not_the_verse_number(cx: &mut TestAppContext) {
    let verses = [
        (
            13,
            9,
            "For this, Thou shalt not commit adultery, Thou shalt not kill, Thou shalt not \
             steal, Thou shalt not bear false witness, Thou shalt not covet; and if there be \
             any other commandment, it is briefly comprehended in this saying, namely, Thou \
             shalt love thy neighbour as thyself.",
        ),
        (
            13,
            10,
            "Love worketh no ill to his neighbour: therefore love is the fulfilling of the law.",
        ),
    ]
    .map(|(c, v, t)| (c, v, t.to_string()));
    let romans = support::english_bible("kjv-rom", "KJV Romans", "KJVR", Book::Romans, &verses);
    let o = pane::open(cx, "find-verse-start", &[romans], "kjv-rom", "Rom 13:9");
    find(cx, &o, "love");
    assert_eq!(found_texts(cx, &o), ["love", "Love", "love"]);
    pane::press(cx, &o, "enter");
    assert_eq!(current(cx, &o), Some(1));
    // "10" is drawn just before "Love", but only the four letters are marked.
    let (now, others) = painted();
    let letters: usize = now.iter().map(|r| clusters_in(cx, &o, *r)).sum();
    assert_eq!(letters, 4, "{now:?}");
    for r in now.iter().chain(&others) {
        assert_eq!(clusters_in(cx, &o, *r), 4, "{r:?}");
    }
    pane::close(cx, o);
}

/// Ports `find_tests.rs::highlights_stay_on_their_words_after_a_text_size_change`.
#[gpui_kit::test]
fn highlights_stay_on_their_words_after_a_text_size_change(cx: &mut TestAppContext) {
    let o = full_john(cx, "find-text-size");
    find(cx, &o, "love");
    // Go to a crowded place: Jn 13:34 has three hits.
    for _ in 0..3 {
        pane::press(cx, &o, "enter");
    }
    let rects = |cx: &mut TestAppContext| -> Vec<(Bounds<Pixels>, usize)> {
        let (now, others) = painted();
        now.into_iter()
            .chain(others)
            .map(|r| (r, clusters_in(cx, &o, r)))
            .collect()
    };
    let before = rects(cx);
    assert!(before.len() >= 3, "{before:?}");
    assert!(before.iter().all(|(_, n)| *n == 4), "{before:?}");
    let was = current(cx, &o);
    let size = o.shell.read_with(cx, |s, _| s.session().text.size);
    pane::run(cx, &o, "view.text_larger", serde_json::json!({}));
    pane::run(cx, &o, "view.text_larger", serde_json::json!({}));
    pane::settle(cx, &o);
    let grown = o.shell.read_with(cx, |s, _| s.session().text.size);
    assert!(grown > size, "{size} → {grown}");
    let after = rects(cx);
    assert!(after.len() >= 3, "{after:?}");
    assert!(after.iter().all(|(_, n)| *n == 4), "{after:?}");
    // Larger text: taller highlights, the same current hit, still in view.
    let tallest = |v: &[(Bounds<Pixels>, usize)]| {
        v.iter()
            .map(|(r, _)| f32::from(r.size.height))
            .fold(0.0, f32::max)
    };
    assert!(tallest(&after) > tallest(&before));
    assert_eq!(current(cx, &o), was);
    assert_eq!(painted().0.len(), 1, "the current hit is drawn once");
    pane::close(cx, o);
}

/// A Commentary of one section on John 13:34 (the egui Find tests' `commentary`).
fn commentary() -> obs_model::Resource {
    use obs_model::{
        KeyScheme, Manifest, ParaStyle, ResourceBuilder, ResourceType, SpanKind, UnitId, UnitKind,
    };
    let mut m = Manifest::new(
        "find-commentary",
        "Find Commentary",
        "FC",
        ResourceType::Commentary,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    let unit = UnitId::new("JHN.13.34").unwrap();
    let text = "A new commandment: that ye love one another.";
    b.add_unit(unit.clone(), UnitKind::Section, None, text.into());
    b.add_span(
        &unit,
        0..text.len(),
        SpanKind::Para {
            style: ParaStyle::Prose,
        },
    );
    let v = obs_scripture::Verse::new(Book::John, 13, 34);
    b.add_key(
        obs_model::Key::Passage(obs_scripture::Passage::verse(v)),
        &unit,
        None,
        false,
    );
    b.build().unwrap()
}

fn search_tabs(cx: &mut TestAppContext, o: &Open) -> Vec<TabId> {
    o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .tabs()
            .filter(|t| t.kind == TabKind::Tool(Tool::Search))
            .map(|t| t.id)
            .collect()
    })
}

/// Ports `find_tests.rs::search_all_resources_from_a_commentary_widens_a_narrowed_library_search`.
#[gpui_kit::test]
fn search_all_resources_from_a_commentary_widens_a_narrowed_library_search(
    cx: &mut TestAppContext,
) {
    let o = pane::open(
        cx,
        "find-search-all",
        &[commentary()],
        "find-commentary",
        "John 13:34",
    );
    find(cx, &o, "love one another");
    // A Library-mode Search Tab narrowed earlier to Dictionaries, in a Panel of its own.
    pane::run(
        cx,
        &o,
        "search.run",
        serde_json::json!({
            "text": "grace", "mode": "library", "resources": "dictionary", "split": true,
        }),
    );
    let narrowed = search_tabs(cx, &o);
    assert_eq!(narrowed.len(), 1);
    let types = o.shell.read_with(cx, |s, _| {
        s.session()
            .search_tab(narrowed[0])
            .unwrap()
            .library
            .types
            .clone()
    });
    assert_eq!(types, [obs_model::ResourceType::Dictionary]);
    pane::click_label(cx, &o, "Search all Resources");
    pane::frames(cx, o.handle, 3);
    assert_eq!(search_tabs(cx, &o), narrowed, "the Search Tab is reused");
    o.shell.read_with(cx, |s, _| {
        let st = s.session().search_tab(narrowed[0]).unwrap();
        assert_eq!(st.query, "\"love one another\"");
        assert_eq!(st.mode, obs_engine::SearchMode::Library);
        assert_eq!(
            st.library,
            obs_engine::LibraryScope::default(),
            "every Commentary, Lexicon and Dictionary"
        );
        assert!(st.error.is_none(), "{:?}", st.error);
    });
    let text = o.pane.read_with(cx, |p, _| p.find().unwrap().text.clone());
    assert_eq!(text, "love one another", "the Find bar stays as it was");
    pane::close(cx, o);
}

/// Ports `find_tests.rs::a_hit_starting_inside_a_ligature_is_drawn`: a match starting inside
/// a ligature (the "i" of the "fi" in "first") is drawn over the whole ligature cluster.
#[gpui_kit::test]
fn a_hit_starting_inside_a_ligature_is_drawn(cx: &mut TestAppContext) {
    let verses = [(
        1,
        1,
        "In the beginning was the Word, and the first of his works.".to_string(),
    )];
    let john = support::english_bible("lig-john", "Ligature John", "LIGJ", Book::John, &verses);
    let o = pane::open(cx, "find-ligature", &[john], "lig-john", "John 1:1");
    find(cx, &o, "irst");
    assert_eq!(found_texts(cx, &o), ["irst"]);
    assert_eq!(current(cx, &o), Some(0));
    let (now, _) = painted();
    // "fi" is one cluster: the ligature, then "r", "s", "t".
    let [r] = now[..] else {
        panic!("one rectangle over “irst”: {now:?}");
    };
    assert_eq!(clusters_in(cx, &o, r), 4, "{r:?}");
    pane::close(cx, o);
}

/// Ports `find_tests.rs::the_tab_menu_offers_find_with_its_shortcut`: the Tab's ⋯ menu offers
/// Find… (with its key beside it), and it opens the bar with the keyboard in its field.
#[gpui_kit::test]
fn the_tab_menu_offers_find_with_its_shortcut(cx: &mut TestAppContext) {
    let o = kjv(cx, "find-tab-menu");
    let more = pane::labels(cx, &o)
        .into_iter()
        .find(|l| l.starts_with("More for "))
        .expect("the Tab's More menu");
    pane::click_label(cx, &o, &more);
    assert!(pane::shows(cx, &o, "Find…"), "{:?}", pane::labels(cx, &o));
    pane::click_label(cx, &o, "Find…");
    pane::frames(cx, o.handle, 2);
    assert_eq!(status(cx, &o), Some(FindStatus::Empty));
    // The keyboard is in the field: typing finds.
    pane::type_text(cx, &o, "god");
    pane::settle(cx, &o);
    assert_eq!(found_texts(cx, &o).len(), 5);
    pane::close(cx, o);
}

/// The engine's shortcuts (`tab.find`'s "Ctrl+F" and any the user rebinds) are written in its
/// key names; GPUI names the keys its own way ("+", "enter", "left"). Ctrl is Cmd too on
/// macOS, and Plus is pressed with or without Shift (and as Ctrl+=, #137).
#[test]
fn shortcuts_in_engine_key_names_match_the_keys_gpui_reports() {
    use obs_ui_gpui::workspace::shortcut_matches;
    let key = |s: &'static str| gpui_kit::Keystroke::parse(s).unwrap();
    assert!(shortcut_matches("Ctrl+F", &key("ctrl-f")));
    assert_eq!(
        shortcut_matches("Ctrl+F", &key("cmd-f")),
        cfg!(target_os = "macos")
    );
    assert!(!shortcut_matches("Ctrl+F", &key("f")));
    assert!(!shortcut_matches("Ctrl+F", &key("ctrl-shift-f")));
    assert!(shortcut_matches("Ctrl+Shift+P", &key("ctrl-shift-p")));
    assert!(shortcut_matches("Ctrl+Plus", &key("ctrl-+")));
    assert!(shortcut_matches("Ctrl+Plus", &key("ctrl-shift-+")));
    assert!(shortcut_matches("Ctrl+Plus", &key("ctrl-=")));
    assert!(!shortcut_matches("Ctrl+Plus", &key("ctrl--")));
    assert!(shortcut_matches("Ctrl+Minus", &key("ctrl--")));
    assert!(shortcut_matches("Alt+Left", &key("alt-left")));
    assert!(shortcut_matches("Shift+Enter", &key("shift-enter")));
    assert!(shortcut_matches("Ctrl+Comma", &key("ctrl-,")));
    assert!(shortcut_matches("F3", &key("f3")));
    assert!(!shortcut_matches("not a key", &key("f3")));
}

/// Ctrl in an engine shortcut is egui's `command`: Cmd on macOS, Ctrl elsewhere. GPUI's
/// `platform` modifier is Cmd on macOS but the Super (Windows) key on Linux and Windows,
/// so Super+F does not open Find there.
#[test]
fn ctrl_in_a_shortcut_is_cmd_only_on_macos() {
    use obs_ui_gpui::workspace::shortcut_matches_on;
    let key = |s: &'static str| gpui_kit::Keystroke::parse(s).unwrap();
    assert!(shortcut_matches_on("Ctrl+F", &key("cmd-f"), true));
    assert!(!shortcut_matches_on("Ctrl+F", &key("cmd-f"), false));
    assert!(shortcut_matches_on("Ctrl+F", &key("ctrl-f"), false));
    assert!(shortcut_matches_on("Ctrl+F", &key("ctrl-f"), true));
    assert!(!shortcut_matches_on(
        "Ctrl+Shift+P",
        &key("cmd-shift-p"),
        false
    ));
}

/// Ctrl+C, Ctrl/Cmd-click and Ctrl+wheel read the command modifier as shortcuts do: Cmd counts
/// only on macOS, so Super+C does not copy and Super+wheel scrolls on Linux and Windows.
#[test]
fn the_command_modifier_is_cmd_only_on_macos() {
    use obs_ui_gpui::workspace::command_held_on;
    let m = |s: &'static str| gpui_kit::Keystroke::parse(s).unwrap().modifiers;
    assert!(command_held_on(&m("cmd-c"), true));
    assert!(!command_held_on(&m("cmd-c"), false));
    assert!(command_held_on(&m("ctrl-c"), false));
    assert!(command_held_on(&m("ctrl-c"), true));
    assert!(!command_held_on(&m("shift-c"), true));
}

/// The egui Find bar closes on Esc in its field, or in the focused Tab while nothing else has
/// the keyboard (`find_bar.rs`, `m.focused().is_none()`): after a click in the text (the pane
/// has the keyboard, no field does) Esc closes the bar and clears its matches; Esc in the
/// header's reference box leaves it open.
#[gpui_kit::test]
fn esc_in_the_focused_tab_closes_the_find_bar_when_no_field_has_the_keyboard(
    cx: &mut TestAppContext,
) {
    let o = kjv(cx, "find-esc-in-tab");
    find(cx, &o, "God");
    assert!(matches!(status(cx, &o), Some(FindStatus::Found { total, .. }) if total > 0));
    // The header's reference box has the keyboard: Esc is its own.
    pane::click_label(cx, &o, "Go to a reference in KJV");
    pane::press(cx, &o, "escape");
    assert!(
        status(cx, &o).is_some(),
        "Esc in another field keeps the bar"
    );
    // A click in the text: the pane has the keyboard.
    let at = pane::word_spot(cx, &o, "Word", 0);
    pane::click(cx, &o, at);
    let pane_focused = cx
        .update_window(o.handle, |_, window, cx| {
            o.pane.read(cx).focus_handle().is_focused(window)
        })
        .unwrap();
    assert!(pane_focused);
    pane::press(cx, &o, "escape");
    assert!(status(cx, &o).is_none(), "Esc in the Tab closes the bar");
    assert!(!pane::shows(cx, &o, obs_ui_gpui::find::FIND_HINT));
    let (now, others) = painted();
    assert!(now.is_empty() && others.is_empty());
    pane::close(cx, o);
}
