//! The Atlas (#150, #392) on GPUI's TestPlatform: the egui `atlas_tests.rs` tests under the same
//! names (Acts 13 draws the places of Paul's first journey where they are, a click on a place
//! opens its Factbook, whose Map shows where it was and how sure that is; the search box finds
//! a place; the Tab follows its Link set's Bible; the wheel zooms the same at every Scroll
//! speed; a place's Factbook Map fits its several locations), the Atlas test of the egui
//! `narrow_panels_tests.rs`, and the GPUI checks: no frame asked for once idle (zoomed and
//! panned too), the search box in a floating window (#388), a restored Workspace's Atlas
//! starting afresh.
//!
//! What the map drew is read from the Atlas's map state (`Shell::atlas_ui`,
//! `Shell::factbook_map`): its labels are painted, not elements.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    Bounds, Context, Modifiers, Pixels, Point, Render, ScrollDelta, TestAppContext, Window, div,
    point, px,
};
use obs_engine::testing::{bibles, openbible_geo, tipnr_acts_13};
use obs_engine::{Guide, JobMode, TabId, TabKind, Tool};
use obs_model::Key;
use obs_scripture::{Book, Verse};
use obs_ui_gpui::map::{self, MapDrawn, MapScene, MapState};
use obs_ui_gpui::tokens::{chart, space, stroke};
use serde_json::json;
use support::Driver as _;
use support::people::*;

/// TIPNR's Acts 13 places, the geocoding matched to them and (with `bible`) a little KJV with
/// Acts 13:4 and Acts 21:7, in a fresh library, the default layout (the egui `harness`).
fn harness(cx: &mut TestAppContext, name: &str, bible: bool) -> Open {
    let tipnr = tipnr_acts_13();
    let geo = openbible_geo(Some(&tipnr));
    let mut resources = Vec::new();
    if bible {
        resources.push(bibles::bible(
            "kjv",
            "KJV",
            &[
                (
                    Verse::new(Book::Acts, 13, 4),
                    "So they, being sent forth by the Holy Ghost, departed unto Seleucia; and \
                     from thence they sailed to Cyprus.",
                ),
                (
                    Verse::new(Book::Acts, 21, 7),
                    "And when we had finished our course from Tyre, we came to Ptolemais.",
                ),
            ],
            None,
            &[],
        ));
    }
    resources.push(tipnr);
    resources.push(geo);
    setup_with(cx, &format!("atlas-{name}"), &resources, JobMode::Inline)
}

fn open_atlas(cx: &mut TestAppContext, o: &Open) -> TabId {
    open_tab(
        cx,
        o,
        "tool.atlas",
        json!({ "passage": "Acts 13", "split": true }),
    )
}

/// A place's label on the map, the leftmost of them.
fn label(cx: &mut TestAppContext, o: &Open, tab: TabId, name: &str) -> Bounds<Pixels> {
    atlas_drawn(cx, o, tab)
        .labels_named(name)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no {name} on the map"))
}

/// The centre of the map marker a label sits beside (left or right of it, level with it).
fn marker_beside(drawn: &MapDrawn, label: Bounds<Pixels>) -> Point<Pixels> {
    let y = label.center().y.as_f32();
    let gap = |p: &Point<Pixels>| {
        (p.x - label.left())
            .as_f32()
            .abs()
            .min((p.x - label.right()).as_f32().abs())
    };
    drawn
        .markers
        .iter()
        .map(|m| m.at)
        .filter(|p| (p.y.as_f32() - y).abs() < 1.0)
        .min_by(|a, b| gap(a).total_cmp(&gap(b)))
        .unwrap_or_else(|| panic!("no marker beside {label:?}"))
}

fn view_scale(cx: &mut TestAppContext, o: &Open, tab: TabId) -> f64 {
    o.shell.read_with(cx, |s, _| {
        (s.atlas_ui(tab).and_then(|ui| ui.map().view))
            .expect("the map's view")
            .scale
    })
}

/// Ports `atlas_tests.rs::acts_13_shows_the_first_journey_and_a_place_opens_its_factbook`:
/// opening Acts 13 shows the places of Paul's first journey, each where it is (Cyrene west,
/// Jerusalem south-east, Iconium north), and a click on a place opens its Factbook, whose Map
/// says where it was and how sure that is.
#[gpui_kit::test]
fn acts_13_shows_the_first_journey_and_a_place_opens_its_factbook(cx: &mut TestAppContext) {
    let o = harness(cx, "acts-13", false);
    let atlas = open_atlas(cx, &o);
    let journey = [
        "Seleucia",
        "Cyprus",
        "Salamis",
        "Paphos",
        "Perga",
        "Pamphylia",
        "Iconium",
    ];
    until(cx, &o, "the journey's places", |cx, o| {
        let drawn = atlas_drawn(cx, o, atlas);
        journey.iter().all(|p| !drawn.labels_named(p).is_empty())
            && drawn.labels_named("Antioch").len() >= 2
    });
    let status: Vec<String> = texts(cx, &o)
        .into_iter()
        .filter(|t| t.starts_with("Acts 13 · "))
        .collect();
    assert_eq!(status, ["Acts 13 · 12 places"], "{:?}", texts(cx, &o));
    // The labels sit where the places are: west to east, south to north.
    let (cyrene, jerusalem, iconium, paphos) = (
        label(cx, &o, atlas, "Cyrene"),
        label(cx, &o, atlas, "Jerusalem"),
        label(cx, &o, atlas, "Iconium"),
        label(cx, &o, atlas, "Paphos"),
    );
    assert!(cyrene.left() < paphos.left() && paphos.left() < jerusalem.left());
    assert!(iconium.top() < paphos.top() && paphos.top() < jerusalem.top());
    // The list beside the map gives each place's location and confidence.
    assert!(has_text(cx, &o, "Antioch on the Orontes · High confidence"));
    assert!(has_text(cx, &o, "New Paphos · High confidence"));
    // A click on Iconium's marker (just left of its label) opens its Factbook.
    let iconium = label(cx, &o, atlas, "Iconium");
    let marker = point(iconium.left() - px(8.0), iconium.center().y);
    click_at(cx, &o, marker, Modifiers::default());
    let factbook = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, factbook),
        Some(TabKind::Guide(Guide::Factbook))
    );
    assert_eq!(
        key_of(cx, &o, factbook),
        Some(Key::Headword("Iconium@Act.13.51-2Ti".into()))
    );
    until(cx, &o, "Iconium's Map", |cx, o| {
        find_in(cx, o, factbook, "Konya · High confidence").is_some()
            && find_in(cx, o, factbook, "Map").is_some()
    });
    close(cx, o);
}

/// Ports `atlas_tests.rs::a_picked_place_sharing_a_spot_is_the_one_clicked`: Pisidia is drawn
/// where Pisidian Antioch is. Picked in the list, its ringed marker is on top of the city's,
/// and a click on it opens Pisidia's Factbook, not Antioch's.
#[gpui_kit::test]
fn a_picked_place_sharing_a_spot_is_the_one_clicked(cx: &mut TestAppContext) {
    let o = harness(cx, "coincident", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "the place list", |cx, o| {
        control_in(cx, o, atlas, "Factbook").is_some()
    });
    // Wheel the list down to Pisidia, its last place.
    let list = control_in(cx, &o, atlas, "Factbook").unwrap().center();
    let window_bottom = px(obs_ui_gpui::tokens::WINDOW_HEIGHT - 40.0);
    for _ in 0..200 {
        if control_in(cx, &o, atlas, "Pisidia").is_some_and(|b| b.bottom() < window_bottom) {
            break;
        }
        wheel_down(cx, &o, list, 40.0);
    }
    // Only the list names Pisidia until it is picked.
    assert!(
        atlas_drawn(cx, &o, atlas)
            .labels_named("Pisidia")
            .is_empty()
    );
    let row = control_in(cx, &o, atlas, "Pisidia").expect("Pisidia in the list");
    click_at(cx, &o, row.center(), Modifiers::default());
    until(cx, &o, "Pisidia on the map", |cx, o| {
        atlas_drawn(cx, o, atlas).labels_named("Pisidia").len() == 1
    });
    // Click its marker: the one its label sits beside.
    let drawn = atlas_drawn(cx, &o, atlas);
    let pisidia = drawn.labels_named("Pisidia")[0];
    click_at(cx, &o, marker_beside(&drawn, pisidia), Modifiers::default());
    let factbook = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, factbook),
        Some(TabKind::Guide(Guide::Factbook))
    );
    assert_eq!(
        key_of(cx, &o, factbook),
        Some(Key::Headword("Pisidia@Act.13.14-".into()))
    );
    close(cx, o);
}

/// Ports `atlas_tests.rs::the_search_box_finds_a_place_and_shows_it`: the search box finds a
/// place by name; picking it shows it on the map, ringed.
#[gpui_kit::test]
fn the_search_box_finds_a_place_and_shows_it(cx: &mut TestAppContext) {
    let o = harness(cx, "search", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "the map", |cx, o| {
        !atlas_drawn(cx, o, atlas).labels_named("Iconium").is_empty()
    });
    click_label(cx, &o, obs_ui_gpui::atlas::FIND_PLACE_LABEL);
    type_text(cx, &o, "Acco");
    until(cx, &o, "the search result", |cx, o| {
        control_in(cx, o, atlas, "Acco (Acre)").is_some()
    });
    let result = control_in(cx, &o, atlas, "Acco (Acre)").unwrap();
    click_at(cx, &o, result.center(), Modifiers::default());
    // Acco is not in Acts 13, but now it is on the map, picked.
    until(cx, &o, "Acco on the map", |cx, o| {
        !atlas_drawn(cx, o, atlas).labels_named("Acco").is_empty()
    });
    let picked = o.shell.read_with(cx, |s, _| {
        s.atlas_ui(atlas)
            .and_then(|ui| ui.selected().map(str::to_string))
    });
    assert!(picked.is_some_and(|p| p.starts_with("Acco")));
    assert!(atlas_drawn(cx, &o, atlas).markers.iter().any(|m| m.picked));
    close(cx, o);
}

/// Ports `atlas_tests.rs::the_atlas_follows_its_link_sets_bible_to_another_chapter`: the Bible
/// moving to Acts 21:7 moves the map to Acts 21 (Ptolemais, which TIPNR calls Acco, and Cyprus
/// in 21:3); one Verse maps its whole chapter.
#[gpui_kit::test]
fn the_atlas_follows_its_link_sets_bible_to_another_chapter(cx: &mut TestAppContext) {
    let o = harness(cx, "link", true);
    let bible = tab_of(cx, &o, &TabKind::Resource("kjv".into())).unwrap();
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": bible.0, "text": "Acts 13:4" }),
    );
    run(cx, &o, "tab.link", json!({ "tab": bible.0, "set": "A" }));
    let atlas = open_tab(cx, &o, "tool.atlas", json!({ "split": true }));
    run(cx, &o, "tab.link", json!({ "tab": atlas.0, "set": "A" }));
    until(cx, &o, "Acts 13's places", |cx, o| {
        has_text(cx, o, "Acts 13 · 12 places")
    });
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": bible.0, "text": "Acts 21:7" }),
    );
    until(cx, &o, "Acts 21's place", |cx, o| {
        has_text(cx, o, "Acts 21 · 2 places")
            && !atlas_drawn(cx, o, atlas).labels_named("Acco").is_empty()
    });
    close(cx, o);
}

/// Ports `atlas_tests.rs::the_wheel_zooms_the_map_the_same_at_every_scroll_speed` (#293): the
/// wheel zooms the map as much at every Scroll speed, by lines and by points.
#[gpui_kit::test]
fn the_wheel_zooms_the_map_the_same_at_every_scroll_speed(cx: &mut TestAppContext) {
    let o = harness(cx, "scroll-speed", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "Iconium on the map", |cx, o| {
        !atlas_drawn(cx, o, atlas).labels_named("Iconium").is_empty()
    });
    let over = label(cx, &o, atlas, "Iconium").center();
    let mut zooms = Vec::new();
    for speed in [1.0, 0.5, 2.0] {
        run(cx, &o, "view.scroll_speed", json!({ "value": speed }));
        for (unit, delta) in [
            ("lines", ScrollDelta::Lines(point(0.0, 1.0))),
            ("points", ScrollDelta::Pixels(point(px(0.0), px(40.0)))),
        ] {
            let before = view_scale(cx, &o, atlas);
            wheel(cx, &o, over, delta);
            zooms.push((speed, unit, view_scale(cx, &o, atlas) / before));
        }
    }
    for (speed, unit, zoom) in &zooms {
        assert!(*zoom > 1.05, "{speed}× {unit}: the wheel zooms in ({zoom})");
        let at_one = zooms.iter().find(|z| z.0 == 1.0 && z.1 == *unit).unwrap().2;
        assert!(
            (zoom - at_one).abs() < 1e-3,
            "{speed}× {unit}: {zoom}, at 1×: {at_one}"
        );
    }
    close(cx, o);
}

/// Arimathea's seven possible locations, all within 30 km of one another.
const ARIMATHEA: [&str; 7] = [
    "Al Bira",
    "Al Ram",
    "Beit Rima",
    "Nabi Samwil",
    "Ramallah",
    "Ramat Rahel",
    "Rantis",
];

/// Ports `atlas_tests.rs::a_places_factbook_map_fits_its_several_locations` (GUIDES-18, #304):
/// a place's Factbook Map fits its possible locations, not a regional map around them, so they
/// spread across the map apart from one another, each named.
#[gpui_kit::test]
fn a_places_factbook_map_fits_its_several_locations(cx: &mut TestAppContext) {
    let o = harness(cx, "arimathea", false);
    let factbook = open_tab(
        cx,
        &o,
        "guide.factbook",
        json!({ "name": "Arimathea", "split": true }),
    );
    until(cx, &o, "Arimathea's Map", |cx, o| {
        texts(cx, o).iter().any(|t| t.starts_with("Ramallah · "))
            && !factbook_drawn(cx, o, factbook).labels.is_empty()
    });
    frames(cx, &o, 4);
    let drawn = factbook_drawn(cx, &o, factbook);
    let labels: Vec<Bounds<Pixels>> = ARIMATHEA
        .iter()
        .map(|name| {
            drawn
                .labels_named(name)
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("{name} is not named on the map: {:?}", drawn.labels))
        })
        .collect();
    // They spread over most of the map's height (240 points), from Rantis and Beit Rima in the
    // north-west to Ramat Rahel in the south.
    let top = labels
        .iter()
        .map(|r| r.top().as_f32())
        .fold(f32::MAX, f32::min);
    let bottom = labels
        .iter()
        .map(|r| r.bottom().as_f32())
        .fold(f32::MIN, f32::max);
    let left = labels
        .iter()
        .map(|r| r.left().as_f32())
        .fold(f32::MAX, f32::min);
    let right = labels
        .iter()
        .map(|r| r.right().as_f32())
        .fold(f32::MIN, f32::max);
    assert!(
        bottom - top > 120.0,
        "{} points top to bottom: {labels:?}",
        bottom - top
    );
    assert!(
        right - left > 150.0,
        "{} points left to right: {labels:?}",
        right - left
    );
    // No two labels overlap.
    for (i, a) in labels.iter().enumerate() {
        for b in &labels[i + 1..] {
            assert!(!a.intersects(b), "{a:?} overlaps {b:?}");
        }
    }
    close(cx, o);
}

/// One map drawn in a window of its own (the egui test draws `map_canvas` into a bare
/// context).
struct MapHost {
    state: map::SharedMap,
    scene: Rc<MapScene>,
    width: f32,
}

impl Render for MapHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = obs_ui_gpui::theme::look(cx);
        div()
            .w(px(self.width))
            .h(px(chart::MINI_MAP))
            .child(map::map_element(
                "jerusalem",
                Rc::clone(&self.state),
                Rc::clone(&self.scene),
                None,
                cx.focus_handle(),
                &look,
            ))
    }
}

/// Ports `atlas_tests.rs::jerusalems_factbook_map_fits_its_four_locations` (GUIDES-18, #304),
/// with Jerusalem's four possible locations as the Starter's geocoding gives them: the
/// Factbook's Map of a place fits them, so Shufat, 5 km north, is well apart from the city,
/// where a regional map (7 degrees tall) drew all four on one spot; drawn, each is named and
/// no two names overlap.
#[gpui_kit::test]
fn jerusalems_factbook_map_fits_its_four_locations(cx: &mut TestAppContext) {
    use obs_engine::{Confidence, MapPlace, PlacePoint};
    let point_at = |location: &str, lon: f64, lat: f64| PlacePoint {
        location: location.into(),
        // Degrees as stored, in millionths.
        #[allow(clippy::cast_possible_truncation)]
        lon_e6: (lon * 1e6).round() as i32,
        #[allow(clippy::cast_possible_truncation)]
        lat_e6: (lat * 1e6).round() as i32,
        score: 1000,
        confidence: Confidence::High,
    };
    let jerusalem = MapPlace {
        entity: "Jerusalem@Jos.10.1-Rev".into(),
        name: "Jerusalem".into(),
        region: None,
        points: vec![
            point_at("Jerusalem", 35.234_167, 31.776_667),
            point_at("City of David", 35.235_556, 31.773_611),
            point_at("Mount Zion", 35.228_611, 31.771_667),
            point_at("Shufat", 35.223_220, 31.820_140),
        ],
        verses: Vec::new(),
    };
    let size = (800.0, f64::from(chart::MINI_MAP));
    let apart = |view: obs_engine::MapView| {
        let [a, b] = [&jerusalem.points[0], &jerusalem.points[3]]
            .map(|p| view.to_screen(p.lon(), p.lat(), size));
        (a.0 - b.0).hypot(a.1 - b.1)
    };
    let places = [jerusalem.clone()];
    let fit = |span| {
        map::fit(
            &places,
            size,
            map::Fit {
                all_points: true,
                min_span: span,
            },
            chart::MAP_FIT_PAD,
        )
    };
    let (regional, fitted) = (fit(map::MINI_MAP_SPAN), fit(map::LOCATIONS_SPAN));
    assert!(apart(regional) < 2.0, "{}", apart(regional));
    assert!(apart(fitted) > 25.0, "{}", apart(fitted));
    // Every location is on the map.
    let visible = fitted.visible(size);
    for p in &jerusalem.points {
        assert!(
            visible.contains(p.lon(), p.lat()),
            "{} is off the map",
            p.location
        );
    }
    // Drawn, each is named, though Jerusalem, the City of David and Mount Zion are a few
    // points apart even fitted (the City of David went unnamed, #304).
    let state: map::SharedMap = Rc::new(RefCell::new(MapState::default()));
    let scene = Rc::new(MapScene {
        places: places.to_vec(),
        all_points: true,
        description: "Map: Jerusalem".into(),
        fit_to: places.to_vec(),
        fit: Some(map::Fit {
            all_points: true,
            min_span: map::LOCATIONS_SPAN,
        }),
        ..MapScene::default()
    });
    let window = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let host_state = Rc::clone(&state);
        cx.open_window(Default::default(), move |_, cx| {
            cx.new(|_| MapHost {
                state: host_state,
                scene,
                width: 800.0,
            })
        })
        .unwrap()
    });
    cx.update_window(window.into(), |_, window, cx| window.frame(cx))
        .unwrap();
    let labels = state.borrow().drawn.labels.clone();
    for p in &jerusalem.points {
        assert!(
            labels.iter().any(|(t, _)| *t == p.location),
            "{} is not named: {labels:?}",
            p.location
        );
    }
    for (i, (ta, a)) in labels.iter().enumerate() {
        for (tb, b) in &labels[i + 1..] {
            assert!(!a.intersects(b), "{ta} {a:?} overlaps {tb} {b:?}");
        }
    }
}

/// Ports `narrow_panels_tests.rs::an_atlas_in_a_side_panel_keeps_labels_clear_of_markers`
/// (SETUP-5): the Atlas at Acts 13 where it opens by default, a side Panel: its summary is
/// shown whole, no label covers a place's marker (its own or another's), and every place is
/// still on the map or in its list.
#[gpui_kit::test]
fn an_atlas_in_a_side_panel_keeps_labels_clear_of_markers(cx: &mut TestAppContext) {
    let o = harness(cx, "side", false);
    let atlas = open_tab(cx, &o, "tool.atlas", json!({ "passage": "Acts 13" }));
    until(cx, &o, "the places", |cx, o| {
        texts(cx, o).iter().any(|t| t.starts_with("Acts 13 · "))
            && !atlas_drawn(cx, o, atlas).labels.is_empty()
    });
    frames(cx, &o, 4);
    let drawn = atlas_drawn(cx, &o, atlas);
    // Nothing drawn past the Panel's edge (the map's or the place list's, whichever is right:
    // they fill the Panel), and the summary (the one text egui may cut with "…" here) whole.
    let list = format!("\"atlas-places\", {})", atlas.0);
    let list = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            (window.elements().into_iter())
                .find(|e| (e.path().last()).is_some_and(|id| format!("{id:?}").contains(&list)))
                .map(|e| e.bounds())
        })
        .unwrap()
        .expect("the place list");
    let edge = list.right().max(drawn.bounds.expect("the map").right());
    let spilled = spills(cx, &o, atlas, edge);
    assert!(
        spilled.is_empty(),
        "drawn past the Panel's edge: {spilled:#?}"
    );
    let summary = shown(cx, &o)
        .into_iter()
        .find(|s| s.text.starts_with("Acts 13 · ") && s.in_tab(atlas))
        .unwrap();
    assert_eq!(summary.text, "Acts 13 · 12 places", "the summary is cut");
    let mut covered = Vec::new();
    for (text, rect) in &drawn.labels {
        let halo = rect.dilate(px(space::XXS));
        for m in &drawn.markers {
            let r = if m.strong {
                chart::MARKER_STRONG
            } else {
                chart::MARKER
            };
            let reach = if m.picked {
                r + chart::RING_GAP + stroke::THICK / 2.0
            } else {
                r + stroke::MEDIUM / 2.0
            };
            let (x, y) = (m.at.x.as_f32(), m.at.y.as_f32());
            let dx = (halo.left().as_f32() - x)
                .max(x - halo.right().as_f32())
                .max(0.0);
            let dy = (halo.top().as_f32() - y)
                .max(y - halo.bottom().as_f32())
                .max(0.0);
            if dx.hypot(dy) < reach {
                covered.push(format!("{text:?} covers the marker at {:?}", m.at));
            }
        }
    }
    assert!(covered.is_empty(), "{covered:#?}");
    for place in [
        "Antioch",
        "Pamphylia",
        "Perga",
        "Salamis",
        "Paphos",
        "Seleucia",
    ] {
        let on_map = !drawn.labels_named(place).is_empty();
        assert!(
            on_map || control_in(cx, &o, atlas, place).is_some(),
            "{place} is neither on the map nor in the list"
        );
    }
    close(cx, o);
}

/// No frame loop: once its places are read the Atlas asks for no frame, and none after the
/// wheel zooms it, a drag pans it or Zoom in is pressed (each draws the frames GPUI schedules
/// and stops).
#[gpui_kit::test]
fn the_atlas_asks_for_no_frames_once_idle_after_zoom_and_pan(cx: &mut TestAppContext) {
    let o = harness(cx, "idle", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "the places", |cx, o| {
        !atlas_drawn(cx, o, atlas).labels_named("Iconium").is_empty()
    });
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the Atlas kept asking for frames"
    );
    let reads = |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.tool_queries().reads());
    let read = reads(cx);
    let middle = atlas_drawn(cx, &o, atlas).bounds.unwrap().center();
    let scale = view_scale(cx, &o, atlas);
    wheel(
        cx,
        &o,
        middle,
        ScrollDelta::Pixels(point(px(0.0), px(120.0))),
    );
    assert!(view_scale(cx, &o, atlas) > scale, "the wheel did not zoom");
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "zoomed, the Atlas kept asking for frames"
    );
    let center = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.atlas_ui(atlas)
                .and_then(|ui| ui.map().view)
                .unwrap()
                .center
        })
    };
    let before = center(cx);
    drag(
        cx,
        &o,
        middle,
        point(middle.x + px(80.0), middle.y + px(40.0)),
    );
    assert_ne!(center(cx), before, "the drag did not pan");
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "panned, the Atlas kept asking for frames"
    );
    click_label(cx, &o, "Zoom in");
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "after Zoom in, it kept asking for frames"
    );
    assert_eq!(reads(cx), read, "moving the map read the places again");
    close(cx, o);
}

/// #392 on the floating windows (#388): the search box is made in the window that shows the
/// Atlas. Text typed in the main window goes with the Tab floated into a window of its own,
/// where its field takes more and the results show there; with both windows drawing, each
/// tick applies the job events once.
#[gpui_kit::test]
fn an_atlas_search_typed_then_floated_finds_places_in_its_window(cx: &mut TestAppContext) {
    let o = harness(cx, "floated", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "the map", |cx, o| {
        !atlas_drawn(cx, o, atlas).labels_named("Iconium").is_empty()
    });
    click_label(cx, &o, obs_ui_gpui::atlas::FIND_PLACE_LABEL);
    type_text(cx, &o, "Ac");
    run(cx, &o, "tab.float", json!({ "tab": atlas.0 }));
    let f = o.shell.read_with(cx, |s, _| {
        let w = s.floating_windows()[0];
        s.floating_window(w).expect("its window is open")
    });
    let field = |cx: &mut TestAppContext| {
        cx.update_window(f, |_, window, cx| {
            window.frame(cx);
            window
                .find_by_label(obs_ui_gpui::atlas::FIND_PLACE_LABEL)
                .value()
                .map(str::to_string)
        })
        .unwrap()
    };
    assert_eq!(
        field(cx).as_deref(),
        Some("Ac"),
        "the typed text stayed behind"
    );
    cx.update_window(f, |_, window, cx| {
        window.frame(cx);
        window.click_label(obs_ui_gpui::atlas::FIND_PLACE_LABEL, cx);
        window.press("end", cx);
        window.type_text("co", cx);
    })
    .unwrap();
    // Both windows drawing, each tick applies the job events once (#391's floating check).
    for tick in 0..5 {
        let before = obs_ui_gpui::job_polls();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(16));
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
    let mut found = false;
    for _ in 0..200 {
        o.shell.read_with(cx, |s, _| s.session().jobs().pump(16));
        cx.run_until_parked();
        found = cx
            .update_window(f, |_, window, cx| {
                window.refresh();
                window.frame(cx);
                window
                    .elements()
                    .into_iter()
                    .any(|e| e.label() == Some("Acco (Acre)"))
            })
            .unwrap();
        if found {
            break;
        }
        frames(cx, &o, 1);
    }
    assert!(found, "no result in the floating window");
    assert_eq!(field(cx).as_deref(), Some("Acco"));
    let _ = cx.update_window(f, |_, window, _| window.remove_window());
    close(cx, o);
}

/// A restored Workspace starts each Atlas afresh, as egui's `rebuild` makes every Tab's state
/// again: the place picked before is not picked in the restored Atlas.
#[gpui_kit::test]
fn a_restored_layouts_atlas_starts_afresh(cx: &mut TestAppContext) {
    let o = harness(cx, "rebuilt", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "the place list", |cx, o| {
        control_in(cx, o, atlas, "Cyprus").is_some()
    });
    run(cx, &o, "layout.save", json!({ "name": "Study" }));
    let row = control_in(cx, &o, atlas, "Cyprus").unwrap();
    click_at(cx, &o, row.center(), Modifiers::default());
    let picked = |cx: &mut TestAppContext, tab: TabId| {
        o.shell.read_with(cx, |s, _| {
            s.atlas_ui(tab)
                .and_then(|ui| ui.selected().map(str::to_string))
        })
    };
    assert!(picked(cx, atlas).is_some(), "Cyprus was not picked");
    run(cx, &o, "layout.restore", json!({ "name": "Study" }));
    settle(cx, &o);
    let restored = tab_of(cx, &o, &TabKind::Tool(Tool::Atlas)).expect("the Atlas restored");
    assert_eq!(
        picked(cx, restored),
        None,
        "the restored Atlas kept the pick"
    );
    close(cx, o);
}

/// Back at a Passage, the Atlas's place list is scrolled where it was, as egui's list keeps
/// its place by Passage (`id_salt(("atlas-places", tab, passage))`): Acts 13's list scrolled
/// down to Pisidia, Acts 21's at its top, Acts 13's again where it was left.
#[gpui_kit::test]
fn going_back_to_a_passage_scrolls_the_atlas_list_back(cx: &mut TestAppContext) {
    let o = harness(cx, "scroll-back", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "the place list", |cx, o| {
        control_in(cx, o, atlas, "Factbook").is_some()
    });
    let top = control_in(cx, &o, atlas, "Factbook").unwrap();
    let window_bottom = px(obs_ui_gpui::tokens::WINDOW_HEIGHT - 40.0);
    for _ in 0..200 {
        if control_in(cx, &o, atlas, "Pisidia").is_some_and(|b| b.bottom() < window_bottom) {
            break;
        }
        wheel_down(cx, &o, top.center(), 40.0);
    }
    settle(cx, &o);
    let scrolled = control_in(cx, &o, atlas, "Pisidia").expect("Pisidia in the list");
    let go = |cx: &mut TestAppContext, text: &str, summary: &str| {
        run(cx, &o, "tab.go", json!({ "tab": atlas.0, "text": text }));
        until(cx, &o, summary, |cx, o| has_text(cx, o, summary));
        settle(cx, &o);
    };
    go(cx, "Acts 21", "Acts 21 · 2 places");
    go(cx, "Acts 13", "Acts 13 · 12 places");
    assert_eq!(
        control_in(cx, &o, atlas, "Pisidia"),
        Some(scrolled),
        "Acts 13's list did not come back where it was"
    );
    close(cx, o);
}

/// #499's review (B4): the place list builds every place, in view or out, as egui's (a plain
/// `ScrollArea::show`), so the keyboard and a screen reader reach each one: Acts 13's twelve
/// located places, though the list shows only the first few.
#[gpui_kit::test]
fn the_atlas_list_builds_every_place_in_view_or_out(cx: &mut TestAppContext) {
    let o = harness(cx, "list-rows", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "the place list", |cx, o| {
        control_in(cx, o, atlas, "Factbook").is_some()
    });
    settle(cx, &o);
    // The rows built, in view or not, by their place in the list.
    let prefix = format!("atlas-place-{}-", atlas.0);
    let mut built: Vec<usize> = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .filter_map(|e| {
                    let id = format!("{:?}", e.path().last()?);
                    let at = id.find(&prefix)? + prefix.len();
                    id[at..].trim_end_matches(['"', ')']).parse().ok()
                })
                .collect()
        })
        .unwrap();
    built.sort_unstable();
    built.dedup();
    assert_eq!(built, (0..12).collect::<Vec<_>>());
    close(cx, o);
}

/// egui's map takes clicks and drags (`Sense::click_and_drag`): a press that moves less than
/// `max_click_dist` is still a click, so a jittery click on Iconium's marker opens its
/// Factbook and leaves the map where it was; past it the press is a drag, which keeps panning
/// when the pointer leaves the map.
#[gpui_kit::test]
fn a_jittery_click_opens_a_place_and_a_drag_pans_past_the_maps_edge(cx: &mut TestAppContext) {
    let o = harness(cx, "jitter", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "Iconium", |cx, o| {
        !atlas_drawn(cx, o, atlas).labels_named("Iconium").is_empty()
    });
    let view = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            (s.atlas_ui(atlas).and_then(|ui| ui.map().view)).expect("the map's view")
        })
    };
    let iconium = label(cx, &o, atlas, "Iconium");
    let marker = marker_beside(&atlas_drawn(cx, &o, atlas), iconium);
    let before = view(cx);
    drag(
        cx,
        &o,
        marker,
        point(marker.x + px(3.0), marker.y + px(2.0)),
    );
    assert_eq!(view(cx), before, "a jitter panned the map");
    let factbook = focused(cx, &o).unwrap();
    assert_eq!(
        key_of(cx, &o, factbook),
        Some(Key::Headword("Iconium@Act.13.51-2Ti".into())),
        "a jittery click did not open Iconium's Factbook"
    );
    o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.focus(atlas);
        cx.notify();
    });
    settle(cx, &o);
    let map_at = atlas_drawn(cx, &o, atlas).bounds.unwrap();
    let from = map_at.center();
    let to = point(map_at.right() + px(150.0), from.y);
    let before = view(cx);
    drag(cx, &o, from, to);
    let after = view(cx);
    let moved =
        (before.center.0 - after.center.0) * obs_engine::base_map::LONGITUDE_SCALE * after.scale;
    let want = f64::from((to.x - from.x).as_f32());
    assert!(
        (moved - want).abs() < 1.0,
        "the drag panned {moved} points of {want}: it stopped at the map's edge"
    );
    close(cx, o);
}

/// egui pans the map by `drag_delta`, the pointer's move since the last frame once the press
/// is a drag: a drag in small steps pans by what moved after it went past `max_click_dist`
/// (6 points), never the movement before it; and a press whose pointer leaves the map is a
/// drag at once (egui decides a `click_and_drag` drag when the pointer is off the widget, as no
/// click can come).
#[gpui_kit::test]
fn a_drag_pans_the_map_only_by_its_movement_past_the_click_distance(cx: &mut TestAppContext) {
    let o = harness(cx, "drag-delta", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "Iconium", |cx, o| {
        !atlas_drawn(cx, o, atlas).labels_named("Iconium").is_empty()
    });
    let view = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            (s.atlas_ui(atlas).and_then(|ui| ui.map().view)).expect("the map's view")
        })
    };
    let panned = |before: &obs_engine::base_map::MapView, after: &obs_engine::base_map::MapView| {
        (after.center.0 - before.center.0) * obs_engine::base_map::LONGITUDE_SCALE * after.scale
    };
    let map_at = atlas_drawn(cx, &o, atlas).bounds.unwrap();
    // 2 points left at a time: 2, 4 and 6 are within the click distance, 8 and 10 past it.
    let from = map_at.center();
    let steps: Vec<_> = (1..=5)
        .map(|k| point(from.x - px(2.0 * k as f32), from.y))
        .collect();
    let before = view(cx);
    drag_through(cx, &o, from, &steps);
    let moved = panned(&before, &view(cx));
    assert!(
        (moved - 4.0).abs() < 0.1,
        "a 10-point drag panned {moved} points, not the 4 past the click distance"
    );
    // Off the map's right edge 4 points from the press: a drag already, panning the 4.
    let from = point(map_at.right() - px(2.0), map_at.center().y);
    let before = view(cx);
    drag_through(cx, &o, from, &[point(from.x + px(4.0), from.y)]);
    let moved = panned(&before, &view(cx));
    assert!(
        (moved + 4.0).abs() < 0.1,
        "leaving the map 4 points from the press panned {moved} points, not 4"
    );
    close(cx, o);
}

/// egui's map is a focusable Image (`Sense::click_and_drag` / `Sense::click`, named by its
/// `WidgetInfo`): Tab reaches the Atlas's map ("Map of Acts 13: …") and a place's Factbook Map
/// ("Map: …"), and a key there does nothing.
#[gpui_kit::test]
fn the_atlas_and_factbook_maps_are_tab_stops_named_for_their_places(cx: &mut TestAppContext) {
    let o = harness(cx, "map-tab-stop", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "Iconium", |cx, o| {
        !atlas_drawn(cx, o, atlas).labels_named("Iconium").is_empty()
    });
    let map_named = |cx: &mut TestAppContext, tab: TabId, prefix: &str| {
        let mine = format!("\"tab-view\", {})", tab.0);
        controls(cx, &o)
            .into_iter()
            .find(|(l, _, path)| l.starts_with(prefix) && path.contains(&mine))
            .map(|(l, ..)| l)
            .unwrap_or_else(|| panic!("no map named {prefix}…"))
    };
    let name = map_named(cx, atlas, "Map of ");
    assert!(name.starts_with("Map of Acts 13: "), "{name}");
    let view = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            (s.atlas_ui(atlas).and_then(|ui| ui.map().view)).expect("the map's view")
        })
    };
    tab_to(cx, &o, &name);
    let before = view(cx);
    for key in ["enter", "space", "right"] {
        press(cx, &o, key);
    }
    assert_eq!(view(cx), before, "a key moved the map");
    assert_eq!(
        focused(cx, &o),
        Some(atlas),
        "a key on the map left the Atlas"
    );
    // A place's Factbook Map.
    let iconium = label(cx, &o, atlas, "Iconium");
    let marker = marker_beside(&atlas_drawn(cx, &o, atlas), iconium);
    click_at(cx, &o, marker, Modifiers::default());
    let factbook = focused(cx, &o).unwrap();
    until(cx, &o, "Iconium's Map", |cx, o| {
        find_in(cx, o, factbook, "Konya · High confidence").is_some()
    });
    let name = map_named(cx, factbook, "Map: ");
    // The click left the keyboard on the Atlas's map, behind the Factbook now: a click on the
    // Factbook's page takes it there, as a user would.
    let konya = find_in(cx, &o, factbook, "Konya · High confidence").unwrap();
    click_at(cx, &o, konya.center(), Modifiers::default());
    tab_to(cx, &o, &name);
    close(cx, o);
}

/// #499: the place list's buttons (lighter than a Button since #499) are Tab stops in the
/// list's order: a place's name, Enter picks it (selected for a screen reader), then its
/// Factbook ›, which Space opens.
#[gpui_kit::test]
fn the_place_lists_buttons_are_tab_stops_that_enter_and_space_press(cx: &mut TestAppContext) {
    let o = harness(cx, "list-keys", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "Iconium", |cx, o| {
        !atlas_drawn(cx, o, atlas).labels_named("Iconium").is_empty()
    });
    let named = |cx: &mut TestAppContext, label: &str| {
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            (window.elements().into_iter())
                .find(|e| e.label() == Some(label) && e.role() == Some(gpui_kit::Role::Button))
        })
        .unwrap()
        .unwrap_or_else(|| panic!("no {label:?} button"))
    };
    tab_to(cx, &o, "Iconium");
    let place = named(cx, "Iconium");
    assert_eq!(place.focused(), Some(true));
    assert_eq!(place.selected(), Some(false));
    press(cx, &o, "enter");
    let place = named(cx, "Iconium");
    assert_eq!(place.selected(), Some(true), "Enter did not pick Iconium");
    assert_eq!(place.focused(), Some(true));
    press(cx, &o, "tab");
    assert_eq!(
        focused_label(cx, &o).map(|(l, _)| l).as_deref(),
        Some(obs_ui_gpui::atlas::FACTBOOK)
    );
    press(cx, &o, "shift-tab");
    assert_eq!(
        focused_label(cx, &o).map(|(l, _)| l).as_deref(),
        Some("Iconium")
    );
    press(cx, &o, "tab");
    press(cx, &o, "space");
    let factbook = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, factbook),
        Some(TabKind::Guide(Guide::Factbook))
    );
    assert_eq!(
        key_of(cx, &o, factbook),
        Some(Key::Headword("Iconium@Act.13.51-2Ti".into()))
    );
    close(cx, o);
}

/// #504: the place list has egui's scroll bar (its `ScrollArea`'s `ScrollStyle::floating()`):
/// hidden until the pointer is over the list, thin over it, wide over the bar, its handle
/// dragged or the track pressed scrolling Acts 13's twelve places.
#[gpui_kit::test]
fn the_atlas_place_list_has_eguis_scroll_bar(cx: &mut TestAppContext) {
    let o = harness(cx, "scroll-bar", false);
    let atlas = open_atlas(cx, &o);
    until(cx, &o, "the place list", |cx, o| {
        control_in(cx, o, atlas, "Factbook").is_some()
    });
    settle(cx, &o);
    let first = control_in(cx, &o, atlas, "Factbook").unwrap();
    support::scroll_bar::behaves_as_eguis(
        cx,
        o.handle,
        &format!("\"atlas-places-bar\", {}", atlas.0),
    );
    // Dragged back to the top, the list shows its first place where it was.
    assert_eq!(control_in(cx, &o, atlas, "Factbook"), Some(first));
    close(cx, o);
}
