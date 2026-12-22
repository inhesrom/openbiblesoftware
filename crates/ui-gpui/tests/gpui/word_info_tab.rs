//! The Word Info Tab (#390), on GPUI's TestPlatform: the egui `word_info_tests.rs` tests of
//! the Tab's parts (the Lemma card, Parts, the header's chip, Copy, the Factbook link and the
//! Lexicon gloss), ported under the same names. Its hover and pin state machine is #381's
//! (`tests/gpui/selection.rs`; egui's `pinning_holds_the_panel_while_hovering_elsewhere` is
//! `pinning_holds_word_info_while_hovering_elsewhere` there). Each test names the egui test it
//! ports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::time::Duration;

use gpui_kit::{AppContext as _, TestAppContext};
use obs_engine::{TabId, TabKind};
use obs_model::{
    Key, KeyScheme, Manifest, MorphemePart, ParaStyle, ResourceBuilder, ResourceType, SpanKind,
    TextAccumulator, UnitId, UnitKind,
};
use obs_scripture::{Book, Verse};
use serde_json::json;
use support::Driver as _;
use support::pane::{self, Open};

/// The egui tests' Hebrew Gen 1:1-2 (`tests.rs`' `hebrew_doc`): one right-to-left paragraph,
/// tagged as TAHOT tags Gen 1:1 (a prefix is its own morpheme).
fn hebrew_bible() -> obs_model::Resource {
    let mut m = Manifest::new("heb-test", "Hebrew test", "HEB", ResourceType::Bible, "hbo");
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "LicenseRef-PD".into();
    m.direction = obs_model::Direction::Rtl;
    let mut b = ResourceBuilder::new(m);
    let genesis = UnitId::book(Book::Genesis);
    let mut t = TextAccumulator::new();
    let v1 = t.push("בְּרֵאשִׁ֖ית בָּרָ֣א (created) אֱלֹהִ֑ים אֵ֥ת הַשָּׁמַ֖יִם");
    t.push(" ");
    let v2 = t.push("וְהָאָ֗רֶץ הָיְתָ֥ה תֹ֙הוּ֙ וָבֹ֔הוּ");
    let end = t.pos();
    let text = t.into_string();
    let part = |strongs: &str, lemma: Option<&str>, morph: &str, gloss: &str| MorphemePart {
        strongs: strongs.parse().unwrap(),
        lemma: lemma.map(String::from),
        morph: Some(morph.into()),
        gloss: Some(gloss.into()),
    };
    let tagged: [(&str, Vec<MorphemePart>); 3] = [
        (
            "בְּרֵאשִׁ֖ית",
            vec![
                part("H9003", None, "HR", "in"),
                part("H7225", Some("רֵאשִׁית"), "HNcfsa", "beginning"),
            ],
        ),
        (
            "בָּרָ֣א",
            vec![part("H1254A", Some("בָּרָא"), "HVqp3ms", "he created")],
        ),
        ("אֱלֹהִ֑ים", vec![part("H430", Some("אֱלֹהִים"), "HNcmpa", "God")]),
    ];
    b.add_unit(genesis.clone(), UnitKind::BibleBook, None, text.clone());
    b.add_span(
        &genesis,
        0..end,
        SpanKind::Para {
            style: ParaStyle::Prose,
        },
    );
    for (w, parts) in tagged {
        let start = text.find(w).unwrap();
        b.add_span(
            &genesis,
            start..start + w.len(),
            SpanKind::TaggedWord { parts },
        );
    }
    b.add_verse(&genesis, v1, Verse::new(Book::Genesis, 1, 1), 1);
    b.add_verse(&genesis, v2, Verse::new(Book::Genesis, 1, 2), 2);
    b.build().unwrap()
}

/// The egui `word_info_tests.rs`' `kjv_strongs_doc`: Tagged words carry only the number (and
/// sometimes an unreadable TH-style code).
fn kjv_strongs() -> obs_model::Resource {
    let mut m = Manifest::new("kjv-test", "KJV test", "KJVT", ResourceType::Bible, "en");
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "LicenseRef-PD".into();
    let mut b = ResourceBuilder::new(m);
    let genesis = UnitId::book(Book::Genesis);
    let mut t = TextAccumulator::new();
    let v1 = t.push("In the beginning God created the heaven and the earth.");
    t.push(" ");
    let v2 = t.push("And the earth was without form, and void.");
    let end = t.pos();
    let text = t.into_string();
    b.add_unit(genesis.clone(), UnitKind::BibleBook, None, text.clone());
    b.add_span(
        &genesis,
        0..end,
        SpanKind::Para {
            style: ParaStyle::Prose,
        },
    );
    for (w, strongs, morph) in [
        ("God", "H430", None),
        ("created", "H1254A", Some("strongMorph:TH8804")),
    ] {
        let start = text.find(w).unwrap();
        b.add_span(
            &genesis,
            start..start + w.len(),
            SpanKind::TaggedWord {
                parts: vec![MorphemePart {
                    strongs: strongs.parse().unwrap(),
                    lemma: None,
                    morph: morph.map(String::from),
                    gloss: None,
                }],
            },
        );
    }
    b.add_verse(&genesis, v1, Verse::new(Book::Genesis, 1, 1), 1);
    b.add_verse(&genesis, v2, Verse::new(Book::Genesis, 1, 2), 2);
    b.build().unwrap()
}

/// The egui `word_info_tests.rs`' `hebrew_lexicon`: entries open with the headword line, then
/// the gloss paragraph; the unit title is the headword, which a KJV word borrows as its Lemma.
fn hebrew_lexicon() -> obs_model::Resource {
    let mut m = Manifest::new(
        "heb-lexicon",
        "Test Hebrew Lexicon",
        "THL",
        ResourceType::Lexicon,
        "en",
    );
    m.key_schemes = vec![KeyScheme::StrongsNumber];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    for (number, headword, text) in [
        ("H430", "אֱלֹהִים", "אֱלֹהִים elohim\nGod, gods."),
        ("H1254A", "בָּרָא", "בָּרָא bara\nto create."),
        ("H7225", "רֵאשִׁית", "רֵאשִׁית reshit\nbeginning, first."),
    ] {
        let id = UnitId::new(number).unwrap();
        let split = text.find('\n').unwrap();
        b.add_unit(
            id.clone(),
            UnitKind::Entry,
            Some(headword.into()),
            text.into(),
        );
        b.add_span(&id, 0..split, SpanKind::Heading { level: 1 });
        b.add_span(
            &id,
            split + 1..text.len(),
            SpanKind::Para {
                style: ParaStyle::Prose,
            },
        );
        b.add_key(
            Key::StrongsNumber(number.parse().unwrap()),
            &id,
            None,
            false,
        );
    }
    b.build().unwrap()
}

/// The egui `word_info_tests.rs`' `kjv_abram_doc`: Gen 12:1 whose `Abram` carries Abram's own
/// number, `H87` (Abraham is `H85`).
fn kjv_abram() -> obs_model::Resource {
    let mut m = Manifest::new("kjv-abram", "KJV Abram", "KJVA", ResourceType::Bible, "en");
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "LicenseRef-PD".into();
    let mut b = ResourceBuilder::new(m);
    let genesis = UnitId::book(Book::Genesis);
    let mut t = TextAccumulator::new();
    let v1 = t.push("Now the LORD had said unto Abram, Get thee out of thy country.");
    let end = t.pos();
    let text = t.into_string();
    b.add_unit(genesis.clone(), UnitKind::BibleBook, None, text.clone());
    b.add_span(
        &genesis,
        0..end,
        SpanKind::Para {
            style: ParaStyle::Prose,
        },
    );
    let start = text.find("Abram").unwrap();
    b.add_span(
        &genesis,
        start..start + "Abram".len(),
        SpanKind::TaggedWord {
            parts: vec![MorphemePart {
                strongs: "H87".parse().unwrap(),
                lemma: None,
                morph: None,
                gloss: None,
            }],
        },
    );
    b.add_verse(&genesis, v1, Verse::new(Book::Genesis, 12, 1), 1);
    b.build().unwrap()
}

/// The egui `word_info_tests.rs`' `cross_reference_lexicon`: its only entry, H1254A, is a
/// cross-reference with no gloss line to cut.
fn cross_reference_lexicon() -> obs_model::Resource {
    let mut m = Manifest::new(
        "xref-lex",
        "Cross-reference Lexicon",
        "XRL",
        ResourceType::Lexicon,
        "en",
    );
    m.key_schemes = vec![KeyScheme::StrongsNumber];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    let id = UnitId::new("H1254A").unwrap();
    let text = "בָּרָא v. II. ברא.";
    b.add_unit(id.clone(), UnitKind::Entry, Some("בָּרָא".into()), text.into());
    b.add_span(
        &id,
        0..text.len(),
        SpanKind::Para {
            style: ParaStyle::Prose,
        },
    );
    b.add_key(
        Key::StrongsNumber("H1254A".parse().unwrap()),
        &id,
        None,
        false,
    );
    b.build().unwrap()
}

/// A Resource imported from the SWORD test modules (`crates/formats/tests/assets/sword`).
fn sword_resource(module: &str) -> obs_model::Resource {
    let source = obs_formats::SwordSource::open(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../formats/tests/assets/sword"),
    )
    .unwrap();
    let (resource, _) =
        obs_formats::import_sword(&source, module, &obs_formats::SwordOptions::default()).unwrap();
    resource
}

/// The Shell with only `resources` in its Library (in that Preferred order), `bible` at
/// `reference` in its reading pane, and the Word Info Tab in a Panel beside it (the egui
/// harness's Word Info Panel).
fn open_beside(
    cx: &mut TestAppContext,
    name: &str,
    resources: &[obs_model::Resource],
    bible: &str,
    reference: &str,
) -> (Open, TabId) {
    let (mut session, lab) = support::session(name);
    support::only(&mut session, &lab, resources);
    session.appearance.reduce_motion = true;
    let o = pane::open_session(cx, session, lab, bible, reference);
    let info = o.shell.update(cx, |s, cx| {
        let tab = s.run("tool.word_info", &json!({ "split": true })).unwrap()["tab"]
            .as_u64()
            .unwrap();
        cx.notify();
        TabId(tab)
    });
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
    pane::settle(cx, &o);
    (o, info)
}

/// The egui `hebrew_harness`: the Hebrew Bible beside Word Info, with `extra` Lexicons.
fn hebrew(cx: &mut TestAppContext, name: &str, extra: &[obs_model::Resource]) -> (Open, TabId) {
    let mut resources = vec![hebrew_bible()];
    resources.extend(extra.iter().cloned());
    open_beside(cx, name, &resources, "heb-test", "Gen 1:1")
}

/// Rest the pointer on `word` past Word Info's dwell, and let the Tab draw what it shows.
fn rest_on(cx: &mut TestAppContext, o: &Open, word: &str) {
    let at = pane::word_spot(cx, o, word, 0);
    pane::pointer_move(cx, o, at);
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
    settle_snippets(cx, o);
}

/// Frames until Word Info's Resource text is laid out.
fn settle_snippets(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..200 {
        pane::frames(cx, o.handle, 1);
        std::thread::sleep(Duration::from_millis(2));
    }
    cx.run_until_parked();
    pane::frames(cx, o.handle, 1);
}

/// Every text the last frame showed in view.
fn texts(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        gpui_base::test_support::texts(window)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| t.text().to_string())
            .collect()
    })
    .unwrap()
}

fn shows_text(cx: &mut TestAppContext, o: &Open, t: &str) -> bool {
    texts(cx, o).iter().any(|s| s == t)
}

fn shows_containing(cx: &mut TestAppContext, o: &Open, t: &str) -> bool {
    texts(cx, o).iter().any(|s| s.contains(t))
}

fn shown(cx: &mut TestAppContext, o: &Open) -> obs_engine::ShownWord {
    o.shell
        .read_with(cx, |s, _| s.session().word_info.shown.clone())
        .expect("shown after the dwell")
}

fn pinned(cx: &mut TestAppContext, o: &Open) -> bool {
    o.shell.read_with(cx, |s, _| s.session().word_info.pinned)
}

/// Ports `word_info_tests.rs::hovering_tahot_bara_shows_strongs_morphology_and_a_gloss`:
/// hovering Gen 1:1 בָּרָא shows H1254A, Qal perfect 3ms and a gloss, and the Tab draws them.
#[gpui_kit::test]
fn hovering_tahot_bara_shows_strongs_morphology_and_a_gloss(cx: &mut TestAppContext) {
    let (o, _) = hebrew(cx, "wi-bara", &[hebrew_lexicon()]);
    rest_on(cx, &o, "בָּרָ֣א");
    let shown = shown(cx, &o);
    assert_eq!(shown.main.strongs.to_string(), "H1254A");
    assert_eq!(
        shown.main.morphology.as_deref(),
        Some("Qal perfect, 3rd masc. sing.")
    );
    assert_eq!(shown.main.morph_code.as_deref(), Some("HVqp3ms"));
    assert_eq!(shown.gloss.as_deref(), Some("he created"));
    assert_eq!(shown.reference, "Genesis 1:1 (HEB)");
    // The first Lexicon in Preferred order supplies the card's gloss.
    let lexicon = shown.main.lexicon.as_ref().unwrap();
    assert_eq!(lexicon.abbreviation, "THL");
    assert_eq!(lexicon.text.as_deref(), Some("to create."));
    // The Tab paints the number, the Morphology, the glosses and the reference.
    for t in [
        "H1254A",
        "Qal perfect, 3rd masc. sing.",
        "Genesis 1:1 (HEB)",
    ] {
        assert!(shows_text(cx, &o, t), "{t:?} missing: {:?}", texts(cx, &o));
    }
    assert!(
        shows_containing(cx, &o, "he created"),
        "{:?}",
        texts(cx, &o)
    );
    assert!(
        shows_containing(cx, &o, "to create."),
        "{:?}",
        texts(cx, &o)
    );
    // A screen reader reads them too: each line is a Label (#390 review B1).
    let labels = pane::labels(cx, &o);
    for t in ["H1254A", "Qal perfect, 3rd masc. sing."] {
        assert!(labels.iter().any(|l| l == t), "no {t:?} Label: {labels:?}");
    }
    assert!(
        labels.iter().any(|l| l.contains("to create.")),
        "no Lexicon gloss Label: {labels:?}"
    );
    // The word and its Lemma are Resource text, through our pipeline.
    let snippets = obs_ui_gpui::reading::observed::snippets();
    assert!(snippets.iter().any(|t| t == "בָּרָא"), "{snippets:?}");
    pane::close(cx, o);
}

/// Ports `word_info_tests.rs::a_prefixed_hebrew_word_lists_its_prefix_under_parts`: the
/// prefix is listed under Parts, the stem is the main card, and the gloss joins both.
#[gpui_kit::test]
fn a_prefixed_hebrew_word_lists_its_prefix_under_parts(cx: &mut TestAppContext) {
    let (o, _) = hebrew(cx, "wi-parts", &[]);
    rest_on(cx, &o, "בְּרֵאשִׁ֖ית");
    let shown = shown(cx, &o);
    assert_eq!(shown.main.strongs.to_string(), "H7225");
    assert_eq!(shown.gloss.as_deref(), Some("in beginning"));
    assert_eq!(shown.parts.len(), 1);
    assert_eq!(shown.parts[0].card.strongs.to_string(), "H9003");
    for t in ["PARTS", "prefix", "H9003"] {
        assert!(shows_text(cx, &o, t), "{t:?} missing: {:?}", texts(cx, &o));
    }
    pane::close(cx, o);
}

/// Ports `word_info_tests.rs::a_kjv_strongs_word_shows_the_english_word_and_the_lemma_card`:
/// the English word, then the Lemma card (the Lemma borrowed from the Lexicon's headword; the
/// unreadable TH code only in a tooltip).
#[gpui_kit::test]
fn a_kjv_strongs_word_shows_the_english_word_and_the_lemma_card(cx: &mut TestAppContext) {
    let (o, _) = open_beside(
        cx,
        "wi-kjv",
        &[kjv_strongs(), hebrew_lexicon()],
        "kjv-test",
        "Gen 1:1",
    );
    rest_on(cx, &o, "created");
    let shown = shown(cx, &o);
    assert_eq!(shown.written, "created");
    assert_eq!(
        shown.transliteration, None,
        "an English word is not transliterated"
    );
    assert_eq!(shown.main.strongs.to_string(), "H1254A");
    assert_eq!(
        shown.main.lemma.as_deref(),
        Some("בָּרָא"),
        "the Lexicon's headword"
    );
    assert_eq!(shown.main.morphology, None, "a TH code is not read");
    assert_eq!(shown.main.morph_code.as_deref(), Some("strongMorph:TH8804"));
    assert_eq!(
        shown.main.lexicon.as_ref().unwrap().text.as_deref(),
        Some("to create.")
    );
    assert_eq!(shown.reference, "Genesis 1:1 (KJVT)");
    for t in ["H1254A", "Genesis 1:1 (KJVT)", "Morphology not read"] {
        assert!(shows_text(cx, &o, t), "{t:?} missing: {:?}", texts(cx, &o));
    }
    assert!(
        shows_containing(cx, &o, "to create."),
        "{:?}",
        texts(cx, &o)
    );
    pane::close(cx, o);
}

/// Ports `word_info_tests.rs::word_info_on_abram_offers_abrahams_factbook_from_a_cold_start`
/// (#149): Word Info on Abram (`H87`) offers Abraham's Factbook with nothing else running,
/// and the link opens his Factbook.
#[gpui_kit::test]
fn word_info_on_abram_offers_abrahams_factbook_from_a_cold_start(cx: &mut TestAppContext) {
    let (o, _) = open_beside(
        cx,
        "wi-abram",
        &[kjv_abram(), obs_engine::testing::tipnr()],
        "kjv-abram",
        "Gen 12:1",
    );
    rest_on(cx, &o, "Abram");
    assert_eq!(shown(cx, &o).main.strongs.to_string(), "H87");
    let idle = o.shell.read_with(cx, |s, _| {
        !s.session().guides.is_busy() && !s.session().word_study.is_busy()
    });
    assert!(idle);
    for _ in 0..20 {
        if pane::shows(cx, &o, "Factbook: Abraham") {
            break;
        }
        o.shell.read_with(cx, |s, _| s.session().jobs().pump(16));
        pane::frames(cx, o.handle, 1);
    }
    assert!(
        pane::shows(cx, &o, "Factbook: Abraham"),
        "no Factbook link: {:?}",
        pane::labels(cx, &o)
    );
    pane::click_label(cx, &o, "Factbook: Abraham");
    let (kind, key) = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        let t = ws.tab(ws.focused().unwrap()).unwrap();
        (t.kind.clone(), t.entry_history.current())
    });
    assert_eq!(kind, TabKind::Guide(obs_engine::Guide::Factbook));
    assert_eq!(key, Some(Key::Headword("Abraham@Gen.11.26-1Pe".into())));
    pane::close(cx, o);
}

/// Ports `word_info_tests.rs::the_header_chip_unpins_and_copy_writes_the_cards`: the header's
/// Pinned chip unpins, Copy puts the word's cards on the clipboard, and Word Study of this word
/// and Search this word are there and enabled.
#[gpui_kit::test]
fn the_header_chip_unpins_and_copy_writes_the_cards(cx: &mut TestAppContext) {
    let (o, _) = hebrew(cx, "wi-chip", &[]);
    let bara = pane::word_spot(cx, &o, "בָּרָ֣א", 0);
    pane::click(cx, &o, bara);
    assert!(pinned(cx, &o));
    pane::click_label(cx, &o, "Pinned");
    assert!(!pinned(cx, &o));
    assert!(
        pane::shows(cx, &o, "Follows hover"),
        "{:?}",
        pane::labels(cx, &o)
    );
    // Copy: the command returns the card text.
    let out = o
        .shell
        .update(cx, |s, _| s.run("word_info.copy", &json!({})))
        .unwrap();
    let text = out["text"].as_str().unwrap();
    assert!(text.contains("H1254A"), "{text}");
    assert!(text.contains("Genesis 1:1 (HEB)"), "{text}");
    // The Tab's Copy button puts it on the clipboard.
    pane::click_label(cx, &o, "Copy");
    let copied = pane::clipboard(cx).expect("copied");
    assert!(copied.contains("H1254A"), "{copied}");
    // Word Study of this word opens the shown word (#55); Search this word works (#59).
    let enabled = o.shell.read_with(cx, |s, _| {
        (
            s.session().is_enabled("word_info.word_study"),
            s.session().is_enabled("word_info.search"),
        )
    });
    assert_eq!(enabled, (true, true));
    assert!(pane::shows(cx, &o, "Word Study of this word"));
    assert!(pane::shows(cx, &o, "Search this word"));
    pane::close(cx, o);
}

/// Ports `word_info_tests.rs::hovering_a_word_in_an_imported_sword_greek_nt_shows_lemma_morphology_and_gloss`
/// (#133): a word in an imported SWORD Greek NT shows its Lemma, plain-English Morphology and
/// the Lexicon's Gloss.
#[gpui_kit::test]
fn hovering_a_word_in_an_imported_sword_greek_nt_shows_lemma_morphology_and_gloss(
    cx: &mut TestAppContext,
) {
    let gnt = sword_resource("ObsGreekNt");
    let id = gnt.manifest.resource_id.clone();
    let (o, _) = open_beside(
        cx,
        "wi-sword",
        &[gnt, sword_resource("ObsGreek")],
        &id,
        "John 3:16",
    );
    rest_on(cx, &o, "ἠγάπησεν");
    let shown = shown(cx, &o);
    assert_eq!(shown.main.strongs.to_string(), "G25");
    assert!(shown.parts.is_empty(), "G5656 is not a word: {shown:?}");
    assert_eq!(
        shown.main.morphology.as_deref(),
        Some("aorist active indicative, 3rd sing.")
    );
    assert_eq!(shown.main.morph_code.as_deref(), Some("V-AAI-3S"));
    assert!(shown.main.lemma.is_some(), "{shown:?}");
    let gloss = shown.main.lexicon.as_ref().expect("a Lexicon gloss");
    assert!(
        gloss.text.as_deref().is_some_and(|t| t.contains("to love")),
        "{gloss:?}"
    );
    assert_eq!(shown.reference, "John 3:16 (OBS-GNT)");
    assert!(shown.transliteration.is_some());
    for t in [
        "G25",
        "aorist active indicative, 3rd sing.",
        "John 3:16 (OBS-GNT)",
    ] {
        assert!(shows_text(cx, &o, t), "{t:?} missing: {:?}", texts(cx, &o));
    }
    assert!(shows_containing(cx, &o, "to love"), "{:?}", texts(cx, &o));
    pane::close(cx, o);
}

/// Ports `word_info_tests.rs::a_greek_star_lexicon_does_not_hide_the_hebrew_gloss` (#294): a
/// Greek ★ Lexicon has no H-numbers; Word Info reads every Lexicon in Preferred order.
#[gpui_kit::test]
fn a_greek_star_lexicon_does_not_hide_the_hebrew_gloss(cx: &mut TestAppContext) {
    let greek = sword_resource("ObsGreek");
    let greek_id = greek.manifest.resource_id.clone();
    let (o, _) = hebrew(cx, "wi-star", &[greek, hebrew_lexicon()]);
    let star = o.shell.read_with(cx, |s, _| {
        let library = &s.session().library;
        library
            .preferred(ResourceType::Lexicon)
            .map(|e| e.manifest.resource_id.clone())
    });
    assert_eq!(
        star.as_deref(),
        Some(greek_id.as_str()),
        "a Greek ★ Lexicon"
    );
    rest_on(cx, &o, "בְּרֵאשִׁ֖ית");
    let shown = shown(cx, &o);
    assert_eq!(shown.main.strongs.to_string(), "H7225");
    let gloss = shown
        .main
        .lexicon
        .clone()
        .expect("the Hebrew Lexicon's gloss");
    assert_eq!(
        (gloss.abbreviation.as_str(), gloss.text.as_deref()),
        ("THL", Some("beginning, first."))
    );
    // The Word Study header reads the same gloss.
    let header = o.shell.read_with(cx, |s, _| {
        obs_engine::word_study::header(
            &s.session().library,
            &obs_engine::word_study::RenderingIndexes::default(),
            shown.main.strongs,
        )
    });
    assert_eq!(header.gloss.as_ref(), Some(&gloss));
    assert!(
        shows_containing(cx, &o, "beginning, first."),
        "{:?}",
        texts(cx, &o)
    );
    pane::close(cx, o);
}

/// Ports `word_info_tests.rs::an_entry_without_a_gloss_names_its_lexicon_and_opens_it`
/// (#294): an entry with no gloss line to cut names its Lexicon with Open in …, which opens
/// the Lexicon at the entry.
#[gpui_kit::test]
fn an_entry_without_a_gloss_names_its_lexicon_and_opens_it(cx: &mut TestAppContext) {
    let (o, _) = hebrew(cx, "wi-xref", &[cross_reference_lexicon()]);
    rest_on(cx, &o, "בָּרָ֣א");
    let shown = shown(cx, &o);
    let gloss = shown
        .main
        .lexicon
        .as_ref()
        .expect("the entry, without a gloss");
    assert_eq!(
        (gloss.abbreviation.as_str(), gloss.text.as_deref()),
        ("XRL", None)
    );
    assert!(
        shows_text(cx, &o, "XRL: no short gloss"),
        "{:?}",
        texts(cx, &o)
    );
    pane::click_label(cx, &o, "Open in XRL");
    let key = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        ws.tabs()
            .find(|t| t.kind == TabKind::Resource("xref-lex".into()))
            .and_then(|t| t.entry_history.current())
    });
    assert_eq!(key, Some(Key::StrongsNumber("H1254A".parse().unwrap())));
    pane::close(cx, o);
}

/// Ports `word_info_tests.rs::open_in_opens_the_named_lexicon_after_the_preferred_order_changes`
/// (#294 review): a pinned card keeps the Lexicon it names when the Preferred order changes,
/// and Open in … opens that Lexicon, not the one now first.
#[gpui_kit::test]
fn open_in_opens_the_named_lexicon_after_the_preferred_order_changes(cx: &mut TestAppContext) {
    let (o, _) = hebrew(cx, "wi-order", &[cross_reference_lexicon()]);
    let card = |cx: &mut TestAppContext| {
        let l = shown(cx, &o).main.lexicon.expect("a Lexicon");
        (l.abbreviation, l.text)
    };
    let bara = pane::word_spot(cx, &o, "בָּרָ֣א", 0);
    pane::click(cx, &o, bara);
    pane::frames(cx, o.handle, 3);
    assert!(pinned(cx, &o));
    assert_eq!(card(cx), ("XRL".into(), None));
    // A Lexicon with the number is added and moved first; the pinned card is unchanged.
    o.shell.update(cx, |s, _| {
        support::add_resource(s.session_mut(), &o.lab, &hebrew_lexicon());
        assert!(
            s.run("library.move", &json!({ "id": "heb-lexicon", "to": 0 }))
                .is_some()
        );
    });
    pane::frames(cx, o.handle, 3);
    let star = o.shell.read_with(cx, |s, _| {
        (s.session().library)
            .preferred(ResourceType::Lexicon)
            .map(|e| e.manifest.resource_id.clone())
    });
    assert_eq!(star.as_deref(), Some("heb-lexicon"));
    assert_eq!(card(cx), ("XRL".into(), None));
    pane::click_label(cx, &o, "Open in XRL");
    let (opened, preferred_opened) = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        let xrl = ws
            .tabs()
            .find(|t| t.kind == TabKind::Resource("xref-lex".into()))
            .and_then(|t| t.entry_history.current());
        let heb = ws
            .tabs()
            .any(|t| t.kind == TabKind::Resource("heb-lexicon".into()));
        (xrl, heb)
    });
    assert_eq!(opened, Some(Key::StrongsNumber("H1254A".parse().unwrap())));
    assert!(!preferred_opened, "the preferred Lexicon did not open");
    pane::close(cx, o);
}

/// The Tab with no word yet says what to do (the egui `word_info_body`'s hint), and its header
/// says it follows hover; the keyboard reaches Word Info's buttons (#390).
#[gpui_kit::test]
fn the_word_info_tab_says_what_to_do_and_its_buttons_take_the_keyboard(cx: &mut TestAppContext) {
    let (o, _) = hebrew(cx, "wi-empty", &[hebrew_lexicon()]);
    assert!(
        pane::shows(cx, &o, obs_ui_gpui::word_info_tab::EMPTY_HINT),
        "{:?}",
        pane::labels(cx, &o)
    );
    assert!(pane::shows(cx, &o, "Follows hover"));
    rest_on(cx, &o, "בָּרָ֣א");
    // Enter on Word Study of this word opens the Word Study.
    let focused = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            for _ in 0..80 {
                let on = window.elements().into_iter().any(|e| {
                    e.label() == Some("Word Study of this word") && e.focused() == Some(true)
                });
                if on {
                    return true;
                }
                window.press("tab", cx);
            }
            false
        })
        .unwrap();
    assert!(focused, "Tab reaches Word Study of this word");
    pane::press(cx, &o, "enter");
    let kind = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        ws.tab(ws.focused().unwrap()).unwrap().kind.clone()
    });
    assert_eq!(kind, TabKind::Guide(obs_engine::Guide::WordStudy));
    pane::close(cx, o);
}

/// #390 on the floating windows (#388): Word Info floated into a window of its own draws the
/// word rested on in the main window's Bible there, its lines Labels in that window, and its
/// Copy button works from that window.
#[gpui_kit::test]
fn a_floated_word_info_tab_shows_the_word_in_its_window(cx: &mut TestAppContext) {
    let (o, info) = hebrew(cx, "wi-floated", &[hebrew_lexicon()]);
    pane::run(cx, &o, "tab.float", json!({ "tab": info.0 }));
    pane::frames(cx, o.handle, 2);
    let f = o.shell.read_with(cx, |s, _| {
        let w = s.floating_windows()[0];
        s.floating_window(w).expect("its window is open")
    });
    let frame = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.update_window(f, |_, window, cx| window.frame(cx))
            .unwrap();
    };
    rest_on(cx, &o, "בָּרָ֣א");
    assert_eq!(shown(cx, &o).main.strongs.to_string(), "H1254A");
    for _ in 0..200 {
        frame(cx);
        std::thread::sleep(Duration::from_millis(2));
    }
    frame(cx);
    let (texts, labels) = cx
        .update_window(f, |_, window, _| {
            let texts: Vec<String> = gpui_base::test_support::texts(window)
                .into_iter()
                .filter(|t| t.visible())
                .map(|t| t.text().to_string())
                .collect();
            let labels: Vec<String> = (window.elements().iter())
                .filter_map(|e| e.label().map(str::to_string))
                .collect();
            (texts, labels)
        })
        .unwrap();
    for t in [
        "H1254A",
        "Qal perfect, 3rd masc. sing.",
        "Genesis 1:1 (HEB)",
    ] {
        assert!(texts.iter().any(|s| s == t), "{t:?} missing: {texts:?}");
        assert!(labels.iter().any(|l| l == t), "no {t:?} Label: {labels:?}");
    }
    cx.update_window(f, |_, window, cx| window.click_label("Copy", cx))
        .unwrap();
    frame(cx);
    let copied = pane::clipboard(cx).expect("copied");
    assert!(copied.contains("H1254A"), "{copied}");
    let _ = cx.update_window(f, |_, window, _| window.remove_window());
    pane::close(cx, o);
}

/// #507 review: Word Info's page has egui's scroll bar (its `ScrollArea`): בָּרָא's cards in a
/// window too short for them.
#[gpui_kit::test]
fn the_word_info_page_has_eguis_scroll_bar(cx: &mut TestAppContext) {
    let (o, info) = hebrew(cx, "wi-scroll-bar", &[hebrew_lexicon()]);
    rest_on(cx, &o, "בָּרָ֣א");
    assert!(shows_text(cx, &o, "H1254A"), "{:?}", texts(cx, &o));
    gpui_kit::VisualTestContext::from_window(o.handle, cx).simulate_resize(gpui_kit::size(
        gpui_kit::px(obs_ui_gpui::tokens::WINDOW_WIDTH),
        gpui_kit::px(300.0),
    ));
    settle_snippets(cx, &o);
    support::scroll_bar::behaves_as_eguis(cx, o.handle, &format!("\"word-info-bar\", {}", info.0));
    pane::close(cx, o);
}

/// New (#137: egui's `zoom_factor` draws the whole window's points larger, Word Info's word and
/// Lemma with them; `text_size_tests::interface_size_scales_the_chrome_survives_a_restart_and_text_keys_never_change_it`
/// checks the zoom): at Larger the word and its Lemma are laid out at the Text size times the
/// zoom.
#[gpui_kit::test]
fn the_interface_size_scales_word_infos_resource_text(cx: &mut TestAppContext) {
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let (o, _) = hebrew(cx, "wi-interface-size", &[hebrew_lexicon()]);
    rest_on(cx, &o, "בָּרָ֣א");
    let written = |cx: &mut TestAppContext| {
        settle_snippets(cx, &o);
        let word = support::snippet_height("בָּרָ֣א").expect("the word drawn");
        let lemma = support::snippet_height("בָּרָא").expect("the Lemma drawn");
        (word, lemma)
    };
    let (word, lemma) = written(cx);
    pane::run(cx, &o, "view.interface_size", json!({ "value": "larger" }));
    let (word_larger, lemma_larger) = written(cx);
    assert_eq!(shown(cx, &o).main.strongs.to_string(), "H1254A");
    support::near_scaled(word_larger, word * zoom, "the word");
    support::near_scaled(lemma_larger, lemma * zoom, "the Lemma");
    pane::close(cx, o);
}
