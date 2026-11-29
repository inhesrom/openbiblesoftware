//! The Contents pane (#176) on GPUI, ported from the egui `contents_pane_tests.rs` under the
//! same names: a Resource Tab's outline beside its text, its Current location's line
//! highlighted and kept in view, clicks that jump the Tab and its Link set. Driven headlessly
//! on the TestPlatform.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, Pixels,
    ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, point, px, size,
};
use obs_engine::{JobMode, Session, TabId};
use obs_model::{
    Key, KeyScheme, Manifest, Resource, ResourceBuilder, ResourceType, UnitId, UnitKind,
};
use obs_scripture::{Book, Passage, Verse};
use obs_ui_gpui::Shell;
use serde_json::json;
use support::Driver;

fn open_session(
    cx: &mut TestAppContext,
    mut session: Session,
    extra: &[Resource],
    lab: &support::Lab,
) -> (AnyWindowHandle, Entity<Shell>) {
    for r in extra {
        support::add_resource(&mut session, lab, r);
    }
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

fn open(
    cx: &mut TestAppContext,
    name: &str,
    extra: &[Resource],
) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (session, lab) = support::session(name);
    let (handle, shell) = open_session(cx, session, extra, &lab);
    (handle, shell, lab)
}

fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

fn frame(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.frame(cx))
        .unwrap();
    cx.run_until_parked();
}

/// Frames until every pane's workers, and every Contents build, are done.
fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    for _ in 0..400 {
        frame(cx, handle);
        let busy = cx.update(|cx| {
            let s = shell.read(cx);
            s.contents_panes().cache.is_building()
                || s.session().workspace.tabs().any(|t| {
                    s.pane(t.id).is_some_and(|p| {
                        let v = p.read(cx).view();
                        v.has_pending() || v.is_following() || v.is_gliding()
                    })
                })
        });
        if !busy {
            frame(cx, handle);
            frame(cx, handle);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the panes never settled");
}

fn run(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str, params: serde_json::Value) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run(id, &params)
                .unwrap_or_else(|| panic!("{id} {params} failed"));
            cx.notify();
        })
    });
}

/// Open a Tab on a Resource in the library, in a Panel of its own.
fn open_tab(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str, split: bool) -> TabId {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            cx.notify();
            s.run("resource.open", &json!({ "id": id, "split": split }))
        })
    })
    .and_then(|v| v["tab"].as_u64())
    .map(TabId)
    .unwrap_or_else(|| panic!("{id} did not open"))
}

fn location(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).expect("the Tab's pane").clone();
        pane.update(cx, |p, _| p.view_mut().current_location())
    })
}

fn history(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .history
            .current()
    })
}

fn contents_open(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> bool {
    cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .contents
    })
}

/// The unit at the top of Tab `tab`'s pane.
fn shown_unit(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> String {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).expect("the Tab's pane").clone();
        pane.update(cx, |p, _| {
            let view = p.view_mut();
            let unit = view.top_unit().unwrap();
            view.doc.units[unit].id.to_string()
        })
    })
}

/// The line labelled `label` in Tab `tab`'s Contents pane, as the last frame drew it: where it
/// is, and whether it is the highlighted one.
fn line(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    tab: TabId,
    label: &str,
) -> Option<(Bounds<Pixels>, bool)> {
    let pane = format!("contents-pane-{}", tab.0);
    cx.update_window(handle, |_, window, _| {
        window
            .elements()
            .into_iter()
            .find(|e| {
                e.label() == Some(label)
                    && e.role() == Some(gpui_kit::Role::Button)
                    && e.path().iter().any(|id| id.to_string() == pane)
                    && e.visible()
            })
            .map(|e| (e.bounds(), e.selected() == Some(true)))
    })
    .unwrap()
}

fn find_in(cx: &mut TestAppContext, handle: AnyWindowHandle, tab: TabId, label: &str) -> bool {
    line(cx, handle, tab, label).is_some()
}

fn click_at(cx: &mut TestAppContext, handle: AnyWindowHandle, at: gpui_kit::Point<Pixels>) {
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn click_in(cx: &mut TestAppContext, handle: AnyWindowHandle, tab: TabId, label: &str) {
    let (at, _) = line(cx, handle, tab, label)
        .unwrap_or_else(|| panic!("{label:?} not in the Contents pane"));
    click_at(cx, handle, at.center());
}

/// The highlighted Contents line of `tab`, by its label.
fn highlighted(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<String> {
    cx.update(|cx| {
        let s = shell.read(cx);
        let c = s.contents_panes().tabs.get(&tab)?;
        Some(c.contents.as_ref()?.node(c.current?).label.clone())
    })
}

/// The highlight is drawn on line `label`: it is the selected one.
fn painted_highlight(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    tab: TabId,
    label: &str,
) -> bool {
    line(cx, handle, tab, label).is_some_and(|(_, selected)| selected)
}

/// Click Tab `tab`'s header Contents button.
fn click_contents(cx: &mut TestAppContext, handle: AnyWindowHandle, tab: TabId) {
    let name = obs_ui_gpui::contents::CONTENTS;
    let at = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            let header = format!("tab-header-{}", tab.0);
            window
                .elements()
                .into_iter()
                .find(|e| {
                    e.label() == Some(name) && e.path().iter().any(|id| id.to_string() == header)
                })
                .expect("no Contents button")
                .bounds()
                .center()
        })
        .unwrap();
    click_at(cx, handle, at);
}

/// Turn the mouse wheel `dy` points over Tab `tab`'s text, then draw a frame.
fn wheel(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
    dy: f32,
) {
    let at = cx.update(|cx| shell.read(cx).pane(tab).unwrap().read(cx).bounds().center());
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, cx);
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

fn ge(chapter: u16, verse: u16) -> Verse {
    Verse::new(Book::Genesis, chapter, verse)
}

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

/// A Commentary in two volumes, with a book introduction keyed by the whole of Genesis and a
/// first section starting where it does, at Gen 1:1.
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

/// A Dictionary of headwords from A to E, with Abram as an alias of Abraham.
fn dictionary() -> Resource {
    let mut m = Manifest::new(
        "test-easton",
        "Test Bible Dictionary",
        "TBD",
        ResourceType::Dictionary,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Headword];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    for headword in [
        "Aaron",
        "Abaddon",
        "Abel",
        "Abraham",
        "Abraham’s bosom",
        "Adam",
        "Babel",
        "Bethel",
        "Cain",
        "David",
        "Eden",
    ] {
        let unit = UnitId::new(headword).unwrap();
        let text = format!("{headword}. {}", "An entry of the dictionary. ".repeat(30));
        prose(&mut b, &unit, UnitKind::Entry, headword, &text);
        b.add_key(Key::Headword(headword.into()), &unit, None, false);
    }
    b.add_key(
        Key::Headword("Abram".into()),
        &UnitId::new("Abraham").unwrap(),
        None,
        true,
    );
    b.build().unwrap()
}

/// The egui `shell_tests::linked_harness`: TB in Link set A, and the Hebrew-numbered HNUM
/// opened from it in a new Panel, in the same Link set.
fn linked(
    cx: &mut TestAppContext,
    name: &str,
) -> (AnyWindowHandle, Entity<Shell>, support::Lab, TabId, TabId) {
    let (handle, shell, lab) = open(
        cx,
        name,
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
        ],
    );
    let tb = open_tab(cx, &shell, "test-bible", false);
    run(cx, &shell, "tab.link", json!({ "tab": tb.0, "set": "A" }));
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb)));
    let hn = open_tab(cx, &shell, "heb-num", true);
    settle(cx, handle, &shell);
    (handle, shell, lab, tb, hn)
}

#[gpui_kit::test]
fn a_bible_tabs_contents_button_shows_its_chapters_highlights_where_it_is_and_jumps_the_link_set(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, tb, hn) = linked(cx, "contents-bible");
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 30:1" }),
    );
    settle(cx, handle, &shell);
    assert!(!find_in(cx, handle, tb, "Chapter 30"));
    click_contents(cx, handle, tb);
    assert!(contents_open(cx, &shell, tb));
    settle(cx, handle, &shell);
    // Books → chapters; the Current location's book is open, its chapter highlighted.
    for l in [
        "Genesis",
        "Chapter 30",
        "Chapter 31",
        "Chapter 32",
        "Chapter 33",
    ] {
        assert!(find_in(cx, handle, tb, l), "{l}");
    }
    assert_eq!(highlighted(cx, &shell, tb).as_deref(), Some("Chapter 30"));
    assert!(painted_highlight(cx, handle, tb, "Chapter 30"));
    // The pane is beside the text, not over it: the text starts right of it.
    let (row, _) = line(cx, handle, tb, "Chapter 30").unwrap();
    let text_left = cx.update(|cx| shell.read(cx).pane(tb).unwrap().read(cx).view().text_origin[0]);
    assert!(text_left > f32::from(row.right()), "{text_left} {row:?}");
    // The other Tab has no pane.
    assert!(!find_in(cx, handle, hn, "Chapter 30"));

    // Clicking a chapter jumps the Tab, and its Link set follows in its own numbering.
    click_in(cx, handle, tb, "Chapter 32");
    settle(cx, handle, &shell);
    assert_eq!(location(cx, &shell, tb), Some(ge(32, 1)));
    assert_eq!(history(cx, &shell, tb), Some(ge(32, 1)));
    assert_eq!(location(cx, &shell, hn), Some(ge(32, 2)));
    assert_eq!(highlighted(cx, &shell, tb).as_deref(), Some("Chapter 32"));
    assert!(painted_highlight(cx, handle, tb, "Chapter 32"));

    // The highlight follows the text as it scrolls.
    let mut steps = 0;
    while location(cx, &shell, tb).map(|v| v.chapter) != Some(33) {
        wheel(cx, handle, &shell, tb, -60.0);
        steps += 1;
        assert!(steps < 400, "stuck at {:?}", location(cx, &shell, tb));
    }
    frame(cx, handle);
    frame(cx, handle);
    assert_eq!(highlighted(cx, &shell, tb).as_deref(), Some("Chapter 33"));
    assert!(painted_highlight(cx, handle, tb, "Chapter 33"));

    // Collapsing the book hides its chapters; the button hides the pane.
    let (toggle, _) = cx
        .update_window(handle, |_, window, _| {
            let e = window.find_by_label("Collapse Genesis");
            (e.bounds(), ())
        })
        .unwrap();
    click_at(cx, handle, toggle.center());
    frame(cx, handle);
    assert!(!find_in(cx, handle, tb, "Chapter 31"));
    click_contents(cx, handle, tb);
    frame(cx, handle);
    assert!(!contents_open(cx, &shell, tb));
    assert!(!find_in(cx, handle, tb, "Genesis"));
    close(cx, handle, shell, lab);
}

/// Whether line `label` of Tab `tab`'s Contents pane has the keyboard.
fn line_focused(cx: &mut TestAppContext, handle: AnyWindowHandle, tab: TabId, label: &str) -> bool {
    let pane = format!("contents-pane-{}", tab.0);
    cx.update_window(handle, |_, window, _| {
        window.elements().into_iter().any(|e| {
            e.label() == Some(label)
                && e.path().iter().any(|id| id.to_string() == pane)
                && e.focused() == Some(true)
        })
    })
    .unwrap()
}

/// Press `key`, then draw.
fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    cx.update_window(handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    cx.run_until_parked();
    frame(cx, handle);
}

/// Press Tab until line `label` of Tab `tab`'s Contents pane has the keyboard.
fn tab_to(cx: &mut TestAppContext, handle: AnyWindowHandle, tab: TabId, label: &str) {
    for _ in 0..200 {
        if line_focused(cx, handle, tab, label) {
            return;
        }
        press(cx, handle, "tab");
    }
    panic!("Tab never reached {label:?}");
}

/// The keyboard reaches the outline (the egui pane's lines are selectable Buttons, its
/// disclosure triangles clickable): Tab to a chapter and Enter jumps there; Tab to a book's
/// triangle and Space folds it.
#[gpui_kit::test]
fn the_keyboard_reaches_contents_lines_and_their_disclosure_triangles(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, _) = linked(cx, "contents-keyboard");
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 30:1" }),
    );
    run(
        cx,
        &shell,
        "tab.contents",
        json!({ "tab": tb.0, "on": true }),
    );
    settle(cx, handle, &shell);
    assert!(find_in(cx, handle, tb, "Chapter 32"));
    tab_to(cx, handle, tb, "Chapter 32");
    press(cx, handle, "enter");
    settle(cx, handle, &shell);
    assert_eq!(location(cx, &shell, tb), Some(ge(32, 1)));
    assert_eq!(highlighted(cx, &shell, tb).as_deref(), Some("Chapter 32"));
    // The highlighted line says it is the selected one.
    assert!(painted_highlight(cx, handle, tb, "Chapter 32"));
    let expanded = |cx: &mut TestAppContext, label: &str| {
        cx.update_window(handle, |_, window, _| {
            window.find_by_label(label).expanded()
        })
        .unwrap()
    };
    assert_eq!(expanded(cx, "Collapse Genesis"), Some(true));
    tab_to(cx, handle, tb, "Collapse Genesis");
    press(cx, handle, "space");
    frame(cx, handle);
    assert!(!find_in(cx, handle, tb, "Chapter 31"));
    assert_eq!(expanded(cx, "Expand Genesis"), Some(false));
    close(cx, handle, shell, lab);
}

/// The pane keeps its filter and its open lines while it is hidden (the egui Tab keeps its
/// `contents`): hiding and showing it again finds it as it was.
#[gpui_kit::test]
fn hiding_the_contents_pane_keeps_its_filter_and_open_lines(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, _) = linked(cx, "contents-kept");
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 30:1" }),
    );
    run(
        cx,
        &shell,
        "tab.contents",
        json!({ "tab": tb.0, "on": true }),
    );
    settle(cx, handle, &shell);
    assert!(find_in(cx, handle, tb, "Chapter 30"));
    let (toggle, _) = cx
        .update_window(handle, |_, window, _| {
            (window.find_by_label("Collapse Genesis").bounds(), ())
        })
        .unwrap();
    click_at(cx, handle, toggle.center());
    frame(cx, handle);
    assert!(!find_in(cx, handle, tb, "Chapter 30"));
    click_contents(cx, handle, tb);
    frame(cx, handle);
    assert!(!contents_open(cx, &shell, tb));
    click_contents(cx, handle, tb);
    settle(cx, handle, &shell);
    assert!(find_in(cx, handle, tb, "Genesis"));
    assert!(
        !find_in(cx, handle, tb, "Chapter 30"),
        "Genesis stays closed"
    );
    close(cx, handle, shell, lab);

    let (handle, shell, lab) = open(cx, "contents-kept-filter", &[dictionary()]);
    let td = open_tab(cx, &shell, "test-easton", true);
    settle(cx, handle, &shell);
    click_contents(cx, handle, td);
    settle(cx, handle, &shell);
    let filter = obs_ui_gpui::contents::FILTER;
    cx.update_window(handle, |_, window, cx| {
        window.click_label(filter, cx);
        window.type_text("abraham", cx);
    })
    .unwrap();
    frame(cx, handle);
    assert!(!find_in(cx, handle, td, "Babel"));
    click_contents(cx, handle, td);
    frame(cx, handle);
    click_contents(cx, handle, td);
    settle(cx, handle, &shell);
    assert!(find_in(cx, handle, td, "Abraham"));
    assert!(!find_in(cx, handle, td, "Babel"), "the filter is kept");
    close(cx, handle, shell, lab);
}

/// Port of the egui test of the same name: a click on "Introduction" goes to a unit no
/// Passage reaches (`Effect::NavigateText`, #436), and Back returns to where the Tab was.
#[gpui_kit::test]
fn a_commentarys_contents_has_volumes_books_chapters_and_sections_and_clicks_jump(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(
        cx,
        "contents-commentary",
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            commentary(),
        ],
    );
    let tb = open_tab(cx, &shell, "test-bible", false);
    run(cx, &shell, "tab.link", json!({ "tab": tb.0, "set": "A" }));
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 31:51" }),
    );
    settle(cx, handle, &shell);
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb)));
    let tc = open_tab(cx, &shell, "test-mhc", true);
    let link = cx.update(|cx| shell.read(cx).session().workspace.tab(tc).unwrap().link);
    assert_eq!(link, Some('A'));
    run(
        cx,
        &shell,
        "tab.contents",
        json!({ "tab": tc.0, "on": true }),
    );
    settle(cx, handle, &shell);
    assert_eq!(shown_unit(cx, &shell, tc), "Gen.31.50-Gen.31.54");
    for l in [
        "Volume 1 (Genesis)",
        "Genesis",
        "Introduction",
        "Chapter 31",
        "Verses 50–54",
        "Chapter 32",
        "Volume 5 (Matthew)",
    ] {
        assert!(find_in(cx, handle, tc, l), "{l}");
    }
    // Matthew's volume stays closed.
    assert!(!find_in(cx, handle, tc, "Matthew"));
    assert_eq!(highlighted(cx, &shell, tc).as_deref(), Some("Verses 50–54"));

    // A chapter line opens it and goes to its first section, which is highlighted; the Bible
    // follows.
    click_in(cx, handle, tc, "Chapter 32");
    settle(cx, handle, &shell);
    assert_eq!(shown_unit(cx, &shell, tc), "Gen.32.5-Gen.32.9");
    assert_eq!(location(cx, &shell, tb), Some(ge(32, 5)));
    assert_eq!(highlighted(cx, &shell, tc).as_deref(), Some("Verses 5–9"));
    assert!(painted_highlight(cx, handle, tc, "Verses 5–9"));
    // A section line goes to that section.
    click_in(cx, handle, tc, "Verses 50–54");
    settle(cx, handle, &shell);
    assert_eq!(shown_unit(cx, &shell, tc), "Gen.31.50-Gen.31.54");
    assert_eq!(location(cx, &shell, tb), Some(ge(31, 50)));
    click_in(cx, handle, tc, "Verses 5–9");
    settle(cx, handle, &shell);
    assert_eq!(shown_unit(cx, &shell, tc), "Gen.32.5-Gen.32.9");

    // The book introduction, which a Passage alone would not reach.
    click_in(cx, handle, tc, "Introduction");
    settle(cx, handle, &shell);
    assert_eq!(shown_unit(cx, &shell, tc), "Gen.1.1-Gen.50.26.book-intro");
    assert_eq!(highlighted(cx, &shell, tc).as_deref(), Some("Introduction"));
    // Back returns to where the Tab was.
    run(cx, &shell, "tab.back", json!({ "tab": tc.0 }));
    settle(cx, handle, &shell);
    assert_eq!(shown_unit(cx, &shell, tc), "Gen.32.5-Gen.32.9");

    // When a Link set member moves, the Commentary follows and so does its highlight.
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 31:52" }),
    );
    settle(cx, handle, &shell);
    assert_eq!(highlighted(cx, &shell, tc).as_deref(), Some("Verses 50–54"));
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn a_dictionarys_contents_is_a_to_z_and_its_filter_finds_abraham(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "contents-dictionary", &[dictionary()]);
    let td = open_tab(cx, &shell, "test-easton", true);
    settle(cx, handle, &shell);
    click_contents(cx, handle, td);
    settle(cx, handle, &shell);
    for l in ["A", "Aaron", "Abraham", "B", "C", "D", "E"] {
        assert!(find_in(cx, handle, td, l), "{l}");
    }
    assert!(!find_in(cx, handle, td, "Babel"));
    assert_eq!(highlighted(cx, &shell, td).as_deref(), Some("Aaron"));

    // Type into the filter box: only matching entries, those starting with it first.
    let filter = obs_ui_gpui::contents::FILTER;
    cx.update_window(handle, |_, window, cx| {
        window.click_label(filter, cx);
        window.type_text("abraham", cx);
    })
    .unwrap();
    frame(cx, handle);
    assert!(find_in(cx, handle, td, "Abraham"));
    assert!(find_in(cx, handle, td, "Abraham’s bosom"));
    for gone in ["Aaron", "Abel", "B", "Babel"] {
        assert!(!find_in(cx, handle, td, gone), "{gone}");
    }
    click_in(cx, handle, td, "Abraham");
    settle(cx, handle, &shell);
    assert_eq!(shown_unit(cx, &shell, td), "Abraham");
    let shown = cx.update(|cx| obs_ui_gpui::workspace::location_text(shell.read(cx), td));
    assert_eq!(shown, "Abraham");
    assert_eq!(highlighted(cx, &shell, td).as_deref(), Some("Abraham"));

    // Enter in the filter box opens the first match.
    cx.update_window(handle, |_, window, cx| {
        window.click_label(filter, cx);
        window.press("secondary-a", cx);
        window.type_text("bethel", cx);
        window.press("enter", cx);
    })
    .unwrap();
    settle(cx, handle, &shell);
    assert_eq!(shown_unit(cx, &shell, td), "Bethel");
    close(cx, handle, shell, lab);
}

/// The highlighted line is brought into view in the filtered list too (the egui pane reveals
/// it among the rows shown).
#[gpui_kit::test]
fn the_filtered_list_scrolls_to_keep_the_highlighted_line_in_view(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "contents-long-filtered", &[long_dictionary()]);
    let td = open_tab(cx, &shell, "long", true);
    settle(cx, handle, &shell);
    click_contents(cx, handle, td);
    settle(cx, handle, &shell);
    let filter = obs_ui_gpui::contents::FILTER;
    cx.update_window(handle, |_, window, cx| {
        window.click_label(filter, cx);
        window.type_text("Entry 2", cx);
    })
    .unwrap();
    settle(cx, handle, &shell);
    assert!(find_in(cx, handle, td, "Entry 200"));
    assert!(!find_in(cx, handle, td, "Entry 280"));
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": td.0, "text": "Entry 280" }),
    );
    settle(cx, handle, &shell);
    assert_eq!(highlighted(cx, &shell, td).as_deref(), Some("Entry 280"));
    assert!(
        painted_highlight(cx, handle, td, "Entry 280"),
        "Entry 280 scrolled into view"
    );
    close(cx, handle, shell, lab);
}

/// A Dictionary of 300 entries, "Entry 001" to "Entry 300".
fn long_dictionary() -> Resource {
    let mut m = Manifest::new(
        "long",
        "Long Dictionary",
        "LD",
        ResourceType::Dictionary,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Headword];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    for n in 1..=300 {
        let headword = format!("Entry {n:03}");
        let unit = UnitId::new(headword.clone()).unwrap();
        prose(
            &mut b,
            &unit,
            UnitKind::Entry,
            &headword,
            &format!("{headword}. Text."),
        );
        b.add_key(Key::Headword(headword), &unit, None, false);
    }
    b.build().unwrap()
}

#[gpui_kit::test]
fn the_list_scrolls_to_keep_the_highlighted_line_in_view(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "contents-long", &[long_dictionary()]);
    let td = open_tab(cx, &shell, "long", true);
    settle(cx, handle, &shell);
    click_contents(cx, handle, td);
    settle(cx, handle, &shell);
    assert!(find_in(cx, handle, td, "Entry 001"));
    assert!(!find_in(cx, handle, td, "Entry 250"));
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": td.0, "text": "Entry 250" }),
    );
    settle(cx, handle, &shell);
    assert_eq!(highlighted(cx, &shell, td).as_deref(), Some("Entry 250"));
    let (before, _) = line(cx, handle, td, "Entry 250").expect("Entry 250 scrolled into view");
    assert!(painted_highlight(cx, handle, td, "Entry 250"));
    assert!(!find_in(cx, handle, td, "Entry 001"));
    // A move within view leaves the list where it is.
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": td.0, "text": "Entry 251" }),
    );
    settle(cx, handle, &shell);
    assert_eq!(
        line(cx, handle, td, "Entry 250").map(|(b, _)| b),
        Some(before)
    );
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn contents_are_built_on_a_worker_the_first_time_and_shared_by_the_resources_tabs(
    cx: &mut TestAppContext,
) {
    let (session, lab) = support::session_with("contents-worker", JobMode::Threads(1));
    let (handle, shell) = open_session(
        cx,
        session,
        &[support::numbered_bible(
            "test-bible",
            "Test Bible",
            "TB",
            false,
        )],
        &lab,
    );
    let tb = open_tab(cx, &shell, "test-bible", false);
    frame(cx, handle);
    run(cx, &shell, "tab.contents", json!({ "tab": tb.0 }));
    let mut frames = 0;
    while !find_in(cx, handle, tb, "Chapter 30") {
        std::thread::sleep(std::time::Duration::from_millis(8));
        frame(cx, handle);
        frames += 1;
        assert!(frames < 200, "the Contents were never built");
    }
    let first = cx.update(|cx| {
        let s = shell.read(cx);
        s.contents_panes().tabs[&tb].contents.clone().unwrap()
    });
    // A second Tab of the same Resource shows it at once, from the same Contents.
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb)));
    let again = open_tab(cx, &shell, "test-bible", true);
    run(cx, &shell, "tab.contents", json!({ "tab": again.0 }));
    frame(cx, handle);
    frame(cx, handle);
    assert!(find_in(cx, handle, again, "Chapter 30"));
    let second = cx.update(|cx| {
        let s = shell.read(cx);
        s.contents_panes().tabs[&again].contents.clone().unwrap()
    });
    assert!(std::sync::Arc::ptr_eq(&first, &second));
    close(cx, handle, shell, lab);
}

/// A Contents pane's Tab behind another in its Panel is not asked where its text is (#380's
/// rule): its pane lays no text out on the UI thread outside a frame.
#[gpui_kit::test]
fn a_hidden_tabs_contents_lays_no_text_out(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(
        cx,
        "contents-hidden",
        &[
            support::full_kjv_john(),
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
        ],
    );
    let hidden = open_tab(cx, &shell, "kjv-john", true);
    run(
        cx,
        &shell,
        "tab.contents",
        json!({ "tab": hidden.0, "on": true }),
    );
    settle(cx, handle, &shell);
    assert!(find_in(cx, handle, hidden, "Chapter 1"));
    let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(hidden).unwrap());
    run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "test-bible", "panel": panel.0 }),
    );
    settle(cx, handle, &shell);
    let shown = cx.update(|cx| shell.read(cx).session().workspace.active_in(panel));
    assert_ne!(shown, Some(hidden), "John's Tab is behind TB's");
    let pane = cx.update(|cx| shell.read(cx).pane(hidden).unwrap().clone());
    // Moved far down while hidden, to text never laid out.
    let laid = cx.update(|cx| {
        pane.update(cx, |p, _| {
            let view = p.view_mut();
            let total = view.position().1;
            view.scroll_to_position(total * 0.9);
            view.layouts
        })
    });
    for _ in 0..4 {
        frame(cx, handle);
    }
    let after = cx.update(|cx| pane.read(cx).view().layouts);
    assert_eq!(after, laid, "the hidden pane laid text out");
    drop(pane);
    close(cx, handle, shell, lab);
}
