//! The views of the Tabs #397 brings (Favorites, History, Reading plans, the User guide, Back
//! up & restore) and the Notes Tool (#395), one per Tab from its opening to its closing (their header boxes filter by
//! [`Shell::tab_filter`]). Each view is an entity of its own, so its menus, fields and scroll positions
//! last across frames; one whose text fields belong to a window makes them again in the
//! window that draws it (a Tab floated or docked, #388).

use std::collections::BTreeMap;

use gpui_kit::{AnyView, AppContext as _, Context};
use obs_engine::{TabId, TabKind, Tool};

use crate::Shell;

/// The views of #397's Tabs, and the state of Back up & restore's dialogs and Report a problem.
#[derive(Default)]
pub struct ToolViews {
    views: BTreeMap<TabId, AnyView>,
    /// How Back up & restore asks for a file (#217).
    pub(crate) data_dialog: crate::backups::DataDialog,
    /// The Backup a file dialog chose to restore after its Tab closed: previewed when Back up
    /// & restore opens next.
    pub(crate) data_restore: Option<std::path::PathBuf>,
    /// Report a problem's window, and the file dialog and file managers it waits for (#219,
    /// #249).
    pub(crate) report: crate::report_problem::ReportUi,
}

/// Which of #397's views shows Tab kind `kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Favorites,
    History,
    ReadingPlans,
    UserGuide,
    Backups,
    /// The Notes Tool (#395).
    Notes,
}

fn kind_of(kind: &TabKind) -> Option<Kind> {
    Some(match kind {
        TabKind::Tool(Tool::Favorites) => Kind::Favorites,
        TabKind::Tool(Tool::History) => Kind::History,
        TabKind::Tool(Tool::ReadingPlans) => Kind::ReadingPlans,
        TabKind::UserGuide => Kind::UserGuide,
        TabKind::Backups => Kind::Backups,
        TabKind::Tool(Tool::Notes) => Kind::Notes,
        _ => return None,
    })
}

impl Shell {
    /// The view of Tab `tab`, when it is one of #397's.
    pub fn tool_view(&self, tab: TabId) -> Option<&AnyView> {
        self.tool_views.views.get(&tab)
    }

    /// Make a view for each of #397's Tabs that has none, and drop those of closed Tabs. Run
    /// with [`Shell::sync_search_tools`], wherever the Tabs are made ready to draw.
    pub(crate) fn sync_tool_views(&mut self, cx: &mut Context<Self>) {
        let tabs: Vec<(TabId, Kind)> = (self.session.workspace.tabs())
            .filter_map(|t| Some((t.id, kind_of(&t.kind)?)))
            .collect();
        self.tool_views
            .views
            .retain(|t, _| tabs.iter().any(|(k, _)| k == t));
        for (tab, kind) in tabs {
            if self.tool_views.views.contains_key(&tab) {
                continue;
            }
            let shell = cx.weak_entity();
            let view: AnyView = match kind {
                Kind::Favorites | Kind::History => cx
                    .new(|cx| {
                        crate::favorites::PlacesView::new(shell, tab, kind == Kind::History, cx)
                    })
                    .into(),
                Kind::ReadingPlans => cx
                    .new(|cx| crate::reading_plans::PlansView::new(shell, tab, cx))
                    .into(),
                Kind::UserGuide => cx
                    .new(|cx| crate::user_guide::GuideView::new(shell, tab, cx))
                    .into(),
                Kind::Backups => {
                    let preview = self.take_data_restore();
                    cx.new(|cx| crate::backups::BackupsView::new(shell, tab, preview, cx))
                        .into()
                }
                Kind::Notes => {
                    let view = cx.new(|cx| crate::notes::NotesView::new(shell, tab, cx));
                    self.notes.view = Some(view.downgrade());
                    view.into()
                }
            };
            self.tool_views.views.insert(tab, view);
        }
    }
}
