//! Passage Guide timing ends at paint of the requested passage with its sections ready.

use std::time::{Duration, Instant};

use gpui_kit::{App, Entity, Window};
use obs_engine::{Guide, SectionStatus, TabId, TabKind};
use obs_scripture::{Book, Passage, Verse};
use serde_json::json;

use crate::Shell;

#[derive(Clone, Debug)]
pub(crate) struct GuidePaint {
    passage: Passage,
    pending: usize,
    failed: Option<String>,
    populated: usize,
    pub(crate) at: Instant,
}

impl GuidePaint {
    pub(crate) fn new(passage: Passage) -> Self {
        Self {
            passage,
            pending: 0,
            failed: None,
            populated: 0,
            at: Instant::now(),
        }
    }

    pub(crate) fn section(&mut self, status: &SectionStatus) {
        match status {
            SectionStatus::Loading => self.pending += 1,
            SectionStatus::Failed(error) => self.failed = Some(error.clone()),
            SectionStatus::Ready(data) => self.populated += usize::from(!data.is_empty()),
        }
    }

    pub(crate) fn same_state(&self, other: &Self) -> bool {
        self.passage == other.passage
            && self.pending == other.pending
            && self.failed == other.failed
            && self.populated == other.populated
    }
}

#[derive(Clone, Copy)]
pub struct GuideReport {
    pub opened: Duration,
    pub moved: Duration,
}

pub(super) struct GuideRun {
    tab: TabId,
    started: Instant,
    opened: Option<Duration>,
}

impl GuideRun {
    pub(super) fn start(
        shell: &Entity<Shell>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self, String> {
        let bible = super::preferred_bible_tab(shell.read(cx).session())?;
        let started = Instant::now();
        let tab = shell.update(cx, |s, cx| {
            // Earlier tools split the other side of the Workspace. Give the Guide room
            // by splitting the Bible's panel, not the previously split Search panel.
            s.session_mut().workspace.focus(bible);
            s.run(
                "guide.passage_guide",
                &json!({"passage": "Rom 8:28", "split": true}),
            )
            .ok_or("could not open scale Passage Guide")?;
            s.apply_effects(window, cx);
            s.session()
                .workspace
                .focused()
                .filter(|&tab| {
                    s.session()
                        .workspace
                        .tab(tab)
                        .is_some_and(|tab| tab.kind == TabKind::Guide(Guide::PassageGuide))
                })
                .ok_or("scale Passage Guide did not open a Tab")
        })?;
        Ok(Self {
            tab,
            started,
            opened: None,
        })
    }

    pub(super) fn timeout(&self, shell: &Shell, cx: &App) -> String {
        let shown = shell.dock_shown_tabs(cx);
        let current = shell
            .session()
            .workspace
            .tab(self.tab)
            .and_then(|tab| tab.shown_passage());
        format!(
            "scale Passage Guide {} timed out: tab {:?}, visible={}, current={current:?}, section viewport={:?}, last paint={:?}, guides busy={}",
            if self.opened.is_some() {
                "move"
            } else {
                "open"
            },
            self.tab,
            shown.is_some_and(|tabs| tabs.contains(&self.tab)),
            shell.scale_guide_viewport(self.tab),
            shell.scale_guide_paint(self.tab),
            shell.session().guides.is_busy(),
        )
    }

    pub(super) fn step(
        &mut self,
        shell: &Entity<Shell>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Option<GuideReport>, String> {
        let target = if self.opened.is_some() {
            Verse::new(Book::Romans, 9, 1)
        } else {
            Verse::new(Book::Romans, 8, 28)
        };
        let Some(paint) = shell.read(cx).scale_guide_paint(self.tab).filter(|p| {
            p.passage.start() == target && p.passage.end() == target && p.at >= self.started
        }) else {
            return Ok(None);
        };
        if let Some(error) = paint.failed {
            return Err(format!("scale Passage Guide section failed: {error}"));
        }
        if paint.pending > 0 {
            return Ok(None);
        }
        if paint.populated == 0 {
            return Err("scale Passage Guide showed no populated sections".into());
        }
        let elapsed = paint.at.duration_since(self.started);
        if let Some(opened) = self.opened {
            return Ok(Some(GuideReport {
                opened,
                moved: elapsed,
            }));
        }
        self.opened = Some(elapsed);
        self.started = Instant::now();
        shell.update(cx, |s, cx| {
            s.run("tab.go", &json!({"tab": self.tab.0, "text": "Rom 9:1"}))
                .ok_or("could not move scale Passage Guide")?;
            s.apply_effects(window, cx);
            Ok(None)
        })
    }
}
