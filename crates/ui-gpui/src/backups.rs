//! Back up & restore (#217): the egui app's `shell/backups_tab.rs`. A keyless, single-instance
//! Tab (File → Back up & restore…) to back up everything to one file, restore from a Backup
//! after a preview of what will change (a Safety backup is taken first, and Undo restore takes
//! it back), restore one of the Backups the app keeps by itself, and export everything as a
//! zip of Markdown and JSON. The work is the engine's (`obs_engine::backups`, the `data.*`
//! commands); this Tab asks where with the system's file dialogs, never waited for on the UI
//! thread. The Backups the app keeps are read from their folder when the Tab is first drawn
//! and after each change it makes, not in every frame.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AsyncApp, Context, Div, FontWeight, PathPromptOptions, Render, Role,
    ScrollHandle, SharedString, WeakEntity, Window, div, px,
};
use obs_engine::backups::{BackupFile, ROLLING_BACKUPS, SAFETY_BACKUPS};
use obs_engine::{BACKUPS_TITLE, RestorePreview, Session, TabId};
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::theme::{self, Look};
use crate::tokens::{rgba, size, space};

/// The Tab's buttons, as the egui Tab names them.
pub const BACK_UP_NOW: &str = "Back up now…";
pub const RESTORE_FROM: &str = "Restore from backup…";
pub const EXPORT_EVERYTHING: &str = "Export everything…";
pub const UNDO_RESTORE: &str = "Undo restore";
pub const RESTORE_KEPT: &str = "Restore…";

/// What a file dialog of the Tab is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataPick {
    /// Where to write a Backup (Back up now).
    BackUp,
    /// Which Backup to restore.
    Restore,
    /// Where to write the zip (Export everything).
    Export,
}

/// Asks for a file: (what for, suggested file name) → the chosen path.
pub type DataAnswer = Arc<dyn Fn(DataPick, &str) -> Option<PathBuf> + Send + Sync>;

/// How the Tab asks for a file: the system's dialogs, or (tests) an answer given in their
/// place, on a background thread as a dialog would answer.
#[derive(Clone, Default)]
pub enum DataDialog {
    #[default]
    System,
    Answer(DataAnswer),
}

impl Shell {
    /// Answer Back up & restore's file dialogs with `answer` instead of the system's.
    pub fn set_data_dialog(&mut self, answer: DataAnswer) {
        self.tool_views.data_dialog = DataDialog::Answer(answer);
    }

    /// A file dialog answered `path` (the egui `poll_data_dialog`): back up or export there
    /// (and say so), or the Backup to restore, to preview.
    fn data_answered(
        &mut self,
        pick: DataPick,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        let p = json!({ "path": path.to_string_lossy() });
        match pick {
            DataPick::BackUp => {
                if self.run_in(cx, "data.back_up", &p).is_some() {
                    self.show_message(format!("Backed up everything to {}", path.display()), cx);
                }
            }
            DataPick::Restore => return Some(path),
            DataPick::Export => {
                if let Some(out) = self.run_in(cx, "data.export", &p) {
                    let n = out["files"].as_array().map_or(0, Vec::len);
                    self.show_message(format!("Exported {n} files to {}", path.display()), cx);
                }
            }
        }
        None
    }

    /// A file dialog answered after its Tab closed: it lands all the same, as egui's answer
    /// lands in its State. A Backup to restore is previewed when the Tab opens next.
    fn data_answered_closed(
        &mut self,
        pick: DataPick,
        answer: Result<Option<PathBuf>, String>,
        cx: &mut Context<Self>,
    ) {
        match answer {
            Ok(Some(path)) => {
                if let Some(path) = self.data_answered(pick, path, cx) {
                    self.tool_views.data_restore = Some(path);
                }
            }
            Ok(None) => {}
            Err(e) => self.show_message(e, cx),
        }
    }

    /// The preview of the Backup chosen to restore after its Tab closed, for the Tab opening
    /// now.
    pub(crate) fn take_data_restore(&mut self) -> Option<Result<RestorePreview, String>> {
        let path = self.tool_views.data_restore.take()?;
        Some(previewed(&self.session, &path))
    }
}

/// What restoring the Backup at `path` would change, or why it cannot be restored.
fn previewed(session: &Session, path: &Path) -> Result<RestorePreview, String> {
    (session.restore_preview(path))
        .map_err(|e| format!("{} cannot be restored: {e}", file_name(path)))
}

/// Act on a file dialog's answer in its Tab's view, or in the Shell when the Tab has closed.
fn land(
    view: &WeakEntity<BackupsView>,
    shell: &WeakEntity<Shell>,
    pick: DataPick,
    answer: Result<Option<PathBuf>, String>,
    cx: &mut AsyncApp,
) {
    let mut answer = Some(answer);
    let _ = view.update(cx, |v, cx| {
        if let Some(a) = answer.take() {
            v.answered(pick, a, cx);
        }
    });
    if let Some(answer) = answer {
        let _ = shell.update(cx, |s, cx| s.data_answered_closed(pick, answer, cx));
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// The Back up & restore Tab's page (one per Tab).
pub struct BackupsView {
    shell: WeakEntity<Shell>,
    tab: TabId,
    /// A file dialog is open: its buttons wait for it.
    waiting: bool,
    /// The restore being previewed: what will change, or why the file cannot be restored.
    preview: Option<Result<RestorePreview, String>>,
    /// The Backups the app keeps, each with when it was taken (read from their folder once,
    /// and again after a change; `None`: to read).
    kept: Option<Vec<(BackupFile, String)>>,
    /// The restore the kept list was read after (another restore reads it again).
    kept_after: Option<PathBuf>,
    scroll: ScrollHandle,
}

impl BackupsView {
    /// The view of Tab `tab`, showing `preview` (a Backup chosen to restore after the Tab last
    /// closed).
    pub fn new(
        shell: WeakEntity<Shell>,
        tab: TabId,
        preview: Option<Result<RestorePreview, String>>,
        _: &mut Context<Self>,
    ) -> Self {
        Self {
            shell,
            tab,
            waiting: false,
            preview,
            kept: None,
            kept_after: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// Whether a file dialog of the Tab is open.
    pub fn dialog_waiting(&self) -> bool {
        self.waiting
    }

    /// Run `id` with `params` in the Shell now (in an event's handler); its result. The kept
    /// Backups are read again.
    fn run_now(
        &mut self,
        cx: &mut App,
        id: &str,
        params: serde_json::Value,
    ) -> Option<serde_json::Value> {
        self.kept = None;
        let shell = self.shell.upgrade()?;
        shell.update(cx, |s, cx| s.run_in(cx, id, &params))
    }

    fn toast(&self, message: String, cx: &mut App) {
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |s, cx| s.show_message(message, cx));
        }
    }

    /// Show what restoring the Backup at `path` would change.
    fn preview_restore(&mut self, path: &Path, cx: &mut App) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        self.preview = Some(previewed(shell.read(cx).session(), path));
    }

    /// Ask for a file (`pick`, with the suggested `name`), never waiting on the UI thread; act
    /// on the answer when it comes.
    fn ask(&mut self, pick: DataPick, name: String, cx: &mut Context<Self>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let dialog = shell.read(cx).tool_views.data_dialog.clone();
        let shell = self.shell.clone();
        self.waiting = true;
        cx.notify();
        match dialog {
            DataDialog::Answer(answer) => {
                let task = cx.background_spawn(async move { answer(pick, &name) });
                cx.spawn(async move |this, cx| {
                    let path = task.await;
                    land(&this, &shell, pick, Ok(path), cx);
                })
                .detach();
            }
            DataDialog::System => {
                let chosen = match pick {
                    DataPick::Restore => {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some("Restore from backup".into()),
                        });
                        cx.spawn(async move |_, _: &mut AsyncApp| match rx.await {
                            Ok(Ok(paths)) => Ok(paths.and_then(|p| p.into_iter().next())),
                            Ok(Err(e)) => Err(format!("Could not open the file dialog: {e}")),
                            Err(_) => Err("The file dialog closed unexpectedly".into()),
                        })
                    }
                    DataPick::BackUp | DataPick::Export => {
                        let dir =
                            crate::search::export_folder(cfg!(windows), |k| std::env::var_os(k));
                        let rx = cx.prompt_for_new_path(&dir, Some(&name));
                        cx.spawn(async move |_, _: &mut AsyncApp| match rx.await {
                            Ok(Ok(path)) => Ok(path),
                            Ok(Err(e)) => Err(format!("Could not open the file dialog: {e}")),
                            Err(_) => Err("The file dialog closed unexpectedly".into()),
                        })
                    }
                };
                cx.spawn(async move |this, cx| {
                    let answer = chosen.await;
                    land(&this, &shell, pick, answer, cx);
                })
                .detach();
            }
        }
    }

    /// A file dialog answered: back up, preview the restore, or export (the egui
    /// `poll_data_dialog`).
    fn answered(
        &mut self,
        pick: DataPick,
        answer: Result<Option<PathBuf>, String>,
        cx: &mut Context<Self>,
    ) {
        self.waiting = false;
        cx.notify();
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(e) => {
                self.toast(e, cx);
                return;
            }
        };
        self.kept = None;
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        if let Some(path) = shell.update(cx, |s, cx| s.data_answered(pick, path, cx)) {
            self.preview_restore(&path, cx);
        }
    }

    /// The preview of a restore, with Restore and Cancel.
    fn preview_panel(&self, look: &Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let preview = self.preview.as_ref()?;
        let ch = look.chrome;
        let card = components::card(look)
            .id("restore-preview")
            .role(Role::Group);
        Some(match preview {
            Err(why) => card
                .aria_label(SharedString::from(why.clone()))
                .child(
                    div()
                        .text_color(rgba(ch.warn))
                        .child(why.clone())
                        .test_text(why.clone()),
                )
                .child(div().flex().child(
                    components::button("restore-preview-close", "Close", look).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.preview = None;
                            cx.notify();
                        }),
                    ),
                ))
                .into_any_element(),
            Ok(p) => {
                let title = format!("Restore {}?", file_name(&p.path));
                let mut card = card
                    .aria_label(SharedString::from(title.clone()))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(ch.ink))
                            .child(title.clone())
                            .test_text(title),
                    )
                    .child(muted(
                        "Everything below is replaced with what the backup holds.",
                        look,
                    ));
                if p.older_format {
                    card = card.child(muted(
                        "This backup was made by an older version of the app; it is upgraded as \
                         it is restored.",
                        look,
                    ));
                }
                let cell = |t: String, bold: bool, w: f32| {
                    div()
                        .w(px(w))
                        .when(bold, |d| {
                            d.font_weight(FontWeight::BOLD).text_color(rgba(ch.ink))
                        })
                        .child(t.clone())
                        .test_text(t)
                };
                let (first, other) = (look.pt(size::FIELD), look.pt(size::FIELD_NARROW));
                let mut grid = div()
                    .id("restore-preview-table")
                    .role(Role::Table)
                    .aria_label("What will change")
                    .flex()
                    .flex_col()
                    .gap(px(look.pt(space::XS)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .child(cell(String::new(), false, first))
                            .child(cell("Now".into(), true, other))
                            .child(cell("After restoring".into(), true, other)),
                    );
                for (i, l) in p.lines.iter().enumerate() {
                    grid = grid.child(
                        div()
                            .flex()
                            .flex_row()
                            .when(i % 2 == 0, |d| d.bg(rgba(ch.hover)))
                            .child(cell(l.what.to_string(), false, first))
                            .child(cell(l.now.to_string(), false, other))
                            .child(cell(l.after.to_string(), l.after != l.now, other)),
                    );
                }
                card = card.child(grid);
                // What comes back and what goes, by name.
                for l in p.lines.iter().filter(|l| !l.detail.is_empty()) {
                    let t = format!("{}: {}", l.what, l.detail);
                    card = card.child(div().child(t.clone()).test_text(t));
                }
                if !p.changes_anything() {
                    card = card.child(muted(
                        "The counts match your data now; the text of Notes and settings may \
                         still differ.",
                        look,
                    ));
                }
                card.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(look.pt(space::S)))
                        .child(
                            components::button("restore-preview-restore", "Restore", look)
                                .on_click(cx.listener(|v, _, _, cx| v.restore(cx))),
                        )
                        .child(
                            components::button("restore-preview-cancel", "Cancel", look).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.preview = None;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .into_any_element()
            }
        })
    }

    /// Restore the Backup previewed (`data.restore`).
    fn restore(&mut self, cx: &mut Context<Self>) {
        let Some(Ok(p)) = self.preview.take() else {
            return;
        };
        let path = p.path.to_string_lossy().into_owned();
        if self
            .run_now(cx, "data.restore", json!({ "path": path }))
            .is_some()
        {
            self.toast(
                format!(
                    "Restored from {}. Undo restore takes it back.",
                    file_name(&p.path)
                ),
                cx,
            );
        }
        cx.notify();
    }

    /// The Backups the app keeps, each with when it was taken: read once, and again after a
    /// change (a restore made anywhere, or one of this Tab's).
    fn kept(&mut self, cx: &App) -> Vec<(BackupFile, String)> {
        let Some(shell) = self.shell.upgrade() else {
            return Vec::new();
        };
        let s = shell.read(cx).session();
        let after = s.last_restore().map(|r| r.safety.clone());
        if self.kept_after != after {
            self.kept = None;
            self.kept_after = after;
        }
        self.kept
            .get_or_insert_with(|| {
                (s.kept_backups().into_iter())
                    .map(|b| {
                        let time = s.backup_time(&b);
                        (b, time)
                    })
                    .collect()
            })
            .clone()
    }

    fn content(&mut self, look: &Look, cx: &mut Context<Self>) -> Div {
        let ch = look.chrome;
        let Some(shell) = self.shell.upgrade() else {
            return div();
        };
        let (has_user, last) = {
            let s = shell.read(cx).session();
            (s.user.is_some(), s.last_restore().cloned())
        };
        let busy = self.waiting;
        let enabled = has_user && !busy;
        let action = |id: &'static str, label: &'static str, on: bool| {
            components::button(id, label, look)
                .disabled(!on)
                .when(!on, |b| b.opacity(0.4))
        };
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::S)))
            .max_w(px(look.pt(size::PAGE_MAX)))
            .child(components::title(BACKUPS_TITLE, look).test_support())
            .child(muted(
                "Your Notes, Highlights, Notebooks, Layouts, Reading plans, Favorites, History \
                 and settings are kept on this computer in your User database.",
                look,
            ));
        if !has_user {
            let t = "Your User database is not open, so there is nothing to back up or restore.";
            out = out.child(div().text_color(rgba(ch.warn)).child(t).test_text(t));
        }
        out = out
            .child(gap(look))
            .child(components::section_header("Back up", look).test_support())
            .child(muted(
                "One file holding everything, to keep somewhere safe or move to another computer.",
                look,
            ))
            .child(
                div()
                    .flex()
                    .child(
                        action("back-up-now", BACK_UP_NOW, enabled).on_click(cx.listener(
                            |v, _, _, cx| {
                                let name = (v.shell.upgrade())
                                    .map(|s| s.read(cx).session().backup_file_name())
                                    .unwrap_or_default();
                                v.ask(DataPick::BackUp, name, cx);
                            },
                        )),
                    ),
            )
            .child(gap(look))
            .child(components::section_header("Restore", look).test_support())
            .child(muted(
                "Replaces all your data with a backup's, after showing what will change. A \
                 safety backup of your data as it is now is taken first, so a restore can be \
                 undone.",
                look,
            ))
            .child(div().flex().child(
                action("restore-from", RESTORE_FROM, enabled).on_click(
                    cx.listener(|v, _, _, cx| v.ask(DataPick::Restore, String::new(), cx)),
                ),
            ));
        if let Some(last) = last {
            let t = format!(
                "Restored from {}. A safety backup was taken first.",
                file_name(&last.from)
            );
            out = out.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(div().child(t.clone()).test_text(t))
                    .child(
                        components::button("undo-restore", UNDO_RESTORE, look).on_click(
                            cx.listener(|v, _, _, cx| {
                                if v.run_now(cx, "data.undo_restore", json!({})).is_some() {
                                    v.toast(
                                        "Restore undone: your data is back as it was before it"
                                            .into(),
                                        cx,
                                    );
                                }
                            }),
                        ),
                    ),
            );
        }
        out = out.children(self.preview_panel(look, cx));
        out = out
            .child(gap(look))
            .child(components::section_header("Automatic backups", look).test_support())
            .child(muted(
                format!(
                    "The app backs up your data each time it starts (keeping the last \
                     {ROLLING_BACKUPS}) and before every restore (keeping the last \
                     {SAFETY_BACKUPS})."
                ),
                look,
            ));
        let kept = self.kept(cx);
        if kept.is_empty() {
            out = out.child(muted("None yet.", look));
        }
        // Restore… first on each row, so a narrow Panel never cuts it off.
        for (i, (b, time)) in kept.into_iter().enumerate() {
            let path = b.path.clone();
            out = out.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(
                        components::button(("restore-kept", i), RESTORE_KEPT, look)
                            .disabled(busy)
                            .with_tip(b.path.display().to_string())
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.preview_restore(&path, cx);
                                cx.notify();
                            })),
                    )
                    .child(div().child(time.clone()).test_text(time))
                    .child(muted(b.kind.label(), look)),
            );
        }
        out.child(gap(look))
            .child(components::section_header("Export everything", look).test_support())
            .child(muted(
                "A zip of your Notes as Markdown, one file per Notebook, and everything else as \
                 JSON, to read or keep elsewhere. The app cannot restore from it: use a backup \
                 for that.",
                look,
            ))
            .child(div().flex().child(
                action("export-everything", EXPORT_EVERYTHING, enabled).on_click(cx.listener(
                    |v, _, _, cx| {
                        let name = (v.shell.upgrade())
                            .map(|s| s.read(cx).session().data_export_file_name())
                            .unwrap_or_default();
                        v.ask(DataPick::Export, name, cx);
                    },
                )),
            ))
    }
}

impl Render for BackupsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let content = self.content(&look, cx);
        components::page(&look)
            .id(("backups", self.tab.0))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(content)
    }
}

fn gap(look: &Look) -> Div {
    div().h(px(look.pt(space::XL)))
}

fn muted(t: impl Into<SharedString>, look: &Look) -> impl IntoElement {
    let t: SharedString = t.into();
    div()
        .text_color(rgba(look.chrome.muted))
        .child(t.clone())
        .test_text(t)
}
