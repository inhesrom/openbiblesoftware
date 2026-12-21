//! The Word Study Guide (#55, #56, #390) on GPUI's TestPlatform: the egui
//! `word_study_tests.rs` tests under the same names (the English-word chooser, the header,
//! Lexicon entries in Preferred order with the first expanded, Translated as, Occurrences and
//! Forms, and the ways in), and the Guide arrangement of `guide_tests.rs` on a Word Study.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext, point, px, size,
};
use obs_engine::{Guide, TabId, TabKind};
use obs_model::Key;
use obs_scripture::StrongsNumber;
use obs_ui_gpui::Shell;
use serde_json::json;
use support::Driver as _;

fn n(text: &str) -> StrongsNumber {
    text.parse().unwrap()
}

struct Open {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
}

/// The egui `setup`: the KJV-style Bible with Strong's numbers, the Hebrew Bible and the
/// Starter Lexicon excerpts (TBESH, TBESG, Strong's Hebrew, BDB).
fn setup(cx: &mut TestAppContext, name: &str) -> Open {
    let mut resources = vec![
        obs_engine::testing::kjv_love(),
        obs_engine::testing::hebrew_bara(),
    ];
    resources.extend(obs_engine::testing::starter_lexicon_excerpts());
    setup_with(cx, name, &resources)
}

/// A window over a Library of only `resources`, with an empty Workspace.
fn setup_with(cx: &mut TestAppContext, name: &str, resources: &[obs_model::Resource]) -> Open {
    let (mut session, lab) = support::session(name);
    only(&mut session, &lab, resources);
    session.appearance.reduce_motion = true;
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(
                px(obs_ui_gpui::tokens::WINDOW_WIDTH),
                px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let o = Open { handle, shell, lab };
    frames(cx, &o, 2);
    o
}

/// `session` with only `resources` in its Library, in the order a Library adds them (the egui
/// `setup_with`, which leaves the Preferred order as it is).
fn only(session: &mut obs_engine::Session, lab: &support::Lab, resources: &[obs_model::Resource]) {
    let dir = lab.root.join("only");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    session.library = obs_engine::Library::new();
    session.library.set_directory(dir.clone());
    for r in resources {
        let path = dir.join(format!("{}.obr", r.manifest.resource_id));
        obs_store::write_obr(r, &path).unwrap();
        session.library.add_file(&path).unwrap();
    }
}

fn close(cx: &mut TestAppContext, o: Open) {
    let Open { handle, shell, lab } = o;
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

fn frames(cx: &mut TestAppContext, o: &Open, k: usize) {
    for _ in 0..k {
        cx.run_until_parked();
        cx.update_window(o.handle, |_, window, cx| window.frame(cx))
            .unwrap();
    }
}

fn run(
    cx: &mut TestAppContext,
    o: &Open,
    id: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    let out = o.shell.update(cx, |s, cx| {
        let out = s.run(id, &params);
        cx.notify();
        out
    });
    frames(cx, o, 2);
    out.unwrap_or_else(|| panic!("{id} {params}"))
}

fn open_word_study(cx: &mut TestAppContext, o: &Open) -> TabId {
    let out = run(cx, o, "guide.word_study", json!({ "split": true }));
    TabId(out["tab"].as_u64().unwrap())
}

/// One step of the jobs (inline in tests) and a frame, with time for the layout workers.
fn step(cx: &mut TestAppContext, o: &Open) {
    o.shell.read_with(cx, |s, _| s.session().jobs().pump(16));
    frames(cx, o, 1);
    std::thread::sleep(Duration::from_millis(2));
}

/// Steps until `done` (the egui `until`).
fn until(cx: &mut TestAppContext, o: &Open, what: &str, done: impl Fn(&[Shown]) -> bool) {
    for _ in 0..600 {
        if done(&shown(cx, o)) {
            return;
        }
        step(cx, o);
    }
    panic!("never saw {what}: {:?}", texts(&shown(cx, o)));
}

/// Steps until the jobs and the layout workers have nothing left, so nothing moves under a
/// click (the egui `settle`).
fn settle(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..200 {
        step(cx, o);
    }
}

/// A text the last frame showed in view, and where.
#[derive(Debug, Clone)]
struct Shown {
    text: String,
    bounds: Bounds<Pixels>,
}

fn shown(cx: &mut TestAppContext, o: &Open) -> Vec<Shown> {
    cx.run_until_parked();
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        gpui_base::test_support::texts(window)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| Shown {
                text: t.text().to_string(),
                bounds: t.bounds(),
            })
            .collect()
    })
    .unwrap()
}

fn texts(shown: &[Shown]) -> Vec<&str> {
    shown.iter().map(|s| s.text.as_str()).collect()
}

fn find(shown: &[Shown], text: &str) -> Option<Bounds<Pixels>> {
    shown.iter().find(|s| s.text == text).map(|s| s.bounds)
}

fn labels(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .iter()
            .filter_map(|e| e.label().map(str::to_string))
            .collect()
    })
    .unwrap()
}

fn has_label(cx: &mut TestAppContext, o: &Open, label: &str) -> bool {
    labels(cx, o).iter().any(|l| l == label)
}

fn key_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<Key> {
    o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .tab(tab)
            .and_then(|t| t.entry_history.current())
    })
}

fn click_at(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>, modifiers: Modifiers) {
    cx.update_window(o.handle, |_, window, cx| {
        for e in [
            MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers,
            }
            .to_platform_input(),
            MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
        ] {
            window.dispatch_event(e, cx);
            window.frame(cx);
        }
    })
    .unwrap();
    frames(cx, o, 2);
}

fn click_label(cx: &mut TestAppContext, o: &Open, label: &str) {
    cx.update_window(o.handle, |_, window, cx| window.click_label(label, cx))
        .unwrap();
    frames(cx, o, 2);
}

/// Type into a Tab's header box and press Enter (the egui `type_in_box`).
fn type_in_box(cx: &mut TestAppContext, o: &Open, text: &str) {
    click_label(cx, o, "Study a word in Word Study");
    cx.update_window(o.handle, |_, window, cx| {
        window.press("secondary-a", cx);
        window.type_text(text, cx);
        window.press("enter", cx);
    })
    .unwrap();
    frames(cx, o, 3);
}

/// The header box's text.
fn box_text(cx: &mut TestAppContext, o: &Open) -> String {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .find_by_label("Study a word in Word Study")
            .value()
            .unwrap_or_default()
            .to_string()
    })
    .unwrap()
}

/// Ports `word_study_tests.rs::typing_love_offers_g25_g26_and_g5368_with_counts`: the
/// chooser lists the numbers the KJV renders "love", most frequent first, with their counts;
/// choosing G26 studies it, with its header and Lexicon entries.
#[gpui_kit::test]
fn typing_love_offers_g25_g26_and_g5368_with_counts(cx: &mut TestAppContext) {
    let o = setup(cx, "ws-love");
    let tab = open_word_study(cx, &o);
    let s = shown(cx, &o);
    assert!(
        s.iter()
            .any(|t| t.text.starts_with("Type a Strong's number")),
        "{:?}",
        texts(&s)
    );
    type_in_box(cx, &o, "love");
    until(cx, &o, "the chooser rows", |s| find(s, "G5368").is_some());
    let s = shown(cx, &o);
    // Most frequent first, each with its count in the tagged English Bible.
    let tops: Vec<Pixels> = ["G25", "G26", "G5368"]
        .iter()
        .map(|t| find(&s, t).unwrap().top())
        .collect();
    assert!(tops[0] < tops[1] && tops[1] < tops[2], "{tops:?}");
    for (top, count) in [(tops[0], "×3"), (tops[1], "×2"), (tops[2], "×2")] {
        assert!(
            s.iter()
                .any(|t| t.text == count && (t.bounds.center().y - top).abs() < px(16.0 + 8.0)),
            "no {count} beside its number: {:?}",
            texts(&s)
        );
    }
    assert!(
        s.iter().any(|t| t.text.contains("in the KJV")),
        "{:?}",
        texts(&s)
    );
    // The box keeps the typed words while choosing.
    assert_eq!(box_text(cx, &o), "love");

    // Choose G26: the Guide studies it, with its header and Lexicon entries.
    click_label(cx, &o, "Study G26 (2 times)");
    assert_eq!(key_of(cx, &o, tab), Some(Key::StrongsNumber(n("G26"))));
    until(cx, &o, "the G26 header and its TBESG entry", |s| {
        find(s, "2 occurrences in KJV").is_some()
            && find(s, "Brief lexicon of Extended Strongs for Greek").is_some()
    });
    let s = shown(cx, &o);
    assert!(find(&s, "agape").is_some(), "{:?}", texts(&s));
    assert!(find(&s, "Lexicon entries").is_some());
    close(cx, o);
}

/// Ports `word_study_tests.rs::h1254a_shows_tbesh_then_bdb_then_strongs_with_the_first_expanded`:
/// the Lexicon entries in Preferred order, the extended number before the base number; the
/// header; the first entry expanded, the others collapsed until clicked.
#[gpui_kit::test]
fn h1254a_shows_tbesh_then_bdb_then_strongs_with_the_first_expanded(cx: &mut TestAppContext) {
    let o = setup(cx, "ws-order");
    let tab = open_word_study(cx, &o);
    type_in_box(cx, &o, "H1254A");
    assert_eq!(key_of(cx, &o, tab), Some(Key::StrongsNumber(n("H1254A"))));
    let tbesh = "Brief lexicon of Extended Strongs for Hebrew";
    let bdb = "Brown-Driver-Briggs";
    let strongs = "Strong's Hebrew Dictionary";
    until(cx, &o, "the Lexicon entries", |s| {
        [tbesh, bdb, strongs].iter().all(|t| find(s, t).is_some())
    });
    let s = shown(cx, &o);
    let top = |t: &str| find(&s, t).unwrap().top();
    assert!(top(tbesh) < top(bdb) && top(bdb) < top(strongs));
    // Extended number first, then the base number.
    assert!(find(&s, "H1254").is_some(), "{:?}", texts(&s));
    // The header: Strong's number, part of speech, transliteration, gloss, occurrences.
    until(cx, &o, "the header", |s| {
        find(s, "3 occurrences in HOT").is_some()
    });
    let s = shown(cx, &o);
    for t in ["H1254A", "verb", "bara", "“to create”", "— TBESH"] {
        assert!(find(&s, t).is_some(), "no {t}: {:?}", texts(&s));
    }
    // A screen reader reads the header too (#390 review B1).
    for t in ["3 occurrences in HOT", "bara", "verb", "“to create”"] {
        assert!(has_label(cx, &o, t), "no {t} Label: {:?}", labels(cx, &o));
    }
    // The first entry is expanded (its text and Open button lie between it and BDB); the
    // others are collapsed (BDB's title sits right above Strong's).
    settle(cx, &o);
    let s = shown(cx, &o);
    let gap = |a: &str, b: &str| find(&s, b).unwrap().top() - find(&s, a).unwrap().top();
    assert!(gap(tbesh, bdb) > px(80.0), "{:?}", gap(tbesh, bdb));
    assert!(gap(bdb, strongs) < px(45.0), "{:?}", gap(bdb, strongs));
    assert!(has_label(cx, &o, "Open in TBESH"));
    assert!(!has_label(cx, &o, "Open in BDB"));
    // Expanding BDB is the user's choice for this number.
    click_label(cx, &o, &format!("{bdb}, collapsed"));
    settle(cx, &o);
    let s = shown(cx, &o);
    // Its text now pushes Strong's down (off screen: BDB's entry is long).
    let bdb_top = find(&s, bdb).unwrap().top();
    assert!(
        find(&s, strongs).is_none_or(|r| r.top() - bdb_top > px(80.0)),
        "{:?}",
        texts(&s)
    );
    assert!(has_label(cx, &o, "Open in TBESH"));
    assert!(has_label(cx, &o, "Open in BDB"));
    close(cx, o);
}

/// Ports `word_study_tests.rs::word_info_and_strongs_links_open_word_study`: Word Info's
/// Word Study of this word opens a Word Study at its number; a Strong's link in a Lexicon
/// entry moves the Word Study; a Strong's link in a Lexicon Tab's text opens its Word Study.
#[gpui_kit::test]
fn word_info_and_strongs_links_open_word_study(cx: &mut TestAppContext) {
    let o = setup(cx, "ws-ways-in");
    let mut part = obs_model::MorphemePart::new(n("H1254A"));
    part.gloss = Some("he created".into());
    let word =
        obs_engine::ShownWord::new("בָּרָא", true, "Genesis 1:1 (HOT)".into(), &[part], |_| None)
            .unwrap();
    o.shell
        .update(cx, |s, _| s.session_mut().word_info.pin(word));
    run(cx, &o, "tool.word_info", json!({ "split": true }));
    // The Lemma is laid out by the workers: nothing moves under the click.
    settle(cx, &o);
    click_label(cx, &o, "Word Study of this word");
    let (study, kind) = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        let t = ws.focused().unwrap();
        (t, ws.tab(t).unwrap().kind.clone())
    });
    assert_eq!(kind, TabKind::Guide(Guide::WordStudy));
    assert_eq!(key_of(cx, &o, study), Some(Key::StrongsNumber(n("H1254A"))));

    // A Strong's link in a Lexicon entry moves the Word Study to that number.
    run(cx, &o, "word_study.open", json!({ "strongs": "H2" }));
    until(cx, &o, "Strong's link H1G in TBESH's H2 entry", |s| {
        find(s, "H1G").is_some()
    });
    settle(cx, &o);
    click_label(cx, &o, "H1G");
    assert_eq!(key_of(cx, &o, study), Some(Key::StrongsNumber(n("H1G"))));

    // In a Lexicon Tab, clicking a Strong's link opens its Word Study too.
    let lexicon = TabId(
        run(
            cx,
            &o,
            "resource.open",
            json!({ "id": "tbesh", "split": true }),
        )["tab"]
            .as_u64()
            .unwrap(),
    );
    run(cx, &o, "tab.go", json!({ "tab": lexicon.0, "text": "H1H" }));
    let pane = o
        .shell
        .read_with(cx, |s, _| s.pane(lexicon).cloned())
        .expect("the Lexicon's pane");
    let mut spot = None;
    for _ in 0..200 {
        frames(cx, &o, 1);
        spot = word_spot(cx, &pane, "H2438H");
        if spot.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let spot = spot.expect("H2438H laid out in the Lexicon");
    click_at(cx, &o, spot, Modifiers::default());
    assert_eq!(key_of(cx, &o, study), Some(Key::StrongsNumber(n("H2438H"))));
    let focused = o
        .shell
        .read_with(cx, |s, _| s.session().workspace.focused());
    assert_eq!(focused, Some(study));
    close(cx, o);
}

/// Where `word`'s glyphs are drawn in `pane`, once laid out.
fn word_spot(
    cx: &mut TestAppContext,
    pane: &Entity<obs_ui_gpui::reading::ReadingPane>,
    word: &str,
) -> Option<Point<Pixels>> {
    pane.read_with(cx, |p, _| {
        let view = p.view();
        let [ox, oy] = view.text_origin;
        let height = f32::from(p.bounds().size.height);
        for (index, top, laid) in view.laid_in_view(height) {
            let unit = view.doc.blocks[index].unit;
            let Some(start) = view.doc.units[unit].text.find(word) else {
                continue;
            };
            let range = start..start + word.len();
            for line in &laid.lines {
                for item in &line.items {
                    for (bytes, x0, x1) in item.clusters() {
                        if let Some(obs_layout::UnitPos::Text(b)) = laid.to_unit(bytes.start)
                            && range.contains(&b)
                        {
                            return Some(point(
                                px(ox + (x0 + x1) / 2.0),
                                px(oy + top + (line.top + line.bottom) / 2.0),
                            ));
                        }
                    }
                }
            }
        }
        None
    })
}

/// Ports `word_study_tests.rs::g5485_translated_as_occurrences_and_forms_filter` (#56):
/// Translated as from the KJV, Occurrences from TAGNT with KJV previews, and Forms (collapsed at
/// first) filtering Occurrences; a rendering hands its query to Search.
#[gpui_kit::test]
fn g5485_translated_as_occurrences_and_forms_filter(cx: &mut TestAppContext) {
    let o = setup_with(
        cx,
        "ws-grace",
        &[
            obs_engine::testing::kjv_grace(),
            obs_engine::testing::tagnt_grace(),
        ],
    );
    let tab = open_word_study(cx, &o);
    type_in_box(cx, &o, "G5485");
    assert_eq!(key_of(cx, &o, tab), Some(Key::StrongsNumber(n("G5485"))));
    // Translated as, from KJV+Strong's: grace, then favour.
    until(cx, &o, "the renderings", |s| {
        find(s, "grace ×6").is_some() && find(s, "favour ×3").is_some()
    });
    let s = shown(cx, &o);
    let at = |t: &str| find(&s, t).map(|r| (r.top(), r.left()));
    assert!(at("grace ×6") <= at("favour ×3"));
    // Forms starts collapsed: its header shows, its forms do not.
    let dative = "noun, dat. fem. sing. ×2";
    for _ in 0..50 {
        step(cx, &o);
    }
    assert!(has_label(cx, &o, "Forms section, collapsed"));
    assert!(!texts(&shown(cx, &o)).contains(&dative));
    // Drag-free arrangement change: Forms to the top so everything fits on screen.
    run(
        cx,
        &o,
        "guide.move_section",
        json!({ "guide": "word_study", "section": "forms", "to": 0 }),
    );
    // No Lexicon here: its empty state (and its buttons, #135) would push Occurrences down.
    run(
        cx,
        &o,
        "guide.collapse_section",
        json!({ "guide": "word_study", "section": "lexicon_entries", "collapsed": true }),
    );
    click_label(cx, &o, "Forms section, collapsed");
    until(cx, &o, "the forms", |s| find(s, dative).is_some());
    let s = shown(cx, &o);
    for form in [
        "noun, acc. fem. sing. ×4",
        "noun, gen. fem. sing. ×2",
        "noun, nom. fem. sing. ×1",
    ] {
        assert!(find(&s, form).is_some(), "no {form}: {:?}", texts(&s));
    }
    // Occurrences: every Verse (the first in view), with a bar per Bible book.
    until(cx, &o, "the Occurrences rows", |s| {
        find(s, "Luke 1:30").is_some()
    });
    let s = shown(cx, &o);
    for book in ["Luke", "John", "Acts", "Rom", "Eph"] {
        assert!(find(&s, book).is_some(), "no {book} bar: {:?}", texts(&s));
    }
    assert!(
        find(&s, "9 occurrences in 8 Verses of the TAGNT").is_some(),
        "{:?}",
        texts(&s)
    );
    assert!(
        has_label(cx, &o, "9 occurrences in 8 Verses of the TAGNT"),
        "{:?}",
        labels(cx, &o)
    );
    settle(cx, &o);
    // The previews are Resource text with the word highlighted.
    let snippets = obs_ui_gpui::reading::observed::snippets();
    assert!(
        snippets.iter().any(|t| t.contains("favour")),
        "{snippets:?}"
    );
    // Each preview is laid out inside its row's border (#390 review N5).
    let rows = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            let all = window.elements();
            all.iter()
                .filter(|e| {
                    e.path()
                        .last()
                        .is_some_and(|id| format!("{id:?}").contains("occurrence-text-"))
                })
                .map(|p| {
                    let row = all
                        .iter()
                        .filter(|r| r.label().is_some_and(|l| l.starts_with("Open ")))
                        .find(|r| p.path().starts_with(r.path()))
                        .expect("a preview's row");
                    (p.bounds(), row.bounds())
                })
                .collect::<Vec<_>>()
        })
        .unwrap();
    assert!(!rows.is_empty());
    for (preview, row) in rows {
        assert!(
            preview.left() > row.left() && preview.right() < row.right(),
            "preview {preview:?} overflows its row {row:?}"
        );
    }

    // Clicking the dative filters Occurrences to Luke 2:52 and Ephesians 2:8.
    click_label(cx, &o, dative);
    let s = shown(cx, &o);
    assert!(
        find(&s, "2 occurrences in 2 Verses of the TAGNT").is_some(),
        "{:?}",
        texts(&s)
    );
    assert!(find(&s, "Form: noun, dat. fem. sing.").is_some());
    assert!(has_label(cx, &o, "Form: noun, dat. fem. sing."));
    for verse in ["Luke 2:52", "Eph 2:8"] {
        assert!(find(&s, verse).is_some(), "no {verse}: {:?}", texts(&s));
    }
    for hidden in [
        "Luke 1:30",
        "Luke 2:40",
        "John 1:14",
        "Acts 2:47",
        "Rom 1:5",
        "John",
    ] {
        assert!(find(&s, hidden).is_none(), "{hidden} still listed");
    }
    // Clicking it again shows every form.
    click_label(cx, &o, dative);
    assert!(find(&shown(cx, &o), "Luke 1:30").is_some());

    // A rendering opens Search for its Verses in the KJV.
    click_label(cx, &o, "favour ×3");
    let (query, bibles) = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        let search = ws
            .tabs()
            .find(|t| t.kind == TabKind::Tool(obs_engine::Tool::Search))
            .map(|t| t.id)
            .expect("a Search Tab");
        let st = s.session().search_tab(search).unwrap();
        (st.query.clone(), st.bibles.clone())
    });
    assert_eq!(query, "strong:G5485 \"favour\"");
    assert_eq!(bibles.as_deref(), Some(&["kjv-grace".to_string()][..]));
    close(cx, o);
}

/// Click the element labelled `label` whose path has `scope` in it (the first, top to bottom).
fn click_in(cx: &mut TestAppContext, o: &Open, scope: &str, label: &str) {
    let at = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some(label) && format!("{:?}", e.path()).contains(scope))
                .unwrap_or_else(|| panic!("no {label:?} in {scope}"))
                .bounds()
                .center()
        })
        .unwrap();
    click_at(cx, o, at, Modifiers::default());
}

/// Word Study `tab`'s section headers, top to bottom, by title.
fn headers(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Vec<String> {
    let mine = format!("section-{}-", tab.0);
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .filter(|e| format!("{:?}", e.path()).contains(&mine))
            .filter_map(|e| {
                let l = e.label()?;
                let title = l
                    .strip_suffix(" section, expanded")
                    .or_else(|| l.strip_suffix(" section, collapsed"))?;
                Some((e.bounds().top(), title.to_string()))
            })
            .collect::<Vec<_>>()
    })
    .unwrap()
    .into_iter()
    .map(|(_, t)| t)
    .collect()
}

/// `guide_tests.rs::arrangement_changes_apply_to_every_passage_guide_and_persist_across_restarts`
/// on two Word Studies (the Passage Guide's sections come with #391): dragging a header moves
/// its section in both; a click collapses it in both; its × hides it, Show brings it back, the
/// ⋯ menu's Reset arrangement puts the default order back, and a relaunch keeps it.
#[gpui_kit::test]
fn word_study_arrangement_changes_apply_to_every_word_study(cx: &mut TestAppContext) {
    let o = setup(cx, "ws-arrangement");
    let first = open_word_study(cx, &o);
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": first.0, "text": "H1254A" }),
    );
    let default = ["Lexicon entries", "Translated as", "Occurrences", "Forms"];
    assert_eq!(headers(cx, &o, first), default);
    // Drag Translated as above Lexicon entries.
    let at = |cx: &mut TestAppContext, label: &str| {
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window.find_by_label(label).bounds().center()
        })
        .unwrap()
    };
    let from = at(cx, "Translated as section, expanded");
    let to = at(cx, "Lexicon entries section, expanded") - point(px(0.0), px(10.0));
    cx.update_window(o.handle, |_, window, cx| {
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
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            let p = point(from.x, from.y + (to.y - from.y) * t);
            window.dispatch_event(
                MouseMoveEvent {
                    position: p,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        }
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: to,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    frames(cx, &o, 2);
    let moved = ["Translated as", "Lexicon entries", "Occurrences", "Forms"];
    assert_eq!(headers(cx, &o, first), moved);
    // The arrangement is per kind of Guide: a second Word Study has it too.
    let second = open_word_study(cx, &o);
    run(cx, &o, "tab.go", json!({ "tab": second.0, "text": "G26" }));
    assert_eq!(headers(cx, &o, second), moved);
    // A click on a header collapses its section, in every Word Study.
    let in_first = format!("-{}-", first.0);
    click_in(cx, &o, &in_first, "Translated as section, expanded");
    for tab in [first, second] {
        let scope = format!("section-{}-", tab.0);
        click_in(cx, &o, &scope, "Translated as section, collapsed");
        click_in(cx, &o, &scope, "Translated as section, expanded");
    }
    // Each click toggled it in both: it is collapsed. Enter on the header (it has the
    // keyboard after the click) expands it again.
    assert!(has_label(cx, &o, "Translated as section, collapsed"));
    cx.update_window(o.handle, |_, window, cx| window.press("enter", cx))
        .unwrap();
    frames(cx, &o, 2);
    let arrangement = o
        .shell
        .read_with(cx, |s, _| s.session().guides.arrangement(Guide::WordStudy));
    assert!(!arrangement.sections[0].collapsed, "{arrangement:?}");
    // Its × hides it; Show brings it back.
    click_in(cx, &o, &in_first, "Hide Translated as");
    assert_eq!(
        headers(cx, &o, first),
        ["Lexicon entries", "Occurrences", "Forms"]
    );
    assert_eq!(
        headers(cx, &o, second),
        ["Lexicon entries", "Occurrences", "Forms"]
    );
    click_in(cx, &o, &in_first, "Show Translated as");
    assert_eq!(headers(cx, &o, first), moved);
    // The ⋯ menu lists the sections under "Sections" (#390 review N6); a section's check item
    // hides it in every Word Study.
    click_in(cx, &o, "", "More for Word Study");
    assert!(has_label(cx, &o, "Forms"), "{:?}", labels(cx, &o));
    assert!(has_label(cx, &o, obs_ui_gpui::guide::SECTIONS));
    click_label(cx, &o, "Forms");
    let hidden = ["Translated as", "Lexicon entries", "Occurrences"];
    assert_eq!(headers(cx, &o, first), hidden);
    assert_eq!(headers(cx, &o, second), hidden);
    click_in(cx, &o, "", "More for Word Study");
    let checked = cx
        .update_window(o.handle, |_, window, _| {
            window.find_by_label("Forms").checked()
        })
        .unwrap();
    assert_eq!(checked, Some(false), "Forms unchecked once hidden");
    // Reset arrangement says what it does, and puts the default back.
    let reset = obs_ui_gpui::guide::RESET_ARRANGEMENT;
    let at = bounds_of(cx, &o, reset).center();
    let tips = tooltips_at(cx, &o, at);
    assert!(
        tips.iter()
            .any(|t| t == obs_ui_gpui::guide::RESET_ARRANGEMENT_TIP),
        "{tips:?}"
    );
    click_label(cx, &o, reset);
    assert_eq!(headers(cx, &o, first), default);
    assert_eq!(headers(cx, &o, second), default);
    // The arrangement is kept in the User database: a relaunch shows it.
    run(
        cx,
        &o,
        "guide.move_section",
        json!({ "guide": "word_study", "section": "forms", "to": 0 }),
    );
    let Open { handle, shell, lab } = o;
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let session = support::reopen(&lab);
    let (handle, shell) = cx.update(|cx| {
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(
                px(obs_ui_gpui::tokens::WINDOW_WIDTH),
                px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let o = Open { handle, shell, lab };
    frames(cx, &o, 2);
    let again = open_word_study(cx, &o);
    run(cx, &o, "tab.go", json!({ "tab": again.0, "text": "G26" }));
    assert_eq!(
        headers(cx, &o, again),
        ["Forms", "Lexicon entries", "Translated as", "Occurrences"]
    );
    close(cx, o);
}

/// The chooser's Cancel and Esc go back to the number shown before (the egui `chooser_page`).
#[gpui_kit::test]
fn the_chooser_goes_back_with_cancel_or_esc(cx: &mut TestAppContext) {
    let o = setup(cx, "ws-cancel");
    let tab = open_word_study(cx, &o);
    type_in_box(cx, &o, "G26");
    type_in_box(cx, &o, "love");
    until(cx, &o, "the chooser", |s| find(s, "G5368").is_some());
    click_label(cx, &o, "Cancel");
    let choosing = o
        .shell
        .read_with(cx, |s, _| s.session().word_study.choosing(tab).is_some());
    assert!(!choosing);
    assert_eq!(key_of(cx, &o, tab), Some(Key::StrongsNumber(n("G26"))));
    type_in_box(cx, &o, "love");
    until(cx, &o, "the chooser", |s| find(s, "G5368").is_some());
    cx.update_window(o.handle, |_, window, cx| window.press("escape", cx))
        .unwrap();
    frames(cx, &o, 2);
    let choosing = o
        .shell
        .read_with(cx, |s, _| s.session().word_study.choosing(tab).is_some());
    assert!(!choosing, "Esc goes back");
    assert_eq!(box_text(cx, &o), "G26");
    close(cx, o);
}

// ---------------------------------------------------------------------------------------
// The Word Study's empty states (#135): the egui `missing_resource_tests.rs` tests of the
// Word Study, checking what each button opens in the engine (the Get Resources and Starter
// library Tabs and the Import… window are #389's; the state is `crate::missing`'s).

const ADD_STARTER: &str = obs_ui_gpui::library::ADD_STARTER;
const IMPORT: &str = obs_ui_gpui::missing::IMPORT_FILE;

/// Where the element labelled `label` is under `section`'s header in Word Study `tab` (above
/// the next section's).
fn in_section(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
    section: obs_engine::GuideSection,
    label: &str,
) -> Option<Point<Pixels>> {
    let mine = format!("-{}-", tab.0);
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        let elements = window.elements();
        let headers: Vec<(String, Bounds<Pixels>)> = elements
            .iter()
            .filter(|e| format!("{:?}", e.path()).contains(&format!("section{mine}")))
            .filter_map(|e| {
                let l = e.label()?;
                let t = l
                    .strip_suffix(" section, expanded")
                    .or_else(|| l.strip_suffix(" section, collapsed"))?;
                Some((t.to_string(), e.bounds()))
            })
            .collect();
        let (_, header) = headers.iter().find(|(t, _)| t == section.title())?;
        let next = headers
            .iter()
            .map(|(_, b)| b.top())
            .filter(|top| *top > header.bottom())
            .fold(px(f32::MAX), |a, b| if b < a { b } else { a });
        elements
            .iter()
            .find(|e| {
                e.label() == Some(label)
                    && format!("{:?}", e.path()).contains(&mine)
                    && e.bounds().center().y > header.bottom()
                    && e.bounds().center().y < next
            })
            .map(|e| e.bounds().center())
    })
    .unwrap()
}

/// The open Tab of `kind`, if any.
fn tab_of(cx: &mut TestAppContext, o: &Open, kind: &TabKind) -> Option<TabId> {
    o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs())
            .find(|t| &t.kind == kind)
            .map(|t| t.id)
    })
}

/// Click `label` under `section`, check it opened Get Resources at `filter`, and close that.
fn expect_get_resources(
    cx: &mut TestAppContext,
    o: &Open,
    study: TabId,
    section: obs_engine::GuideSection,
    label: &str,
    filter: obs_engine::get_bibles::ResourceFilter,
) {
    let at = in_section(cx, o, study, section, label)
        .unwrap_or_else(|| panic!("no {label:?} under {section:?}: {:?}", labels(cx, o)));
    click_at(cx, o, at, Modifiers::default());
    let tab = tab_of(cx, o, &TabKind::GetBibles).expect("a Get Resources Tab");
    let shown = o
        .shell
        .read_with(cx, |s, _| s.session().get_bibles.filter());
    assert_eq!(shown, filter);
    run(cx, o, "tab.close", json!({ "tab": tab.0 }));
}

/// Click Add the Starter library… under `section`, check it opened the Starter library Tab,
/// and close that.
fn expect_starter_library(
    cx: &mut TestAppContext,
    o: &Open,
    study: TabId,
    section: obs_engine::GuideSection,
) {
    let at = in_section(cx, o, study, section, ADD_STARTER)
        .unwrap_or_else(|| panic!("no Starter button under {section:?}"));
    click_at(cx, o, at, Modifiers::default());
    let tab = tab_of(cx, o, &TabKind::StarterLibrary).expect("a Starter library Tab");
    run(cx, o, "tab.close", json!({ "tab": tab.0 }));
}

/// Click Import a file… under `section`, check it asked for a file (the Import… window, the
/// engine's `PickImport`), and close that window (the egui `expect_import`).
fn expect_import(
    cx: &mut TestAppContext,
    o: &Open,
    study: TabId,
    section: obs_engine::GuideSection,
) {
    let at = in_section(cx, o, study, section, IMPORT)
        .unwrap_or_else(|| panic!("no {IMPORT:?} under {section:?}"));
    click_at(cx, o, at, Modifiers::default());
    let asked = |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.library_ui().pick_import);
    assert!(asked(cx), "Import a file… did not ask for a file");
    click_label(cx, o, "Cancel");
    assert!(!asked(cx), "the Import… window stayed open");
}

/// Ports `missing_resource_tests.rs::every_word_study_section_empty_state_has_a_working_action`:
/// with an empty Library, each section's empty state offers Get Resources at its filter, the
/// Starter library and Import a file…, each doing what it says.
#[gpui_kit::test]
fn every_word_study_section_empty_state_has_a_working_action(cx: &mut TestAppContext) {
    use obs_engine::GuideSection::*;
    use obs_engine::get_bibles::ResourceFilter;
    use obs_model::ResourceType;
    let o = setup_with(cx, "ws-empty-library", &[]);
    let study = TabId(
        run(
            cx,
            &o,
            "guide.word_study",
            json!({ "strongs": "G26", "split": true }),
        )["tab"]
            .as_u64()
            .unwrap(),
    );
    // Forms starts collapsed: expand it to see its empty state.
    run(
        cx,
        &o,
        "guide.collapse_section",
        json!({ "guide": "word_study", "section": "forms", "collapsed": false }),
    );
    for _ in 0..200 {
        let all = [LexiconEntries, TranslatedAs, Occurrences, Forms]
            .iter()
            .all(|s| in_section(cx, &o, study, *s, ADD_STARTER).is_some());
        if all {
            break;
        }
        step(cx, &o);
    }
    for section in [LexiconEntries, TranslatedAs, Occurrences, Forms] {
        assert!(
            in_section(cx, &o, study, section, IMPORT).is_some(),
            "no {IMPORT:?} under {section:?}: {:?}",
            labels(cx, &o)
        );
    }
    let types = |t| ResourceFilter::Type(t);
    expect_get_resources(
        cx,
        &o,
        study,
        LexiconEntries,
        "Get Lexicons…",
        types(ResourceType::Lexicon),
    );
    expect_get_resources(
        cx,
        &o,
        study,
        TranslatedAs,
        "Get Bibles…",
        types(ResourceType::Bible),
    );
    expect_get_resources(
        cx,
        &o,
        study,
        Occurrences,
        "Get Bibles…",
        types(ResourceType::Bible),
    );
    expect_get_resources(
        cx,
        &o,
        study,
        Forms,
        "Get Hebrew & Greek texts…",
        ResourceFilter::HebrewAndGreek,
    );
    for section in [LexiconEntries, TranslatedAs, Occurrences, Forms] {
        expect_starter_library(cx, &o, study, section);
        expect_import(cx, &o, study, section);
    }
    close(cx, o);
}

/// Ports `missing_resource_tests.rs::no_entry_for_the_number_offers_get_lexicons_only`: the
/// Library has a Lexicon, but none has G26: Get Lexicons, not the Starter library.
#[gpui_kit::test]
fn no_entry_for_the_number_offers_get_lexicons_only(cx: &mut TestAppContext) {
    use obs_engine::GuideSection::LexiconEntries;
    let only_hebrew = obs_engine::testing::lexicon("only-h", "OH", &[("H1", "אָב", "father")]);
    let o = setup_with(cx, "ws-no-entry", &[only_hebrew]);
    let study = TabId(
        run(
            cx,
            &o,
            "guide.word_study",
            json!({ "strongs": "G26", "split": true }),
        )["tab"]
            .as_u64()
            .unwrap(),
    );
    let message = "None in your library: no Lexicon has an entry for this Strong's number.";
    until(cx, &o, "the no-entry state", |s| find(s, message).is_some());
    assert!(in_section(cx, &o, study, LexiconEntries, "Get Lexicons…").is_some());
    assert!(in_section(cx, &o, study, LexiconEntries, ADD_STARTER).is_none());
    assert!(in_section(cx, &o, study, LexiconEntries, IMPORT).is_some());
    close(cx, o);
}

/// Ports `missing_resource_tests.rs::the_word_study_chooser_without_a_tagged_english_bible_offers_one`.
#[gpui_kit::test]
fn the_word_study_chooser_without_a_tagged_english_bible_offers_one(cx: &mut TestAppContext) {
    use obs_engine::get_bibles::ResourceFilter;
    let o = setup_with(cx, "ws-chooser-empty", &[]);
    let study = TabId(
        run(
            cx,
            &o,
            "guide.word_study",
            json!({ "strongs": "G26", "split": true }),
        )["tab"]
            .as_u64()
            .unwrap(),
    );
    run(cx, &o, "tab.go", json!({ "tab": study.0, "text": "love" }));
    until(cx, &o, "the chooser's hint", |s| {
        s.iter().any(|t| {
            t.text
                .starts_with("No English Bible in your library has Strong's numbers")
        })
    });
    click_label(cx, &o, "Get Bibles…");
    let tab = tab_of(cx, &o, &TabKind::GetBibles).expect("a Get Resources Tab");
    let filter = o
        .shell
        .read_with(cx, |s, _| s.session().get_bibles.filter());
    assert_eq!(filter, ResourceFilter::Type(obs_model::ResourceType::Bible));
    run(cx, &o, "tab.close", json!({ "tab": tab.0 }));
    click_label(cx, &o, ADD_STARTER);
    assert!(tab_of(cx, &o, &TabKind::StarterLibrary).is_some());
    close(cx, o);
}

/// Where the scrolled page whose element id names `scope` (`guide-scroll`) was drawn.
fn viewport(cx: &mut TestAppContext, o: &Open, scope: &str) -> Bounds<Pixels> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .find(|e| {
                e.path()
                    .last()
                    .is_some_and(|id| format!("{id:?}").contains(scope))
            })
            .unwrap_or_else(|| panic!("no {scope}"))
            .bounds()
    })
    .unwrap()
}

/// Where the element labelled `label` was drawn.
fn bounds_of(cx: &mut TestAppContext, o: &Open, label: &str) -> Bounds<Pixels> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window.find_by_label(label).bounds()
    })
    .unwrap()
}

fn press(cx: &mut TestAppContext, o: &Open, key: &str) {
    cx.update_window(o.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    frames(cx, o, 3);
}

/// Tab until the element labelled `label` has the keyboard.
fn tab_to(cx: &mut TestAppContext, o: &Open, label: &str) {
    for _ in 0..200 {
        let on = cx
            .update_window(o.handle, |_, window, cx| {
                window.frame(cx);
                window
                    .elements()
                    .into_iter()
                    .any(|e| e.label() == Some(label) && e.focused() == Some(true))
            })
            .unwrap();
        if on {
            frames(cx, o, 3);
            return;
        }
        press(cx, o, "tab");
    }
    panic!("Tab never reached {label}");
}

fn inside(b: Bounds<Pixels>, view: Bounds<Pixels>) -> bool {
    b.top() >= view.top() - px(0.5) && b.bottom() <= view.bottom() + px(0.5)
}

/// #390 review B2 (egui `scroll_focus_into_view`, #182): Tab to a control below the viewport
/// of a long Word Study (H1254A with BDB's entry expanded) scrolls it into view; Page Down
/// from the top brings the Occurrences header into view; Home goes back to the top.
#[gpui_kit::test]
fn the_keyboard_scrolls_the_word_study_and_keeps_the_focus_in_view(cx: &mut TestAppContext) {
    let o = setup(cx, "ws-keys");
    let _tab = open_word_study(cx, &o);
    type_in_box(cx, &o, "H1254A");
    until(cx, &o, "the Lexicon entries", |s| {
        find(s, "Brown-Driver-Briggs").is_some()
    });
    click_label(cx, &o, "Brown-Driver-Briggs, collapsed");
    settle(cx, &o);
    let view = viewport(cx, &o, "guide-scroll");
    let header = "Occurrences section, expanded";
    let show_all = "Show all in Search";
    // BDB's entry pushes Occurrences below the viewport.
    for t in [header, show_all] {
        assert!(
            bounds_of(cx, &o, t).top() > view.bottom(),
            "{t} in view at first"
        );
    }
    // Tab to Show all in Search: the page scrolls it into view.
    tab_to(cx, &o, show_all);
    let b = bounds_of(cx, &o, show_all);
    assert!(inside(b, view), "{show_all} at {b:?}, viewport {view:?}");
    // Home goes back to the top (the focus stays, and is not brought back).
    press(cx, &o, "home");
    assert!(bounds_of(cx, &o, header).top() > view.bottom(), "Home");
    // Page Down from the top: the Occurrences header comes into view.
    press(cx, &o, "pagedown");
    let b = bounds_of(cx, &o, header);
    assert!(
        inside(b, view),
        "{header} at {b:?} after Page Down, viewport {view:?}"
    );
    // Page Up goes back; End shows the bottom.
    press(cx, &o, "pageup");
    assert!(bounds_of(cx, &o, header).top() > view.bottom(), "Page Up");
    press(cx, &o, "end");
    let b = bounds_of(cx, &o, show_all);
    assert!(inside(b, view), "{show_all} at {b:?} after End");
    close(cx, o);
}

/// The tooltips shown where the pointer rests at `at` (as `chrome.rs`'s).
fn tooltips_at(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>) -> Vec<String> {
    cx.update_window(o.handle, |_, window, cx| window.pointer_move(at, cx))
        .unwrap();
    cx.executor().advance_clock(Duration::from_secs(2));
    frames(cx, o, 3);
    cx.update_window(o.handle, |_, window, _| {
        (window.find_all_by_role(gpui_kit::Role::Tooltip).into_iter())
            .filter_map(|t| t.label().map(str::to_string))
            .collect()
    })
    .unwrap()
}

/// #390 review N6 (the egui guide page's drag): Esc while a section header is dragged cancels
/// the drag, and letting go of the button then moves nothing.
#[gpui_kit::test]
fn esc_cancels_a_section_headers_drag(cx: &mut TestAppContext) {
    let o = setup(cx, "ws-drag-esc");
    let tab = open_word_study(cx, &o);
    run(cx, &o, "tab.go", json!({ "tab": tab.0, "text": "H1254A" }));
    let default = ["Lexicon entries", "Translated as", "Occurrences", "Forms"];
    assert_eq!(headers(cx, &o, tab), default);
    let from = bounds_of(cx, &o, "Translated as section, expanded").center();
    let to =
        bounds_of(cx, &o, "Lexicon entries section, expanded").center() - point(px(0.0), px(10.0));
    let dragging = cx
        .update_window(o.handle, |_, window, cx| {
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
            for k in 1..=8 {
                let t = k as f32 / 8.0;
                let p = point(from.x, from.y + (to.y - from.y) * t);
                window.dispatch_event(
                    MouseMoveEvent {
                        position: p,
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::default(),
                    }
                    .to_platform_input(),
                    cx,
                );
                window.frame(cx);
            }
            let dragging = cx.has_active_drag();
            window.press("escape", cx);
            window.frame(cx);
            let after_esc = cx.has_active_drag();
            window.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Left,
                    position: to,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
            (dragging, after_esc)
        })
        .unwrap();
    frames(cx, &o, 2);
    assert_eq!(dragging, (true, false), "dragged, then Esc ended the drag");
    assert_eq!(headers(cx, &o, tab), default, "Esc cancelled the drag");
    close(cx, o);
}

/// What window `handle` showed in view in a frame drawn now.
fn shown_in(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        gpui_base::test_support::texts(window)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| t.text().to_string())
            .collect()
    })
    .unwrap()
}

/// A frame of window `handle`, drawn whether or not anything changed.
fn draw(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// #390 on the floating windows (#388): a Word Study floated into a window of its own draws its
/// page there and gets its job results. With both windows drawing, the job events are applied
/// once a tick (a second poll would cancel the jobs its Tab asked for); with only the floating
/// window drawing (a hidden main window draws none), its deferred poll applies them, and its
/// header and Lexicon entries come.
#[gpui_kit::test]
fn a_floated_word_study_gets_its_sections_in_its_window(cx: &mut TestAppContext) {
    let o = setup(cx, "ws-floated");
    let _first = open_word_study(cx, &o);
    let tab = open_word_study(cx, &o);
    run(cx, &o, "tab.float", json!({ "tab": tab.0 }));
    frames(cx, &o, 2);
    let f = o.shell.read_with(cx, |s, _| {
        let w = s.floating_windows()[0];
        s.floating_window(w).expect("its window is open")
    });
    shown_in(cx, f);
    run(cx, &o, "tab.go", json!({ "tab": tab.0, "text": "H1254A" }));
    shown_in(cx, f);
    assert!(
        o.shell.read_with(cx, |s, _| {
            s.session().word_study.is_busy() || s.session().guides.is_busy()
        }),
        "the floated Word Study waits on its jobs"
    );
    for tick in 0..5 {
        let before = obs_ui_gpui::job_polls();
        cx.executor().advance_clock(Duration::from_millis(16));
        draw(cx, o.handle);
        draw(cx, f);
        assert_eq!(
            obs_ui_gpui::job_polls() - before,
            1,
            "tick {tick} applied the job events more than once"
        );
    }
    let bdb = "Brown-Driver-Briggs";
    let polls = obs_ui_gpui::job_polls();
    let mut s = Vec::new();
    for _ in 0..600 {
        o.shell.read_with(cx, |s, _| s.session().jobs().pump(16));
        cx.executor().advance_clock(Duration::from_millis(200));
        s = shown_in(cx, f);
        if s.iter().any(|t| t == bdb) && s.iter().any(|t| t == "3 occurrences in HOT") {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        obs_ui_gpui::job_polls() > polls,
        "the job events were applied"
    );
    assert!(s.iter().any(|t| t == bdb), "{s:?}");
    assert!(s.iter().any(|t| t == "3 occurrences in HOT"), "{s:?}");
    let _ = cx.update_window(f, |_, window, _| window.remove_window());
    close(cx, o);
}

/// #507 review: the chooser's list has egui's scroll bar (its `ScrollArea`), in a window short
/// enough that the numbers the KJV renders "love" overflow it.
#[gpui_kit::test]
fn the_chooser_has_eguis_scroll_bar(cx: &mut TestAppContext) {
    let o = setup(cx, "ws-chooser-bar");
    let tab = open_word_study(cx, &o);
    type_in_box(cx, &o, "love");
    until(cx, &o, "the chooser rows", |s| find(s, "G5368").is_some());
    gpui_kit::VisualTestContext::from_window(o.handle, cx).simulate_resize(size(
        px(obs_ui_gpui::tokens::WINDOW_WIDTH),
        px(CHOOSER_HEIGHT),
    ));
    settle(cx, &o);
    support::scroll_bar::behaves_as_eguis(
        cx,
        o.handle,
        &format!("\"word-chooser-bar\", {}", tab.0),
    );
    close(cx, o);
}

/// A window this tall leaves a chooser's few rows less room than they take.
const CHOOSER_HEIGHT: f32 = 300.0;

/// New (#137: egui's `zoom_factor` draws the whole window's points larger, the Word Study's
/// Lexicon entries with them; `text_size_tests::interface_size_scales_the_chrome_survives_a_restart_and_text_keys_never_change_it`
/// checks the zoom): at Larger an entry's lines are laid out at the Text size times the zoom.
#[gpui_kit::test]
fn the_interface_size_scales_the_word_study_text(cx: &mut TestAppContext) {
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let o = setup(cx, "ws-interface-size");
    open_word_study(cx, &o);
    type_in_box(cx, &o, "H1254A");
    until(cx, &o, "the Lexicon entries", |s| {
        find(s, "Brown-Driver-Briggs").is_some()
    });
    let line = |cx: &mut TestAppContext| {
        settle(cx, &o);
        support::shortest_snippet()
    };
    let before = line(cx);
    assert!(before < 100.0, "a line of an entry: {before}");
    run(cx, &o, "view.interface_size", json!({ "value": "larger" }));
    support::near_scaled(line(cx), before * zoom, "a line of an entry");
    close(cx, o);
}
