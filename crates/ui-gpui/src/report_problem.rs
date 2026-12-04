//! Report a problem (#219): the egui app's `shell/report_problem.rs`. At launch, a new Crash
//! report is offered; Help → Report a problem… shows the newest one, or a problem report made
//! now. The user reads the whole report here first. Nothing leaves the computer unless the
//! user copies it (Copy report) or opens GitHub's new-issue form with it (Open GitHub issue…):
//! the report is in the web address, so opening the form sends it to GitHub, and submitting
//! the issue there publishes it. The window says so before either button is clicked. Help →
//! Open log folder shows the Log folder (`obs_engine::diagnostics`).
//!
//! Save report as zip… (and Help → Save diagnostics as zip…, with the log files only, #249)
//! lists what the Diagnostics zip will hold, asks where to save it, writes exactly the files
//! it listed with `help.save_diagnostics_zip` (the log may grow meanwhile) and shows it in the
//! file manager, for the user to attach to an email or a message themselves. The file dialog
//! and the file manager are never waited for on the UI thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use gpui_kit::base::input::TextareaState;
use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, AsyncApp, ClipboardItem, Context, Div, ElementId, Entity,
    FocusHandle, FontWeight, KeyDownEvent, Role, SharedString, Window, div, px,
};
use obs_engine::diagnostics::{self, issue_url, mark_seen, problem_report};
use obs_engine::{CrashReport, ZipEntry};
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::theme::{Look, MONO_FAMILY};
use crate::tokens::{rgba, share, size, space, text};

/// Shows a folder in the system file manager. It returns once the file manager is started;
/// how that ends (it may exit with an error) comes later on the receiver, when there is one.
pub type FolderOpener = Arc<dyn Fn(&Path) -> Result<Option<FolderShown>, String> + Send + Sync>;

/// The file manager's outcome once it exits.
pub type FolderShown = Receiver<Result<(), String>>;

/// Asks where to save a Diagnostics zip: (suggested file name, suggested folder) → the path.
pub type ZipDialog = Arc<dyn Fn(&str, Option<&Path>) -> Option<PathBuf> + Send + Sync>;

/// What Report a problem's window says before Copy report and Open GitHub issue… are clicked.
pub const REVIEW_NOTE: &str = "Read the report below. Nothing has left this computer. \
     Copy report puts it on the clipboard. Open GitHub issue… sends it to GitHub inside the \
     address of the new-issue form; it becomes a public issue only if you submit the form. \
     Save report as zip… saves it with the log files in one file on this computer, for you \
     to attach to an email or a message yourself.";

/// What the zip windows say under the list of the zip's files.
pub const ZIP_NOTE: &str = "Nothing else: none of your Notes, Highlights, Workspace \
     or User database. Nothing is sent; you choose where to save it and whether to send it.";

/// The windows' titles.
pub const OFFER_TITLE: &str = "Open Bible Software closed unexpectedly";
pub const REVIEW_TITLE: &str = "Report a problem";
pub const DIAGNOSTICS_TITLE: &str = "Save diagnostics as zip";

/// How often a file manager still running is looked at, to say if it failed.
const FILE_MANAGER_POLL: Duration = Duration::from_millis(100);

/// What the window shows.
pub enum Shown {
    /// The launch offer for a new Crash report.
    Offer(CrashReport),
    /// A report to review: a Crash report, or (none) a problem report made now; `zip` is
    /// what Save report as zip… saves, the Session's list number `listed`.
    Review {
        report: Option<CrashReport>,
        text: String,
        zip: Vec<ZipEntry>,
        listed: i64,
    },
    /// Help → Save diagnostics as zip…: what the zip of the log files holds.
    Diagnostics { zip: Vec<ZipEntry>, listed: i64 },
}

impl Shown {
    pub fn title(&self) -> &'static str {
        match self {
            Shown::Offer(_) => OFFER_TITLE,
            Shown::Review { .. } => REVIEW_TITLE,
            Shown::Diagnostics { .. } => DIAGNOSTICS_TITLE,
        }
    }

    /// What its zip will hold, when it saves one.
    pub fn zip(&self) -> Option<&[ZipEntry]> {
        match self {
            Shown::Offer(_) => None,
            Shown::Review { zip, .. } | Shown::Diagnostics { zip, .. } => Some(zip),
        }
    }
}

/// What a click asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Review,
    NotNow,
    Copy,
    OpenIssue,
    OpenFolder,
    SaveZip,
    Delete,
    Close,
}

/// The Report a problem window's state across frames.
pub struct ReportUi {
    pub(crate) open_folder: FolderOpener,
    /// Shows a saved file in the file manager, selected where the system can.
    pub(crate) reveal_file: FolderOpener,
    /// Asks where to save a zip; none: GPUI's save dialog.
    pub(crate) save_dialog: Option<ZipDialog>,
    pub(crate) shown: Option<Shown>,
    /// A folder or file being shown, until its file manager exits.
    pub(crate) opening: bool,
    /// The save dialog is open.
    pub(crate) saving: bool,
    /// The window's first button takes the keyboard when the window opens.
    first: Option<FocusHandle>,
    focus_first: bool,
    /// The window's own focus: the keyboard is in it while one of its controls has it.
    container: Option<FocusHandle>,
    /// The report under review, read-only (as egui's read-only `TextEdit`): screen readers
    /// read it and the user can select it. Made in the window that shows it, for the report
    /// shown.
    text: Option<(AnyWindowHandle, Entity<TextareaState>)>,
}

impl Default for ReportUi {
    fn default() -> Self {
        Self {
            open_folder: Arc::new(system_open_folder),
            reveal_file: Arc::new(system_reveal_file),
            save_dialog: None,
            shown: None,
            opening: false,
            saving: false,
            first: None,
            focus_first: false,
            container: None,
            text: None,
        }
    }
}

/// Explorer selects the file (`/select,`); its exit code says nothing, so only starting it
/// can fail.
#[cfg(windows)]
fn system_reveal_file(path: &Path) -> Result<Option<FolderShown>, String> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map_err(|e| format!("explorer: {e}"))?;
    Ok(None)
}

/// Finder selects the file (`open -R`).
#[cfg(target_os = "macos")]
fn system_reveal_file(path: &Path) -> Result<Option<FolderShown>, String> {
    let mut finder = std::process::Command::new("open");
    finder.arg("-R").arg(path);
    run_in_turn(vec![finder])
}

/// The file manager selects the file where it offers the freedesktop `ShowItems` call
/// (Files, Dolphin, Nemo, Caja, Thunar, …); otherwise the folder opens.
#[cfg(all(unix, not(target_os = "macos")))]
fn system_reveal_file(path: &Path) -> Result<Option<FolderShown>, String> {
    let mut show_items = std::process::Command::new("dbus-send");
    show_items.args([
        "--session",
        "--print-reply",
        "--dest=org.freedesktop.FileManager1",
        "--type=method_call",
        "/org/freedesktop/FileManager1",
        "org.freedesktop.FileManager1.ShowItems",
    ]);
    show_items.arg(format!("array:string:{}", file_url(path)));
    show_items.arg("string:");
    let mut folder = std::process::Command::new("xdg-open");
    folder.arg(path.parent().unwrap_or(path));
    run_in_turn(vec![show_items, folder])
}

/// A file's `file://` address, its bytes escaped (the egui `export::file_url`).
pub fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut url = String::from(if text.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"/:-._~".contains(&b) {
            url.push(char::from(b));
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// Run `commands` one after another on a thread of their own until one succeeds; the
/// receiver gets `Ok` then, or every failure. (Windows shows a file with Explorer alone.)
#[cfg(unix)]
pub fn run_in_turn(commands: Vec<std::process::Command>) -> Result<Option<FolderShown>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("show file".into())
        .spawn(move || {
            let mut failures = Vec::new();
            for mut c in commands {
                let program = c.get_program().to_string_lossy().into_owned();
                let status = c
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                match status {
                    Ok(s) if s.success() => {
                        let _ = tx.send(Ok(()));
                        return;
                    }
                    Ok(s) => failures.push(format!("{program} failed: {s}")),
                    Err(e) => failures.push(format!("{program}: {e}")),
                }
            }
            let _ = tx.send(Err(failures.join("; ")));
        })
        .map_err(|e| format!("showing the file: {e}"))?;
    Ok(Some(rx))
}

fn system_open_folder(path: &Path) -> Result<Option<FolderShown>, String> {
    if cfg!(target_os = "windows") {
        // Explorer's exit code says nothing (it is 1 when the folder opened), so only
        // starting it can fail.
        open_folder_with("explorer", path, false)
    } else if cfg!(target_os = "macos") {
        open_folder_with("open", path, true)
    } else {
        open_folder_with("xdg-open", path, true)
    }
}

/// Start `program` on `path`; with `exit_status`, its exit is awaited on a thread of its own
/// and a failure comes on the receiver.
pub fn open_folder_with(
    program: &'static str,
    path: &Path,
    exit_status: bool,
) -> Result<Option<FolderShown>, String> {
    let mut child = std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    if !exit_status {
        return Ok(None);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("open folder".into())
        .spawn(move || {
            let outcome = match child.wait() {
                Ok(status) if status.success() => Ok(()),
                Ok(status) => Err(format!("{program} failed: {status}")),
                Err(e) => Err(format!("{program}: {e}")),
            };
            let _ = tx.send(outcome);
        })
        .map_err(|e| format!("{program}: {e}"))?;
    Ok(Some(rx))
}

/// `512 bytes`, `12 KB`, `1.2 MB`.
pub fn size_label(bytes: usize) -> String {
    match bytes {
        b if b < 1024 => format!("{b} bytes"),
        b if b < 1024 * 1024 => format!("{} KB", b.div_ceil(1024)),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// One file of a Diagnostics zip as the window lists it.
pub fn zip_line(f: &ZipEntry) -> String {
    format!("{} — {} ({})", f.name, f.about, size_label(f.text.len()))
}

/// Mark a Crash report offered, so the next launch does not offer it again.
fn seen(report: CrashReport) -> CrashReport {
    match mark_seen(&report) {
        Ok(path) => CrashReport {
            path,
            is_new: false,
            ..report
        },
        Err(e) => {
            log::warn!("could not mark a crash report seen: {e}");
            report
        }
    }
}

impl Shell {
    /// At launch: offer Report a problem for the newest Crash report, if it is new.
    pub fn offer_crash_report(&mut self) {
        if let Some(report) = (self.session.crash_reports().into_iter()).find(|r| r.is_new) {
            self.show_report(Shown::Offer(report));
        }
    }

    /// What Report a problem's window shows, while it is open.
    pub fn report_window(&self) -> Option<&Shown> {
        self.tool_views.report.shown.as_ref()
    }

    /// Show folders with `open` instead of the system's file manager.
    pub fn set_folder_opener(&mut self, open: FolderOpener) {
        self.tool_views.report.open_folder = open;
    }

    /// Show saved files with `reveal` instead of the system's file manager.
    pub fn set_file_revealer(&mut self, reveal: FolderOpener) {
        self.tool_views.report.reveal_file = reveal;
    }

    /// Ask where to save a zip with `dialog` instead of GPUI's save dialog.
    pub fn set_zip_dialog(&mut self, dialog: ZipDialog) {
        self.tool_views.report.save_dialog = Some(dialog);
    }

    /// Whether the zip's save dialog is open.
    pub fn zip_dialog_waiting(&self) -> bool {
        self.tool_views.report.saving
    }

    /// Whether a file manager showing a folder or file has yet to exit.
    pub fn folder_opening(&self) -> bool {
        self.tool_views.report.opening
    }

    fn show_report(&mut self, shown: Shown) {
        let ui = &mut self.tool_views.report;
        ui.shown = Some(shown);
        ui.focus_first = true;
        ui.text = None;
    }

    /// Help → Report a problem…: the newest Crash report, else a problem report made now.
    pub(crate) fn show_report_problem(&mut self) {
        let report = self.session.crash_reports().into_iter().next();
        self.review(report);
    }

    fn review(&mut self, report: Option<CrashReport>) {
        let report = report.map(seen);
        let text = match &report {
            Some(r) => r.text.clone(),
            None => problem_report(
                &diagnostics::recent_log_lines(60),
                diagnostics::home_dir().as_deref(),
            ),
        };
        let (listed, zip) = self.session.list_diagnostics_zip(report.as_ref());
        self.show_report(Shown::Review {
            report,
            text,
            zip,
            listed,
        });
    }

    /// Help → Save diagnostics as zip…: what the zip of the log files will hold, to save.
    pub(crate) fn show_diagnostics_zip(&mut self) {
        let (listed, zip) = self.session.list_diagnostics_zip(None);
        self.show_report(Shown::Diagnostics { zip, listed });
    }

    /// Help → Open log folder (`Effect::OpenFolder`), and the window's button.
    pub(crate) fn open_folder(&mut self, path: &Path, cx: &mut Context<Self>) {
        let opened = (self.tool_views.report.open_folder)(path);
        self.after_file_manager(path, opened, cx);
    }

    /// A file manager started (or not): a failure to start says so now; one that runs is
    /// looked at until it exits, and a failure then says so too.
    fn after_file_manager(
        &mut self,
        path: &Path,
        opened: Result<Option<FolderShown>, String>,
        cx: &mut Context<Self>,
    ) {
        match opened {
            Ok(Some(rx)) => {
                self.tool_views.report.opening = true;
                let path = path.to_path_buf();
                cx.spawn(async move |this, cx: &mut AsyncApp| {
                    let outcome = loop {
                        cx.background_executor().timer(FILE_MANAGER_POLL).await;
                        match rx.try_recv() {
                            Ok(outcome) => break outcome,
                            Err(TryRecvError::Empty) => continue,
                            Err(TryRecvError::Disconnected) => break Ok(()),
                        }
                    };
                    let _ = this.update(cx, |s, cx| {
                        s.tool_views.report.opening = false;
                        if let Err(e) = outcome {
                            s.folder_not_shown(&path, &e, cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Ok(None) => {}
            Err(e) => self.folder_not_shown(path, &e, cx),
        }
    }

    fn folder_not_shown(&mut self, path: &Path, error: &str, cx: &mut Context<Self>) {
        self.show_message(
            format!(
                "Could not show it in the file manager ({error}). It is {}",
                path.display()
            ),
            cx,
        );
    }

    /// Ask where to save the zip listed as `listed` (never waited for on the UI thread), then
    /// save it and show it in the file manager.
    fn ask_zip_path(&mut self, listed: i64, cx: &mut Context<Self>) {
        let name = self.session.diagnostics_zip_file_name();
        let folder = diagnostics::default_zip_folder();
        self.tool_views.report.saving = true;
        let answer = match self.tool_views.report.save_dialog.clone() {
            Some(dialog) => {
                let task = cx.background_spawn(async move { dialog(&name, folder.as_deref()) });
                cx.spawn(async move |_, _: &mut AsyncApp| Ok(task.await))
            }
            None => {
                let dir = folder.unwrap_or_else(|| {
                    crate::search::export_folder(cfg!(windows), |k| std::env::var_os(k))
                });
                let rx = cx.prompt_for_new_path(&dir, Some(&name));
                cx.spawn(async move |_, _: &mut AsyncApp| match rx.await {
                    Ok(Ok(path)) => Ok(path),
                    Ok(Err(e)) => Err(format!("Could not open the file dialog: {e}")),
                    Err(_) => Err("The file dialog closed unexpectedly".to_string()),
                })
            }
        };
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let answer = answer.await;
            let _ = this.update(cx, |s, cx| s.zip_path_answered(listed, answer, cx));
        })
        .detach();
        cx.notify();
    }

    /// Save the zip once the dialog answers, then show it in the file manager.
    fn zip_path_answered(
        &mut self,
        listed: i64,
        answer: Result<Option<PathBuf>, String>,
        cx: &mut Context<Self>,
    ) {
        self.tool_views.report.saving = false;
        cx.notify();
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(e) => {
                self.show_message(e, cx);
                return;
            }
        };
        // The files the window listed, as they were then.
        let p = json!({ "path": path.to_string_lossy(), "listed": listed });
        let Some(out) = self.run_in(cx, "help.save_diagnostics_zip", &p) else {
            return;
        };
        let saved = out["path"].as_str().map_or(path, PathBuf::from);
        self.show_message(
            format!(
                "Saved {}. Nothing was sent: attach it to an email or a message yourself.",
                saved.display()
            ),
            cx,
        );
        if matches!(
            self.tool_views.report.shown,
            Some(Shown::Diagnostics { .. })
        ) {
            self.tool_views.report.shown = None;
        }
        let revealed = (self.tool_views.report.reveal_file)(&saved);
        self.after_file_manager(&saved, revealed, cx);
    }

    fn report_act(&mut self, act: Act, cx: &mut Context<Self>) {
        let Some(shown) = self.tool_views.report.shown.take() else {
            return;
        };
        let keep = |s: &mut Self, shown: Shown| s.tool_views.report.shown = Some(shown);
        match (act, shown) {
            (Act::Review, Shown::Offer(report)) => self.review(Some(report)),
            (Act::NotNow, Shown::Offer(report)) => {
                seen(report);
            }
            (Act::Copy, shown @ Shown::Review { .. }) => {
                if let Shown::Review { text, .. } = &shown {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    self.show_message("Report copied: paste it where you choose".into(), cx);
                }
                keep(self, shown);
            }
            (Act::OpenIssue, shown @ Shown::Review { .. }) => {
                if let Shown::Review { text, .. } = &shown {
                    cx.open_url(&issue_url(text));
                    self.show_message(
                        "Sent to GitHub's new-issue form in your browser: it becomes public \
                         only if you submit it"
                            .into(),
                        cx,
                    );
                }
                keep(self, shown);
            }
            (
                Act::SaveZip,
                shown @ (Shown::Review { listed, .. } | Shown::Diagnostics { listed, .. }),
            ) => {
                keep(self, shown);
                self.ask_zip_path(listed, cx);
            }
            (Act::OpenFolder, shown) => {
                keep(self, shown);
                match self.session.log_dir().map(Path::to_path_buf) {
                    Some(dir) => self.open_folder(&dir, cx),
                    None => self.show_message("This app keeps no log folder".into(), cx),
                }
            }
            (
                Act::Delete,
                Shown::Review {
                    report: Some(report),
                    ..
                },
            ) => match std::fs::remove_file(&report.path) {
                Ok(()) => self.show_message("Crash report deleted".into(), cx),
                Err(e) => self.show_message(format!("Could not delete the crash report: {e}"), cx),
            },
            (Act::Close, Shown::Review { .. } | Shown::Diagnostics { .. }) => {}
            (_, shown) => keep(self, shown),
        }
        // The keyboard goes back to the window when it closes.
        if self.tool_views.report.shown.is_none()
            && let Some(root) = &self.root_focus
        {
            self.focus_after = Some(root.clone());
        }
        cx.notify();
    }

    /// The report under review as a read-only field, made in `window` (again when the report
    /// or the window changed).
    fn report_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TextareaState>> {
        let here = window.window_handle();
        let ui = &mut self.tool_views.report;
        if let Some((w, state)) = &ui.text
            && *w == here
        {
            return Some(state.clone());
        }
        let Some(Shown::Review { text, .. }) = &ui.shown else {
            return None;
        };
        let text = text.clone();
        let state = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx);
            s.set_value(text, window, cx);
            s.set_readonly(true, cx);
            s
        });
        ui.text = Some((here, state.clone()));
        Some(state)
    }

    /// The window, in the middle of the main window, while it shows something. It does not
    /// block the Workspace (as the egui window does not); Esc closes it (Not now for the
    /// offer), and its first button takes the keyboard when it opens.
    pub(crate) fn report_problem_window(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ch = look.chrome;
        let saving = self.tool_views.report.saving;
        self.tool_views.report.shown.as_ref()?;
        let first = self
            .tool_views
            .report
            .first
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let review_text = self.report_text(window, cx);
        let shown = self.tool_views.report.shown.as_ref()?;
        let button = |id: &'static str, label: &'static str, act: Act, cx: &mut Context<Self>| {
            components::button(id, label, look)
                .on_click(cx.listener(move |s, _, _, cx| s.report_act(act, cx)))
        };
        let title = shown.title();
        let escape = match shown {
            Shown::Offer(_) => Act::NotNow,
            _ => Act::Close,
        };
        let container = (self.tool_views.report.container)
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        // egui's window has Close in its title band (`Window::open`): as Esc, Not now or Close.
        let close =
            components::window_close_button("report-problem-close", format!("Close {title}"), look)
                .on_click(cx.listener(move |s, _, _, cx| s.report_act(escape, cx)));
        let mut dialog = components::dialog_with_close(title, close, look)
            .occlude()
            .max_w(px(look.pt(size::DIALOG_WIDE)))
            .on_key_down(cx.listener(move |s, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    s.report_act(escape, cx);
                    cx.stop_propagation();
                }
            }));
        let row = || {
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(look.pt(space::S)))
        };
        match shown {
            Shown::Offer(_) => {
                dialog = dialog
                    .w(px(look.pt(size::PROSE)))
                    .child(para(
                        "Last time, the app stopped because of a problem. It saved a crash \
                         report on this computer: the app version, your operating system, where \
                         in the program it happened and recent log lines. It holds none of your \
                         Notes, Highlights or Resource text.",
                    ))
                    .child(bold(
                        "Nothing has been sent. You can read the report first.",
                    ))
                    .child(
                        row()
                            .child(
                                button("report-review", "Report a problem…", Act::Review, cx)
                                    .track_focus(&first),
                            )
                            .child(button("report-not-now", "Not now", Act::NotNow, cx)),
                    );
            }
            Shown::Diagnostics { zip, .. } => {
                let zip = zip_list("Save as zip… saves one file holding:", zip, look);
                dialog = dialog
                    .w(px(look.pt(size::PROSE)))
                    .child(para(
                        "One zip of the app's log files, to send to the developers by email or \
                         a message when something goes wrong.",
                    ))
                    .child(zip)
                    .child(
                        row()
                            .child(
                                button("report-save-zip", "Save as zip…", Act::SaveZip, cx)
                                    .track_focus(&first)
                                    .disabled(saving),
                            )
                            .child(button("report-close", "Close", Act::Close, cx)),
                    );
            }
            Shown::Review { report, zip, .. } => {
                let max = f32::from(window.viewport_size().height) * share::LIST;
                let state = review_text.clone()?;
                components::style_text_state_as(
                    &state,
                    Role::MultilineTextInput,
                    "Report",
                    look,
                    cx,
                );
                let has_report = report.is_some();
                let zip_list = (!zip.is_empty())
                    .then(|| zip_list("Save report as zip… saves one file holding:", zip, look));
                let has_zip = zip_list.is_some();
                dialog = dialog
                    .w(px(look.pt(size::DIALOG_WIDE)))
                    .child(para(REVIEW_NOTE))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .h(px(max))
                            .p(px(look.pt(space::M)))
                            .bg(rgba(ch.field))
                            .font_family(MONO_FAMILY)
                            .text_size(px(look.pt(text::SMALL)))
                            .child(state),
                    )
                    .children(zip_list)
                    .child(
                        row()
                            .child(
                                button("report-copy", "Copy report", Act::Copy, cx)
                                    .track_focus(&first),
                            )
                            .child(
                                button("report-issue", "Open GitHub issue…", Act::OpenIssue, cx)
                                    .with_tip(
                                        "Opens GitHub's new-issue form in your browser with this \
                                         report in its address, which sends the report to \
                                         GitHub. It becomes a public issue only if you submit \
                                         the form.",
                                    ),
                            )
                            .when(has_zip, |r| {
                                r.child(
                                    button(
                                        "report-save-zip",
                                        "Save report as zip…",
                                        Act::SaveZip,
                                        cx,
                                    )
                                    .disabled(saving),
                                )
                            })
                            .child(button(
                                "report-folder",
                                "Open log folder",
                                Act::OpenFolder,
                                cx,
                            ))
                            .when(has_report, |r| {
                                r.child(button("report-delete", "Delete report", Act::Delete, cx))
                            })
                            .child(button("report-close", "Close", Act::Close, cx)),
                    );
            }
        }
        self.dialog_keyboard.drawn("report-problem");
        if std::mem::take(&mut self.tool_views.report.focus_first) {
            (self.dialog_keyboard).opened("report-problem", None, &container, window, cx);
            window.focus(&first, cx);
        }
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                // The window's focus: the keyboard is in it while one of its buttons has it
                // (`crate::dialogs`).
                .track_focus(&container)
                .child(dialog.test_support())
                .into_any_element(),
        )
    }
}

fn para(t: &'static str) -> impl IntoElement {
    div().child(t).test_text(t)
}

fn bold(t: &'static str) -> impl IntoElement {
    div().font_weight(FontWeight::BOLD).child(t).test_text(t)
}

/// The files of a Diagnostics zip, each with what it is and its size, then [`ZIP_NOTE`].
fn zip_list(heading: &'static str, zip: &[ZipEntry], look: &Look) -> Div {
    let mut list = div()
        .id(ElementId::Name(SharedString::from(heading)))
        .role(Role::List)
        .aria_label(heading)
        .flex()
        .flex_col()
        .pl(px(look.pt(space::L)));
    for f in zip {
        let line = zip_line(f);
        list = list.child(div().child(line.clone()).test_text(line));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::XS)))
        .child(bold(heading))
        .child(list.test_support())
        .child(
            div()
                .text_color(rgba(look.chrome.muted))
                .child(ZIP_NOTE)
                .test_text(ZIP_NOTE),
        )
}
