//! Library search through the normal Search Tool, ending at the first complete result paint.

use std::time::{Duration, Instant};

use gpui_kit::{App, Entity, Window};
use obs_engine::TabId;
use obs_engine::library_search::LIBRARY_TYPES;
use serde_json::json;

use crate::Shell;

#[derive(Debug)]
pub struct LibrarySearchReport {
    pub query: String,
    pub elapsed: Duration,
    pub resources: usize,
    pub hits: usize,
}

pub(super) struct LibrarySearchRun {
    tab: TabId,
    query: String,
    resources: usize,
    started: Instant,
}

impl LibrarySearchRun {
    pub(super) fn start(
        shell: &Entity<Shell>,
        query: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self, String> {
        let session = shell.read(cx).session();
        let resources = session
            .library
            .entries()
            .iter()
            .filter(|entry| LIBRARY_TYPES.contains(&entry.manifest.resource_type))
            .count();
        if resources == 0 {
            return Err("scale Library search requires searchable resources".into());
        }
        let bible = super::preferred_bible_tab(session)?;
        let started = Instant::now();
        let tab = shell.update(cx, |s, cx| {
            // Split the Bible's Panel: one split off the Library and Get Resources leaves the
            // results list no height.
            s.session_mut().workspace.focus(bible);
            let result = s
                .run(
                    "search.run",
                    &json!({
                        "text": query,
                        "mode": "library",
                        "resources": "commentary,lexicon,dictionary",
                        "split": true,
                    }),
                )
                .ok_or("could not start scale Library search")?;
            s.apply_effects(window, cx);
            result["tab"]
                .as_u64()
                .map(TabId)
                .ok_or("scale Library search did not open a Tab")
        })?;
        Ok(Self {
            tab,
            query: query.to_owned(),
            resources,
            started,
        })
    }

    /// What the Search Tab showed when its results never painted, for the timeout's message.
    pub(super) fn timeout(&self, shell: &Shell, cx: &App) -> String {
        let shown = shell
            .dock_shown_tabs(cx)
            .is_some_and(|tabs| tabs.contains(&self.tab));
        let search = shell.session().search_tab(self.tab);
        let list = shell.search_tool(self.tab).map(|tool| {
            let list = &tool.read(cx).list;
            (list.bounds.size, list.last.drawn, list.last.placeholders)
        });
        format!(
            "scale Library search did not paint complete results: tab {:?}, visible={shown}, \
             running={:?}, rows={:?}, list (size, drawn, placeholders)={list:?}",
            self.tab,
            search.map(|s| s.running),
            search.and_then(|s| s.library_results.as_ref().map(|r| r.rows.len())),
        )
    }

    pub(super) fn result(
        &mut self,
        shell: &Shell,
        cx: &App,
    ) -> Result<Option<LibrarySearchReport>, String> {
        let search = shell
            .session()
            .search_tab(self.tab)
            .ok_or("scale Library search Tab disappeared")?;
        if let Some(error) = &search.error {
            return Err(format!("scale Library search: {}", error.message));
        }
        if search.running {
            return Ok(None);
        }
        let Some(results) = &search.library_results else {
            return Ok(None);
        };
        if results.query != self.query
            || results.searched != self.resources
            || results.rows.is_empty()
        {
            return Err(format!(
                "unexpected scale Library search results: query {:?}, searched {}/{}, {} hits",
                results.query,
                results.searched,
                self.resources,
                results.rows.len()
            ));
        }
        let elapsed = shell
            .search_tool(self.tab)
            .and_then(|tool| tool.read(cx).list.library_painted.get())
            .filter(|(generation, _)| *generation == search.generation())
            .and_then(|(_, at)| at.checked_duration_since(self.started));
        Ok(elapsed.map(|elapsed| LibrarySearchReport {
            query: self.query.clone(),
            elapsed,
            resources: results.searched,
            hits: results.rows.len(),
        }))
    }
}
