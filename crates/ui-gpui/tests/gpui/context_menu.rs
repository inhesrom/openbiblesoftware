//! The right-click menu of the GPUI reading pane (#381): what it lists for a click on a word,
//! a Verse and a Tagged word, and its commands, run through the engine. Each test names the
//! egui test it ports (`crates/ui-egui/src/context_menu_tests.rs`, and
//! `crates/ui-egui/src/copy_export_tests.rs` for copying from a pane).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AppContext as _, Modifiers, TestAppContext, point, px};
use obs_engine::{Guide, TabId, TabKind, Tool};
use obs_model::Key;
use obs_scripture::{Book, Verse};
use obs_ui_gpui::context_menu::Target;
use support::pane::{self, Open};

/// The egui context-menu tests' library: KJV John with Strong's, TAGNT John 3:16 and the
/// Greek Lexicon.
fn open_at_john_3_16(cx: &mut TestAppContext, name: &str, id: &str) -> Open {
    pane::open(
        cx,
        name,
        &[
            obs_engine::testing::kjv_john(),
            obs_engine::testing::tagnt_john_3_16(),
            obs_engine::testing::greek_lexicon(),
        ],
        id,
        "John 3:16",
    )
}

fn menu_open(cx: &mut TestAppContext, o: &Open) -> bool {
    o.shell.read_with(cx, |s, _| s.context_menu().is_some())
}

fn focused_kind(cx: &mut TestAppContext, o: &Open) -> TabKind {
    o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        ws.tab(ws.focused().unwrap()).unwrap().kind.clone()
    })
}

fn focused_key(cx: &mut TestAppContext, o: &Open) -> Option<Key> {
    o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        ws.tab(ws.focused().unwrap())
            .unwrap()
            .entry_history
            .current()
    })
}

fn search_query(cx: &mut TestAppContext, o: &Open) -> (String, Option<Vec<String>>) {
    o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        let search = ws
            .tabs()
            .find(|t| t.kind == TabKind::Tool(Tool::Search))
            .map(|t| t.id)
            .expect("a Search Tab");
        let st = s.session().search_tab(search).unwrap();
        (st.query.clone(), st.bibles.clone())
    })
}

/// Rest the pointer on a menu row (hovering a target chooses it).
fn hover(cx: &mut TestAppContext, o: &Open, label: &str) {
    let at = cx
        .update_window(o.handle, |_, window, cx| {
            use support::Driver;
            window.frame(cx);
            window.find_by_label(label).bounds().center()
        })
        .unwrap();
    pane::pointer_move(cx, o, at);
    pane::frames(cx, o.handle, 1);
}

/// Back to the Bible's Tab, as the user clicking it.
fn refocus(cx: &mut TestAppContext, o: &Open) {
    o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.focus(o.tab);
        cx.notify();
    });
    pane::frames(cx, o.handle, 2);
}

/// Ports `context_menu_tests.rs::right_click_loved_in_john_3_16_kjv_opens_word_study_on_g25_in_one_click`.
#[gpui_kit::test]
fn right_click_loved_in_john_3_16_kjv_opens_word_study_on_g25_in_one_click(
    cx: &mut TestAppContext,
) {
    let o = open_at_john_3_16(cx, "menu-loved", "kjv");
    let loved = pane::word_spot(cx, &o, "loved", 0);
    pane::right_click(cx, &o, loved);
    assert!(menu_open(cx, &o));
    // The left column: the selection, the Verse, the Lemma (from the Lexicon: KJV+Strong's
    // tags only numbers) and the Strong's number; no Morphology.
    for t in [
        "Selection: “loved”",
        "Verse: John 3:16",
        "Lemma: ἀγαπάω",
        "Strong's number: G25",
    ] {
        assert!(pane::shows(cx, &o, t), "no {t}: {:?}", pane::labels(cx, &o));
    }
    let labels = pane::labels(cx, &o);
    assert!(
        !labels.iter().any(|l| l.starts_with("Morphology")),
        "{labels:?}"
    );
    // The word is chosen: Word Study is one click away.
    pane::click_label(cx, &o, "Word Study");
    assert!(!menu_open(cx, &o));
    assert_eq!(focused_kind(cx, &o), TabKind::Guide(Guide::WordStudy));
    assert_eq!(
        focused_key(cx, &o),
        Some(Key::StrongsNumber("G25".parse().unwrap()))
    );

    // Strong's: Search Bible for G25 searches this Bible. The Word Study Panel narrowed the
    // pane, so the word is found again.
    refocus(cx, &o);
    let loved = pane::word_spot(cx, &o, "loved", 0);
    pane::right_click(cx, &o, loved);
    hover(cx, &o, "Strong's number: G25");
    pane::click_label(cx, &o, "Search Bible for G25");
    let (query, bibles) = search_query(cx, &o);
    assert_eq!(query, "strong:G25");
    assert_eq!(bibles.as_deref(), Some(&["kjv".to_string()][..]));

    // Open in preferred Lexicon: the Lexicon at G25.
    refocus(cx, &o);
    let loved = pane::word_spot(cx, &o, "loved", 0);
    pane::right_click(cx, &o, loved);
    pane::click_label(cx, &o, "Open in preferred Lexicon");
    assert_eq!(focused_kind(cx, &o), TabKind::Resource("lexicon".into()));
    assert_eq!(
        focused_key(cx, &o),
        Some(Key::StrongsNumber("G25".parse().unwrap()))
    );
    pane::close(cx, o);
}

/// Ports `context_menu_tests.rs::right_click_in_a_greek_nt_lists_lemma_strongs_and_morphology`.
#[gpui_kit::test]
fn right_click_in_a_greek_nt_lists_lemma_strongs_and_morphology(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-tagnt", "tagnt");
    let word = pane::word_spot(cx, &o, "ἠγάπησεν", 0);
    pane::right_click(cx, &o, word);
    let morphology = obs_engine::word_info::ShownWord::new(
        "ἠγάπησεν",
        false,
        String::new(),
        &[obs_model::MorphemePart {
            strongs: "G25".parse().unwrap(),
            lemma: Some("ἀγαπάω".into()),
            morph: Some("V-AAI-3S".into()),
            gloss: None,
        }],
        |_| None,
    )
    .unwrap()
    .main
    .morphology
    .unwrap();
    for t in [
        "Lemma: ἀγαπάω".to_string(),
        "Strong's number: G25".to_string(),
        format!("Morphology: {morphology}"),
    ] {
        assert!(
            pane::shows(cx, &o, &t),
            "no {t}: {:?}",
            pane::labels(cx, &o)
        );
    }
    // Lemma: the right column searches by Lemma.
    hover(cx, &o, "Lemma: ἀγαπάω");
    pane::click_label(cx, &o, "Search Bible for ἀγαπάω");
    let (query, bibles) = search_query(cx, &o);
    assert_eq!(query, "lemma:ἀγαπάω");
    assert_eq!(bibles.as_deref(), Some(&["tagnt".to_string()][..]));

    // Morphology: Pin in Word Info pins the word there.
    refocus(cx, &o);
    let word = pane::word_spot(cx, &o, "ἠγάπησεν", 0);
    pane::right_click(cx, &o, word);
    hover(cx, &o, &format!("Morphology: {morphology}"));
    assert!(pane::shows(cx, &o, "Copy"), "{:?}", pane::labels(cx, &o));
    pane::click_label(cx, &o, "Pin in Word Info");
    let (pinned, written) = o.shell.read_with(cx, |s, _| {
        let info = &s.session().word_info;
        (info.pinned, info.shown.as_ref().unwrap().written.clone())
    });
    assert!(pinned);
    assert_eq!(written, "ἠγάπησεν");
    assert_eq!(focused_kind(cx, &o), TabKind::Tool(Tool::WordInfo));
    pane::close(cx, o);
}

/// Ports `context_menu_tests.rs::the_verse_target_opens_passage_keyed_tools_at_the_verse`.
#[gpui_kit::test]
fn the_verse_target_opens_passage_keyed_tools_at_the_verse(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-verse", "kjv");
    let mut loved = pane::word_spot(cx, &o, "loved", 0);
    for (action, kind) in [
        ("Passage Guide", TabKind::Guide(Guide::PassageGuide)),
        ("Exegetical Guide", TabKind::Guide(Guide::ExegeticalGuide)),
        ("Cross-references", TabKind::Tool(Tool::CrossReferences)),
        ("Text Comparison", TabKind::Tool(Tool::TextComparison)),
    ] {
        pane::right_click(cx, &o, loved);
        hover(cx, &o, "Verse: John 3:16");
        assert!(pane::shows(cx, &o, "Copy with reference"));
        pane::click_label(cx, &o, action);
        assert_eq!(focused_kind(cx, &o), kind, "{action}");
        let at = o.shell.read_with(cx, |s, _| {
            let ws = &s.session().workspace;
            ws.tab(ws.focused().unwrap()).unwrap().history.current()
        });
        assert_eq!(at, Some(Verse::new(Book::John, 3, 16)), "{action}");
        refocus(cx, &o);
        loved = pane::word_spot(cx, &o, "loved", 0);
    }
    pane::close(cx, o);
}

/// Ports `context_menu_tests.rs::the_verse_target_copies_with_reference_and_adds_a_note_on_the_verse`
/// (the Note half with the popup Note editor, #395); also the selection's Copy.
#[gpui_kit::test]
fn the_verse_target_copies_with_reference_and_adds_a_note_on_the_verse(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-copy", "kjv");
    let loved = pane::word_spot(cx, &o, "loved", 0);
    pane::right_click(cx, &o, loved);
    hover(cx, &o, "Verse: John 3:16");
    pane::click_label(cx, &o, "Copy with reference");
    let copied = pane::clipboard(cx).unwrap_or_default();
    assert!(
        copied.starts_with("For God so loved the world")
            && copied.ends_with("everlasting life.\nJohn 3:16 (KJV)"),
        "{copied:?}"
    );
    // The selection's Copy: the word with its reference.
    pane::right_click(cx, &o, loved);
    hover(cx, &o, "Selection: “loved”");
    pane::click_label(cx, &o, "Copy");
    assert_eq!(pane::clipboard(cx).unwrap(), "loved\nJohn 3:16 (KJV)");
    // Add Note on verse: the popup Note editor, on the Verse.
    pane::right_click(cx, &o, loved);
    hover(cx, &o, "Verse: John 3:16");
    pane::click_label(cx, &o, "Add Note on verse");
    assert!(o.shell.read_with(cx, |s, _| s.popup_note().is_some()));
    pane::type_text(cx, &o, "God's love for the world");
    pane::press(cx, &o, "secondary-enter");
    assert!(o.shell.read_with(cx, |s, _| s.popup_note().is_none()));
    let notes = o
        .shell
        .read_with(cx, |s, _| s.session().annotations(None).unwrap());
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].body(), "God's love for the world");
    let Some(obs_engine::Anchor::Passage { passage, .. }) = notes[0].anchor else {
        panic!("{:?}", notes[0].anchor);
    };
    assert_eq!(
        passage,
        obs_scripture::Passage::verse(obs_scripture::Verse::new(obs_scripture::Book::John, 3, 16))
    );
    pane::close(cx, o);
}

/// Ports `context_menu_tests.rs::a_right_click_with_nothing_to_act_on_never_shows_the_last_menu`
/// for a reading pane: a right-click on blank space below the text never shows the last
/// menu's selection; as in the egui pane it acts on the text nearest the pointer, the last
/// Verse.
#[gpui_kit::test]
fn a_right_click_below_the_text_never_shows_the_last_menu(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-blank", "kjv");
    let loved = pane::word_spot(cx, &o, "loved", 0);
    pane::right_click(cx, &o, loved);
    assert!(menu_open(cx, &o));
    assert!(pane::shows(cx, &o, "Selection: “loved”"));
    pane::press(cx, &o, "escape");
    assert!(!menu_open(cx, &o));
    let bounds = o.pane.read_with(cx, |p, _| p.bounds());
    let blank = point(
        bounds.origin.x + px(60.0),
        bounds.origin.y + bounds.size.height - px(20.0),
    );
    pane::right_click(cx, &o, blank);
    assert!(
        !pane::shows(cx, &o, "Selection: “loved”"),
        "{:?}",
        pane::labels(cx, &o)
    );
    assert!(!pane::shows(cx, &o, "Strong's number: G25"));
    assert!(
        pane::shows(cx, &o, "Verse: John 3:17"),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::close(cx, o);
}

/// Ports `context_menu_tests.rs::shift_f10_and_the_menu_key_open_the_menu_at_the_hovered_word_or_the_selection`
/// (GPUI has no Menu key): Shift+F10 opens it at the word under the pointer, and with the
/// pointer away, on the selection.
#[gpui_kit::test]
fn shift_f10_opens_the_menu_at_the_hovered_word_or_the_selection(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-keys", "kjv");
    let loved = pane::word_spot(cx, &o, "loved", 0);
    pane::pointer_move(cx, &o, loved);
    pane::press(cx, &o, "shift-f10");
    assert!(menu_open(cx, &o));
    assert!(
        pane::shows(cx, &o, "Strong's number: G25"),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::press(cx, &o, "escape");
    assert!(!menu_open(cx, &o));
    // The selection, the pointer off the text.
    let world = pane::word_spot(cx, &o, "world", 0);
    pane::multi_click(cx, &o, world, 2);
    let bounds = o.pane.read_with(cx, |p, _| p.bounds());
    pane::pointer_move(
        cx,
        &o,
        point(
            bounds.origin.x + px(60.0),
            bounds.origin.y + bounds.size.height - px(20.0),
        ),
    );
    pane::press(cx, &o, "shift-f10");
    assert!(menu_open(cx, &o));
    assert!(
        pane::shows(cx, &o, "Selection: “world”"),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::close(cx, o);
}

/// The menu on a Hebrew Tagged word (#381: Hebrew must work): TAHOT's בָּרָא lists its Strong's
/// number and Morphology.
#[gpui_kit::test]
fn right_click_on_a_hebrew_tagged_word_lists_its_strongs_number(cx: &mut TestAppContext) {
    let o = pane::open(
        cx,
        "menu-hebrew",
        &[obs_engine::testing::bibles::tahot()],
        "tahot",
        "Gen 1:1",
    );
    let bara = pane::tagged_spot(cx, &o, "H1254A");
    pane::right_click(cx, &o, bara);
    assert!(menu_open(cx, &o));
    assert!(
        pane::shows(cx, &o, "Strong's number: H1254A"),
        "{:?}",
        pane::labels(cx, &o)
    );
    assert!(
        pane::shows(cx, &o, "Verse: Gen 1:1"),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::close(cx, o);
}

fn labels_with(cx: &mut TestAppContext, o: &Open, prefix: &str) -> Vec<String> {
    pane::labels(cx, o)
        .into_iter()
        .filter(|l| l.starts_with(prefix))
        .collect()
}

/// Ports `context_menu_tests.rs::right_click_on_an_untagged_word_offers_the_english_word_chooser`.
#[gpui_kit::test]
fn right_click_on_an_untagged_word_offers_the_english_word_chooser(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-untagged", "kjv");
    // "should" carries no Strong's number in KJV+Strong's.
    let should = pane::word_spot(cx, &o, "should", 0);
    pane::right_click(cx, &o, should);
    assert!(
        pane::shows(cx, &o, "Selection: “should”"),
        "{:?}",
        pane::labels(cx, &o)
    );
    assert!(labels_with(cx, &o, "Strong's number").is_empty());
    // The selection is chosen; Word Study… opens the English-word chooser.
    pane::click_label(cx, &o, "Word Study…");
    assert_eq!(focused_kind(cx, &o), TabKind::Guide(Guide::WordStudy));
    let choosing = o.shell.read_with(cx, |s, _| {
        let study = s.session().workspace.focused().unwrap();
        s.session().word_study.choosing(study).map(str::to_string)
    });
    assert_eq!(choosing.as_deref(), Some("should"));
    // Search this searches the selected word in this Bible.
    refocus(cx, &o);
    let should = pane::word_spot(cx, &o, "should", 0);
    pane::right_click(cx, &o, should);
    pane::click_label(cx, &o, "Search this");
    let (query, bibles) = search_query(cx, &o);
    assert_eq!(query, "\"should\"");
    assert_eq!(bibles.as_deref(), Some(&["kjv".to_string()][..]));
    pane::close(cx, o);
}

/// Run queued engine jobs and draw until no Search index is building and no search running
/// (the egui context-menu tests' `settle_search`). The GPUI Shell does not poll the engine's
/// job events yet (the Search Tool comes with #394), so the test polls them as the egui Shell's
/// frame does (`poll_imports`).
fn settle_search(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..2000 {
        let busy = o.shell.update(cx, |s, cx| {
            let session = s.session_mut();
            session.jobs().pump(16);
            let _other = session.poll_imports();
            cx.notify();
            session.search.is_building() || session.bible_search_running()
        });
        pane::frames(cx, o.handle, 1);
        if !busy {
            pane::frames(cx, o.handle, 2);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the search never settled");
}

/// Ports `context_menu_tests.rs::search_this_on_a_selected_uppercase_and_searches_the_word_not_the_operator`:
/// Revelation 19:16 in capitals: a selected "AND" is the word, not the AND operator (unquoted,
/// the query parser drops it and the search is empty).
#[gpui_kit::test]
fn search_this_on_a_selected_uppercase_and_searches_the_word_not_the_operator(
    cx: &mut TestAppContext,
) {
    let caps = obs_engine::testing::tagged_bible(
        "caps",
        "Capitals Bible",
        "CAPS",
        "en",
        &[(
            Verse::new(Book::Revelation, 19, 16),
            "And he hath on his vesture and on his thigh a name written, \
             KING OF KINGS, AND LORD OF LORDS.",
        )],
    );
    let o = pane::open(cx, "menu-literal-operator", &[caps], "caps", "Rev 19:16");
    o.shell
        .update(cx, |s, _| s.session_mut().refresh_search_indexes());
    settle_search(cx, &o);
    let and = pane::word_spot(cx, &o, "AND", 0);
    pane::right_click(cx, &o, and);
    assert!(
        pane::shows(cx, &o, "Selection: “AND”"),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::click_label(cx, &o, "Search this");
    settle_search(cx, &o);
    let (query, bibles) = search_query(cx, &o);
    assert_eq!(query, "\"AND\"");
    assert_eq!(bibles.as_deref(), Some(&["caps".to_string()][..]));
    o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        let search = ws
            .tabs()
            .find(|t| t.kind == TabKind::Tool(Tool::Search))
            .map(|t| t.id)
            .unwrap();
        let st = s.session().search_tab(search).unwrap();
        assert!(st.error.is_none(), "{:?}", st.error);
        let results = st.results.as_ref().expect("Bible results");
        assert!(!results.rows.is_empty(), "{}", results.summary());
    });
    pane::close(cx, o);
}

/// Select from "loved" (John 3:16) to "saved" (John 3:17), then right-click the untagged
/// "might" in John 3:17.
fn menu_on_might_in_a_selection(cx: &mut TestAppContext, o: &Open) {
    let loved = pane::word_spot(cx, o, "loved", 0);
    let saved = pane::word_spot(cx, o, "saved", 0);
    pane::drag(cx, o, loved, saved);
    pane::frames(cx, o.handle, 1);
    assert!(o.pane.read_with(cx, |p, _| p.selection().is_some()));
    let might = pane::word_spot(cx, o, "might", 0);
    pane::right_click(cx, o, might);
    assert!(menu_open(cx, o));
}

/// Ports `context_menu_tests.rs::right_click_on_untagged_text_inside_a_selection_targets_the_verse_clicked`.
#[gpui_kit::test]
fn right_click_on_untagged_text_inside_a_selection_targets_the_verse_clicked(
    cx: &mut TestAppContext,
) {
    let o = open_at_john_3_16(cx, "menu-untagged-in-selection", "kjv");
    menu_on_might_in_a_selection(cx, &o);
    // The selection is kept; the Verse is the one clicked, and no Strong's number is offered
    // (the selection starts in "loved", G25).
    let text = o.pane.read_with(cx, |p, _| {
        let sel = p.selection().unwrap();
        obs_reading::selected_text(&p.view().doc, &sel)
    });
    assert!(text.contains("oved") && text.contains("might"), "{text:?}");
    assert!(
        pane::shows(cx, &o, "Verse: John 3:17"),
        "{:?}",
        pane::labels(cx, &o)
    );
    assert!(labels_with(cx, &o, "Strong's number").is_empty());
    let labels = pane::labels(cx, &o);
    assert!(!labels.iter().any(|l| l.contains("G25")), "{labels:?}");
    pane::close(cx, o);
}

fn chosen(cx: &mut TestAppContext, o: &Open) -> Option<Target> {
    o.shell
        .read_with(cx, |s, _| s.context_menu().map(|m| m.targets.chosen))
}

/// Tab until the element labelled `label` has the keyboard.
fn tab_to(cx: &mut TestAppContext, o: &Open, label: &str) {
    for _ in 0..30 {
        let focused = cx
            .update_window(o.handle, |_, window, cx| {
                use support::Driver;
                window.frame(cx);
                window.find_by_label(label).focused()
            })
            .unwrap();
        if focused == Some(true) {
            return;
        }
        pane::press(cx, o, "tab");
    }
    panic!("Tab never reached {label}: {:?}", pane::labels(cx, o));
}

/// Ports `context_menu_tests.rs::the_target_the_keyboard_chose_stays_chosen_under_a_resting_pointer`:
/// the pointer resting on one target, the keyboard moves onto another, which stays chosen; Tab
/// goes on to its actions, and Enter runs one.
#[gpui_kit::test]
fn the_target_the_keyboard_chose_stays_chosen_under_a_resting_pointer(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-keyboard-target", "kjv");
    // A selection, and a menu on untagged text in it: Selection and Verse.
    menu_on_might_in_a_selection(cx, &o);
    let selection = labels_with(cx, &o, "Selection: ").pop().unwrap();
    hover(cx, &o, &selection);
    assert_eq!(chosen(cx, &o), Some(Target::Selection));
    // The keyboard moves onto the Verse, then on to its Passage Guide.
    tab_to(cx, &o, "Verse: John 3:17");
    pane::frames(cx, o.handle, 3);
    assert_eq!(
        chosen(cx, &o),
        Some(Target::Verse),
        "the resting pointer took it back"
    );
    tab_to(cx, &o, "Passage Guide");
    pane::press(cx, &o, "enter");
    pane::frames(cx, o.handle, 2);
    assert_eq!(focused_kind(cx, &o), TabKind::Guide(Guide::PassageGuide));
    pane::close(cx, o);
}

/// Ports `context_menu_tests.rs::a_strongs_link_in_a_lexicon_is_a_strongs_target`.
#[gpui_kit::test]
fn a_strongs_link_in_a_lexicon_is_a_strongs_target(cx: &mut TestAppContext) {
    let o = pane::open(
        cx,
        "menu-lexicon",
        &obs_engine::testing::starter_lexicon_excerpts(),
        "tbesh",
        "H1H",
    );
    let link = pane::word_spot(cx, &o, "H2438H", 0);
    pane::right_click(cx, &o, link);
    assert!(
        pane::shows(cx, &o, "Strong's number: H2438H"),
        "{:?}",
        pane::labels(cx, &o)
    );
    assert!(
        labels_with(cx, &o, "Verse").is_empty(),
        "a Lexicon entry has no Verse"
    );
    pane::click_label(cx, &o, "Word Study");
    assert_eq!(focused_kind(cx, &o), TabKind::Guide(Guide::WordStudy));
    assert_eq!(
        focused_key(cx, &o),
        Some(Key::StrongsNumber("H2438H".parse().unwrap()))
    );
    pane::close(cx, o);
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

fn query_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> String {
    o.shell.read_with(cx, |s, _| {
        s.session().search_tab(tab).unwrap().query.clone()
    })
}

/// Ports `context_menu_tests.rs::ctrl_cmd_click_on_a_search_action_opens_a_new_search_tab`.
#[gpui_kit::test]
fn ctrl_cmd_click_on_a_search_action_opens_a_new_search_tab(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-search-new-tab", "kjv");
    // A Search Tab is open with its own query.
    pane::run(
        cx,
        &o,
        "search.run",
        serde_json::json!({ "text": "world", "mode": "bible", "bibles": "kjv" }),
    );
    let open = search_tabs(cx, &o);
    assert_eq!(open.len(), 1);
    let command = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    // New Search Tabs split Panels off: find the word again each time.
    let loved = |cx: &mut TestAppContext| {
        refocus(cx, &o);
        pane::word_spot(cx, &o, "loved", 0)
    };
    // Search Bible for G25 with Ctrl: a new Search Tab; the open one keeps "world".
    let at = loved(cx);
    pane::right_click(cx, &o, at);
    hover(cx, &o, "Strong's number: G25");
    pane::click_label_with(cx, &o, "Search Bible for G25", command);
    let tabs = search_tabs(cx, &o);
    assert_eq!(tabs.len(), 2, "a second Search Tab");
    assert_eq!(query_of(cx, &o, open[0]), "world");
    let new = *tabs.iter().find(|t| **t != open[0]).unwrap();
    assert_eq!(query_of(cx, &o, new), "strong:G25");
    // Search this with Ctrl: another one.
    let at = loved(cx);
    pane::right_click(cx, &o, at);
    hover(cx, &o, "Selection: “loved”");
    pane::click_label_with(cx, &o, "Search this", command);
    let tabs = search_tabs(cx, &o);
    assert_eq!(tabs.len(), 3, "a third Search Tab");
    assert_eq!(query_of(cx, &o, open[0]), "world");
    assert_eq!(query_of(cx, &o, new), "strong:G25");
    assert!(tabs.iter().any(|t| query_of(cx, &o, *t) == "\"loved\""));
    // Without Ctrl the most recent Search Tab runs it.
    let at = loved(cx);
    pane::right_click(cx, &o, at);
    hover(cx, &o, "Strong's number: G25");
    pane::click_label(cx, &o, "Search Bible for G25");
    assert_eq!(search_tabs(cx, &o).len(), 3);
    pane::close(cx, o);
}

/// Closing the menu (Esc, a click outside it) gives the keyboard back to the pane it was
/// opened on, as the egui menu's popup does; so does the Find bar's Close button.
#[gpui_kit::test]
fn closing_the_menu_or_the_find_bar_gives_the_keyboard_back_to_the_pane(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-focus-back", "kjv");
    let pane_focused = |cx: &mut TestAppContext| {
        let focus = o.pane.read_with(cx, |p, _| p.focus_handle().clone());
        cx.update_window(o.handle, |_, window, _| focus.is_focused(window))
            .unwrap()
    };
    let loved = pane::word_spot(cx, &o, "loved", 0);
    pane::pointer_move(cx, &o, loved);
    pane::press(cx, &o, "shift-f10");
    assert!(menu_open(cx, &o));
    assert!(!pane_focused(cx), "the menu has the keyboard");
    pane::press(cx, &o, "escape");
    assert!(!menu_open(cx, &o));
    assert!(pane_focused(cx), "Esc gives it back");
    // A click outside the menu.
    pane::right_click(cx, &o, loved);
    assert!(menu_open(cx, &o));
    let bounds = o.pane.read_with(cx, |p, _| p.bounds());
    let outside = point(
        bounds.origin.x + bounds.size.width - px(40.0),
        bounds.origin.y + px(10.0),
    );
    pane::click(cx, &o, outside);
    assert!(!menu_open(cx, &o));
    assert!(pane_focused(cx), "a click outside gives it back");
    // The Find bar's Close button.
    pane::press(cx, &o, "ctrl-f");
    assert!(!pane_focused(cx), "the Find field has the keyboard");
    pane::click_label(cx, &o, "Close");
    assert!(o.pane.read_with(cx, |p, _| p.find().is_none()));
    assert!(pane_focused(cx), "Close gives it back");
    pane::close(cx, o);
}

/// Tab and Shift+Tab go round the menu's rows and never reach the controls behind it.
#[gpui_kit::test]
fn tab_stays_in_the_menu(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-focus-trap", "kjv");
    let loved = pane::word_spot(cx, &o, "loved", 0);
    pane::right_click(cx, &o, loved);
    // The menu's rows: its targets, then the chosen one's actions (the keyboard on a target
    // chooses it, so the actions are the chosen target's).
    let rows = |cx: &mut TestAppContext| -> Vec<String> {
        o.shell.read_with(cx, |s, _| {
            let m = &s.context_menu().unwrap().targets;
            let targets = m
                .targets()
                .into_iter()
                .map(|t| format!("{}: {}", t.kind(), m.value(t)));
            targets
                .chain(m.actions().into_iter().map(|(_, label, _)| label))
                .collect()
        })
    };
    let n = rows(cx).len();
    let in_menu = |cx: &mut TestAppContext| {
        let rows = rows(cx);
        cx.update_window(o.handle, |_, window, cx| {
            use support::Driver;
            window.frame(cx);
            rows.iter()
                .any(|r| window.find_by_label(r).focused() == Some(true))
        })
        .unwrap()
    };
    for _ in 0..n + 3 {
        pane::press(cx, &o, "tab");
        assert!(in_menu(cx), "{:?}", pane::labels(cx, &o));
    }
    for _ in 0..n + 3 {
        pane::press(cx, &o, "shift-tab");
        assert!(in_menu(cx));
    }
    assert!(menu_open(cx, &o));
    pane::close(cx, o);
}

/// A right-click near the window's bottom right corner opens the menu inside the window.
#[gpui_kit::test]
fn the_menu_stays_inside_the_window(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-in-window", "kjv");
    let bounds = o.pane.read_with(cx, |p, _| p.bounds());
    let corner = point(
        bounds.origin.x + bounds.size.width - px(30.0),
        bounds.origin.y + bounds.size.height - px(10.0),
    );
    pane::right_click(cx, &o, corner);
    assert!(menu_open(cx, &o));
    let (menu, window_size) = cx
        .update_window(o.handle, |_, window, cx| {
            use support::Driver;
            window.frame(cx);
            (
                window.find_by_label("Context menu").bounds(),
                window.viewport_size(),
            )
        })
        .unwrap();
    assert!(
        menu.origin.x >= px(0.0)
            && menu.origin.y >= px(0.0)
            && menu.origin.x + menu.size.width <= window_size.width
            && menu.origin.y + menu.size.height <= window_size.height,
        "{menu:?} in {window_size:?}"
    );
    pane::close(cx, o);
}

/// Where the Search Tab `tab`'s result rows were drawn last frame, in window points.
fn search_rows(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
) -> Vec<(usize, gpui_kit::Bounds<gpui_kit::Pixels>)> {
    pane::frames(cx, o.handle, 1);
    o.shell.read_with(cx, |s, cx| {
        s.search_tool(tab)
            .expect("the Search Tool")
            .read(cx)
            .list
            .row_rects
            .clone()
    })
}

/// The Search Tab's results list, in window points.
fn search_list(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    o.shell.read_with(cx, |s, cx| {
        s.search_tool(tab)
            .expect("the Search Tool")
            .read(cx)
            .list
            .bounds
    })
}

/// Ports `context_menu_tests.rs::a_right_click_with_nothing_to_act_on_never_shows_the_last_menu`
/// for the Search Tab (#394): a Bible result row has a menu; the blank space below the rows
/// and a Library result row have none, and never show the last one.
#[gpui_kit::test]
fn a_right_click_with_nothing_to_act_on_never_shows_the_last_menu(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-search-stale", "kjv");
    o.shell
        .update(cx, |s, _| s.session_mut().refresh_search_indexes());
    settle_search(cx, &o);
    pane::run(
        cx,
        &o,
        "search.run",
        serde_json::json!({ "text": "strong:G25", "mode": "bible", "bibles": "kjv" }),
    );
    settle_search(cx, &o);
    let search = search_tabs(cx, &o)[0];
    let rows = search_rows(cx, &o, search);
    let (_, row) = *rows.first().expect("a result row");
    pane::right_click(cx, &o, row.center());
    assert!(menu_open(cx, &o));
    assert!(
        pane::shows(cx, &o, "Copy with reference"),
        "{:?}",
        pane::labels(cx, &o)
    );
    pane::press(cx, &o, "escape");
    assert!(!menu_open(cx, &o));

    // Blank space below the rows: no menu, not the last one.
    let last = rows.last().unwrap().1;
    let list = search_list(cx, &o, search);
    let bottom = list.origin.y + list.size.height;
    let blank = point(last.center().x, (last.bottom() + bottom) / 2.0);
    assert!(blank.y > last.bottom() + px(10.0), "room below the rows");
    pane::right_click(cx, &o, blank);
    assert!(!menu_open(cx, &o), "{:?}", pane::labels(cx, &o));
    assert!(!pane::shows(cx, &o, "Copy with reference"));

    // The same Search Tab in Library mode: its rows have no menu either.
    pane::run(
        cx,
        &o,
        "search.run",
        serde_json::json!({ "tab": search.0, "text": "love", "mode": "library" }),
    );
    settle_search(cx, &o);
    let rows = search_rows(cx, &o, search);
    let (_, row) = *rows.first().expect("a Library result row");
    pane::right_click(cx, &o, row.center());
    assert!(!menu_open(cx, &o), "{:?}", pane::labels(cx, &o));
    assert!(!pane::shows(cx, &o, "Copy with reference"));
    assert!(!pane::shows(cx, &o, "Cross-references"));
    pane::close(cx, o);
}

/// Ports `context_menu_tests.rs::search_results_copy_the_hit_with_its_reference` (#394): a
/// Bible hit's Copy with reference copies its text as shown, then its reference and Bible.
#[gpui_kit::test]
fn search_results_copy_the_hit_with_its_reference(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-search-copy", "kjv");
    o.shell
        .update(cx, |s, _| s.session_mut().refresh_search_indexes());
    settle_search(cx, &o);
    pane::run(
        cx,
        &o,
        "search.run",
        serde_json::json!({ "text": "loved", "mode": "bible", "bibles": "kjv" }),
    );
    settle_search(cx, &o);
    let search = search_tabs(cx, &o)[0];
    let (_, row) = *search_rows(cx, &o, search).first().expect("a result row");
    pane::right_click(cx, &o, row.center());
    pane::click_label(cx, &o, "Copy with reference");
    let copied = pane::clipboard(cx).unwrap_or_default();
    assert!(
        copied.starts_with("For God so loved the world")
            && copied.ends_with("everlasting life.\nJohn 3:16 (KJV)"),
        "{copied:?}"
    );
    pane::close(cx, o);
}

/// Ports the Search half of `context_menu_tests.rs::text_comparison_and_search_rows_offer_their_verse`
/// (#468; the Text Comparison half is `tests/gpui/text_comparison.rs`'s): a right-click on a
/// Search result row offers its Verse, and Cross-references opens the Cross-references Tool
/// there.
#[gpui_kit::test]
fn text_comparison_and_search_rows_offer_their_verse(cx: &mut TestAppContext) {
    let o = open_at_john_3_16(cx, "menu-rows-search", "kjv");
    o.shell
        .update(cx, |s, _| s.session_mut().refresh_search_indexes());
    settle_search(cx, &o);
    pane::run(
        cx,
        &o,
        "search.run",
        serde_json::json!({ "text": "strong:G25", "mode": "bible", "bibles": "kjv" }),
    );
    settle_search(cx, &o);
    let search = search_tabs(cx, &o)[0];
    let (_, row) = *search_rows(cx, &o, search)
        .first()
        .unwrap_or_else(|| panic!("no result rows: {:?}", pane::labels(cx, &o)));
    pane::right_click(cx, &o, row.center());
    assert!(menu_open(cx, &o), "{:?}", pane::labels(cx, &o));
    pane::click_label(cx, &o, "Cross-references");
    assert_eq!(focused_kind(cx, &o), TabKind::Tool(Tool::CrossReferences));
    let at = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        ws.tab(ws.focused().unwrap()).unwrap().history.current()
    });
    assert_eq!(at, Some(Verse::new(Book::John, 3, 16)));
    pane::close(cx, o);
}

#[test]
fn native_references_cover_bridges_and_several_verses() {
    use obs_scripture::Standard;
    use obs_ui_gpui::context_menu::native_reference;
    let ge = |c, v| Verse::new(Book::Genesis, c, v);
    let cases: [(&[(Verse, u16)], &str); 4] = [
        (&[(ge(32, 1), 1)], "Genesis 32:1"),
        (&[(ge(1, 1), 2)], "Genesis 1:1-2"),
        (&[(ge(31, 55), 55), (ge(32, 1), 1)], "Genesis 31:55-32:1"),
        (&[(ge(31, 54), 55)], "Genesis 31:54-55"),
    ];
    for (natives, want) in cases {
        assert_eq!(native_reference(natives, &Standard).as_deref(), Some(want));
    }
    assert_eq!(native_reference(&[], &Standard), None);
}
