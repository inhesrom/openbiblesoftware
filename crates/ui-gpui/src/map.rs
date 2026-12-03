//! The map the Atlas (#150) and the Factbook's Map section draw (the egui app's
//! `shell/atlas_tab.rs` `map_canvas`): the built-in base map ([`obs_engine::base_map`]) — land
//! and lakes as triangle meshes, coasts, shores and rivers as lines — painted with GPUI paths
//! from its vertex data, so it needs no tiles and no network; then the places as markers whose
//! look says how confident their location is (filled: high, half-filled: medium, hollow: low),
//! each labelled where its label covers no other.
//!
//! The map is laid out in its canvas's prepaint, with its own bounds (no frame behind a
//! resize): fitted to its places when asked, its markers placed and its labels found a spot.
//! What it drew is kept ([`MapState::drawn`]) for the pointer: the marker under it is hovered
//! (its tooltip) or clicked (its Factbook). Only what the view shows is painted: triangles and
//! line segments wholly off the map are left out. Drawing asks for no frame: a frame comes
//! when the pointer moves the map or the window is drawn for another reason.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, DispatchPhase, FocusHandle, Font, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Path, PinchEvent, Pixels, Point, Role,
    ScrollDelta, ScrollEvent, SharedString, TextAlign, TextRun, Window, canvas, div, point, px,
};
use obs_engine::atlas::{self, MapPlace};
use obs_engine::base_map::{self, MapLine, MapMesh};
use obs_engine::{Confidence, GeoBounds, MapView};
use obs_scripture::{Passage, RefStyle, Standard, Verse, format_passage};

use crate::reading::CLICK_SLOP;
use crate::theme::Look;
use crate::tokens::{MAP_DARK, MAP_LIGHT, MapColors, alpha, chart, radius, rgba, space, stroke};

/// How sure each map's fitting is: the box it opens on (degrees of latitude) at the least.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// Every location of each place, not only its most confident one.
    pub all_points: bool,
    /// The box's least height, in degrees of latitude.
    pub min_span: f64,
}

/// Smallest box the Atlas opens on, in degrees of latitude: one place is not shown at full
/// zoom.
pub const MIN_SPAN: f64 = 3.0;
/// Smallest box of the Factbook's map: enough land around a place to see where it is.
pub const MINI_MAP_SPAN: f64 = 7.0;
/// Smallest box of the Factbook's map of a place with several possible locations: fitted to
/// them, so they spread apart rather than sit on one spot of a regional map (#304).
pub const LOCATIONS_SPAN: f64 = 0.25;

/// What a map shows and how it may be used (the egui `MapScene`).
#[derive(Debug, Clone, Default)]
pub struct MapScene {
    pub places: Vec<MapPlace>,
    /// The place picked (ringed, with all its locations).
    pub selected: Option<String>,
    /// The Verse the Tab is at: the places it names are drawn larger.
    pub current: Option<Verse>,
    /// Every location of each place (the Factbook's map), not only its most confident one.
    pub all_points: bool,
    /// Drag pans, the wheel or a pinch zooms, double-click zooms in.
    pub interactive: bool,
    /// What a screen reader hears.
    pub description: String,
    /// The places the view is fitted to, and how.
    pub fit_to: Vec<MapPlace>,
    pub fit: Option<Fit>,
}

impl MapScene {
    fn emphasized(&self, p: &MapPlace) -> bool {
        self.current.is_some_and(|v| p.verses.contains(&v))
    }
}

/// One marker drawn: a place at one of its locations, where (window coordinates).
#[derive(Debug, Clone)]
pub struct DrawnMarker {
    /// The place's index in the scene's places.
    pub place: usize,
    /// Which of its points.
    pub point: usize,
    pub at: Point<Pixels>,
    /// Drawn larger and labelled first (the current Verse names it, or it is picked).
    pub strong: bool,
    pub picked: bool,
}

/// What a map drew in its last frame: for the pointer, and for tests.
#[derive(Debug, Clone, Default)]
pub struct MapDrawn {
    /// The map's place in the window.
    pub bounds: Option<Bounds<Pixels>>,
    /// The markers, in paint order (the last on top).
    pub markers: Vec<DrawnMarker>,
    /// Each label drawn, and where.
    pub labels: Vec<(String, Bounds<Pixels>)>,
    /// The places, as drawn.
    pub places: Vec<MapPlace>,
}

impl MapDrawn {
    /// Where label `text` is drawn, leftmost first.
    pub fn labels_named(&self, text: &str) -> Vec<Bounds<Pixels>> {
        let mut found: Vec<Bounds<Pixels>> = (self.labels.iter())
            .filter(|(t, _)| t == text)
            .map(|(_, b)| *b)
            .collect();
        found.sort_by(|a, b| {
            a.left()
                .partial_cmp(&b.left())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        found
    }

    /// The marker nearest `p` within reach; of markers at one spot, the one drawn on top.
    fn near(&self, p: Point<Pixels>, look: &Look) -> Option<&DrawnMarker> {
        let reach = look.pt(chart::HIT);
        self.markers
            .iter()
            .rev()
            .map(|m| (m, distance(m.at, p)))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(m, _)| m)
    }
}

/// A map's state between frames: where it looks, what it drew, the pointer on it.
#[derive(Debug, Default)]
pub struct MapState {
    /// Where the map looks (none before its first frame).
    pub view: Option<MapView>,
    /// Fit the view again in the next frame (a new Passage, Fit pressed).
    pub refit: bool,
    /// The map's size when it was fitted; until the user moves the map, a new size fits it
    /// again.
    pub fitted_size: Option<(f32, f32)>,
    /// The user panned or zoomed since the map was fitted.
    pub moved: bool,
    /// What the last frame drew.
    pub drawn: MapDrawn,
    /// The marker the pointer is on (its index in `drawn.markers`) and where the pointer is.
    hover: Option<(usize, Point<Pixels>)>,
    /// The left button held down after a press on the map.
    press: Option<Press>,
}

/// A press on the map while the button is held (the egui `click_and_drag` response).
#[derive(Debug, Clone, Copy)]
struct Press {
    /// Where the button went down.
    from: Point<Pixels>,
    /// Where the pointer was at the last move.
    last: Point<Pixels>,
    /// It went past [`CLICK_SLOP`]: a drag (the map pans), so its release clicks no marker.
    dragged: bool,
}

impl MapState {
    /// The pointer moved to `at` with the press held (`off`: off the map). Past [`CLICK_SLOP`]
    /// from the press, or off the map where no click can come, it is a drag (egui decides a
    /// `click_and_drag` drag so), and an interactive map pans by the move since the last one
    /// (egui's `drag_delta`): never by the movement before it was a drag. True when it panned.
    fn drag(&mut self, at: Point<Pixels>, off: bool, interactive: bool) -> bool {
        let Some(press) = self.press.as_mut() else {
            return false;
        };
        let (dx, dy) = (
            (at.x - press.last.x).as_f32(),
            (at.y - press.last.y).as_f32(),
        );
        press.last = at;
        if !press.dragged {
            let (fx, fy) = (
                (at.x - press.from.x).as_f32(),
                (at.y - press.from.y).as_f32(),
            );
            if fx.hypot(fy) <= CLICK_SLOP && !off {
                return false;
            }
            press.dragged = true;
            self.hover = None;
        }
        if !interactive || (dx == 0.0 && dy == 0.0) {
            return false;
        }
        if let Some(v) = self.view.as_mut() {
            v.pan(f64::from(dx), f64::from(dy), base_map::builtin().bounds);
        }
        self.moved = true;
        true
    }
}

impl MapState {
    /// Zoom by `factor` about the map's middle (the Atlas's Zoom buttons).
    pub fn zoom_middle(&mut self, factor: f64) {
        let Some(b) = self.drawn.bounds else {
            return;
        };
        let size = size_of(b);
        if let Some(v) = self.view.as_mut() {
            v.zoom_about(
                factor,
                size.0 / 2.0,
                size.1 / 2.0,
                size,
                base_map::builtin().bounds,
            );
            self.moved = true;
        }
    }
}

/// A shared map state.
pub type SharedMap = Rc<RefCell<MapState>>;

/// The map's colours in the current Look.
fn colors(look: &Look) -> MapColors {
    if look.chrome.dark {
        MAP_DARK
    } else {
        MAP_LIGHT
    }
}

fn distance(a: Point<Pixels>, b: Point<Pixels>) -> f32 {
    (a.x.as_f32() - b.x.as_f32()).hypot(a.y.as_f32() - b.y.as_f32())
}

fn size_of(b: Bounds<Pixels>) -> (f64, f64) {
    (
        f64::from(b.size.width.as_f32()),
        f64::from(b.size.height.as_f32()),
    )
}

/// The view that shows `places` in a `size` map, at least `min_span` degrees of latitude tall
/// (the egui `fit`).
pub fn fit(places: &[MapPlace], size: (f64, f64), fit: Fit, pad: f64) -> MapView {
    let points = places.iter().flat_map(|p| {
        let n = if fit.all_points { p.points.len() } else { 1 };
        p.points.iter().take(n).map(|b| (b.lon(), b.lat()))
    });
    let bounds = GeoBounds::around(points)
        .map(|b| b.at_least(fit.min_span))
        .unwrap_or_else(default_bounds);
    MapView::fit(bounds, size, pad)
}

/// The Bible lands around Jerusalem: where a map with nothing on it opens.
fn default_bounds() -> GeoBounds {
    GeoBounds {
        west: 28.0,
        south: 27.0,
        east: 46.0,
        north: 38.0,
    }
}

/// `Acts 13:1, 4` style list of the Verses that name a place.
pub fn verse_list(verses: &[Verse]) -> String {
    let list: obs_scripture::PassageList = verses.iter().map(|v| Passage::verse(*v)).collect();
    let merged = list.merged(&Standard);
    merged
        .passages()
        .iter()
        .map(|p| format_passage(*p, &Standard, RefStyle::Short))
        .collect::<Vec<_>>()
        .join("; ")
}

/// What hovering a marker says.
fn marker_tip(place: &MapPlace, point: usize) -> String {
    let p = &place.points[point];
    let refs = verse_list(&place.verses);
    let mut text = format!("{}\n{} · {}", place.name, p.location, p.confidence.label());
    if place.points.len() > 1 {
        text.push_str(&format!(
            " ({} of {} possible locations)",
            point + 1,
            place.points.len()
        ));
    }
    if !refs.is_empty() {
        text.push_str(&format!("\n{refs}"));
    }
    text.push_str("\nClick for its Factbook");
    text
}

/// How far a marker reaches from its centre: its radius and outline, and a picked one's ring.
fn marker_reach(strong: bool, picked: bool, look: &Look) -> f32 {
    let r = if strong {
        chart::MARKER_STRONG
    } else {
        chart::MARKER
    };
    look.pt(if picked {
        r + chart::RING_GAP + stroke::THICK
    } else {
        r + stroke::MEDIUM
    })
}

/// A label shaped in the Interface font at `text::SMALL`, in the chrome's ink.
fn shape(text_: &str, look: &Look, window: &Window) -> gpui_kit::ShapedLine {
    let font = Font {
        weight: look.interface_weight,
        ..gpui_kit::font(SharedString::from(look.interface_family.clone()))
    };
    let run = TextRun {
        len: text_.len(),
        font,
        color: rgba(look.chrome.ink).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(
        SharedString::from(text_.to_string()),
        px(look.pt(crate::tokens::text::SMALL)),
        &[run],
        None,
    )
}

/// One label to paint.
struct Label {
    at: Bounds<Pixels>,
    line: gpui_kit::ShapedLine,
}

/// The map laid out for a frame: what its paint draws.
struct Layout {
    view: MapView,
    labels: Vec<Label>,
}

/// Lay the map out in `bounds`: fit the view when asked, place the markers, find each label a
/// spot (the egui `map_canvas`'s markers and labels).
fn layout(
    state: &mut MapState,
    scene: &MapScene,
    bounds: Bounds<Pixels>,
    look: &Look,
    window: &Window,
) -> Layout {
    let size = size_of(bounds);
    let size_f = (size.0 as f32, size.1 as f32);
    let resized = state.fitted_size != Some(size_f);
    if let Some(f) = scene.fit
        && (state.refit || state.view.is_none() || (resized && !state.moved))
    {
        let pad = chart::MAP_FIT_PAD * f64::from(look.zoom);
        state.view = Some(fit(&scene.fit_to, size, f, pad));
        state.fitted_size = Some(size_f);
        state.moved = false;
        state.refit = false;
    }
    let view = state.view.unwrap_or_else(|| {
        let f = Fit {
            all_points: false,
            min_span: MIN_SPAN,
        };
        fit(&[], size, f, chart::MAP_FIT_PAD)
    });
    state.view = Some(view);
    let origin = bounds.origin;
    let to_screen = |lon: f64, lat: f64| -> Point<Pixels> {
        let (x, y) = view.to_screen(lon, lat, size);
        // Screen points fit in f32.
        #[allow(clippy::cast_possible_truncation)]
        let p = point(origin.x + px(x as f32), origin.y + px(y as f32));
        p
    };
    // Markers: the strong ones last, so they are drawn on top and labelled first.
    let selected = scene.selected.as_deref();
    let firsts: Vec<&str> = atlas::first_at_each_point(&scene.places)
        .into_iter()
        .map(|p| p.entity.as_str())
        .collect();
    let mut markers: Vec<(DrawnMarker, String)> = Vec::new();
    for (pi, place) in scene.places.iter().enumerate() {
        let picked = Some(place.entity.as_str()) == selected;
        if !scene.all_points && !firsts.contains(&place.entity.as_str()) && !picked {
            continue;
        }
        let every = scene.all_points || picked;
        for (i, p) in place.points.iter().enumerate() {
            if i > 0 && !every {
                break;
            }
            let label = if scene.all_points && place.points.len() > 1 || (picked && i > 0) {
                p.location.clone()
            } else {
                place.name.clone()
            };
            markers.push((
                DrawnMarker {
                    place: pi,
                    point: i,
                    at: to_screen(p.lon(), p.lat()),
                    strong: picked || scene.emphasized(place),
                    picked,
                },
                label,
            ));
        }
    }
    // The picked place last of all: on top of any place at the same spot.
    markers.sort_by_key(|(m, _)| (m.picked, m.strong, m.point == 0));
    // Labels: strongest first, each only where it covers no label already placed and, where
    // it can, no other place's marker (#301, #304); a label that fits nowhere is left out
    // (hovering names it).
    let reach = |m: &DrawnMarker| marker_reach(m.strong, m.picked, look);
    let inside = |r: &Bounds<Pixels>| {
        r.left() >= bounds.left()
            && r.right() <= bounds.right()
            && r.top() >= bounds.top()
            && r.bottom() <= bounds.bottom()
    };
    let mut placed: Vec<Bounds<Pixels>> = Vec::new();
    let mut labels: Vec<Label> = Vec::new();
    let mut drawn_labels = Vec::new();
    for (i, (m, text_)) in markers.iter().enumerate().rev() {
        if !bounds.contains(&m.at) {
            continue;
        }
        let line = shape(text_, look, window);
        let (w, h) = (
            line.width.as_f32(),
            look.pt(crate::tokens::text::SMALL) * 1.25,
        );
        // Right of the marker, else left, above or below, else at a corner, else a line
        // above or below its right or left (in a cluster of markers, #304): inside the map,
        // clear of others, each clear of its own marker's reach (#301).
        let gap = reach(m) + look.pt(space::XS);
        let corner = gap * std::f32::consts::FRAC_1_SQRT_2;
        let row = h + look.pt(space::XXS);
        let candidates = [
            (gap, -h / 2.0),
            (-gap - w, -h / 2.0),
            (-w / 2.0, -gap - h),
            (-w / 2.0, gap),
            (corner, -corner - h),
            (corner, corner),
            (-corner - w, -corner - h),
            (-corner - w, corner),
            (gap, -h / 2.0 + row),
            (gap, -h / 2.0 - row),
            (-gap - w, -h / 2.0 + row),
            (-gap - w, -h / 2.0 - row),
        ];
        let spots = candidates.map(|(dx, dy)| Bounds {
            origin: point(m.at.x + px(dx), m.at.y + px(dy)),
            size: gpui_kit::size(px(w), px(h)),
        });
        let one = px(look.pt(space::PX));
        let free =
            |r: &Bounds<Pixels>| inside(r) && !placed.iter().any(|p| p.dilate(one).intersects(r));
        // Clear of the other markers too where there is such a spot.
        let off_markers = |r: &Bounds<Pixels>| {
            let halo = r.dilate(px(look.pt(space::XXS)));
            (markers.iter().enumerate()).all(|(j, (o, _))| {
                j == i || distance_to_rect(&halo, o.at) >= reach(o) + look.pt(space::PX)
            })
        };
        let Some(at) = (spots.iter().find(|r| free(r) && off_markers(r)))
            .or_else(|| spots.iter().find(|r| free(r)))
            .copied()
        else {
            continue;
        };
        placed.push(at);
        drawn_labels.push((text_.clone(), at));
        labels.push(Label { at, line });
    }
    state.drawn = MapDrawn {
        bounds: Some(bounds),
        markers: markers.into_iter().map(|(m, _)| m).collect(),
        labels: drawn_labels,
        places: scene.places.clone(),
    };
    Layout { view, labels }
}

/// How far `p` is from rectangle `r` (0 inside it).
fn distance_to_rect(r: &Bounds<Pixels>, p: Point<Pixels>) -> f32 {
    let (x, y) = (p.x.as_f32(), p.y.as_f32());
    let dx = (r.left().as_f32() - x).max(x - r.right().as_f32()).max(0.0);
    let dy = (r.top().as_f32() - y).max(y - r.bottom().as_f32()).max(0.0);
    dx.hypot(dy)
}

/// Paint the base map, the markers and the labels laid out in `layout`.
fn paint(
    state: &MapState,
    scene: &MapScene,
    layout: &Layout,
    bounds: Bounds<Pixels>,
    look: &Look,
    window: &mut Window,
    cx: &mut App,
) {
    let c = colors(look);
    let size = size_of(bounds);
    let view = layout.view;
    let origin = bounds.origin;
    let to_screen = |lon: f64, lat: f64| -> Point<Pixels> {
        let (x, y) = view.to_screen(lon, lat, size);
        #[allow(clippy::cast_possible_truncation)]
        let p = point(origin.x + px(x as f32), origin.y + px(y as f32));
        p
    };
    window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
        window.paint_quad(gpui_kit::fill(bounds, rgba(c.water)));
        let map = base_map::builtin();
        if let Some(p) = mesh(&map.land, bounds, &to_screen) {
            window.paint_path(p, rgba(c.land));
        }
        if let Some(p) = mesh(&map.lakes, bounds, &to_screen) {
            window.paint_path(p, rgba(c.water));
        }
        let visible = view.visible(size);
        let max_rank = if view.scale < 12.0 {
            4
        } else if view.scale < 40.0 {
            6
        } else {
            u8::MAX
        };
        let hair = look.pt(stroke::HAIR);
        for (set, color, rank) in [
            (&map.coasts, c.coast, u8::MAX),
            (&map.shores, c.river, u8::MAX),
            (&map.rivers, c.river, max_rank),
        ] {
            if let Some(p) = lines(set, hair, visible, rank, bounds, &to_screen) {
                window.paint_path(p, rgba(color));
            }
        }
        for m in &state.drawn.markers {
            let place = &scene.places[m.place];
            let confidence = place.points[m.point].confidence;
            marker(window, m.at, confidence, m.strong, m.picked, look);
        }
        let mut halo: gpui_kit::Hsla = rgba(c.halo).into();
        halo.a = f32::from(alpha::HALO) / 255.0;
        let line_height = px(look.pt(crate::tokens::text::SMALL) * 1.25);
        for l in &layout.labels {
            window.paint_quad(
                gpui_kit::fill(l.at.dilate(px(look.pt(space::XXS))), halo)
                    .corner_radii(px(look.pt(radius::S))),
            );
            let _ = l
                .line
                .paint(l.at.origin, line_height, TextAlign::Left, None, window, cx);
        }
    });
}

/// `source`'s triangles on screen, those wholly off `bounds` left out (the egui `mesh`).
fn mesh(
    source: &MapMesh,
    bounds: Bounds<Pixels>,
    to_screen: &dyn Fn(f64, f64) -> Point<Pixels>,
) -> Option<Path<Pixels>> {
    let screen: Vec<Point<Pixels>> = (source.points.iter())
        .map(|p| to_screen(f64::from(p[0]), f64::from(p[1])))
        .collect();
    let (l, r, t, b) = (bounds.left(), bounds.right(), bounds.top(), bounds.bottom());
    let mut path: Option<Path<Pixels>> = None;
    for tri in source.triangles.as_chunks::<3>().0 {
        let [a, bb, cc] = tri.map(|i| screen[i as usize]);
        let off = (a.x < l && bb.x < l && cc.x < l)
            || (a.x > r && bb.x > r && cc.x > r)
            || (a.y < t && bb.y < t && cc.y < t)
            || (a.y > b && bb.y > b && cc.y > b);
        if off {
            continue;
        }
        let p = path.get_or_insert_with(|| Path::new(a));
        p.push_triangle((a, bb, cc), SOLID);
    }
    path
}

/// The texture coordinates of a solid triangle in a GPUI path.
const SOLID: (Point<f32>, Point<f32>, Point<f32>) = (
    Point { x: 0.0, y: 1.0 },
    Point { x: 0.0, y: 1.0 },
    Point { x: 0.0, y: 1.0 },
);

/// `lines` of at most `max_rank` that may show in `visible`, `width` wide: each segment a thin
/// quad of two triangles, those wholly off `bounds` left out (the egui `lines`).
fn lines(
    lines: &[MapLine],
    width: f32,
    visible: GeoBounds,
    max_rank: u8,
    bounds: Bounds<Pixels>,
    to_screen: &dyn Fn(f64, f64) -> Point<Pixels>,
) -> Option<Path<Pixels>> {
    let half = width / 2.0;
    let (l, r, t, b) = (
        bounds.left().as_f32(),
        bounds.right().as_f32(),
        bounds.top().as_f32(),
        bounds.bottom().as_f32(),
    );
    let mut path: Option<Path<Pixels>> = None;
    for line in lines
        .iter()
        .filter(|ln| ln.rank <= max_rank && ln.may_show_in(&visible))
    {
        let pts: Vec<(f32, f32)> = (line.points.iter())
            .map(|p| {
                let s = to_screen(f64::from(p[0]), f64::from(p[1]));
                (s.x.as_f32(), s.y.as_f32())
            })
            .collect();
        for w in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            if (x0 < l && x1 < l) || (x0 > r && x1 > r) || (y0 < t && y1 < t) || (y0 > b && y1 > b)
            {
                continue;
            }
            let (dx, dy) = (x1 - x0, y1 - y0);
            let len = dx.hypot(dy);
            if len < 0.01 {
                continue;
            }
            let (nx, ny) = (-dy / len * half, dx / len * half);
            let corner = |x: f32, y: f32| point(px(x), px(y));
            let (a, bb, cc, d) = (
                corner(x0 + nx, y0 + ny),
                corner(x1 + nx, y1 + ny),
                corner(x1 - nx, y1 - ny),
                corner(x0 - nx, y0 - ny),
            );
            let p = path.get_or_insert_with(|| Path::new(a));
            p.push_triangle((a, bb, cc), SOLID);
            p.push_triangle((a, cc, d), SOLID);
        }
    }
    path
}

/// A place marker: filled for high confidence, half-filled for medium, hollow for low; ringed
/// in gilt when picked (the egui `marker`).
fn marker(
    window: &mut Window,
    at: Point<Pixels>,
    confidence: Confidence,
    strong: bool,
    picked: bool,
    look: &Look,
) {
    let ch = look.chrome;
    let r = look.pt(if strong {
        chart::MARKER_STRONG
    } else {
        chart::MARKER
    });
    let line = look.pt(stroke::MEDIUM);
    let circle = |radius_: f32| Bounds {
        origin: point(at.x - px(radius_), at.y - px(radius_)),
        size: gpui_kit::size(px(radius_ * 2.0), px(radius_ * 2.0)),
    };
    // A stroke centred on the circle of radius `r`, as egui's.
    let outer = r + line / 2.0;
    let ink = rgba(ch.lapis);
    match confidence {
        Confidence::High => {
            window.paint_quad(gpui_kit::quad(
                circle(outer),
                px(outer),
                ink,
                px(line),
                rgba(ch.field),
                gpui_kit::BorderStyle::Solid,
            ));
        }
        Confidence::Medium => {
            window.paint_quad(gpui_kit::fill(circle(r), rgba(ch.field)).corner_radii(px(r)));
            // Lower half filled.
            let mut half = Path::new(point(at.x + px(r), at.y));
            let steps = 16u8;
            let mut last = point(at.x + px(r), at.y);
            for i in 1..=steps {
                let a = std::f32::consts::PI * f32::from(i) / f32::from(steps);
                let next = point(at.x + px(a.cos() * r), at.y + px(a.sin() * r));
                half.push_triangle((at, last, next), SOLID);
                last = next;
            }
            window.paint_path(half, ink);
            window.paint_quad(gpui_kit::quad(
                circle(outer),
                px(outer),
                gpui_kit::transparent_black(),
                px(line),
                ink,
                gpui_kit::BorderStyle::Solid,
            ));
        }
        Confidence::Low => {
            let mut soft: gpui_kit::Hsla = rgba(ch.field).into();
            soft.a = alpha::SOFT;
            window.paint_quad(gpui_kit::quad(
                circle(outer),
                px(outer),
                soft,
                px(line),
                ink,
                gpui_kit::BorderStyle::Solid,
            ));
        }
    }
    if picked {
        let ring = look.pt(stroke::THICK);
        let rr = r + look.pt(chart::RING_GAP) + ring / 2.0;
        window.paint_quad(gpui_kit::quad(
            circle(rr),
            px(rr),
            gpui_kit::transparent_black(),
            px(ring),
            rgba(ch.gilt),
            gpui_kit::BorderStyle::Solid,
        ));
    }
}

/// What a click or the pointer on a map asks for.
pub type OnPlace = Rc<dyn Fn(String, bool, &mut Window, &mut App)>;

/// The map: `scene` drawn in the space its parent gives it, `state` kept between frames.
/// `on_place`: a marker clicked (its place's id, and whether Ctrl/Cmd was held); none for a
/// map whose markers open nothing. `focus` makes it a Tab stop with nothing to do from the
/// keyboard (egui's map response is focusable), ringed while it has the keyboard, so a screen
/// reader tabbing through hears its name. Tests find it by `id`.
pub fn map_element(
    id: impl Into<gpui_kit::ElementId>,
    state: SharedMap,
    scene: Rc<MapScene>,
    on_place: Option<OnPlace>,
    focus: FocusHandle,
    look: &Look,
) -> AnyElement {
    let focus = focus.tab_stop(true);
    let ring_focus = focus.clone();
    let (ring, ring_width) = (rgba(look.chrome.lapis), px(look.focus_width()));
    let interactive = scene.interactive;
    let world = base_map::builtin().bounds;
    let paint_state = Rc::clone(&state);
    let paint_scene = Rc::clone(&scene);
    let paint_look = look.clone();
    let prepaint_look = look.clone();
    let prepaint_state = Rc::clone(&state);
    let prepaint_scene = Rc::clone(&scene);
    let map = canvas(
        move |bounds, window, _| {
            let mut s = prepaint_state.borrow_mut();
            layout(&mut s, &prepaint_scene, bounds, &prepaint_look, window)
        },
        move |bounds, laid, window, cx| {
            {
                let s = paint_state.borrow();
                paint(&s, &paint_scene, &laid, bounds, &paint_look, window, cx);
            }
            if ring_focus.is_focused(window) && window.last_input_was_keyboard() {
                window.paint_quad(gpui_kit::quad(
                    bounds,
                    px(0.0),
                    gpui_kit::transparent_black(),
                    ring_width,
                    ring,
                    gpui_kit::BorderStyle::Solid,
                ));
            }
            // While the left button is held after a press on the map, the drag follows the
            // pointer wherever it is (the map's own mouse-move handler hears it only over the
            // map), as egui's drag does. A move with the button up (it came up where it was
            // not heard) ends the press.
            let dragging = Rc::clone(&paint_state);
            let shown = window.content_mask().bounds.intersect(&bounds);
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let mut s = dragging.borrow_mut();
                if s.press.is_none() {
                    return;
                }
                if e.pressed_button != Some(MouseButton::Left) {
                    s.press = None;
                } else if s.drag(e.position, !shown.contains(&e.position), interactive) {
                    window.refresh();
                }
            });
        },
    )
    .size_full();
    // The hovered marker's tooltip, at the pointer.
    let tip = {
        let s = state.borrow();
        s.hover.and_then(|(i, at)| {
            let m = s.drawn.markers.get(i)?;
            let place = s.drawn.places.get(m.place)?;
            Some((marker_tip(place, m.point), at))
        })
    };
    let tip = tip.map(|(text_, at)| {
        gpui_kit::deferred(
            gpui_kit::anchored()
                .position(point(
                    at.x + px(look.pt(space::L)),
                    at.y + px(look.pt(space::L)),
                ))
                .snap_to_window()
                .child(crate::components::tooltip(text_, look)),
        )
        .with_priority(2)
    });
    let s_down = Rc::clone(&state);
    let s_move = Rc::clone(&state);
    let s_up = Rc::clone(&state);
    let s_out = Rc::clone(&state);
    let s_wheel = Rc::clone(&state);
    let s_pinch = Rc::clone(&state);
    let s_hover = Rc::clone(&state);
    let look_move = look.clone();
    let look_up = look.clone();
    let mut d = div()
        .id(id)
        .role(Role::Image)
        .aria_label(SharedString::from(scene.description.clone()))
        .relative()
        .size_full()
        .overflow_hidden()
        .child(map)
        .children(tip)
        .test_support()
        .track_focus(&focus)
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, _| {
            let mut s = s_down.borrow_mut();
            s.press = Some(Press {
                from: e.position,
                last: e.position,
                dragged: false,
            });
            if interactive && e.click_count == 2 {
                let Some(b) = s.drawn.bounds else { return };
                let size = size_of(b);
                let (x, y) = (
                    f64::from((e.position.x - b.origin.x).as_f32()),
                    f64::from((e.position.y - b.origin.y).as_f32()),
                );
                if let Some(v) = s.view.as_mut() {
                    v.zoom_about(2.0, x, y, size, world);
                    s.moved = true;
                }
                window.refresh();
            }
        })
        .on_mouse_move(move |e: &MouseMoveEvent, window, _| {
            let mut s = s_move.borrow_mut();
            // A held press is the window's to follow (the canvas's listener).
            if s.press.is_some() && e.pressed_button == Some(MouseButton::Left) {
                return;
            }
            let near = (s.drawn.near(e.position, &look_move)).and_then(|m| {
                (s.drawn.markers.iter()).position(|o| o.place == m.place && o.point == m.point)
            });
            let was = s.hover.map(|(i, _)| i);
            s.hover = near.map(|i| (i, e.position));
            if was != near || near.is_some() {
                window.refresh();
            }
        })
        .on_mouse_up(MouseButton::Left, move |e: &MouseUpEvent, window, cx| {
            let pressed = s_up.borrow_mut().press.take();
            let Some(Press { dragged, .. }) = pressed else {
                return;
            };
            if dragged {
                return;
            }
            let hit = {
                let s = s_up.borrow();
                s.drawn
                    .near(e.position, &look_up)
                    .map(|m| (s.drawn.places[m.place].entity.clone(), m.place, m.point))
            };
            if let (Some((entity, _, _)), Some(open)) = (hit, on_place.as_ref()) {
                open(
                    entity,
                    crate::workspace::command_held(&e.modifiers),
                    window,
                    cx,
                );
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, _| {
            s_out.borrow_mut().press = None;
        })
        .on_hover(move |on: &bool, window, _| {
            if !*on {
                let mut s = s_hover.borrow_mut();
                if s.hover.take().is_some() {
                    window.refresh();
                }
            }
        });
    if interactive {
        d = d
            .on_scroll(move |e: &ScrollEvent, window, _| {
                // The same at every Scroll speed (#293).
                let up = match e.delta {
                    ScrollDelta::Pixels(p) => p.y.as_f32(),
                    ScrollDelta::Lines(l) => l.y * crate::reading::LINE_STEP,
                };
                let factor = (f64::from(up) / 300.0).exp();
                let mut s = s_wheel.borrow_mut();
                if (factor - 1.0).abs() > 1e-6 {
                    zoom_at(&mut s, factor, e.position);
                    window.refresh();
                }
            })
            .on_pinch(move |e: &PinchEvent, window, _| {
                let factor = f64::from(1.0 + e.delta);
                let mut s = s_pinch.borrow_mut();
                if (factor - 1.0).abs() > 1e-6 && factor > 0.0 {
                    zoom_at(&mut s, factor, e.position);
                    window.refresh();
                }
            });
    }
    d.into_any_element()
}

/// Zoom by `factor` keeping the place under `at` (window coordinates) where it is.
fn zoom_at(s: &mut MapState, factor: f64, at: Point<Pixels>) {
    let Some(b) = s.drawn.bounds else { return };
    let size = size_of(b);
    let (x, y) = (
        f64::from((at.x - b.origin.x).as_f32()),
        f64::from((at.y - b.origin.y).as_f32()),
    );
    if let Some(v) = s.view.as_mut() {
        v.zoom_about(factor, x, y, size, base_map::builtin().bounds);
        s.moved = true;
    }
}

/// A click event's command key (Ctrl/Cmd: a new Tab).
pub fn new_tab(e: &ClickEvent) -> bool {
    crate::workspace::command_held(&e.modifiers())
}
