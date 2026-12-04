# The Screenshot gallery drawn by GPUI

<!-- Written by `cargo xtask gallery --gpui --bless` (crates/ui-gpui/tests/rendering/gallery.rs); do not edit. -->

How GPUI draws each surface of the egui gallery (docs/previews/gallery.md) for the goldens in `gallery/`: a scene of the rendering test (by its golden's name), the gallery's own steps from the egui gallery's launch, or not yet (and why). docs/dev/screenshot-gallery.md has more.

| Surface | Drawn by | Note |
|---|---|---|
| `tab-library` | scene `tab-library` |  |
| `tab-resource-interlinear` | scene `tab-resource-interlinear` |  |
| `tab-about-a-resource` | scene `tab-about-a-resource` |  |
| `tab-import-report` | scene `tab-import-report` |  |
| `tab-get-resources` | scene `tab-get-resources` |  |
| `tab-starter-library` | scene `tab-starter-library` |  |
| `tab-credits` | scene `tab-credits` |  |
| `tab-home` | the gallery's launch and steps |  |
| `tab-keyboard-shortcuts` | scene `tab-keyboard-shortcuts` |  |
| `tab-settings` | scene `tab-settings` |  |
| `tab-back-up-restore` | scene `tab-back-up-restore` |  |
| `tab-user-guide` | scene `tab-user-guide` |  |
| `tab-passage-guide` | scene `tab-passage-guide` |  |
| `tab-word-study` | scene `tab-word-study` |  |
| `tab-factbook` | scene `tab-factbook` |  |
| `tab-exegetical-guide` | scene `tab-exegetical-guide` |  |
| `tab-topic-guide` | scene `tab-topic-guide` |  |
| `tab-search` | the gallery's launch and steps |  |
| `tab-text-comparison` | scene `tab-text-comparison` |  |
| `tab-notes` | scene `tab-notes` |  |
| `tab-word-info` | scene `tab-word-info` |  |
| `tab-cross-references` | scene `tab-cross-references` |  |
| `tab-favorites` | scene `tab-favorites` |  |
| `tab-history` | scene `tab-history` |  |
| `tab-reading-plans` | scene `tab-reading-plans` |  |
| `tab-atlas` | scene `tab-atlas` |  |
| `tab-timeline` | scene `tab-timeline` |  |
| `library-rows-narrow-panel` | the gallery's launch and steps |  |
| `library-rows-larger-interface-size` | scene `library-rows-larger-interface-size` | egui's gallery enlarges its window by the Interface size (1750 × 1125); GPUI scales inside the same 1400 × 900 window, as the app does (intended) |
| `library-rows-filter-match-in-a-cut-title` | the gallery's launch and steps |  |
| `get-resources-lexicons-section-gaps` | scene `get-resources-lexicons-section-gaps` |  |
| `get-resources-rows-beside-the-scroll-bar` | the gallery's launch and steps |  |
| `starter-library-rows-beside-the-scroll-bar` | the gallery's launch and steps |  |
| `library-an-import-with-no-language-or-licence` | scene `library-an-import-with-no-language-or-licence` |  |
| `about-licence-in-words-and-source-link` | scene `about-licence-in-words-and-source-link` |  |
| `import-report-the-file-does-not-exist` | scene `import-report-the-file-does-not-exist` |  |
| `timeline-crowded-1-kings-6` | scene `timeline-crowded-1-kings-6` |  |
| `timeline-crowded-in-the-right-panel` | scene `timeline-crowded-in-the-right-panel` |  |
| `timeline-crowded-whole` | scene `timeline-crowded-whole` |  |
| `factbook-map-a-place-s-several-locations` | scene `factbook-map-a-place-s-several-locations` |  |
| `library-pane` | the gallery's launch and steps |  |
| `library-pane-searching` | not yet | the Library Launcher's pane is a menu of its items, with no search field (docs/dev/ui-gpui.md, The chrome, Not yet); #478 |
| `guides-pane` | the gallery's launch and steps |  |
| `tools-pane` | the gallery's launch and steps |  |
| `layouts-pane` | the gallery's launch and steps |  |
| `command-box` | the gallery's launch and steps |  |
| `view-menu` | the gallery's launch and steps |  |
| `help-menu` | the gallery's launch and steps |  |
| `first-run-tour` | scene `first-run-tour` |  |
| `customize-toolbar` | the gallery's launch and steps |  |
| `fonts` | scene `fonts` |  |
| `highlight-styles` | scene `highlight-styles` |  |
| `theme-editor` | scene `theme-editor` |  |
| `copy-verses` | scene `copy-verses` |  |
| `new-collection` | scene `new-collection` |  |
| `right-click-menu` | the gallery's launch and steps |  |
| `file-menu` | the gallery's launch and steps |  |
| `edit-menu` | the gallery's launch and steps |  |
| `view-menu-theme` | the gallery's launch and steps |  |
| `view-menu-reading-layout` | the gallery's launch and steps |  |
| `view-menu-notebooks-in-text` | scene `view-menu-notebooks-in-text` |  |
| `go-menu` | the gallery's launch and steps |  |
| `tools-menu` | the gallery's launch and steps |  |
| `window-menu-recently-closed` | the gallery's launch and steps |  |
| `window-menu-go-to-panel` | the gallery's launch and steps |  |
| `toolbar-menu-position` | the gallery's launch and steps |  |
| `toolbar-menu-left-expanded` | the gallery's launch and steps |  |
| `more-launchers` | the gallery's launch and steps |  |
| `toolbar-auto-hidden-shown-at-its-edge` | the gallery's launch and steps |  |
| `selection-toolbar` | scene `selection-toolbar` |  |
| `note-editor` | scene `note-editor` |  |
| `footnote-popover` | scene `footnote-popover` |  |
| `reference-preview` | scene `reading-reference-preview` | GPUI's scene hovers a Bible reference in a Commentary; egui's hovers the link in the BSB's cross-reference note; #483 |
| `reference-preview-shortened` | not yet | needs the egui footnotes_ui long Psalm 119 fixture and a hover on a footnote's reference link; no GPUI scene yet; #483 |
| `command-box-a-hebrew-lemma` | the gallery's launch and steps |  |
| `tab-switcher` | the gallery's launch and steps |  |
| `find-bar` | the gallery's launch and steps |  |
| `move-note` | scene `move-note` |  |
| `delete-notebook` | scene `delete-notebook` |  |
| `remove-a-resource` | scene `remove-a-resource` |  |
| `save-layout-as` | scene `save-layout-as` |  |
| `import-a-resource` | scene `import-a-resource` |  |
| `visual-filters` | scene `visual-filters` |  |
| `language-chooser` | the gallery's launch and steps |  |
| `page-tone-hint` | a scene of the gallery's own |  |
| `update-available` | a scene of the gallery's own |  |
| `update-checks-note` | a scene of the gallery's own |  |
| `about-open-bible` | scene `about-open-bible` |  |
| `tab-menu-add-to-favorites-folder` | scene `tab-menu-add-to-favorites-folder` |  |
| `text-size-popover` | scene `text-size-popover` |  |
| `add-tab-menu` | scene `add-tab-menu` |  |
| `tab-right-click-menu` | the gallery's launch and steps |  |
| `link-set-menu` | scene `link-set-menu` |  |
| `parallel-resources-chooser` | scene `parallel-resources-menu` | GPUI's scene opens the chooser of a test Bible linked to a Hebrew-numbered one; egui's opens the KJV's in the default layout; #483 |
| `filters-menu` | scene `filters-menu` |  |
| `interlinear-lines-menu` | scene `interlinear-lines-menu` |  |
| `text-comparison-add-a-bible` | scene `text-comparison-add-a-bible` |  |
| `library-row-menu-collections` | scene `library-row-menu-collections` |  |
| `notebook-menu` | scene `notebook-menu` |  |
| `note-card-menu-move-to-notebook` | scene `note-card-menu-move-to-notebook` |  |
| `highlight-card-menu-highlight-style` | scene `highlight-card-menu-highlight-style` |  |
| `notes-export-menu` | scene `notes-export-menu` |  |
| `favorite-menu-move-to-folder` | scene `favorite-menu-move-to-folder` |  |
| `search-recent` | a scene of the gallery's own |  |
| `search-scope-presets` | a scene of the gallery's own |  |
| `search-add-a-bible` | scene `search-add-a-bible` |  |
| `search-choose-resources` | a scene of the gallery's own |  |
| `search-morphology-chooser` | scene `search-morphology-chooser` |  |
| `search-notebook-chooser` | scene `search-notebook-chooser` |  |
| `search-chart-chooser` | scene `search-chart-chooser` |  |
| `saved-search-menu` | scene `saved-search-menu` |  |
| `highlight-styles-palette-chooser` | scene `highlight-styles-palette-chooser` |  |
| `highlight-styles-look-chooser` | scene `highlight-styles-look-chooser` |  |
| `highlight-styles-colour-presets` | scene `highlight-styles-colour-presets` |  |
| `highlight-styles-where-a-deleted-style-s-highlights-go` | scene `highlight-styles-where-a-deleted-style-s-highlights-go` |  |
| `visual-filters-also-colour-chooser` | scene `visual-filters-also-colour-chooser` |  |
| `visual-filters-look-chooser` | scene `visual-filters-look-chooser` |  |
| `fonts-font-chooser` | scene `fonts-font-chooser` |  |
| `copy-verses-preset-chooser` | scene `copy-verses-preset-chooser` |  |
| `note-editor-notebook-chooser` | scene `note-editor-notebook-chooser` |  |
| `guide-collection-chooser` | scene `guide-collection-chooser` |  |
| `reading-plan-bible-chooser` | scene `reading-plan-bible-chooser` |  |
| `timeline-a-chip-s-menu` | scene `timeline-a-chip-s-menu` |  |
| `library-empty` | scene `library-empty` |  |
| `library-nothing-matches` | scene `library-nothing-matches` |  |
| `get-resources-loading` | the gallery's launch and steps |  |
| `get-resources-offline` | a scene of the gallery's own |  |
| `get-resources-nothing-matches` | scene `get-resources-nothing-matches` |  |
| `starter-library-loading` | the gallery's launch and steps |  |
| `starter-library-error` | a scene of the gallery's own |  |
| `search-empty` | scene `search-empty` |  |
| `search-searching` | the gallery's launch and steps |  |
| `search-error` | a scene of the gallery's own |  |
| `search-unknown-book-in-the-scope` | scene `search-unknown-book-in-the-scope` |  |
| `search-empty-query` | the gallery's launch and steps |  |
| `search-unknown-morphology` | the gallery's launch and steps |  |
| `search-nothing-matches` | scene `search-nothing-matches` |  |
| `notes-empty` | scene `notes-empty` |  |
| `passage-guide-empty` | scene `passage-guide-empty` |  |
| `passage-guide-loading` | scene `passage-guide-loading` |  |
| `passage-guide-error` | scene `passage-guide-error` |  |
| `exegetical-guide-empty` | scene `exegetical-guide-empty` |  |
| `exegetical-guide-loading` | scene `exegetical-guide-loading` |  |
| `exegetical-guide-error` | scene `exegetical-guide-error` |  |
| `word-study-empty` | scene `word-study-empty` |  |
| `word-study-loading` | scene `word-study-loading` |  |
| `word-study-error` | scene `word-study-error` |  |
| `word-study-chooser-loading` | scene `word-study-chooser-loading` |  |
| `word-study-chooser-error` | scene `word-study-chooser-error` |  |
| `factbook-empty` | scene `factbook-empty` |  |
| `factbook-loading` | scene `factbook-loading` |  |
| `factbook-error` | scene `factbook-error` |  |
| `topic-guide-empty` | scene `topic-guide-empty` |  |
| `topic-guide-loading` | scene `topic-guide-loading` |  |
| `topic-guide-error` | scene `topic-guide-error` |  |
| `cross-references-empty` | scene `cross-references-empty` |  |
| `cross-references-loading` | scene `cross-references-loading` |  |
| `cross-references-error` | scene `cross-references-error` |  |
| `atlas-empty` | scene `atlas-empty` |  |
| `atlas-nothing-in-the-library` | scene `atlas-nothing-in-the-library` |  |
| `atlas-loading` | scene `atlas-loading` |  |
| `atlas-error` | scene `atlas-error` |  |
| `timeline-nothing-in-the-library` | scene `timeline-nothing-in-the-library` |  |
| `timeline-loading` | scene `timeline-loading` |  |
| `timeline-error` | scene `timeline-error` |  |
| `resource-nothing-to-read` | scene `resource-nothing-to-read` |  |
| `resource-error` | scene `resource-error` |  |
| `contents-loading` | scene `contents-loading` |  |
| `contents-empty` | scene `contents-empty` |  |
| `text-comparison-error` | scene `text-comparison-error` |  |
| `favorites-empty` | scene `favorites-empty` |  |
| `history-empty` | scene `history-empty` |  |
| `italic-words-in-a-commentary` | a scene of the gallery's own |  |
| `a-highlight-over-several-lines` | scene `a-highlight-over-several-lines` |  |
| `the-jump-flash-over-several-lines` | scene `the-jump-flash-over-several-lines` |  |
| `a-note-marker-before-the-next-verse-number` | scene `a-note-marker-before-the-next-verse-number` |  |
| `passage-guide-in-a-side-panel` | scene `passage-guide-in-a-side-panel` |  |
| `about-page-in-a-side-panel` | a scene of the gallery's own |  |
| `text-comparison-beside-a-passage-guide` | scene `text-comparison-beside-a-passage-guide` |  |
| `atlas-in-a-side-panel` | scene `atlas-in-a-side-panel` |  |
| `timeline-in-a-side-panel` | scene `timeline-in-a-side-panel` |  |
| `search-in-a-side-panel` | scene `search-in-a-side-panel` |  |
| `search-in-a-side-panel-larger-interface-size` | a scene of the gallery's own |  |
| `search-analysis-in-a-side-panel` | scene `search-analysis-in-a-side-panel` |  |
| `search-analysis-in-a-centre-panel` | scene `search-analysis-in-a-centre-panel` |  |
| `library-search-in-a-side-panel` | scene `search-library` | GPUI's scene is a Library search alone in the window; egui's is in a side Panel, with a long-titled JFB; #483 |
| `notes-in-a-side-panel` | scene `notes-in-a-side-panel` |  |
| `bible-tab-in-a-side-panel` | the gallery's launch and steps |  |
| `bible-and-commentary-larger-interface-size` | the gallery's launch and steps |  |
| `settings-in-a-side-panel-keyboard-shortcuts` | scene `settings-in-a-side-panel-keyboard-shortcuts` |  |
| `a-new-tab-at-the-end-of-a-full-tab-bar` | a scene of the gallery's own |  |
| `front-page-bible-commentary-and-word-study` | not yet | the egui front page's library of real excerpts (`front_page::library`) is in ui-egui's tests; the GPUI front page scenes draw over their own fixtures, and this one is not written yet; #483 |
| `front-page-text-comparison` | scene `front-page-text-comparison` | GPUI's scene draws over the rendering test's fixtures, not the egui front page's library of real excerpts (`front_page::library`); #483 |
| `front-page-interlinear` | not yet | the egui front page's library of real excerpts (`front_page::library`) is in ui-egui's tests; the GPUI front page scenes draw over their own fixtures, and this one is not written yet; #483 |
| `front-page-word-info` | scene `front-page-word-info` | GPUI's scene draws over the rendering test's fixtures, not the egui front page's library of real excerpts (`front_page::library`); #483 |
| `front-page-exegetical-guide` | scene `front-page-exegetical-guide` | GPUI's scene draws over the rendering test's fixtures, not the egui front page's library of real excerpts (`front_page::library`); #483 |
| `front-page-search` | not yet | the egui front page's library of real excerpts (`front_page::library`) is in ui-egui's tests; the GPUI front page scenes draw over their own fixtures, and this one is not written yet; #483 |
| `front-page-notes-and-highlights` | scene `front-page-notes-and-highlights` | GPUI's scene draws over the rendering test's fixtures, not the egui front page's library of real excerpts (`front_page::library`); #483 |
| `front-page-atlas` | scene `front-page-atlas` | GPUI's scene draws over the rendering test's fixtures, not the egui front page's library of real excerpts (`front_page::library`); #483 |
| `front-page-timeline` | scene `front-page-timeline` | GPUI's scene draws over the rendering test's fixtures, not the egui front page's library of real excerpts (`front_page::library`); #483 |
| `front-page-home-and-a-reading-plan` | not yet | the egui front page's library of real excerpts (`front_page::library`) is in ui-egui's tests; the GPUI front page scenes draw over their own fixtures, and this one is not written yet; #483 |
| `front-page-layouts` | not yet | the egui front page's library of real excerpts (`front_page::library`) is in ui-egui's tests; the GPUI front page scenes draw over their own fixtures, and this one is not written yet; #483 |
