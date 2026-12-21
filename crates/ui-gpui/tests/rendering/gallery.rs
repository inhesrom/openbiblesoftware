//! The Screenshot gallery drawn by GPUI (#399; ADR 0019 as amended by #374, ADR 0020 as
//! amended by the GPUI port): every surface of the egui gallery (`docs/previews/gallery/`,
//! `crates/ui-egui/src/gallery_tests.rs`), drawn by this harness's scenes in the egui
//! gallery's three Looks (Light, Dark, Sepia) at 1× and 2×, under the egui file names, so the
//! two compare one to one (`cargo xtask gallery --side-by-side`).
//!
//! - **Linux:** each image is compared with its golden in `goldens/gallery/` under ADR 0019's
//!   tolerance; `UPDATE_GOLDEN=1` (`cargo xtask gallery --gpui --bless`) writes those missing
//!   or off and, when every surface was drawn, removes those no surface draws.
//! - **macOS:** no goldens (Core Text): every image must be drawn, not blank.
//! - On both, every image is the egui image's size unless its surface carries a note.
//! - A scene of the gallery's own is drawn twice in Light, and both must be identical (the
//!   rendering test checks its own scenes three times).
//! - `OBS_GPUI_GALLERY=slug,slug` draws only those surfaces (and removes no golden).
//!
//! Frames go to `ui-gpui-frames/gallery/` in the target folder.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;

/// The egui gallery's Looks (its `LOOKS`): Sepia is the Light theme over the Sepia Page tone.
pub const LOOKS: [Look; 3] = [
    Look {
        slug: "light",
        theme: "light",
        page_tone: "auto",
    },
    Look {
        slug: "dark",
        theme: "dark",
        page_tone: "auto",
    },
    Look {
        slug: "sepia",
        theme: "light",
        page_tone: "sepia",
    },
];

/// The egui gallery's window, in points, for a surface that does not ask for another.
const WINDOW: (f32, f32) = (1400.0, 900.0);

/// Why GPUI's `library-rows-larger-interface-size` is smaller than egui's.
const NOTE_LARGER_INTERFACE_SIZE: &str = "egui's gallery enlarges its window by the Interface size \
     (1750 × 1125); GPUI scales inside the same 1400 × 900 window, as the app does (intended)";

/// How GPUI draws an egui gallery surface.
#[derive(Clone, Copy)]
pub enum Draw {
    /// The rendering test's scene of this golden name (`scenes`).
    Scene(&'static str),
    /// A scene of the gallery's own.
    Own(fn() -> RgbaImage),
    /// The gallery's launch (the default layout), then these steps ([`shoot_steps`]).
    Steps(&'static [Step]),
}

/// An egui gallery surface: its file-name stem, the window it is drawn in (points), how GPUI
/// draws it, and what the review should know of the drawing (a scene that differs from the egui
/// one, say).
#[derive(Clone, Copy)]
pub struct Surface {
    pub slug: &'static str,
    pub window: (f32, f32),
    pub draw: Draw,
    pub note: &'static str,
}

const fn surface(slug: &'static str, draw: Draw) -> Surface {
    sized(slug, WINDOW, draw)
}

const fn sized(slug: &'static str, window: (f32, f32), draw: Draw) -> Surface {
    Surface {
        slug,
        window,
        draw,
        note: "",
    }
}

impl Surface {
    const fn noted(self, note: &'static str) -> Self {
        Surface { note, ..self }
    }
}

/// The list of how GPUI draws each surface: `goldens/gallery.md`, read by `cargo xtask gallery
/// --side-by-side`.
fn list_path() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("goldens/gallery.md")
}

fn list(all: &[Surface]) -> String {
    let mut md = String::from(
        "# The Screenshot gallery drawn by GPUI\n\n\
         <!-- Written by `cargo xtask gallery --gpui --bless` \
         (crates/ui-gpui/tests/rendering/gallery.rs); do not edit. -->\n\n\
         How GPUI draws each surface of the egui gallery (docs/previews/gallery.md) for the \
         goldens in `gallery/`: a scene of the rendering test (by its golden's name), the \
         gallery's own scenes and steps. \
         docs/dev/screenshot-gallery.md has more.\n\n\
         | Surface | Drawn by | Note |\n|---|---|---|\n",
    );
    for s in all {
        let by = match s.draw {
            Draw::Scene(name) => {
                format!("scene `{}`", name.strip_suffix("-light-2x").unwrap_or(name))
            }
            Draw::Own(_) => "a scene of the gallery's own".into(),
            Draw::Steps(_) => "the gallery's launch and steps".into(),
        };
        md.push_str(&format!("| `{}` | {by} | {} |\n", s.slug, s.note));
    }
    md
}

/// Every surface of the egui gallery, in the order of `docs/previews/gallery.md`.
pub fn surfaces() -> Vec<Surface> {
    vec![
        surface("tab-library", Draw::Scene("tab-library-light-2x")),
        surface(
            "tab-resource-interlinear",
            Draw::Scene("tab-resource-interlinear-light-2x"),
        ),
        surface(
            "tab-about-a-resource",
            Draw::Scene("tab-about-a-resource-light-2x"),
        ),
        surface(
            "tab-import-report",
            Draw::Scene("tab-import-report-light-2x"),
        ),
        surface(
            "tab-get-resources",
            Draw::Scene("tab-get-resources-light-2x"),
        ),
        surface(
            "tab-starter-library",
            Draw::Scene("tab-starter-library-light-2x"),
        ),
        surface("tab-credits", Draw::Scene("tab-credits-light-2x")),
        surface(
            "tab-home",
            Draw::Steps(&[
                Step::Run("reading_plan.create", r#"{"template": "nt-90-days"}"#),
                Step::Run("home.open", r#"{"split": true}"#),
            ]),
        ),
        surface(
            "tab-keyboard-shortcuts",
            Draw::Scene("tab-keyboard-shortcuts-light-2x"),
        ),
        surface("tab-settings", Draw::Scene("tab-settings-light-2x")),
        surface(
            "tab-back-up-restore",
            Draw::Scene("tab-back-up-restore-light-2x"),
        ),
        surface("tab-user-guide", Draw::Scene("tab-user-guide-light-2x")),
        surface(
            "tab-passage-guide",
            Draw::Scene("tab-passage-guide-light-2x"),
        ),
        surface("tab-word-study", Draw::Scene("tab-word-study-light-2x")),
        surface("tab-factbook", Draw::Scene("tab-factbook-light-2x")),
        surface(
            "tab-exegetical-guide",
            Draw::Scene("tab-exegetical-guide-light-2x"),
        ),
        surface("tab-topic-guide", Draw::Scene("tab-topic-guide-light-2x")),
        surface(
            "tab-search",
            Draw::Steps(&[
                Step::Run("tool.search", r#"{"split": true}"#),
                Step::Run("search.run", r#"{"text": "God"}"#),
            ]),
        ),
        surface(
            "tab-text-comparison",
            Draw::Scene("tab-text-comparison-light-2x"),
        ),
        surface("tab-notes", Draw::Scene("tab-notes-light-2x")),
        surface("tab-word-info", Draw::Scene("tab-word-info-light-2x")),
        surface(
            "tab-cross-references",
            Draw::Scene("tab-cross-references-light-2x"),
        ),
        surface("tab-favorites", Draw::Scene("tab-favorites-light-2x")),
        surface("tab-history", Draw::Scene("tab-history-light-2x")),
        surface(
            "tab-reading-plans",
            Draw::Scene("tab-reading-plans-light-2x"),
        ),
        surface("tab-atlas", Draw::Scene("tab-atlas-light-2x")),
        surface("tab-timeline", Draw::Scene("tab-timeline-light-2x")),
        sized(
            "library-rows-narrow-panel",
            (690.0, 900.0),
            Draw::Steps(&[]),
        ),
        surface(
            "library-rows-larger-interface-size",
            Draw::Scene("library-rows-larger-interface-size-light-2x"),
        )
        .noted(NOTE_LARGER_INTERFACE_SIZE),
        sized(
            "library-rows-filter-match-in-a-cut-title",
            (690.0, 900.0),
            Draw::Steps(&[Step::Click("Filter Library"), Step::Type("hebrew")]),
        ),
        surface(
            "get-resources-lexicons-section-gaps",
            Draw::Scene("get-resources-lexicons-section-gaps-light-2x"),
        ),
        surface(
            "get-resources-rows-beside-the-scroll-bar",
            Draw::Steps(&[Step::Run("library.get_resources", r#"{"split": true}"#)]),
        ),
        surface(
            "starter-library-rows-beside-the-scroll-bar",
            Draw::Steps(&[Step::Run("library.starter", r#"{"split": true}"#)]),
        ),
        surface(
            "library-an-import-with-no-language-or-licence",
            Draw::Scene("library-an-import-with-no-language-or-licence-light-2x"),
        ),
        surface(
            "about-licence-in-words-and-source-link",
            Draw::Scene("about-licence-in-words-and-source-link-light-2x"),
        ),
        surface(
            "import-report-the-file-does-not-exist",
            Draw::Scene("import-report-the-file-does-not-exist-light-2x"),
        ),
        surface(
            "timeline-crowded-1-kings-6",
            Draw::Scene("timeline-crowded-1-kings-6-light-2x"),
        ),
        surface(
            "timeline-crowded-in-the-right-panel",
            Draw::Scene("timeline-crowded-in-the-right-panel-light-2x"),
        ),
        surface(
            "timeline-crowded-whole",
            Draw::Scene("timeline-crowded-whole-light-2x"),
        ),
        surface(
            "factbook-map-a-place-s-several-locations",
            Draw::Scene("factbook-map-a-place-s-several-locations-light-2x"),
        ),
        surface("library-pane", Draw::Scene("library-pane-light-2x")),
        surface(
            "library-pane-searching",
            Draw::Scene("library-pane-searching-light-2x"),
        ),
        surface("guides-pane", Draw::Scene("guides-pane-light-2x")),
        surface("tools-pane", Draw::Scene("tools-pane-light-2x")),
        surface("layouts-pane", Draw::Scene("layouts-pane-light-2x")),
        surface(
            "command-box",
            Draw::Steps(&[Step::Press("secondary-l"), Step::Type("gen 1")]),
        ),
        surface("view-menu", Draw::Steps(&[Step::Menu("View")])),
        surface("help-menu", Draw::Steps(&[Step::Menu("Help")])),
        surface("first-run-tour", Draw::Scene("first-run-tour-light-2x")),
        surface(
            "customize-toolbar",
            Draw::Scene("customize-toolbar-light-2x"),
        ),
        surface("fonts", Draw::Scene("fonts-light-2x")),
        surface("highlight-styles", Draw::Scene("highlight-styles-light-2x")),
        surface("theme-editor", Draw::Scene("theme-editor-light-2x")),
        surface("copy-verses", Draw::Scene("copy-verses-light-2x")),
        surface("new-collection", Draw::Scene("new-collection-light-2x")),
        surface(
            "right-click-menu",
            Draw::Steps(&[Step::RightClickWord("KJV", "beginning")]),
        ),
        surface("file-menu", Draw::Steps(&[Step::Menu("File")])),
        surface("edit-menu", Draw::Steps(&[Step::Menu("Edit")])),
        surface(
            "view-menu-theme",
            Draw::Steps(&[Step::Menu("View"), Step::Click("Theme")]),
        ),
        surface(
            "view-menu-reading-layout",
            Draw::Steps(&[Step::Menu("View"), Step::Click("Reading layout")]),
        ),
        surface(
            "view-menu-notebooks-in-text",
            Draw::Scene("view-menu-notebooks-in-text-light-2x"),
        ),
        surface("go-menu", Draw::Steps(&[Step::Menu("Go")])),
        surface("tools-menu", Draw::Steps(&[Step::Menu("Tools")])),
        surface(
            "window-menu-recently-closed",
            Draw::Steps(&[
                Step::CloseTab("Word Info"),
                Step::Menu("Window"),
                Step::Click("Recently closed"),
            ]),
        ),
        surface(
            "window-menu-go-to-panel",
            Draw::Steps(&[Step::Menu("Window"), Step::Click("Go to Panel")]),
        ),
        surface(
            "toolbar-menu-position",
            Draw::Steps(&[
                Step::RightClickIn("Library", "launcher-library"),
                Step::Click("Position"),
            ]),
        ),
        surface(
            "toolbar-menu-left-expanded",
            Draw::Steps(&[
                Step::Run("view.toolbar_position", r#"{"value": "left"}"#),
                Step::Run("view.toolbar_expanded", r#"{"on": true}"#),
                Step::RightClickIn("Library", "launcher-library"),
            ]),
        ),
        sized(
            "more-launchers",
            (1100.0, 600.0),
            Draw::Steps(&[Step::Click(obs_ui_gpui::toolbar::MORE_LABEL)]),
        ),
        surface(
            "toolbar-auto-hidden-shown-at-its-edge",
            Draw::Steps(&[
                Step::Run("view.toolbar_auto_hide", "{}"),
                Step::Pointer(700.0, 1.0),
            ]),
        ),
        surface(
            "selection-toolbar",
            Draw::Scene("selection-toolbar-light-2x"),
        ),
        surface("note-editor", Draw::Scene("note-editor-light-2x")),
        surface("footnote-popover", Draw::Scene("footnote-popover-light-2x")),
        surface("reference-preview", Draw::Own(|| shoot_note_preview(false))),
        surface(
            "reference-preview-shortened",
            Draw::Own(|| shoot_note_preview(true)),
        ),
        surface(
            "command-box-a-hebrew-lemma",
            Draw::Steps(&[Step::Press("secondary-l"), Step::Type("bara")]),
        ),
        surface(
            "tab-switcher",
            Draw::Steps(&[
                Step::Run("tool.search", "{}"),
                Step::Run("tool.history", "{}"),
                Step::Switcher,
            ]),
        ),
        surface("find-bar", Draw::Steps(&[Step::Find("KJV", "light")])),
        surface("move-note", Draw::Scene("move-note-light-2x")),
        surface("delete-notebook", Draw::Scene("delete-notebook-light-2x")),
        surface(
            "remove-a-resource",
            Draw::Scene("remove-a-resource-light-2x"),
        ),
        surface("save-layout-as", Draw::Scene("save-layout-as-light-2x")),
        surface(
            "import-a-resource",
            Draw::Scene("import-a-resource-light-2x"),
        ),
        surface("visual-filters", Draw::Scene("visual-filters-light-2x")),
        surface(
            "language-chooser",
            Draw::Steps(&[
                Step::Run("library.get_resources", r#"{"split": true}"#),
                Step::Click(obs_ui_gpui::resources::LANGUAGE_LABEL),
                Step::Pointer(1395.0, 895.0),
            ]),
        ),
        surface(
            "page-tone-hint",
            Draw::Own(|| shoot_steps_with(page_tone_hint)),
        ),
        surface(
            "update-available",
            Draw::Own(|| shoot_steps_with(update_available)),
        ),
        surface(
            "update-checks-note",
            Draw::Own(|| shoot_steps_with(update_checks_note)),
        ),
        surface("about-open-bible", Draw::Scene("about-open-bible-light-2x")),
        surface(
            "tab-menu-add-to-favorites-folder",
            Draw::Scene("tab-menu-add-to-favorites-folder-light-2x"),
        ),
        surface(
            "text-size-popover",
            Draw::Scene("text-size-popover-light-2x"),
        ),
        surface("add-tab-menu", Draw::Scene("add-tab-menu-light-2x")),
        surface(
            "tab-right-click-menu",
            Draw::Steps(&[Step::RightClickTab("KJV")]),
        ),
        surface("link-set-menu", Draw::Scene("link-set-menu-light-2x")),
        surface(
            "parallel-resources-chooser",
            Draw::Steps(&[Step::Click("Show another of your Bibles here")]),
        ),
        surface("filters-menu", Draw::Scene("filters-menu-light-2x")),
        surface(
            "interlinear-lines-menu",
            Draw::Scene("interlinear-lines-menu-light-2x"),
        ),
        surface(
            "text-comparison-add-a-bible",
            Draw::Scene("text-comparison-add-a-bible-light-2x"),
        ),
        surface(
            "library-row-menu-collections",
            Draw::Scene("library-row-menu-collections-light-2x"),
        ),
        surface("notebook-menu", Draw::Scene("notebook-menu-light-2x")),
        surface(
            "note-card-menu-move-to-notebook",
            Draw::Scene("note-card-menu-move-to-notebook-light-2x"),
        ),
        surface(
            "highlight-card-menu-highlight-style",
            Draw::Scene("highlight-card-menu-highlight-style-light-2x"),
        ),
        surface(
            "notes-export-menu",
            Draw::Scene("notes-export-menu-light-2x"),
        ),
        surface(
            "favorite-menu-move-to-folder",
            Draw::Scene("favorite-menu-move-to-folder-light-2x"),
        ),
        surface(
            "search-recent",
            Draw::Own(|| search(search_god, &["Recent"])),
        ),
        surface(
            "search-scope-presets",
            Draw::Own(|| search(search_god, &["Scope presets"])),
        ),
        surface(
            "search-add-a-bible",
            Draw::Scene("search-add-a-bible-light-2x"),
        ),
        surface(
            "search-choose-resources",
            Draw::Own(|| search(search_library, &["Choose…"])),
        ),
        surface(
            "search-morphology-chooser",
            Draw::Scene("search-morphology-chooser-light-2x"),
        ),
        surface(
            "search-notebook-chooser",
            Draw::Scene("search-notebook-chooser-light-2x"),
        ),
        surface(
            "search-chart-chooser",
            Draw::Scene("search-chart-chooser-light-2x"),
        ),
        surface(
            "saved-search-menu",
            Draw::Scene("saved-search-menu-light-2x"),
        ),
        surface(
            "highlight-styles-palette-chooser",
            Draw::Scene("highlight-styles-palette-chooser-light-2x"),
        ),
        surface(
            "highlight-styles-look-chooser",
            Draw::Scene("highlight-styles-look-chooser-light-2x"),
        ),
        surface(
            "highlight-styles-colour-presets",
            Draw::Scene("highlight-styles-colour-presets-light-2x"),
        ),
        surface(
            "highlight-styles-where-a-deleted-style-s-highlights-go",
            Draw::Scene("highlight-styles-where-a-deleted-style-s-highlights-go-light-2x"),
        ),
        surface(
            "visual-filters-also-colour-chooser",
            Draw::Scene("visual-filters-also-colour-chooser-light-2x"),
        ),
        surface(
            "visual-filters-look-chooser",
            Draw::Scene("visual-filters-look-chooser-light-2x"),
        ),
        surface(
            "fonts-font-chooser",
            Draw::Scene("fonts-font-chooser-light-2x"),
        ),
        surface(
            "copy-verses-preset-chooser",
            Draw::Scene("copy-verses-preset-chooser-light-2x"),
        ),
        surface(
            "note-editor-notebook-chooser",
            Draw::Scene("note-editor-notebook-chooser-light-2x"),
        ),
        surface(
            "guide-collection-chooser",
            Draw::Scene("guide-collection-chooser-light-2x"),
        ),
        surface(
            "reading-plan-bible-chooser",
            Draw::Scene("reading-plan-bible-chooser-light-2x"),
        ),
        surface(
            "timeline-a-chip-s-menu",
            Draw::Scene("timeline-a-chip-s-menu-light-2x"),
        ),
        surface("library-empty", Draw::Scene("library-empty-light-2x")),
        surface(
            "library-nothing-matches",
            Draw::Scene("library-nothing-matches-light-2x"),
        ),
        surface(
            "get-resources-loading",
            Draw::Steps(&[
                Step::Hold,
                Step::Run("library.get_resources", r#"{"split": true}"#),
                Step::Run("getbibles.refresh", "{}"),
            ]),
        ),
        surface(
            "get-resources-offline",
            Draw::Own(|| shoot_steps_with(get_resources_offline)),
        ),
        surface(
            "get-resources-nothing-matches",
            Draw::Scene("get-resources-nothing-matches-light-2x"),
        ),
        surface(
            "starter-library-loading",
            Draw::Steps(&[
                Step::Hold,
                Step::Run("library.starter", r#"{"split": true}"#),
                Step::Run("starter.check", "{}"),
            ]),
        ),
        surface(
            "starter-library-error",
            Draw::Own(|| shoot_steps_with(starter_library_error)),
        ),
        surface("search-empty", Draw::Scene("search-empty-light-2x")),
        surface(
            "search-searching",
            Draw::Steps(&[
                Step::Hold,
                Step::Run("tool.search", r#"{"split": true}"#),
                Step::Run("search.run", r#"{"text": "God"}"#),
            ]),
        ),
        surface("search-error", Draw::Own(|| shoot_steps_with(search_error))),
        surface(
            "search-unknown-book-in-the-scope",
            Draw::Scene("search-unknown-book-in-the-scope-light-2x"),
        ),
        surface(
            "search-empty-query",
            Draw::Steps(&[
                Step::Run("tool.search", r#"{"split": true}"#),
                Step::RunInTab("search.run", r#"{"text": ""}"#),
            ]),
        ),
        surface(
            "search-unknown-morphology",
            Draw::Steps(&[
                Step::Run("tool.search", r#"{"split": true}"#),
                Step::RunInTab("search.run", r#"{"text": "@aorst"}"#),
            ]),
        ),
        surface(
            "search-nothing-matches",
            Draw::Scene("search-nothing-matches-light-2x"),
        ),
        surface("notes-empty", Draw::Scene("notes-empty-light-2x")),
        surface(
            "passage-guide-empty",
            Draw::Scene("passage-guide-empty-light-2x"),
        ),
        surface(
            "passage-guide-loading",
            Draw::Scene("passage-guide-loading-light-2x"),
        ),
        surface(
            "passage-guide-error",
            Draw::Scene("passage-guide-error-light-2x"),
        ),
        surface(
            "exegetical-guide-empty",
            Draw::Scene("exegetical-guide-empty-light-2x"),
        ),
        surface(
            "exegetical-guide-loading",
            Draw::Scene("exegetical-guide-loading-light-2x"),
        ),
        surface(
            "exegetical-guide-error",
            Draw::Scene("exegetical-guide-error-light-2x"),
        ),
        surface("word-study-empty", Draw::Scene("word-study-empty-light-2x")),
        surface(
            "word-study-loading",
            Draw::Scene("word-study-loading-light-2x"),
        ),
        surface("word-study-error", Draw::Scene("word-study-error-light-2x")),
        surface(
            "word-study-chooser-loading",
            Draw::Scene("word-study-chooser-loading-light-2x"),
        ),
        surface(
            "word-study-chooser-error",
            Draw::Scene("word-study-chooser-error-light-2x"),
        ),
        surface("factbook-empty", Draw::Scene("factbook-empty-light-2x")),
        surface("factbook-loading", Draw::Scene("factbook-loading-light-2x")),
        surface("factbook-error", Draw::Scene("factbook-error-light-2x")),
        surface(
            "topic-guide-empty",
            Draw::Scene("topic-guide-empty-light-2x"),
        ),
        surface(
            "topic-guide-loading",
            Draw::Scene("topic-guide-loading-light-2x"),
        ),
        surface(
            "topic-guide-error",
            Draw::Scene("topic-guide-error-light-2x"),
        ),
        surface(
            "cross-references-empty",
            Draw::Scene("cross-references-empty-light-2x"),
        ),
        surface(
            "cross-references-loading",
            Draw::Scene("cross-references-loading-light-2x"),
        ),
        surface(
            "cross-references-error",
            Draw::Scene("cross-references-error-light-2x"),
        ),
        surface("atlas-empty", Draw::Scene("atlas-empty-light-2x")),
        surface(
            "atlas-nothing-in-the-library",
            Draw::Scene("atlas-nothing-in-the-library-light-2x"),
        ),
        surface("atlas-loading", Draw::Scene("atlas-loading-light-2x")),
        surface("atlas-error", Draw::Scene("atlas-error-light-2x")),
        surface(
            "timeline-nothing-in-the-library",
            Draw::Scene("timeline-nothing-in-the-library-light-2x"),
        ),
        surface("timeline-loading", Draw::Scene("timeline-loading-light-2x")),
        surface("timeline-error", Draw::Scene("timeline-error-light-2x")),
        surface(
            "resource-nothing-to-read",
            Draw::Scene("resource-nothing-to-read-light-2x"),
        ),
        surface("resource-error", Draw::Scene("resource-error-light-2x")),
        surface("contents-loading", Draw::Scene("contents-loading-light-2x")),
        surface("contents-empty", Draw::Scene("contents-empty-light-2x")),
        surface(
            "text-comparison-error",
            Draw::Scene("text-comparison-error-light-2x"),
        ),
        surface("favorites-empty", Draw::Scene("favorites-empty-light-2x")),
        surface("history-empty", Draw::Scene("history-empty-light-2x")),
        surface(
            "italic-words-in-a-commentary",
            Draw::Own(|| shoot_steps_with(italic_words)),
        ),
        surface(
            "a-highlight-over-several-lines",
            Draw::Scene("a-highlight-over-several-lines-light-2x"),
        ),
        surface(
            "the-jump-flash-over-several-lines",
            Draw::Scene("the-jump-flash-over-several-lines-light-2x"),
        ),
        surface(
            "a-note-marker-before-the-next-verse-number",
            Draw::Scene("a-note-marker-before-the-next-verse-number-light-2x"),
        ),
        surface(
            "passage-guide-in-a-side-panel",
            Draw::Scene("passage-guide-in-a-side-panel-light-2x"),
        ),
        surface(
            "about-page-in-a-side-panel",
            Draw::Own(|| shoot_steps_with(about_page)),
        ),
        surface(
            "text-comparison-beside-a-passage-guide",
            Draw::Scene("text-comparison-beside-a-passage-guide-light-2x"),
        ),
        surface(
            "atlas-in-a-side-panel",
            Draw::Scene("atlas-in-a-side-panel-light-2x"),
        ),
        surface(
            "timeline-in-a-side-panel",
            Draw::Scene("timeline-in-a-side-panel-light-2x"),
        ),
        sized(
            "search-in-a-side-panel",
            (1280.0, 800.0),
            Draw::Scene("search-in-a-side-panel-light-2x"),
        ),
        sized(
            "search-in-a-side-panel-larger-interface-size",
            (1280.0, 800.0),
            Draw::Own(|| search(search_side_panel_larger, &[])),
        ),
        sized(
            "search-analysis-in-a-side-panel",
            (1280.0, 800.0),
            Draw::Scene("search-analysis-in-a-side-panel-light-2x"),
        ),
        sized(
            "search-analysis-in-a-centre-panel",
            (1280.0, 800.0),
            Draw::Scene("search-analysis-in-a-centre-panel-light-2x"),
        ),
        sized(
            "library-search-in-a-side-panel",
            (1280.0, 800.0),
            Draw::Own(shoot_library_search_side),
        ),
        sized(
            "notes-in-a-side-panel",
            (1280.0, 800.0),
            Draw::Scene("notes-in-a-side-panel-light-2x"),
        ),
        sized(
            "bible-tab-in-a-side-panel",
            (1280.0, 800.0),
            Draw::Steps(&[
                Step::RunInPanelOf("resource.open", r#"{"id": "tagnt-grace"}"#, "Library"),
                Step::RunInTab("tab.go", r#"{"text": "Luke 1:30"}"#),
            ]),
        ),
        sized(
            "bible-and-commentary-larger-interface-size",
            (1280.0, 800.0),
            Draw::Steps(&[
                Step::Run("view.interface_size", r#"{"value": "larger"}"#),
                Step::Run("layout.builtin", r#"{"name": "Bible + Commentary"}"#),
            ]),
        ),
        sized(
            "settings-in-a-side-panel-keyboard-shortcuts",
            (1280.0, 800.0),
            Draw::Scene("settings-in-a-side-panel-keyboard-shortcuts-light-2x"),
        ),
        sized(
            "a-new-tab-at-the-end-of-a-full-tab-bar",
            (1280.0, 800.0),
            Draw::Own(|| shoot_steps_with(full_tab_bar)),
        ),
        surface(
            "front-page-bible-commentary-and-word-study",
            Draw::Own(|| shoot_front_page(FrontPage::Hero)),
        ),
        sized(
            "front-page-text-comparison",
            (1000.0, 625.0),
            Draw::Scene("front-page-text-comparison-light-2x"),
        ),
        sized(
            "front-page-interlinear",
            (1000.0, 625.0),
            Draw::Own(|| shoot_front_page(FrontPage::Interlinear)),
        ),
        sized(
            "front-page-word-info",
            (1000.0, 625.0),
            Draw::Own(|| shoot_front_page(FrontPage::Existing(word_info_on_created))),
        ),
        sized(
            "front-page-exegetical-guide",
            (1000.0, 625.0),
            Draw::Own(|| shoot_front_page(FrontPage::Existing(exegetical_guide_gen_1_1_alone))),
        ),
        sized(
            "front-page-search",
            (1000.0, 625.0),
            Draw::Own(|| shoot_front_page(FrontPage::Search)),
        ),
        sized(
            "front-page-notes-and-highlights",
            (1000.0, 625.0),
            Draw::Own(|| shoot_front_page(FrontPage::Existing(notes_and_highlights))),
        ),
        sized(
            "front-page-atlas",
            (1000.0, 625.0),
            Draw::Own(|| shoot_front_page(FrontPage::Existing(atlas_front_page))),
        ),
        sized(
            "front-page-timeline",
            (1000.0, 625.0),
            Draw::Own(|| shoot_front_page(FrontPage::Existing(timeline_front_page))),
        ),
        sized(
            "front-page-home-and-a-reading-plan",
            (1000.0, 625.0),
            Draw::Own(|| shoot_front_page(FrontPage::Home)),
        ),
        sized(
            "front-page-layouts",
            (1000.0, 625.0),
            Draw::Own(|| shoot_front_page(FrontPage::Layouts)),
        ),
    ]
}

/// Where the gallery's goldens are: Linux frames (ADR 0019 as amended by #374).
fn golden_dir() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("goldens/gallery")
}

/// The egui gallery's goldens.
fn egui_dir() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/previews/gallery")
}

/// `surface` drawn by `scene` in `look`: its 1× and 2× frames.
fn shoot(surface: &Surface, look: Look, scene: &dyn Fn() -> RgbaImage) -> [RgbaImage; 2] {
    GALLERY_SHOT.with(|s| {
        s.set(Some(GalleryShot {
            look,
            window: surface.window,
        }))
    });
    let two = scene();
    GALLERY_SHOT.with(|s| s.set(None));
    let one = take_one_x().unwrap_or_else(|| {
        panic!(
            "{}: its scene took no capture at 1× (it must end with `capture`)",
            surface.slug
        )
    });
    [one, two]
}

pub fn run() {
    let require = std::env::var("OBS_GPUI_REQUIRE_RENDERER").as_deref() == Ok("1");
    if let Err(why) = renderer_available() {
        let message = format!(
            "gallery: no headless renderer ({why}); on Linux install Mesa's Vulkan drivers \
             (mesa-vulkan-drivers)"
        );
        if require {
            eprintln!("FAIL: {message}");
            std::process::exit(1);
        }
        println!("{message}: skipped");
        return;
    }
    let only: Option<Vec<String>> = std::env::var("OBS_GPUI_GALLERY")
        .ok()
        .filter(|v| !v.is_empty())
        .map(|v| v.split(',').map(|s| s.trim().to_owned()).collect());
    let all = surfaces();
    let mut failures = check_complete(&all);
    if only.is_none() {
        let want = list(&all);
        let have = std::fs::read_to_string(list_path()).unwrap_or_default();
        if have != want {
            if support::bless() {
                std::fs::write(list_path(), &want)
                    .unwrap_or_else(|e| panic!("{}: {e}", list_path().display()));
                println!("gallery: wrote {}", list_path().display());
            } else {
                failures.push(format!(
                    "{} is not up to date; rerun with UPDATE_GOLDEN=1",
                    list_path().display()
                ));
            }
        }
    }
    let mut registry: BTreeMap<&'static str, Scene> = scenes().into_iter().collect();
    let frames = support::frame_dir().join("gallery");
    std::fs::create_dir_all(&frames).unwrap_or_else(|e| panic!("{}: {e}", frames.display()));
    let (mut drawn, mut written) = (0, Vec::new());
    for surface in &all {
        if only
            .as_ref()
            .is_some_and(|o| !o.iter().any(|s| s == surface.slug))
        {
            continue;
        }
        let own;
        let scene: &dyn Fn() -> RgbaImage = match surface.draw {
            Draw::Scene(name) => match registry.get(name) {
                Some(scene) => scene.as_ref(),
                None => {
                    failures.push(format!("{}: no scene {name}", surface.slug));
                    continue;
                }
            },
            Draw::Own(f) => {
                own = Box::new(f) as Scene;
                own.as_ref()
            }
            Draw::Steps(steps) => {
                own = Box::new(move || shoot_steps(steps));
                own.as_ref()
            }
        };
        drawn += 1;
        for (i, look) in LOOKS.into_iter().enumerate() {
            let shots = shoot(surface, look, scene);
            if i == 0 && matches!(surface.draw, Draw::Own(_) | Draw::Steps(_)) {
                let again = shoot(surface, look, scene);
                if again
                    .iter()
                    .zip(&shots)
                    .any(|(a, b)| a.as_raw() != b.as_raw())
                {
                    failures.push(format!("{}: two drawings in Light differ", surface.slug));
                }
            }
            for (image, scale) in shots.iter().zip(["1x", "2x"]) {
                let name = format!("{}-{}-{scale}", surface.slug, look.slug);
                save(image, &frames.join(format!("{name}.png")));
                written.push(format!("{name}.png"));
                if !support::not_blank(image) {
                    failures.push(format!("{name}: the frame is blank"));
                }
                if surface.note.is_empty()
                    && let Some(failure) = check_egui_size(&name, image)
                {
                    failures.push(failure);
                }
                if GOLDENS && let Some(failure) = check_golden_in(&golden_dir(), &name, image) {
                    failures.push(failure);
                }
            }
        }
        println!("gallery: {} drawn", surface.slug);
    }
    registry.clear();
    let _ = std::fs::remove_dir_all(search_cache());
    if GOLDENS && support::bless() && only.is_none() {
        remove_stale(&written);
    }
    println!(
        "gallery: {drawn} of {} surfaces drawn ({} images)",
        all.len(),
        written.len(),
    );
    if failures.is_empty() {
        println!(
            "gallery: passed ({}, goldens: {GOLDENS})",
            std::env::consts::OS
        );
    } else {
        for f in &failures {
            eprintln!("FAIL: {f}");
        }
        std::process::exit(1);
    }
}

/// Every egui gallery surface is in [`surfaces`] once, so any new surface
/// must be drawn here too.
fn check_complete(all: &[Surface]) -> Vec<String> {
    let mut failures = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for s in all {
        if !seen.insert(s.slug) {
            failures.push(format!("gallery: {} is listed twice", s.slug));
        }
    }
    let Ok(dir) = std::fs::read_dir(egui_dir()) else {
        return failures;
    };
    let egui: std::collections::BTreeSet<String> = dir
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix("-light-1x.png").map(str::to_owned)
        })
        .collect();
    for slug in &egui {
        if !seen.contains(slug.as_str()) {
            failures.push(format!(
                "gallery: the egui gallery's {slug} is not in `surfaces` \
                 (tests/rendering/gallery.rs)"
            ));
        }
    }
    for slug in &seen {
        if !egui.contains(*slug) {
            failures.push(format!("gallery: {slug} is not in the egui gallery"));
        }
    }
    failures
}

/// An image is the size of the egui gallery's of the same name, unless its surface carries a
/// note saying how it differs: a scene with a window of its own cannot differ unnoticed.
fn check_egui_size(name: &str, image: &RgbaImage) -> Option<String> {
    let (w, h) = image::image_dimensions(egui_dir().join(format!("{name}.png"))).ok()?;
    (image.dimensions() != (w, h)).then(|| {
        format!(
            "{name}: {} × {} px, egui's is {w} × {h}; draw it at egui's size or note why \
             (`Surface::noted`)",
            image.width(),
            image.height()
        )
    })
}

/// Remove the goldens no surface drew (a surface renamed or dropped).
fn remove_stale(written: &[String]) {
    let Ok(dir) = std::fs::read_dir(golden_dir()) else {
        return;
    };
    for entry in dir.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".png") && !written.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
            println!(
                "golden: removed {} (no surface draws it)",
                entry.path().display()
            );
        }
    }
}

/// One thing done to the gallery's launch before a [`Draw::Steps`] surface is captured, as the
/// egui gallery does it.
#[derive(Clone, Copy, Debug)]
pub enum Step {
    /// An engine command and its parameters (JSON).
    Run(&'static str, &'static str),
    /// [`Step::Run`] with the focused Tab as its `tab`.
    RunInTab(&'static str, &'static str),
    /// Jobs are no longer run: what waits for one stays loading (the egui `hold`).
    Hold,
    /// A click on the menu bar's menu of this name.
    Menu(&'static str),
    /// A click on the element of this accessible name (the lowest drawn, if several).
    Click(&'static str),
    /// A right click on the element of this accessible name whose GPUI path names this id (a
    /// Launcher: the egui gallery's `right_click` on its button).
    RightClickIn(&'static str, &'static str),
    /// A right click on the tab of this title.
    RightClickTab(&'static str),
    /// [`Step::Run`] with the Panel of the Tab of this title as its `panel`.
    RunInPanelOf(&'static str, &'static str, &'static str),
    /// A right click on a word in the reading pane of the Tab of this title.
    RightClickWord(&'static str, &'static str),
    /// The Find bar of the Tab of this title, with this text found.
    Find(&'static str, &'static str),
    /// A key, as GPUI writes it (`"alt-l"`; `secondary-` is Ctrl, or Cmd on macOS).
    Press(&'static str),
    /// Text typed into whatever has the keyboard.
    Type(&'static str),
    /// Ctrl held and Tab pressed: the Tab switcher.
    Switcher,
    /// The Tab of this title closed.
    CloseTab(&'static str),
    /// The pointer moved to this point (points).
    Pointer(f32, f32),
}

/// Jobs run and frames drawn until the panes' text is laid out and no job runs (when jobs
/// run), with time for the workers between frames.
fn settle(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>, jobs: bool) {
    let mut idle = 0;
    for _ in 0..400 {
        if jobs {
            cx.update(|cx| shell.update(cx, |s, _| while s.session().jobs().pump(16) > 0 {}));
        }
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        cx.run_until_parked();
        let busy = cx.update(|cx| {
            let sh = shell.read(cx);
            let s = sh.session();
            let held = sh.contents_panes().cache.hold;
            let panes = (s.workspace.tabs())
                .filter_map(|t| sh.pane(t.id))
                .any(|p| p.read(cx).view().has_pending());
            // An About page's Attribution is Resource text in a pane of its own.
            let attributions = (s.workspace.tabs())
                .filter_map(|t| sh.about_view(t.id))
                .filter_map(|a| a.read(cx).attribution().cloned())
                .any(|p| p.read(cx).view().has_pending());
            let notes = sh.notes_view().is_some_and(|v| v.read(cx).has_pending());
            let contents = sh.contents_panes().cache.is_building() && !held;
            let search = jobs && (s.search.is_building() || s.bible_search_running());
            panes || attributions || notes || contents || search
        });
        idle = if busy { 0 } else { idle + 1 };
        if idle >= 3 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
}

/// The Tab of title `title`.
fn tab_titled(
    cx: &mut HeadlessAppContext,
    shell: &Entity<Shell>,
    title: &str,
) -> obs_engine::TabId {
    cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .find(|t| t.title == title)
            .map(|t| t.id)
            .unwrap_or_else(|| panic!("no Tab {title:?}"))
    })
}

/// A press and release of `button` at `at`.
fn click_with(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    at: Point<Pixels>,
    button: MouseButton,
) {
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, cx);
        let modifiers = Modifiers::default();
        window.dispatch_event(
            MouseDownEvent {
                button,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        window.dispatch_event(
            MouseUpEvent {
                button,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap_or_else(|e| panic!("{e}"));
}

/// The centre of the lowest drawn element named `label` (and, if `path` is given, with it in
/// its element path).
fn spot(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    label: &str,
    path: Option<&str>,
) -> Point<Pixels> {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .filter(|e| e.label() == Some(label) && e.visible())
            .filter(|e| path.is_none_or(|p| format!("{:?}", e.path()).contains(p)))
            .max_by(|a, b| {
                f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
            })
            .unwrap_or_else(|| panic!("{label:?} is not drawn"))
            .bounds()
            .center()
    })
    .unwrap_or_else(|e| panic!("{e}"))
}

fn step(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    step: Step,
    jobs: &mut bool,
) {
    let params = |json: &str| -> serde_json::Value {
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"))
    };
    match step {
        Step::Run(id, json) => run_all(cx, shell, &[(id, params(json))]),
        Step::RunInTab(id, json) => {
            let tab = cx.update(|cx| shell.read(cx).session().workspace.focused());
            let mut p = params(json);
            p["tab"] = json!(tab.expect("a focused Tab").0);
            run_all(cx, shell, &[(id, p)]);
        }
        Step::RunInPanelOf(id, json, title) => {
            let tab = tab_titled(cx, shell, title);
            let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(tab));
            let mut p = params(json);
            p["panel"] = json!(panel.expect("the Tab's Panel").0);
            run_all(cx, shell, &[(id, p)]);
        }
        Step::Hold => *jobs = false,
        Step::Menu(name) => {
            let at = spot(cx, handle, name, Some(&format!("menu-{name}")));
            click_with(cx, handle, at, MouseButton::Left);
        }
        Step::Click(label) => {
            let at = spot(cx, handle, label, None);
            click_with(cx, handle, at, MouseButton::Left);
        }
        Step::RightClickIn(label, path) => {
            let at = spot(cx, handle, label, Some(path));
            click_with(cx, handle, at, MouseButton::Right);
        }
        Step::RightClickTab(title) => {
            let at = cx
                .update_window(handle, |_, window, cx| {
                    window.frame(cx);
                    window
                        .find_all_by_role(gpui_kit::Role::Tab)
                        .into_iter()
                        .find(|e| e.label() == Some(title))
                        .unwrap_or_else(|| panic!("no tab {title:?}"))
                        .bounds()
                        .center()
                })
                .unwrap_or_else(|e| panic!("{e}"));
            click_with(cx, handle, at, MouseButton::Right);
        }
        Step::RightClickWord(title, word) => {
            let tab = tab_titled(cx, shell, title);
            let pane = cx.update(|cx| shell.read(cx).pane(tab).expect("a reading pane").clone());
            let at = word_spot(cx, &pane, word, 0);
            click_with(cx, handle, at, MouseButton::Right);
        }
        Step::Find(title, text) => {
            let tab = tab_titled(cx, shell, title);
            let pane = cx.update(|cx| shell.read(cx).pane(tab).expect("a reading pane").clone());
            cx.update(|cx| {
                pane.update(cx, |p, cx| {
                    p.open_find(Some(text.into()));
                    cx.notify();
                })
            });
            frames_until(cx, handle, |cx| {
                cx.update(|cx| {
                    matches!(
                        pane.read(cx).find().map(|b| b.status()),
                        Some(FindStatus::Found {
                            current: Some(_),
                            ..
                        })
                    )
                })
            });
        }
        Step::Press(key) => {
            cx.update_window(handle, |_, window, cx| window.press(key, cx))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        Step::Type(text) => {
            cx.update_window(handle, |_, window, cx| window.type_text(text, cx))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        Step::Switcher => {
            cx.update_window(handle, |_, window, cx| {
                window.hold(
                    Modifiers {
                        control: true,
                        ..Modifiers::default()
                    },
                    cx,
                );
                window.press("ctrl-tab", cx);
            })
            .unwrap_or_else(|e| panic!("{e}"));
        }
        Step::CloseTab(title) => {
            let tab = tab_titled(cx, shell, title);
            run_all(cx, shell, &[("tab.close", json!({ "tab": tab.0 }))]);
        }
        Step::Pointer(x, y) => {
            let _ = cx.update_window(handle, |_, window, cx| {
                window.pointer_move(point(px(x), px(y)), cx);
            });
        }
    }
}

/// The egui gallery's launch, drawn by GPUI: a fresh window in the gallery's Look, motion
/// reduced, the default layout (the ★ Bible, then the Library and Word Info), its text laid
/// out, the pointer parked in the window's bottom-right corner; then `steps`, the frames
/// settled after each; one capture (and one at 1×).
fn shoot_steps(steps: &[Step]) -> RgbaImage {
    shoot_launch(|cx, handle, shell, jobs| {
        for s in steps {
            step(cx, handle, shell, *s, jobs);
            settle(cx, handle, shell, *jobs);
        }
    })
}

/// [`shoot_steps`] with `setup` done instead of steps.
fn shoot_steps_with(setup: Setup) -> RgbaImage {
    shoot_launch(|cx, handle, shell, jobs| {
        setup(cx, handle, shell);
        settle(cx, handle, shell, *jobs);
    })
}

fn shoot_launch(
    then: impl FnOnce(&mut HeadlessAppContext, AnyWindowHandle, &Entity<Shell>, &mut bool),
) -> RgbaImage {
    let (session, lab) = scene_session("render-light");
    shoot_session(session, lab, then)
}

fn shoot_session(
    session: obs_engine::Session,
    lab: support::Lab,
    then: impl FnOnce(&mut HeadlessAppContext, AnyWindowHandle, &Entity<Shell>, &mut bool),
) -> RgbaImage {
    shoot_session_with(session, lab, then, |_, _| {})
}

fn shoot_session_with(
    session: obs_engine::Session,
    lab: support::Lab,
    then: impl FnOnce(&mut HeadlessAppContext, AnyWindowHandle, &Entity<Shell>, &mut bool),
    before_capture: impl Fn(&mut HeadlessAppContext, AnyWindowHandle),
) -> RgbaImage {
    let mut cx = context();
    let (handle, shell) = open_scene_session(&mut cx, "light", session);
    run_all(
        &mut cx,
        &shell,
        &[
            ("view.reduce_motion", json!({ "on": true })),
            ("layout.reset", json!({})),
        ],
    );
    let mut jobs = true;
    settle(&mut cx, handle, &shell, jobs);
    past_flash(&mut cx, handle);
    let (w, h) = window_size(None);
    let _ = cx.update_window(handle, |_, window, cx| {
        window.pointer_move(point(px(w - 5.0), px(h - 5.0)), cx);
    });
    then(&mut cx, handle, &shell, &mut jobs);
    past_flash(&mut cx, handle);
    for _ in 0..3 {
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
    }
    let image = capture_with(&mut cx, handle, &shell, before_capture);
    close(cx, shell, lab);
    image
}

#[derive(Clone, Copy)]
enum FrontPage {
    Hero,
    Interlinear,
    Search,
    Home,
    Layouts,
    Existing(StudySetup),
}

/// The hero and features over egui's real Starter excerpts.
fn shoot_front_page(scene: FrontPage) -> RgbaImage {
    let (mut session, lab) = scene_session("render-front-page");
    support::only(
        &mut session,
        &lab,
        &obs_engine::testing::front_page::library(),
    );
    if matches!(scene, FrontPage::Search) {
        session.set_search_cache_dir(search_cache());
        session.refresh_search_indexes();
    }
    shoot_session(session, lab, |cx, handle, shell, jobs| {
        match scene {
            FrontPage::Existing(setup) => *jobs = setup(cx, handle, shell),
            FrontPage::Hero => {
                run_all(
                    cx,
                    shell,
                    &[("layout.builtin", json!({"name": "Bible + Commentary"}))],
                );
                settle(cx, handle, shell, *jobs);
                focus_kind(cx, shell, obs_engine::TabKind::Resource("mhc".into()));
                run_all(
                    cx,
                    shell,
                    &[(
                        "guide.word_study",
                        json!({"strongs": "H1254", "split": true}),
                    )],
                );
            }
            FrontPage::Interlinear => {
                let tab = open_resource(cx, shell, "tahot", Some("Gen 1:1"), false);
                run_all(
                    cx,
                    shell,
                    &[("tab.interlinear", json!({"tab": tab.0, "on": true}))],
                );
                alone(cx, shell);
            }
            FrontPage::Search => {
                run_all(cx, shell, &[("tool.search", json!({"split": true}))]);
                let tab = cx.update(|cx| {
                    shell
                        .read(cx)
                        .session()
                        .workspace
                        .focused()
                        .expect("Search Tab")
                });
                run_all(
                    cx,
                    shell,
                    &[("search.run", json!({"tab": tab.0, "text": "light"}))],
                );
                alone(cx, shell);
            }
            FrontPage::Home => {
                run_all(
                    cx,
                    shell,
                    &[
                        ("reading_plan.create", json!({"template": "nt-90-days"})),
                        (
                            "home.move_card",
                            json!({"card": "verse_of_the_day", "to": 5}),
                        ),
                        ("home.open", json!({"split": true})),
                    ],
                );
                alone(cx, shell);
                cx.advance_clock(std::time::Duration::from_secs(10));
                cx.run_until_parked();
            }
            FrontPage::Layouts => {
                let library = tab_titled(cx, shell, "Library");
                run_all(cx, shell, &[("panel.close", json!({"tab": library.0}))]);
                settle(cx, handle, shell, *jobs);
                step(cx, handle, shell, Step::Press("alt-y"), jobs);
            }
        }
        settle(cx, handle, shell, *jobs);
    })
}

/// Egui's reference preview scenarios: open the cross-reference note, then hover its
/// first link. The long Psalm preview is clipped at both the verse count and the height.
fn shoot_note_preview(shortened: bool) -> RgbaImage {
    let (session, lab) = scene_session("render-footnote-preview");
    let (id, reference, heading) = if shortened {
        ("psalm-119", "Ps 119:1", "Ps 119:1-26")
    } else {
        ("bsb", "Gen 1:1", "Gen 1:3")
    };
    shoot_session_with(
        session,
        lab,
        |cx, handle, shell, jobs| {
            if shortened {
                let psalm = obs_engine::testing::front_page::long_psalm_119();
                cx.update(|cx| {
                    shell.update(cx, |s, _| {
                        let library = &mut s.session_mut().library;
                        let path = library
                            .directory()
                            .expect("the gallery library")
                            .join("psalm-119.obr");
                        obs_store::write_obr(&psalm, &path).expect("write Psalm fixture");
                        library.add_file(&path).expect("add Psalm fixture");
                    })
                });
                run_all(
                    cx,
                    shell,
                    &[("library.move", json!({"id": "psalm-119", "to": 0}))],
                );
            }
            run_all(
                cx,
                shell,
                &[("resource.open", json!({"id": id, "split": true}))],
            );
            settle(cx, handle, shell, *jobs);
            let tab = cx.update(|cx| {
                shell
                    .read(cx)
                    .session()
                    .workspace
                    .focused()
                    .expect("the opened Bible")
            });
            run_all(
                cx,
                shell,
                &[("tab.go", json!({"tab": tab.0, "text": reference}))],
            );
            settle(cx, handle, shell, *jobs);
            past_flash(cx, handle);
            let marker = cx.update(|cx| {
                shell
                    .read(cx)
                    .pane(tab)
                    .expect("a reading pane")
                    .read(cx)
                    .footnote_markers()
                    .iter()
                    .find(|m| m.kind == obs_model::NoteKind::CrossReference)
                    .expect("a cross-reference marker")
                    .rect
                    .center()
            });
            click_with(cx, handle, marker, MouseButton::Left);
        },
        |cx, handle| {
            // Scaling can move the link out from under the pointer. Re-hit-test each scale.
            let link_at = |cx: &mut HeadlessAppContext| {
                cx.update_window(handle, |_, window, _| {
                    window
                        .elements()
                        .into_iter()
                        .find(|e| {
                            e.visible()
                                && e.role() == Some(gpui_kit::Role::Link)
                                && format!("{:?}", e.path()).contains("footnote-link")
                        })
                        .map(|link| link.bounds().center())
                })
                .expect("the gallery window")
            };
            frames_until(cx, handle, |cx| link_at(cx).is_some());
            let at = link_at(cx).expect("the note's reference link");
            cx.update_window(handle, |_, window, cx| window.pointer_move(at, cx))
                .expect("the gallery window");
            // The preview is read on a worker and drawn under its ★ Bible's row (#496).
            frames_until(cx, handle, |cx| {
                let laid = obs_ui_gpui::reading::observed::snippets()
                    .into_iter()
                    .any(|t| {
                        if shortened {
                            t.starts_with("Verse 1:") && t.contains("Verse 20:")
                        } else {
                            !t.is_empty()
                        }
                    });
                laid && cx
                    .update_window(handle, |_, window, _| {
                        let texts = gpui_base::test_support::texts(window);
                        texts.iter().any(|t| t.visible() && t.text() == heading)
                            && texts.iter().any(|t| {
                                t.visible()
                                    && format!("{:?}", t.path()).contains("preview-preferred-bible")
                            })
                            && (!shortened
                                || window.elements().into_iter().any(|e| {
                                    e.visible()
                                        && e.label()
                                            == Some(obs_ui_gpui::references::PREVIEW_SHORTENED)
                                }))
                    })
                    .expect("the gallery window")
            });
        },
    )
}

/// Egui's panel-fit Library Search case: one JFB paragraph with a long title, queried
/// next to the KJV in the default layout.
fn shoot_library_search_side() -> RgbaImage {
    shoot_launch(|cx, handle, shell, jobs| {
        use obs_scripture::{Book, Passage, Verse};
        let jfb = obs_engine::testing::commentary(
            "jfb",
            "Commentary Critical and Explanatory on the Whole Bible",
            "JFB",
            &[(
                Passage::verse(Verse::new(Book::John, 3, 16)),
                None,
                "16. For God so loved the world--What proclamation of the Gospel has been so oft \
                 on the lips of missionaries and preachers in every age?",
            )],
        );
        cx.update(|cx| {
            shell.update(cx, |s, _| {
                let session = s.session_mut();
                let dir = session
                    .library
                    .directory()
                    .expect("the gallery library")
                    .to_path_buf();
                let path = dir.join("jfb.obr");
                obs_store::write_obr(&jfb, &path).expect("write JFB fixture");
                session.library.add_file(&path).expect("add JFB fixture");
                session.set_search_cache_dir(search_cache());
                session.refresh_search_indexes();
            })
        });
        settle(cx, handle, shell, *jobs);
        let panel = tab_titled(cx, shell, "Library");
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let panel = s
                    .session()
                    .workspace
                    .panel_of(panel)
                    .expect("the side Panel");
                let tab = open_search(s, json!({ "panel": panel.0 }));
                assert!(
                    s.run("search.mode", &json!({ "tab": tab.0, "value": "library" }))
                        .is_some()
                );
                assert!(
                    s.run(
                        "search.run",
                        &json!({ "tab": tab.0, "text": "proclamation" })
                    )
                    .is_some()
                );
                cx.notify();
            });
        });
        settle(cx, handle, shell, *jobs);
        frames_until(cx, handle, |cx| {
            cx.update_window(handle, |_, window, _| {
                window.elements().into_iter().any(|e| {
                    e.visible()
                        && e.label().is_some_and(|label| {
                            label.starts_with("JFB — ") && label.ends_with(" · 1 hit")
                        })
                })
            })
            .expect("the gallery window")
        });
    })
}

/// The panel-fit case of a full tab bar: every other Resource opened in the KJV's Panel, then
/// a Passage Guide on John 3:16 at its end (the egui `panel_fit` `full_tab_bar`).
fn full_tab_bar(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let kjv = (s.session().workspace.tabs())
                .find(|t| t.title == "KJV")
                .map(|t| t.id)
                .expect("the KJV's Tab");
            let main = s.session().workspace.panel_of(kjv).expect("its Panel");
            let ids: Vec<String> = (s.session().library.entries().iter())
                .map(|e| e.manifest.resource_id.clone())
                .filter(|id| id != "kjv-strongs")
                .collect();
            for id in ids {
                s.run("resource.open", &json!({ "id": id, "panel": main.0 }))
                    .unwrap_or_else(|| panic!("{id} did not open"));
            }
            s.run(
                "guide.passage_guide",
                &json!({ "passage": "Jn 3:16", "panel": main.0 }),
            );
            cx.notify();
        })
    });
}

/// [`shoot_search`], its indexes' cache (shared by the run's Search scenes) warmed first: a
/// Library search over a cold cache shows Resources still indexing in its first drawing.
fn search(setup: SearchSetup, clicks: SearchClicks) -> RgbaImage {
    thread_local! {
        static WARM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if !WARM.with(std::cell::Cell::get) {
        let _ = shoot_search(search_library, &[], &search_cache());
        let _ = take_one_x();
        WARM.with(|w| w.set(true));
    }
    shoot_search(setup, clicks, &search_cache())
}

/// The egui gallery's `offer_updates`: this is version 1.2.3, and the release source (a mock:
/// nothing reaches the network) has published `tag`, with release notes.
fn offer_updates(cx: &mut HeadlessAppContext, shell: &Entity<Shell>, tag: &str) {
    use obs_engine::testing::{MockRelease, MockReleases};
    let releases = std::sync::Arc::new(MockReleases::new());
    releases.publish(&[MockRelease::with_archive(
        tag,
        "## What's new\n\nSearch is faster.\n\n- Notes are kept when a Resource is updated\n\
         - A crash on start is fixed",
        b"new app",
    )]);
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            let session = s.session_mut();
            session.set_fetch(releases);
            session.set_update_source(MockReleases::source());
            session.set_current_version(
                obs_engine::updates::Version::parse("1.2.3").expect("a version"),
            );
        })
    });
}

/// Help → Check for updates with v1.3.0 published: the Update notice.
fn update_available(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    offer_updates(cx, shell, "v1.3.0");
    run_all(cx, shell, &[("help.check_for_updates", json!({}))]);
    settle(cx, handle, shell, true);
}

/// The egui gallery's Page tone hint: the Look's light Page tone (Sepia), or else Paper, chosen;
/// the theme turned light, dark, then back to the Look's; the hint open, unanswered. The
/// commands are run on the Shell itself: [`run_all`] puts any `view.theme` in the Look.
fn page_tone_hint(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    let look = gallery_shot().expect("drawn by the gallery").look;
    let tone = match look.page_tone {
        "auto" => "paper",
        chosen => chosen,
    };
    let run = |cx: &mut HeadlessAppContext, id: &str, value: &str| {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                assert!(
                    s.run(id, &json!({ "value": value })).is_some(),
                    "{id} {value}"
                );
                cx.notify();
            })
        });
    };
    run(cx, "view.page_tone", tone);
    for theme in ["light", "dark", look.theme] {
        run(cx, "view.theme", theme);
        for _ in 0..2 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
    }
    assert!(
        cx.update(|cx| shell.read(cx).page_tone_hint().is_some()),
        "the Page tone hint is open"
    );
}

/// The first launch that checks by itself says so, once (the newest release is this one).
fn update_checks_note(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    offer_updates(cx, shell, "v1.2.3");
    cx.update(|cx| shell.update(cx, |s, _| s.arm_launch_update_check()));
    let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
    cx.advance_clock(std::time::Duration::from_secs_f64(
        obs_engine::updates::LAUNCH_CHECK_DELAY_SECS + 1.0,
    ));
    for _ in 0..200 {
        settle(cx, handle, shell, true);
        if cx.update(|cx| shell.read(cx).session().updates().first_run_note()) {
            break;
        }
        cx.advance_clock(std::time::Duration::from_millis(100));
    }
}

/// A Search Tab whose search failed (the egui pane state sets the error by hand: no engine path
/// fails a search).
fn search_error(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    run_all(cx, shell, &[("tool.search", json!({ "split": true }))]);
    settle(cx, handle, shell, true);
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let ws = &mut s.session_mut().workspace;
            let tab = ws.focused().expect("the Search Tab");
            let t = ws.tab_mut(tab).expect("its Tab");
            t.search.query = "God".into();
            t.search.error = Some(obs_engine::bible_search::InlineError {
                field: obs_engine::bible_search::ErrorField::Search,
                message: DETAIL.into(),
                span: None,
            });
            cx.notify();
        })
    });
}

/// A fetch that always fails, as with no network (the egui pane states' `Offline`).
#[derive(Debug)]
struct Offline;

impl obs_engine::sword_repo::Fetch for Offline {
    fn get(
        &self,
        _: &str,
        _: obs_engine::sword_repo::Progress<'_>,
    ) -> Result<Vec<u8>, obs_engine::sword_repo::FetchError> {
        Err(obs_engine::sword_repo::FetchError::Network(DETAIL.into()))
    }

    fn size(&self, _: &str) -> Result<Option<u64>, obs_engine::sword_repo::FetchError> {
        Err(obs_engine::sword_repo::FetchError::Network(DETAIL.into()))
    }
}

fn offline(cx: &mut HeadlessAppContext, shell: &Entity<Shell>) {
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.session_mut().set_fetch(std::sync::Arc::new(Offline));
        })
    });
}

/// Get Resources, its catalog refreshed with no network.
fn get_resources_offline(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
) {
    offline(cx, shell);
    run_all(
        cx,
        shell,
        &[
            ("library.get_resources", json!({ "split": true })),
            ("getbibles.refresh", json!({})),
        ],
    );
    settle(cx, handle, shell, true);
}

/// The Starter library, its list checked with no network.
fn starter_library_error(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
) {
    offline(cx, shell);
    run_all(
        cx,
        shell,
        &[
            ("library.starter", json!({ "split": true })),
            ("starter.check", json!({})),
        ],
    );
    settle(cx, handle, shell, true);
}

/// The egui gallery's Commentary on Psalm 119 with italic words, as the Starter library's
/// Matthew Henry converter makes them (its `mhc_psalm_119`, #305).
fn mhc_psalm_119() -> obs_model::Resource {
    let mut manifest = obs_model::Manifest::new(
        "mhc-ps119",
        "Matthew Henry on Psalm 119 (test)",
        "MHC",
        obs_model::ResourceType::Commentary,
        "en",
    );
    manifest.license = "LicenseRef-PublicDomain".into();
    let mut import = obs_formats::StudyImport::new(manifest);
    obs_formats::import_mhc(
        &mut import,
        "<mediawiki><page><title>MHC/Volume 3/Psalms/Chapter 119</title><revision><text>\
         ==Verses 105-106==\n\
         {{sup|105}} NUN. Thy word '' is'' a lamp unto my feet, and a light unto my path.\n\n\
         Observe here, 1. The nature of the word of God, and the great intention of giving it \
         to the world; it is a\n'' lamp and a light.'' It discovers to us, concerning God and \
         ourselves, that which otherwise we could not have known. 2. The use we should make of \
         it. It must be not only a '' light to our eyes,'' to gratify them, and fill our heads \
         with speculations, but a '' light to our feet'' and\n'' to our path,'' to direct us \
         in the right ordering of our conversation.\n\n\
         {{sup|106}} I have sworn, and I will perform '' it,'' that I will keep thy righteous \
         judgments.\n\
         </text></revision></page></mediawiki>",
    )
    .expect("the Commentary imports");
    import.finish().expect("the Commentary is built").0
}

/// The Commentary above in the Library, open beside the KJV at Ps 119:105 (the egui gallery's
/// `open_mhc_psalm_119`).
fn italic_words(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let library = &mut s.session_mut().library;
            let path = library
                .directory()
                .expect("the library's folder")
                .join("mhc-ps119.obr");
            obs_store::write_obr(&mhc_psalm_119(), &path).expect("written");
            library.add_file(&path).expect("added");
            let tab = s
                .run(
                    "resource.open",
                    &json!({ "id": "mhc-ps119", "split": true }),
                )
                .and_then(|v| v["tab"].as_u64())
                .expect("the Commentary's Tab");
            s.run("tab.go", &json!({ "tab": tab, "text": "Ps 119:105" }));
            cx.notify();
        })
    });
}

/// The narrow-Panel case's TAGNT, with its long title, edition and attribution (the egui
/// `narrow_panels` `tagnt`).
fn long_tagnt() -> obs_model::Resource {
    let mut r = obs_engine::testing::tagnt_grace();
    let m = &mut r.manifest;
    m.resource_id = "tagnt".into();
    m.title = "Greek New Testament (STEPBible TAGNT)".into();
    m.abbreviation = "TAGNT".into();
    m.license = "CC-BY-4.0".into();
    m.publisher = Some("STEPBible.org, based on work at Tyndale House Cambridge".into());
    m.edition = Some(
        "Translators Amalgamated Greek NT: the words of NA27 in NA28 spelling, with NA verse \
         numbers (STEPBible-Data commit 5de0a47, 2026-11-02)"
            .into(),
    );
    m.source_url = Some("https://STEPBible.github.io/STEPBible-Data/".into());
    m.attribution = "Translators Amalgamated Greek NT (TAGNT), data created by \
                     www.STEPBible.org based on work at Tyndale House Cambridge, licensed CC BY \
                     4.0 (https://creativecommons.org/licenses/by/4.0/). Credit: STEP Bible, \
                     www.STEPBible.org. Source of this data: \
                     https://STEPBible.github.io/STEPBible-Data"
        .into();
    m.changes = Some(
        "Converted from STEPBible's tab-separated TAGNT files to the Open Bible resource \
         format. The text is the words TAGNT marks as in NA27, including its double-bracketed \
         passages; where TAGNT gives the NA27 word only as a variant of another edition's, the \
         NA27 word is used. Each word keeps its dStrong numbers (leading zeros removed) and \
         morphology codes."
            .into(),
    );
    m.origin = obs_model::Origin::Starter;
    r
}

/// The narrow-Panel case of an About page: the long-titled TAGNT's, in the side Panel.
fn about_page(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let library = &mut s.session_mut().library;
            let path = library
                .directory()
                .expect("the library's folder")
                .join("tagnt.obr");
            obs_store::write_obr(&long_tagnt(), &path).expect("written");
            library.add_file(&path).expect("added");
            s.run("resource.about", &json!({ "id": "tagnt" }));
            cx.notify();
        })
    });
}

/// The panel-fit case of Search in a side Panel at a Larger Interface size.
fn search_side_panel_larger(s: &mut Shell) -> obs_engine::TabId {
    assert!(
        s.run("view.interface_size", &json!({ "value": "larger" }))
            .is_some()
    );
    search_side_panel(s)
}
