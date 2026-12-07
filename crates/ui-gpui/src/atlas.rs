//! The Atlas Tool (#150), as the egui Shell's `shell/atlas_tab.rs` draws it: the places of the
//! Tab's Passage on the built-in base map ([`crate::map`]), a search box that finds any place,
//! and the list of the Passage's places beside the map (under it in a narrow Tab). The places
//! are read on a worker ([`crate::tool_queries`]); everything shown is engine data
//! ([`obs_engine::atlas`]).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{Button, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, Context, Entity, FocusHandle, Role, SharedString, Window, canvas,
    div, px,
};
use obs_engine::atlas::{self, MapPlace};
use obs_engine::{TabId, WordStatus};
use obs_scripture::{Passage, RefStyle, Standard, Verse, format_passage};
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::guide::{
    PageScroll, PassageScroll, RowPlaces, hint, label, label_for, loading, row_margin,
    small_button, wrapped,
};
use crate::icons::Icon;
use crate::map::{Fit, MIN_SPAN, MapScene, MapState, SharedMap, map_element, verse_list};
use crate::theme::Look;
use crate::tokens::{chart, rgba, size, space, stroke, text};

/// The Atlas's text with no Passage yet.
pub const EMPTY_HINT: &str = "Enter a Bible reference (Acts 13) in the box above, or put the \
                              Atlas in a Bible's Link set to follow it.";
/// Its example's button.
pub const SHOW_EXAMPLE: &str = "Show Acts 13";
/// The search box's placeholder.
pub const FIND_PLACE: &str = "Find a place…";
/// … and its accessible name.
pub const FIND_PLACE_LABEL: &str = "Find a place on the map";
/// The Fit button.
pub const FIT: &str = "Fit";
/// The place list's "go on to its Factbook" buttons.
pub const FACTBOOK: &str = "Factbook";
/// The list's text with no place.
pub const NO_PLACES: &str = "No place is listed for this Passage. Places come from the \
                             library's People & places indexes.";

/// Width of the place list beside the map, when the Tab is wide enough for it.
const LIST_WIDTH: f32 = size::SIDE_LIST;

/// An Atlas Tab's state between frames (the egui `MapUi`): its map, the Passage it was fitted
/// to, the search box (made in the window that shows the Tab, #388) and the place picked in
/// the list or the search.
#[derive(Default)]
pub struct AtlasUi {
    pub(crate) map: SharedMap,
    /// The map's keyboard handle (a Tab stop, as egui's map).
    map_focus: Option<FocusHandle>,
    fitted: Option<Passage>,
    query: Option<(AnyWindowHandle, Entity<InputState>)>,
    /// The place picked (its id), and the place itself when the Passage does not name it (a
    /// search result).
    selected: Option<String>,
    found: Option<MapPlace>,
    /// The place list's scroll, which keeps the focused row in view.
    list: PageScroll,
    /// The place list's place by Passage.
    list_scroll: PassageScroll,
    /// Where the list's located places were laid out, by their place in it (the Passage's).
    rows: RowPlaces<usize>,
    /// The room under the controls, measured in the last frame: the map's and list's.
    area: Rc<Cell<(f32, f32)>>,
}

impl AtlasUi {
    /// The map's state: where it looks and what it drew (tests).
    pub fn map(&self) -> std::cell::Ref<'_, MapState> {
        self.map.borrow()
    }

    /// The place picked in the list or the search.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }
}

/// A canvas the size of its parent noting the parent's size in `size`, asking for another
/// frame when it changed (the layout under it is decided by it).
pub(crate) fn measure_size(size: Rc<Cell<(f32, f32)>>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let s = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
            let was = size.get();
            if (was.0 - s.0).abs() > 0.5 || (was.1 - s.1).abs() > 0.5 {
                size.set(s);
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A Tool Tab's content: its controls and what they show fill the Tab, on the Panel (egui
/// draws the Atlas and the Timeline straight into the Tab).
pub(crate) fn tool_frame(look: &Look) -> gpui_kit::Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .size_full()
        .gap(px(look.pt(space::S)))
        .text_color(rgba(look.chrome.ink))
        .text_size(px(look.pt(text::BODY)))
}

/// A Tool's summary after its controls ("Acts 13 · 12 places"; the egui
/// `components::toolbar_summary`): in their wrapping row, beside them where it fits, else on a
/// row of its own under them, cut short with "…" only when even that row is too narrow, the
/// whole text then in its tooltip. `room`: the row's width in the last frame (0: not measured
/// yet, nothing cut).
pub(crate) fn toolbar_summary(
    id: impl Into<gpui_kit::ElementId>,
    summary: String,
    room: f32,
    look: &Look,
    window: &Window,
) -> impl IntoElement {
    let (shown, cut) = if room > 0.0 {
        crate::library::elided(window, look, &summary, text::BODY, room / look.zoom)
    } else {
        (summary.clone(), false)
    };
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(SharedString::from(summary.clone()))
        .min_w(px(0.0))
        .child(label(shown, look.chrome.muted, look.pt(text::BODY)))
        .when(cut, |d| d.with_tip(summary))
        .test_support()
}

/// A frameless button that shows whether it is picked (the egui `selectable_label`).
pub(crate) fn selectable_label(
    id: impl Into<gpui_kit::ElementId>,
    text_: impl Into<SharedString>,
    on: bool,
    color: obs_engine::Rgb,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let t: SharedString = text_.into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(t.clone())
        .selected(on)
        .aria_selected(on)
        .px(px(look.pt(space::XS)))
        .py(px(look.pt(space::XXS)))
        .rounded(px(look.pt(crate::tokens::radius::S)))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .when(on, |b| b.bg(rgba(ch.selection)))
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .child(label(t, color, look.pt(text::BODY)))
}

/// A small button that goes on to `text_` (a Factbook): its label, then a chevron (the egui
/// `icons::onward`).
pub(crate) fn onward(
    id: impl Into<gpui_kit::ElementId>,
    text_: impl Into<SharedString>,
    look: &Look,
) -> Button {
    small_button(id, text_, look)
        .gap(px(look.pt(space::XXS)))
        .child(Icon::ChevronRight.element(look.pt(size::ICON_SMALL), rgba(look.chrome.muted)))
}

/// An empty Tool: what to do, and a Button that shows an example (#223), at the top left of
/// its body, the Button under the text at its left, as egui's `components::empty_state` lays
/// them out (as [`components::empty_state`] does, with the hint's own Label).
pub(crate) fn tool_hint(
    tab: TabId,
    text_: &str,
    action: &str,
    run: (&'static str, serde_json::Value),
    look: &Look,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let button = components::button(
        SharedString::from(format!("hint-{}", tab.0)),
        action.to_string(),
        look,
    )
    .on_click(cx.listener(move |this, _, _, cx| {
        this.session_mut().workspace.user_focused(tab);
        this.run_in(cx, run.0, &run.1);
    }));
    let message =
        gpui_kit::base::TestTextExt::test_text(div().child(text_.to_string()), text_.to_string());
    tool_frame(look)
        .child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(look.pt(components::EMPTY_STATE_GAP)))
                .text_color(rgba(look.chrome.muted))
                .child(crate::guide::labelled(
                    SharedString::from(format!("hint-text-{}", tab.0)),
                    text_.to_string(),
                    message,
                ))
                .child(button),
        )
        .into_any_element()
}

impl Shell {
    /// Atlas Tab `tab`'s state (tests: where its map looks, what it drew).
    pub fn atlas_ui(&self, tab: TabId) -> Option<&AtlasUi> {
        self.maps.get(&tab)
    }

    /// The Atlas Tab's page: its hint with no Passage, the missing-resource state with no
    /// People & places index, the places' loading and error states, else the search row, the
    /// map and the place list.
    pub(crate) fn atlas_content(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.tab_page(tab).scroll.begin();
        let shown = (self.session.workspace.tab(tab)).and_then(|t| t.shown_passage());
        let Some(shown) = shown else {
            let run = ("tab.go", json!({ "tab": tab.0, "text": "Acts 13" }));
            return tool_hint(tab, EMPTY_HINT, SHOW_EXAMPLE, run, look, cx);
        };
        if let Some(empty) = self.session.atlas_empty_state() {
            let state = self.missing_resource(tab, empty.message, &empty.missing, look, cx);
            return tool_frame(look).child(state).into_any_element();
        }
        let passage = atlas::atlas_passage(shown);
        let short = format_passage(passage, &Standard, RefStyle::Short);
        // The Verse the Passage is at, when the Tab follows one: its places stand out.
        let current = (shown.start() == shown.end()).then_some(shown.start());
        let threaded = self.session.jobs().is_threaded();
        let directory = self.session.guides.directory();
        let got = (self.tool_queries).places(&self.session.library, directory, passage, threaded);
        let places: Arc<Vec<MapPlace>> = match got {
            None => {
                window.request_animation_frame();
                let what = format!("Finding the places of {short}…");
                return tool_frame(look)
                    .child(loading(what, look))
                    .into_any_element();
            }
            Some(Err(e)) => {
                let message = "The places of this Passage could not be read.";
                let state = self.error_state(tab, message, &e, look, cx);
                return tool_frame(look).child(state).into_any_element();
            }
            Some(Ok(p)) => p,
        };
        let ui = self.maps.entry(tab).or_default();
        if ui.fitted != Some(passage) {
            // Another Passage's list starts at its top, or where it was left when it was shown
            // before: egui's list is the Passage's own (`("atlas-places", tab, passage)`).
            (ui.list_scroll).shows(ui.fitted, passage, &ui.list.handle);
            ui.rows.clear();
            ui.fitted = Some(passage);
            ui.map.borrow_mut().refit = true;
        }
        let (field, made) = crate::favorites::field_in(&mut ui.query, FIND_PLACE, window, cx);
        if made {
            cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
        }
        let query = field.read(cx).value().trim().to_string();
        let row = self.atlas_controls(tab, &field, passage, &places, look, window, cx);
        let results =
            (!query.is_empty()).then(|| self.atlas_results(tab, &query, look, window, cx));
        let body = self.atlas_body(tab, passage, current, &places, look, cx);
        tool_frame(look)
            .child(row)
            .children(results)
            .child(body)
            .into_any_element()
    }

    /// The search box, Zoom out, Zoom in, Fit and the Passage's count of places.
    #[allow(clippy::too_many_arguments)]
    fn atlas_controls(
        &mut self,
        tab: TabId,
        field: &Entity<InputState>,
        passage: Passage,
        places: &[MapPlace],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = |b: Button| {
            b.h(px(look.pt(size::CONTROL_COMPACT)))
                .w(px(look.pt(size::CONTROL_COMPACT)))
        };
        let zoom = move |this: &mut Shell, factor: f64, cx: &mut Context<Shell>| {
            this.session.workspace.user_focused(tab);
            if let Some(ui) = this.maps.get(&tab) {
                ui.map.borrow_mut().zoom_middle(factor);
            }
            cx.notify();
        };
        let out = compact(components::icon_button(
            ("atlas-zoom-out", tab.0),
            Icon::ZoomOut,
            "Zoom out",
            look,
        ))
        .on_click(cx.listener(move |this, _, _, cx| zoom(this, 0.5, cx)));
        let inn = compact(components::icon_button(
            ("atlas-zoom-in", tab.0),
            Icon::ZoomIn,
            "Zoom in",
            look,
        ))
        .on_click(cx.listener(move |this, _, _, cx| zoom(this, 2.0, cx)));
        let fit = small_button(("atlas-fit", tab.0), FIT, look)
            .with_tip("Show every place of the Passage")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.session.workspace.user_focused(tab);
                if let Some(ui) = this.maps.get_mut(&tab) {
                    ui.selected = None;
                    ui.found = None;
                    ui.map.borrow_mut().refit = true;
                }
                cx.notify();
            }));
        let located = places.iter().filter(|p| !p.points.is_empty()).count();
        let mut status = format!(
            "{} · {}",
            format_passage(passage, &Standard, RefStyle::Short),
            match located {
                1 => "1 place".to_string(),
                n => format!("{n} places"),
            }
        );
        let room = self.maps.get(&tab).map_or(0.0, |ui| ui.area.get().0);
        let unlocated = places.len() - located;
        if unlocated > 0 {
            status.push_str(&format!(", {unlocated} without a location"));
        }
        wrapped(look)
            .child(components::search_field(
                ("atlas-find", tab.0),
                field,
                FIND_PLACE_LABEL,
                look,
                window,
                cx,
            ))
            .child(out)
            .child(inn)
            .child(fit)
            .child(toolbar_summary(
                ("atlas-status", tab.0),
                status,
                room,
                look,
                window,
            ))
            .into_any_element()
    }

    /// The places called what is typed in the search box, under it; one picked shows on the
    /// map, ringed.
    fn atlas_results(
        &mut self,
        tab: TabId,
        query: &str,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.session.atlas_search(query) {
            // The directory loads on the Session's queue: frames come until it has.
            WordStatus::Loading => {
                window.request_animation_frame();
                loading("Looking up places…".into(), look)
            }
            WordStatus::Failed(e) => {
                self.error_state(tab, "Places could not be looked up.", &e, look, cx)
            }
            WordStatus::Ready(found) if found.is_empty() => label_for(
                ("atlas-none", tab.0),
                format!("No place called “{query}” is on the map"),
                look.chrome.muted,
                look.pt(text::BODY),
            )
            .into_any_element(),
            WordStatus::Ready(found) => {
                let mut row = wrapped(look);
                for (i, place) in found.iter().take(8).enumerate() {
                    let text_ = match place.best() {
                        Some(b) if b.location != place.name => {
                            format!("{} ({})", place.name, b.location)
                        }
                        _ => place.name.clone(),
                    };
                    let picked = place.clone();
                    row = row.child(
                        components::button(("atlas-found", i), text_, look)
                            .with_tip(place.describe())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.session.workspace.user_focused(tab);
                                if let Some(ui) = this.maps.get_mut(&tab) {
                                    ui.selected = Some(picked.entity.clone());
                                    ui.found = Some(picked.clone());
                                    if let Some((_, f)) = &ui.query {
                                        f.update(cx, |s, cx| s.set_value("", window, cx));
                                    }
                                    let mut map = ui.map.borrow_mut();
                                    if let (Some(view), Some(b)) =
                                        (map.view.as_mut(), picked.best())
                                    {
                                        view.center = (b.lon(), b.lat());
                                        view.scale = view.scale.max(60.0);
                                        map.moved = true;
                                    }
                                }
                                cx.notify();
                            })),
                    );
                }
                row.into_any_element()
            }
        }
    }

    /// The map, and the place list beside it, or under it in a narrow Tab.
    fn atlas_body(
        &mut self,
        tab: TabId,
        passage: Passage,
        current: Option<Verse>,
        places: &[MapPlace],
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(ui) = self.maps.get_mut(&tab) else {
            return div().into_any_element();
        };
        let focus = ui
            .map_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let ui = &*ui;
        let mut shown_places: Vec<MapPlace> = places.to_vec();
        if let Some(found) = &ui.found
            && !shown_places.iter().any(|p| p.entity == found.entity)
        {
            shown_places.push(found.clone());
        }
        let located: Vec<MapPlace> = (places.iter())
            .filter(|p| !p.points.is_empty())
            .cloned()
            .collect();
        let description = format!(
            "Map of {}: {}",
            format_passage(passage, &Standard, RefStyle::Long),
            located
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let scene = Rc::new(MapScene {
            places: shown_places,
            selected: ui.selected.clone(),
            current,
            all_points: false,
            interactive: true,
            description,
            fit_to: located,
            fit: Some(Fit {
                all_points: false,
                min_span: MIN_SPAN,
            }),
        });
        let this = cx.weak_entity();
        let on_place: crate::map::OnPlace = Rc::new(move |entity, new_tab, _, cx| {
            let _ = this.update(cx, |s, cx| {
                s.session.workspace.user_focused(tab);
                s.run(
                    "guide.factbook",
                    &json!({ "entity": entity, "new_tab": new_tab }),
                );
                cx.notify();
            });
        });
        let map = map_element(
            ("atlas-map", tab.0),
            Rc::clone(&ui.map),
            scene,
            Some(on_place),
            focus,
            look,
        );
        let area = Rc::clone(&ui.area);
        let (w, h) = area.get();
        let list = self.place_list(tab, places, look, cx);
        let body = if w >= look.pt(LIST_WIDTH) * 2.4 {
            div()
                .flex()
                .flex_row()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(look.pt(space::M)))
                .child(div().flex_1().min_w(px(0.0)).child(map))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(look.pt(LIST_WIDTH)))
                        .min_h(px(0.0))
                        .child(list),
                )
        } else {
            let map_h = (h * chart::MAP_SHARE).max(look.pt(chart::MINI_MAP).min(h));
            let list_h = h - map_h - look.pt(space::S);
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(look.pt(space::S)))
                .child(div().w_full().h(px(map_h)).flex_none().child(map))
                .when(list_h > look.pt(size::CONTROL_COMPACT), |d| {
                    d.child(div().flex().flex_col().flex_1().min_h(px(0.0)).child(list))
                })
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .child(body)
            .child(measure_size(area))
            .into_any_element()
    }

    /// The places beside the map: each with where it was and how sure that is, and the Verses
    /// that name it. A name picks it on the map; `Factbook ›` opens its Factbook (the egui
    /// `place_list`).
    fn place_list(
        &mut self,
        tab: TabId,
        places: &[MapPlace],
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let Some(ui) = self.maps.get(&tab) else {
            return div().into_any_element();
        };
        let scroll = ui.list.clone();
        let selected = ui.selected.clone();
        scroll.begin();
        let mut rows = RowPlaces::default();
        if let Some(ui) = self.maps.get_mut(&tab) {
            ui.list_scroll.restore(&scroll.handle);
            ui.rows
                .begin(scroll.handle.bounds().size.width.as_f32(), look);
            rows = ui.rows.clone();
        }
        // A busy chapter names over a hundred places: a row out of view keeps its height
        // without being built (#499).
        let margin = row_margin(look);
        let mut list = self
            .page_scroll(("atlas-places", tab.0), &scroll, cx)
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col();
        if places.is_empty() {
            return list
                .child(label_for(
                    ("atlas-no-places", tab.0),
                    NO_PLACES,
                    ch.muted,
                    look.pt(text::BODY),
                ))
                .into_any_element();
        }
        let (located, unlocated): (Vec<&MapPlace>, Vec<&MapPlace>) =
            places.iter().partition(|p| !p.points.is_empty());
        let open = move |this: &mut Shell, entity: String, e: &gpui_kit::ClickEvent| {
            this.session.workspace.user_focused(tab);
            this.run(
                "guide.factbook",
                &json!({ "entity": entity, "new_tab": crate::guide::new_tab(e) }),
            );
            this.keyboard_follows(tab, e);
        };
        for (i, place) in located.into_iter().enumerate() {
            let Some(best) = place.best() else { continue };
            if let Some(h) = rows.skipped(&i, &scroll.handle, margin) {
                list = list.child(
                    div()
                        .h(px(h))
                        .flex_none()
                        .relative()
                        .child(rows.record(i, &scroll.handle)),
                );
                continue;
            }
            let picked = selected.as_deref() == Some(place.entity.as_str());
            // egui's strong text is lapis, picked or not.
            let color = ch.lapis;
            let pick_id = SharedString::from(format!("atlas-place-{}-{i}", tab.0));
            let entity = place.entity.clone();
            let center = (best.lon(), best.lat());
            let pick = selectable_label(pick_id.clone(), place.name.clone(), picked, color, look)
                .with_tip("Show it on the map")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.session.workspace.user_focused(tab);
                    if let Some(ui) = this.maps.get_mut(&tab) {
                        ui.selected = (!picked).then(|| entity.clone());
                        ui.found = None;
                        let mut map = ui.map.borrow_mut();
                        if !picked && let Some(view) = map.view.as_mut() {
                            view.center = center;
                            map.moved = true;
                        }
                    }
                    cx.notify();
                }));
            let fb_id = SharedString::from(format!("atlas-factbook-{}-{i}", tab.0));
            let entity = place.entity.clone();
            let fb = onward(fb_id.clone(), FACTBOOK, look)
                .with_tip(format!("Open {}'s Factbook", place.name))
                .on_click(cx.listener(move |this, e, _, cx| {
                    open(this, entity.clone(), e);
                    cx.notify();
                }));
            let mut detail = String::new();
            if best.location != place.name {
                detail.push_str(&best.location);
                detail.push_str(" · ");
            }
            detail.push_str(best.confidence.label());
            if place.points.len() > 1 {
                detail.push_str(&format!(" · {} possible locations", place.points.len()));
            }
            let refs = verse_list(&place.verses);
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .pb(px(look.pt(space::XS)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(look.pt(space::S)))
                            .child(scroll.keep(pick_id, pick, cx))
                            .child(scroll.keep(fb_id, fb, cx)),
                    )
                    .child(hint(detail, look))
                    .when(!refs.is_empty(), |d| d.child(hint(refs, look)))
                    .relative()
                    .child(rows.record(i, &scroll.handle)),
            );
        }
        if !unlocated.is_empty() {
            list = list
                .child(
                    div()
                        .my(px(look.pt(space::XS)))
                        .h(px(stroke::HAIR))
                        .w_full()
                        .bg(rgba(ch.rule)),
                )
                .child(label(
                    "Not on the map (location unknown)",
                    ch.lapis,
                    look.pt(text::SMALL),
                ));
            for (i, place) in unlocated.into_iter().enumerate() {
                let fb_id = SharedString::from(format!("atlas-unlocated-{}-{i}", tab.0));
                let entity = place.entity.clone();
                let fb = onward(fb_id.clone(), FACTBOOK, look).on_click(cx.listener(
                    move |this, e, _, cx| {
                        open(this, entity.clone(), e);
                        cx.notify();
                    },
                ));
                list = list.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(look.pt(space::S)))
                        .child(label(place.name.clone(), ch.ink, look.pt(text::BODY)))
                        .child(scroll.keep(fb_id, fb, cx)),
                );
            }
        }
        list.child(scroll.follow())
            .role(Role::List)
            .into_any_element()
    }

    /// A control of Tab `tab` pressed from the keyboard (`e`) that focused another Tab takes
    /// the keyboard to that Tab's tab (the #391 keyboard-follow, `Shell::page_click`).
    pub(crate) fn keyboard_follows(&mut self, tab: TabId, e: &gpui_kit::ClickEvent) {
        if !matches!(e, gpui_kit::ClickEvent::Keyboard(_)) {
            return;
        }
        if let Some(t) = self.session.workspace.focused()
            && t != tab
        {
            self.session
                .workspace
                .push_effect(obs_engine::Effect::KeyboardToTab(t));
        }
    }
}
