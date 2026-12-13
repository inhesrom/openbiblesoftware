//! Visual filters (#211) in a GPUI reading pane: the words of each visible block that a Tab's
//! filters match, found on a worker thread and drawn in the filters' looks.
//!
//! The painter is the egui app's, shared below the UI in `obs_reading::filters` (#376) and
//! re-exported here. The GPUI pane gives it no repaint callback: a pane whose matches are
//! still being found asks for another frame ([`FilterPainter::is_pending`]) instead of being
//! woken by the worker. This module adds what the GPUI Shell builds on it: the Tab's filter
//! source ([`source_for`]) and the Tab header's Filters button and menu.

use obs_model::ResourceType;
use obs_scripture::StrongsLanguage;

pub use obs_reading::filters::{
    BlockMatch, FilterPainter, FilterRects, FilterSource, OriginalBible, block_matches,
};

/// What Tab `tab`'s Visual filters (#211) are matched with, and a key that changes when any
/// of it does (the filters, the Lexicons and the original-language Bibles, and their
/// revisions): none when the Tab shows no filter. The egui Shell's `filter_source`; the
/// original-language Bibles are read on the worker the first time a block needs them.
pub fn source_for(
    session: &obs_engine::Session,
    tab: obs_engine::TabId,
) -> Option<(u64, FilterSource)> {
    use std::hash::{Hash, Hasher};
    let filters = session.tab_visual_filters(tab);
    if filters.is_empty() {
        return None;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    session.visual_filters_revision().hash(&mut h);
    for f in &filters {
        f.id.hash(&mut h);
    }
    let library = &session.library;
    let mut lexicons = Vec::new();
    for e in library.of_type(ResourceType::Lexicon) {
        (&e.manifest.resource_id, e.manifest.revision).hash(&mut h);
        lexicons.push(e.path.clone());
    }
    let mut originals = Vec::new();
    for e in library.of_type(ResourceType::Bible) {
        let language = [StrongsLanguage::Hebrew, StrongsLanguage::Greek]
            .into_iter()
            .find(|l| obs_engine::key_words::is_original_language(&e.manifest.language, *l));
        let Some(language) = language else {
            continue;
        };
        (&e.manifest.resource_id, e.manifest.revision).hash(&mut h);
        originals.push(OriginalBible::new(language, Some(e.path.clone()), None));
    }
    Some((h.finish(), FilterSource::new(filters, lexicons, originals)))
}

/// What a filter finds, as its Filters menu row's tooltip says: its query or the marked text
/// (or both), and the Passages it is limited to (the egui `finds`).
pub fn finds(f: &obs_engine::VisualFilter) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !f.query.trim().is_empty() {
        parts.push(f.query.trim().to_string());
    }
    if let Some(m) = f.marked {
        parts.push(format!("text marked as {}", m.label()));
    }
    let mut out = parts.join(" or ");
    if !f.scope.trim().is_empty() {
        out.push_str(&format!(" · in {}", f.scope.trim()));
    }
    out
}

/// The Filters button's accessible name and its menu's heading.
pub const FILTERS_IN_TAB: &str = "Visual filters in this Tab";

/// The Filters button's label: how many filters the Tab shows.
pub fn filters_label(shown: usize) -> String {
    match shown {
        0 => "Filters".to_string(),
        n => format!("Filters {n}"),
    }
}

impl crate::workspace::TabView {
    /// A Resource Tab's Filters button (#211), as the egui Shell's `filters_menu`: it reads how
    /// many filters the Tab shows, and opens [`Self::filters_menu`] under it. In a narrow Panel
    /// it goes to the header's second line with the other controls, as egui's (#303).
    pub(crate) fn filters_button(
        &mut self,
        look: &crate::theme::Look,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        use crate::components::WithTip as _;
        use gpui_kit::prelude::*;
        use gpui_kit::{FontWeight, deferred, div, px};
        let shell = self.shell.upgrade()?;
        let session = shell.read(cx).session();
        let t = session.workspace.tab(self.tab)?;
        if !matches!(t.kind, obs_engine::TabKind::Resource(_)) {
            return None;
        }
        let shown = session.tab_visual_filters(self.tab).len();
        let tab = self.tab;
        let button =
            crate::components::counting_button(("filters", tab.0), filters_label(shown), look)
                .accessibility_label(FILTERS_IN_TAB)
                .text_size(px(look.pt(crate::tokens::text::SMALL)))
                .when(shown > 0, |b| b.font_weight(FontWeight::SEMIBOLD))
                .with_tip("Visual filters: colour the words that match a search")
                .track_focus(&self.filters_opener)
                .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                    this.pressed_opener = Some(crate::workspace::HeaderMenu::Filters);
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    let opener = this.filters_opener.clone();
                    this.toggle_menu(crate::workspace::HeaderMenu::Filters, opener, window, cx);
                }));
        let menu = (self.open_menu() == Some(crate::workspace::HeaderMenu::Filters))
            .then(|| self.filters_menu(look, cx))
            .flatten();
        Some(
            div()
                .relative()
                .flex_none()
                .child(button)
                .children(menu.map(|m| {
                    div().absolute().top_full().left_0().child(
                        deferred(gpui_kit::anchored().snap_to_window().child(m)).with_priority(1),
                    )
                }))
                .into_any_element(),
        )
    }

    /// The Filters menu: each Visual filter with its swatch and a switch that shows or hides
    /// it in this Tab (`tab.visual_filter`), then Visual filters, which opens the window that
    /// makes and edits them (`view.visual_filters`, #396), as the egui Shell's `filters_items`.
    fn filters_menu(
        &mut self,
        look: &crate::theme::Look,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
        use gpui_kit::prelude::*;
        use gpui_kit::{SharedString, div, px};
        use serde_json::json;
        let shell = self.shell.upgrade()?;
        let (filters, shown, palette) = {
            let s = shell.read(cx);
            let session = s.session();
            let shown: Vec<String> = session
                .tab_visual_filters(self.tab)
                .into_iter()
                .map(|f| f.id)
                .collect();
            (
                session.visual_filters().to_vec(),
                shown,
                crate::reading::palette_for(session, look),
            )
        };
        let tab = self.tab;
        let ch = look.chrome;
        // The keyboard goes round the filters, then Visual filters.
        self.menu_len = filters.len() + 1;
        let window_focus = self.menu_item(filters.len(), cx);
        let mut m = crate::components::menu(FILTERS_IN_TAB, look)
            .occlude()
            .gap(px(look.pt(crate::tokens::space::XXS)))
            .child(
                div()
                    .px(px(look.pt(crate::tokens::space::M)))
                    .text_size(px(look.pt(crate::tokens::text::SMALL)))
                    .text_color(crate::tokens::rgba(ch.muted))
                    .child(FILTERS_IN_TAB),
            );
        for (i, f) in filters.iter().enumerate() {
            let on = shown.contains(&f.id);
            let id = f.id.clone();
            let focus = self.menu_item(i, cx);
            let tip: SharedString = finds(f).into();
            m = m.child(
                div()
                    .id(SharedString::from(format!("filter-row-{}-{}", tab.0, f.id)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(crate::tokens::space::S)))
                    .px(px(look.pt(crate::tokens::space::XS)))
                    .tooltip(move |_, cx| crate::components::tip_view(tip.clone(), cx))
                    // As wide as a large icon, as tall as an icon, as egui's.
                    .child(
                        crate::annotate::swatch(
                            &f.appearance(),
                            &palette,
                            (
                                look.pt(crate::tokens::size::ICON_LARGE),
                                look.pt(crate::tokens::size::ICON),
                            ),
                            look,
                        )
                        .test_alt_text(crate::annotate::SWATCH_ALT),
                    )
                    .child(
                        crate::components::toggle(
                            SharedString::from(format!("filter-{}-{}", tab.0, f.id)),
                            on,
                            f.name.clone(),
                            look,
                            {
                                let this = cx.entity().downgrade();
                                move |on, _, window, cx| {
                                    let id = id.clone();
                                    let _ = this.update(cx, |this, cx| {
                                        // Closes its menu, as the egui toggle does.
                                        this.close_menu(window, cx);
                                        this.run_focused(
                                            cx,
                                            "tab.visual_filter",
                                            json!({ "tab": tab.0, "id": id, "on": on }),
                                        );
                                    });
                                }
                            },
                        )
                        .track_focus(&focus),
                    ),
            );
        }
        if filters.is_empty() {
            m = m.child(
                div()
                    .px(px(look.pt(crate::tokens::space::M)))
                    .child("No Visual filters yet."),
            );
        }
        m = m
            .child(
                div()
                    .h(px(crate::tokens::stroke::HAIR))
                    .bg(crate::tokens::rgba(ch.rule)),
            )
            .child(
                crate::components::menu_item(
                    ("visual-filters", tab.0),
                    "Visual filters",
                    None,
                    look,
                )
                .track_focus(&window_focus)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_menu(window, cx);
                    this.run_focused(cx, "view.visual_filters", json!({}));
                })),
            );
        Some(self.menu_frame(m.test_support(), cx).into_any_element())
    }
}
