//! The Cross-references Tool (#51, #468), as the egui Shell's `references.rs`
//! (`cross_references_body`) draws it: the library's Cross-references from the Passage the Tab
//! shows, grouped by source Verse, the top targets of each (Show all / Show less), each a link
//! with the ★ Bible's first line under it. The groups are read on a worker
//! ([`crate::tool_queries`]), the one-line previews too ([`crate::references::PassagePreviews`]);
//! the groups are drawn by the Passage Guide's Cross-references section
//! ([`Shell::reference_groups`]), as egui's Tool and Guide share `reference_groups`.
//!
//! With no Passage, the hint and Show John 3:16; while the groups are read, Loading
//! Cross-references…; their error, with Retry and Details; none, the missing-resource state
//! (`Session::guide_empty_state` for the Cross-references section). A link's click moves the
//! Tool's Link set there (unlinked: the most recent Bible Tab; Ctrl/Cmd: a new Tab,
//! `Shell::reference_navigate`), and the Tool follows its Link set as every Tab does.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use obs_engine::{GuideSection, TabId};
use obs_model::Key;
use serde_json::json;

use crate::Shell;
use crate::atlas::{tool_frame, tool_hint};
use crate::guide::{loading, measure};
use crate::theme::Look;

/// The Tool's text with no Passage yet (the egui `cross_references_body`'s).
pub const EMPTY_HINT: &str = "Enter a Bible reference (John 3:16) in the box above, or put this \
                              Tool in a Bible's Link set to follow it.";
/// Its example's button.
pub const SHOW_EXAMPLE: &str = "Show John 3:16";
/// The loading state's line.
pub const LOADING: &str = "Loading Cross-references…";
/// The error state's message.
pub const LOAD_FAILED: &str = "Cross-references could not be loaded.";

impl Shell {
    /// The Cross-references Tab's page: its hint with no Passage, the groups' loading and
    /// error states, the missing-resource state when the library has none for the Passage,
    /// else the groups, scrolled.
    pub(crate) fn cross_references_content(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scroll = self.tab_page(tab).scroll.clone();
        scroll.begin(window, cx);
        let passage = (self.session.workspace.tab(tab)).and_then(|t| t.shown_passage());
        let Some(passage) = passage else {
            let run = ("tab.go", json!({ "tab": tab.0, "text": "Jn 3:16" }));
            return tool_hint(tab, EMPTY_HINT, SHOW_EXAMPLE, run, look, cx);
        };
        // Another Passage starts the groups' Show all again (the egui `reference_at`), and its
        // list where it was left, else at its top: egui's scroll area is the Passage's own
        // (`id_salt(("cross-references", tab, passage))`), its place kept for the session.
        let key = Key::Passage(passage);
        let page = self.tab_page(tab);
        if page.key_for.as_ref() != Some(&key) {
            let left = match page.key_for {
                Some(Key::Passage(left)) => Some(left),
                _ => None,
            };
            (page.passage_scroll).shows(left, passage, &page.scroll.handle);
        }
        page.show_key(&key);
        let threaded = self.session.jobs().is_threaded();
        let got = (self.tool_queries).cross_references(&self.session.library, passage, threaded);
        let groups = match got {
            None => {
                window.request_animation_frame();
                return tool_frame(look)
                    .child(loading(LOADING.to_string(), look))
                    .into_any_element();
            }
            Some(Err(e)) => {
                let state = self.error_state(tab, LOAD_FAILED, &e, look, cx);
                return tool_frame(look).child(state).into_any_element();
            }
            Some(Ok(groups)) => groups,
        };
        if groups.is_empty() {
            // #135: say what is missing and offer the way to get it.
            let empty = (self.session).guide_empty_state(&key, GuideSection::CrossReferences);
            let state = self.missing_resource(tab, empty.message, &empty.missing, look, cx);
            return tool_frame(look).child(state).into_any_element();
        }
        let page = self.tab_page(tab);
        page.passage_scroll.restore(&page.scroll.handle);
        let width = std::rc::Rc::clone(&self.tab_page(tab).width);
        let rows = self.reference_groups(tab, &groups, look, window, cx);
        let body = self
            .page_scroll(("cross-references-scroll", tab.0), &scroll, cx)
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(rows)
            .child(scroll.follow())
            .child(scroll.bar(("cross-references-bar", tab.0), look));
        tool_frame(look)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(body)
                    .child(measure(width)),
            )
            .into_any_element()
    }

    /// The source Verses whose Cross-references show every target in Tab `tab` (Show all; the
    /// egui `expanded_references`; tests).
    pub fn expanded_references(&self, tab: TabId) -> Vec<obs_scripture::Verse> {
        (self.tab_pages.get(&tab))
            .map(|p| p.expanded_references.iter().copied().collect())
            .unwrap_or_default()
    }
}
