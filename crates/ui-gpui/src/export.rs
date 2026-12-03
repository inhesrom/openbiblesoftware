//! Notes export and Print / Save as PDF (#154) on GPUI: the egui app's `shell/export.rs`.
//!
//! - **Export** (Markdown or HTML) asks where to save with GPUI's save dialog, answered on the
//!   executor (the UI thread never waits for it), then runs `notes.export` with that path and
//!   says how many Annotations went where.
//! - **Print / Save as PDF** writes a print page (an HTML document that opens the print dialog
//!   when loaded) to a [`PrintDir`] and opens it in the system browser, whose print dialog
//!   prints it or saves it as a PDF. The app has no printing of its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{AppContext as _, AsyncApp, Context};
use obs_engine::NotesFormat;
use serde_json::{Value, json};

use crate::Shell;

/// Answers the export's save dialog in tests: (suggested file name, format) → the path.
pub type SaveDialog = Arc<dyn Fn(&str, NotesFormat) -> Option<PathBuf> + Send + Sync>;

/// Where print pages go and how an export asks where to save.
#[derive(Default)]
pub struct ExportUi {
    /// `None`: GPUI's save dialog.
    pub(crate) save_dialog: Option<SaveDialog>,
    /// Where print pages go, made at the first print; it lives as long as the app, so the
    /// browser can load (and reload) the pages.
    print_dir: Option<PrintDir>,
    /// The folder the print folder is made in (`None`: the system's temporary folder).
    pub(crate) print_parent: Option<PathBuf>,
}

/// A `file://` URL for a local path, percent-encoded (print page names have spaces).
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

/// A folder of this run's print pages, in the temporary folder, that no one else can read
/// or write: a new, uniquely named directory made only for the owner (`0700` on Unix), never
/// an existing one, so another user of a shared `/tmp` can neither read the Notes printed nor
/// plant a symlink there for a page to be written through. Deleted with the app.
pub struct PrintDir {
    path: PathBuf,
}

impl PrintDir {
    /// Make a new print folder in `parent`.
    pub fn create(parent: &Path) -> std::io::Result<Self> {
        use std::hash::{BuildHasher, RandomState};
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        for attempt in 0u32..100 {
            // A name others cannot guess (std's hasher keys are random per process).
            let token = RandomState::new().hash_one((std::process::id(), attempt));
            let path = parent.join(format!("openbible-print-{token:016x}"));
            match builder.create(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("no free print folder name in {}", parent.display()),
        ))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Write print page `page` as a new file named after `name` (`<name>.html`, or
    /// `<name> 2.html` and so on when printed again), readable only by the owner.
    pub fn write_page(&self, name: &str, page: &str) -> std::io::Result<PathBuf> {
        use std::io::Write;
        let stem = print_stem(name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        for n in 1u32..=1000 {
            let file = if n == 1 {
                format!("{stem}.html")
            } else {
                format!("{stem} {n}.html")
            };
            let path = self.path.join(file);
            match options.open(&path) {
                Ok(mut f) => {
                    f.write_all(page.as_bytes())?;
                    return Ok(path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("too many print pages named {stem}"),
        ))
    }
}

impl Drop for PrintDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// A print page's file name (without extension) for `name`: characters file systems or URLs
/// could trip on become spaces.
fn print_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.,".contains(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    let stem = stem.split_whitespace().collect::<Vec<_>>().join(" ");
    // No `.`, `..` or hidden file from a name starting or ending in dots.
    let stem = stem.trim_matches(['.', ' ']);
    if stem.is_empty() {
        "print".into()
    } else {
        stem.into()
    }
}

impl Shell {
    /// Answer the Notes export's save dialog with `dialog` instead of the system's (tests).
    pub fn set_export_dialog(&mut self, dialog: SaveDialog) {
        self.export_ui.save_dialog = Some(dialog);
    }

    /// Make print folders in `parent` instead of the system's temporary folder (tests).
    pub fn set_print_folder(&mut self, parent: PathBuf) {
        self.export_ui.print_parent = Some(parent);
    }

    /// Export or print after this event, in the main window (a Notes Tab's or a Notes
    /// search's Export menu).
    pub(crate) fn export_or_print_later(
        &mut self,
        params: Value,
        format: NotesFormat,
        cx: &mut Context<Self>,
    ) {
        match format {
            NotesFormat::Print => self.print_notes(params, cx),
            NotesFormat::Markdown | NotesFormat::Html => self.export_notes_now(params, format, cx),
        }
    }

    /// Export Notes as `format`: ask where, then write. `params` chooses what (`notebook` or
    /// `tab`, see `notes.export`).
    fn export_notes_now(&mut self, mut params: Value, format: NotesFormat, cx: &mut Context<Self>) {
        params["format"] = json!(format.id());
        // The file name, and a check that there is something to export.
        let Some(out) = self.run_toasting("notes.export", &params, cx) else {
            return;
        };
        let name = out["file_name"].as_str().unwrap_or("Notes").to_string();
        let shell = cx.weak_entity();
        match self.export_ui.save_dialog.clone() {
            Some(answer) => {
                let task = cx.background_spawn(async move { answer(&name, format) });
                cx.spawn(async move |_, cx: &mut AsyncApp| {
                    let path = task.await;
                    let _ = shell.update(cx, |s, cx| s.export_answered(params, path, cx));
                })
                .detach();
            }
            None => {
                let dir = crate::search::export_folder(cfg!(windows), |k| std::env::var_os(k));
                let rx = cx.prompt_for_new_path(&dir, Some(&name));
                cx.spawn(async move |_, cx: &mut AsyncApp| {
                    let path = match rx.await {
                        Ok(Ok(path)) => path,
                        Ok(Err(e)) => {
                            let m = format!("Could not open the save dialog: {e}");
                            let _ = shell.update(cx, |s, cx| s.show_message(m, cx));
                            return;
                        }
                        Err(_) => {
                            let m = "The save dialog closed unexpectedly".to_string();
                            let _ = shell.update(cx, |s, cx| s.show_message(m, cx));
                            return;
                        }
                    };
                    let _ = shell.update(cx, |s, cx| s.export_answered(params, path, cx));
                })
                .detach();
            }
        }
    }

    /// The save dialog answered: write the export there (nothing when it was cancelled).
    fn export_answered(
        &mut self,
        mut params: Value,
        path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = path else {
            return;
        };
        params["path"] = json!(path.to_string_lossy());
        if let Some(out) = self.run_toasting("notes.export", &params, cx) {
            let n = out["annotations"].as_u64().unwrap_or(0);
            self.show_message(
                format!(
                    "Exported {n} Annotation{} to {}",
                    if n == 1 { "" } else { "s" },
                    path.display()
                ),
                cx,
            );
        }
    }

    /// Print Notes: the print page of `notes.export` (`params` chooses what).
    pub(crate) fn print_notes(&mut self, mut params: Value, cx: &mut Context<Self>) {
        params["format"] = json!(NotesFormat::Print.id());
        let Some(out) = self.run_toasting("notes.export", &params, cx) else {
            return;
        };
        let title = out["title"].as_str().unwrap_or("Notes").to_string();
        let page = out["text"].as_str().unwrap_or_default().to_string();
        self.open_print_page(&title, &page, cx);
    }

    /// Write a print page and open it in the system browser.
    pub(crate) fn open_print_page(&mut self, name: &str, page: &str, cx: &mut Context<Self>) {
        let parent = self
            .export_ui
            .print_parent
            .clone()
            .unwrap_or_else(std::env::temp_dir);
        let dir = match &mut self.export_ui.print_dir {
            Some(dir) => dir,
            empty @ None => match PrintDir::create(&parent) {
                Ok(dir) => empty.insert(dir),
                Err(e) => {
                    self.show_message(
                        format!("Could not make a print folder in {}: {e}", parent.display()),
                        cx,
                    );
                    return;
                }
            },
        };
        match dir.write_page(name, page) {
            Ok(path) => {
                cx.open_url(&file_url(&path));
                self.show_message(
                    "Opened in your browser: print it, or choose Save as PDF".into(),
                    cx,
                );
            }
            Err(e) => {
                let at = dir.path().display().to_string();
                self.show_message(format!("Could not write a print page in {at}: {e}"), cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::PrintDir;

    /// A scratch folder standing in for the shared temporary folder.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("obs-gpui-print-dir-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn print_pages_go_to_a_new_private_folder_and_never_through_a_planted_symlink() {
        let tmp = scratch("symlink");
        let victim = tmp.join("victim.txt");
        std::fs::write(&victim, "precious").unwrap();
        // Another user planted the old fixed folder, with a symlink named for the Notebook.
        let planted = tmp.join("openbible-print");
        std::fs::create_dir(&planted).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&victim, planted.join("My Notes.html")).unwrap();

        let dir = PrintDir::create(&tmp).unwrap();
        assert_ne!(dir.path(), planted);
        assert_eq!(dir.path().parent(), Some(tmp.as_path()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{mode:o}");
        }
        let page = dir.write_page("My Notes", "<p>Private</p>").unwrap();
        assert_eq!(page, dir.path().join("My Notes.html"));
        assert_eq!(std::fs::read_to_string(&page).unwrap(), "<p>Private</p>");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&page).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{mode:o}");
            // Even a symlink inside the folder is not written through: pages are new files.
            std::os::unix::fs::symlink(&victim, dir.path().join("Again.html")).unwrap();
            let again = dir.write_page("Again", "<p>Second</p>").unwrap();
            assert_eq!(again, dir.path().join("Again 2.html"));
        }
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "precious");

        // Printing the same Notebook again keeps the first page (the browser may show it).
        let second = dir.write_page("My Notes", "<p>Later</p>").unwrap();
        assert_eq!(second, dir.path().join("My Notes 2.html"));
        assert_eq!(std::fs::read_to_string(&page).unwrap(), "<p>Private</p>");

        // A second app gets its own folder; each goes away with its app.
        let other = PrintDir::create(&tmp).unwrap();
        assert_ne!(other.path(), dir.path());
        let path = dir.path().to_path_buf();
        drop(dir);
        assert!(!path.exists());
        drop(other);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn print_page_names_cannot_leave_the_print_folder() {
        let tmp = scratch("names");
        let dir = PrintDir::create(&tmp).unwrap();
        for (name, file) in [
            ("../../etc/passwd", "etc passwd.html"),
            ("..", "print.html"),
            ("Notes matching “grace”", "Notes matching grace.html"),
        ] {
            let page = dir.write_page(name, "x").unwrap();
            assert_eq!(page, dir.path().join(file), "{name}");
        }
        drop(dir);
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
