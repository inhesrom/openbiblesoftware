//! The Cross-references Tool (#51, #468) on GPUI's TestPlatform: the egui `reference_tests.rs`
//! tests of the Tool under the same names (John 3:16's ranked targets and Show all, a click
//! moving the Link set, a Ctrl/Cmd-click opening the ★ Bible in a new Tab), the Tool's parts of
//! `pane_states_tests.rs` (its empty, loading and error states, no blank Tab in an empty
//! Library, an unreadable preview said plainly), and the GPUI checks: the groups read on a
//! worker with one job poll a frame, no frame once idle, a link's popover read on a worker, the
//! keyboard, a restored Workspace starting the Tool afresh and the Tool floated into a window
//! of its own (#388); from the #468 review, a target's popover as egui's `reference_popup`
//! draws it (a failed read said plainly, the whole shortened line, read again when the library
//! changes, the ★ Bible on a row of its own, #495), each Passage's scroll place kept, a file moved as a library change, no frames on
//! the hint, missing-resource and error pages, the hint at the top left and the targets flush
//! with their heading; and `reference_tests.rs`' tests of a reference in a Resource's text: its
//! popover (`range_and_split_map_reference_popups_keep_one_preview_per_written_target`), and its
//! hover and click (`scripture_ref_and_zero_width_xref_hover_draw_worker_previews` and the click
//! tests, #504).
//! `missing_resource_tests.rs`' Tool test is in `tests/gpui/guides.rs`, the right-click menu's
//! in `tests/gpui/context_menu.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::time::Duration;

use gpui_kit::{AppContext as _, Modifiers, TestAppContext, px};
use obs_engine::{JobMode, TabId, TabKind, Tool};
use obs_scripture::{Book, Passage, Verse};
use obs_ui_gpui::cross_references::{EMPTY_HINT, LOAD_FAILED, LOADING, SHOW_EXAMPLE};
use serde_json::{Value, json};
use support::Driver as _;
use support::people::*;

fn john(n: u16) -> Verse {
    Verse::new(Book::John, 3, n)
}

/// Ports the egui test: each reference's hover draws its own worker preview and AccessKit
/// Link, and a click on it goes where its preview shows (#504's click half: the Bible's Link
/// set moves there, the Cross-references Tool opened beside it with it, as egui's `setup`
/// opens it). Name the four cases by span index: two inline objects share one anchor.
#[gpui_kit::test]
fn scripture_ref_and_zero_width_xref_hover_draw_worker_previews(cx: &mut TestAppContext) {
    use gpui_kit::point;
    use obs_layout::{InlineObject, UnitPos};
    use obs_model::{Span, SpanKind, UnitId};
    use obs_ui_gpui::reading::observed;
    use support::pane;

    let mut resource = obs_store::sample_resource();
    let unit = resource
        .units
        .iter_mut()
        .find(|u| u.id == UnitId::book(Book::John))
        .unwrap();
    unit.spans.retain(|s| {
        !matches!(
            s.kind,
            SpanKind::Xref { .. } | SpanKind::ScriptureRef { .. }
        )
    });
    let first = unit.spans.len();
    // The ranged link and one inline marker share a mid-text start, after a previous run.
    for (start, end, target) in [(17, 20, 17), (8, 8, 16), (8, 8, 17), (17, 17, 16)] {
        let targets = vec![Passage::verse(john(target))].into();
        unit.spans.push(Span {
            start,
            end,
            kind: if start == 8 {
                SpanKind::Xref { targets }
            } else {
                SpanKind::ScriptureRef { targets }
            },
        });
    }
    resource.manifest.content_hash = resource.content_hash();
    let (mut session, lab) =
        support::session_with("reading-reference-objects", JobMode::Threads(1));
    only(&mut session, &lab, &[resource]);
    session.appearance.reduce_motion = true;
    let o = pane::open_session(cx, session, lab, "kjv-sample", "Jn 3:16");
    // The Tool watches the Bible's Link set, as in the egui `setup`.
    pane::run(cx, &o, "tab.link", json!({ "tab": o.tab.0, "set": "A" }));
    let tool = o.shell.update(cx, |s, cx| {
        cx.notify();
        s.run("tool.cross_references", &json!({ "split": true }))
            .and_then(|v| v["tab"].as_u64())
            .map(TabId)
            .expect("the Tool")
    });
    let at_of = |cx: &mut TestAppContext, tab: TabId| {
        o.shell.read_with(cx, |s, _| {
            s.session().workspace.tab(tab).unwrap().history.current()
        })
    };
    pane::settle(cx, &o);
    assert!(
        o.shell.read_with(cx, |s, _| {
            let ws = &s.session().workspace;
            ws.tab(tool).unwrap().link.is_some()
                && ws.tab(tool).unwrap().link == ws.tab(o.tab).unwrap().link
        }),
        "the Tool is in the Bible's Link set"
    );
    let (spots, after) = o.pane.read_with(cx, |p, _| {
        let view = p.view();
        let [ox, oy] = view.text_origin;
        let mut spots = [None; 4];
        let mut after = None;
        for (block, top, laid) in view.laid_in_view(f32::from(p.bounds().size.height)) {
            if view.doc.units[view.doc.blocks[block].unit].id != UnitId::book(Book::John) {
                continue;
            }
            for line in &laid.lines {
                for item in &line.items {
                    for (bytes, x0, x1) in item.clusters() {
                        let x = (x0 + x1) / 2.0;
                        let y = top + (line.top + line.bottom) / 2.0;
                        let at = point(px(ox + x), px(oy + y));
                        let span = match laid.to_unit(bytes.start) {
                            Some(UnitPos::Text(17)) => first,
                            Some(UnitPos::Text(8)) => {
                                assert_eq!(
                                    view.reference_at(x, y),
                                    None,
                                    "following text is not a reference"
                                );
                                after = Some(at);
                                continue;
                            }
                            Some(UnitPos::Object {
                                object: InlineObject::ScriptureReference { span },
                                ..
                            }) => span,
                            _ => continue,
                        };
                        assert_eq!(view.reference_at(x, y).map(|(_, span)| span), Some(span));
                        spots[span - first] = Some(at);
                    }
                }
            }
        }
        (
            spots.map(|at| at.expect("reference glyph")),
            after.expect("following text glyph"),
        )
    });
    let labels = ["John 3:17", "John 3:16", "John 3:17", "John 3:16"];
    let shared_anchor_marker = spots[3];
    for (i, (at, label)) in spots.into_iter().zip(labels).enumerate() {
        pane::dispatch_move(cx, &o, at);
        let expected = if label.ends_with(":17") {
            "For God sent not"
        } else {
            "For God so loved"
        };
        for _ in 0..300 {
            if observed::snippets()
                .iter()
                .any(|text| text.starts_with(expected))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            cx.run_until_parked();
            pane::frames(cx, o.handle, 1);
        }
        assert!(
            observed::snippets()
                .iter()
                .any(|text| text.starts_with(expected)),
            "preview for {label}"
        );
        let description = format!("Go to {label}");
        // These are the same child records that ParaElement passes to AccessKit's synthetic
        // subtree builder, translated from block to window coordinates.
        assert!(
            observed::paragraphs()
                .iter()
                .any(|p| p.links.iter().any(|link| {
                    let (x0, y0, x1, y1) = link.rect;
                    let covers = |at: gpui_kit::Point<gpui_kit::Pixels>| {
                        (x0..=x1).contains(&f32::from(at.x - p.bounds.origin.x))
                            && (y0..=y1).contains(&f32::from(at.y - p.bounds.origin.y))
                    };
                    link.description.as_deref() == Some(description.as_str())
                        && if i == 0 {
                            link.label == "the" && covers(at) && !covers(shared_anchor_marker)
                        } else {
                            link.label == label && covers(at)
                        }
                })),
            "separate Link at {at:?} for {label}"
        );
        // The AccessKit nodes handed to GPUI's subtree builder (#494 review P2 5): reference
        // `i`'s is a Link at the same place, in device pixels, keyed by its own span, and no
        // two nodes of a paragraph share a key, so their synthetic ids differ (GPUI hashes the
        // key with the paragraph's id; the markers on one byte are two nodes).
        let scale = cx
            .update_window(o.handle, |_, window, _| window.scale_factor())
            .unwrap();
        let paragraphs = observed::paragraphs();
        for p in &paragraphs {
            let keys: std::collections::BTreeSet<usize> =
                p.link_nodes.iter().map(|(key, _)| *key).collect();
            assert_eq!(keys.len(), p.link_nodes.len(), "{:?}", p.link_nodes);
        }
        let (x, y) = (
            f64::from(f32::from(at.x) * scale),
            f64::from(f32::from(at.y) * scale),
        );
        let node = (paragraphs.iter())
            .flat_map(|p| &p.link_nodes)
            .find(|(key, _)| *key == first + i)
            .map(|(_, node)| node)
            .unwrap_or_else(|| panic!("no node for {label}"));
        let r = node.bounds().expect("its bounds");
        assert_eq!(node.role(), gpui_kit::accesskit::Role::Link);
        assert_eq!(node.description(), Some(description.as_str()));
        assert_eq!(node.label(), Some(if i == 0 { "the" } else { label }));
        assert!(
            (r.x0..=r.x1).contains(&x) && (r.y0..=r.y1).contains(&y),
            "{label}'s node at {r:?} covers {at:?} ×{scale}"
        );
        cx.update_window(o.handle, |_, window, _| {
            let texts = gpui_base::test_support::texts(window);
            let center = |text| {
                texts
                    .iter()
                    .find(|t| {
                        t.text() == text
                            && format!("{:?}", t.path()).contains("preview-preferred-bible")
                    })
                    .unwrap_or_else(|| panic!("no {text} in the preview's preferred Bible row"))
                    .bounds()
                    .center()
            };
            let star = center("[star-filled]");
            let name = center("KJV");
            assert!(star.x < name.x && (star.y - name.y).abs() < px(6.0));
        })
        .unwrap();
        pane::click(cx, &o, at);
        pane::settle(cx, &o);
        assert_eq!(
            at_of(cx, tool),
            Some(john(if label.ends_with(":17") { 17 } else { 16 })),
            "click navigates the same target as the preview"
        );
        pane::run(
            cx,
            &o,
            "tab.go",
            json!({ "tab": o.tab.0, "text": "Jn 3:16" }),
        );
        pane::settle(cx, &o);
    }
    assert_eq!(
        o.shell.read_with(cx, |s, _| s.passage_previews().reads()),
        2,
        "four hovers over two passages reuse worker results"
    );
    pane::dispatch_move(cx, &o, after);
    assert!(
        o.shell
            .read_with(cx, |s, _| s.reference_preview().is_none())
    );
    pane::close(cx, o);
}

/// A cold hover in a floating pane must finish from that window's requested frames alone.
#[gpui_kit::test]
fn a_cold_reading_hover_finishes_in_its_floating_window(cx: &mut TestAppContext) {
    use gpui_kit::InputEvent as _;
    use support::pane;
    let (mut session, lab) = support::session_with("floating-reference-hover", JobMode::Threads(1));
    support::add_resource(
        &mut session,
        &lab,
        &support::commentary_citing_genesis_1_1(),
    );
    session.appearance.reduce_motion = true;
    let mut o = pane::open_session(cx, session, lab, "refs-test", "John 1:1");
    let main = o.handle;
    pane::run(cx, &o, "tab.float", json!({"tab": o.tab.0}));
    o.handle = o.shell.read_with(cx, |s, _| {
        s.floating_window(s.floating_windows()[0]).unwrap()
    });
    pane::settle(cx, &o);
    let at = pane::word_spot(cx, &o, "Genesis", 0);
    assert_eq!(
        o.shell.read_with(cx, |s, _| s.passage_previews().reads()),
        0
    );
    cx.update_window(o.handle, |_, window, cx| {
        window.dispatch_event(
            gpui_kit::MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers: gpui_kit::Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    // Only the frames the floating window asks for, waiting for the worker as the main
    // window's test does (at most 300 × 5 ms) rather than `pane::scheduled_frames`' 400
    // back-to-back frames, which a slow worker on a loaded machine could outlast.
    let drawn = || {
        obs_ui_gpui::reading::observed::snippets()
            .iter()
            .any(|text| text.starts_with("In the beginning God created"))
    };
    for _ in 0..300 {
        cx.run_until_parked();
        let asked = cx
            .update_window(o.handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        cx.run_until_parked();
        if drawn() {
            break;
        }
        assert!(
            asked > 0,
            "the window stopped asking for frames before the preview"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(drawn(), "the preview is drawn in its window");
    assert_eq!(
        o.shell.read_with(cx, |s, _| s.passage_previews().reads()),
        1
    );
    o.handle = main;
    pane::close(cx, o);
}

/// The OpenBible.info excerpt; with `extra`, low-voted targets John 3:17-20 too, inside the
/// sample Bible (the egui `setup`'s).
fn references(extra: bool) -> obs_model::Resource {
    let options = obs_formats::DatasetOptions {
        resource_id: "openbible".into(),
        title: "OpenBible.info".into(),
        ..Default::default()
    };
    let (mut references, _) = obs_formats::import_openbible_cross_references(
        include_str!("../../../formats/tests/assets/openbible/cross-references-excerpt.txt"),
        &options,
    )
    .unwrap();
    if extra {
        for n in 17..21 {
            references.cross_references.push(obs_model::CrossReference {
                from: Passage::verse(john(16)),
                to: Passage::verse(john(n)),
                votes: 21 - i32::from(n),
            });
        }
        references.cross_references.sort();
        references.manifest.content_hash = references.content_hash();
    }
    references
}

/// The egui `setup`: the KJV sample Bible and the OpenBible.info excerpt, the default layout,
/// its Bible at John 3:16, and a Cross-references Tool opened beside it, its rows in. Returns
/// the window, the Bible and the Tool.
fn setup(cx: &mut TestAppContext, name: &str, extra: bool, mode: JobMode) -> (Open, TabId, TabId) {
    let o = setup_with(
        cx,
        name,
        &[obs_store::sample_resource(), references(extra)],
        mode,
    );
    let bible = tab_of(cx, &o, &TabKind::Resource("kjv-sample".into())).expect("the Bible");
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": bible.0, "text": "Jn 3:16" }),
    );
    let tool = open_tab(cx, &o, "tool.cross_references", json!({ "split": true }));
    until(cx, &o, "the Cross-references", |cx, o| {
        find_in(cx, o, tool, "John 11:25-26").is_some()
    });
    (o, bible, tool)
}

/// Draws the frames the window asks for until it asks for none, so nothing moves under a
/// click (the one-line previews come a frame at a time).
fn still(cx: &mut TestAppContext, o: &Open) {
    settle(cx, o);
    assert!(
        scheduled_frames(cx, o).is_some(),
        "the window kept asking for frames: {:?}",
        texts(cx, o)
    );
}

/// Click the text `text` in Tab `tab`'s view.
fn click_text(cx: &mut TestAppContext, o: &Open, tab: TabId, text: &str, modifiers: Modifiers) {
    let at = find_in(cx, o, tab, text)
        .unwrap_or_else(|| panic!("no {text:?}: {:?}", texts(cx, o)))
        .center();
    click_at(cx, o, at, modifiers);
}

fn tabs(cx: &mut TestAppContext, o: &Open) -> usize {
    o.shell
        .read_with(cx, |s, _| s.session().workspace.tabs().count())
}

fn link_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<char> {
    o.shell
        .read_with(cx, |s, _| s.session().workspace.tab(tab).unwrap().link)
}

/// Ports `reference_tests.rs::cross_references_follow_john_3_16_ranked_snapshot_and_show_all`:
/// the Tool joins the Bible's Link set at John 3:16; its targets show ranked, the top eight;
/// Show all shows the rest; a click on a target moves the Link set (the Bible follows), and the
/// Passage with no Cross-references says so, its Show all forgotten.
#[gpui_kit::test]
fn cross_references_follow_john_3_16_ranked_snapshot_and_show_all(cx: &mut TestAppContext) {
    let (o, bible, tool) = setup(cx, "xrefs-rows", true, JobMode::Inline);
    assert_eq!(link_of(cx, &o, tool), Some('A'));
    assert_eq!(verse_of(cx, &o, tool), Some(john(16)));
    let labels = [
        "John 11:25-26",
        "John 6:40",
        "1 Tim 1:15-16",
        "John 1:29",
        "Eph 2:4",
        "John 1:18",
        "John 3:17",
        "John 3:18",
    ];
    let snapshot = shown(cx, &o)
        .into_iter()
        .filter(|s| s.in_tab(tool) && labels.contains(&s.text.as_str()))
        .map(|s| s.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(snapshot, labels.join("\n"));
    assert!(find_in(cx, &o, tool, "John 3:19").is_none());
    still(cx, &o);
    let all = control_in(cx, &o, tool, "Show all").expect("Show all");
    click_at(cx, &o, all.center(), Modifiers::default());
    assert!(find_in(cx, &o, tool, "John 3:19").is_some());
    assert!(find_in(cx, &o, tool, "John 3:20").is_some());
    assert!(control_in(cx, &o, tool, "Show less").is_some());
    assert_eq!(
        o.shell.read_with(cx, |s, _| s.expanded_references(tool)),
        [john(16)]
    );
    // A clicked Standard target drives the Tool's Link set and the Bible follows it.
    still(cx, &o);
    click_text(cx, &o, tool, "John 3:17", Modifiers::default());
    frames(cx, &o, 1);
    assert_eq!(verse_of(cx, &o, bible), Some(john(17)));
    assert_eq!(verse_of(cx, &o, tool), Some(john(17)));
    until(cx, &o, "None in your library", |cx, o| {
        shown(cx, o)
            .iter()
            .any(|s| s.in_tab(tool) && s.text.starts_with("None in your library"))
    });
    assert!(
        o.shell
            .read_with(cx, |s, _| s.expanded_references(tool))
            .is_empty()
    );
    close(cx, o);
}

/// Ports `reference_tests.rs::reference_new_tab_inherits_link_set_and_jumps_after_loading_verse_map`:
/// a Ctrl/Cmd-click on a target opens the ★ Bible in a new Tab, in the Tool's Link set, at the
/// target once its Verse map is read.
#[gpui_kit::test]
fn reference_new_tab_inherits_link_set_and_jumps_after_loading_verse_map(cx: &mut TestAppContext) {
    let (o, _bible, _tool) = setup(cx, "xrefs-new-tab", true, JobMode::Inline);
    let count = tabs(cx, &o);
    still(cx, &o);
    let tool = tab_of(cx, &o, &TabKind::Tool(Tool::CrossReferences)).unwrap();
    let new_tab = cx.update(|cx| Modifiers::secondary_key(cx));
    click_text(cx, &o, tool, "John 3:17", new_tab);
    settle(cx, &o);
    assert_eq!(tabs(cx, &o), count + 1);
    let new = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, new),
        Some(TabKind::Resource("kjv-sample".into()))
    );
    assert_eq!(link_of(cx, &o, new), Some('A'));
    assert_eq!(verse_of(cx, &o, new), Some(john(17)));
    close(cx, o);
}

/// Where reference span `span` (of its unit) is drawn in Tab `tab`'s pane, in window points
/// (the egui `reference_spot`).
fn reference_spot(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
    span: usize,
) -> gpui_kit::Point<gpui_kit::Pixels> {
    let pane = o
        .shell
        .read_with(cx, |s, _| s.pane(tab).cloned())
        .expect("a reading pane");
    pane.read_with(cx, |p, _| {
        let view = p.view();
        let [ox, oy] = view.text_origin;
        for (_, top, laid) in view.laid_in_view(f32::from(p.bounds().size.height)) {
            for line in &laid.lines {
                for item in &line.items {
                    for (_, x0, x1) in item.clusters() {
                        let x = (x0 + x1) / 2.0;
                        let y = top + (line.top + line.bottom) / 2.0;
                        if view.reference_at(x, y).is_some_and(|(_, s)| s == span) {
                            return gpui_kit::point(px(ox + x), px(oy + y));
                        }
                    }
                }
            }
        }
        panic!("reference glyph not laid out");
    })
}

/// A Lexicon whose one entry cites John 3:17 (the egui tests' Abbott-Smith fixture), and that
/// reference's span.
fn reference_lexicon() -> (obs_model::Resource, usize) {
    let (resource, _) = obs_formats::import_abbott_smith(
        &obs_formats::LexiconOptions {
            resource_id: "reference-lexicon".into(),
            ..Default::default()
        },
        r#"<TEI><body><entry n="test|G1"><ref osisRef="John.3.17">John 3:17</ref></entry></body></TEI>"#,
    )
    .unwrap();
    let span = resource.units[0]
        .spans
        .iter()
        .position(|s| matches!(s.kind, obs_model::SpanKind::ScriptureRef { .. }))
        .unwrap();
    (resource, span)
}

/// The egui `setup` with the reference Lexicon in the library too, opened in a new Tab from
/// the Bible (so in its Link set): the window, the Bible, the Tool, the Lexicon and its
/// reference's span.
fn setup_lexicon(cx: &mut TestAppContext, name: &str) -> (Open, TabId, TabId, TabId, usize) {
    let (lexicon, span) = reference_lexicon();
    let o = setup_with(
        cx,
        name,
        &[obs_store::sample_resource(), references(false), lexicon],
        JobMode::Inline,
    );
    let bible = tab_of(cx, &o, &TabKind::Resource("kjv-sample".into())).expect("the Bible");
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": bible.0, "text": "Jn 3:16" }),
    );
    let tool = open_tab(cx, &o, "tool.cross_references", json!({ "split": true }));
    until(cx, &o, "the Cross-references", |cx, o| {
        find_in(cx, o, tool, "John 11:25-26").is_some()
    });
    o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.focus(bible);
        cx.notify();
    });
    let lexicon = open_tab(
        cx,
        &o,
        "resource.open",
        json!({ "id": "reference-lexicon" }),
    );
    still(cx, &o);
    (o, bible, tool, lexicon, span)
}

/// Ports `reference_tests.rs::linked_lexicon_reference_click_moves_bible_without_moving_lexicon`:
/// a click on a Scripture reference in a linked Lexicon's entry moves its Link set (the Bible
/// and the Tool), not the Lexicon, and opens no Tab.
#[gpui_kit::test]
fn linked_lexicon_reference_click_moves_bible_without_moving_lexicon(cx: &mut TestAppContext) {
    let (o, bible, tool, lexicon, span) = setup_lexicon(cx, "xrefs-lexicon-click");
    assert_eq!(link_of(cx, &o, lexicon), Some('A'));
    assert_eq!(
        o.shell.read_with(cx, |s, _| s
            .session()
            .workspace
            .tab(lexicon)
            .unwrap()
            .key_schemes
            .clone()),
        [
            obs_model::KeyScheme::StrongsNumber,
            obs_model::KeyScheme::Lemma
        ]
    );
    let location = (verse_of(cx, &o, lexicon), key_of(cx, &o, lexicon));
    let count = tabs(cx, &o);
    let spot = reference_spot(cx, &o, lexicon, span);
    click_at(cx, &o, spot, Modifiers::default());
    settle(cx, &o);
    assert_eq!(verse_of(cx, &o, bible), Some(john(17)));
    assert_eq!(verse_of(cx, &o, tool), Some(john(17)));
    assert_eq!(
        (verse_of(cx, &o, lexicon), key_of(cx, &o, lexicon)),
        location
    );
    assert_eq!(tabs(cx, &o), count);
    close(cx, o);
}

/// A press on a Scripture reference held past egui's `max_click_duration` (0.8 s) is no click
/// (the #506 review's P2 3): the Link set stays where it was; held less, it goes there.
#[gpui_kit::test]
fn a_reference_pressed_longer_than_a_click_does_not_go_there(cx: &mut TestAppContext) {
    use gpui_kit::{InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
    let (o, bible, tool, lexicon, span) = setup_lexicon(cx, "xrefs-long-press");
    let spot = reference_spot(cx, &o, lexicon, span);
    let press_held = |cx: &mut TestAppContext, held: Duration| {
        let modifiers = Modifiers::default();
        cx.update_window(o.handle, |_, window, cx| {
            for e in [
                MouseMoveEvent {
                    position: spot,
                    pressed_button: None,
                    modifiers,
                }
                .to_platform_input(),
                MouseDownEvent {
                    button: MouseButton::Left,
                    position: spot,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }
                .to_platform_input(),
            ] {
                window.dispatch_event(e, cx);
                window.frame(cx);
            }
        })
        .unwrap();
        cx.executor().advance_clock(held);
        cx.update_window(o.handle, |_, window, cx| {
            window.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Left,
                    position: spot,
                    modifiers,
                    click_count: 1,
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        })
        .unwrap();
        settle(cx, &o);
    };
    press_held(
        cx,
        obs_ui_gpui::reading::MAX_CLICK_DURATION + Duration::from_millis(100),
    );
    for tab in [bible, tool] {
        assert_eq!(
            verse_of(cx, &o, tab),
            Some(john(16)),
            "a long press went there"
        );
    }
    press_held(cx, Duration::from_millis(500));
    for tab in [bible, tool] {
        assert_eq!(verse_of(cx, &o, tab), Some(john(17)), "a click goes there");
    }
    close(cx, o);
}

/// A Ctrl/Cmd-click on a Scripture reference in a Resource's text opens the ★ Bible in a new
/// Tab there, though the Lexicon is linked (egui's `reference_navigate` with `new_tab`; the
/// #506 review's P2 7); the Lexicon stays where it was.
#[gpui_kit::test]
fn a_ctrl_or_cmd_click_on_a_reference_in_a_pane_opens_it_in_a_new_tab(cx: &mut TestAppContext) {
    let (o, _bible, _tool, lexicon, span) = setup_lexicon(cx, "xrefs-lexicon-new-tab");
    let location = (verse_of(cx, &o, lexicon), key_of(cx, &o, lexicon));
    let count = tabs(cx, &o);
    let spot = reference_spot(cx, &o, lexicon, span);
    let secondary = cx.update(|cx| Modifiers::secondary_key(cx));
    click_at(cx, &o, spot, secondary);
    settle(cx, &o);
    assert_eq!(tabs(cx, &o), count + 1, "a new Tab");
    let new = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, new),
        Some(TabKind::Resource("kjv-sample".into()))
    );
    assert_eq!(verse_of(cx, &o, new), Some(john(17)));
    assert_eq!(
        (verse_of(cx, &o, lexicon), key_of(cx, &o, lexicon)),
        location
    );
    close(cx, o);
}

/// A click on a Scripture reference in an unlinked Resource's text opens the ★ Bible there in
/// a new Tab, moving no other Tab (egui's `reference_navigate` from text; the #506 review's
/// P2 7).
#[gpui_kit::test]
fn an_unlinked_panes_reference_click_opens_the_star_bible_in_a_new_tab(cx: &mut TestAppContext) {
    let (o, bible, tool, lexicon, span) = setup_lexicon(cx, "xrefs-unlinked-click");
    run(cx, &o, "tab.link", json!({ "tab": lexicon.0, "set": "" }));
    still(cx, &o);
    assert_eq!(link_of(cx, &o, lexicon), None);
    let count = tabs(cx, &o);
    let spot = reference_spot(cx, &o, lexicon, span);
    click_at(cx, &o, spot, Modifiers::default());
    settle(cx, &o);
    assert_eq!(tabs(cx, &o), count + 1, "a new Tab");
    let new = focused(cx, &o).unwrap();
    assert!(![bible, tool, lexicon].contains(&new));
    assert_eq!(
        kind_of(cx, &o, new),
        Some(TabKind::Resource("kjv-sample".into()))
    );
    assert_eq!(verse_of(cx, &o, new), Some(john(17)));
    for tab in [bible, tool] {
        assert_eq!(verse_of(cx, &o, tab), Some(john(16)), "the Link set moved");
    }
    close(cx, o);
}

/// The pointer on a Scripture reference in a Resource's text is a pointing hand (the egui
/// pane's `PointingHand`; the #506 review's P2 7); off it, the pane asks for none.
#[gpui_kit::test]
fn the_pointer_on_a_reference_in_a_pane_is_a_pointing_hand(cx: &mut TestAppContext) {
    let (o, _bible, _tool, lexicon, span) = setup_lexicon(cx, "xrefs-hand");
    let spot = reference_spot(cx, &o, lexicon, span);
    let pane = o
        .shell
        .read_with(cx, |s, _| s.pane(lexicon).cloned())
        .expect("the Lexicon's pane");
    let bounds = pane.read_with(cx, |p, _| p.bounds());
    let hand = |cx: &mut TestAppContext, at: gpui_kit::Point<gpui_kit::Pixels>| {
        cx.update_window(o.handle, |_, window, cx| window.pointer_move(at, cx))
            .unwrap();
        frames(cx, &o, 2);
        obs_ui_gpui::reading::observed::overlays()
            .iter()
            .find(|ov| ov.pane == bounds)
            .expect("the Lexicon's pane painted")
            .pointing_hand
    };
    assert!(hand(cx, spot), "no pointing hand on the reference");
    let below = gpui_kit::point(bounds.left() + px(2.0), bounds.bottom() - px(4.0));
    assert!(!hand(cx, below), "a pointing hand off the reference");
    close(cx, o);
}

/// Ports `reference_tests.rs::a_pending_reference_click_does_not_move_a_restored_layout`, in
/// part: GPUI resolves a reference's targets as it is clicked (the egui click waits for its
/// worker, `pending_clicks`), so a click lands at once and nothing of it is left to move the
/// Layout restored after it; the restored Tab that took the Lexicon's id stays where the
/// snapshot put it.
#[gpui_kit::test]
fn a_pending_reference_click_does_not_move_a_restored_layout(cx: &mut TestAppContext) {
    let (o, bible, _tool, lexicon, span) = setup_lexicon(cx, "xrefs-restore-click");
    assert_eq!(verse_of(cx, &o, bible), Some(john(16)));
    // The Layout as saved: the linked Bible at John 3:16.
    let saved = o
        .shell
        .read_with(cx, |s, _| s.session().workspace.snapshot());
    let spot = reference_spot(cx, &o, lexicon, span);
    click_at(cx, &o, spot, Modifiers::default());
    assert_eq!(
        verse_of(cx, &o, bible),
        Some(john(17)),
        "the click lands at once"
    );
    o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.restore(saved);
        cx.notify();
    });
    settle(cx, &o);
    assert!(
        o.shell
            .read_with(cx, |s, _| s.session().workspace.tab(lexicon).is_some())
    );
    assert_eq!(
        verse_of(cx, &o, bible),
        Some(john(16)),
        "a click made before the restore must not move the restored Layout"
    );
    close(cx, o);
}

/// Ports `reference_tests.rs::descending_scripture_reference_click_keeps_first_written_target`:
/// a reference written "John 3:17, 16" in a Bible with a Verse map goes to its first written
/// target, 3:17, which the Bible and the Tool show.
#[gpui_kit::test]
fn descending_scripture_reference_click_keeps_first_written_target(cx: &mut TestAppContext) {
    use obs_scripture::{Standard, VerseMap, VerseMapEntry};
    let mut resource = obs_store::sample_resource();
    resource.verse_map = Some(VerseMap::new(
        [16, 17]
            .map(|n| VerseMapEntry {
                verse: john(n),
                last: n,
                standard: Some(Passage::verse(john(n))),
            })
            .into(),
        vec![],
        &Standard,
    ));
    let unit = resource
        .units
        .iter_mut()
        .find(|u| u.id == obs_model::UnitId::book(Book::John))
        .unwrap();
    unit.spans.push(obs_model::Span {
        start: 0,
        end: 3,
        kind: obs_model::SpanKind::ScriptureRef {
            targets: vec![Passage::verse(john(17)), Passage::verse(john(16))].into(),
        },
    });
    let span = unit.spans.len() - 1;
    // As the egui test, the Bible is read so (its Verse map not one a file could hold).
    let (mut session, lab) = support::session_with("xrefs-descending-click", JobMode::Inline);
    only(
        &mut session,
        &lab,
        &[obs_store::sample_resource(), references(false)],
    );
    let o = open_session(cx, session, lab);
    o.shell.update(cx, |s, _| {
        s.set_resource_doc(
            "kjv-sample",
            std::sync::Arc::new(obs_reading::ReadingDoc::from_resource(resource)),
        );
    });
    run(cx, &o, "layout.reset", json!({}));
    let bible = tab_of(cx, &o, &TabKind::Resource("kjv-sample".into())).expect("the Bible");
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": bible.0, "text": "Jn 3:16" }),
    );
    let tool = open_tab(cx, &o, "tool.cross_references", json!({ "split": true }));
    until(cx, &o, "the Cross-references", |cx, o| {
        find_in(cx, o, tool, "John 11:25-26").is_some()
    });
    still(cx, &o);
    let spot = reference_spot(cx, &o, bible, span);
    click_at(cx, &o, spot, Modifiers::default());
    settle(cx, &o);
    for tab in [bible, tool] {
        assert_eq!(verse_of(cx, &o, tab), Some(john(17)));
    }
    close(cx, o);
}

/// Ports `reference_tests.rs::reference_clicks_preserve_standard_target_with_non_reversible_maps`:
/// going to John 3:17 from a Bible whose Verse map has it Absent, merged into 3:16, or with no
/// Verse before it moves the Link set (the Tool) to the Standard 3:17, while the Bible stays at
/// the Verse it can show; a Ctrl/Cmd-click on the Tool's John 3:17 opens a ★ Bible so mapped,
/// which opens at 3:16 (or its first Verse when none is before 3:17) without moving the Link
/// set off 3:17.
#[gpui_kit::test]
fn reference_clicks_preserve_standard_target_with_non_reversible_maps(cx: &mut TestAppContext) {
    use obs_scripture::{Standard, VerseMap, VerseMapEntry};
    for case in ["absent", "merged", "no-preceding"] {
        for new_tab in [false, true] {
            let name = format!("xrefs-{case}-{new_tab}");
            let (o, bible, tool) = setup(cx, &name, true, JobMode::Inline);
            let native = john(if case == "no-preceding" { 18 } else { 16 });
            let map = VerseMap::new(
                vec![VerseMapEntry {
                    verse: native,
                    last: native.verse,
                    standard: Some(if case == "merged" {
                        Passage::new(native, john(17)).unwrap()
                    } else {
                        Passage::verse(native)
                    }),
                }],
                if case == "merged" {
                    vec![]
                } else {
                    vec![john(17)]
                },
                &Standard,
            );
            let destination = if new_tab {
                // The open Bible stays identity-numbered; the ★ Bible opened next is read
                // with an Absent or merged 3:17, so its own Verse must not be broadcast.
                let mut resource = obs_store::sample_resource();
                resource.verse_map = Some(map);
                o.shell.update(cx, |s, _| {
                    s.set_resource_doc(
                        "kjv-sample",
                        std::sync::Arc::new(obs_reading::ReadingDoc::from_resource(resource)),
                    );
                });
                still(cx, &o);
                let secondary = cx.update(|cx| Modifiers::secondary_key(cx));
                click_text(cx, &o, tool, "John 3:17", secondary);
                settle(cx, &o);
                focused(cx, &o).unwrap()
            } else {
                o.shell.update(cx, |s, cx| {
                    s.session_mut().workspace.tab_mut(bible).unwrap().verse_map =
                        Some(std::sync::Arc::new(map));
                    s.reference_navigate(bible, Passage::verse(john(17)), false, cx);
                    cx.notify();
                });
                settle(cx, &o);
                bible
            };
            assert_eq!(link_of(cx, &o, destination), Some('A'), "{name}");
            // No preceding Verse leaves a new view at its first Verse; an existing view
            // stays at its location. Neither fallback becomes the Link set's target.
            let expected = if case == "no-preceding" && new_tab {
                Verse::new(Book::Psalms, 3, 0)
            } else {
                john(16)
            };
            assert_eq!(verse_of(cx, &o, destination), Some(expected), "{name}");
            assert_eq!(verse_of(cx, &o, tool), Some(john(17)), "{name}");
            if new_tab {
                assert_eq!(verse_of(cx, &o, bible), Some(john(17)), "{name}");
            }
            close(cx, o);
        }
    }
}

/// Hovering a target shows its popover: the egui link's tooltip ("<set> · N votes") first, then
/// the ★ Bible's text of it, read on a worker as the rows' previews are (`PassagePreviews`):
/// the frame reads no Resource, and once it is in, the window asks for no frame.
#[gpui_kit::test]
fn a_targets_popover_reads_its_passage_on_a_worker(cx: &mut TestAppContext) {
    let (o, _bible, tool) = setup(cx, "xrefs-popover", true, JobMode::Inline);
    still(cx, &o);
    let reads =
        |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.passage_previews().reads());
    let before = reads(cx);
    // A range: its row's one-line preview is of its first Verse, so the popover's read is
    // its own.
    let at = find_in(cx, &o, tool, "John 11:25-26").unwrap().center();
    cx.update_window(o.handle, |_, window, cx| window.pointer_move(at, cx))
        .unwrap();
    until(cx, &o, "the popover", |cx, o| {
        texts(cx, o)
            .iter()
            .any(|t| t.starts_with("OpenBible.info · ") && t.ends_with(" votes"))
    });
    assert_eq!(
        reads(cx),
        before + 1,
        "the popover's Passage was not asked of the worker"
    );
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the popover kept asking for frames"
    );
    assert_eq!(
        reads(cx),
        before + 1,
        "the popover's Passage was read again"
    );
    close(cx, o);
}

/// No frame loop: once its rows and their previews are in, the Tool asks for no frame, and
/// none after Show all; Show all reads the groups no more.
#[gpui_kit::test]
fn the_cross_references_tool_asks_for_no_frames_once_idle(cx: &mut TestAppContext) {
    let (o, _bible, tool) = setup(cx, "xrefs-idle", true, JobMode::Inline);
    still(cx, &o);
    let reads = |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.tool_queries().reads());
    let read = reads(cx);
    let all = control_in(cx, &o, tool, "Show all").unwrap();
    click_at(cx, &o, all.center(), Modifiers::default());
    assert!(find_in(cx, &o, tool, "John 3:20").is_some());
    still(cx, &o);
    assert_eq!(reads(cx), read, "Show all read the Cross-references again");
    close(cx, o);
}

/// On worker threads (as on the desktop): the Tool's first frame asks for its groups after the
/// frame's one job poll, frames keep coming while they are read, and stop once they are in.
#[gpui_kit::test]
fn the_cross_references_are_read_on_a_worker_and_frames_stop_once_read(cx: &mut TestAppContext) {
    let o = setup_with(
        cx,
        "xrefs-threads",
        &[obs_store::sample_resource(), references(false)],
        JobMode::Threads(1),
    );
    let bible = tab_of(cx, &o, &TabKind::Resource("kjv-sample".into())).unwrap();
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": bible.0, "text": "Jn 3:16" }),
    );
    // Not notified: no frame draws the Tool yet.
    let tool = o.shell.update(cx, |s, _| {
        TabId(
            s.run("tool.cross_references", &json!({ "split": true }))
                .unwrap()["tab"]
                .as_u64()
                .unwrap(),
        )
    });
    let (polls, asked) = cx
        .update_window(o.handle, |_, window, cx| {
            let before = obs_ui_gpui::job_polls();
            window.frame(cx);
            let polls = obs_ui_gpui::job_polls() - before;
            (polls, o.shell.read(cx).tool_queries().reads())
        })
        .unwrap();
    assert_eq!(polls, 1, "one poll a frame");
    assert_eq!(asked, 1, "the Tool's frame did not ask for its groups");
    until(cx, &o, "the Cross-references", |cx, o| {
        find_in(cx, o, tool, "John 11:25-26").is_some()
    });
    assert!(!o.shell.read_with(cx, |s, _| s.tool_queries().is_pending()));
    let mut idle = None;
    for _ in 0..200 {
        idle = scheduled_frames(cx, &o);
        if idle.is_some() {
            break;
        }
    }
    assert!(idle.is_some(), "the read Tool kept asking for frames");
    assert_eq!(o.shell.read_with(cx, |s, _| s.tool_queries().reads()), 1);
    close(cx, o);
}

/// From the keyboard: Tab reaches the targets (Links named for their Passage) and Show all;
/// Enter on Show all shows every target, and on a target moves the Tool's Link set there, the
/// keyboard staying in the Tool.
#[gpui_kit::test]
fn the_tools_targets_and_show_all_work_from_the_keyboard(cx: &mut TestAppContext) {
    let (o, bible, tool) = setup(cx, "xrefs-keys", true, JobMode::Inline);
    still(cx, &o);
    o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.user_focused(tool);
        cx.notify();
    });
    frames(cx, &o, 2);
    let role = |cx: &mut TestAppContext, label: &str| {
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some(label))
                .and_then(|e| e.role())
        })
        .unwrap()
    };
    assert_eq!(role(cx, "John 6:40"), Some(gpui_kit::Role::Link));
    tab_to(cx, &o, "Show all");
    press(cx, &o, "enter");
    assert!(find_in(cx, &o, tool, "John 3:20").is_some());
    assert_eq!(
        focused_label(cx, &o).map(|(l, _)| l).as_deref(),
        Some("Show less")
    );
    tab_to(cx, &o, "John 3:17");
    press(cx, &o, "enter");
    settle(cx, &o);
    assert_eq!(verse_of(cx, &o, bible), Some(john(17)));
    assert_eq!(verse_of(cx, &o, tool), Some(john(17)));
    assert_eq!(focused(cx, &o), Some(tool));
    close(cx, o);
}

/// The Cross-references Tool beside the sample Bible at John 3:16, in a window 420 points
/// tall, its rows in: a list that scrolls. Returns the window and the Tool.
fn short_window(cx: &mut TestAppContext, name: &str) -> (Open, TabId) {
    let (mut session, lab) = support::session_with(name, JobMode::Inline);
    only(
        &mut session,
        &lab,
        &[obs_store::sample_resource(), references(true)],
    );
    session.appearance.reduce_motion = true;
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = gpui_kit::Bounds {
            origin: gpui_kit::point(px(0.), px(0.)),
            size: gpui_kit::size(px(obs_ui_gpui::tokens::WINDOW_WIDTH), px(420.0)),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let o = Open { handle, shell, lab };
    run(cx, &o, "layout.reset", json!({}));
    let bible = tab_of(cx, &o, &TabKind::Resource("kjv-sample".into())).unwrap();
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": bible.0, "text": "Jn 3:16" }),
    );
    let tool = open_tab(cx, &o, "tool.cross_references", json!({ "split": true }));
    until(cx, &o, "the Cross-references", |cx, o| {
        find_in(cx, o, tool, "John 11:25-26").is_some()
    });
    still(cx, &o);
    (o, tool)
}

/// Scroll Tab `tab`'s list down past its first targets.
fn scroll_down(cx: &mut TestAppContext, o: &Open, tab: TabId) {
    let middle = find_in(cx, o, tab, "John 11:25-26").unwrap().center();
    for _ in 0..10 {
        wheel_down(cx, o, middle, 200.0);
    }
    assert!(
        find_in(cx, o, tab, "John 11:25-26").is_none(),
        "the list did not scroll"
    );
}

/// Show `text` in Tab `tab` (typed into its box) and wait for `row`.
fn go(cx: &mut TestAppContext, o: &Open, tab: TabId, text: &str, row: &str) {
    run(cx, o, "tab.go", json!({ "tab": tab.0, "text": text }));
    until(cx, o, row, |cx, o| find_in(cx, o, tab, row).is_some());
    still(cx, o);
}

/// Another Passage's Cross-references start at their top, as egui's scroll area, the
/// Passage's own, does: scrolled past John 3:16's first targets in a short window, Genesis
/// 1:1's show their first group's heading (`Gen 1:1`; the box above says `Genesis 1:1`).
#[gpui_kit::test]
fn another_passages_cross_references_start_at_their_top(cx: &mut TestAppContext) {
    let (o, tool) = short_window(cx, "xrefs-top");
    scroll_down(cx, &o, tool);
    // Typed into the Tool's box (the sample Bible has no Genesis).
    go(cx, &o, tool, "Gen 1:1", "Acts 14:15");
    assert!(
        find_in(cx, &o, tool, "Gen 1:1").is_some(),
        "Genesis 1:1's list did not start at its top: {:?}",
        texts(cx, &o)
    );
    close(cx, o);
}

/// Back at a Passage, its Cross-references are scrolled where they were, as egui's scroll
/// area keeps its place by Passage (`id_salt(("cross-references", tab, passage))`): John
/// 3:16's list scrolled, Genesis 1:1's at its top, John 3:16's again where it was left.
#[gpui_kit::test]
fn going_back_to_a_passage_scrolls_its_cross_references_back(cx: &mut TestAppContext) {
    let (o, tool) = short_window(cx, "xrefs-back");
    scroll_down(cx, &o, tool);
    let rows = |cx: &mut TestAppContext| -> Vec<(String, i32)> {
        shown(cx, &o)
            .into_iter()
            .filter(|s| s.in_tab(tool) && s.text.starts_with("John 3:"))
            .map(|s| (s.text, s.bounds.top().as_f32().round() as i32))
            .collect()
    };
    let scrolled = rows(cx);
    assert!(!scrolled.is_empty(), "{:?}", texts(cx, &o));
    go(cx, &o, tool, "Gen 1:1", "Acts 14:15");
    assert!(find_in(cx, &o, tool, "Gen 1:1").is_some(), "not at its top");
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": tool.0, "text": "Jn 3:16" }),
    );
    until(cx, &o, "John 3:16's Cross-references", |cx, o| {
        verse_of(cx, o, tool) == Some(john(16))
            && !o.shell.read_with(cx, |s, _| s.tool_queries().is_pending())
            && !has_text(cx, o, LOADING)
    });
    still(cx, &o);
    assert!(
        find_in(cx, &o, tool, "John 11:25-26").is_none(),
        "John 3:16's list started at its top again"
    );
    assert_eq!(rows(cx), scrolled);
    close(cx, o);
}

/// A restored Workspace starts each Cross-references Tool afresh, as egui's `rebuild` makes
/// every Tab's state again: Show all on before is not on in the restored Tool.
#[gpui_kit::test]
fn a_restored_layouts_cross_references_start_afresh(cx: &mut TestAppContext) {
    let (o, _bible, tool) = setup(cx, "xrefs-rebuilt", true, JobMode::Inline);
    run(cx, &o, "layout.save", json!({ "name": "Study" }));
    still(cx, &o);
    let all = control_in(cx, &o, tool, "Show all").unwrap();
    click_at(cx, &o, all.center(), Modifiers::default());
    assert!(
        !o.shell
            .read_with(cx, |s, _| s.expanded_references(tool).is_empty())
    );
    run(cx, &o, "layout.restore", json!({ "name": "Study" }));
    settle(cx, &o);
    let restored =
        tab_of(cx, &o, &TabKind::Tool(Tool::CrossReferences)).expect("the Tool restored");
    until(cx, &o, "the restored Tool's rows", |cx, o| {
        find_in(cx, o, restored, "John 11:25-26").is_some()
    });
    assert!(
        o.shell
            .read_with(cx, |s, _| s.expanded_references(restored))
            .is_empty(),
        "the restored Tool kept Show all"
    );
    assert!(find_in(cx, &o, restored, "John 3:19").is_none());
    close(cx, o);
}

/// #468 on the floating windows (#388): a Cross-references Tool floated into a window of its
/// own draws its groups there, each tick applying the job events once with both windows
/// drawing, and a target clicked there moves its Link set.
#[gpui_kit::test]
fn a_floated_cross_references_tool_draws_and_follows_in_its_window(cx: &mut TestAppContext) {
    let (o, bible, tool) = setup(cx, "xrefs-floated", true, JobMode::Inline);
    run(cx, &o, "tab.float", json!({ "tab": tool.0 }));
    let f = o.shell.read_with(cx, |s, _| {
        let w = s.floating_windows()[0];
        s.floating_window(w).expect("its window is open")
    });
    for tick in 0..5 {
        let before = obs_ui_gpui::job_polls();
        cx.executor().advance_clock(Duration::from_millis(16));
        for window in [o.handle, f] {
            cx.update_window(window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        assert_eq!(
            obs_ui_gpui::job_polls() - before,
            1,
            "tick {tick} applied the job events other than once"
        );
    }
    let shows = |cx: &mut TestAppContext, label: &str| {
        cx.update_window(f, |_, window, cx| {
            window.refresh();
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .any(|e| e.label() == Some(label) && e.visible())
        })
        .unwrap()
    };
    let mut seen = false;
    for _ in 0..200 {
        o.shell.read_with(cx, |s, _| s.session().jobs().pump(16));
        cx.run_until_parked();
        seen = shows(cx, "John 3:17");
        if seen {
            break;
        }
        frames(cx, &o, 1);
    }
    assert!(seen, "no target in the floating window");
    cx.update_window(f, |_, window, cx| {
        window.frame(cx);
        window.click_label("John 3:17", cx);
    })
    .unwrap();
    settle(cx, &o);
    assert_eq!(verse_of(cx, &o, bible), Some(john(17)));
    assert_eq!(verse_of(cx, &o, tool), Some(john(17)));
    let _ = cx.update_window(f, |_, window, _| window.remove_window());
    close(cx, o);
}

// ---------------------------------------------------------------------------------------
// The Tool's empty, loading and error states (pane_states_tests.rs, #223).

/// What the failing reads say: the error the Details show.
const DETAIL: &str = "disk read error at block 7";

/// The gallery's Library (the Starter subset and the BSB's Genesis 1), the default layout.
fn launch(cx: &mut TestAppContext, name: &str) -> Open {
    let (session, lab) = support::session_with(name, JobMode::Inline);
    let o = open_session(cx, session, lab);
    run(cx, &o, "layout.reset", json!({}));
    o
}

fn open_split(cx: &mut TestAppContext, o: &Open, id: &str, mut params: Value) {
    params["split"] = json!(true);
    run(cx, o, id, params);
}

/// The Cross-references part of
/// `pane_states_tests.rs::error_states_hide_the_error_until_details_and_retry_asks_again`
/// ("Cross-references: loading", then "Cross-references: error"): while the groups are read
/// the Tool says Loading Cross-references…; failed, it says so in plain words with Retry and
/// Details; the error itself shows only after Details, and Retry asks again (loading, not
/// failed).
#[gpui_kit::test]
fn error_states_hide_the_error_until_details_and_retry_asks_again(cx: &mut TestAppContext) {
    let o = launch(cx, "xrefs-states-error");
    o.shell.update(cx, |s, _| s.tool_queries_mut().hold(true));
    open_split(
        cx,
        &o,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16" }),
    );
    assert_eq!(
        focused_kind(cx, &o),
        Some(TabKind::Tool(Tool::CrossReferences))
    );
    assert!(has_text(cx, &o, LOADING), "{:?}", texts(cx, &o));
    o.shell.update(cx, |s, cx| {
        s.tool_queries_mut().fail_held(DETAIL);
        cx.notify();
    });
    frames(cx, &o, 2);
    assert!(has_label(cx, &o, LOAD_FAILED), "{:?}", texts(cx, &o));
    assert!(has_label(cx, &o, obs_ui_gpui::workspace::RETRY));
    assert!(has_label(cx, &o, obs_ui_gpui::workspace::DETAILS));
    let raw = |cx: &mut TestAppContext| texts(cx, &o).iter().any(|t| t.contains(DETAIL));
    assert!(!raw(cx), "the raw error is on screen");
    let details = controls(cx, &o)
        .into_iter()
        .find(|(l, ..)| l == obs_ui_gpui::workspace::DETAILS)
        .unwrap()
        .1;
    click_at(cx, &o, details.center(), Modifiers::default());
    assert!(raw(cx), "Details does not show the error");
    click_label(cx, &o, obs_ui_gpui::workspace::HIDE_DETAILS);
    assert!(!raw(cx), "Hide details leaves the error shown");
    // Retry, with nothing running the new attempt yet (the read is still held).
    let retry = controls(cx, &o)
        .into_iter()
        .find(|(l, ..)| l == obs_ui_gpui::workspace::RETRY)
        .unwrap()
        .1;
    click_at(cx, &o, retry.center(), Modifiers::default());
    assert!(
        has_text(cx, &o, LOADING),
        "Retry did not ask again: {:?}",
        texts(cx, &o)
    );
    // Let go, the groups come.
    o.shell.update(cx, |s, cx| {
        s.tool_queries_mut().hold(false);
        cx.notify();
    });
    until(cx, &o, "the Cross-references", |cx, o| {
        has_text(cx, o, "John 11:25-26")
    });
    close(cx, o);
}

/// The Cross-references part of `pane_states_tests.rs::empty_states_offer_a_button_that_fills_the_tab`
/// ("Cross-references: empty"): with no Passage, Show John 3:16 shows John 3:16.
#[gpui_kit::test]
fn empty_states_offer_a_button_that_fills_the_tab(cx: &mut TestAppContext) {
    let o = launch(cx, "xrefs-states-empty");
    let library = tab_of(cx, &o, &TabKind::Library).unwrap();
    o.shell.update(cx, |s, cx| {
        let ws = &mut s.session_mut().workspace;
        ws.user_focused(library);
        let request = obs_engine::OpenRequest {
            panel: None,
            split: true,
        };
        let tab = ws.open(
            TabKind::Tool(Tool::CrossReferences),
            "Cross-references".into(),
            request,
        );
        ws.user_focused(tab);
        cx.notify();
    });
    frames(cx, &o, 2);
    assert!(has_text(cx, &o, EMPTY_HINT), "{:?}", texts(cx, &o));
    assert!(has_label(cx, &o, SHOW_EXAMPLE));
    click_label(cx, &o, SHOW_EXAMPLE);
    settle(cx, &o);
    assert!(!has_label(cx, &o, SHOW_EXAMPLE), "still empty");
    assert!(
        texts(cx, &o).iter().any(|t| t.contains("John 3:16")),
        "John 3:16 not shown: {:?}",
        texts(cx, &o)
    );
    assert!(has_text(cx, &o, "John 11:25-26"), "{:?}", texts(cx, &o));
    close(cx, o);
}

/// The Cross-references part of `pane_states_tests.rs::no_tab_is_blank_in_an_empty_library`:
/// with nothing in the Library, the Tool says something in its own pane, opened as the audit
/// opens it.
#[gpui_kit::test]
fn no_tab_is_blank_in_an_empty_library(cx: &mut TestAppContext) {
    let o = setup_with(cx, "xrefs-states-blank", &[], JobMode::Inline);
    open_split(
        cx,
        &o,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16" }),
    );
    settle(cx, &o);
    let tab = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, tab),
        Some(TabKind::Tool(Tool::CrossReferences))
    );
    let mine = format!("\"tab-view\", {})", tab.0);
    // Below the Tab's header strip: its own pane.
    let header = controls(cx, &o)
        .into_iter()
        .filter(|(_, _, path)| path.contains(&mine))
        .map(|(_, b, _)| b.top())
        .fold(px(f32::MAX), |a, b| if b < a { b } else { a });
    let said: Vec<String> = shown(cx, &o)
        .into_iter()
        .filter(|s| s.in_tab(tab) && s.bounds.top() > header + px(40.0))
        .filter(|s| !s.text.trim().is_empty())
        .map(|s| s.text)
        .collect();
    assert!(!said.is_empty(), "the Tool is blank in an empty Library");
    close(cx, o);
}

/// Ports `pane_states_tests.rs::an_unreadable_cross_reference_preview_says_so_plainly`: a
/// Cross-reference whose preview cannot be read (the ★ Bible's file is gone) says so in plain
/// words, never with the read error.
#[gpui_kit::test]
fn an_unreadable_cross_reference_preview_says_so_plainly(cx: &mut TestAppContext) {
    let o = launch(cx, "xrefs-states-preview");
    let path = o.shell.read_with(cx, |s, _| {
        s.session().library.get("kjv-strongs").unwrap().path.clone()
    });
    std::fs::rename(&path, path.with_extension("obr-away")).unwrap();
    let passage = Passage::verse(john(16));
    let error = o.shell.read_with(cx, |s, _| {
        obs_engine::cross_references::preferred_preview(&s.session().library, passage)
            .expect_err("the ★ Bible cannot be read")
    });
    open_split(
        cx,
        &o,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16" }),
    );
    settle(cx, &o);
    assert!(
        has_text(cx, &o, obs_ui_gpui::passage_guide::PREVIEW_FAILED),
        "{:?}",
        texts(cx, &o)
    );
    assert!(
        !texts(cx, &o).iter().any(|t| t.contains(&error)),
        "the raw error is on screen: {error}"
    );
    close(cx, o);
}

// ---------------------------------------------------------------------------------------
// A target's popover as egui's `reference_popup` draws it (#468 review B1).

/// Rest the pointer on target `label` in Tab `tab` until its popover (its "<set> · N votes"
/// line first) is in and its read is done.
fn hover_target(cx: &mut TestAppContext, o: &Open, tab: TabId, label: &str) {
    let at = find_in(cx, o, tab, label)
        .unwrap_or_else(|| panic!("no {label:?}: {:?}", texts(cx, o)))
        .center();
    cx.update_window(o.handle, |_, window, cx| window.pointer_move(at, cx))
        .unwrap();
    until(cx, o, "the popover", |cx, o| {
        texts(cx, o)
            .iter()
            .any(|t| t.starts_with("OpenBible.info · ") && t.ends_with(" votes"))
    });
    settle(cx, o);
}

/// The Labels the last frame showed, with their descriptions (what their tooltip says).
fn described(cx: &mut TestAppContext, o: &Open) -> Vec<(String, Option<String>)> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .filter(|e| e.visible())
            .filter_map(|e| Some((e.label()?.to_string(), e.description().map(str::to_string))))
            .collect()
    })
    .unwrap()
}

/// A target's popover whose ★ Bible cannot be read (its file gone) says so in plain words,
/// in the warn colour, the read error only on hover (the egui `preview_body`'s, #223), never
/// the raw error.
#[gpui_kit::test]
fn a_targets_popover_says_plainly_that_its_preview_could_not_be_read(cx: &mut TestAppContext) {
    use obs_ui_gpui::passage_guide::PREVIEW_FAILED;
    let (o, _bible, tool) = setup(cx, "xrefs-popover-unreadable", true, JobMode::Inline);
    still(cx, &o);
    let path = o.shell.read_with(cx, |s, _| {
        s.session().library.get("kjv-sample").unwrap().path.clone()
    });
    std::fs::rename(&path, path.with_extension("obr-away")).unwrap();
    let range = Passage::new(
        Verse::new(Book::John, 11, 25),
        Verse::new(Book::John, 11, 26),
    );
    let error = o.shell.read_with(cx, |s, _| {
        obs_engine::cross_references::preferred_preview(&s.session().library, range.unwrap())
            .expect_err("the ★ Bible cannot be read")
    });
    hover_target(cx, &o, tool, "John 11:25-26");
    let failed: Vec<_> = described(cx, &o)
        .into_iter()
        .filter(|(l, d)| l == PREVIEW_FAILED && d.is_some())
        .collect();
    assert_eq!(
        failed,
        [(PREVIEW_FAILED.to_string(), Some(error.clone()))],
        "the popover's failed read, its error on hover"
    );
    assert!(
        !texts(cx, &o).iter().any(|t| t.contains(&error)),
        "the raw error is on screen: {error}"
    );
    close(cx, o);
}

/// With no Bible in the library, a target's popover says to add one, as its row does (the
/// egui `preview_body`'s "Add a Bible to your library to see previews.").
#[gpui_kit::test]
fn a_targets_popover_with_no_bible_says_to_add_one(cx: &mut TestAppContext) {
    use obs_ui_gpui::passage_guide::NO_BIBLE_PREVIEW;
    let o = setup_with(
        cx,
        "xrefs-popover-no-bible",
        &[references(false)],
        JobMode::Inline,
    );
    let tool = open_tab(
        cx,
        &o,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16", "split": true }),
    );
    until(cx, &o, "the Cross-references", |cx, o| {
        find_in(cx, o, tool, "John 11:25-26").is_some()
    });
    still(cx, &o);
    let said = |cx: &mut TestAppContext| {
        texts(cx, &o)
            .iter()
            .filter(|t| *t == NO_BIBLE_PREVIEW)
            .count()
    };
    let rows = said(cx);
    assert!(rows > 0, "{:?}", texts(cx, &o));
    hover_target(cx, &o, tool, "John 11:25-26");
    assert_eq!(said(cx), rows + 1, "{:?}", texts(cx, &o));
    let error = "Add a Bible to your library to see previews";
    assert!(
        !texts(cx, &o).iter().any(|t| t == error),
        "the read's own error is on screen"
    );
    close(cx, o);
}

/// A target's popover cut short says egui's whole line, "Preview shortened — click the
/// reference to read": a click on a Tool's target goes there.
#[gpui_kit::test]
fn a_shortened_targets_popover_says_click_the_reference_to_read(cx: &mut TestAppContext) {
    use obs_ui_gpui::references::PREVIEW_SHORTENED;
    let mut long = references(false);
    long.cross_references.push(obs_model::CrossReference {
        from: Passage::verse(john(16)),
        to: Passage::new(john(1), john(25)).unwrap(),
        votes: 1000,
    });
    long.cross_references.sort();
    long.manifest.content_hash = long.content_hash();
    let o = setup_with(
        cx,
        "xrefs-popover-shortened",
        &[obs_store::sample_resource(), long],
        JobMode::Inline,
    );
    let tool = open_tab(
        cx,
        &o,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16", "split": true }),
    );
    until(cx, &o, "the Cross-references", |cx, o| {
        find_in(cx, o, tool, "John 3:1-25").is_some()
    });
    still(cx, &o);
    hover_target(cx, &o, tool, "John 3:1-25");
    let labels: Vec<String> = described(cx, &o).into_iter().map(|(l, _)| l).collect();
    assert!(labels.iter().any(|l| l == PREVIEW_SHORTENED), "{labels:?}");
    assert!(
        !labels.iter().any(|l| l == "Preview shortened"),
        "{labels:?}"
    );
    close(cx, o);
}

/// A target's popover names the ★ Bible on a row of its own above the text, as egui's
/// `preview_body` does in every full preview, not as "text (KJV)" (the #494 review's P2 1).
#[gpui_kit::test]
fn a_targets_popover_names_the_star_bible_above_its_text(cx: &mut TestAppContext) {
    let mut refs = references(false);
    refs.cross_references.push(obs_model::CrossReference {
        from: Passage::verse(john(16)),
        to: Passage::verse(john(17)),
        votes: 1000,
    });
    refs.cross_references.sort();
    refs.manifest.content_hash = refs.content_hash();
    let o = setup_with(
        cx,
        "xrefs-popover-star",
        &[obs_store::sample_resource(), refs],
        JobMode::Inline,
    );
    let tool = open_tab(
        cx,
        &o,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16", "split": true }),
    );
    until(cx, &o, "the Cross-references", |cx, o| {
        find_in(cx, o, tool, "John 3:17").is_some()
    });
    still(cx, &o);
    hover_target(cx, &o, tool, "John 3:17");
    let popover = |cx: &mut TestAppContext, o: &Open| {
        obs_ui_gpui::reading::observed::snippets()
            .iter()
            .any(|t| t.starts_with("For God sent not"))
            && !support::pane::preview_star_rows(cx, o.handle).is_empty()
    };
    until(cx, &o, "the popover's text", popover);
    assert_eq!(
        support::pane::preview_star_rows(cx, o.handle),
        ["[star-filled]", "KJV"]
    );
    let drawn = obs_ui_gpui::reading::observed::snippets();
    assert!(!drawn.iter().any(|t| t.ends_with("(KJV)")), "{drawn:?}");
    close(cx, o);
}

/// A target's popover already read is read again when the library changes, as egui's
/// previews are forgotten then (`References::refresh`): the ★ Bible updated to a file that is
/// then gone, the popover the pointer still rests on says its preview could not be read.
#[gpui_kit::test]
fn a_targets_popover_is_read_again_when_the_library_changes(cx: &mut TestAppContext) {
    use obs_ui_gpui::passage_guide::PREVIEW_FAILED;
    let (o, _bible, tool) = setup(cx, "xrefs-popover-library", true, JobMode::Inline);
    still(cx, &o);
    hover_target(cx, &o, tool, "John 11:25-26");
    let failed = |cx: &mut TestAppContext| {
        described(cx, &o)
            .into_iter()
            .any(|(l, d)| l == PREVIEW_FAILED && d.is_some())
    };
    assert!(!failed(cx), "the ★ Bible's preview did not read");
    // An update of the ★ Bible joins the library; its file then goes.
    let mut update = obs_store::sample_resource();
    update.manifest.revision += 1;
    let path = o.lab.root.join("kjv-sample-update.obr");
    obs_store::write_obr(&update, &path).unwrap();
    o.shell.update(cx, |s, cx| {
        s.session_mut().library.add_file(&path).unwrap();
        cx.notify();
    });
    std::fs::remove_file(&path).unwrap();
    until(cx, &o, "the popover read again", |cx, _| failed(cx));
    close(cx, o);
}

/// A Resource's file moving (the same revision added from another path) is a library change,
/// as egui's `References::refresh` keys the library by each file's path too: the groups and
/// the rows' previews are read again.
#[gpui_kit::test]
fn a_resources_file_moving_reads_the_cross_references_again(cx: &mut TestAppContext) {
    let (o, _bible, _tool) = setup(cx, "xrefs-moved-file", true, JobMode::Inline);
    still(cx, &o);
    let reads = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            (s.tool_queries().reads(), s.passage_previews().reads())
        })
    };
    let (groups, previews) = reads(cx);
    for id in ["openbible", "kjv-sample"] {
        let path = o
            .shell
            .read_with(cx, |s, _| s.session().library.get(id).unwrap().path.clone());
        let moved = o.lab.root.join(format!("{id}-moved.obr"));
        std::fs::copy(&path, &moved).unwrap();
        o.shell.update(cx, |s, cx| {
            s.session_mut().library.add_file(&moved).unwrap();
            cx.notify();
        });
    }
    still(cx, &o);
    let (groups_now, previews_now) = reads(cx);
    assert!(groups_now > groups, "the groups were not read again");
    assert!(previews_now > previews, "the previews were not read again");
    close(cx, o);
}

/// No frame loop on the Tool's other pages: its hint with no Passage asks for no frame once
/// drawn.
#[gpui_kit::test]
fn the_tools_hint_asks_for_no_frames_once_idle(cx: &mut TestAppContext) {
    let o = setup_with(
        cx,
        "xrefs-idle-hint",
        &[obs_store::sample_resource(), references(false)],
        JobMode::Inline,
    );
    // Opened beside the Library as a new Tab with no Key, as the empty state's test opens it.
    let library = tab_of(cx, &o, &TabKind::Library).unwrap();
    o.shell.update(cx, |s, cx| {
        let ws = &mut s.session_mut().workspace;
        ws.user_focused(library);
        let request = obs_engine::OpenRequest {
            panel: None,
            split: true,
        };
        let tab = ws.open(
            TabKind::Tool(Tool::CrossReferences),
            "Cross-references".into(),
            request,
        );
        ws.user_focused(tab);
        cx.notify();
    });
    frames(cx, &o, 2);
    assert!(has_text(cx, &o, EMPTY_HINT), "{:?}", texts(cx, &o));
    still(cx, &o);
    close(cx, o);
}

/// With no Cross-reference set, the missing-resource state asks for no frame once drawn.
#[gpui_kit::test]
fn the_tools_missing_resource_state_asks_for_no_frames_once_idle(cx: &mut TestAppContext) {
    let o = setup_with(
        cx,
        "xrefs-idle-missing",
        &[obs_store::sample_resource()],
        JobMode::Inline,
    );
    let tool = open_tab(
        cx,
        &o,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16", "split": true }),
    );
    let hint = "None in your library. Add a Cross-reference set to see related Passages.";
    until(cx, &o, "the missing-resource state", |cx, o| {
        find_in(cx, o, tool, hint).is_some()
    });
    still(cx, &o);
    close(cx, o);
}

/// The groups failed to load, the error state asks for no frame once drawn.
#[gpui_kit::test]
fn the_tools_error_state_asks_for_no_frames_once_idle(cx: &mut TestAppContext) {
    let o = launch(cx, "xrefs-idle-error");
    o.shell.update(cx, |s, _| s.tool_queries_mut().hold(true));
    open_split(
        cx,
        &o,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16" }),
    );
    o.shell.update(cx, |s, cx| {
        s.tool_queries_mut().fail_held(DETAIL);
        cx.notify();
    });
    frames(cx, &o, 2);
    assert!(has_label(cx, &o, LOAD_FAILED), "{:?}", texts(cx, &o));
    still(cx, &o);
    close(cx, o);
}

/// The hint with no Passage is at the top left of the Tool's body, Show John 3:16 under it at
/// its left, as egui's `components::empty_state` lays it out (the #468 review's N4; the Atlas's
/// hint is drawn by the same `tool_hint`).
#[gpui_kit::test]
fn the_tools_hint_is_at_its_top_left(cx: &mut TestAppContext) {
    let o = launch(cx, "xrefs-hint-layout");
    let library = tab_of(cx, &o, &TabKind::Library).unwrap();
    let tool = o.shell.update(cx, |s, cx| {
        let ws = &mut s.session_mut().workspace;
        ws.user_focused(library);
        let request = obs_engine::OpenRequest {
            panel: None,
            split: true,
        };
        let tab = ws.open(
            TabKind::Tool(Tool::CrossReferences),
            "Cross-references".into(),
            request,
        );
        ws.user_focused(tab);
        cx.notify();
        tab
    });
    frames(cx, &o, 2);
    let text = control_in(cx, &o, tool, EMPTY_HINT).expect("the hint");
    let button = control_in(cx, &o, tool, SHOW_EXAMPLE).expect("Show John 3:16");
    // The header's lowest control above the hint: the Tab's body starts under it.
    let mine = format!("\"tab-view\", {})", tool.0);
    let header = controls(cx, &o)
        .into_iter()
        .filter(|(_, b, path)| path.contains(&mine) && b.bottom() <= text.top())
        .map(|(_, b, _)| b.bottom())
        .fold(px(0.0), |a, b| if b > a { b } else { a });
    assert!(
        (button.left() - text.left()).abs() < px(1.0),
        "the button is not at the hint's left: {button:?} {text:?}"
    );
    assert!(button.top() >= text.bottom(), "{button:?} {text:?}");
    assert!(
        text.top() < header + px(16.0),
        "the hint is not at the top: {text:?}, the header ends at {header:?}"
    );
    close(cx, o);
}

/// Each target's text is flush with its group's heading, as egui's links are (`ui.link`: no
/// inset; the #468 review's N5).
#[gpui_kit::test]
fn the_targets_are_flush_with_their_groups_heading(cx: &mut TestAppContext) {
    let (o, _bible, tool) = setup(cx, "xrefs-flush", true, JobMode::Inline);
    still(cx, &o);
    // The lowest "John 3:16" is the group's heading (the box above says it too).
    let heading = all_in(cx, &o, tool, "John 3:16")
        .pop()
        .expect("the heading");
    let target = find_in(cx, &o, tool, "John 11:25-26").unwrap();
    assert!(target.top() > heading.top());
    assert!(
        (target.left() - heading.left()).abs() < px(0.5),
        "the target is {:?} right of its heading",
        target.left() - heading.left()
    );
    close(cx, o);
}

// ---------------------------------------------------------------------------------------
// A reference in a Resource's text (`reference_tests.rs`' popups, #381's hover popovers).

/// Ports `reference_tests.rs::range_and_split_map_reference_popups_keep_one_preview_per_written_target`:
/// a Scripture reference to John 3:16-17 in the sample Bible's text shows one preview per
/// written target, whatever its Verse map does to it. An identity-mapped range stays one
/// target ("John 3:16-17"); a Standard Verse split across two native Verses (John 3:17 mapped
/// to Standard John 3:16 too) previews once ("John 3:16"). Neither becomes per-Verse targets
/// that the popover's limit cuts short, and each preview holds both Verses' text. (egui swaps
/// a revision into the open library and pane; here each revision is its own library.)
#[gpui_kit::test]
fn range_and_split_map_reference_popups_keep_one_preview_per_written_target(
    cx: &mut TestAppContext,
) {
    use support::pane;
    let range = Passage::new(john(16), john(17)).unwrap();
    for (revision, standard_17, heading) in [
        (2, Passage::verse(john(17)), "John 3:16-17"),
        (3, Passage::verse(john(16)), "John 3:16"),
    ] {
        let mut resource = obs_store::sample_resource();
        let map = resource.verse_map.take().unwrap();
        let entries = map
            .entries()
            .iter()
            .map(|e| obs_scripture::VerseMapEntry {
                standard: (e.verse != john(17))
                    .then_some(e.standard)
                    .flatten()
                    .or(Some(standard_17)),
                ..*e
            })
            .collect();
        resource.verse_map = Some(obs_scripture::VerseMap::new(
            entries,
            map.absent().to_vec(),
            &obs_scripture::Standard,
        ));
        let unit = resource
            .units
            .iter_mut()
            .find(|u| u.id == obs_model::UnitId::book(Book::John))
            .unwrap();
        unit.spans.push(obs_model::Span {
            start: 0,
            end: 3,
            kind: obs_model::SpanKind::ScriptureRef {
                targets: vec![range].into(),
            },
        });
        resource.manifest.revision = revision;
        resource.manifest.content_hash = resource.content_hash();
        let (mut session, lab) = support::session(&format!("xrefs-range-popup-{revision}"));
        only(&mut session, &lab, &[resource, references(false)]);
        let o = pane::open_session(cx, session, lab, "kjv-sample", "Jn 3:16");
        let john_unit = o.pane.read_with(cx, |p, _| {
            (p.view().doc.units.iter())
                .position(|u| u.id == obs_model::UnitId::book(Book::John))
                .unwrap()
        });
        let at = pane::spot_of(cx, &o, john_unit, 0..3);
        pane::pointer_move(cx, &o, at);
        // Hold the hover until the preview is laid out and drawn.
        let drawn = || {
            obs_ui_gpui::reading::observed::snippets()
                .into_iter()
                .filter(|t| t.starts_with("For God"))
                .collect::<Vec<_>>()
        };
        for _ in 0..300 {
            cx.run_until_parked();
            pane::frames(cx, o.handle, 1);
            if !drawn().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let preview = o
            .shell
            .read_with(cx, |s, _| s.reference_preview().cloned())
            .expect("a preview");
        let labels: Vec<&str> = preview.parts.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, [heading], "{heading}");
        assert!(!preview.shortened, "{heading}: shortened");
        assert!(
            !pane::labels(cx, &o)
                .iter()
                .any(|l| l.starts_with("Preview shortened")),
            "{heading}: {:?}",
            pane::labels(cx, &o)
        );
        let previews = drawn();
        assert_eq!(previews.len(), 1, "{heading}: {previews:?}");
        assert!(
            previews[0].starts_with("For God so loved"),
            "{}",
            previews[0]
        );
        assert!(previews[0].contains("For God sent not"), "{}", previews[0]);
        pane::close(cx, o);
    }
}

/// #504: the groups have egui's scroll bar (the Tool's `ScrollArea`, `ScrollStyle::floating()`):
/// hidden until the pointer is over them, thin over them, wide over the bar, its handle dragged
/// or the track pressed scrolling John 3:16's targets in a short window.
#[gpui_kit::test]
fn the_cross_references_groups_have_eguis_scroll_bar(cx: &mut TestAppContext) {
    let (o, tool) = short_window(cx, "xrefs-scroll-bar");
    let first = find_in(cx, &o, tool, "John 11:25-26").unwrap();
    support::scroll_bar::behaves_as_eguis(
        cx,
        o.handle,
        &format!("\"cross-references-bar\", {}", tool.0),
    );
    assert_eq!(find_in(cx, &o, tool, "John 11:25-26"), Some(first));
    close(cx, o);
}

/// New (#137: egui's `zoom_factor` draws the whole window's points larger, the Tool's previews
/// and a target's popover with them; `text_size_tests::interface_size_scales_the_chrome_survives_a_restart_and_text_keys_never_change_it`
/// checks the zoom): at Larger the Tool's one-line previews and a target's popover (a reference
/// preview) are laid out at the Text size times the zoom.
#[gpui_kit::test]
fn the_interface_size_scales_the_tools_previews_and_a_targets_popover(cx: &mut TestAppContext) {
    use obs_ui_gpui::reading::observed;
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let (o, _bible, tool) = setup(cx, "xrefs-interface-size", true, JobMode::Inline);
    // The shortest snippet (a row's one line), then the tallest once the pointer is on John
    // 11:25-26 (its popover's two Verses).
    let measure = |cx: &mut TestAppContext| {
        still(cx, &o);
        let line = support::shortest_snippet();
        let at = find_in(cx, &o, tool, "John 11:25-26").unwrap().center();
        cx.update_window(o.handle, |_, window, cx| window.pointer_move(at, cx))
            .unwrap();
        until(cx, &o, "the popover", |cx, o| {
            texts(cx, o)
                .iter()
                .any(|t| t.starts_with("OpenBible.info · ") && t.ends_with(" votes"))
        });
        still(cx, &o);
        let popover = (observed::snippet_bounds().iter())
            .map(|b| f32::from(b.size.height))
            .fold(0.0, f32::max);
        cx.update_window(o.handle, |_, window, cx| {
            window.pointer_move(gpui_kit::point(px(1.0), px(1.0)), cx)
        })
        .unwrap();
        (line, popover)
    };
    let (line, popover) = measure(cx);
    assert!(line < 100.0 && popover > line, "{line} {popover}");
    run(cx, &o, "view.interface_size", json!({ "value": "larger" }));
    let (line_larger, popover_larger) = measure(cx);
    support::near_scaled(line_larger, line * zoom, "a row's preview");
    support::near_scaled(popover_larger, popover * zoom, "the popover's text");
    close(cx, o);
}
