//! The Library Tab on GPUI (#389), driven headlessly (#379). Each test names the egui test it
//! ports: the egui `library_tab.rs` unit tests, `shell_tests::library`, `library_rows_tests`,
//! `library_wording_tests` and `collections_tests` (their Library parts).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_base::test_support::{ElementSnapshot, texts};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollDelta, ScrollEvent, TestAppContext,
    TouchPhase, Window, point, px, size,
};
use obs_engine::{LibraryEntry, TabId, TabKind};
use obs_model::ResourceType;
use obs_ui_gpui::Shell;
use obs_ui_gpui::library::{
    self, Area, DropSlot, NOTHING_MATCHES, ROW_H, RowColumns, RowSpot, Span, Widest, drop_slot,
    filter_match, licence_name,
};
use obs_ui_gpui::tokens::{size as tsize, space};
use serde_json::json;
use support::Driver;

// ---------------------------------------------------------------------------------------------
// The egui `library_tab.rs` unit tests: drop slots and row columns.

/// Bible rows A, B, C, `ROW_H` tall with 6-point gaps, from y = 0.
fn rows() -> Vec<RowSpot> {
    ["A", "B", "C"]
        .iter()
        .enumerate()
        .map(|(i, id)| {
            #[allow(clippy::cast_precision_loss)]
            let top = i as f32 * (ROW_H + 6.0);
            RowSpot {
                id: (*id).to_string(),
                ty: ResourceType::Bible,
                position: i,
                rect: Area {
                    left: 0.0,
                    top,
                    right: 200.0,
                    bottom: top + ROW_H,
                },
            }
        })
        .collect()
}

fn drop_region() -> Area {
    Area {
        left: 0.0,
        top: -ROW_H,
        right: 200.0,
        bottom: 96.0 + ROW_H,
    }
}

fn drop_at(dragged: &str, y: f32) -> Option<(usize, f32)> {
    drop_slot(&rows(), dragged, (100.0, y), drop_region(), ROW_H).map(|s| (s.to, s.y))
}

#[test]
fn drops_outside_the_visible_library_list_cancel() {
    let region = drop_region();
    for p in [
        (region.left - 1.0, 8.0),
        (region.right + 1.0, 8.0),
        (100.0, region.top - 1.0),
        (100.0, region.bottom + 1.0),
    ] {
        assert_eq!(drop_slot(&rows(), "C", p, region, ROW_H), None);
    }
    // Even a row still partly laid out above the viewport is not a drop target there.
    let clipped = Area {
        top: 10.0,
        ..region
    };
    assert_eq!(drop_slot(&rows(), "C", (100.0, 8.0), clipped, ROW_H), None);
}

#[test]
fn the_drop_line_marks_where_the_row_lands() {
    // A 0..28, B 34..62, C 68..96: gaps centred on 31 and 65.
    assert_eq!(drop_at("C", 20.0), Some((1, 31.0)));
    assert_eq!(drop_at("C", 31.0), Some((1, 31.0)));
    assert_eq!(drop_at("C", 8.0), Some((0, 0.0)));
    assert_eq!(drop_at("A", 40.0), None);
    assert_eq!(drop_at("A", 31.0), None);
    assert_eq!(drop_at("A", 55.0), Some((1, 65.0)));
    assert_eq!(drop_at("A", 100.0), Some((2, 96.0)));
    assert_eq!(drop_at("A", 96.0 + ROW_H + 1.0), None);
    assert_eq!(drop_at("C", -ROW_H - 1.0), None);
    let slot = drop_slot(&rows(), "C", (100.0, 20.0), drop_region(), ROW_H).unwrap();
    assert_eq!(
        slot,
        DropSlot {
            to: 1,
            left: 0.0,
            right: 200.0,
            y: 31.0
        }
    );
}

#[test]
fn filtered_rows_keep_their_place_above_a_dropped_row() {
    // B is hidden by the filter: the shown rows are A (position 0) and C (position 2).
    let mut rows = rows();
    rows.remove(1);
    rows[1].rect.top -= ROW_H + 6.0;
    rows[1].rect.bottom -= ROW_H + 6.0;
    let to =
        |id: &str, y: f32| drop_slot(&rows, id, (100.0, y), drop_region(), ROW_H).map(|s| s.to);
    assert_eq!(to("C", 5.0), Some(0));
    assert_eq!(to("A", 60.0), Some(2));
    assert_eq!(to("A", 36.0), Some(1));
}

/// Widths like the Starter library's: "Abbott-Smith", "grc", "Public domain".
const WIDEST: Widest = Widest {
    abbreviation: 84.0,
    language: 20.0,
    badge: 80.0,
};

fn in_order(c: &RowColumns) -> Vec<Span> {
    let mut out = vec![c.abbreviation, c.title];
    out.extend(c.language);
    out.extend(c.badge);
    out
}

fn assert_apart(c: &RowColumns, width: f32) {
    let parts = in_order(c);
    for pair in parts.windows(2) {
        assert!(pair[0].max + space::M <= pair[1].min + 0.01, "{c:?}");
    }
    assert!(parts.last().unwrap().max <= width - space::XS, "{c:?}");
}

#[test]
fn a_wide_row_has_every_column_and_a_title_of_its_own() {
    let c = RowColumns::fit(WIDEST, 460.0);
    assert!(c.language.is_some() && c.badge.is_some(), "{c:?}");
    assert_eq!(c.abbreviation.span(), WIDEST.abbreviation);
    assert!(c.title.span() >= tsize::TITLE_MIN, "{c:?}");
    assert_eq!(c.badge.unwrap().max, 460.0 - space::XS);
    assert_apart(&c, 460.0);
}

#[test]
fn a_narrowing_row_drops_the_badge_then_the_language_before_the_title() {
    let mut dropped_badge_at = None;
    let mut dropped_language_at = None;
    for width in (100..=600).rev().map(|w| w as f32) {
        let c = RowColumns::fit(WIDEST, width);
        assert_apart(&c, width);
        assert!(
            c.language.is_some() || c.badge.is_none(),
            "the language went before the badge: {c:?}"
        );
        if c.badge.is_some() || c.language.is_some() {
            assert!(c.title.span() >= tsize::TITLE_MIN, "{width}: {c:?}");
        }
        if c.badge.is_none() && dropped_badge_at.is_none() {
            dropped_badge_at = Some(width);
        }
        if c.language.is_none() && dropped_language_at.is_none() {
            dropped_language_at = Some(width);
        }
    }
    assert!(
        dropped_badge_at > dropped_language_at,
        "{dropped_badge_at:?}"
    );
}

#[test]
fn a_long_abbreviation_yields_to_the_title() {
    let long = Widest {
        abbreviation: 300.0,
        ..WIDEST
    };
    assert_eq!(
        RowColumns::fit(long, 600.0).abbreviation.span(),
        tsize::FIELD_NARROW
    );
    let c = RowColumns::fit(long, 260.0);
    assert_eq!(c.title.span(), tsize::TITLE_MIN, "{c:?}");
    assert_apart(&c, 260.0);
    let c = RowColumns::fit(long, 180.0);
    assert_eq!(c.abbreviation.span(), tsize::FIELD_NUMBER);
    assert!(c.title.span() > tsize::FIELD_NUMBER, "{c:?}");
    assert_apart(&c, 180.0);
}

#[test]
fn a_filter_match_starts_at_its_word() {
    let kjv = "King James Version with Strong's Numbers";
    assert_eq!(filter_match(kjv, "strong"), Some((30, "Strong's Numbers")));
    assert_eq!(filter_match(kjv, "king"), Some((4, kjv)));
    assert_eq!(
        filter_match(kjv, "ames"),
        Some((10, "James Version with Strong's Numbers"))
    );
    assert_eq!(
        filter_match(kjv, "s ver"),
        Some((14, "James Version with Strong's Numbers"))
    );
    assert_eq!(filter_match(kjv, "hebrew"), None);
    assert_eq!(filter_match(kjv, ""), None);
    assert_eq!(filter_match("Ἀρχὴ Λόγος", "λόγ"), Some((8, "Λόγος")));
}

/// Port of library_wording_tests `licence_names_read_in_words`.
#[test]
fn licence_names_read_in_words() {
    for (spdx, name) in [
        ("LicenseRef-PublicDomain", "Public domain"),
        ("LicenseRef-PD", "Public domain"),
        ("LicenseRef-unknown", "Unknown"),
        ("", "Unknown"),
        ("CC-BY-4.0", "CC BY 4.0"),
        ("CC-BY-SA-4.0", "CC BY-SA 4.0"),
        ("CC0-1.0", "CC0 1.0"),
        ("OFL-1.1", "OFL-1.1"),
        ("LicenseRef-GPL", "GPL"),
        (
            "LicenseRef-Copyrighted-Permission-to-distribute-granted-to-CrossWire",
            "Copyrighted",
        ),
        ("LicenseRef-Some-Other-Terms", "Other licence"),
    ] {
        assert_eq!(licence_name(spdx), name, "{spdx}");
    }
}

// ---------------------------------------------------------------------------------------------
// The driver.

/// The egui Shell tests' Library: TB (English), HEB (Hebrew) and HNUM (English, numbered the
/// Hebrew way), in that Preferred order.
fn shell_test_bibles() -> Vec<obs_model::Resource> {
    let mut heb = support::hebrew_genesis_1();
    heb.manifest.resource_id = "heb-test".into();
    heb.manifest.title = "Hebrew test".into();
    heb.manifest.abbreviation = "HEB".into();
    heb.manifest.language = "hbo".into();
    heb.manifest.license = "LicenseRef-PD".into();
    let mut tb = support::numbered_bible("test-bible", "Test Bible", "TB", false);
    tb.manifest.license = "LicenseRef-PublicDomain".into();
    let mut hnum = support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true);
    hnum.manifest.license = "LicenseRef-PublicDomain".into();
    vec![tb, heb, hnum]
}

struct Open {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
}

fn open_session(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
    width: f32,
) -> (AnyWindowHandle, Entity<Shell>) {
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(obs_ui_gpui::tokens::WINDOW_HEIGHT)),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    // The default arrangement (the Library beside the Bibles), without the First-run tour.
    settle(cx, handle);
    run(cx, &shell, "layout.reset", json!({}));
    settle(cx, handle);
    (handle, shell)
}

/// The window over the egui Shell tests' three Bibles, the Library Tab open.
fn open(cx: &mut TestAppContext, name: &str) -> Open {
    let (mut session, lab) = support::session(name);
    support::only(&mut session, &lab, &shell_test_bibles());
    open_with(cx, session, lab, obs_ui_gpui::tokens::WINDOW_WIDTH)
}

fn open_with(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
    lab: support::Lab,
    width: f32,
) -> Open {
    let (handle, shell) = open_session(cx, session, width);
    run(cx, &shell, "library.open", json!({}));
    settle(cx, handle);
    Open { handle, shell, lab }
}

fn close(cx: &mut TestAppContext, o: Open) {
    let Open { handle, shell, lab } = o;
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..4 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn run(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str, params: serde_json::Value) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run(id, &params).unwrap_or_else(|| panic!("{id} failed"));
            cx.notify();
        })
    });
}

fn with_window<R>(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    f: impl FnOnce(&mut Window, &mut gpui_kit::App) -> R,
) -> R {
    let out = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            f(window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    out
}

fn click_at(cx: &mut TestAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    with_window(cx, handle, |window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    });
    settle(cx, handle);
}

fn click_label(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) {
    let at = with_window(cx, handle, |w, _| w.find_by_label(label).bounds().center());
    click_at(cx, handle, at);
}

fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    with_window(cx, handle, |w, cx| w.press(key, cx));
    settle(cx, handle);
}

fn type_text(cx: &mut TestAppContext, handle: AnyWindowHandle, text: &str) {
    with_window(cx, handle, |w, cx| w.type_text(text, cx));
    settle(cx, handle);
}

/// A press of `button` (and its release) at `at`, `clicks` times in a row.
fn mouse(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    at: Point<Pixels>,
    button: MouseButton,
    clicks: usize,
) {
    with_window(cx, handle, |w, cx| {
        w.pointer_move(at, cx);
        for n in 1..=clicks {
            w.dispatch_event(
                gpui_kit::InputEvent::to_platform_input(MouseDownEvent {
                    button,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: n,
                    first_mouse: false,
                }),
                cx,
            );
            w.dispatch_event(
                gpui_kit::InputEvent::to_platform_input(MouseUpEvent {
                    button,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: n,
                }),
                cx,
            );
            w.frame(cx);
        }
    });
    settle(cx, handle);
}

fn right_click(cx: &mut TestAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    mouse(cx, handle, at, MouseButton::Right, 1);
}

/// The pointer moves with the left button held.
fn drag_move(w: &mut Window, at: Point<Pixels>, cx: &mut gpui_kit::App) {
    w.dispatch_event(
        gpui_kit::InputEvent::to_platform_input(MouseMoveEvent {
            position: at,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }),
        cx,
    );
    w.frame(cx);
}

/// Press at `from`, move in ten steps to `to` with the button held, let go there.
fn drag(cx: &mut TestAppContext, handle: AnyWindowHandle, from: Point<Pixels>, to: Point<Pixels>) {
    drag_start(cx, handle, from, to);
    with_window(cx, handle, |w, cx| w.pointer_up(to, cx));
    settle(cx, handle);
}

/// Press at `from` and move in ten steps to `to`, the button still held.
fn drag_start(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    from: Point<Pixels>,
    to: Point<Pixels>,
) {
    with_window(cx, handle, |w, cx| {
        w.pointer_move(from, cx);
        w.pointer_down(from, cx);
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let at = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            drag_move(w, at, cx);
        }
    });
}

fn wheel(cx: &mut TestAppContext, handle: AnyWindowHandle, at: Point<Pixels>, dy: f32) {
    with_window(cx, handle, |w, cx| {
        w.dispatch_event(
            gpui_kit::InputEvent::to_platform_input(ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: Default::default(),
            }),
            cx,
        );
        w.frame(cx);
    });
    settle(cx, handle);
}

/// The resource id in an element path's `library-row-<id>`.
fn row_id(path: &[gpui_kit::ElementId]) -> Option<String> {
    path.iter().find_map(|id| match id {
        gpui_kit::ElementId::Name(n) => n.strip_prefix("library-row-").map(str::to_string),
        _ => None,
    })
}

/// The Library rows in view, top to bottom: (resource id, row element).
fn row_elements(w: &Window) -> Vec<(String, ElementSnapshot)> {
    let mut out: Vec<(String, ElementSnapshot)> = w
        .elements()
        .into_iter()
        .filter(|e| e.role() == Some(Role::ListItem) && e.visible())
        .filter_map(|e| Some((row_id(e.path())?, e)))
        .collect();
    out.sort_by(|a, b| {
        f32::from(a.1.bounds().origin.y).total_cmp(&f32::from(b.1.bounds().origin.y))
    });
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// The abbreviations of the Library rows in view, top to bottom.
fn row_names(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    let ids: Vec<String> = with_window(cx, o.handle, |w, _| {
        row_elements(w).into_iter().map(|(id, _)| id).collect()
    });
    cx.update(|cx| {
        let lib = &o.shell.read(cx).session().library;
        ids.iter()
            .map(|id| {
                lib.get(id)
                    .map_or_else(|| id.clone(), |e| e.manifest.abbreviation.clone())
            })
            .collect()
    })
}

/// The row of `abbrev`'s centre.
fn row_pos(cx: &mut TestAppContext, o: &Open, abbrev: &str) -> Point<Pixels> {
    let id = cx.update(|cx| {
        let lib = &o.shell.read(cx).session().library;
        lib.entries()
            .iter()
            .find(|e| e.manifest.abbreviation == abbrev)
            .map(|e| e.manifest.resource_id.clone())
            .unwrap_or_else(|| panic!("no {abbrev}"))
    });
    with_window(cx, o.handle, |w, _| {
        row_elements(w)
            .into_iter()
            .find(|(i, _)| *i == id)
            .map(|(_, e)| e.bounds().center())
            .unwrap_or_else(|| panic!("no row {abbrev} in view"))
    })
}

/// Where a row's drag handle is.
fn handle_of(cx: &mut TestAppContext, o: &Open, abbrev: &str) -> Point<Pixels> {
    let c = row_pos(cx, o, abbrev);
    let left = with_window(cx, o.handle, |w, _| {
        row_elements(w)
            .into_iter()
            .find(|(_, e)| e.bounds().center() == c)
            .map(|(_, e)| e.bounds().origin.x)
            .unwrap()
    });
    point(left + px(library::HANDLE_W / 2.0), c.y)
}

/// The row the ★ is on.
fn starred(cx: &mut TestAppContext, o: &Open) -> String {
    let star = with_window(cx, o.handle, |w, _| {
        texts(w)
            .into_iter()
            .filter(|t| t.text() == "★" && t.visible())
            .map(|t| t.path().to_vec())
            .collect::<Vec<_>>()
    });
    let ids: Vec<String> = star.iter().filter_map(|p| row_id(p)).collect();
    assert_eq!(ids.len(), 1, "★ on {ids:?}");
    cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .library
            .get(&ids[0])
            .unwrap()
            .manifest
            .abbreviation
            .clone()
    })
}

fn library_tab(cx: &mut TestAppContext, o: &Open) -> TabId {
    cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.tabs().find(|t| t.kind == TabKind::Library).unwrap().id
    })
}

fn library_state<R>(
    cx: &mut TestAppContext,
    o: &Open,
    f: impl FnOnce(&library::LibraryTab) -> R,
) -> R {
    let tab = library_tab(cx, o);
    cx.update(|cx| f(o.shell.read(cx).library_tab(tab).unwrap().read(cx)))
}

/// Whether an element labelled `label` is in the frame.
fn labelled(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) -> bool {
    with_window(cx, handle, |w, _| {
        w.elements().iter().any(|e| e.label() == Some(label))
    })
}

fn shown_texts(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    with_window(cx, handle, |w, _| {
        texts(w)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| t.text().to_string())
            .collect()
    })
}

fn command_count(cx: &mut TestAppContext, o: &Open, id: &str) -> usize {
    cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .command_log()
            .iter()
            .filter(|c| **c == id)
            .count()
    })
}

/// Click a chip by its label (a language, a Collection).
fn click_chip(cx: &mut TestAppContext, o: &Open, label: &str) {
    let at = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| {
                e.label() == Some(label)
                    && format!("{:?}", e.path()).contains("library-")
                    && !format!("{:?}", e.path()).contains("library-row-")
            })
            .unwrap_or_else(|| panic!("no {label} chip"))
            .bounds()
            .center()
    });
    click_at(cx, o.handle, at);
}

/// Type `text` into the Library's Filter box.
fn filter(cx: &mut TestAppContext, o: &Open, text: &str) {
    click_label(cx, o.handle, "Filter Library");
    type_text(cx, o.handle, text);
}

fn dictionaries(n: usize) -> Vec<LibraryEntry> {
    (0..n)
        .map(|n| LibraryEntry {
            manifest: obs_model::Manifest::new(
                format!("dict-{n:03}"),
                format!("Dictionary {n:03}"),
                format!("D{n:03}"),
                ResourceType::Dictionary,
                "en",
            ),
            path: format!("/nonexistent/dict-{n:03}.obr").into(),
        })
        .collect()
}

fn add_entries(cx: &mut TestAppContext, o: &Open, entries: Vec<LibraryEntry>) {
    cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            for e in entries {
                s.session_mut().library.add(e);
            }
            cx.notify();
        })
    });
    settle(cx, o.handle);
}

/// The Library list's visible region.
fn list_bounds(cx: &mut TestAppContext, o: &Open) -> Bounds<Pixels> {
    with_window(cx, o.handle, |w, _| {
        let rows = row_elements(w);
        let first = rows.first().unwrap().1.bounds();
        let last = rows.last().unwrap().1.bounds();
        Bounds {
            origin: first.origin,
            size: size(first.size.width, last.bottom() - first.top()),
        }
    })
}

// ---------------------------------------------------------------------------------------------
// shell_tests::library

/// Port of shell_tests `rows_are_grouped_by_type_with_language_and_licence`.
#[gpui_kit::test]
fn rows_are_grouped_by_type_with_language_and_licence(cx: &mut TestAppContext) {
    let o = open(cx, "library-grouped");
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM"]);
    let shown = shown_texts(cx, o.handle);
    for t in ["BIBLES", "Test Bible", "Public domain", "English", "Hebrew"] {
        assert!(shown.iter().any(|s| s == t), "{t:?} missing: {shown:?}");
    }
    // A row names its language as the chips do, never by its code (#307).
    assert!(!shown.iter().any(|s| s == "hbo" || s == "en"), "{shown:?}");
    assert_eq!(starred(cx, &o), "TB");
    add_entries(
        cx,
        &o,
        vec![LibraryEntry {
            manifest: obs_model::Manifest::new(
                "test-dictionary",
                "Test Dictionary",
                "DICT",
                ResourceType::Dictionary,
                "en",
            ),
            path: "/nonexistent/test-dictionary.obr".into(),
        }],
    );
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM", "DICT"]);
    let heading = |cx: &mut TestAppContext, name: &str| {
        with_window(cx, o.handle, |w, _| {
            texts(w)
                .into_iter()
                .find(|t| t.text() == name && t.visible())
                .unwrap_or_else(|| panic!("no {name}"))
                .bounds()
        })
    };
    let bibles = heading(cx, "BIBLES");
    let dictionaries = heading(cx, "DICTIONARIES");
    assert!(bibles.bottom() < row_pos(cx, &o, "TB").y);
    assert!(row_pos(cx, &o, "HNUM").y < dictionaries.top());
    assert!(dictionaries.bottom() < row_pos(cx, &o, "DICT").y);
    assert!(
        shown_texts(cx, o.handle)
            .iter()
            .any(|t| t == "Test Dictionary")
    );
    close(cx, o);
}

/// The rows are a screen reader's list: an AccessKit `List` named for them holds every
/// `ListItem` row.
#[gpui_kit::test]
fn the_rows_are_items_of_a_list_named_for_them(cx: &mut TestAppContext) {
    let o = open(cx, "library-a11y-list");
    let (lists, rows) = with_window(cx, o.handle, |w, _| {
        let lists: Vec<ElementSnapshot> = w
            .elements()
            .into_iter()
            .filter(|e| e.role() == Some(Role::List) && e.label() == Some(library::ROWS_LIST))
            .collect();
        (lists, row_elements(w))
    });
    assert_eq!(lists.len(), 1, "one {:?} list", library::ROWS_LIST);
    let list = lists[0].path().to_vec();
    assert_eq!(rows.len(), 3);
    for (id, row) in rows {
        assert!(row.path().starts_with(&list), "{id} is not in the list");
    }
    close(cx, o);
}

/// Port of shell_tests `a_focused_row_keeps_focus_as_the_big_library_scrolls`: only the rows
/// in view are drawn (#227), yet a row keeps the keyboard as the list scrolls, and Enter opens
/// that row.
#[gpui_kit::test]
fn a_focused_row_keeps_focus_as_the_big_library_scrolls(cx: &mut TestAppContext) {
    let o = open(cx, "library-focus-scroll");
    add_entries(cx, &o, dictionaries(400));
    let focused_row = |cx: &mut TestAppContext| {
        with_window(cx, o.handle, |w, _| {
            row_elements(w)
                .into_iter()
                .find(|(_, e)| e.focused() == Some(true))
                .map(|(id, _)| id)
        })
    };
    let mut reached = false;
    for _ in 0..200 {
        press(cx, o.handle, "tab");
        if focused_row(cx).as_deref() == Some("dict-004") {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab must reach the D004 row");
    let target = row_pos(cx, &o, "D004");
    wheel(cx, o.handle, target, -2.0 * ROW_H);
    assert!(
        row_pos(cx, &o, "D004").y < target.y - px(ROW_H),
        "the list did not scroll"
    );
    assert_eq!(focused_row(cx).as_deref(), Some("dict-004"));
    press(cx, o.handle, "enter");
    let opened = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.tab(ws.focused().unwrap()).unwrap().kind.clone()
    });
    assert_eq!(opened, TabKind::Resource("dict-004".into()));
    close(cx, o);
}

/// The rows' focus handles are kept only for the rows the list has: a big library filtered
/// down keeps no handle for each row it ever drew.
#[gpui_kit::test]
fn filtering_a_big_library_drops_the_focus_kept_for_rows_it_no_longer_has(cx: &mut TestAppContext) {
    let o = open(cx, "library-focus-prune");
    add_entries(cx, &o, dictionaries(400));
    let drawn = library_state(cx, &o, |l| l.row_focus_count());
    assert!(drawn > 3, "{drawn} rows drawn");
    filter(cx, &o, "HEB");
    let rows = library_state(cx, &o, |l| l.row_spots().len());
    assert_eq!(row_names(cx, &o), ["HEB", "HNUM"]);
    assert!(
        library_state(cx, &o, |l| l.row_focus_count()) <= rows,
        "focus handles kept for rows no longer listed"
    );
    close(cx, o);
}

/// Port of shell_tests `a_row_dragged_out_of_view_by_the_wheel_still_drops`.
#[gpui_kit::test]
fn a_row_dragged_out_of_view_by_the_wheel_still_drops(cx: &mut TestAppContext) {
    let o = open(cx, "library-drag-wheel");
    add_entries(cx, &o, dictionaries(400));
    let from = handle_of(cx, &o, "D001");
    let to = point(from.x, from.y + px(3.0 * ROW_H));
    drag_start(cx, o.handle, from, to);
    let list = list_bounds(cx, &o);
    with_window(cx, o.handle, |w, cx| {
        w.dispatch_event(
            gpui_kit::InputEvent::to_platform_input(ScrollEvent {
                position: to,
                delta: ScrollDelta::Pixels(point(px(0.0), -list.size.height)),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: Default::default(),
            }),
            cx,
        );
        w.frame(cx);
    });
    let drawn = row_names(cx, &o);
    assert!(
        drawn.len() > 3 && drawn.iter().all(|t| t != "D001"),
        "D001 still in view: {drawn:?}"
    );
    let below = row_pos(cx, &o, &drawn[2]);
    let below = point(below.x, below.y + px(8.0));
    with_window(cx, o.handle, |w, cx| {
        drag_move(w, below, cx);
        w.pointer_up(below, cx);
    });
    settle(cx, o.handle);
    assert_eq!(
        command_count(cx, &o, "library.move"),
        1,
        "the drop moved nothing"
    );
    let order: Vec<String> = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .library
            .of_type(ResourceType::Dictionary)
            .map(|e| e.manifest.resource_id.clone())
            .collect()
    });
    assert_ne!(order[1], "dict-001", "{:?}", &order[..8]);
    close(cx, o);
}

/// Port of shell_tests `a_big_library_draws_only_the_rows_in_view_and_scrolls_to_the_last`.
#[gpui_kit::test]
fn a_big_library_draws_only_the_rows_in_view_and_scrolls_to_the_last(cx: &mut TestAppContext) {
    let o = open(cx, "library-big");
    add_entries(cx, &o, dictionaries(400));
    // Rows drawn, whether or not in view.
    let drawn_all = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| e.role() == Some(Role::ListItem) && row_id(e.path()).is_some())
            .count()
    });
    let panel_h = f32::from(list_bounds(cx, &o).size.height).max(400.0);
    let screenful = (obs_ui_gpui::tokens::WINDOW_HEIGHT / ROW_H) as usize + 2;
    assert!(
        (1..=screenful).contains(&drawn_all),
        "{drawn_all} rows drawn for a list {panel_h} high"
    );
    let first = row_names(cx, &o);
    let dictionaries = first.iter().position(|t| t.starts_with('D')).unwrap();
    assert!(dictionaries >= 3, "the Bibles come first: {first:?}");
    let at = row_pos(cx, &o, "TB");
    for _ in 0..200 {
        if row_names(cx, &o).last().map(String::as_str) == Some("D399") {
            break;
        }
        wheel(cx, o.handle, at, -400.0);
    }
    let last = row_names(cx, &o);
    assert_eq!(last.last().map(String::as_str), Some("D399"), "{last:?}");
    let numbers: Vec<u32> = last
        .iter()
        .filter(|t| t.starts_with('D'))
        .map(|t| t[1..].parse().unwrap())
        .collect();
    assert!(numbers.windows(2).all(|w| w[1] == w[0] + 1), "{numbers:?}");
    close(cx, o);
}

/// Port of shell_tests `reordering_persists_across_restarts_and_changes_which_bible_is_starred`.
#[gpui_kit::test]
fn reordering_persists_across_restarts_and_changes_which_bible_is_starred(cx: &mut TestAppContext) {
    let o = open(cx, "library-reorder");
    let from = handle_of(cx, &o, "HNUM");
    let tb = row_pos(cx, &o, "TB");
    drag(cx, o.handle, from, point(tb.x, tb.y - px(8.0)));
    assert_eq!(row_names(cx, &o), ["HNUM", "TB", "HEB"]);
    assert_eq!(starred(cx, &o), "HNUM");
    // Move down and Move up from the right-click menu.
    let p = row_pos(cx, &o, "HNUM");
    right_click(cx, o.handle, p);
    click_label(cx, o.handle, "Move down");
    assert_eq!(row_names(cx, &o), ["TB", "HNUM", "HEB"]);
    let p = row_pos(cx, &o, "HEB");
    right_click(cx, o.handle, p);
    click_label(cx, o.handle, "Move up");
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM"]);
    let from = handle_of(cx, &o, "HNUM");
    let tb = row_pos(cx, &o, "TB");
    drag(cx, o.handle, from, point(tb.x, tb.y - px(8.0)));
    assert_eq!(row_names(cx, &o), ["HNUM", "TB", "HEB"]);
    for id in ["library.move", "library.move_up", "library.move_down"] {
        assert!(command_count(cx, &o, id) > 0, "{id} not run");
    }
    // Relaunch: the same order and the same ★.
    let Open { handle, shell, lab } = o;
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    // The library first, then the User database, whose Preferred order it takes.
    let mut session = obs_engine::Session::new(obs_engine::JobMode::Inline);
    let dir = lab.root.join("only");
    session.library.set_directory(dir.clone());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    for f in files {
        session.library.add_file(&f).unwrap();
    }
    let (store, _) = obs_store::UserStore::open(&lab.root.join("user.db")).unwrap();
    session.attach_user(Box::new(store));
    let o = open_with(cx, session, lab, obs_ui_gpui::tokens::WINDOW_WIDTH);
    assert_eq!(row_names(cx, &o), ["HNUM", "TB", "HEB"]);
    assert_eq!(starred(cx, &o), "HNUM");
    close(cx, o);
}

/// Port of shell_tests `a_dragged_row_lands_in_the_gap_the_drop_line_marks`.
#[gpui_kit::test]
fn a_dragged_row_lands_in_the_gap_the_drop_line_marks(cx: &mut TestAppContext) {
    let o = open(cx, "library-drop-line");
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM"]);
    let (tb, heb) = (row_pos(cx, &o, "TB"), row_pos(cx, &o, "HEB"));
    let from = handle_of(cx, &o, "HNUM");
    drag(cx, o.handle, from, point(tb.x, (tb.y + heb.y) / 2.0));
    assert_eq!(row_names(cx, &o), ["TB", "HNUM", "HEB"]);
    assert_eq!(starred(cx, &o), "TB");
    let from = handle_of(cx, &o, "HEB");
    let tb = row_pos(cx, &o, "TB");
    drag(cx, o.handle, from, point(tb.x, tb.y + px(8.0)));
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM"]);
    // TB on the upper half of HEB stays put; on its lower half it goes below HEB.
    let from = handle_of(cx, &o, "TB");
    let heb = row_pos(cx, &o, "HEB");
    drag(cx, o.handle, from, point(heb.x, heb.y - px(8.0)));
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM"]);
    let from = handle_of(cx, &o, "TB");
    drag(cx, o.handle, from, point(heb.x, heb.y + px(8.0)));
    assert_eq!(row_names(cx, &o), ["HEB", "TB", "HNUM"]);
    assert_eq!(starred(cx, &o), "HEB");
    // Dropped well away from the rows: cancelled.
    let hnum = row_pos(cx, &o, "HNUM");
    let far = point(hnum.x, hnum.y + px(5.0 * ROW_H));
    let from = handle_of(cx, &o, "HNUM");
    drag(cx, o.handle, from, far);
    assert_eq!(row_names(cx, &o), ["HEB", "TB", "HNUM"]);
    // Escape cancels a drag in progress.
    let from = handle_of(cx, &o, "HNUM");
    let heb = row_pos(cx, &o, "HEB");
    let to = point(heb.x, heb.y - px(8.0));
    drag_start(cx, o.handle, from, to);
    with_window(cx, o.handle, |w, cx| {
        w.press("escape", cx);
        w.pointer_up(to, cx);
    });
    settle(cx, o.handle);
    assert_eq!(row_names(cx, &o), ["HEB", "TB", "HNUM"]);
    assert_eq!(
        command_count(cx, &o, "library.move"),
        3,
        "one library.move per drop that moved a row"
    );
    close(cx, o);
}

/// Port of shell_tests `dropping_over_another_panel_does_not_change_or_persist_preferred_order`.
#[gpui_kit::test]
fn dropping_over_another_panel_does_not_change_or_persist_preferred_order(cx: &mut TestAppContext) {
    let o = open(cx, "library-drop-outside");
    let tb = row_pos(cx, &o, "TB");
    let list = list_bounds(cx, &o);
    // Left of the Library's Panel, in another one.
    let other = point(list.left() - px(200.0), tb.y - px(8.0));
    let from = handle_of(cx, &o, "HNUM");
    drag(cx, o.handle, from, other);
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM"]);
    assert_eq!(starred(cx, &o), "TB");
    assert_eq!(command_count(cx, &o, "library.move"), 0);
    close(cx, o);
}

/// Port of shell_tests `filtering_by_text_and_by_language_works_together`.
#[gpui_kit::test]
fn filtering_by_text_and_by_language_works_together(cx: &mut TestAppContext) {
    let o = open(cx, "library-filter");
    filter(cx, &o, "hebrew");
    assert_eq!(row_names(cx, &o), ["HEB", "HNUM"]);
    click_chip(cx, &o, "Hebrew");
    assert_eq!(row_names(cx, &o), ["HEB"]);
    click_chip(cx, &o, "English");
    assert_eq!(row_names(cx, &o), ["HEB", "HNUM"]);
    // Clearing the text leaves the chips filtering.
    click_label(cx, o.handle, "Filter Library");
    for _ in 0.."hebrew".len() {
        press(cx, o.handle, "backspace");
    }
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM"]);
    click_chip(cx, &o, "English");
    assert_eq!(row_names(cx, &o), ["HEB"]);
    click_chip(cx, &o, "Hebrew");
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM"]);
    // A filter that matches nothing says so, and Clear the filter shows every row again.
    filter(cx, &o, "zzz");
    assert!(row_names(cx, &o).is_empty());
    assert!(labelled(cx, o.handle, NOTHING_MATCHES));
    click_label(cx, o.handle, library::CLEAR_FILTER);
    assert_eq!(row_names(cx, &o), ["TB", "HEB", "HNUM"]);
    let tab = library_tab(cx, &o);
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).tab_filter(tab).to_string()),
        ""
    );
    close(cx, o);
}

/// Port of shell_tests `removing_the_last_resource_of_a_selected_language_restores_unfiltered_rows`.
#[gpui_kit::test]
fn removing_the_last_resource_of_a_selected_language_restores_unfiltered_rows(
    cx: &mut TestAppContext,
) {
    let o = open(cx, "library-remove-language");
    click_chip(cx, &o, "Hebrew");
    assert_eq!(row_names(cx, &o), ["HEB"]);
    let p = row_pos(cx, &o, "HEB");
    right_click(cx, o.handle, p);
    click_label(cx, o.handle, "Remove…");
    click_label(cx, o.handle, "Cancel");
    assert_eq!(
        row_names(cx, &o),
        ["HEB"],
        "Cancel keeps the language filter"
    );
    let p = row_pos(cx, &o, "HEB");
    right_click(cx, o.handle, p);
    click_label(cx, o.handle, "Remove…");
    click_label(cx, o.handle, "Remove");
    cx.update(|cx| {
        let lib = &o.shell.read(cx).session().library;
        assert!(lib.get("heb-test").is_none());
        assert_eq!(lib.languages(), ["English"]);
    });
    assert_eq!(row_names(cx, &o), ["TB", "HNUM"]);
    assert!(library_state(cx, &o, |l| l.languages.is_empty()));
    assert!(!labelled(cx, o.handle, NOTHING_MATCHES));
    click_chip(cx, &o, "English");
    click_chip(cx, &o, "English");
    assert_eq!(row_names(cx, &o), ["TB", "HNUM"]);
    assert!(library_state(cx, &o, |l| l.languages.is_empty()));
    close(cx, o);
}

fn opened(cx: &mut TestAppContext, o: &Open, id: &str) -> usize {
    cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .filter(|t| t.kind == TabKind::Resource(id.into()))
            .count()
    })
}

/// Back to the Library Tab.
fn show_library(cx: &mut TestAppContext, o: &Open) {
    run(cx, &o.shell, "library.open", json!({}));
    settle(cx, o.handle);
}

/// Port of shell_tests `enter_double_click_and_right_click_open`.
#[gpui_kit::test]
fn enter_double_click_and_right_click_open(cx: &mut TestAppContext) {
    let o = open(cx, "library-open");
    let p = row_pos(cx, &o, "HEB");
    mouse(cx, o.handle, p, MouseButton::Left, 2);
    assert_eq!(opened(cx, &o, "heb-test"), 1);
    show_library(cx, &o);
    let p = row_pos(cx, &o, "HNUM");
    click_at(cx, o.handle, p);
    assert_eq!(opened(cx, &o, "heb-num"), 0, "a single click only selects");
    press(cx, o.handle, "enter");
    assert_eq!(opened(cx, &o, "heb-num"), 1);
    show_library(cx, &o);
    let p = row_pos(cx, &o, "HEB");
    right_click(cx, o.handle, p);
    click_label(cx, o.handle, "Open");
    assert_eq!(opened(cx, &o, "heb-test"), 2);
    close(cx, o);
}

/// Port of shell_tests `tab_focused_row_opens_on_enter_without_activating_the_filter`.
#[gpui_kit::test]
fn tab_focused_row_opens_on_enter_without_activating_the_filter(cx: &mut TestAppContext) {
    let o = open(cx, "library-tab-enter");
    let p = row_pos(cx, &o, "HNUM");
    click_at(cx, o.handle, p);
    let before = command_count(cx, &o, "resource.open");
    click_label(cx, o.handle, "Filter Library");
    press(cx, o.handle, "enter");
    assert_eq!(
        command_count(cx, &o, "resource.open"),
        before,
        "Enter in the filter must not open a row"
    );
    let mut reached = false;
    for _ in 0..64 {
        press(cx, o.handle, "tab");
        let focused = with_window(cx, o.handle, |w, _| {
            row_elements(w)
                .into_iter()
                .find(|(_, e)| e.focused() == Some(true))
                .map(|(id, _)| id)
        });
        if focused.as_deref() == Some("heb-test") {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab must reach the HEB row");
    assert_eq!(
        library_state(cx, &o, |l| l.selected.clone()).as_deref(),
        Some("heb-num")
    );
    assert_eq!(
        command_count(cx, &o, "resource.open"),
        before,
        "Tab only moves focus"
    );
    press(cx, o.handle, "enter");
    assert_eq!(command_count(cx, &o, "resource.open"), before + 1);
    let opened = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        let t = ws.tab(ws.focused().unwrap()).unwrap();
        (t.kind.clone(), t.title.clone())
    });
    assert_eq!(opened, (TabKind::Resource("heb-test".into()), "HEB".into()));
    close(cx, o);
}

/// Port of shell_tests `enter_with_a_context_menu_open_does_not_open_the_selected_row`: Enter
/// belongs to the open menu. Its items take the keyboard, as every GPUI menu's do, so Enter
/// runs the item that has it (egui's menu takes Enter without running one).
#[gpui_kit::test]
fn enter_with_a_context_menu_open_does_not_open_the_selected_row(cx: &mut TestAppContext) {
    let o = open(cx, "library-menu-enter");
    let before = command_count(cx, &o, "resource.open");
    let p = row_pos(cx, &o, "HEB");
    right_click(cx, o.handle, p);
    assert!(library_state(cx, &o, |l| l.menu.is_some()));
    // Down to About: Enter runs the item that has the keyboard, never the row.
    press(cx, o.handle, "down");
    press(cx, o.handle, "enter");
    assert_eq!(
        command_count(cx, &o, "resource.open"),
        before,
        "Enter belongs to the open menu"
    );
    assert_eq!(
        command_count(cx, &o, "resource.about"),
        1,
        "Enter ran the menu's item"
    );
    close(cx, o);
}

/// Shift+F10 opens a focused row's menu, and Move up there moves it, from the keyboard alone.
#[gpui_kit::test]
fn shift_f10_opens_a_rows_menu_and_moves_it_from_the_keyboard(cx: &mut TestAppContext) {
    let o = open(cx, "library-keyboard-move");
    let p = row_pos(cx, &o, "HNUM");
    click_at(cx, o.handle, p);
    press(cx, o.handle, "shift-f10");
    assert!(library_state(cx, &o, |l| l.menu.is_some()));
    // Open, About, Collections, Move up.
    for _ in 0..3 {
        press(cx, o.handle, "down");
    }
    press(cx, o.handle, "enter");
    assert_eq!(row_names(cx, &o), ["TB", "HNUM", "HEB"]);
    close(cx, o);
}

/// Press Tab until the element labelled `label` has the keyboard.
fn tab_to(cx: &mut TestAppContext, o: &Open, label: &str) {
    for _ in 0..64 {
        let focused = with_window(cx, o.handle, |w, _| {
            w.elements()
                .into_iter()
                .any(|e| e.focused() == Some(true) && e.label() == Some(label))
        });
        if focused {
            return;
        }
        press(cx, o.handle, "tab");
    }
    panic!("Tab never reached {label:?}");
}

/// The egui Library opens the selected row on Enter only while nothing has the keyboard
/// (`focused().is_none()`): Enter on a focused chip is the chip's.
#[gpui_kit::test]
fn enter_on_a_focused_chip_toggles_it_and_does_not_open_the_selected_row(cx: &mut TestAppContext) {
    let o = open(cx, "library-chip-enter");
    let p = row_pos(cx, &o, "HNUM");
    click_at(cx, o.handle, p);
    let before = command_count(cx, &o, "resource.open");
    tab_to(cx, &o, "Hebrew");
    press(cx, o.handle, "enter");
    assert_eq!(
        command_count(cx, &o, "resource.open"),
        before,
        "Enter on a chip must not open the selected row"
    );
    assert_eq!(library_state(cx, &o, |l| l.languages.clone()), ["Hebrew"]);
    close(cx, o);
}

/// Shift+F10 on a focused chip is not the selected row's: no row menu opens.
#[gpui_kit::test]
fn shift_f10_on_a_focused_chip_does_not_open_the_selected_rows_menu(cx: &mut TestAppContext) {
    let o = open(cx, "library-chip-menu");
    let p = row_pos(cx, &o, "HNUM");
    click_at(cx, o.handle, p);
    tab_to(cx, &o, "Hebrew");
    press(cx, o.handle, "shift-f10");
    assert!(library_state(cx, &o, |l| l.menu.is_none()));
    close(cx, o);
}

/// A row's tooltip says how to open it, and promises no drag onto a Panel: GPUI has no
/// Library → Workspace drag until #216 (egui's tooltip adds "or drag it onto a Panel").
#[gpui_kit::test]
fn a_rows_tooltip_says_how_to_open_it_without_a_drag_onto_a_panel(cx: &mut TestAppContext) {
    let o = open(cx, "library-row-tip");
    let p = row_pos(cx, &o, "HEB");
    with_window(cx, o.handle, |w, cx| w.pointer_move(p, cx));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    settle(cx, o.handle);
    let tips: Vec<String> = with_window(cx, o.handle, |w, _| {
        (w.find_all_by_role(Role::Tooltip).into_iter())
            .filter_map(|t| t.label().map(str::to_string))
            .collect()
    });
    let tip = tips
        .iter()
        .find(|t| t.starts_with("Hebrew test · "))
        .unwrap_or_else(|| panic!("no row tooltip in {tips:?}"));
    assert!(
        tip.ends_with(" — double-click or Enter to open; right-click for more"),
        "{tip}"
    );
    close(cx, o);
}

/// Ctrl/Cmd+Enter on a row that has the keyboard opens it in a new split (egui's `split_held`).
#[gpui_kit::test]
fn secondary_enter_on_a_focused_row_opens_it_in_a_new_split(cx: &mut TestAppContext) {
    let o = open(cx, "library-row-split");
    let panels = |cx: &mut TestAppContext| {
        cx.update(|cx| o.shell.read(cx).session().workspace.panels().count())
    };
    let before = panels(cx);
    tab_to(cx, &o, "HEB Hebrew test");
    press(cx, o.handle, "secondary-enter");
    assert_eq!(panels(cx), before + 1, "HEB opened in a new split");
    let opened = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.tab(ws.focused().unwrap()).unwrap().kind.clone()
    });
    assert_eq!(opened, TabKind::Resource("heb-test".into()));
    close(cx, o);
}

// ---------------------------------------------------------------------------------------------
// library_rows_tests (#302), over the gallery's Starter subset.

/// One part of a row as drawn: its text (cut with "…" when it does not fit) and bounds.
#[derive(Debug, Clone)]
struct Part {
    shown: String,
    bounds: Bounds<Pixels>,
}

#[derive(Debug)]
struct PaintedRow {
    title: String,
    parts: Vec<Part>,
    row: Bounds<Pixels>,
}

impl PaintedRow {
    fn title_part(&self) -> &Part {
        &self.parts[1]
    }

    fn elided(&self) -> bool {
        self.title_part().shown != self.title
    }
}

fn painted_rows(cx: &mut TestAppContext, o: &Open) -> Vec<PaintedRow> {
    let (rows, parts) = with_window(cx, o.handle, |w, _| {
        let rows = row_elements(w);
        let parts: Vec<(String, Part)> = texts(w)
            .into_iter()
            .filter(|t| t.visible() && t.text() != "★")
            .filter_map(|t| {
                Some((
                    row_id(t.path())?,
                    Part {
                        shown: t.text().to_string(),
                        bounds: t.bounds(),
                    },
                ))
            })
            .collect();
        (rows, parts)
    });
    cx.update(|cx| {
        let lib = &o.shell.read(cx).session().library;
        rows.into_iter()
            .map(|(id, e)| {
                let mut ps: Vec<Part> = parts
                    .iter()
                    .filter(|(i, _)| *i == id)
                    .map(|(_, p)| p.clone())
                    .collect();
                ps.sort_by(|a, b| {
                    f32::from(a.bounds.origin.x).total_cmp(&f32::from(b.bounds.origin.x))
                });
                PaintedRow {
                    title: lib.get(&id).unwrap().manifest.title.clone(),
                    parts: ps,
                    row: e.bounds(),
                }
            })
            // A row the list's edge cuts shows no whole part.
            .filter(|r| r.parts.len() >= 2)
            .collect()
    })
}

fn assert_no_overlap(rows: &[PaintedRow]) {
    for row in rows {
        for pair in row.parts.windows(2) {
            assert!(
                pair[0].bounds.right() <= pair[1].bounds.left(),
                "{:?} paints over {:?} in the row of {:?}",
                pair[0].shown,
                pair[1].shown,
                row.title
            );
        }
        for p in &row.parts {
            assert!(
                p.bounds.left() >= row.row.left() && p.bounds.right() <= row.row.right(),
                "{:?} leaves its row {:?}: {:?}",
                p.shown,
                row.row,
                p.bounds
            );
        }
    }
}

fn assert_ellipsis_when_cut(rows: &[PaintedRow]) {
    for row in rows {
        let title = &row.title_part().shown;
        if title.starts_with('…') {
            let middle = title.trim_matches('…');
            assert!(row.title.contains(middle), "{title:?}");
        } else if row.elided() {
            assert!(
                title.ends_with('…'),
                "{:?} is cut without an ellipsis: {title:?}",
                row.title
            );
            assert!(
                row.title.starts_with(title.trim_end_matches('…')),
                "{title:?}"
            );
        }
    }
}

/// The gallery's Library over the Starter subset, in Dark, `width` wide.
fn open_gallery(cx: &mut TestAppContext, name: &str, width: f32) -> Open {
    let (session, lab) = support::session(name);
    let o = open_with(cx, session, lab, width);
    run(cx, &o.shell, "view.theme", json!({ "value": "dark" }));
    settle(cx, o.handle);
    o
}

/// A window whose Library Panel is as wide as the egui gallery's (about 460 points: GPUI's
/// default arrangement gives the right Panel a little less of a 1400-point window).
const GALLERY_WINDOW: f32 = 1520.0;

/// The window width that leaves the default layout's Library Panel about 230 points wide.
const NARROW_WINDOW: f32 = 690.0;

/// Port of library_rows_tests `library_columns_line_up_and_licences_read_in_words`.
#[gpui_kit::test]
fn library_columns_line_up_and_licences_read_in_words(cx: &mut TestAppContext) {
    // The gallery's window width.
    let o = open_gallery(cx, "library-rows-wide", GALLERY_WINDOW);
    let rows = painted_rows(cx, &o);
    assert!(rows.len() > 5, "{rows:?}");
    assert_no_overlap(&rows);
    for i in 0..4 {
        let lefts: Vec<f32> = rows
            .iter()
            .filter(|r| r.parts.len() == 4)
            .map(|r| f32::from(r.parts[i].bounds.left()))
            .collect();
        assert!(lefts.len() > 5, "rows without all four parts: {rows:?}");
        assert!(
            lefts.iter().all(|x| (x - lefts[0]).abs() < 0.5),
            "column {i} starts at {lefts:?}"
        );
    }
    let shown = shown_texts(cx, o.handle);
    assert!(shown.iter().any(|t| t == "Public domain"), "{shown:?}");
    assert!(
        !shown.iter().any(|t| t.starts_with("LicenseRef-")),
        "{shown:?}"
    );
    assert_ellipsis_when_cut(&rows);
    close(cx, o);
}

/// Port of library_rows_tests
/// `library_rows_in_a_narrow_panel_drop_the_badge_and_language_not_the_title`.
#[gpui_kit::test]
fn library_rows_in_a_narrow_panel_drop_the_badge_and_language_not_the_title(
    cx: &mut TestAppContext,
) {
    let o = open_gallery(cx, "library-rows-narrow", NARROW_WINDOW);
    let rows = painted_rows(cx, &o);
    assert!(rows.len() > 5, "{rows:?}");
    let width = f32::from(rows[0].row.size.width);
    assert!(width < 260.0, "the Library list is {width} wide");
    assert_no_overlap(&rows);
    assert_ellipsis_when_cut(&rows);
    for row in &rows {
        assert_eq!(row.parts.len(), 2, "{row:?}");
        for p in &row.parts {
            assert!(
                p.shown.trim_end_matches('…').chars().count() >= 3,
                "{row:?}"
            );
        }
    }
    assert!(
        rows.iter().any(PaintedRow::elided),
        "no title cut short: {rows:?}"
    );
    close(cx, o);
}

/// Port of library_rows_tests `library_titles_stay_readable_at_the_larger_interface_size`.
#[gpui_kit::test]
fn library_titles_stay_readable_at_the_larger_interface_size(cx: &mut TestAppContext) {
    let o = open_gallery(cx, "library-rows-larger", GALLERY_WINDOW);
    run(
        cx,
        &o.shell,
        "view.interface_size",
        json!({ "value": "larger" }),
    );
    settle(cx, o.handle);
    let rows = painted_rows(cx, &o);
    assert!(rows.len() > 5, "{rows:?}");
    assert_no_overlap(&rows);
    assert_ellipsis_when_cut(&rows);
    for row in &rows {
        let shown = row.title_part().shown.trim_end_matches('…').chars().count();
        assert!(
            shown >= 15 || !row.elided(),
            "{:?} shows only {:?}",
            row.title,
            row.title_part().shown
        );
    }
    close(cx, o);
}

/// Port of library_rows_tests `a_cut_library_title_shows_the_part_the_filter_matched`.
#[gpui_kit::test]
fn a_cut_library_title_shows_the_part_the_filter_matched(cx: &mut TestAppContext) {
    let o = open_gallery(cx, "library-rows-filtered", NARROW_WINDOW);
    filter(cx, &o, "hebrew");
    let rows = painted_rows(cx, &o);
    assert!(rows.len() > 1, "{rows:?}");
    assert_no_overlap(&rows);
    assert_ellipsis_when_cut(&rows);
    for row in rows
        .iter()
        .filter(|r| r.title.to_lowercase().contains("hebrew"))
    {
        let shown = &row.title_part().shown;
        assert!(shown.contains("Hebrew"), "{:?} shows {shown:?}", row.title);
    }
    assert!(
        rows.iter().any(|r| r.title_part().shown.starts_with('…')),
        "no title shown from its match: {rows:?}"
    );
    close(cx, o);
}

// ---------------------------------------------------------------------------------------------
// collections_tests (#153): the Library's parts.

/// The KJV, three Commentaries (TCC, ALPHA and BETA), a Lexicon and a Dictionary (the egui
/// collections tests' `harness`).
fn open_collections(cx: &mut TestAppContext, name: &str) -> Open {
    use obs_engine::testing::{bibles, commentary, study};
    use obs_scripture::{Book, Passage, Verse};
    let john = |c, v| Verse::new(Book::John, c, v);
    let chapter = Passage::new(john(3, 1), john(3, 21)).unwrap();
    let resources = [
        bibles::kjv(),
        study::tcc(),
        commentary(
            "alpha",
            "Alpha Commentary",
            "ALPHA",
            &[(
                chapter,
                Some("The Night Visit"),
                "A teacher comes by night with questions about new birth and the kingdom.",
            )],
        ),
        commentary(
            "beta",
            "Beta Notes",
            "BETA",
            &[(
                Passage::verse(john(3, 16)),
                None,
                "16. Love, gift, belief and life together in one verse.",
            )],
        ),
        study::tlx(),
        study::tbd(),
    ];
    let (mut session, lab) = support::session(name);
    support::only(&mut session, &lab, &resources);
    open_with(cx, session, lab, obs_ui_gpui::tokens::WINDOW_WIDTH)
}

/// Replace the text of the field labelled `label`.
fn type_into(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str, text: &str) {
    click_label(cx, handle, label);
    press(cx, handle, "secondary-a");
    type_text(cx, handle, text);
}

/// The Collection window's × in its title band (egui's `Window::open`, #477) closes it,
/// saving nothing.
#[gpui_kit::test]
fn the_collection_windows_close_button_closes_it(cx: &mut TestAppContext) {
    let o = open_collections(cx, "collections-close");
    click_label(cx, o.handle, library::NEW_COLLECTION);
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().editor.is_some()));
    type_into(cx, o.handle, "Name", "Commentaries");
    click_label(
        cx,
        o.handle,
        &format!("Close {}", library::NEW_COLLECTION_TITLE),
    );
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().editor.is_none()));
    let saved = cx.update(|cx| {
        (o.shell.read(cx).session().library)
            .collection_members("Commentaries")
            .len()
    });
    assert_eq!(saved, 0, "nothing saved");
    close(cx, o);
}

/// Port of collections_tests
/// `a_rule_collection_made_with_new_collection_filters_the_library_and_scopes_a_search`: New
/// Collection…, the rules' count, Save, the chip and All; then the Search Tool's Choose…
/// narrowing a Library search to the Collection (#395).
#[gpui_kit::test]
fn a_rule_collection_made_with_new_collection_filters_the_library_and_scopes_a_search(
    cx: &mut TestAppContext,
) {
    let o = open_collections(cx, "collections-library");
    assert_eq!(
        row_names(cx, &o),
        ["KJV", "TCC", "ALPHA", "BETA", "TLX", "TBD"]
    );
    click_label(cx, o.handle, library::NEW_COLLECTION);
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().editor.is_some()));
    type_into(cx, o.handle, "Name", "Commentaries");
    type_into(cx, o.handle, "Rules", "type:commentary");
    let shown = shown_texts(cx, o.handle);
    assert!(
        shown.iter().any(|t| t == "3 Resources in the Library now"),
        "{shown:?}"
    );
    click_label(cx, o.handle, "Save");
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().editor.is_none()));
    let members = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .library
            .collection_members("Commentaries")
    });
    assert_eq!(members, ["tcc", "alpha", "beta"]);
    click_chip(cx, &o, "Commentaries");
    assert_eq!(row_names(cx, &o), ["TCC", "ALPHA", "BETA"]);
    click_chip(cx, &o, library::ALL_RESOURCES);
    assert_eq!(row_names(cx, &o).len(), 6);

    // The Search Tool: Choose… → the Collection searches just its Commentaries.
    let settle_search = |cx: &mut TestAppContext| {
        for _ in 0..400 {
            cx.update(|cx| o.shell.update(cx, |s, _| s.session().jobs().pump(16)));
            settle(cx, o.handle);
            let busy = cx.update(|cx| {
                let s = o.shell.read(cx).session();
                s.search.is_building() || s.bible_search_running()
            });
            if !busy {
                return;
            }
        }
    };
    // The library's Search indexes built first, as the egui harness's settle builds them.
    settle_search(cx);
    run(
        cx,
        &o.shell,
        "search.run",
        json!({ "text": "covenant", "mode": "library" }),
    );
    settle_search(cx);
    let summary = |cx: &mut TestAppContext| {
        let shown: Vec<String> = support::windows::all_shown(cx, o.handle);
        shown
            .iter()
            .find(|t| t.ends_with(" searched)"))
            .cloned()
            .unwrap_or_else(|| panic!("no summary: {shown:?}"))
    };
    assert!(
        summary(cx).ends_with("in 3 Resources (5 searched)"),
        "{}",
        summary(cx)
    );
    click_label(cx, o.handle, "Choose…");
    let collection = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| {
                e.path()
                    .iter()
                    .any(|p| format!("{p:?}").contains("\"search-collection-Commentaries\""))
            })
            .map(|e| e.bounds().center())
            .expect("the Collection's switch")
    });
    click_at(cx, o.handle, collection);
    press(cx, o.handle, "escape");
    settle_search(cx);
    assert_eq!(summary(cx), "3 paragraphs in 1 Resource (3 searched)");
    // Its chip, found by its Close button's name.
    assert!(
        support::windows::all_shown(cx, o.handle)
            .iter()
            .any(|t| t == "Remove Collection: Commentaries"),
        "its chip"
    );
    close(cx, o);
}

/// Port of collections_tests
/// `a_rows_collections_submenu_adds_by_hand_and_the_guide_filters_commentaries`: the row's
/// Collections submenu half.
#[gpui_kit::test]
fn a_rows_collections_submenu_adds_by_hand_and_the_guide_filters_commentaries(
    cx: &mut TestAppContext,
) {
    let o = open_collections(cx, "collections-submenu");
    run(
        cx,
        &o.shell,
        "collection.save",
        json!({ "name": "Night reading" }),
    );
    settle(cx, o.handle);
    let beta = row_pos(cx, &o, "BETA");
    right_click(cx, o.handle, beta);
    click_label(cx, o.handle, "Collections");
    let at = with_window(cx, o.handle, |w, _| {
        w.find_all_by_role(Role::MenuItemCheckBox)
            .into_iter()
            .find(|e| e.label() == Some("Night reading"))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, o.handle, at);
    let members = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .library
            .collection_members("Night reading")
    });
    assert_eq!(members, ["beta"]);
    close(cx, o);
}

/// Port of collections_tests `edit_keeps_a_removed_resource_chosen_by_hand_until_it_is_unticked`.
#[gpui_kit::test]
fn edit_keeps_a_removed_resource_chosen_by_hand_until_it_is_unticked(cx: &mut TestAppContext) {
    let o = open_collections(cx, "collections-removed");
    run(
        cx,
        &o.shell,
        "collection.save",
        json!({ "name": "Pair", "resources": "tcc,beta" }),
    );
    run(
        cx,
        &o.shell,
        "library.remove",
        json!({ "id": "tcc", "confirm": true }),
    );
    settle(cx, o.handle);
    let edit = |cx: &mut TestAppContext| {
        click_chip(cx, &o, "Pair");
        click_label(cx, o.handle, library::EDIT_COLLECTION);
        assert!(
            labelled(cx, o.handle, library::EDIT_COLLECTION_TITLE),
            "the window"
        );
    };
    let by_hand = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .session()
                .library
                .collection("Pair")
                .map(|c| c.resources.clone())
                .unwrap()
        })
    };
    edit(cx);
    assert!(
        shown_texts(cx, o.handle)
            .iter()
            .any(|t| t == "Not in the Library now"),
        "{:?}",
        shown_texts(cx, o.handle)
    );
    click_label(cx, o.handle, "Save");
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().editor.is_none()));
    assert_eq!(by_hand(cx), ["tcc", "beta"]);
    click_chip(cx, &o, library::ALL_RESOURCES);
    edit(cx);
    click_label(cx, o.handle, "tcc");
    click_label(cx, o.handle, "Save");
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().editor.is_none()));
    assert_eq!(by_hand(cx), ["beta"]);
    close(cx, o);
}

/// The empty Library offers the Starter library (#223).
#[gpui_kit::test]
fn an_empty_library_offers_the_starter_library(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("library-empty");
    support::only(&mut session, &lab, &[]);
    let o = open_with(cx, session, lab, obs_ui_gpui::tokens::WINDOW_WIDTH);
    let shown = shown_texts(cx, o.handle);
    assert!(
        with_window(cx, o.handle, |w, _| w
            .elements()
            .iter()
            .any(|e| e.label() == Some(library::EMPTY_LIBRARY))),
        "{shown:?}"
    );
    let at = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| {
                e.label() == Some(library::ADD_STARTER)
                    && format!("{:?}", e.path()).contains("library-add-starter")
            })
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, o.handle, at);
    assert_eq!(command_count(cx, &o, "library.starter"), 1);
    close(cx, o);
}

/// #396 review N4: "Clear the filter" tells the Shell its Tab's filter changed (as every
/// change to the Shell's state does), not only the Library Tab: whatever draws from the Shell
/// draws the cleared filter.
#[gpui_kit::test]
fn clear_the_filter_notifies_the_shell(cx: &mut TestAppContext) {
    let o = open(cx, "library-clear-notifies");
    filter(cx, &o, "zzz");
    assert!(labelled(cx, o.handle, NOTHING_MATCHES));
    let at = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .find_by_label(library::CLEAR_FILTER)
                .bounds()
                .center()
        })
        .unwrap();
    let notified = std::rc::Rc::new(std::cell::Cell::new(0));
    let n = notified.clone();
    let _watch = cx.update(|cx| cx.observe(&o.shell, move |_, _| n.set(n.get() + 1)));
    cx.update_window(o.handle, |_, window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    let tab = library_tab(cx, &o);
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).tab_filter(tab).to_string()),
        ""
    );
    assert!(notified.get() > 0, "the Shell is notified");
    close(cx, o);
}
