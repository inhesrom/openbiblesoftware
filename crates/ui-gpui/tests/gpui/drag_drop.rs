//! Drag and drop across the Workspace (#216) on GPUI's TestPlatform, with real pointer events:
//! a Bible reference or a selected word dragged out of a Commentary, a Resource out of the
//! Library Tab, and a Note card re-anchored onto a Bible's text. Each test is named after the
//! egui `drag_drop_tests` test it ports.

use crate::support;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext, point, px,
};
use obs_engine::{TabId, TabKind, Tool};
use obs_model::{
    Key, KeyScheme, Manifest, ParaStyle, Resource, ResourceBuilder, ResourceType, SpanKind,
    TextAccumulator, UnitId, UnitKind,
};
use obs_reading::{DocPos, Granularity, Selection, selected_text};
use obs_scripture::{Book, Passage, Verse};
use obs_ui_gpui::reading::ReadingPane;
use obs_ui_gpui::workspace::observed::workspace_drop_target;
use serde_json::json;
use support::Driver as _;
use support::pane::{self, Open};

const COMMENTARY_TEXT: &str = "All things work together for good (Rom 8:28) to them that love God.";

fn rom(chapter: u16, verse: u16) -> Verse {
    Verse::new(Book::Romans, chapter, verse)
}

fn ge(chapter: u16, verse: u16) -> Verse {
    Verse::new(Book::Genesis, chapter, verse)
}

/// Romans 8, one paragraph per four verses (egui's `romans_bible`).
fn romans_bible() -> Resource {
    let mut m = Manifest::new("rom-bible", "Romans Bible", "RB", ResourceType::Bible, "en");
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "LicenseRef-PD".into();
    let mut b = ResourceBuilder::new(m);
    let unit = UnitId::book(Book::Romans);
    let mut t = TextAccumulator::new();
    let mut verses = Vec::new();
    let mut paras = Vec::new();
    let mut para_start = 0;
    for v in 1..=39 {
        if t.pos() > para_start {
            t.push(" ");
        }
        let r = t.push(&format!(
            "Verse {v} of the eighth chapter, written out so that it wraps."
        ));
        verses.push((r.clone(), rom(8, v)));
        if v % 4 == 0 || v == 39 {
            paras.push(para_start..r.end);
            t.push("\n");
            para_start = t.pos();
        }
    }
    b.add_unit(
        unit.clone(),
        UnitKind::BibleBook,
        Some("Romans".into()),
        t.into_string(),
    );
    for p in paras {
        b.add_span(
            &unit,
            p,
            SpanKind::Para {
                style: ParaStyle::Prose,
            },
        );
    }
    for (r, v) in verses {
        b.add_verse(&unit, r, v, v.verse);
    }
    b.build().unwrap()
}

/// One section on Romans 8 whose text names "Rom 8:28" as a Scripture reference (egui's
/// `commentary`).
fn commentary() -> Resource {
    let mut m = Manifest::new(
        "rom-commentary",
        "Romans Commentary",
        "RC",
        ResourceType::Commentary,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    let unit = UnitId::new("ROM.8.1").unwrap();
    b.add_unit(
        unit.clone(),
        UnitKind::Section,
        None,
        COMMENTARY_TEXT.into(),
    );
    b.add_span(
        &unit,
        0..COMMENTARY_TEXT.len(),
        SpanKind::Para {
            style: ParaStyle::Prose,
        },
    );
    let at = COMMENTARY_TEXT.find("Rom 8:28").unwrap();
    b.add_span(
        &unit,
        at..at + "Rom 8:28".len(),
        SpanKind::ScriptureRef {
            targets: vec![Passage::verse(rom(8, 28))].into(),
        },
    );
    b.add_key(
        Key::Passage(Passage::new(rom(8, 1), rom(8, 39)).unwrap()),
        &unit,
        None,
        false,
    );
    b.build().unwrap()
}

/// A Hebrew-numbered Genesis 31–32 (its 32:1 is the Standard 31:55) whose 32:2 says "Compare
/// Genesis 32:1", written plainly, not marked as a reference.
fn hebrew_numbered_citing() -> Resource {
    use obs_scripture::{Standard, VerseMap, VerseMapEntry};
    let mut m = Manifest::new(
        "heb-cite",
        "Hebrew-numbered citing Bible",
        "HCI",
        ResourceType::Bible,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "LicenseRef-PD".into();
    let mut b = ResourceBuilder::new(m);
    let unit = UnitId::book(Book::Genesis);
    let mut t = TextAccumulator::new();
    let mut verses = Vec::new();
    let mut map = Vec::new();
    let start = t.pos();
    for (c, v, text) in [
        (31, 54, "Jacob offered a sacrifice."),
        (32, 1, "Laban rose early in the morning."),
        (32, 2, "Compare Genesis 32:1 with this verse."),
    ] {
        if t.pos() > start {
            t.push(" ");
        }
        let r = t.push(text);
        let native = ge(c, v);
        let standard = match (c, v) {
            (32, 1) => ge(31, 55),
            (32, n) => ge(32, n - 1),
            _ => native,
        };
        map.push(VerseMapEntry {
            verse: native,
            last: v,
            standard: Some(Passage::verse(standard)),
        });
        verses.push((r, native));
    }
    let end = t.pos();
    b.add_unit(
        unit.clone(),
        UnitKind::BibleBook,
        Some("Genesis".into()),
        t.into_string(),
    );
    b.add_span(
        &unit,
        start..end,
        SpanKind::Para {
            style: ParaStyle::Prose,
        },
    );
    for (r, v) in verses {
        b.add_verse(&unit, r, v, v.verse);
    }
    b.set_verse_map(VerseMap::new(map, vec![], &Standard));
    b.build().unwrap()
}

/// The egui `romans_harness`: the Romans Bible (★, the only Bible) at Rom 8:1 in the left
/// Panel, the Commentary in a Panel of its own on its right. Returns the Bible's pane (`Open`)
/// and the Commentary's Tab.
fn romans(cx: &mut TestAppContext, name: &str) -> (Open, TabId) {
    let (mut session, lab) = support::session(name);
    support::only(&mut session, &lab, &[romans_bible(), commentary()]);
    session.appearance.reduce_motion = true;
    let o = pane::open_session(cx, session, lab, "rom-bible", "Rom 8:1");
    let out = run(
        cx,
        &o,
        "resource.open",
        json!({ "id": "rom-commentary", "split": true }),
    );
    let commentary = TabId(out["tab"].as_u64().unwrap());
    settle_all(cx, &o);
    (o, commentary)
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
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
    out.unwrap_or_else(|| panic!("{id} {params}"))
}

fn pane_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Entity<ReadingPane> {
    o.shell
        .read_with(cx, |s, _| s.pane(tab).cloned())
        .expect("the Tab's pane")
}

/// Frames until every shown pane's layouts are done (the egui tests' `settle_all`). A pane
/// not shown (its Tab behind another in its Panel) is not waited for: it draws nothing, so its
/// layouts wait until it shows.
fn settle_all(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..400 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        let busy = o.shell.read_with(cx, |s, cx| {
            let ws = &s.session().workspace;
            ws.tabs().any(|t| {
                let shown = ws.panel_of(t.id).and_then(|p| ws.active_in(p)) == Some(t.id);
                shown
                    && s.pane(t.id).is_some_and(|p| {
                        let v = p.read(cx).view();
                        v.has_pending() || v.is_following() || v.is_gliding()
                    })
            })
        });
        if !busy {
            pane::frames(cx, o.handle, 1);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the panes never settled");
}

/// Where `word` (its `nth`) of Tab `tab`'s text is drawn.
fn spot(cx: &mut TestAppContext, o: &Open, tab: TabId, word: &str, nth: usize) -> Point<Pixels> {
    let p = pane_of(cx, o, tab);
    pane::word_spot_in(cx, &p, word, nth)
}

/// The box of the glyph at byte `byte` of unit `unit` of Tab `tab`'s text, its line high.
fn glyph_rect(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
    unit: usize,
    byte: usize,
) -> Bounds<Pixels> {
    let p = pane_of(cx, o, tab);
    p.read_with(cx, |p, _| {
        let view = p.view();
        let [ox, oy] = view.text_origin;
        let height = f32::from(p.bounds().size.height);
        for (block, top, laid) in view.laid_in_view(height) {
            if view.doc.blocks[block].unit != unit {
                continue;
            }
            for line in &laid.lines {
                for item in &line.items {
                    for (bytes, x0, x1) in item.clusters() {
                        if laid.to_unit(bytes.start) == Some(obs_layout::UnitPos::Text(byte)) {
                            return Bounds::from_corners(
                                point(px(ox + x0), px(oy + top + line.top)),
                                point(px(ox + x1), px(oy + top + line.bottom)),
                            );
                        }
                    }
                }
            }
        }
        panic!("byte {byte} of unit {unit} is not laid out in view");
    })
}

/// The centre of a glyph of Tab `tab`'s text right of `x` (in a Panel's right quarter), inside
/// its pane (egui's `glyph_right_of`).
fn glyph_right_of(cx: &mut TestAppContext, o: &Open, tab: TabId, x: Pixels) -> Point<Pixels> {
    let p = pane_of(cx, o, tab);
    p.read_with(cx, |p, _| {
        let view = p.view();
        let [ox, oy] = view.text_origin;
        let b = p.bounds();
        let height = f32::from(b.size.height);
        for (_, top, laid) in view.laid_in_view(height) {
            for line in &laid.lines {
                let y = oy + top + (line.top + line.text_bottom) / 2.0;
                if y <= f32::from(b.top()) + 4.0 || y >= f32::from(b.bottom()) - 4.0 {
                    continue;
                }
                for item in &line.items {
                    for (bytes, x0, x1) in item.clusters() {
                        let c = ox + (x0 + x1) / 2.0;
                        if c > f32::from(x) + 4.0
                            && x1 - x0 > 2.0
                            && laid.to_unit(bytes.start).is_some()
                        {
                            return point(px(c), px(y));
                        }
                    }
                }
            }
        }
        panic!("no text right of {x:?}");
    })
}

fn selection_text(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<String> {
    let p = pane_of(cx, o, tab);
    p.read_with(cx, |p, _| {
        let sel = p.selection()?;
        Some(selected_text(&p.view().doc, &sel))
    })
}

/// Each Panel of the main window as laid out (its frame), with its Tabs' titles, left to
/// right (the egui harness's `panels`).
fn panels(cx: &mut TestAppContext, o: &Open) -> Vec<(Bounds<Pixels>, Vec<String>)> {
    use gpui_kit::base::dock::DockPlacement;
    pane::frames(cx, o.handle, 1);
    let frames: Vec<(String, Bounds<Pixels>)> = cx
        .update_window(o.handle, |_, w, _| {
            (w.elements().into_iter())
                .map(|e| (format!("{:?}", e.path().last()), e.bounds()))
                .filter(|(last, _)| last.contains("NamedInteger(\"panel\""))
                .collect()
        })
        .unwrap();
    let groups: Vec<(u64, Vec<String>)> = o.shell.read_with(cx, |s, cx| {
        let ws = &s.session().workspace;
        let tree = s
            .dock()
            .unwrap()
            .read(cx)
            .layout(DockPlacement::Center)
            .unwrap();
        obs_ui_gpui::workspace::groups_below(tree.root())
            .into_iter()
            .map(|(node, panels, _)| {
                let titles = (panels.iter())
                    .filter_map(|p| s.dock_map().tabs.get(p))
                    .filter_map(|t| ws.tab(*t).map(|t| t.title.clone()))
                    .collect::<Vec<_>>();
                (node.as_u64(), titles)
            })
            .filter(|(_, g)| !g.is_empty())
            .collect()
    });
    let mut out: Vec<(Bounds<Pixels>, Vec<String>)> = groups
        .into_iter()
        .filter_map(|(node, titles)| {
            let id = format!("NamedInteger(\"panel\", {node})");
            let frame = frames.iter().find(|(last, _)| last.contains(&id))?.1;
            Some((frame, titles))
        })
        .collect();
    out.sort_by(|a, b| a.0.left().partial_cmp(&b.0.left()).unwrap());
    out
}

/// The frame of the Panel showing Tab `tab`.
fn frame_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Bounds<Pixels> {
    let title = o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(tab).unwrap().title.clone()
    });
    panels(cx, o)
        .into_iter()
        .find(|(_, t)| t.contains(&title))
        .map(|(f, _)| f)
        .unwrap_or_else(|| panic!("no Panel shows {title}"))
}

/// The bottom of the tab bar of the Panel laid out at `frame`: its tabs' bottom and the
/// hairline rule under them.
fn bar_bottom(cx: &mut TestAppContext, o: &Open, frame: Bounds<Pixels>) -> Pixels {
    cx.update_window(o.handle, |_, w, _| {
        (w.find_all_by_role(gpui_kit::Role::Tab).into_iter())
            .map(|t| t.bounds())
            .filter(|b| frame.contains(&b.center()))
            .map(|b| b.bottom() + px(1.0))
            .reduce(|a, b| a.max(b))
            .expect("the Panel's tabs")
    })
    .unwrap()
}

fn near(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let d = |x: Pixels, y: Pixels| f32::from(x - y).abs() < 2.0;
    d(a.left(), b.left())
        && d(a.top(), b.top())
        && d(a.right(), b.right())
        && d(a.bottom(), b.bottom())
}

fn corners(l: Pixels, t: Pixels, r: Pixels, b: Pixels) -> Bounds<Pixels> {
    Bounds::from_corners(point(l, t), point(r, b))
}

/// Press at `from` and move to `to` in 20 steps without letting go (egui's `drag_to`).
fn drag_to(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    from: Point<Pixels>,
    to: Point<Pixels>,
) {
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(from, cx);
        window.frame(cx);
        window.pointer_down(from, cx);
        window.frame(cx);
        for i in 1..=20 {
            let t = i as f32 / 20.0;
            let at = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            window.dispatch_event(
                MouseMoveEvent {
                    position: at,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
}

/// Let go at `at`, then three frames (egui's `release`).
fn release(cx: &mut TestAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        for _ in 0..3 {
            window.frame(cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
}

fn dragging(cx: &mut TestAppContext, o: &Open) -> Option<obs_ui_gpui::drag_drop::Dragged> {
    o.shell.read_with(cx, |s, cx| s.workspace_dragged(cx))
}

fn command_log(cx: &mut TestAppContext, o: &Open) -> Vec<&'static str> {
    o.shell
        .read_with(cx, |s, _| s.session().command_log().to_vec())
}

fn shown_texts(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    support::windows::all_shown(cx, handle)
}

fn history_at(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<Verse> {
    o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(tab).unwrap().history.current()
    })
}

#[gpui_kit::test]
fn rom_8_28_dragged_from_a_commentary_navigates_a_bible_tab_and_on_its_edge_opens_a_new_panel(
    cx: &mut TestAppContext,
) {
    let (o, commentary) = romans(cx, "drag-rom-8-28");
    let bible = o.tab;
    assert_eq!(history_at(cx, &o, bible), Some(rom(8, 1)));
    let tabs = o
        .shell
        .read_with(cx, |s, _| s.session().workspace.tabs().count());
    let left = frame_of(cx, &o, bible);
    let from = spot(cx, &o, commentary, "Rom 8:28", 0);

    // Over the Bible's text: its body is marked, and the ghost names the reference.
    let body = point(left.left() + px(120.0), left.center().y);
    drag_to(cx, o.handle, from, body);
    assert!(dragging(cx, &o).is_some());
    let edge = left.right() - left.size.width * 0.25;
    let bar = bar_bottom(cx, &o, left);
    let marked = workspace_drop_target(None).expect("the Bible's text is marked");
    assert!(
        near(marked, corners(left.left(), bar, edge, left.bottom())),
        "{marked:?} in {left:?}, the bar to {bar:?}"
    );
    assert!(
        shown_texts(cx, o.handle).contains(&"Rom 8:28".to_string()),
        "{:?}",
        shown_texts(cx, o.handle)
    );
    release(cx, o.handle, body);
    settle_all(cx, &o);
    assert_eq!(history_at(cx, &o, bible), Some(rom(8, 28)));
    let now = o
        .shell
        .read_with(cx, |s, _| s.session().workspace.tabs().count());
    assert_eq!(now, tabs, "no new Tab");
    assert!(
        command_log(cx, &o).contains(&"workspace.drop"),
        "{:?}",
        command_log(cx, &o)
    );
    assert_eq!(
        workspace_drop_target(None),
        None,
        "the mark goes with the drop"
    );

    // On the Bible Panel's right edge: a new Panel beside it, its Bible at Rom 8:28.
    let before = panels(cx, &o).len();
    let from = spot(cx, &o, commentary, "Rom 8:28", 0);
    let at_edge = point(left.right() - px(20.0), left.center().y);
    drag_to(cx, o.handle, from, at_edge);
    let marked = workspace_drop_target(None).expect("the right quarter is marked");
    assert!(
        near(
            marked,
            corners(edge, left.top(), left.right(), left.bottom())
        ),
        "{marked:?} in {left:?}"
    );
    release(cx, o.handle, at_edge);
    settle_all(cx, &o);
    let after = panels(cx, &o);
    assert_eq!(after.len(), before + 1, "{after:?}");
    assert_eq!(after[1].1, ["RB"], "beside the Bible's Panel: {after:?}");
    let (new, at, focused) = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        let new = ws
            .tabs()
            .find(|t| t.title == "RB" && t.id != bible)
            .unwrap();
        (new.id, new.history.current(), ws.focused())
    });
    assert_eq!(at, Some(rom(8, 28)));
    assert_eq!(focused, Some(new));
    pane::close(cx, o);
}

#[gpui_kit::test]
fn rom_8_28_dragged_from_a_commentary_onto_a_search_tab_searches_for_it_as_written(
    cx: &mut TestAppContext,
) {
    let (o, commentary) = romans(cx, "drag-onto-search");
    let bible = o.tab;
    let left = frame_of(cx, &o, bible);
    let panel = o
        .shell
        .read_with(cx, |s, _| s.session().workspace.panel_of(bible).unwrap());
    let out = run(
        cx,
        &o,
        "workspace.drop",
        json!({ "text": "love", "panel": panel.0 }),
    );
    let search = TabId(out["tab"].as_u64().unwrap());
    settle_all(cx, &o);
    let tabs = o
        .shell
        .read_with(cx, |s, _| s.session().workspace.tabs().count());
    let body = point(left.left() + px(120.0), left.center().y);
    let from = spot(cx, &o, commentary, "Rom 8:28", 0);
    drag_to(cx, o.handle, from, body);
    release(cx, o.handle, body);
    settle_all(cx, &o);
    let (count, query, focused) = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        (
            ws.tabs().count(),
            s.session().search_tab(search).unwrap().query.clone(),
            ws.focused(),
        )
    });
    assert_eq!(count, tabs, "no new Tab");
    assert_eq!(history_at(cx, &o, bible), Some(rom(8, 1)));
    assert_eq!(query, "Rom 8:28");
    assert_eq!(focused, Some(search));
    pane::close(cx, o);
}

#[gpui_kit::test]
fn a_selected_word_dragged_onto_a_tab_bar_searches_for_it_there_and_esc_cancels_a_drag(
    cx: &mut TestAppContext,
) {
    let (o, commentary) = romans(cx, "drag-word-tab-bar");
    let bible = o.tab;
    let left = frame_of(cx, &o, bible);
    let love = spot(cx, &o, commentary, "love", 0);
    pane::multi_click(cx, &o, love, 2);
    assert_eq!(selection_text(cx, &o, commentary).as_deref(), Some("love"));

    // Esc drops nothing, and the selection stays.
    let bar = point(left.center().x, left.top() + px(15.0));
    drag_to(cx, o.handle, love, bar);
    let edge = left.right() - left.size.width * 0.25;
    let bar_end = bar_bottom(cx, &o, left);
    let marked = workspace_drop_target(None).expect("the tab bar is marked");
    assert!(
        near(marked, corners(left.left(), left.top(), edge, bar_end)),
        "{marked:?} in {left:?}"
    );
    cx.update_window(o.handle, |_, w, cx| {
        w.press("escape", cx);
        w.frame(cx);
    })
    .unwrap();
    assert!(dragging(cx, &o).is_none());
    release(cx, o.handle, bar);
    assert!(!command_log(cx, &o).contains(&"workspace.drop"));
    assert_eq!(selection_text(cx, &o, commentary).as_deref(), Some("love"));

    // Dropped on the Bible Panel's tab bar: a Search for it, in that Panel.
    drag_to(cx, o.handle, love, bar);
    release(cx, o.handle, bar);
    settle_all(cx, &o);
    let (search, same_panel, query) = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        let search = ws
            .tabs()
            .find(|t| t.kind == TabKind::Tool(Tool::Search))
            .expect("a Search Tab")
            .id;
        (
            search,
            ws.panel_of(search) == ws.panel_of(bible),
            s.session().search_tab(search).unwrap().query.clone(),
        )
    });
    assert!(same_panel, "{search:?} in the Bible's Panel");
    assert_eq!(query, "love");
    pane::close(cx, o);
}

#[gpui_kit::test]
fn a_drag_started_inside_the_selection_moves_it_and_one_outside_selects_anew(
    cx: &mut TestAppContext,
) {
    let (o, commentary) = romans(cx, "drag-inside-selection");
    let love = spot(cx, &o, commentary, "love", 0);
    pane::multi_click(cx, &o, love, 2);
    // Dropped back on its own Tab: nothing happens.
    let elsewhere = spot(cx, &o, commentary, "things", 0);
    drag_to(cx, o.handle, love, elsewhere);
    release(cx, o.handle, elsewhere);
    assert_eq!(selection_text(cx, &o, commentary).as_deref(), Some("love"));
    assert!(!command_log(cx, &o).contains(&"workspace.drop"));
    // Started outside the selection: a new selection, as before.
    let good = spot(cx, &o, commentary, "good", 0);
    drag_to(cx, o.handle, elsewhere, good);
    release(cx, o.handle, good);
    let text = selection_text(cx, &o, commentary).unwrap();
    assert!(text.contains("work together for"), "{text:?}");
    pane::close(cx, o);
}

#[gpui_kit::test]
fn a_drag_carries_the_selection_only_from_text_inside_it(cx: &mut TestAppContext) {
    let (o, commentary) = romans(cx, "drag-selection-inside");
    let cpane = pane_of(cx, &o, commentary);
    let (unit, love_bytes) = pane::find_word_in(cx, &cpane, "love", 0);
    let love = spot(cx, &o, commentary, "love", 0);
    pane::multi_click(cx, &o, love, 2);
    // The right half of the selection's last glyph is in it, though the caret nearest there
    // is the selection's end.
    let e = glyph_rect(cx, &o, commentary, unit, love_bytes.start + 3);
    let right_half = point(e.right() - e.size.width / 4.0, e.center().y);
    let elsewhere = spot(cx, &o, commentary, "things", 0);
    drag_to(cx, o.handle, right_half, elsewhere);
    assert!(dragging(cx, &o).is_some(), "the selection is carried");
    release(cx, o.handle, elsewhere);
    settle_all(cx, &o);
    assert_eq!(selection_text(cx, &o, commentary).as_deref(), Some("love"));

    // The margin beside a selection that starts its line is not in it: a press there selects
    // anew, though the caret nearest there is the selection's start.
    let all = spot(cx, &o, commentary, "All", 0);
    pane::multi_click(cx, &o, all, 2);
    assert_eq!(selection_text(cx, &o, commentary).as_deref(), Some("All"));
    let first = glyph_rect(cx, &o, commentary, unit, 0);
    let margin = point(
        first.left() - px(obs_reading::view::MARGIN / 2.0),
        first.center().y,
    );
    let good = spot(cx, &o, commentary, "good", 0);
    drag_to(cx, o.handle, margin, good);
    assert!(dragging(cx, &o).is_none(), "nothing is carried");
    assert!(
        !cx.update(|cx| cx.has_active_drag()),
        "the drag that carries nothing is stopped"
    );
    release(cx, o.handle, good);
    let text = selection_text(cx, &o, commentary).unwrap();
    assert!(text.starts_with("All things work together"), "{text:?}");
    assert!(!command_log(cx, &o).contains(&"workspace.drop"));
    pane::close(cx, o);
}

/// The About Tab's Attribution is a reading pane whose drags egui throws away (`about_body`
/// keeps nothing of `reading_pane`'s output): a press inside its selection, dragged onto a
/// Bible, carries nothing, drops nothing and leaves the selection as it was.
#[gpui_kit::test]
fn a_drag_inside_the_about_tabs_attribution_selection_carries_nothing(cx: &mut TestAppContext) {
    let (o, _) = romans(cx, "drag-about-attribution");
    o.shell.update(cx, |s, _| {
        let mut e = s.session().library.get("rom-commentary").unwrap().clone();
        e.manifest.attribution = "Notes on Romans, given freely for the love of the text.".into();
        s.session_mut().library.add(e);
    });
    run(cx, &o, "resource.about", json!({ "id": "rom-commentary" }));
    let tab = o
        .shell
        .read_with(cx, |s, _| s.session().workspace.focused())
        .unwrap();
    let attribution = o
        .shell
        .read_with(cx, |s, cx| {
            let view = s.about_view(tab)?.read(cx);
            view.attribution().cloned()
        })
        .expect("the About Tab's Attribution");
    for _ in 0..400 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        if !attribution.read_with(cx, |p, _| p.view().has_pending()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    pane::frames(cx, o.handle, 2);
    let love = pane::word_spot_in(cx, &attribution, "love", 0);
    pane::multi_click(cx, &o, love, 2);
    let selected = |cx: &mut TestAppContext| {
        attribution.read_with(cx, |p, _| {
            p.selection().map(|sel| selected_text(&p.view().doc, &sel))
        })
    };
    assert_eq!(selected(cx).as_deref(), Some("love"));
    let left = frame_of(cx, &o, o.tab);
    let body = point(left.left() + px(120.0), left.center().y);
    drag_to(cx, o.handle, love, body);
    assert!(dragging(cx, &o).is_none(), "nothing is carried");
    assert!(
        !cx.update(|cx| cx.has_active_drag()),
        "the drag that carries nothing is stopped"
    );
    assert_eq!(workspace_drop_target(None), None, "nothing is marked");
    release(cx, o.handle, body);
    settle_all(cx, &o);
    assert!(!command_log(cx, &o).contains(&"workspace.drop"));
    assert_eq!(history_at(cx, &o, o.tab), Some(rom(8, 1)));
    assert_eq!(selected(cx).as_deref(), Some("love"), "the selection stays");
    pane::close(cx, o);
}

/// Esc stops a drag that no Panel has yet heard move: one that started on the press's first
/// move past GPUI's threshold. egui's stops a drag from the frame it starts.
#[gpui_kit::test]
fn esc_cancels_a_drag_before_it_moves_again(cx: &mut TestAppContext) {
    let (o, commentary) = romans(cx, "drag-esc-first-move");
    let from = spot(cx, &o, commentary, "Rom 8:28", 0);
    let to = point(from.x + px(12.0), from.y);
    cx.update_window(o.handle, |_, window, cx| {
        window.pointer_move(from, cx);
        window.frame(cx);
        window.pointer_down(from, cx);
        window.frame(cx);
        window.dispatch_event(
            MouseMoveEvent {
                position: to,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        cx.update(|cx| cx.has_active_drag()),
        "the reference is carried"
    );
    cx.update_window(o.handle, |_, w, cx| {
        w.press("escape", cx);
        w.frame(cx);
    })
    .unwrap();
    assert!(!cx.update(|cx| cx.has_active_drag()), "Esc stopped it");
    // Still held, moved onto the Bible's text and let go there: nothing drops.
    let left = frame_of(cx, &o, o.tab);
    let body = point(left.left() + px(120.0), left.center().y);
    cx.update_window(o.handle, |_, window, cx| {
        window.dispatch_event(
            MouseMoveEvent {
                position: body,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    assert_eq!(workspace_drop_target(None), None, "nothing is marked");
    release(cx, o.handle, body);
    settle_all(cx, &o);
    assert!(!command_log(cx, &o).contains(&"workspace.drop"));
    assert_eq!(history_at(cx, &o, o.tab), Some(rom(8, 1)));
    pane::close(cx, o);
}

/// The Esc that cancels a drag goes on to do its usual job, as egui's `workspace_drag` reads
/// the key without taking it: here it also closes the Find bar of the Tab with the keyboard.
#[gpui_kit::test]
fn the_esc_that_cancels_a_drag_also_closes_the_find_bar(cx: &mut TestAppContext) {
    let (o, commentary) = romans(cx, "drag-esc-find-bar");
    run(cx, &o, "tab.find", json!({ "tab": commentary.0 }));
    let cpane = pane_of(cx, &o, commentary);
    let find_open = |cx: &mut TestAppContext| cpane.read_with(cx, |p, _| p.find().is_some());
    assert!(find_open(cx));
    let love = spot(cx, &o, commentary, "love", 0);
    pane::multi_click(cx, &o, love, 2);
    assert_eq!(selection_text(cx, &o, commentary).as_deref(), Some("love"));
    assert!(find_open(cx));
    let left = frame_of(cx, &o, o.tab);
    let body = point(left.left() + px(120.0), left.center().y);
    drag_to(cx, o.handle, love, body);
    assert!(dragging(cx, &o).is_some());
    cx.update_window(o.handle, |_, w, cx| {
        w.press("escape", cx);
        w.frame(cx);
    })
    .unwrap();
    assert!(dragging(cx, &o).is_none(), "Esc cancelled the drag");
    assert!(!find_open(cx), "and closed the Find bar");
    release(cx, o.handle, body);
    assert!(!command_log(cx, &o).contains(&"workspace.drop"));
    pane::close(cx, o);
}

/// egui hands the drag its text directly; here "Genesis 32:1" is selected in the
/// Hebrew-numbered Bible's own text and dragged out with the pointer.
#[gpui_kit::test]
fn a_reference_selected_in_a_hebrew_numbered_bible_moves_an_english_one_to_the_same_verse(
    cx: &mut TestAppContext,
) {
    let (mut session, lab) = support::session("drag-hebrew-numbered");
    support::only(
        &mut session,
        &lab,
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            hebrew_numbered_citing(),
        ],
    );
    session.appearance.reduce_motion = true;
    let o = pane::open_session(cx, session, lab, "test-bible", "Gen 30:1");
    let tb = o.tab;
    let out = run(
        cx,
        &o,
        "resource.open",
        json!({ "id": "heb-cite", "split": true }),
    );
    let hci = TabId(out["tab"].as_u64().unwrap());
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": hci.0, "text": "Gen 32:2" }),
    );
    settle_all(cx, &o);
    let hpane = pane_of(cx, &o, hci);
    let (unit, bytes) = pane::find_word_in(cx, &hpane, "Genesis 32:1", 0);
    hpane.update(cx, |p, cx| {
        p.view_mut().selection = Some(Selection {
            anchor: DocPos {
                unit,
                byte: bytes.start,
            },
            head: DocPos {
                unit,
                byte: bytes.end,
            },
            granularity: Granularity::Grapheme,
        });
        cx.notify();
    });
    pane::frames(cx, o.handle, 2);
    assert_eq!(selection_text(cx, &o, hci).as_deref(), Some("Genesis 32:1"));
    let inside = pane::spot_in(cx, &hpane, unit, bytes.start + 2..bytes.start + 3);
    let left = frame_of(cx, &o, tb);
    let body = point(left.left() + px(120.0), left.center().y);
    drag_to(cx, o.handle, inside, body);
    release(cx, o.handle, body);
    settle_all(cx, &o);
    // HCI's 32:1 is the Standard (and TB's) 31:55.
    assert_eq!(history_at(cx, &o, tb), Some(ge(31, 55)));
    pane::close(cx, o);
}

#[gpui_kit::test]
fn a_resource_dragged_out_of_the_library_tab_opens_where_it_is_dropped(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("drag-library-tab");
    for r in [
        support::numbered_bible("test-bible", "Test Bible", "TB", false),
        support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
    ] {
        support::add_resource(&mut session, &lab, &r);
    }
    session.appearance.reduce_motion = true;
    let o = pane::open_session(cx, session, lab, "test-bible", "Gen 30:1");
    run(cx, &o, "library.open", json!({ "split": true }));
    settle_all(cx, &o);
    let left = frame_of(cx, &o, o.tab);
    let row = cx
        .update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            (w.elements().into_iter())
                .find(|e| e.label() == Some("HNUM Hebrew-numbered Bible"))
                .map(|e| e.bounds().center())
        })
        .unwrap()
        .expect("HNUM's row");
    let at_edge = point(left.right() - px(20.0), left.center().y);
    drag_to(cx, o.handle, row, at_edge);
    release(cx, o.handle, at_edge);
    settle_all(cx, &o);
    let after = panels(cx, &o);
    assert_eq!(after.len(), 3, "{after:?}");
    assert_eq!(after[1].1, ["HNUM"], "beside the left Panel: {after:?}");
    assert!(dragging(cx, &o).is_none());
    pane::close(cx, o);
}

/// TB at Genesis 30:1 with a Note on Genesis 30:1, and the Notes Tool open beside it.
fn note_on_tb(cx: &mut TestAppContext, name: &str) -> (Open, String) {
    let o = pane::open(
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
    );
    let (unit, start) = o
        .pane
        .read_with(cx, |p, _| p.view().doc.verse_position(ge(30, 1)).unwrap());
    let unit_id = o
        .pane
        .read_with(cx, |p, _| p.view().doc.units[unit].id.clone());
    let id = run(
        cx,
        &o,
        "annotation.note",
        json!({
            "resource": "test-bible",
            "start_unit": unit_id.as_str(),
            "start": start,
            "end": start + 3,
            "body": "Moved by dragging",
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    run(cx, &o, "tool.notes", json!({}));
    settle_notes(cx, &o);
    (o, id)
}

/// Frames until the Notes Tool's text is laid out.
fn settle_notes(cx: &mut TestAppContext, o: &Open) {
    let mut idle = 0;
    for _ in 0..400 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        let busy = o.shell.read_with(cx, |s, cx| {
            s.notes_view().is_some_and(|v| v.read(cx).has_pending())
        });
        idle = if busy { 0 } else { idle + 1 };
        if idle >= 3 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the Notes Tool never settled");
}

/// The card's reference, as the Notes Tool shows it.
fn card_reference(cx: &mut TestAppContext, o: &Open, id: &str) -> String {
    let v = o.shell.read_with(cx, |s, _| s.notes_view()).unwrap();
    v.read_with(cx, |v, _| {
        v.cards()
            .iter()
            .find(|c| c.annotation.id == id)
            .map(|c| c.reference.clone())
            .unwrap()
    })
}

/// The grip (its Note icon) of the one Note card.
fn note_grip(cx: &mut TestAppContext, o: &Open) -> Point<Pixels> {
    cx.update_window(o.handle, |_, w, cx| {
        w.frame(cx);
        w.find_by_label(obs_ui_gpui::notes::NOTE_GRIP)
            .bounds()
            .center()
    })
    .unwrap()
}

#[gpui_kit::test]
fn a_note_card_dragged_onto_a_verse_moves_there_after_confirming(cx: &mut TestAppContext) {
    let (o, id) = note_on_tb(cx, "drag-note-card");
    assert_eq!(card_reference(cx, &o, &id), "Genesis 30:1 (TB)");
    let (unit, byte) = o
        .pane
        .read_with(cx, |p, _| p.view().doc.verse_position(ge(30, 5)).unwrap());
    let target = pane::spot_of(cx, &o, unit, byte + 2..byte + 3);
    let question = "Move this Note from Genesis 30:1 (TB) to Genesis 30:5 (TB)?";

    // Cancel: it stays where it was.
    let grip = note_grip(cx, &o);
    drag_to(cx, o.handle, grip, target);
    release(cx, o.handle, target);
    let texts = shown_texts(cx, o.handle);
    assert!(texts.iter().any(|t| t == question), "{texts:?}");
    pane::click_label(cx, &o, "Cancel");
    assert!(o.shell.read_with(cx, |s, _| s.reanchor().is_none()));
    settle_notes(cx, &o);
    assert_eq!(card_reference(cx, &o, &id), "Genesis 30:1 (TB)");

    // Move: anchored on Genesis 30:5, as one undo step.
    let grip = note_grip(cx, &o);
    drag_to(cx, o.handle, grip, target);
    release(cx, o.handle, target);
    pane::click_label(cx, &o, "Move");
    settle_notes(cx, &o);
    assert_eq!(card_reference(cx, &o, &id), "Genesis 30:5 (TB)");
    assert!(
        command_log(cx, &o).contains(&"annotation.reattach"),
        "{:?}",
        command_log(cx, &o)
    );
    run(cx, &o, "edit.undo", json!({}));
    settle_notes(cx, &o);
    assert_eq!(card_reference(cx, &o, &id), "Genesis 30:1 (TB)");

    // The click way (no drag): select the text, then the card's menu, Move to selected text…:
    // the same Move Note box.
    pane::multi_click(cx, &o, target, 2);
    pane::click_label(cx, &o, obs_ui_gpui::notes::NOTE_MENU);
    pane::click_label(cx, &o, obs_ui_gpui::notes::MOVE_TO_SELECTED);
    let texts = shown_texts(cx, o.handle);
    assert!(texts.iter().any(|t| t == question), "{texts:?}");
    pane::click_label(cx, &o, "Cancel");
    settle_notes(cx, &o);
    assert_eq!(card_reference(cx, &o, &id), "Genesis 30:1 (TB)");
    pane::close(cx, o);
}

#[gpui_kit::test]
fn a_note_card_drops_only_on_a_resources_text(cx: &mut TestAppContext) {
    let (o, _) = note_on_tb(cx, "drag-note-targets");
    let tb = o.tab;
    let left = frame_of(cx, &o, tb);
    let pane_box = o.pane.read_with(cx, |p, _| p.bounds());
    let (text_left, _) = o.pane.read_with(cx, |p, _| {
        let [x, y] = p.view().text_origin;
        (px(x), px(y))
    });
    // The Tab's header (its reference box) lies between the tab bar and the text.
    let bar = bar_bottom(cx, &o, left);
    assert!(pane_box.top() > bar + px(8.0), "{pane_box:?} {left:?}");
    let grip = note_grip(cx, &o);
    // Held over `p`: whether anything is marked.
    let over = |cx: &mut TestAppContext, p: Point<Pixels>| {
        drag_to(cx, o.handle, grip, p);
        workspace_drop_target(None).is_some()
    };
    let notes_panel = panels(cx, &o)
        .into_iter()
        .find(|(_, titles)| titles.iter().any(|t| t == "Notes"))
        .map(|(f, _)| f)
        .expect("the Notes Tool's Panel");
    // The Notes Tool's Panel, the Bible's tab bar and right edge, the Tab's header and the
    // pane's margin beside the text: no target, so no mark; released there, nothing is
    // offered.
    for p in [
        notes_panel.center(),
        point(left.center().x, left.top() + px(15.0)),
        point(left.right() - px(10.0), left.center().y),
        point(text_left + px(20.0), pane_box.top() - px(6.0)),
        point(
            (pane_box.left() + text_left) / 2.0,
            (pane_box.top() + pane_box.bottom()) / 2.0,
        ),
    ] {
        assert!(!over(cx, p), "{p:?}");
        release(cx, o.handle, p);
        assert!(
            o.shell.read_with(cx, |s, _| s.reanchor().is_none()),
            "{p:?}"
        );
    }
    // With its Contents open, the Contents pane is no target either.
    run(cx, &o, "tab.contents", json!({ "tab": tb.0, "on": true }));
    settle_all(cx, &o);
    let contents = cx
        .update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            (w.elements().into_iter())
                .find(|e| format!("{:?}", e.path()).contains("contents-pane"))
                .map(|e| e.bounds())
        })
        .unwrap()
        .expect("the Contents pane");
    assert!(!over(cx, contents.center()), "{contents:?}");
    release(cx, o.handle, contents.center());
    // On the words themselves it is a target; Esc drops nothing.
    let (unit, byte) = o
        .pane
        .read_with(cx, |p, _| p.view().doc.verse_position(ge(30, 5)).unwrap());
    let word = pane::spot_of(cx, &o, unit, byte + 2..byte + 3);
    assert!(over(cx, word), "{word:?}");
    cx.update_window(o.handle, |_, w, cx| {
        w.press("escape", cx);
        w.frame(cx);
    })
    .unwrap();
    release(cx, o.handle, word);
    assert!(o.shell.read_with(cx, |s, _| s.reanchor().is_none()));
    // Words in the Panel's right quarter take it too (no new Panel for a Note): the body is
    // marked, and dropped there the Move Note box asks.
    run(cx, &o, "tab.contents", json!({ "tab": tb.0, "on": false }));
    settle_all(cx, &o);
    let left = frame_of(cx, &o, tb);
    let edge = left.right() - left.size.width * 0.25;
    let far = glyph_right_of(cx, &o, tb, edge);
    assert!(over(cx, far), "{far:?}");
    let marked = workspace_drop_target(None).unwrap();
    let bar = bar_bottom(cx, &o, left);
    assert!(
        near(
            marked,
            corners(left.left(), bar, left.right(), left.bottom())
        ),
        "{marked:?} in {left:?}"
    );
    release(cx, o.handle, far);
    let texts = shown_texts(cx, o.handle);
    assert!(texts.iter().any(|t| t == "Move Note"), "{texts:?}");
    pane::click_label(cx, &o, "Cancel");
    assert!(o.shell.read_with(cx, |s, _| s.reanchor().is_none()));
    pane::close(cx, o);
}

/// Drags across the Workspace draw only while the pointer moves: once a drop has landed, the
/// window asks for no more frames.
#[gpui_kit::test]
fn no_frames_are_asked_for_once_a_drop_has_landed(cx: &mut TestAppContext) {
    let (o, commentary) = romans(cx, "drag-idle");
    let left = frame_of(cx, &o, o.tab);
    let from = spot(cx, &o, commentary, "Rom 8:28", 0);
    let body = point(left.left() + px(120.0), left.center().y);
    drag_to(cx, o.handle, from, body);
    release(cx, o.handle, body);
    settle_all(cx, &o);
    pane::scheduled_frames(cx, &o);
    pane::close(cx, o);
}
