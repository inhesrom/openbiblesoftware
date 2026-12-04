# Screenshot gallery (#222)

Every Tab kind, toolbar pane, menu, window, dialog and popover, each surface's empty,
loading and error states (#223), and Tabs in a narrow side Panel (#301), drawn headlessly in Light, Dark and Sepia at 1× and 2×, and
compared with its golden image (ADR 0019). The goldens are in
`docs/previews/gallery/`; [`docs/previews/gallery.md`](../previews/gallery.md) shows them all.

## Running it

    cargo xtask gallery           # draw and compare
    cargo xtask gallery --bless   # accept: write new and changed goldens, remove stale ones,
                                  # write docs/previews/gallery.md

`cargo xtask ci` runs the same tests in its `test` gate, so CI fails on a difference. The tests
are `crates/ui-egui/src/gallery_tests.rs` (`shell::tests::gallery::`); one test per section
(Tabs; toolbar panes, menus and windows; dialogs and popovers; menus and choosers in Tabs and
windows; empty, loading and error states; reading text; narrow Panels; headers and rows in a
narrow Panel; the README's front page) so they run in parallel.

The section "Headers and rows in a narrow Panel" (#303) is `panel_fit` in
`panel_fit_tests.rs`: Search, its Analysis and Library results, Notes, a Bible's header,
Settings and a full tab bar in the QA sweep's 1280 × 800 window, in a side Panel or at a
Larger Interface size. The same file's tests check that nothing there is drawn past the
Panel's edge or over another control.

## Reading a failure

A failure lists each image off its golden, with how many pixels differ, by how much at most,
and where:

    tab-settings-light-1x: 41230 of 1260000 pixels differ by more than 2 levels (up to 8), within x 0..1400, y 0..900
        golden: docs/previews/gallery/tab-settings-light-1x.png
        new:    target/gallery/new/tab-settings-light-1x.png
        diff:   target/gallery/diff/tab-settings-light-1x.png (golden | new | diff)

The diff image is the golden, the new image, and the golden faded to grey with every pixel
past the tolerance in magenta. In CI, `target/gallery/` is uploaded as the
`gallery-diff-<os>` artifact of the failing job. If the change is intended, bless and commit
`docs/previews/gallery/` and `docs/previews/gallery.md` with it.

## The tolerance

A pixel matches when no channel is more than 2 levels off; an image matches when no more than
0.01 % of its pixels differ beyond that (126 at 1×, 504 at 2×). It absorbs rounding across
platforms, not a change: the CI job `xtask gallery (seeded colour token change)` changes the red
of `LIGHT.shell` by 8 levels and checks that the gallery fails with diffs, then that `--bless`
updates the goldens and the gallery passes again.

## The fixtures

- A fresh launch for each surface and Look, with the accessibility audit's Starter subset
  (`release_set`, Nave's topical index, the Theographic events) and the BSB's Genesis 1.
- The clock fixed at 2026-11-09 10:30 UTC (`obs_store::clock::fix`), local time being UTC:
  Home, History, Reading plans and Back up & restore show the same day and times on every run.
  The launch's backup file is given that time too.
- The pointer parked in the window's bottom-right corner; the window 1400 × 900 points.
- The Import report imports from `../../target/gallery/usfm`, a path the same on every computer.

## Adding a surface

A new Tab kind does not build until the accessibility audit's `every_tab_kind` and the
gallery's `tab_title` name it; a new pane, menu or window in the audit's `every_overlay` is in
the gallery too. Other menus, popovers, dialogs and choosers are in `menus_and_toolbar`,
`dialogs_and_popovers` and `menus_and_choosers` in `gallery_tests.rs`: a name, what opens it,
and what shows it is open (the gallery fails if it is not on screen when drawn).

The empty, loading and error states are `pane_states` in `pane_states_tests.rs` (section
"Empty, loading and error states"): a name, what brings the state about (an empty Library, a
filter that matches nothing, jobs held so a Guide stays loading, a Guide section source or
fetch that fails), and what shows it is on screen. A surface that gains a new state adds it
there. The same file's tests check that no error state shows the error itself before Details,
that Retry asks again, that each empty state's Button fills its Tab, and that no Tab is blank in
an empty Library.

The reading text section (#305) is `reading_text` in `gallery_tests.rs`: the reading pane's text
where the visual QA sweep found it drawn wrong (a Commentary's italic words as the Starter's
converter makes them, a Highlight and the jump flash over several lines, a Note marker before
the next verse number). A rendering fix of the reading pane adds its case there.

Crowded charts (#304) are drawn with data the Starter subset has too little of: the Timeline
with `crowded_events` (`timeline_tests.rs`: more Events and Lifespans than the axis has rows
for, in the Tabs section, and a "+N" chip's menu in the menus section) and the Factbook Map of a
place with several Place locations (`factbook_maps` in `atlas_tests.rs`: Arimathea from the
geocoding excerpt). Each writes its index into the launch's library folder and adds it.

The Narrow Panels section is `narrow_panels` in `narrow_panels_tests.rs`: a Passage Guide, an
About page, a Text Comparison, the Atlas and the Timeline in a side Panel at its default width,
with the long titles, fields and summaries that once ran past its edge. The same file's tests
open each in the QA sweep's 1280 × 800 window and fail on any text or Resource-text glyph drawn
past the Panel's right edge, on a summary cut short, and on an Atlas label over a marker.

The Front page section (#296) is `front_page` in `front_page_tests.rs`: the README's hero image
(a Bible, a Commentary and a Word Study side by side) and one image per feature it lists. It
has a library of its own, `front_page::library()`: excerpts of the real sources the Starter
library is built from (the KJV with Strong's numbers, the WEB, Matthew Henry on Genesis 1, the
STEPBible lexicons and Hebrew text, Brown-Driver-Briggs, OpenBible.info, TIPNR and Theographic)
under their real titles, so the README shows what a reader sees rather than test fixtures. The
hero is drawn in the gallery's usual 1400 × 900 window; the feature images in a 1000 × 625 one,
with the feature alone or beside the Bible, so each fills its frame two to a row. The
README embeds the Light and Dark goldens at 2×, so blessing a change to them updates the README
too; a feature added to the README adds its image here.

`every_window_popover_menu_and_chooser_is_in_the_gallery` keeps the gallery complete: it counts
each place `crates/ui-egui/src` opens a window, area, popup menu, context menu, menu or combo
box, and fails until `SITES` names the surface that draws a new one (or says why none does).
Then `cargo xtask gallery --bless`.

Left out: Report a problem (it shows the operating system and the log) and a font family's
style chooser (only for installed fonts, which differ by computer). The toolbar's right-click
menu is drawn once (from a Launcher; its background and grip open the same menu), as are a
Note card's menu (from its … button) and the Visual filters items (from the Filters menu).

## The gallery drawn by GPUI (#399)

The desktop UI moves to GPUI (ADR 0025), and the cutover waits for every surface of this gallery
to be drawn by GPUI and approved by the owner (ADR 0025 rule 9, ADR 0020 as amended by the GPUI
port). So the same gallery is drawn by GPUI too, beside egui's:

    cargo xtask gallery --gpui           # draw and compare (goldens on Linux)
    cargo xtask gallery --gpui --bless   # on Linux: write new and changed goldens, remove stale
                                         # ones, write crates/ui-gpui/goldens/gallery.md
    cargo xtask gallery --side-by-side   # the owner's review page (below)

- **The test:** `gallery` in `crates/ui-gpui/tests/rendering.rs` (the GPUI rendering harness
  lists two tests, `rendering` and `gallery`; `tests/rendering/gallery.rs`). `cargo xtask ci`
  runs it in its `test` gate on Linux, macOS and Windows, as it runs the egui gallery. "Green
  on all three" means CI green on all three, each checking what it can (ADR 0019 as amended by
  #374): Linux compares every image with its golden, macOS checks that every image is drawn and
  not blank, and Windows skips (GPUI has no headless renderer there). `OBS_GPUI_GALLERY=slug,slug`
  draws only those surfaces.
- **Every egui surface, in each Look at 1× and 2×:** `surfaces()` lists every surface of
  `docs/previews/gallery.md` in its order (the test fails when the egui gallery has one it does
  not list), with how GPUI draws it: a scene of the rendering test, by its golden's name; the
  gallery's own steps from the egui gallery's launch (`Step`: commands, menu clicks, keys, typed
  text); or not yet, and why. `crates/ui-gpui/goldens/gallery.md` is that list, written on
  bless and checked on every run.
- **The same Looks, sizes and fixtures:** Light, Dark and Sepia (the Light theme over the Sepia
  Page tone); the window 1400 × 900 points unless the egui image is another size (1280 × 800 for
  the panel-fit cases, 690 × 900 for narrow Library rows, 1100 × 600 for More launchers; the
  front page's scenes size their own); the egui launch's fixtures: the Starter subset, the BSB's
  Genesis 1, Nave's topical index and the Theographic events, the mock SWORD repositories and
  Starter release, the clock fixed at the gallery's time. The steps start from the default
  layout, the pointer in the window's bottom-right corner, as egui's do. A scene of the
  rendering test keeps its own start and fixtures. Where those make its image differ from
  egui's, the surface carries a note, shown in the list and on the page. Ten surfaces have one:
  three drawn from a different scenario (`reference-preview`, `parallel-resources-chooser`,
  `library-search-in-a-side-panel`), the six front page images drawn over the rendering test's
  fixtures rather than egui's `front_page::library`, and `library-rows-larger-interface-size`,
  which is a different size. An image whose surface has no note must be the egui image's size;
  otherwise the test fails, on Linux and macOS alike.
- **1× and 2×:** each scene is drawn at 2× (GPUI's headless windows are), then the window's
  display scale is set to 1 and it is drawn again. gpui-pre 0.3.12 cannot change a headless
  window's scale, so the workspace carries gpui-pre with one added method,
  `HeadlessAppContext::simulate_window_scale_factor_change`, as ADR 0019 (amended by #374) rule
  4 says: `vendor/gpui-pre-0.3.12`, put in place by `[patch.crates-io]` in the root
  `Cargo.toml`. `vendor/README.md` says how to check and drop it.
- **Goldens:** `crates/ui-gpui/goldens/gallery/<surface>-<look>-<1x|2x>.png`, the egui file
  names, drawn on Linux (lavapipe, the bundled fonts only) and compared there under this
  page's tolerance. On macOS every image must be drawn and not blank (Core Text draws text
  differently; ADR 0019 as amended by #374 rule 3); on Windows GPUI has no headless renderer, so
  the test says so and passes. A scene of the gallery's own is drawn twice in Light and the two
  must be identical; the rendering test checks its scenes three times. Frames go to
  `ui-gpui-frames/gallery/` in the target folder, with `*-actual.png` for one off its golden.
- **Not drawn yet (7 of 202):** five front page images and `reference-preview-shortened`, whose
  egui fixtures are not ported (#483); `library-pane-searching` (the Library Launcher's pane is a
  menu, #478). The list says why for each. The surfaces of
  the pull requests open at the freeze (Books and printed pages #351/#352, the historic-Book
  collections #365/#366/#368, the Christian Open Library #363, Sync conflicts #402) are in
  neither gallery yet: #414 ports them, and each adds its surfaces to both.

### Differences seen side by side (#399)

ADR 0025 rule 11 asks a port to list how it differs from egui. Comparing the two galleries
side by side found these differences. Each is either intended, or Not yet with the issue that
ports it:

- **Tab header:** GPUI puts the Resource's abbreviation after the reference box, where egui puts
  its title ("KJV (test)") before ‹ chooser ▾ ›. GPUI's chooser has no ▾, and it has no
  Link-set-coloured bar at the header's left. Not yet: #475.
- **Library Tab:** GPUI draws the body on the Panel ground (egui: the page's white), its rows
  start higher and sit tighter, and it shows ← →. Not yet: #476.
- **Window chrome:** egui's windows (Highlight styles, Theme editor, …) have a tinted title band
  with a centred title and ×, and the Update notice has a tinted heading band; GPUI's are plain.
  Not yet: #477.
- **Launcher panes and Customize toolbar:** GPUI's Launcher panes are menus (no search field,
  no Recent or Preferred, no thumbnails), so `library-pane-searching` is not drawn. The
  Customize toolbar is a different dialog, with switches and arrows and no Position, Expanded
  or Auto-hide sections. Not yet: #478.
- **Menus:** no item icons, › where egui has ▸, and different item spacing. Not yet: #479.
- **Menu bar:** GPUI adds a search icon before the Command box and a Quit button (for screen
  readers). At 1400 pt they push the Layouts Launcher into », where egui shows all four
  Launchers. Not yet: #480.
- **Panel widths:** a Tab opened beside another halves that Panel in GPUI's dock; egui adds a
  Panel to the row, so e.g. `tab-cross-references` has three Panels of other widths. Not yet:
  #455.
- **Front page and aliased scenes:** five front page images and `reference-preview-shortened`
  are not drawn. Six front page images are drawn over the rendering test's fixtures, and three
  surfaces use a different scenario (see the notes above). Not yet: #483.
- **Search's Word forms:** a switch in GPUI, a checkbox in egui. Intended (docs/dev/ui-gpui.md,
  Search).
- **Larger Interface size:** egui's gallery enlarges its window (a 1750 × 1125 image for
  `library-rows-larger-interface-size`); GPUI scales inside the same 1400 × 900 window, as the
  app does. Intended (the surface's note).

Three differences the comparison found were fixed in #484 rather than listed: Reset Layout
shows the Library, the link chip is a pill in its Link set's colour, and a long Attribution on
an About page is drawn. Three more were fixed in #485: the Tab switcher is over its Panel
(#481), empty states are at the top left with their Button under the text, or on its row in
Get Resources (#472), and the Page tone hint is ported, so `page-tone-hint` is drawn (#482; its
width cap is an intended difference, docs/dev/ui-gpui.md, The Page tone hint).

### The owner's side-by-side review (ADR 0020)

`cargo xtask gallery --side-by-side` writes `target/gallery-review/index.html`: a static page
(no script, nothing from the network) with, for every surface in each Look at 1× and 2×, the
egui golden on the left and the GPUI golden on the right, how far apart they are (the share
of pixels with a channel more than 2 levels off, and the mean difference; or that their sizes
differ, or that GPUI does not draw it yet, and why), and the owner's verdict so far. The
images are the committed goldens, linked from the repository, so the page needs a checkout and
nothing else: open the file in a browser (`open target/gallery-review/index.html` on macOS,
`xdg-open` on Linux). The numbers say where to look, not whether a difference is wrong: the
fonts are rasterized differently, so no pair is pixel-identical.

The verdicts are kept in `docs/previews/gallery-gpui-review.md`, a checklist with a line per
surface, which the command adds new surfaces to and otherwise leaves as it is:

    - [x] `tab-library` Library →
    - [ ] `find-bar` Find bar → the match count is cut at 1×

1. Tick a surface whose GPUI images are approved; for one that is not, leave it unticked and
   write after its arrow what must change. A note on a line whose arrow was deleted is kept,
   and the command puts the arrow back.
2. Run the command again to see the verdicts on the page, and commit the checklist.
3. Each note becomes a fix (or an issue) before the cutover (#401); its pull request ticks the
   surface once the owner has seen the new images.
4. When every surface is ticked, tick the first line ("The whole GPUI gallery is approved") and
   approve the pull request that carries the checklist. That approval is #399's acceptance
   criterion.
