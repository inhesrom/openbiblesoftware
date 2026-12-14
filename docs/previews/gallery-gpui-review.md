# The GPUI Screenshot gallery: the owner's review (#399)

<!-- `cargo xtask gallery --side-by-side` adds new surfaces here and keeps every tick and note; edit the ticks and notes by hand. -->

ADR 0020 (as amended by the GPUI port) has the owner review the whole GPUI UI here, before the cutover (#401). Open `target/gallery-review/index.html` (written by `cargo xtask gallery --side-by-side`; docs/dev/screenshot-gallery.md), compare each surface's egui and GPUI images, and record here: tick a surface when its GPUI images are approved, and write after its arrow what must change when they are not. Tick the first line when the whole gallery is approved, then approve the pull request that carries this file.

- [ ] **The whole GPUI gallery is approved**:

## Tabs

- [ ] `tab-library` Library →
- [ ] `tab-resource-interlinear` Resource (interlinear) →
- [ ] `tab-about-a-resource` About a Resource →
- [ ] `tab-import-report` Import report →
- [ ] `tab-get-resources` Get Resources →
- [ ] `tab-starter-library` Starter library →
- [ ] `tab-credits` Credits →
- [ ] `tab-home` Home →
- [ ] `tab-keyboard-shortcuts` Keyboard shortcuts →
- [ ] `tab-settings` Settings →
- [ ] `tab-back-up-restore` Back up & restore →
- [ ] `tab-user-guide` User guide →
- [ ] `tab-passage-guide` Passage Guide →
- [ ] `tab-word-study` Word Study →
- [ ] `tab-factbook` Factbook →
- [ ] `tab-exegetical-guide` Exegetical Guide →
- [ ] `tab-topic-guide` Topic Guide →
- [ ] `tab-search` Search →
- [ ] `tab-text-comparison` Text Comparison →
- [ ] `tab-notes` Notes →
- [ ] `tab-word-info` Word Info →
- [ ] `tab-cross-references` Cross-references →
- [ ] `tab-favorites` Favorites →
- [ ] `tab-history` History →
- [ ] `tab-reading-plans` Reading plans →
- [ ] `tab-atlas` Atlas →
- [ ] `tab-timeline` Timeline →
- [ ] `library-rows-narrow-panel` Library rows: narrow Panel →
- [ ] `library-rows-larger-interface-size` Library rows: Larger Interface size →
- [ ] `library-rows-filter-match-in-a-cut-title` Library rows: Filter match in a cut title →
- [ ] `get-resources-lexicons-section-gaps` Get Resources: Lexicons, section gaps →
- [ ] `get-resources-rows-beside-the-scroll-bar` Get Resources: rows beside the scroll bar →
- [ ] `starter-library-rows-beside-the-scroll-bar` Starter library: rows beside the scroll bar →
- [ ] `library-an-import-with-no-language-or-licence` Library: an Import with no language or licence →
- [ ] `about-licence-in-words-and-source-link` About: licence in words and Source link →
- [ ] `import-report-the-file-does-not-exist` Import report: the file does not exist →
- [ ] `timeline-crowded-1-kings-6` Timeline: crowded, 1 Kings 6 →
- [ ] `timeline-crowded-in-the-right-panel` Timeline: crowded, in the right Panel →
- [ ] `timeline-crowded-whole` Timeline: crowded, whole →
- [ ] `factbook-map-a-place-s-several-locations` Factbook Map: a place's several locations →

## Toolbar panes, menus and windows

- [ ] `library-pane` Library pane →
- [ ] `library-pane-searching` Library pane, searching →
- [ ] `guides-pane` Guides pane →
- [ ] `tools-pane` Tools pane →
- [ ] `layouts-pane` Layouts pane →
- [ ] `command-box` Command box →
- [ ] `view-menu` View menu →
- [ ] `help-menu` Help menu →
- [ ] `first-run-tour` First-run tour →
- [ ] `customize-toolbar` Customize toolbar →
- [ ] `fonts` Fonts →
- [ ] `highlight-styles` Highlight styles →
- [ ] `theme-editor` Theme editor →
- [ ] `copy-verses` Copy verses →
- [ ] `new-collection` New Collection →
- [ ] `right-click-menu` Right-click menu →
- [ ] `file-menu` File menu →
- [ ] `edit-menu` Edit menu →
- [ ] `view-menu-theme` View menu, Theme →
- [ ] `view-menu-reading-layout` View menu, Reading layout →
- [ ] `view-menu-notebooks-in-text` View menu, Notebooks in text →
- [ ] `go-menu` Go menu →
- [ ] `tools-menu` Tools menu →
- [ ] `window-menu-recently-closed` Window menu, Recently closed →
- [ ] `window-menu-go-to-panel` Window menu, Go to Panel →
- [ ] `toolbar-menu-position` Toolbar menu, Position →
- [ ] `toolbar-menu-left-expanded` Toolbar menu, left, expanded →
- [ ] `more-launchers` More launchers →
- [ ] `toolbar-auto-hidden-shown-at-its-edge` Toolbar, auto-hidden, shown at its edge →

## Dialogs and popovers

- [ ] `selection-toolbar` Selection toolbar →
- [ ] `note-editor` Note editor →
- [ ] `footnote-popover` Footnote popover →
- [ ] `reference-preview` Reference preview →
- [ ] `reference-preview-shortened` Reference preview, shortened →
- [ ] `command-box-a-hebrew-lemma` Command box, a Hebrew Lemma →
- [ ] `tab-switcher` Tab switcher →
- [ ] `find-bar` Find bar →
- [ ] `move-note` Move Note →
- [ ] `delete-notebook` Delete Notebook →
- [ ] `remove-a-resource` Remove a Resource →
- [ ] `save-layout-as` Save layout as →
- [ ] `import-a-resource` Import a Resource →
- [ ] `visual-filters` Visual filters →
- [ ] `language-chooser` Language chooser →
- [ ] `page-tone-hint` Page tone hint →
- [ ] `update-available` Update available →
- [ ] `update-checks-note` Update checks note →
- [ ] `about-open-bible` About Open Bible →

## Menus and choosers in Tabs and windows

- [ ] `tab-menu-add-to-favorites-folder` Tab menu, Add to Favorites folder →
- [ ] `text-size-popover` Text size popover →
- [ ] `add-tab-menu` Add Tab menu →
- [ ] `tab-right-click-menu` Tab right-click menu →
- [ ] `link-set-menu` Link set menu →
- [ ] `parallel-resources-chooser` Parallel resources chooser →
- [ ] `filters-menu` Filters menu →
- [ ] `interlinear-lines-menu` Interlinear lines menu →
- [ ] `text-comparison-add-a-bible` Text comparison, add a Bible →
- [ ] `library-row-menu-collections` Library row menu, Collections →
- [ ] `notebook-menu` Notebook menu →
- [ ] `note-card-menu-move-to-notebook` Note card menu, Move to Notebook →
- [ ] `highlight-card-menu-highlight-style` Highlight card menu, Highlight style →
- [ ] `notes-export-menu` Notes Export menu →
- [ ] `favorite-menu-move-to-folder` Favorite menu, Move to folder →
- [ ] `search-recent` Search, Recent →
- [ ] `search-scope-presets` Search, scope presets →
- [ ] `search-add-a-bible` Search, add a Bible →
- [ ] `search-choose-resources` Search, choose Resources →
- [ ] `search-morphology-chooser` Search, morphology chooser →
- [ ] `search-notebook-chooser` Search, Notebook chooser →
- [ ] `search-chart-chooser` Search, chart chooser →
- [ ] `saved-search-menu` Saved search menu →
- [ ] `highlight-styles-palette-chooser` Highlight styles, palette chooser →
- [ ] `highlight-styles-look-chooser` Highlight styles, look chooser →
- [ ] `highlight-styles-colour-presets` Highlight styles, colour presets →
- [ ] `highlight-styles-where-a-deleted-style-s-highlights-go` Highlight styles, where a deleted style's Highlights go →
- [ ] `visual-filters-also-colour-chooser` Visual filters, Also colour chooser →
- [ ] `visual-filters-look-chooser` Visual filters, look chooser →
- [ ] `fonts-font-chooser` Fonts, font chooser →
- [ ] `copy-verses-preset-chooser` Copy verses, preset chooser →
- [ ] `note-editor-notebook-chooser` Note editor, Notebook chooser →
- [ ] `guide-collection-chooser` Guide, Collection chooser →
- [ ] `reading-plan-bible-chooser` Reading plan, Bible chooser →
- [ ] `timeline-a-chip-s-menu` Timeline: a chip's menu →

## Empty, loading and error states

- [ ] `library-empty` Library: empty →
- [ ] `library-nothing-matches` Library: nothing matches →
- [ ] `get-resources-loading` Get Resources: loading →
- [ ] `get-resources-offline` Get Resources: offline →
- [ ] `get-resources-nothing-matches` Get Resources: nothing matches →
- [ ] `starter-library-loading` Starter library: loading →
- [ ] `starter-library-error` Starter library: error →
- [ ] `search-empty` Search: empty →
- [ ] `search-searching` Search: searching →
- [ ] `search-error` Search: error →
- [ ] `search-unknown-book-in-the-scope` Search: unknown book in the Scope →
- [ ] `search-empty-query` Search: empty query →
- [ ] `search-unknown-morphology` Search: unknown Morphology →
- [ ] `search-nothing-matches` Search: nothing matches →
- [ ] `notes-empty` Notes: empty →
- [ ] `passage-guide-empty` Passage Guide: empty →
- [ ] `passage-guide-loading` Passage Guide: loading →
- [ ] `passage-guide-error` Passage Guide: error →
- [ ] `exegetical-guide-empty` Exegetical Guide: empty →
- [ ] `exegetical-guide-loading` Exegetical Guide: loading →
- [ ] `exegetical-guide-error` Exegetical Guide: error →
- [ ] `word-study-empty` Word Study: empty →
- [ ] `word-study-loading` Word Study: loading →
- [ ] `word-study-error` Word Study: error →
- [ ] `word-study-chooser-loading` Word Study chooser: loading →
- [ ] `word-study-chooser-error` Word Study chooser: error →
- [ ] `factbook-empty` Factbook: empty →
- [ ] `factbook-loading` Factbook: loading →
- [ ] `factbook-error` Factbook: error →
- [ ] `topic-guide-empty` Topic Guide: empty →
- [ ] `topic-guide-loading` Topic Guide: loading →
- [ ] `topic-guide-error` Topic Guide: error →
- [ ] `cross-references-empty` Cross-references: empty →
- [ ] `cross-references-loading` Cross-references: loading →
- [ ] `cross-references-error` Cross-references: error →
- [ ] `atlas-empty` Atlas: empty →
- [ ] `atlas-nothing-in-the-library` Atlas: nothing in the library →
- [ ] `atlas-loading` Atlas: loading →
- [ ] `atlas-error` Atlas: error →
- [ ] `timeline-nothing-in-the-library` Timeline: nothing in the library →
- [ ] `timeline-loading` Timeline: loading →
- [ ] `timeline-error` Timeline: error →
- [ ] `resource-nothing-to-read` Resource: nothing to read →
- [ ] `resource-error` Resource: error →
- [ ] `contents-loading` Contents: loading →
- [ ] `contents-empty` Contents: empty →
- [ ] `text-comparison-error` Text Comparison: error →
- [ ] `favorites-empty` Favorites: empty →
- [ ] `history-empty` History: empty →

## Reading text

- [ ] `italic-words-in-a-commentary` Italic words in a Commentary →
- [ ] `a-highlight-over-several-lines` A Highlight over several lines →
- [ ] `the-jump-flash-over-several-lines` The jump flash over several lines →
- [ ] `a-note-marker-before-the-next-verse-number` A Note marker before the next verse number →

## Narrow Panels

- [ ] `passage-guide-in-a-side-panel` Passage Guide in a side Panel →
- [ ] `about-page-in-a-side-panel` About page in a side Panel →
- [ ] `text-comparison-beside-a-passage-guide` Text Comparison beside a Passage Guide →
- [ ] `atlas-in-a-side-panel` Atlas in a side Panel →
- [ ] `timeline-in-a-side-panel` Timeline in a side Panel →

## Headers and rows in a narrow Panel

- [ ] `search-in-a-side-panel` Search in a side Panel →
- [ ] `search-in-a-side-panel-larger-interface-size` Search in a side Panel, Larger Interface size →
- [ ] `search-analysis-in-a-side-panel` Search Analysis in a side Panel →
- [ ] `search-analysis-in-a-centre-panel` Search Analysis in a centre Panel →
- [ ] `library-search-in-a-side-panel` Library Search in a side Panel →
- [ ] `notes-in-a-side-panel` Notes in a side Panel →
- [ ] `bible-tab-in-a-side-panel` Bible Tab in a side Panel →
- [ ] `bible-and-commentary-larger-interface-size` Bible and Commentary, Larger Interface size →
- [ ] `settings-in-a-side-panel-keyboard-shortcuts` Settings in a side Panel, Keyboard shortcuts →
- [ ] `a-new-tab-at-the-end-of-a-full-tab-bar` A new Tab at the end of a full tab bar →

## Front page (README)

- [ ] `front-page-bible-commentary-and-word-study` Front page: Bible, Commentary and Word Study →
- [ ] `front-page-text-comparison` Front page: Text Comparison →
- [ ] `front-page-interlinear` Front page: Interlinear →
- [ ] `front-page-word-info` Front page: Word Info →
- [ ] `front-page-exegetical-guide` Front page: Exegetical Guide →
- [ ] `front-page-search` Front page: Search →
- [ ] `front-page-notes-and-highlights` Front page: Notes and Highlights →
- [ ] `front-page-atlas` Front page: Atlas →
- [ ] `front-page-timeline` Front page: Timeline →
- [ ] `front-page-home-and-a-reading-plan` Front page: Home and a Reading plan →
- [ ] `front-page-layouts` Front page: Layouts →
