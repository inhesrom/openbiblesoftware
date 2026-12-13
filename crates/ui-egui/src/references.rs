//! Cross-references and reference popups share asynchronous data and snippet caches
//! ([`obs_reading::references`]); this draws them.

use std::sync::Arc;

use egui::{Rect, Sense, Ui, vec2};
use obs_engine::cross_references::{self, ReferenceGroup, TOP_REFERENCES};
use obs_layout::ColorRole;
use obs_model::Direction;
use obs_scripture::{Passage, PassageList, RefStyle, Standard, format_passage};

#[cfg(test)]
pub(crate) use obs_reading::references::TargetCache;
pub(crate) use obs_reading::references::{
    References, TargetKey, Targets, standard_targets, whole_lines_height,
};

use super::{State, TabId};
use crate::tokens::{scale, size};

/// The line under a preview that leaves text out.
pub(crate) const PREVIEW_SHORTENED: &str = "Preview shortened — click the reference to read";

impl State {
    pub(super) fn cross_references_body(&mut self, ui: &mut Ui, tab: TabId) {
        let passage = self
            .session
            .workspace
            .tab(tab)
            .and_then(|t| t.shown_passage());
        let Some(passage) = passage else {
            if crate::components::empty_state(
                ui,
                "Enter a Bible reference (John 3:16) in the box above, or put this Tool in a \
                 Bible's Link set to follow it.",
                "Show John 3:16",
            )
            .clicked()
            {
                self.run(
                    "tab.go",
                    &serde_json::json!({ "tab": tab.0, "text": "Jn 3:16" }),
                );
            }
            return;
        };
        let Some(t) = self.tabs.get_mut(&tab) else {
            return;
        };
        if t.reference_at != Some(passage) {
            t.reference_at = Some(passage);
            t.expanded_references.clear();
        }
        let result = self.references.groups.get(
            &self.session.library,
            passage,
            cross_references::library_references,
        );
        let groups = match result {
            None => {
                crate::components::loading_state(ui, "Loading Cross-references…");
                return;
            }
            Some(Err(e)) => {
                if crate::components::error_state(ui, "Cross-references could not be loaded.", &e) {
                    self.retry_failed();
                }
                return;
            }
            Some(Ok(groups)) => groups,
        };
        if groups.is_empty() {
            // #135: say what is missing and offer the way to get it.
            let empty = self.session.guide_empty_state(
                &obs_model::Key::Passage(passage),
                obs_engine::GuideSection::CrossReferences,
            );
            if let Some((id, params)) = self.missing_resource_ui(ui, empty.message, &empty.missing)
            {
                self.run(id, &params);
            }
            return;
        }
        let mut navigate = None;
        egui::ScrollArea::vertical()
            .id_salt(("cross-references", tab, passage))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                navigate = self.reference_groups(ui, tab, &groups);
            });
        if let Some(passage) = navigate {
            self.reference_navigate(
                tab,
                passage,
                ui.input(|i| i.modifiers.command || i.modifiers.ctrl),
            );
        }
    }

    /// Cross-references grouped by source Verse: the top [`TOP_REFERENCES`] targets of each
    /// (Show all / Show less per Verse), each with its hover popup and a one-line preview
    /// from the ★ Bible. Shared by the Cross-references Tool and the Passage Guide; returns
    /// the target clicked this frame.
    pub(super) fn reference_groups(
        &mut self,
        ui: &mut Ui,
        tab: TabId,
        groups: &[ReferenceGroup],
    ) -> Option<Passage> {
        let mut navigate = None;
        for group in groups {
            ui.strong(format_passage(
                Passage::verse(group.verse),
                &Standard,
                RefStyle::Short,
            ));
            let expanded = self
                .tabs
                .get(&tab)
                .is_some_and(|t| t.expanded_references.contains(&group.verse));
            let count = if expanded {
                group.rows.len()
            } else {
                group.rows.len().min(TOP_REFERENCES)
            };
            for row in &group.rows[..count] {
                let label = format_passage(row.target, &Standard, RefStyle::Short);
                let r = crate::components::link(ui, label)
                    .on_hover_text(format!("{} · {} votes", row.source_title, row.votes));
                if r.clicked() {
                    navigate = Some(row.target);
                }
                if r.hovered() {
                    self.reference_popup(ui, &[vec![row.target].into()]);
                }
                self.preview(ui, Passage::verse(row.target.start()), true);
            }
            if group.rows.len() > TOP_REFERENCES
                && ui
                    .button(if expanded { "Show less" } else { "Show all" })
                    .clicked()
                && let Some(t) = self.tabs.get_mut(&tab)
            {
                if expanded {
                    t.expanded_references.remove(&group.verse);
                } else {
                    t.expanded_references.insert(group.verse);
                }
            }
            ui.separator();
        }
        navigate
    }

    /// Resource text is always drawn with the glyph atlas. A cache miss only submits work;
    /// it never shapes, lays out or reads SQLite on the UI thread. A shortened full preview
    /// says so under it.
    pub(super) fn preview(&mut self, ui: &mut Ui, passage: Passage, one_line: bool) {
        if self.preview_body(ui, passage, one_line) {
            ui.small(PREVIEW_SHORTENED);
        }
    }

    /// Draw a Passage's preview; true when a full (not `one_line`) preview left text out, so
    /// the caller says so once (#308).
    fn preview_body(&mut self, ui: &mut Ui, passage: Passage, one_line: bool) -> bool {
        let width = ui.available_width().max(size::TEXT_MIN);
        let height = self.session.text.size * scale::LINE;
        if one_line
            && !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, vec2(width, height)))
        {
            ui.allocate_space(vec2(width, height));
            return false;
        }
        let cache = Arc::clone(&self.references.preview_text);
        let preview = match self.references.previews.get(
            &self.session.library,
            passage,
            move |library, passage| {
                let mut cache = cache.lock().unwrap_or_else(|p| p.into_inner());
                cross_references::preferred_preview_cached(library, passage, &mut cache)
            },
        ) {
            None => {
                ui.allocate_space(vec2(width, height));
                ui.ctx().request_repaint();
                return false;
            }
            Some(Err(e)) => {
                // A row of a list: the plain message, the error itself on hover (#223).
                let no_bible = (self.session.library)
                    .of_type(obs_model::ResourceType::Bible)
                    .next()
                    .is_none();
                if no_bible {
                    ui.label(crate::components::hint_text(
                        "Add a Bible to your library to see previews.",
                    ));
                } else {
                    ui.label(
                        egui::RichText::new("The preview could not be read.")
                            .small()
                            .color(crate::theme::c().warn),
                    )
                    .on_hover_text(e);
                }
                return false;
            }
            Some(Ok(preview)) => preview,
        };
        if !one_line {
            crate::icons::label(
                ui,
                crate::icons::Icon::StarFilled,
                crate::theme::c().gilt,
                &preview.abbreviation,
            )
            .on_hover_text("The first Bible in your Preferred order");
        }
        let laid = self.references.snippets.get(
            &preview.text,
            ColorRole::Ink,
            preview.direction == Direction::Rtl,
            width,
            &self.session.text,
        );
        let Some(laid) = laid else {
            ui.allocate_space(vec2(width, height));
            ui.ctx().request_repaint();
            return false;
        };
        let height = if one_line {
            laid.lines.first().map_or(height, |line| line.bottom)
        } else {
            whole_lines_height(
                laid.height,
                laid.lines.iter().map(|line| line.bottom),
                size::POPOVER,
            )
        };
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &preview.text));
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, 0.0, self.palette.page);
        self.atlas.paint(&painter, &laid, rect.min, &self.palette);
        !one_line && (preview.truncated || laid.height > height)
    }

    pub(super) fn reference_message_popup(&self, ui: &Ui, message: &str) {
        egui::Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            ui.scope_id().with("scripture-preview"),
            egui::PopupAnchor::Pointer,
        )
        .show(|ui| {
            ui.label(message);
        });
    }

    pub(super) fn reference_popup(&mut self, ui: &Ui, passages: &[PassageList]) {
        egui::Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            ui.scope_id().with("scripture-preview"),
            egui::PopupAnchor::Pointer,
        )
        .show(|ui| {
            ui.set_width(size::POPOVER);
            // Bound work even when one written target maps to many disjoint Passages.
            for target in passages.iter().take(3) {
                let mut remaining = cross_references::PREVIEW_VERSES;
                // One notice per target however its preview was shortened (#308).
                let mut shortened = false;
                for passage in target {
                    if remaining == 0 {
                        shortened = true;
                        break;
                    }
                    let verses: Vec<_> = passage.verses(&Standard).take(remaining + 1).collect();
                    let count = verses.len().min(remaining);
                    let last = count.checked_sub(1).and_then(|i| verses.get(i));
                    let Some(Ok(shown)) =
                        verses.first().zip(last).map(|(s, e)| Passage::new(*s, *e))
                    else {
                        continue;
                    };
                    ui.strong(format_passage(*passage, &Standard, RefStyle::Short));
                    shortened |= self.preview_body(ui, shown, false);
                    remaining -= count;
                    if verses.len() > count {
                        shortened = true;
                        break;
                    }
                }
                if shortened {
                    ui.small(PREVIEW_SHORTENED);
                }
                if target.is_empty() {
                    ui.label("No Standard equivalent");
                }
            }
            if passages.len() > 3 {
                ui.small("More Passages in this reference");
            }
            if passages.is_empty() {
                ui.label("No Standard equivalent");
            }
        });
    }

    /// Go to a Passage clicked in Tab `opener`: its Link set goes there. Unlinked, from a Guide
    /// or Tool the most recent Bible Tab does (its Link set follows), as the app-wide "most
    /// recent Tab of that kind moves, else one opens" rule says — a new Tab per click piled up
    /// Bible Tabs (#261); from a Resource's own text a new Tab opens, leaving the text where
    /// it was. With Ctrl/Cmd (`new_tab`), or with no Bible Tab open, the ★ Bible opens there.
    pub(super) fn reference_navigate(&mut self, opener: TabId, passage: Passage, new_tab: bool) {
        let (linked, from_text) = self
            .session
            .workspace
            .tab(opener)
            .map_or((false, false), |t| {
                (
                    t.link.is_some(),
                    matches!(t.kind, obs_engine::TabKind::Resource(_)),
                )
            });
        if linked && !new_tab {
            self.session
                .workspace
                .navigate_standard(opener, passage.start());
            return;
        }
        let library = &self.session.library;
        let recent_bible = (!new_tab && !from_text)
            .then(|| {
                self.session.workspace.most_recent(|t| match &t.kind {
                    obs_engine::TabKind::Resource(id) => library.get(id).is_some_and(|e| {
                        e.manifest.resource_type == obs_model::ResourceType::Bible
                    }),
                    _ => false,
                })
            })
            .flatten();
        if let Some(bible) = recent_bible {
            self.session.workspace.focus(bible);
            self.session
                .workspace
                .navigate_standard(bible, passage.start());
            return;
        }
        let id = self
            .session
            .library
            .of_type(obs_model::ResourceType::Bible)
            .next()
            .map(|e| e.manifest.resource_id.clone());
        let Some(id) = id else {
            self.toast("Add a Bible to your library to open this Passage");
            return;
        };
        self.session.workspace.focus(opener);
        if let Some(result) = self.run("resource.open", &serde_json::json!({"id": id}))
            && let Some(id) = result["tab"].as_u64()
        {
            self.references
                .pending_navigation
                .insert(TabId(id), passage.start());
        }
    }
}
