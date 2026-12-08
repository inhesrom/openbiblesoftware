//! The engine's moves into a Resource Tab's text on GPUI (#436): a Library search hit opens
//! scrolled to its paragraph (#60), a Text-range anchor followed is brought into view (#64),
//! Back and Forward return to the unit each history entry showed (#176), and a Tab reopened
//! from Recently closed starts where it was scrolled (#214). Each test names the egui (or
//! engine) test it ports; Back across a parallel switch is in `tests/gpui/parallel_resources.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, ScrollDelta,
    ScrollEvent, TestAppContext, TouchPhase, point, px, size,
};
use obs_engine::{Session, TabId, TabKind};
use obs_model::{
    Key, KeyScheme, Manifest, Resource, ResourceBuilder, ResourceType, UnitId, UnitKind,
};
use obs_reading::view::TextAnchor;
use obs_scripture::{Book, Passage, Verse};
use obs_ui_gpui::Shell;
use obs_ui_gpui::reading::Flash;
use serde_json::json;
use support::Driver;

fn open(
    cx: &mut TestAppContext,
    name: &str,
    extra: &[Resource],
) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (mut session, lab) = support::session(name);
    for r in extra {
        support::add_resource(&mut session, &lab, r);
    }
    let (handle, shell) = open_window(cx, session);
    (handle, shell, lab)
}

/// A main window over `session`, motion reduced.
fn open_window(cx: &mut TestAppContext, mut session: Session) -> (AnyWindowHandle, Entity<Shell>) {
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
    frame(cx, handle);
    (handle, shell)
}

/// Close the window, keeping the Lab (a restart opens it again).
fn close_window(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: Entity<Shell>) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
) {
    close_window(cx, handle, shell);
    drop(lab);
}

fn frame(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.frame(cx))
        .unwrap();
    cx.run_until_parked();
}

/// Frames until every shown pane's layouts and follows are done (the egui tests' `settle_all`).
/// A pane not shown (its Tab behind another in its Panel) is not waited for: it draws nothing,
/// so the layouts it asked for before it was hidden, and a follow, wait until it shows.
fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    for _ in 0..400 {
        frame(cx, handle);
        let busy = cx.update(|cx| {
            let s = shell.read(cx);
            let ws = &s.session().workspace;
            ws.tabs().any(|t| {
                let shown = ws.panel_of(t.id).and_then(|p| ws.active_in(p)) == Some(t.id);
                shown
                    && s.pane(t.id).is_some_and(|p| {
                        let view = p.read(cx).view();
                        view.has_pending() || view.is_following() || view.is_gliding()
                    })
            })
        });
        if !busy {
            frame(cx, handle);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the panes never settled");
}

/// Run command `id`; its result.
fn run(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    id: &str,
    params: serde_json::Value,
) -> Option<serde_json::Value> {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            cx.notify();
            s.run(id, &params)
        })
    })
}

/// Open Resource `id` in a Tab: in a Panel of its own when `split`.
fn open_tab(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str, split: bool) -> TabId {
    run(
        cx,
        shell,
        "resource.open",
        json!({ "id": id, "split": split }),
    )
    .and_then(|v| v["tab"].as_u64())
    .map(TabId)
    .unwrap_or_else(|| panic!("{id} did not open"))
}

fn go(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
    text: &str,
) {
    run(cx, shell, "tab.go", json!({ "tab": tab.0, "text": text }));
    settle(cx, handle, shell);
}

fn ge(chapter: u16, verse: u16) -> Verse {
    Verse::new(Book::Genesis, chapter, verse)
}

/// Run `f` on Tab `tab`'s pane's view.
fn with_view<R>(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    tab: TabId,
    f: impl FnOnce(&mut obs_reading::ReadingView) -> R,
) -> R {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).expect("the Tab's pane").clone();
        pane.update(cx, |p, _| f(p.view_mut()))
    })
}

/// The Tab's location, as the engine has it.
fn location(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tab(tab).unwrap().history.current()
    })
}

/// The unit at the top of Tab `tab`'s pane, by its id.
fn shown_unit(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> String {
    with_view(cx, shell, tab, |view| {
        let unit = view.top_unit().unwrap();
        view.doc.units[unit].id.to_string()
    })
}

fn tab_titled(cx: &mut TestAppContext, shell: &Entity<Shell>, title: &str) -> TabId {
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs()
            .find(|t| t.title == title)
            .map(|t| t.id)
            .unwrap_or_else(|| panic!("no Tab {title}"))
    })
}

/// What Tab `tab`'s pane flashes, while it does.
fn flashing(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<Flash> {
    cx.update(|cx| shell.read(cx).pane(tab)?.read(cx).flashing().cloned())
}

/// The pane's height, as last drawn.
fn pane_height(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> f32 {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).unwrap().read(cx);
        f32::from(pane.bounds().size.height)
    })
}

// ------------------------------------------------------------------------------ #60, #64

/// The TCC's Gen 15 section, the covenant paragraph's range in it and the section's Key: the
/// Library search hit for "furnace" (the engine's `open_library_hit` reads these off the hit).
fn furnace_hit() -> (UnitId, std::ops::Range<u32>, Key) {
    let tcc = obs_engine::testing::study::tcc();
    let unit = tcc
        .units
        .iter()
        .find(|u| u.text.contains("furnace"))
        .unwrap();
    let start = unit
        .text
        .find(obs_engine::testing::study::GEN15_COVENANT)
        .unwrap();
    let end = start + obs_engine::testing::study::GEN15_COVENANT.len();
    let key = Key::Passage(Passage::new(ge(15, 1), ge(15, 21)).unwrap());
    (unit.id.clone(), start as u32..end as u32, key)
}

/// Port of search_tests `clicking_a_library_hit_opens_its_unit_scrolled_to_the_paragraph`,
/// the reading side: the hit opens the TCC in a new Tab at the unit's Key and moves it to the
/// paragraph (`Workspace::navigate_text`, as the engine's `open_library_hit` does; the Search
/// Tool that clicks it is #394). The Tab shows the hit's unit at the top, with the paragraph
/// at the top of the pane and the unit's heading and first paragraphs above it. Again, in the
/// same Tab, from elsewhere in the Commentary.
#[gpui_kit::test]
fn clicking_a_library_hit_opens_its_unit_scrolled_to_the_paragraph(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "jump-library-hit", &[obs_engine::testing::study::tcc()]);
    let (unit, range, key) = furnace_hit();
    let tcc = open_tab(cx, &shell, "tcc", false);
    for _ in 0..2 {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let ws = &mut s.session_mut().workspace;
                ws.focus(tcc);
                ws.navigate_text(tcc, unit.clone(), range.clone(), Some(key.clone()));
                cx.notify();
            })
        });
        settle(cx, handle, &shell);
        assert_eq!(location(cx, &shell, tcc), Some(ge(15, 1)));
        let height = pane_height(cx, &shell, tcc);
        let (top_unit, at, unit_start, i) = with_view(cx, &shell, tcc, |view| {
            let i = view.doc.units.iter().position(|u| u.id == unit).unwrap();
            (
                view.top_unit(),
                view.text_top(i, range.start as usize, height),
                view.text_top(i, 0, height),
                i,
            )
        });
        // The opened Tab shows the hit's unit at the top…
        assert_eq!(top_unit, Some(i));
        // …with the paragraph scrolled to the top of the view, the unit's heading and its
        // first paragraphs above it.
        let at = at.expect("the paragraph is in view");
        assert!((0.0..=4.0).contains(&at), "paragraph drawn at {at}");
        assert!(unit_start.is_none());
        // The paragraph flashes, as the egui Shell's `Flash::Text`.
        let paragraph = range.start as usize..range.end as usize;
        assert_eq!(
            flashing(cx, &shell, tcc),
            Some(Flash::Text {
                unit: i,
                range: paragraph
            })
        );
        // Somewhere else before the second time.
        go(cx, handle, &shell, tcc, "Gen 9:8");
    }
    let tabs = cx.update(|cx| {
        (shell.read(cx).session().workspace.tabs())
            .filter(|t| t.kind == TabKind::Resource("tcc".into()))
            .count()
    });
    assert_eq!(tabs, 1);
    close(cx, handle, shell, lab);
}

/// Port of the engine's notes_tests `following_a_text_range_anchor_reveals_it_in_its_resource`,
/// on the pane (the egui Notes Tool tests follow Passage anchors only): a Note anchored to a
/// Text range in the TCC, followed (`notes.follow`), brings its text to the top of the TCC's
/// pane (`Effect::RevealText`), in a new Tab and again in that Tab once it has moved away.
#[gpui_kit::test]
fn following_a_text_range_anchor_reveals_it_in_its_resource(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "jump-reveal", &[obs_engine::testing::study::tcc()]);
    let (unit, range, _) = furnace_hit();
    let tcc = obs_engine::testing::study::tcc();
    let text = &tcc.units.iter().find(|u| u.id == unit).unwrap().text;
    let at = text.find("furnace").unwrap();
    let id = cx.update(|cx| {
        shell.update(cx, |s, _| {
            let session = s.session_mut();
            let now = obs_store::annotation::now_ms();
            let a = obs_engine::Annotation {
                id: obs_store::annotation::new_id_at(now),
                notebook_id: session.default_notebook().unwrap().id,
                content: obs_engine::Content::Highlight {
                    style: "blue".into(),
                },
                anchor: Some(obs_engine::Anchor::TextRange {
                    range: obs_engine::TextRange {
                        resource_id: "tcc".into(),
                        unit: unit.clone(),
                        start: at as u32,
                        end: (at + 7) as u32,
                        quote: "furnace".into(),
                        prefix: String::new(),
                        suffix: String::new(),
                        content_hash: "sha256:x".into(),
                        native_ref: None,
                        whole_verses: false,
                        orphaned: false,
                        checked_hash: None,
                    },
                }),
                created_at: now,
                modified_at: now,
            };
            let user = session.user.as_ref().unwrap();
            user.apply_changes(&[obs_engine::Change::insert(obs_engine::Row::Annotation(
                a.clone(),
            ))])
            .unwrap();
            a.id
        })
    });
    let mut opened = None;
    for via in ["new", "tab"] {
        let out = run(cx, &shell, "notes.follow", json!({ "id": id })).unwrap();
        assert_eq!(out["via"], via);
        let tab = TabId(out["tab"].as_u64().unwrap());
        assert_eq!(*opened.get_or_insert(tab), tab, "the same Tab");
        settle(cx, handle, &shell);
        let height = pane_height(cx, &shell, tab);
        let top = with_view(cx, &shell, tab, |view| {
            let i = view.doc.units.iter().position(|u| u.id == unit).unwrap();
            view.text_top(i, at, height)
        });
        let top = top.expect("the anchored text is in view");
        assert!(top.abs() < 0.5, "its line is at the top: {top}");
        // The covenant paragraph holds it: the text before is above the pane.
        let above = with_view(cx, &shell, tab, |view| {
            let i = view.doc.units.iter().position(|u| u.id == unit).unwrap();
            view.text_top(i, range.start as usize - 2, height)
        });
        assert!(above.is_none(), "{above:?}");
        // The Verse holding the anchor flashes, as in egui.
        let verse = with_view(cx, &shell, tab, |view| {
            let i = view.doc.units.iter().position(|u| u.id == unit).unwrap();
            view.doc.verse_containing(i, at)
        });
        assert!(verse.is_some());
        assert_eq!(flashing(cx, &shell, tab), verse.map(Flash::Verse));
        go(cx, handle, &shell, tab, "Gen 9:8");
    }
    close(cx, handle, shell, lab);
}

// ----------------------------------------------------------------------------------- #176

fn prose(b: &mut ResourceBuilder, id: &UnitId, kind: UnitKind, title: &str, text: &str) {
    b.add_unit(id.clone(), kind, Some(title.into()), text.into());
    b.add_span(
        id,
        0..text.len(),
        obs_model::SpanKind::Para {
            style: obs_model::ParaStyle::Prose,
        },
    );
}

/// The egui contents_pane_tests' `commentary`: a Commentary in two volumes, with a book
/// introduction keyed by the whole of Genesis and a first section starting where it does, at
/// Gen 1:1.
fn commentary() -> Resource {
    let mut m = Manifest::new(
        "test-mhc",
        "Test Commentary in Volumes",
        "TMH",
        ResourceType::Commentary,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    let long = "Commentary prose. ".repeat(120);
    for (id, start, end, text) in [
        (
            "Gen.1.1-Gen.50.26.book-intro",
            ge(1, 1),
            ge(50, 26),
            "Genesis is the book of beginnings.",
        ),
        (
            "Gen.1.1-Gen.1.2",
            ge(1, 1),
            ge(1, 2),
            "The creation of heaven and earth.",
        ),
        ("Gen.31.50-Gen.31.54", ge(31, 50), ge(31, 54), long.as_str()),
        ("Gen.32.5-Gen.32.9", ge(32, 5), ge(32, 9), long.as_str()),
        (
            "Matt.1.1-Matt.1.17",
            Verse::new(Book::Matthew, 1, 1),
            Verse::new(Book::Matthew, 1, 17),
            "The genealogy.",
        ),
    ] {
        let unit = UnitId::new(id).unwrap();
        let passage = Passage::new(start, end).unwrap();
        prose(&mut b, &unit, UnitKind::Section, &passage.to_string(), text);
        b.add_key(Key::Passage(passage), &unit, None, false);
    }
    b.set_volume(Book::Genesis, "Volume 1");
    b.set_volume(Book::Matthew, "Volume 5");
    b.build().unwrap()
}

/// The egui contents_pane_tests' `other_commentary`: parallel to [`commentary`], with no book
/// introductions.
fn other_commentary() -> Resource {
    let mut m = Manifest::new(
        "test-jfb",
        "Test Commentary Without Introductions",
        "TJF",
        ResourceType::Commentary,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    for (id, start, end) in [
        ("Gen.1.1-Gen.1.5", ge(1, 1), ge(1, 5)),
        ("Gen.31.50-Gen.31.55", ge(31, 50), ge(31, 55)),
    ] {
        let unit = UnitId::new(id).unwrap();
        let passage = Passage::new(start, end).unwrap();
        let text = "Other commentary prose. ".repeat(60);
        prose(
            &mut b,
            &unit,
            UnitKind::Section,
            &passage.to_string(),
            &text,
        );
        b.add_key(Key::Passage(passage), &unit, None, false);
    }
    b.build().unwrap()
}

/// The egui contents_pane_tests' `abel_dictionaries`: a Dictionary with two entries under the
/// headword Abel, and a parallel one with one.
fn abel_dictionaries() -> (Resource, Resource) {
    let dictionary = |id: &str, units: &[&str]| {
        let mut m = Manifest::new(id, id, id, ResourceType::Dictionary, "en");
        m.key_schemes = vec![KeyScheme::Headword];
        m.license = "CC0-1.0".into();
        let mut b = ResourceBuilder::new(m);
        for (unit, headword) in units.iter().map(|u| (*u, u.trim_end_matches("-2"))) {
            let unit = UnitId::new(unit).unwrap();
            let text = format!("{headword}. {}", "An entry of the dictionary. ".repeat(30));
            prose(&mut b, &unit, UnitKind::Entry, headword, &text);
            b.add_key(Key::Headword(headword.into()), &unit, None, false);
        }
        b.build().unwrap()
    };
    (
        dictionary("test-two-abels", &["Aaron", "Abel", "Abel-2", "Adam"]),
        dictionary("test-one-abel", &["Aaron", "Abel", "Adam"]),
    )
}

/// One user action in a history scenario.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// Go to a line of the Tab's Contents, by its label (the egui test clicks it in the
    /// Contents pane, which comes with its ticket).
    Click(&'static str),
    /// Go to the Contents line of a unit (two entries under one headword share a label).
    Line(&'static str),
    /// Turn the mouse wheel over the text (points, up positive) until this unit is at the top.
    Wheel(f32, &'static str),
    /// Another Tab in the Link set goes to a reference; the Tab follows.
    Linked(&'static str),
    /// Switch the Tab to a parallel resource (its header's selector).
    Switch(&'static str),
    Back,
    Forward,
}

const INTRO: &str = "Gen.1.1-Gen.50.26.book-intro";
const FIRST: &str = "Gen.1.1-Gen.1.2";
const GEN_31: &str = "Gen.31.50-Gen.31.54";
const GEN_32: &str = "Gen.32.5-Gen.32.9";
const OTHER: &str = "Gen.1.1-Gen.1.5";

/// The Contents of Tab `tab`'s Resource, built as the egui Contents pane builds it.
fn contents_of(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    tab: TabId,
) -> obs_engine::contents::Contents {
    let doc = with_view(cx, shell, tab, |view| Arc::clone(&view.doc));
    obs_engine::contents::Contents::build(
        doc.manifest.resource_type,
        &doc.verses,
        &doc.units,
        &doc.navigation,
        &doc.volumes,
    )
}

/// Go to Contents line `line` of Tab `tab`, as a click on it does.
fn go_to_line(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    tab: TabId,
    contents: &obs_engine::contents::Contents,
    line: usize,
) {
    let target = contents.node(line).target.clone().unwrap();
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            obs_engine::contents::go(&mut s.session_mut().workspace, tab, &target);
            cx.notify();
        })
    });
}

/// Turn the mouse wheel `dy` points (up positive) over Tab `tab`'s pane, then draw a frame.
fn wheel(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
    dy: f32,
) {
    let at = cx.update(|cx| shell.read(cx).pane(tab).unwrap().read(cx).bounds().center());
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(
            ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: Default::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// Port of contents_pane_tests `back_and_forward_return_to_the_unit_each_history_entry_showed`
/// (#176), without the Contents pane's highlighted line (the Contents pane comes with its
/// ticket): Back and Forward go to the text unit each history entry's view showed, though a
/// location alone may show another unit. After each step: the unit at the top of the Tab's
/// pane. Commentary scenarios start at Gen 31:50; Dictionary ones at Aaron.
#[gpui_kit::test]
fn back_and_forward_return_to_the_unit_each_history_entry_showed(cx: &mut TestAppContext) {
    use Step::*;
    type Expect = (Step, &'static str);
    let scenarios: &[(&str, bool, &[Expect])] = &[
        (
            "an introduction and the section sharing its first Verse",
            false,
            &[
                (Click("Introduction"), INTRO),
                (Click("Chapter 1"), FIRST),
                (Back, INTRO),
                (Forward, FIRST),
                (Back, INTRO),
                (Back, GEN_31),
                (Forward, INTRO),
            ],
        ),
        (
            "scrolled from the introduction into the section at the same Verse",
            false,
            &[
                (Click("Introduction"), INTRO),
                (Wheel(-8.0, FIRST), FIRST),
                (Click("Chapter 32"), GEN_32),
                (Back, FIRST),
                (Back, GEN_31),
                (Forward, FIRST),
            ],
        ),
        (
            "the Link set moved to the Verse the introduction starts at",
            false,
            &[
                (Click("Introduction"), INTRO),
                (Linked("Gen 1:1"), FIRST),
                (Click("Chapter 32"), GEN_32),
                (Back, FIRST),
            ],
        ),
        (
            "switched to a parallel Commentary and back",
            false,
            &[
                (Click("Introduction"), INTRO),
                (Switch("test-jfb"), OTHER),
                // Switched back, the Commentary goes to the same Verse: its section there.
                (Switch("test-mhc"), FIRST),
                (Back, OTHER),
                (Back, INTRO),
                (Forward, OTHER),
                (Forward, FIRST),
                (Back, OTHER),
                (Back, INTRO),
                (Back, GEN_31),
            ],
        ),
        (
            "scrolled from a second entry into the first under the same headword",
            true,
            &[
                (Line("Abel-2"), "Abel-2"),
                (Wheel(8.0, "Abel"), "Abel"),
                (Click("Aaron"), "Aaron"),
                (Back, "Abel"),
                (Back, "Aaron"),
                (Forward, "Abel"),
            ],
        ),
        (
            "switched to a parallel Dictionary and back",
            true,
            &[
                (Line("Abel-2"), "Abel-2"),
                (Switch("test-one-abel"), "Abel"),
                // Switched back, the Dictionary shows the entry the headword alone reaches.
                (Switch("test-two-abels"), "Abel"),
                (Back, "Abel"),
                (Back, "Abel-2"),
                (Forward, "Abel"),
                (Forward, "Abel"),
                (Back, "Abel"),
                (Back, "Abel-2"),
            ],
        ),
    ];
    let (two, one) = abel_dictionaries();
    for (n, &(name, dictionary, steps)) in scenarios.iter().enumerate() {
        let (handle, shell, lab) = open(
            cx,
            &format!("jump-unit-{n}"),
            &[
                support::numbered_bible("test-bible", "Test Bible", "TB", false),
                commentary(),
                other_commentary(),
                two.clone(),
                one.clone(),
            ],
        );
        // TB in Link set A, focused, so the Tab opened beside it joins its Link set.
        let tb = open_tab(cx, &shell, "test-bible", false);
        run(cx, &shell, "tab.link", json!({ "tab": tb.0, "set": "A" }));
        cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb)));
        settle(cx, handle, &shell);
        let tab = if dictionary {
            open_tab(cx, &shell, "test-two-abels", true)
        } else {
            go(cx, handle, &shell, tb, "Gen 31:51");
            open_tab(cx, &shell, "test-mhc", true)
        };
        settle(cx, handle, &shell);
        let start = if dictionary { "Aaron" } else { GEN_31 };
        assert_eq!(shown_unit(cx, &shell, tab), start, "{name}");
        for (i, &(step, unit)) in steps.iter().enumerate() {
            let at = format!("{name}, step {i}: {step:?}");
            match step {
                Click(label) => {
                    let contents = contents_of(cx, &shell, tab);
                    let line = (0..contents.len())
                        .find(|&l| contents.node(l).label == label)
                        .unwrap_or_else(|| panic!("{at}: no Contents line {label:?}"));
                    go_to_line(cx, &shell, tab, &contents, line);
                }
                Line(unit) => {
                    let contents = contents_of(cx, &shell, tab);
                    let line = contents.at_unit(&UnitId::new(unit).unwrap()).unwrap();
                    go_to_line(cx, &shell, tab, &contents, line);
                }
                Wheel(dy, until) => {
                    let mut turns = 0;
                    while shown_unit(cx, &shell, tab) != until {
                        wheel(cx, handle, &shell, tab, dy);
                        turns += 1;
                        assert!(
                            turns < 200,
                            "{at}: stuck in {}",
                            shown_unit(cx, &shell, tab)
                        );
                    }
                }
                Linked(text) => {
                    // The other Commentary, opened beside it, joins the Tab's Link set.
                    let other = open_tab(cx, &shell, "test-jfb", true);
                    let set = |cx: &mut TestAppContext, t| {
                        cx.update(|cx| shell.read(cx).session().workspace.tab(t).unwrap().link)
                    };
                    assert_eq!(set(cx, other), set(cx, tab), "{at}");
                    run(
                        cx,
                        &shell,
                        "tab.go",
                        json!({ "tab": other.0, "text": text }),
                    )
                    .unwrap();
                }
                Switch(id) => {
                    run(
                        cx,
                        &shell,
                        "tab.parallel",
                        json!({ "tab": tab.0, "id": id }),
                    )
                    .unwrap();
                }
                Back => {
                    run(cx, &shell, "tab.back", json!({ "tab": tab.0 })).unwrap();
                }
                Forward => {
                    run(cx, &shell, "tab.forward", json!({ "tab": tab.0 })).unwrap();
                }
            }
            settle(cx, handle, &shell);
            assert_eq!(shown_unit(cx, &shell, tab), unit, "{at}");
        }
        close(cx, handle, shell, lab);
    }
}

// ----------------------------------------------------------------------------------- #214

/// Press Reopen closed Tab until it brings back a Tab titled `title`: that Tab.
fn reopened(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    title: &str,
) -> TabId {
    for _ in 0..obs_engine::RECENTLY_CLOSED_LIMIT {
        let open: Vec<TabId> = cx.update(|cx| {
            shell
                .read(cx)
                .session()
                .workspace
                .tabs()
                .map(|t| t.id)
                .collect()
        });
        run(cx, shell, "tab.reopen_closed", json!({}));
        settle(cx, handle, shell);
        let back = cx.update(|cx| {
            (shell.read(cx).session().workspace.tabs())
                .find(|t| !open.contains(&t.id) && t.title == title)
                .map(|t| t.id)
        });
        if let Some(t) = back {
            return t;
        }
    }
    panic!("no {title} in Recently closed");
}

fn anchor(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> TextAnchor {
    with_view(cx, shell, tab, |view| view.text_anchor().unwrap())
}

/// Scroll Tab `tab`'s pane down by `dy` points, as the wheel would (the egui tests' `scroll`).
fn scroll(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
    dy: f32,
) {
    with_view(cx, shell, tab, |view| view.scroll_by(dy));
    cx.update(|cx| shell.update(cx, |_, cx| cx.notify()));
    settle(cx, handle, shell);
}

/// The window and Shell after TB closed: the same, or the app's after a restart.
type AfterClosing = fn(
    &mut TestAppContext,
    AnyWindowHandle,
    Entity<Shell>,
    &support::Lab,
) -> (AnyWindowHandle, Entity<Shell>);

/// What happens between the user closing TB, at Gen 31:10 scrolled into a line, and
/// reopening it.
struct ScrollCase {
    name: &'static str,
    /// Before TB goes to Gen 31:10.
    before: fn(&mut TestAppContext, AnyWindowHandle, &Entity<Shell>, TabId),
    /// After it is closed: the app, which may have been restarted.
    after: AfterClosing,
}

fn nothing(_: &mut TestAppContext, _: AnyWindowHandle, _: &Entity<Shell>, _: TabId) {}

/// Port of recently_closed_tests
/// `a_closed_tab_reopens_scrolled_where_it_closed_whatever_happens_after` (#214): a closing is
/// taken once, as the user closes the Tab, and nothing after changes it: TB reopens at
/// Gen 31:10 with the text that was at the top of its pane still there, as far into its line,
/// however the app got there.
#[gpui_kit::test]
fn a_closed_tab_reopens_scrolled_where_it_closed_whatever_happens_after(cx: &mut TestAppContext) {
    let cases = [
        ScrollCase {
            name: "reopened straight away",
            before: nothing,
            after: |_, h, s, _| (h, s),
        },
        ScrollCase {
            name: "reopened, then closed again before it draws",
            before: nothing,
            after: |cx, h, s, _| {
                let out = run(cx, &s, "tab.reopen_closed", json!({}));
                let back = out.unwrap()["tabs"][0].as_u64().unwrap();
                run(cx, &s, "tab.close", json!({ "tab": back }));
                settle(cx, h, &s);
                (h, s)
            },
        },
        ScrollCase {
            name: "reopened behind its Panel's active Tab, the Panel closed again before TB draws",
            before: nothing,
            after: |cx, h, s, _| {
                let tb = reopened(cx, h, &s, "TB");
                let panel = cx.update(|cx| s.read(cx).session().workspace.panel_of(tb).unwrap());
                run(
                    cx,
                    &s,
                    "resource.open",
                    json!({ "id": "heb-num", "panel": panel.0 }),
                );
                settle(cx, h, &s);
                run(cx, &s, "panel.close", json!({ "tab": tb.0 }));
                settle(cx, h, &s);
                // HNUM comes back active, TB behind it and never drawn; the Panel closes again.
                let hn = reopened(cx, h, &s, "HNUM");
                run(cx, &s, "panel.close", json!({ "tab": hn.0 }));
                settle(cx, h, &s);
                (h, s)
            },
        },
        ScrollCase {
            name: "reopened and drawn where it was, then closed again",
            before: nothing,
            after: |cx, h, s, _| {
                let tb = reopened(cx, h, &s, "TB");
                run(cx, &s, "tab.close", json!({ "tab": tb.0 }));
                settle(cx, h, &s);
                (h, s)
            },
        },
        ScrollCase {
            name: "every Tab closed, then a restart",
            before: nothing,
            after: |cx, h, s, lab| {
                let open: Vec<TabId> = cx.update(|cx| {
                    s.read(cx)
                        .session()
                        .workspace
                        .tabs()
                        .map(|t| t.id)
                        .collect()
                });
                for t in open {
                    run(cx, &s, "tab.close", json!({ "tab": t.0 }));
                    settle(cx, h, &s);
                }
                let left = cx.update(|cx| s.read(cx).session().workspace.tabs().count());
                assert_eq!(left, 0, "every Tab closed");
                cx.update(|cx| s.update(cx, |s, _| s.session_mut().save_last_session().unwrap()));
                close_window(cx, h, s);
                let (h, s) = open_window(cx, support::reopen(lab));
                cx.update(|cx| {
                    s.update(cx, |s, cx| {
                        s.restore_at_launch();
                        cx.notify();
                    })
                });
                settle(cx, h, &s);
                (h, s)
            },
        },
        ScrollCase {
            name: "a Layout giving TB's id to its own TB, then Reset Layout",
            before: |cx, h, s, tb| {
                go(cx, h, s, tb, "Gen 30:20");
                run(cx, s, "layout.save", json!({ "name": "Study" }));
            },
            after: |cx, h, s, _| {
                run(cx, &s, "layout.restore", json!({ "name": "Study" }));
                settle(cx, h, &s);
                let tb = tab_titled(cx, &s, "TB");
                assert_eq!(location(cx, &s, tb), Some(ge(30, 20)));
                scroll(cx, h, &s, tb, 20.0);
                run(cx, &s, "layout.reset", json!({}));
                settle(cx, h, &s);
                (h, s)
            },
        },
    ];
    for (i, case) in cases.into_iter().enumerate() {
        let (handle, shell, lab) = open(
            cx,
            &format!("jump-reopen-{i}"),
            &[
                support::numbered_bible("test-bible", "Test Bible", "TB", false),
                support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
            ],
        );
        let tb = open_tab(cx, &shell, "test-bible", false);
        settle(cx, handle, &shell);
        cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.set_link(tb, None)));
        (case.before)(cx, handle, &shell, tb);
        go(cx, handle, &shell, tb, "Gen 31:10");
        scroll(cx, handle, &shell, tb, 9.0);
        let closed_at = anchor(cx, &shell, tb);
        assert!(closed_at.into > 0.0, "{}: {closed_at:?}", case.name);
        run(cx, &shell, "tab.close", json!({ "tab": tb.0 }));
        settle(cx, handle, &shell);
        let (handle, shell) = (case.after)(cx, handle, shell, &lab);

        let back = reopened(cx, handle, &shell, "TB");
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.session_mut().workspace.focus(back);
                cx.notify();
            })
        });
        settle(cx, handle, &shell);
        assert_eq!(
            location(cx, &shell, back),
            Some(ge(31, 10)),
            "{}",
            case.name
        );
        let top = with_view(cx, &shell, back, |view| {
            (
                view.text_top(closed_at.unit, closed_at.byte, 600.0),
                view.text_anchor(),
            )
        });
        assert_eq!(top.0, Some(-closed_at.into), "{}: {:?}", case.name, top.1);
        close(cx, handle, shell, lab);
    }
}

/// A move into the text of a pane not shown (its Tab behind another in its Panel) waits until
/// the pane is drawn: it lays nothing out while hidden, and lands at once when the Tab shows
/// (ADR 0004 and #19: only a jump's own block, in a frame that draws it).
#[gpui_kit::test]
fn a_jump_into_a_hidden_panes_text_waits_until_it_is_shown(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "jump-hidden", &[obs_engine::testing::study::tcc()]);
    let (unit, range, key) = furnace_hit();
    let tcc = open_tab(cx, &shell, "tcc", false);
    settle(cx, handle, &shell);
    let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(tcc).unwrap());
    run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "bsb", "panel": panel.0 }),
    );
    settle(cx, handle, &shell);
    let shown = cx.update(|cx| shell.read(cx).session().workspace.active_in(panel));
    assert_ne!(shown, Some(tcc), "the TCC's Tab is behind the BSB's");
    let (laid, top) = with_view(cx, &shell, tcc, |view| (view.layouts, view.top_unit()));
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let ws = &mut s.session_mut().workspace;
            ws.navigate_text(tcc, unit.clone(), range.clone(), Some(key.clone()));
            cx.notify();
        })
    });
    settle(cx, handle, &shell);
    let (after, still) = with_view(cx, &shell, tcc, |view| (view.layouts, view.top_unit()));
    assert_eq!(
        (after, still),
        (laid, top),
        "the hidden pane moved or laid text out"
    );
    assert_eq!(
        location(cx, &shell, tcc),
        Some(ge(15, 1)),
        "the Tab is there"
    );
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.session_mut().workspace.focus(tcc);
            cx.notify();
        })
    });
    settle(cx, handle, &shell);
    let height = pane_height(cx, &shell, tcc);
    let at = with_view(cx, &shell, tcc, |view| {
        let i = view.doc.units.iter().position(|u| u.id == unit).unwrap();
        view.text_top(i, range.start as usize, height)
    });
    let at = at.expect("the paragraph is in view once shown");
    assert!((0.0..=4.0).contains(&at), "paragraph drawn at {at}");
    assert_eq!(location(cx, &shell, tcc), Some(ge(15, 1)));
    close(cx, handle, shell, lab);
}

/// Port of recently_closed_tests
/// `a_reopened_tab_not_yet_drawn_shows_where_its_link_set_went_since_not_where_it_closed`
/// (#214): two TBs in one Panel, both in Link set A, the second scrolled a little past
/// Gen 30:20; the Panel closed and brought back, the second behind the first with its scroll
/// position waiting for it to draw. The first goes to Gen 33:5 and the second follows before it
/// is ever drawn: when it is, its text shows Gen 33:5, not the Gen 30 it closed in.
#[gpui_kit::test]
fn a_reopened_tab_not_yet_drawn_shows_where_its_link_set_went_since_not_where_it_closed(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(
        cx,
        "jump-reopen-followed",
        &[support::numbered_bible(
            "test-bible",
            "Test Bible",
            "TB",
            false,
        )],
    );
    let tb = open_tab(cx, &shell, "test-bible", false);
    run(cx, &shell, "tab.link", json!({ "tab": tb.0, "set": "A" }));
    go(cx, handle, &shell, tb, "Gen 30:20");
    let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(tb).unwrap());
    let tb2 = run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "test-bible", "panel": panel.0 }),
    )
    .and_then(|v| v["tab"].as_u64())
    .map(TabId)
    .unwrap();
    settle(cx, handle, &shell);
    run(cx, &shell, "tab.link", json!({ "tab": tb2.0, "set": "A" }));
    go(cx, handle, &shell, tb2, "Gen 30:20");
    scroll(cx, handle, &shell, tb2, 9.0);
    assert!(anchor(cx, &shell, tb2).into > 0.0);
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.session_mut().workspace.focus(tb);
            cx.notify();
        })
    });
    settle(cx, handle, &shell);

    // Close the Panel and bring it back: the first TB active, the second behind it, its scroll
    // position waiting for it to draw.
    run(cx, &shell, "panel.close", json!({ "tab": tb.0 }));
    settle(cx, handle, &shell);
    run(cx, &shell, "tab.reopen_closed", json!({}));
    settle(cx, handle, &shell);
    let (tb, tb2) = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        let tb = ws.focused().unwrap();
        let panel = ws.panel_of(tb).unwrap();
        let tb2 = (ws.tabs())
            .find(|t| t.id != tb && ws.panel_of(t.id) == Some(panel))
            .map(|t| t.id)
            .unwrap();
        (tb, tb2)
    });
    let links = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        (ws.tab(tb).unwrap().link, ws.tab(tb2).unwrap().link)
    });
    assert_eq!(links, (Some('A'), Some('A')));

    // The first TB goes to Gen 33:5; the second follows it before it is ever drawn.
    go(cx, handle, &shell, tb, "Gen 33:5");
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.session_mut().workspace.focus(tb2);
            cx.notify();
        })
    });
    settle(cx, handle, &shell);
    assert_eq!(location(cx, &shell, tb2), Some(ge(33, 5)));
    let shown = with_view(cx, &shell, tb2, |view| {
        let top = view.text_anchor().unwrap();
        view.doc.verse_containing(top.unit, top.byte).unwrap()
    });
    assert!(
        (ge(33, 1)..=ge(33, 5)).contains(&shown),
        "text at the top is {shown}"
    );
    close(cx, handle, shell, lab);
}

/// A move into the text lands in the pane's prepaint, after the Shell asked where the pane is:
/// a next frame comes (the pane asks for one), in which the engine learns where it now is (the
/// unit at its top, #176, and where it is scrolled, #214), with no other input. Only the frames
/// GPUI schedules are drawn.
#[gpui_kit::test]
fn a_jump_that_lands_tells_the_engine_where_the_pane_is_in_the_next_frame(cx: &mut TestAppContext) {
    let o = support::pane::open(
        cx,
        "jump-reports",
        &[obs_engine::testing::study::tcc()],
        "tcc",
        "Gen 9:8",
    );
    let (unit, range, key) = furnace_hit();
    cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            let ws = &mut s.session_mut().workspace;
            ws.navigate_text(o.tab, unit.clone(), range.clone(), Some(key.clone()));
            cx.notify();
        })
    });
    support::pane::scheduled_frames(cx, &o);
    let (shows, scroll) = cx.update(|cx| {
        let t = o
            .shell
            .read(cx)
            .session()
            .workspace
            .tab(o.tab)
            .unwrap()
            .clone();
        (t.view_unit, t.scroll)
    });
    assert_eq!(shows, Some(unit.clone()));
    let scroll = scroll.expect("where the pane is scrolled");
    assert_eq!(
        (scroll.unit, scroll.byte, scroll.into),
        (unit, range.start as usize, 0.0)
    );
    support::pane::close(cx, o);
}
