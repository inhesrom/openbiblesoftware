//! A Tab's header as egui's `header` draws it (#475): the Resource's title right before the
//! parallel resources' ‹ chooser ▾ ›, the chooser an egui ComboBox (72 points, its filled
//! triangle at the right, lapis while its list is open), and the Link set's colour bar down the
//! header's left edge, wider on the focused Tab, whose header is on the field colour.
//!
//! What a frame painted is read as the contrast audit reads it (`support::paint`), in the
//! Page tone tests' window (`page_tone.rs`).

#![cfg(any(target_os = "linux", target_os = "macos"))]

use crate::page_tone::{Open, close, launch_with, painted, run, settle};
use crate::support;

use gpui_base::test_support::ElementSnapshot;
use gpui_kit::{Bounds, HeadlessAppContext, Hsla, Pixels, Role};
use obs_engine::TabId;
use obs_ui_gpui::tokens::{Chrome, size, space};
use obs_ui_gpui::workspace::parallel_labels;
use serde_json::json;
use support::Driver as _;
use support::paint::{PaintedFill, PaintedFrame};

/// egui's `Spacing::icon_width`, which its ComboBox's triangle is drawn in.
const ICON_WIDTH: f32 = 14.0;

fn hsla(c: obs_engine::Rgb) -> Hsla {
    obs_ui_gpui::tokens::rgba(c).into()
}

fn chrome(cx: &mut HeadlessAppContext) -> Chrome {
    cx.update(|cx| obs_ui_gpui::theme::look(cx).chrome)
}

/// A fresh window with no Tab, then each of `ids` opened in a Panel of its own, left to
/// right (the last one's Tab the focused one); their Tabs.
fn bibles(cx: &mut HeadlessAppContext, name: &str, ids: &[&str]) -> (Open, Vec<TabId>) {
    bibles_in(cx, name, obs_ui_gpui::tokens::WINDOW_WIDTH, ids)
}

/// [`bibles`] in a window `width` points wide.
fn bibles_in(
    cx: &mut HeadlessAppContext,
    name: &str,
    width: f32,
    ids: &[&str],
) -> (Open, Vec<TabId>) {
    let o = launch_with(cx, name, width, &[]);
    let tabs: Vec<TabId> = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.tabs().map(|t| t.id).collect()
    });
    for tab in tabs {
        run(cx, &o, "tab.close", json!({ "tab": tab.0 }));
    }
    let opened = (ids.iter().enumerate())
        .map(|(i, id)| {
            let out = run(cx, &o, "resource.open", json!({ "id": id, "split": i > 0 }));
            TabId(out.expect("resource.open")["tab"].as_u64().unwrap())
        })
        .collect();
    settle(cx, &o);
    (o, opened)
}

/// The KJV alone in the window, so its header is on one line (#303); its Tab.
fn the_kjv(cx: &mut HeadlessAppContext, name: &str) -> (Open, TabId) {
    let (o, tabs) = bibles(cx, name, &["kjv-strongs"]);
    (o, tabs[0])
}

/// The elements Tab `tab`'s view exposed in the last frame.
fn in_tab(cx: &mut HeadlessAppContext, o: &Open, tab: TabId) -> Vec<ElementSnapshot> {
    let mine = format!("\"tab-view\", {})", tab.0);
    cx.update_window(o.handle, |_, w, cx| {
        w.frame(cx);
        (w.elements().into_iter())
            .filter(|e| e.visible() && format!("{:?}", e.path()).contains(&mine))
            .collect()
    })
    .unwrap()
}

/// The element labelled `label` in Tab `tab`'s view.
fn labelled(cx: &mut HeadlessAppContext, o: &Open, tab: TabId, label: &str) -> ElementSnapshot {
    let found: Vec<_> = (in_tab(cx, o, tab).into_iter())
        .filter(|e| e.label() == Some(label))
        .collect();
    assert_eq!(found.len(), 1, "{label:?} in Tab {tab:?}: {found:?}");
    found.into_iter().next().unwrap()
}

fn logical(b: Bounds<Pixels>) -> Bounds<f32> {
    Bounds::new(
        gpui_kit::point(f32::from(b.origin.x), f32::from(b.origin.y)),
        gpui_kit::size(f32::from(b.size.width), f32::from(b.size.height)),
    )
}

/// The Panel Tab `tab` is in, as the dock laid it out.
fn panel_of(cx: &mut HeadlessAppContext, o: &Open, tab: TabId) -> Bounds<f32> {
    cx.update(|cx| {
        let s = o.shell.read(cx);
        let panel = s.session().workspace.panel_of(tab).expect("its Panel");
        logical(s.panel_motion().drawn(panel).expect("its Panel drawn"))
    })
}

/// The ComboBox triangles painted inside `chooser`: solid paths in its right half.
fn triangles_in(frame: &PaintedFrame, chooser: &Bounds<f32>) -> Vec<PaintedFill> {
    (frame.paths.iter())
        .filter(|p| {
            chooser.contains(&p.bounds.center()) && p.bounds.center().x > chooser.center().x
        })
        .cloned()
        .collect()
}

/// egui's `header` lays the title out right to left after the Resource's controls
/// (`resource_controls`, then the title, `hint_text` cut short): it is the Resource's own
/// title (`manifest.title`, not the Tab's abbreviation), muted and small, right before the
/// parallel resources' ‹, an item gap (`space::XS`) from it.
#[test]
fn the_resource_title_sits_right_before_the_parallel_controls() {
    let mut cx = support::paint::context();
    let (o, kjv) = the_kjv(&mut cx, "tab-header-title");
    let title = cx.update(|cx| {
        let s = o.shell.read(cx).session();
        s.library.get("kjv-strongs").unwrap().manifest.title.clone()
    });
    let abbreviation =
        cx.update(|cx| (o.shell.read(cx).session().workspace.tab(kjv).unwrap().title).clone());
    assert_ne!(
        title, abbreviation,
        "the fixture's title is not its abbreviation"
    );
    let previous = logical(labelled(&mut cx, &o, kjv, &parallel_labels("Bibles")[0]).bounds());
    let field = logical(
        labelled(
            &mut cx,
            &o,
            kjv,
            &format!("Go to a reference in {abbreviation}"),
        )
        .bounds(),
    );
    let muted = hsla(chrome(&mut cx).muted);
    let frame = painted(&mut cx, &o);
    // The glyphs on the header's row between the box and ‹, left to right.
    let row = Bounds::new(
        gpui_kit::point(field.right(), previous.top()),
        gpui_kit::size(previous.left() - field.right(), previous.size.height),
    );
    let mut glyphs: Vec<_> = (frame.glyphs.iter())
        .filter(|g| g.ch.is_some() && row.contains(&g.bounds.center()))
        .collect();
    glyphs.sort_by(|a, b| a.bounds.left().total_cmp(&b.bounds.left()));
    // Spaces (a glyph on macOS, none on Linux) aside.
    let shown: String = glyphs
        .iter()
        .filter_map(|g| g.ch)
        .filter(|c| *c != ' ')
        .collect();
    assert_eq!(
        shown,
        title.replace(' ', ""),
        "the Resource's title between the box and ‹"
    );
    glyphs.retain(|g| g.ch != Some(' '));
    for g in &glyphs {
        assert_eq!(g.color, muted, "muted: {g:?}");
        assert!(
            (g.size - obs_ui_gpui::tokens::text::SMALL).abs() < 0.5,
            "small: {g:?}"
        );
    }
    let right = glyphs.last().unwrap().bounds.right();
    let left = glyphs.first().unwrap().bounds.left();
    // The item gap, and the last glyph's ink ending short of its advance (by more on Linux).
    let gap = previous.left() - right;
    assert!(
        (0.0..=space::XS + 3.0).contains(&gap),
        "the title ends {gap} points before ‹ at {previous:?}"
    );
    assert!(
        left > field.right() + space::XS + 1.0,
        "the title is not right after the box: from {left}, the box {field:?}"
    );
    close(&mut cx, o);
}

/// egui's parallel resources chooser is a ComboBox (`parallel_resources`): 72 points wide
/// (`size::HEADER_CHOOSER`), named a combo box, with egui's `paint_default_icon` at its right:
/// a filled triangle 0.7 × 0.45 of the icon width, in the ink; while its list is open, it is
/// drawn as egui's open widget (the selection fill, the triangle lapis).
#[test]
fn the_parallel_chooser_is_a_combo_box_with_its_triangle() {
    let mut cx = support::paint::context();
    let (o, kjv) = the_kjv(&mut cx, "tab-header-chooser");
    let ch = chrome(&mut cx);
    let choose = parallel_labels("Bibles")[1].clone();
    let chooser = labelled(&mut cx, &o, kjv, &choose);
    assert_eq!(chooser.role(), Some(Role::ComboBox), "{chooser:?}");
    assert_eq!(chooser.expanded(), Some(false), "{chooser:?}");
    let bounds = logical(chooser.bounds());
    assert!(
        (bounds.size.width - size::HEADER_CHOOSER).abs() < 0.5,
        "72 points wide: {bounds:?}"
    );
    let frame = painted(&mut cx, &o);
    let triangles = triangles_in(&frame, &bounds);
    assert_eq!(
        triangles.len(),
        1,
        "one triangle in {bounds:?}: {triangles:?}"
    );
    let triangle = &triangles[0];
    assert!(
        (triangle.bounds.size.width - 0.7 * ICON_WIDTH).abs() < 0.5
            && (triangle.bounds.size.height - 0.45 * ICON_WIDTH).abs() < 0.5,
        "egui's triangle: {triangle:?}"
    );
    assert!(
        bounds.right() - triangle.bounds.right() < space::M + ICON_WIDTH * 0.15 + 1.5,
        "at the chooser's right: {triangle:?} in {bounds:?}"
    );
    assert_eq!(triangle.color, hsla(ch.ink), "ink: {triangle:?}");

    cx.update_window(o.handle, |_, w, cx| {
        let at = bounds.center();
        let at = gpui_kit::point(gpui_kit::px(at.x), gpui_kit::px(at.y));
        w.pointer_move(at, cx);
        w.pointer_down(at, cx);
        w.pointer_up(at, cx);
    })
    .unwrap();
    settle(&mut cx, &o);
    assert_eq!(labelled(&mut cx, &o, kjv, &choose).expanded(), Some(true));
    let frame = painted(&mut cx, &o);
    let triangles = triangles_in(&frame, &bounds);
    assert_eq!(triangles.len(), 1, "{triangles:?}");
    assert_eq!(triangles[0].color, hsla(ch.lapis), "open: lapis");
    let middle = bounds.center();
    let fill = (frame.fills.iter())
        .filter(|f| f.bounds.contains(&middle) && f.order < triangles[0].order)
        .max_by_key(|f| f.order)
        .expect("the chooser's fill");
    assert_eq!(fill.color, hsla(ch.selection), "open: the selection fill");
    close(&mut cx, o);
}

/// egui's `ComboBox::width` is the chooser's least width (`min_size`): its selected text is not
/// cut short to it, so a long abbreviation widens the chooser and shows whole, with no "…".
#[test]
fn the_parallel_chooser_grows_to_a_long_abbreviation() {
    let mut cx = support::paint::context();
    let mut long = obs_engine::testing::bibles::bsb_john_1();
    long.manifest.resource_id = "long-abbreviation".into();
    long.manifest.title = "Long abbreviation (test)".into();
    long.manifest.abbreviation = "BSBLONGERNAME".into();
    let o = launch_with(
        &mut cx,
        "tab-header-chooser-long",
        obs_ui_gpui::tokens::WINDOW_WIDTH,
        &[long],
    );
    let tabs: Vec<TabId> = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.tabs().map(|t| t.id).collect()
    });
    for tab in tabs {
        run(&mut cx, &o, "tab.close", json!({ "tab": tab.0 }));
    }
    let out = run(
        &mut cx,
        &o,
        "resource.open",
        json!({ "id": "long-abbreviation" }),
    );
    let tab = TabId(out.expect("resource.open")["tab"].as_u64().unwrap());
    settle(&mut cx, &o);
    let chooser = logical(labelled(&mut cx, &o, tab, &parallel_labels("Bibles")[1]).bounds());
    assert!(
        chooser.size.width > size::HEADER_CHOOSER + 0.5,
        "wider than 72 points: {chooser:?}"
    );
    let frame = painted(&mut cx, &o);
    let mut glyphs: Vec<_> = (frame.glyphs.iter())
        .filter(|g| g.ch.is_some() && chooser.contains(&g.bounds.center()))
        .collect();
    glyphs.sort_by(|a, b| a.bounds.left().total_cmp(&b.bounds.left()));
    let shown: String = glyphs.iter().filter_map(|g| g.ch).collect();
    assert_eq!(
        shown, "BSBLONGERNAME",
        "the whole abbreviation in {chooser:?}"
    );
    close(&mut cx, o);
}

/// egui's `header` paints the Tab's Link set colour (`theme::link_color`) down the header's
/// left edge, `space::XS` wide on the focused Tab and `space::XXS` on the others, over a header
/// on the field colour when its Tab is focused and the surface colour when not.
#[test]
fn the_link_set_bar_runs_down_each_header_wider_on_the_focused_tab() {
    let mut cx = support::paint::context();
    // The BSB, then the KJV beside it.
    let (o, tabs) = bibles(&mut cx, "tab-header-bar", &["bsb", "kjv-strongs"]);
    let (bsb, kjv) = (tabs[0], tabs[1]);
    let ch = chrome(&mut cx);
    let focused = cx.update(|cx| o.shell.read(cx).session().workspace.focused());
    assert_eq!(focused, Some(kjv));
    let mut places = Vec::new();
    for tab in [kjv, bsb] {
        let title =
            cx.update(|cx| (o.shell.read(cx).session().workspace.tab(tab).unwrap().title).clone());
        let more = logical(labelled(&mut cx, &o, tab, &format!("More for {title}")).bounds());
        places.push((tab, more, panel_of(&mut cx, &o, tab)));
    }
    let frame = painted(&mut cx, &o);
    for (tab, more, panel) in places {
        let (link, is_focused) = cx.update(|cx| {
            let ws = &o.shell.read(cx).session().workspace;
            (ws.tab(tab).unwrap().link, ws.focused() == Some(tab))
        });
        let colour = cx.update(|cx| {
            hsla(obs_ui_gpui::components::link_colour(
                link,
                &obs_ui_gpui::theme::look(cx),
            ))
        });
        let width = if is_focused { space::XS } else { space::XXS };
        let header_middle = gpui_kit::point(panel.left() + width / 2.0, more.center().y);
        let bar = (frame.fills.iter())
            .filter(|f| f.bounds.contains(&header_middle))
            .max_by_key(|f| f.order)
            .unwrap_or_else(|| panic!("{tab:?}: nothing at {header_middle:?}"));
        assert_eq!(bar.color, colour, "{tab:?}: the Link set's colour {bar:?}");
        assert!(
            (bar.bounds.left() - panel.left()).abs() < 0.5
                && (bar.bounds.size.width - width).abs() < 0.5,
            "{tab:?}: {width} points wide at the Panel's left {:?}: {bar:?}",
            panel
        );
        assert!(
            bar.bounds.top() <= more.top() && bar.bounds.bottom() >= more.bottom(),
            "{tab:?}: down the header {bar:?} (⋯ at {more:?})"
        );
        // Between the bar and the link chip: the header's own fill.
        let inside = gpui_kit::point(panel.left() + space::M, more.center().y);
        let fill = (frame.fills.iter())
            .filter(|f| f.bounds.contains(&inside))
            .max_by_key(|f| f.order)
            .expect("the header's fill");
        let expected = if is_focused { ch.field } else { ch.surface };
        assert_eq!(fill.color, hsla(expected), "{tab:?}: the header's fill");
    }
    close(&mut cx, o);
}

/// A window whose one Panel's header is narrow as egui measures it, though wider than
/// `size::HEADER_NARROW`: egui's `narrow` is the room inside `inset::BAR` (`space::M` each
/// side) under `size::HEADER_NARROW`. The dock's margins (7 points each side) aside, the header
/// is `size::HEADER_NARROW + space::M` wide.
const HEADER_INSET_WIDE: f32 = size::HEADER_NARROW + space::M + 2.0 * 7.0;

/// The KJV alone in a window [`HEADER_INSET_WIDE`] wide: its header is narrow inside egui's
/// `inset::BAR` though wider than `size::HEADER_NARROW`.
fn assert_narrow_inside_the_inset(panel: &Bounds<f32>) {
    assert!(
        panel.size.width >= size::HEADER_NARROW
            && panel.size.width - 2.0 * space::M < size::HEADER_NARROW,
        "the header is wider than HEADER_NARROW, narrower inside its inset: {panel:?}"
    );
}

/// egui shows the title only with room for more than a few letters (`size::HEADER_TITLE_MIN`)
/// and not in a narrow header (`size::HEADER_NARROW`, measured inside `inset::BAR`): two
/// Bibles side by side leave the KJV's title too little room, three make its header narrow, and
/// so does a window [`HEADER_INSET_WIDE`] wide; none draws the title or a lone "…" (as egui's,
/// from the frame after the room was measured), and beside another Panel the room the KJV's
/// header has between its box and ‹ is left empty.
#[test]
fn the_title_gives_way_without_room_for_it() {
    let mut cx = support::paint::context();
    let wide = obs_ui_gpui::tokens::WINDOW_WIDTH;
    for (name, width, ids) in [
        ("tab-header-title-room", wide, &["bsb", "kjv-strongs"][..]),
        (
            "tab-header-title-narrow",
            wide,
            &["bsb", "tagnt-grace", "kjv-strongs"][..],
        ),
        (
            "tab-header-title-inset",
            HEADER_INSET_WIDE,
            &["kjv-strongs"][..],
        ),
    ] {
        let (o, tabs) = bibles_in(&mut cx, name, width, ids);
        let kjv = *tabs.last().unwrap();
        let title = cx.update(|cx| {
            let s = o.shell.read(cx).session();
            s.library.get("kjv-strongs").unwrap().manifest.title.clone()
        });
        let panel = panel_of(&mut cx, &o, kjv);
        if ids.len() == 1 {
            assert_narrow_inside_the_inset(&panel);
        } else {
            assert_eq!(
                panel.size.width < size::HEADER_NARROW,
                ids.len() == 3,
                "{name}: a narrow header with three Panels only: {panel:?}"
            );
        }
        let page_top = cx.update(|cx| {
            let pane = o.shell.read(cx).pane(kjv).expect("the KJV's pane").read(cx);
            f32::from(pane.bounds().top())
        });
        let frame = painted(&mut cx, &o);
        let header = Bounds::new(
            panel.origin,
            gpui_kit::size(panel.size.width, page_top - panel.top()),
        );
        let mut glyphs: Vec<_> = (frame.glyphs.iter())
            .filter(|g| g.ch.is_some() && header.contains(&g.bounds.center()))
            .collect();
        glyphs.sort_by(|a, b| {
            (a.bounds.center().y.round(), a.bounds.left())
                .partial_cmp(&(b.bounds.center().y.round(), b.bounds.left()))
                .unwrap()
        });
        let shown: String = glyphs.iter().filter_map(|g| g.ch).collect();
        // "KJV (test)": its abbreviation is the chooser's too.
        let own = title.trim_start_matches("KJV").trim();
        assert!(
            !shown.contains(own) && !shown.contains('…'),
            "{name}: the header {:?} wide shows {shown:?}",
            panel.size.width
        );
        if ids.len() == 2 {
            // Room for a few letters between the box and ‹, left empty: not the abbreviation
            // or the title squeezed in (as before #475), the title given way.
            let field = logical(labelled(&mut cx, &o, kjv, "Go to a reference in KJV").bounds());
            let field_right = field.right() + space::M + obs_ui_gpui::tokens::stroke::HAIR;
            let previous =
                logical(labelled(&mut cx, &o, kjv, &parallel_labels("Bibles")[0]).bounds());
            let room = previous.left() - field_right - 2.0 * space::XS;
            assert!(
                (previous.center().y - field.center().y).abs() < 1.0
                    && room > space::L
                    && room < size::HEADER_TITLE_MIN,
                "{name}: under {} points of room between the box {field:?} and ‹ {previous:?}",
                size::HEADER_TITLE_MIN
            );
            let between = Bounds::new(
                gpui_kit::point(field_right, previous.top()),
                gpui_kit::size(previous.left() - field_right, previous.size.height),
            );
            let drawn: String = (frame.glyphs.iter())
                .filter(|g| between.contains(&g.bounds.center()))
                .filter_map(|g| g.ch)
                .collect();
            assert!(
                drawn.is_empty(),
                "{name}: nothing between the box and ‹: {drawn:?}"
            );
        }
        close(&mut cx, o);
    }
}

/// egui's header box (a reference, a Key, a filter) is `size::HEADER_BOX` wide, and
/// `size::HEADER_BOX_NARROW` in a narrow header (`size::HEADER_NARROW`, measured inside
/// `inset::BAR`), in a header with room for it (the KJV's controls on a second line).
#[test]
fn the_header_box_is_egui_s_width_and_narrower_in_a_narrow_header() {
    let mut cx = support::paint::context();
    let wide = obs_ui_gpui::tokens::WINDOW_WIDTH;
    for (name, window, ids, width) in [
        (
            "tab-header-box",
            wide,
            &["kjv-strongs"][..],
            size::HEADER_BOX,
        ),
        (
            "tab-header-box-narrow",
            420.0,
            &["kjv-strongs"][..],
            size::HEADER_BOX_NARROW,
        ),
        (
            "tab-header-box-inset",
            HEADER_INSET_WIDE,
            &["kjv-strongs"][..],
            size::HEADER_BOX_NARROW,
        ),
    ] {
        let (o, tabs) = bibles_in(&mut cx, name, window, ids);
        let kjv = *tabs.last().unwrap();
        if window == HEADER_INSET_WIDE {
            assert_narrow_inside_the_inset(&panel_of(&mut cx, &o, kjv));
        }
        let abbreviation =
            cx.update(|cx| (o.shell.read(cx).session().workspace.tab(kjv).unwrap().title).clone());
        let field = logical(
            labelled(
                &mut cx,
                &o,
                kjv,
                &format!("Go to a reference in {abbreviation}"),
            )
            .bounds(),
        );
        // The text inside the box's frame: its padding and hairline edge on each side.
        let frame_width = field.size.width + 2.0 * (space::M + obs_ui_gpui::tokens::stroke::HAIR);
        assert!(
            (frame_width - width).abs() < 0.5,
            "{name}: the box {field:?} in a {width}-point frame"
        );
        close(&mut cx, o);
    }
}

/// The KJV's header box's frame (the text inside it, its padding and hairline edge on each
/// side), its ‹, Filters and ⋯, alone in a window `width` points wide.
fn kjv_header_in(cx: &mut HeadlessAppContext, name: &str, width: f32) -> (Open, [Bounds<f32>; 4]) {
    let (o, tabs) = bibles_in(cx, name, width, &["kjv-strongs"]);
    let kjv = tabs[0];
    let field = logical(labelled(cx, &o, kjv, "Go to a reference in KJV").bounds());
    let edge = space::M + obs_ui_gpui::tokens::stroke::HAIR;
    let field = Bounds::new(
        gpui_kit::point(field.left() - edge, field.top()),
        gpui_kit::size(field.size.width + 2.0 * edge, field.size.height),
    );
    let previous = logical(labelled(cx, &o, kjv, &parallel_labels("Bibles")[0]).bounds());
    let filters = logical(labelled(cx, &o, kjv, obs_ui_gpui::filters::FILTERS_IN_TAB).bounds());
    let more = logical(labelled(cx, &o, kjv, "More for KJV").bounds());
    (o, [field, previous, filters, more])
}

/// egui's `header` (#303): from the widths of the last frame, a Resource's controls go to a
/// second line, alone and at the right, when they would leave the box less than
/// `size::HEADER_BOX_NARROW`; Aa, ★ and ⋯ stay on the first line. On one line, the box is as
/// wide as the room the controls leave (`room.min(box)`, at least `size::FIELD_NUMBER`), so
/// the title, given none, is not drawn; ⋯ stays at the header's right edge.
#[test]
fn the_resource_controls_go_to_a_second_line_as_egui_s() {
    let mut cx = support::paint::context();
    // Two lines: the box keeps its whole width.
    let (o, [field, previous, filters, more]) =
        kjv_header_in(&mut cx, "tab-header-second-line", 480.0);
    assert!(
        previous.top() >= field.bottom(),
        "‹ {previous:?} on the line under the box {field:?}"
    );
    assert!(
        (more.center().y - field.center().y).abs() < 1.0,
        "⋯ {more:?} on the box's line {field:?}"
    );
    assert!(
        (filters.right() - more.right()).abs() < 0.5,
        "the second line at the right: Filters {filters:?}, ⋯ {more:?}"
    );
    assert!(
        (field.size.width - size::HEADER_BOX).abs() < 0.5,
        "the whole box: {field:?}"
    );
    close(&mut cx, o);
    // One line: the box gives way to the controls after it.
    let (o, [field, previous, _, more]) = kjv_header_in(&mut cx, "tab-header-one-line", 560.0);
    assert!(
        (previous.center().y - field.center().y).abs() < 1.0
            && (more.center().y - field.center().y).abs() < 1.0,
        "one line: the box {field:?}, ‹ {previous:?}, ⋯ {more:?}"
    );
    assert!(
        field.size.width < size::HEADER_BOX - 0.5
            && field.size.width > size::HEADER_BOX_NARROW - 0.5,
        "the box narrowed to the room left: {field:?}"
    );
    assert!(
        (previous.left() - (field.right() + 2.0 * space::XS)).abs() < 0.5,
        "‹ {previous:?} two item gaps after the box {field:?}: no room for the title"
    );
    close(&mut cx, o);
    // No room even for the box: egui's least box (`size::FIELD_NUMBER`), and ⋯ still at the
    // header's right edge, inside `inset::BAR`.
    let (o, [field, _, _, more]) = kjv_header_in(&mut cx, "tab-header-no-room", 250.0);
    let panel = cx.update(|cx| {
        let tab = o.shell.read(cx).session().workspace.focused().unwrap();
        let s = o.shell.read(cx);
        let panel = s.session().workspace.panel_of(tab).unwrap();
        logical(s.panel_motion().drawn(panel).unwrap())
    });
    assert!(
        (field.size.width - size::FIELD_NUMBER).abs() < 0.5,
        "the least box: {field:?}"
    );
    assert!(
        (more.right() - (panel.right() - space::M)).abs() < 0.5
            && (more.center().y - field.center().y).abs() < 1.0,
        "⋯ {more:?} at the right of the box's line in {panel:?}"
    );
    close(&mut cx, o);
}

/// egui's ← → (`history_buttons`) are frameless buttons (`frame(false)`: egui 0.37's
/// `Frame::new()`, no fill, no edge, no padding, hovered or not) `size::CONTROL_COMPACT` wide:
/// over the focused Tab's header, on the field colour, they paint nothing of their own but
/// their icon, and the keyboard's focus ring still goes round them.
#[test]
fn the_history_buttons_are_egui_s_frameless_buttons() {
    let mut cx = support::paint::context();
    let (o, kjv) = the_kjv(&mut cx, "tab-header-history");
    // Somewhere to go back to: ← enabled, as drawn at full strength.
    for at in ["Gen 1:2", "Gen 1:3"] {
        run(&mut cx, &o, "tab.go", json!({ "tab": kjv.0, "text": at }));
    }
    let can_back = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.tab(kjv).unwrap().history.can_go_back()
    });
    assert!(can_back, "the KJV has somewhere to go back to");
    let ch = chrome(&mut cx);
    let title =
        cx.update(|cx| (o.shell.read(cx).session().workspace.tab(kjv).unwrap().title).clone());
    let back_label = format!("Back in {title}");
    let back = logical(labelled(&mut cx, &o, kjv, &back_label).bounds());
    assert!(
        (back.size.width - size::CONTROL_COMPACT).abs() < 0.5,
        "← {} points wide: {back:?}",
        size::CONTROL_COMPACT
    );
    let forward = logical(labelled(&mut cx, &o, kjv, &format!("Forward in {title}")).bounds());
    assert!(
        (forward.size.width - size::CONTROL_COMPACT).abs() < 0.5,
        "→ {} points wide: {forward:?}",
        size::CONTROL_COMPACT
    );
    // The top fill under ←, resting and hovered: the header's own field colour.
    let top_fill = |frame: &PaintedFrame| {
        (frame.fills.iter())
            .filter(|f| f.bounds.contains(&back.center()))
            .max_by_key(|f| f.order)
            .cloned()
            .expect("the header's fill")
    };
    let resting = top_fill(&painted(&mut cx, &o));
    assert_eq!(
        resting.color,
        hsla(ch.field),
        "← paints no fill: {resting:?}"
    );
    let at = gpui_kit::point(gpui_kit::px(back.center().x), gpui_kit::px(back.center().y));
    cx.update_window(o.handle, |_, w, cx| w.pointer_move(at, cx))
        .unwrap();
    settle(&mut cx, &o);
    let hovered = top_fill(&painted(&mut cx, &o));
    assert_eq!(
        hovered.color,
        hsla(ch.field),
        "← paints no fill hovered: {hovered:?}"
    );
    // No edge round ← until it has the keyboard, then the lapis focus ring.
    let edges_round = |cx: &mut HeadlessAppContext| {
        cx.update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            let scale = w.scale_factor();
            (w.painted_quads().into_iter())
                .filter(|q| {
                    let b = Bounds::new(
                        gpui_kit::point(q.bounds.origin.x.0 / scale, q.bounds.origin.y.0 / scale),
                        gpui_kit::size(
                            q.bounds.size.width.0 / scale,
                            q.bounds.size.height.0 / scale,
                        ),
                    );
                    let width = q.border_widths.top.0.max(q.border_widths.left.0);
                    (b.size.width - back.size.width).abs() < 0.5
                        && b.contains(&back.center())
                        && width > 0.0
                        && q.border_color.a > 0.0
                })
                .map(|q| q.border_color)
                .collect::<Vec<Hsla>>()
        })
        .unwrap()
    };
    let unfocused = edges_round(&mut cx);
    assert!(unfocused.is_empty(), "← has no edge: {unfocused:?}");
    let mut seen = Vec::new();
    for _ in 0..100 {
        let focused = cx
            .update_window(o.handle, |_, w, cx| {
                w.frame(cx);
                (w.elements().into_iter())
                    .filter(|e| e.focused() == Some(true))
                    .max_by_key(|e| e.path().len())
                    .and_then(|e| e.label().map(str::to_string))
            })
            .unwrap();
        if focused.as_deref() == Some(back_label.as_str()) {
            break;
        }
        seen.push(focused);
        cx.update_window(o.handle, |_, w, cx| w.press("tab", cx))
            .unwrap();
        settle(&mut cx, &o);
    }
    let ring = edges_round(&mut cx);
    assert!(
        !ring.is_empty() && ring.iter().all(|c| *c == hsla(ch.lapis)),
        "the lapis focus ring round ← (after {seen:?}): {ring:?}"
    );
    close(&mut cx, o);
}

/// egui's `header` draws ← → only before a Key box (`history_buttons`, after a Reference,
/// Lexicon, Headword, Word, Name or Topic box) and no box at all for a Tab with no Key
/// (`header_box`, `HeaderBox::Keyless`, #489): a Filter Tab (the Library) has its box alone;
/// a Keyless one (Home, Search, About) neither; a Bible both.
#[test]
fn history_and_the_box_show_only_for_a_tab_with_a_key() {
    let mut cx = support::paint::context();
    let (o, kjv) = the_kjv(&mut cx, "tab-header-keyless");
    let title_of = |cx: &mut HeadlessAppContext, tab: TabId| {
        cx.update(|cx| (o.shell.read(cx).session().workspace.tab(tab).unwrap().title).clone())
    };
    let labels = |cx: &mut HeadlessAppContext, tab: TabId| -> Vec<String> {
        (in_tab(cx, &o, tab).into_iter())
            .filter_map(|e| e.label().map(str::to_string))
            .collect()
    };
    let kjv_title = title_of(&mut cx, kjv);
    let kjv_labels = labels(&mut cx, kjv);
    for label in [
        format!("Back in {kjv_title}"),
        format!("Forward in {kjv_title}"),
        obs_ui_gpui::workspace::box_label(obs_engine::HeaderBox::Reference, &kjv_title),
    ] {
        assert!(kjv_labels.contains(&label), "{label:?} in {kjv_labels:?}");
    }
    for (command, kind, has_box) in [
        ("library.open", obs_engine::TabKind::Library, true),
        ("home.open", obs_engine::TabKind::Home, false),
        (
            "tool.search",
            obs_engine::TabKind::Tool(obs_engine::Tool::Search),
            false,
        ),
        (
            "resource.about",
            obs_engine::TabKind::About("kjv-strongs".into()),
            false,
        ),
    ] {
        let params = match kind {
            obs_engine::TabKind::About(_) => json!({ "id": "kjv-strongs" }),
            _ => json!({}),
        };
        let out = run(&mut cx, &o, command, params);
        assert!(out.is_some(), "{command} ran");
        let tab = cx.update(|cx| {
            let ws = &o.shell.read(cx).session().workspace;
            (ws.tabs().find(|t| t.kind == kind).map(|t| t.id))
                .unwrap_or_else(|| panic!("{command} opened {kind:?}"))
        });
        let title = title_of(&mut cx, tab);
        let seen = labels(&mut cx, tab);
        assert!(
            seen.iter().any(|l| l == &format!("More for {title}")),
            "{title}'s header is drawn: {seen:?}"
        );
        for history in [format!("Back in {title}"), format!("Forward in {title}")] {
            assert!(!seen.contains(&history), "no {history:?}: {seen:?}");
        }
        let filter = format!("Filter {title}");
        assert_eq!(
            seen.contains(&filter),
            has_box,
            "{title}: {filter:?} {has_box}: {seen:?}"
        );
    }
    close(&mut cx, o);
}
