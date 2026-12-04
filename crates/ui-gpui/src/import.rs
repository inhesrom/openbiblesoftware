//! Import and the Import report on GPUI (#47, #58, LIBRARY-10, LIBRARY-13; the egui
//! `shell/import_tab.rs`).
//!
//! - **Import…** (`library.import`, the engine's `PickImport`): a window asks for a USFM file,
//!   a folder of Bible books or a SWORD module's `.conf` file; the system's picker (GPUI's
//!   `prompt_for_paths`, never waited for on the UI thread) then starts `import.start`.
//! - **The Import report Tab:** while the job runs, Download, Parse and the Search index with
//!   their live progress and Cancel; once it is complete, the summary in the words of what was
//!   imported, the licence, Dropped markup, Warnings, and Source files and Bible books (each
//!   opened on demand), with Open, About and Remove import…. A failed Import says what went
//!   wrong in plain words, the error itself after Details, with Import another… (not after a
//!   download, whose row on Get Resources has Retry) and Close.

use gpui_kit::base::{FocusTrapElement as _, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, KeyDownEvent, PathPromptOptions, SharedString, WeakEntity, Window,
    div, px,
};
use obs_engine::{
    DEFERRED_INDEX, ImportIndexStatus, ImportPhase, ImportRecord, ImportReport, IndexStatus, TabId,
    TabKind, UNAVAILABLE_INDEX, failure_message,
};
use serde_json::json;

use crate::Shell;
use crate::components;
use crate::resources::{caption_heading, megabytes};
use crate::theme::{DISPLAY_FAMILY, Look};
use crate::tokens::{rgba, space, text};

/// The Import… window's title and its lines.
pub const CHOOSER_TITLE: &str = "Import a Resource";
pub const CHOOSER_USFM: &str = "Choose a USFM file or a folder of Bible books.";
pub const CHOOSER_SWORD: &str = "For a SWORD module, choose its .conf file in mods.d/.";

/// What the Import… window asks the system's picker for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    UsfmFile,
    UsfmFolder,
    SwordConf,
}

/// "1 note", "3 notes".
fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {many}")
    }
}

/// What an Import brought in, in the words of what it is (LIBRARY-10): a Bible's Bible books,
/// Verses, notes and Tagged words; a Commentary's, Lexicon's or Dictionary's entries; a
/// dataset's cross-references, people and places, or events. Only a Bible's counts show when
/// they are zero.
pub fn summary_counts(report: &ImportReport) -> String {
    let mut parts = Vec::new();
    let mut nonzero = |n: usize, one: &str, many: &str| {
        if n > 0 {
            parts.push(plural(n, one, many));
        }
    };
    let dataset = report.cross_references
        + report.entities
        + report.mentions
        + report.events
        + report.parallel_sections
        > 0;
    if report.entries > 0 {
        nonzero(report.entries, "entry", "entries");
        nonzero(report.notes, "note", "notes");
        nonzero(report.scripture_refs, "Bible reference", "Bible references");
        nonzero(report.tagged_words, "Strong's link", "Strong's links");
    } else if dataset {
        nonzero(
            report.cross_references,
            "Cross-reference",
            "Cross-references",
        );
        nonzero(
            report.parallel_sections,
            "section with Parallel passages",
            "sections with Parallel passages",
        );
        nonzero(report.entities, "person or place", "people and places");
        nonzero(report.mentions, "mention", "mentions");
        nonzero(
            report.events,
            "era, lifespan or event",
            "eras, lifespans and events",
        );
    } else {
        parts.push(plural(report.books.len(), "Bible book", "Bible books"));
        parts.push(plural(report.verses, "Verse", "Verses"));
        parts.push(plural(report.notes, "note", "notes"));
        parts.push(plural(report.tagged_words, "Tagged word", "Tagged words"));
    }
    if parts.is_empty() {
        "Nothing to read was found.".to_string()
    } else {
        parts.join(" · ")
    }
}

/// A line of text, findable by tests.
fn label(t: impl Into<SharedString>) -> AnyElement {
    let t: SharedString = t.into();
    div().child(t.clone()).test_text(t).into_any_element()
}

fn warn_line(t: impl Into<SharedString>, look: &Look) -> AnyElement {
    let t: SharedString = t.into();
    div()
        .text_color(rgba(look.chrome.warn))
        .child(t.clone())
        .test_text(t)
        .into_any_element()
}

/// A phase's progress: `what` with a bar when the fraction is known.
fn progress(what: String, fraction: Option<f32>, look: &Look) -> AnyElement {
    components::loading_state(what, fraction, look)
        .test_support()
        .into_any_element()
}

#[allow(clippy::cast_precision_loss)]
fn fraction(record: &ImportRecord) -> f32 {
    record.done as f32 / record.total.max(1) as f32
}

/// Download, Parse, then the Search index: live progress from the worker, never simulated.
fn phases(record: &ImportRecord, index: Option<&IndexStatus>, look: &Look) -> Vec<AnyElement> {
    let mut out = Vec::new();
    if let Some(origin) = &record.origin {
        out.push(caption_heading("import-download", "Download", look));
        match record.phase {
            ImportPhase::Download if record.total > 0 => out.push(progress(
                format!("{} of {}", megabytes(record.done), megabytes(record.total)),
                Some(fraction(record)),
                look,
            )),
            ImportPhase::Download => out.push(progress(
                format!("Downloading from {}…", origin.repo),
                Some(0.0),
                look,
            )),
            ImportPhase::Failed => {}
            _ => out.push(label(format!("Downloaded from {}", origin.repo))),
        }
    }
    out.push(caption_heading("import-parse", "Parse", look));
    match record.phase {
        ImportPhase::Download => out.push(label("Parse: waiting for the download")),
        ImportPhase::Parse if record.total == 0 => {
            out.push(progress("Reading the source…".into(), Some(0.0), look));
        }
        ImportPhase::Parse => out.push(progress(
            format!("{} / {} Bible books", record.done, record.total),
            Some(fraction(record)),
            look,
        )),
        ImportPhase::Index | ImportPhase::Complete => out.push(label("Parse complete")),
        ImportPhase::Failed => {}
    }
    out.push(caption_heading("import-index", "Search index", look));
    match (&record.phase, &record.index) {
        (ImportPhase::Download | ImportPhase::Parse, _) => {
            out.push(label("Search index: waiting for Parse"));
        }
        (ImportPhase::Index, _) if record.total > 0 => out.push(progress(
            format!("Search index: {} / {}", record.done, record.total),
            Some(fraction(record)),
            look,
        )),
        (ImportPhase::Index, _) => {
            out.push(progress("Search index: starting…".into(), Some(0.0), look));
        }
        (ImportPhase::Failed, _) => {}
        // Not built by the Import: the background rebuild's live state.
        (ImportPhase::Complete, ImportIndexStatus::Deferred | ImportIndexStatus::Failed(_)) => {
            match (index, &record.index) {
                (Some(IndexStatus::Ready), _) => out.push(label("Search index: built")),
                (Some(IndexStatus::Indexing { done, total }), _) if *total > 0 => {
                    #[allow(clippy::cast_precision_loss)]
                    let f = *done as f32 / *total as f32;
                    out.push(progress(
                        format!("Search index: {done} / {total}"),
                        Some(f),
                        look,
                    ));
                }
                (Some(IndexStatus::Unavailable), _) => out.push(label(UNAVAILABLE_INDEX)),
                (Some(IndexStatus::Failed(e)), _) | (_, ImportIndexStatus::Failed(e)) => {
                    out.push(warn_line(format!("Search index failed: {e}"), look));
                }
                _ => out.push(label(DEFERRED_INDEX)),
            }
        }
        (ImportPhase::Complete, ImportIndexStatus::Built) => {
            out.push(label("Search index: built"));
        }
    }
    out
}

/// The Import report Tab's page for Resource `id`.
pub fn report_content(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    tab: TabId,
    id: &str,
    look: &Look,
) -> AnyElement {
    let s = shell.session();
    let Some(record) = s.imports.report(id).cloned() else {
        return components::page(look)
            .size_full()
            .child(warn_line("No Import report for this Resource.", look))
            .into_any_element();
    };
    let index = s.search.status(id).cloned();
    let ch = look.chrome;
    let run = |command: &'static str| {
        let this = this.clone();
        let id = id.to_string();
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            let this = this.clone();
            let id = id.clone();
            cx.defer(move |cx| {
                if let Some(shell) = this.upgrade() {
                    shell.update(cx, |s, cx| {
                        s.session_mut().workspace.user_focused(tab);
                        s.run_in(cx, command, &json!({ "id": id }));
                    });
                }
            });
        }
    };
    let title = match record.phase {
        ImportPhase::Complete => "Import complete",
        ImportPhase::Failed => "Import failed",
        ImportPhase::Download if record.origin.is_some() => "Downloading",
        ImportPhase::Download | ImportPhase::Parse | ImportPhase::Index => "Import in progress",
    };
    let mut page = components::page(look)
        .id(("import-report", tab.0))
        .size_full()
        .overflow_y_scroll()
        .child(components::title(title, look).test_support())
        .child(
            div()
                .text_color(rgba(ch.muted))
                .child(record.source.clone())
                .test_text(record.source.clone()),
        );
    if record.phase == ImportPhase::Failed {
        // What went wrong in plain words, the error under Details, and a way on (LIBRARY-13).
        let error = record.error.clone().unwrap_or_default();
        let details = shell.library.import_details;
        let toggle = this.clone();
        let downloaded = record.origin.is_some() || record.open_origin.is_some();
        let another = this.clone();
        let closing = this.clone();
        let kind = TabKind::ImportReport(id.to_string());
        page = page
            .child(components::error_state(failure_message(&error), "", look).test_support())
            .when(details, |p| {
                p.child(
                    div()
                        .text_size(px(look.pt(text::SMALL)))
                        .text_color(rgba(ch.muted))
                        .child(error.clone())
                        .test_text(error.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(look.pt(space::S)))
                    .child(
                        components::button(
                            ("import-details", tab.0),
                            if details { "Hide details" } else { "Details" },
                            look,
                        )
                        .on_click(move |_, _, cx| {
                            if let Some(shell) = toggle.upgrade() {
                                shell.update(cx, |s, cx| {
                                    s.library.import_details = !s.library.import_details;
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .when(!downloaded, |d| {
                        d.child(
                            components::button(("import-another", tab.0), "Import another…", look)
                                .on_click(move |_, _, cx| {
                                    if let Some(shell) = another.upgrade() {
                                        shell.update(cx, |s, cx| {
                                            s.library.pick_import = true;
                                            cx.notify();
                                        });
                                    }
                                }),
                        )
                    })
                    .child(
                        components::button(("import-close", tab.0), "Close", look).on_click(
                            move |_, _, cx| {
                                let closing = closing.clone();
                                let kind = kind.clone();
                                cx.defer(move |cx| {
                                    if let Some(shell) = closing.upgrade() {
                                        shell.update(cx, |s, cx| {
                                            let tab = (s.session().workspace.tabs())
                                                .find_map(|t| (t.kind == kind).then_some(t.id));
                                            if let Some(tab) = tab {
                                                s.run_in(cx, "tab.close", &json!({ "tab": tab.0 }));
                                            }
                                        });
                                    }
                                });
                            },
                        ),
                    ),
            );
        return page.into_any_element();
    }
    page = page.children(phases(&record, index.as_ref(), look));
    let running = matches!(
        record.phase,
        ImportPhase::Download | ImportPhase::Parse | ImportPhase::Index
    );
    if running {
        page = page.child(
            div().flex().child(
                components::button(("import-cancel", tab.0), "Cancel", look)
                    .on_click(run("import.cancel")),
            ),
        );
    }
    if let Some(report) = &record.report {
        page = page.children(summary(shell, this, id, report, look));
        page = page.child(
            div()
                .flex()
                .flex_row()
                .gap(px(look.pt(space::S)))
                .child(
                    components::button(("import-open", tab.0), "Open", look)
                        .on_click(run("resource.open")),
                )
                .child(
                    components::button(("import-about", tab.0), "About", look)
                        .on_click(run("resource.about")),
                )
                .child(
                    components::button(("import-remove", tab.0), "Remove import…", look)
                        .on_click(run("library.remove")),
                ),
        );
    }
    page.into_any_element()
}

/// What was brought in, dropped markup, Unmapped and Absent counts and licence warnings.
fn summary(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    id: &str,
    report: &ImportReport,
    look: &Look,
) -> Vec<AnyElement> {
    let ch = look.chrome;
    let mut out = vec![
        caption_heading("import-summary", "Summary", look),
        div()
            .font_family(DISPLAY_FAMILY)
            .text_size(px(look.pt(text::SUBTITLE)))
            .text_color(rgba(ch.ink))
            .child(report.title.clone())
            .test_text(report.title.clone())
            .into_any_element(),
        label(format!(
            "{} · {}",
            plural(report.source_files.len(), "source file", "source files"),
            report.source_format
        )),
        label(summary_counts(report)),
    ];
    if let Some(counts) = report.verse_map {
        out.push(label(format!("Unmapped verses: {}", counts.unmapped)));
        out.push(label(format!("Absent verses: {}", counts.absent)));
    }
    out.push(caption_heading("import-licence", "Licence", look));
    out.push(if report.license_missing {
        warn_line(
            "Licence: unknown (user-imported). No licence found in the source; for personal \
             use only.",
            look,
        )
    } else {
        label("Licence recorded from the source; see About.")
    });
    let dropped: u64 = report.dropped_markup.values().sum();
    let mut lines: Vec<String> = report
        .dropped_markup
        .iter()
        .map(|(marker, count)| format!("{marker} ×{count}"))
        .collect();
    if lines.is_empty() {
        lines.push("No markup dropped.".into());
    }
    out.push(collapsing(
        shell,
        this,
        id,
        "dropped",
        format!("Dropped markup ({dropped})"),
        lines,
        look,
    ));
    let mut warnings = report.warnings.clone();
    if warnings.is_empty() {
        warnings.push("No other warnings.".into());
    }
    out.push(collapsing(
        shell,
        this,
        id,
        "warnings",
        format!("Warnings ({})", report.warnings.len()),
        warnings,
        look,
    ));
    let files: Vec<String> = report
        .source_files
        .iter()
        .cloned()
        .chain(report.books.iter().map(|book| {
            format!(
                "{} · {} chapters · {} Verses",
                book.code, book.chapters, book.verses
            )
        }))
        .collect();
    out.push(collapsing(
        shell,
        this,
        id,
        "files",
        "Source files and Bible books".to_string(),
        files,
        look,
    ));
    out
}

/// A heading that shows or hides `lines` under it (egui's `CollapsingHeader`).
fn collapsing(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    id: &str,
    which: &str,
    title: String,
    lines: Vec<String>,
    look: &Look,
) -> AnyElement {
    let key = format!("{id}:{which}");
    let open = shell.library.import_open.contains(&key);
    let this = this.clone();
    let chevron = if open {
        crate::icons::Icon::ChevronDown
    } else {
        crate::icons::Icon::ChevronRight
    };
    let ch = look.chrome;
    div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::XXS)))
        .child(
            gpui_kit::base::Button::new(SharedString::from(format!("import-{which}")))
                .accessibility_label(title.clone())
                .aria_expanded(open)
                .self_start()
                .justify_start()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .rounded(px(look.pt(crate::tokens::radius::S)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .focus_visible(move |s| s.border_color(rgba(ch.lapis)))
                .child(chevron.element(look.pt(crate::tokens::size::ICON_SMALL), rgba(ch.muted)))
                .child(label(title))
                .on_click(move |_, _, cx| {
                    if let Some(shell) = this.upgrade() {
                        let key = key.clone();
                        shell.update(cx, |s, cx| {
                            if !s.library.import_open.remove(&key) {
                                s.library.import_open.insert(key);
                            }
                            cx.notify();
                        });
                    }
                }),
        )
        .when(open, |d| {
            d.child(
                div()
                    .pl(px(look.pt(space::XL)))
                    .flex()
                    .flex_col()
                    .children(lines.into_iter().map(label)),
            )
        })
        .into_any_element()
}

impl Shell {
    /// The Import… window: a USFM file, a folder of Bible books, or a SWORD module's `.conf`.
    pub(crate) fn import_chooser(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.library.pick_import {
            return None;
        }
        let focus = self
            .library
            .chooser_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        self.dialog_keyboard
            .take("import-chooser", None, &focus, window, cx);
        let choice = |id: &'static str, label: &'static str, pick: Pick, cx: &mut Context<Self>| {
            components::button(id, label, look)
                .on_click(cx.listener(move |s, _, _, cx| s.pick_import_source(pick, cx)))
        };
        // egui's window has Close in its title band (`Window::open`).
        let close = components::window_close_button(
            "import-chooser-close",
            format!("Close {CHOOSER_TITLE}"),
            look,
        )
        .on_click(cx.listener(|s, _, _, cx| {
            s.library.pick_import = false;
            cx.notify();
        }));
        let dialog = components::dialog_with_close(CHOOSER_TITLE, close, look)
            .track_focus(&focus)
            .occlude()
            .on_key_down(cx.listener(|s, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    s.library.pick_import = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(label(CHOOSER_USFM))
            .child(label(CHOOSER_SWORD))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(look.pt(space::S)))
                    .child(choice("import-usfm-file", "USFM file…", Pick::UsfmFile, cx))
                    .child(choice(
                        "import-usfm-folder",
                        "USFM folder…",
                        Pick::UsfmFolder,
                        cx,
                    ))
                    .child(choice("import-sword", "SWORD module…", Pick::SwordConf, cx))
                    .child(
                        components::button("import-chooser-cancel", "Cancel", look).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.library.pick_import = false;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .test_support()
            .focus_trap("import-chooser-trap", &focus);
        Some(
            div()
                .id("import-chooser")
                .absolute()
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .child(dialog)
                .into_any_element(),
        )
    }

    /// Ask the system's picker for `pick`, off the UI thread, then start the Import of what
    /// was chosen.
    pub fn pick_import_source(&mut self, pick: Pick, cx: &mut Context<Self>) {
        self.library.pick_import = false;
        let options = PathPromptOptions {
            files: pick != Pick::UsfmFolder,
            directories: pick == Pick::UsfmFolder,
            multiple: false,
            prompt: Some(
                match pick {
                    Pick::SwordConf => "Import SWORD module (its .conf file in mods.d/)",
                    _ => "Import USFM Resource",
                }
                .into(),
            ),
        };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let outcome = chosen.await;
            let _ = this.update(cx, |s, cx| match outcome {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        s.run_in(
                            cx,
                            "import.start",
                            &json!({ "path": path.to_string_lossy() }),
                        );
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(e)) => s.show_toast(format!("Could not open file picker: {e}"), cx),
                Err(_) => s.show_toast("File picker closed unexpectedly".to_string(), cx),
            });
        })
        .detach();
        cx.notify();
    }
}
