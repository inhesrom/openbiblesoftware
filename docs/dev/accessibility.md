# Accessibility audit of the new surfaces (#182)

#68 gave Resource text an AccessKit tree. This audit covers the chrome added since #131:
toolbar Launchers and panes, the Command box, Get Resources, the Starter library, the Guides
(Passage Guide, Word Study, Factbook, Exegetical Guide, Topic Guide), interlinear lines, the Search views,
Reading plans, Home, Favorites and History, the Atlas (#150), the Timeline (#185), Collections, Copy verses, Fonts, Customize toolbar and the
right-click menu. It checks three things, and all three run in `cargo xtask ci` (gate `a11y`, and again in
`test`):

```sh
cargo xtask a11y   # cargo test -p obs-ui-egui --lib a11y_audit
```

The GPUI app's audit, and the screen-reader checklist for macOS, Windows and Linux, are in
[The GPUI app (#398)](#the-gpui-app-398) at the end.

The tests are in `crates/ui-egui/src/a11y_audit_tests.rs` and use the shell's real-event
headless harness with AccessKit on (the same harness every UI test uses; no second test
dependency, as decided in `resource-tabs.md`).

## 1. Every control has a role and a name

`every_tab_kind_names_its_interactive_nodes` opens every Tab kind (the match in
`every_tab_kind` has no catch-all, so a new Tab kind does not build until the audit opens
it), each over the default layout, with the Starter library's test Resources and again with
an empty Library (the Guides' get-the-Resource buttons). The Search Tab is checked in each of
its Verses, Grid, Chart and Analysis views and in Library mode (the Resource and Collection
choosers) and Notes mode; the Bible Tab with interlinear lines on, and again with its
Contents pane (#176) open.
`every_pane_menu_and_window_names_its_interactive_nodes` does the same for the four toolbar
panes (Library also while searching), the Command box's suggestions, the View and Help menus,
Customize toolbar…, Fonts, Copy verses…, the New Collection window and the right-click menu,
and checks Esc closes each.

A node is **interactive** when AccessKit can click or focus it. Its **name** is its label,
else the names of the nodes that label it (`labelled_by`), and for a `Label` its value. ARIA
asks no name of a window or a scroll bar, so those are left out. A tooltip names a widget that
has no name of its own (egui does this), so icon buttons with a tooltip pass.

## 2. Everything works from the keyboard, with a visible focus ring

One `keyboard_only_*` test per surface, keyboard events only (no clicks, no `shell.run`
except to set up data): open it, use it, close it. `tab_to` presses Tab until the named
control has the keyboard and then checks that a ring in the focus colour is drawn round it.

| Surface | Opens with | Uses | Closes with |
|---|---|---|---|
| Starter library (#131) | Ctrl+L `starter library` | Tab to *Open KJV (test)*, Enter | Ctrl+W |
| Get Resources (#132, #133, #136) | Ctrl+L `get resources` | Tab to *Lexicons*, Enter | Ctrl+W |
| Empty states (#135) | Ctrl+L `G26` (empty Library) | Tab to *Get Lexicons…*, Enter | Ctrl+W |
| Fonts (#138) | Ctrl+L `fonts` | Tab to *Latin text font*, Space opens the list | Esc, Esc |
| Command box (#139) | Ctrl+L | `gen 1:3`, Enter | Esc |
| Toolbar pane (#140), History (#155) | Alt+T `history`, Enter | Tab to the *Genesis 1:2 · KJV* Visit, Enter (the Bible goes back there) | Ctrl+W |
| Customize toolbar (#141) | Ctrl+L `customize toolbar` | Tab to *Labels only*, Space | Esc |
| Right-click menu (#142) | Shift+F10 | Tab to *Verse: Gen 1:1*, *Passage Guide*, Enter | Esc / Ctrl+W |
| Interlinear lines (#143) | Alt+L `tagnt`, Enter | Tab to *Interlinear*, Space | Ctrl+W |
| Exegetical Guide (#144) | Ctrl+L `eg Lk 1:30` | Tab to a word, Enter (Word Study) | Ctrl+W |
| Search views (#146) | Ctrl+Shift+F | query, Enter; Tab to *Grid*, Enter | Ctrl+W |
| Reading plans (#147) | Ctrl+L `reading plans` | Tab to *Start plan*, Enter | Ctrl+W |
| Home (#178) | Alt+H | Tab to *Open Home at launch*, Space; Tab to *Move Today's reading down*, Enter; Tab to *Word Study*, Enter (a Word Study) | Ctrl+W |
| Factbook (#149) | Alt+G, Tab to the Factbook box, `Abraham`, Enter | Tab to the *Terah* link, Enter (his Factbook) | Ctrl+W |
| Topic Guide (#148) | Ctrl+L `topic forgiveness` | Tab to *Topic Guide: Forgiveness*, Enter; Tab to *Search your library for “Forgiveness”*, Enter (Search) | Ctrl+W |
| Parallel resources (#151) | Ctrl+] | Tab to *Previous of your Bibles*, Enter | — |
| Collections (#153) | Tab to *New Collection…*, Enter | *Name*, *Rules*, Tab to *Save*, Enter | Esc |
| Copy verses (#154) | Ctrl+L `copy verses` | Tab to *Copy plain text*, Enter | Esc |
| Favorites (#155) | Ctrl+D, Ctrl+L `favorites` | Tab to the Favorite, Enter | Ctrl+W |
| Keyboard shortcuts (#177) | Ctrl+L `keyboard shortcuts` | *Filter* `larger`; Tab to *Larger text shortcut: Ctrl+Plus*, Enter, Ctrl+↑; Tab to *Reset the Larger text shortcut*, Enter | Ctrl+W |
| Settings (#213) | Ctrl+, (the search box has the keyboard) | `page tone`; Tab to *Page tone: Sepia*, Space; Tab to *Reset Page tone*, Enter; *Search settings* `red letter`; Tab to *Red letter*, Space; Tab to *Reset Red letter*, Enter | Ctrl+W |
| Timeline (#185) | Ctrl+L `timeline` | Tab to *Fit*, Enter; Tab to *Era: Patriarchs, …*, Enter (the view fits it); Tab to *Event: Birth of Abraham, …*, Enter (the Link set moves to Gen 11:26); Tab to *Lifespan: Abraham, …*, Enter (his Factbook) | Ctrl+W |
| Panel separator | Tab | → → widens the left Panel by 48 points | — |
| Floating window (#152), an OS window of its own | `tab.float` on a Search Tab, a Bible split beside it (set-up) | In that window: Tab to *Search for*, query, Enter; Tab to *Grid*, Enter; Tab to *Resize Panels*, → → | — |

The floating-window test (`keyboard_only_floating_window`) draws the window as eframe does,
a viewport with its own input and its own AccessKit tree, and also checks that tree has no
unnamed interactive node. Each OS window has its own keyboard focus, so the focus ring, the
scroll into view and the separators' names and arrow keys are applied per window.

## 3. Contrast meets WCAG AA in every theme × Page tone

`every_surface_meets_wcag_aa_contrast_in_every_theme_and_page_tone` draws every surface of
section 1 in Light and Dark with each Page tone (Auto, Paper, Sepia, Dark): 8 combinations. For
each run of text the chrome paints it finds what the run is painted on (the solid fills drawn
before it, in paint order and within their clip, composited under the middle of the row) and
requires 4.5:1, or 3:1 for large text (24 pt, or 18.66 pt bold) and for symbols that are not
words (★, ≡, ×, ■), which WCAG counts as graphics. Text inside a disabled control is exempt, as
WCAG exempts inactive components. Each surface is drawn for 15 frames first so fades have
settled. Resource text itself (glyph quads, not text shapes) is covered by
`every_ink_on_every_highlight_meets_wcag_aa_in_every_tone` (#21).

Since #224 the matrix also draws every surface in High contrast light and High contrast dark
with each Page tone (16 combinations in all) and requires WCAG AAA there: 7:1, or 4.5:1 for
large text (symbols stay at 3:1). Text inside the Theme editor's preview, a picture of the
Custom theme's colours named *Preview of the Custom theme*, is exempt as part of an image; the
editor lists each pair of those colours that does not read.

`chrome_text_colours_meet_wcag_aa_on_every_chrome_background` checks the chrome palette for
states the rendered check does not reach (hover, a selected row): ink, muted, lapis, verdigris
and warn on shell, surface, field, hover and selection, the ★ and the focus ring at 3:1, the
text on every Link set chip and badge, and the Grid view's heat cells at every heat. It runs
`theme::contrast_shorts`, the same check the Theme editor warns with, on Light, Dark and both
High contrast themes (AAA, and the borders at 3:1 there).

### High contrast without colour alone (#224)

In High contrast the focus ring is 3 pt (2 pt otherwise); egui's controls have a 1.5 pt border
in the Borders colour (3:1 or more on every background), so a selected selectable (which egui
frames only when selected) shows a frame, not only a fill; and every link is underlined at
rest (`components::link`, and the Verse of the day reference), not only when hovered. States
the app paints itself are framed too: each Panel's active Tab, and every selected row or open
button drawn with `components::selected_row` (the Command box's current suggestion, the selected
Library row, an open Launcher) get a 1.5 pt frame in the Borders colour; selected Search
results are framed in ink, and the selected Layout card's border is thicker. The Highlight
styles window reports what the High contrast page draws (AAA). `high_contrast_tests.rs` checks
these and the Page tones' own High contrast colours (every ink at 7:1 on the page and every overlay, and
Highlight colours derived to keep 7:1).

## Findings and fixes

| Finding | Fix |
|---|---|
| Header boxes (reference, word, name, Lexicon, headword, filter), the Command box and the fields and drop-downs in Get Resources, Search, Fonts, Copy verses, Notes, the Note editor, Reading plans, Favorites, the Collection editor and the toolbar panes had no name (a hint is not a name) | `accessible_name`, mostly the hint or the visible label beside it |
| The Command box's suggestions, the panes' footer links, Credits' linked text were unnamed | Named, with roles (list option, link); a focused Credits text opens its first URL with Enter |
| egui_tiles' Panel separators and tab-bar backgrounds were unnamed Tab stops with no focus | `shell/tile_handles.rs` names them, in the main window and in floating windows (*Resize Panels*, a splitter; *Panel tab bar*); ←/→ (↑/↓) move a focused separator 24 points |
| Many custom widgets (Guide headers, word links, Factbook cards, Layout cards, the reading pane) and egui buttons showed focus by colour alone, or not at all | One focus ring (2 pt, lapis) round whatever has the keyboard; text fields keep their own border |
| A link wrapped across two rows (Import a file…; the Topic Guide's Passage and *see* links, e.g. *Matt 19:11*) is two widgets in egui; the second had no name | It starts a new row when it does not fit (`shell::unbroken_link`, also used for the Factbook's Passage and family links) |
| Tab moved the keyboard to widgets scrolled out of sight without scrolling, so the focus ring was out of sight (the Topic Guide's Search button) | A widget the keyboard has just moved to is scrolled into view, through AccessKit's Scroll into view as a screen reader would ask |
| Word Study's disclosure arrow was a second Tab stop with no name for the entry title's action | Mouse only; the title is the stop |
| Ambiguous names: *…*, *+*, *▶*, *◀*, *A*, *Open* ×10, *Download* ×n | *Tab menu*, *Open a Tab in this Panel*, *Next/Previous of your Bibles*, *Link set A*, *Open KJV (test)*, *Download …*; menu targets read *Verse: Gen 1:1* |
| Shift+F10 opened nothing without the pointer over the text and no selection, so the menu had no keyboard-only route | It selects the Verse at the top of the view and acts on that; moving onto a target with Tab chooses it, as hovering does, and a pointer resting on another target does not take it back until it moves (arrow keys also move between the columns) |
| Fonts, Copy verses and Customize toolbar could only be closed with the mouse or by tabbing to their × | Esc closes them (after first closing a drop-down inside), one at a time: the window with the keyboard, or with the keyboard in the Panels or none, the one in front; none while the keyboard is in another overlay. Esc in the Note editor saves it and closes nothing behind it |
| Hints and shortcuts (egui's faded ink) were 4.16:1 on fields | `weak_text_color` is the theme's muted ink |
| Light: muted on the selection 4.37:1, verdigris on the selection 4.13:1, the ★ (gilt) 2.66:1 | Light muted, verdigris and gilt darkened |
| Dark: lapis on the selection 3.35:1 and on hover 3.95:1, muted on hover 4.45:1, verdigris on hover 4.19:1 | Dark selection deepened; lapis, muted and verdigris lightened |
| White text on the Link set chips (Dark: 3.00:1; unlinked: 2.60:1) and on the update badge (3.16:1) | `theme::text_on` picks white or near-black for the fill (black if neither meets AA, as in mid-heat Grid cells) |
| Highlight swatches (■) in menus were the pale highlight fills, 1.0–1.5:1 on the menu | They use the style's margin-mark colour for the chrome's theme (designed for 3:1) |

## Gaps left

- **Moving Tabs and Panels by keyboard.** egui_tiles' drag-to-dock has no keyboard equivalent,
  and the tab-bar background (drag to move the whole Panel) is still a Tab stop that does
  nothing from the keyboard; it is named so a screen reader says what it is.
  The other drags (#216: references, selected text, Resources, Note cards) each have a click
  or keyboard way to do the same; `drag-and-drop.md` lists them. A Note card's grip (its Note
  icon) is a Tab stop named *Drag to move this Note* that does nothing from the keyboard.
- **egui_tiles' tab close buttons** are named *Close*, not *Close KJV*.
- **Reading pane caret.** There is no keyboard caret or Shift+arrow selection in Resource text,
  so the keyboard-only right-click menu acts on the Verse at the top of the view (and on
  whatever a screen reader selected through AccessKit). Word-level actions need the pointer
  or a screen reader's selection.
- **Library rows** reorder by drag or the row's right-click menu; the rows themselves have no
  Shift+F10 menu, and each row's drag handle is a Tab stop.
- **Tab order is long** (toolbar, Command box, then each Panel's tab bar and header). F6 and
  Shift+F6 now move between the menu bar, the Toolbar and the Panels, and Ctrl+1…9 go straight
  to a Panel (#215, `keyboard-navigation.md`).
- **What is checked** is text drawn as text shapes against solid fills. Launcher icons and
  other line drawings are checked only through the chrome colour test, not as drawn.
- **Surfaces not built yet**: the Atlas (#150) and the Home Tab (#178) are open tickets.
  Because `every_tab_kind` matches `TabKind` without a catch-all, the first
  of them to add a Tab kind has to add it to the audit.
- **No screen reader was run.** The checks read the AccessKit tree the app publishes; nobody
  has tried NVDA, VoiceOver or Orca against it on this host (no display, no screen reader).

## Previews

Rendered by `a11y_audit::previews` (`UPDATE_PREVIEWS=1`) from the harness, converted with
ffmpeg:

- [Focus ring on Get Resources' Lexicons chip, reached with Tab](../previews/a11y-focus-ring-get-resources-kittest.png)
- [The right-click menu from Shift+F10 alone: the top Verse selected, its target focused](../previews/a11y-keyboard-menu-kittest.png)
- [Dark theme: the Tools pane's selected row and the Link set chip's dark text](../previews/a11y-dark-tools-pane-kittest.png)

# The GPUI app (#398)

The desktop UI is moving to GPUI (ADR 0025); its cutover waits for this audit to be green and
for a screen reader to work on macOS, Windows and Linux. GPUI's AccessKit is on by default:
each control's role, name and state come from the element that draws it (gpui-base's
components, `components.rs`), Resource text from one node a paragraph (#19).

## What the audit covers

`crates/ui-gpui/tests/gpui/a11y_audit.rs` ports the egui audit above, test for test and by the
same names. Some of its keyboard tests live beside the surface they drive (in
`crates/ui-gpui/tests/gpui/`), named for the egui test they port:

| egui test (`a11y_audit_tests.rs`) | GPUI test |
|---|---|
| `every_tab_kind_names_its_interactive_nodes` | `a11y_audit.rs` (every Tab kind and state, with the Starter subset and with an empty Library; also the Guides, the Factbook, the Atlas and the Timeline with no Key, and Text Comparison's + Bible menu) |
| `every_pane_menu_and_window_names_its_interactive_nodes` | `a11y_audit.rs` (the four toolbar panes, the Command box, the View and Help menus, the tour, Customize toolbar, Fonts, Highlight styles, the Theme editor, Copy verses, New Collection, the right-click menu; Esc closes each) |
| `keyboard_only_fonts`, `_command_box`, `_customize_toolbar`, `_right_click_menu`, `_home`, `_factbook`, `_parallel_resources`, `_keyboard_shortcuts`, `_settings`, `_panel_separator`, `_timeline`, `_floating_window` | `a11y_audit.rs` (each as egui's steps; the Factbook's name goes into the Guides pane's Factbook box, #478) |
| `keyboard_only_starter_library`, `_get_resources`, `_collections` | `resources.rs` |
| `keyboard_only_missing_resource_buttons`, `_exegetical_guide`, `_topic_guide` | `guides.rs` |
| `keyboard_only_toolbar_pane_and_history`, `_favorites` | `favorites.rs` |
| `keyboard_only_interlinear` | `interlinear.rs` |
| `keyboard_only_search_views` | `search.rs` |
| `keyboard_only_reading_plans` | `reading_plans.rs` |
| `keyboard_only_copy_verses`, `escape_closes_the_window_with_the_keyboard_not_the_one_behind`, `escape_in_the_note_editor_leaves_the_window_behind_open` | `notes_keyboard.rs` |
| `every_surface_meets_wcag_aa_contrast_in_every_theme_and_page_tone` | `a11y_audit.rs` (also the Guides, the Factbook, the Atlas and the Timeline with no Key, in an empty Library) |
| `chrome_text_colours_meet_wcag_aa_on_every_chrome_background` | `a11y_audit.rs` |
| `previews` | not ported: GPUI's frames are its rendering goldens (`tests/rendering.rs`) |

Beside them, unnamed-control audits over the states the audit does not open: the Notes Tool's
menus and dialogs (`notes_keyboard.rs`), the #397 Tabs' windows (`tool_tabs.rs`), the Search
Tab's results (`search.rs`).

```sh
cargo test -p obs-ui-gpui --test gpui a11y_audit::   # the audit
cargo test -p obs-ui-gpui                            # and every surface's own keyboard tests
```

It runs in `cargo xtask ci` with the rest of the crate's tests.

### 1. Every control has a role and a name

GPUI's test windows never turn accessibility on, so there is no AccessKit tree to read in a
test. A node is what the element records for headless tests (gpui-base's `.test_support()`):
its role, label, value, focus and bounds. A node is **interactive** (egui's audit's: a node
AccessKit can click or focus) when its role is one a screen reader announces as something to
act on (button, link, check box, switch, radio button, text field, combo box, menu item, list
item or option, tab, cell, slider, splitter), or it has any role and takes the keyboard (a
focus binding; GPUI then offers AccessKit's Focus). A node with another role (a group, an
image) that can only be clicked is not seen: the snapshot has no actions (see Gaps left). A node with no role is no AccessKit node; a
window and a scroll bar need no name. Its **name** is its label (a Label's value). Every
visible interactive node must have one. The match in `every_tab_kind` has no catch-all, as
egui's, and the test asserts it read more than 2,000 interactive nodes, so a pass that drew
nothing fails.

### 2. Everything works from the keyboard, with a visible focus ring

As egui's: keyboard events only, open, use, close. `tab_to` presses Tab until the named control
has the keyboard (the innermost node whose focus scope holds it, named or not, as egui's
AccessKit focus) and then checks a border in the focus colour (lapis; a primary button's inner
ring in its label's colour) is painted round it: the window's painted quads, the ring holding
the node and no more than 8 points bigger, as egui's. A text field's ring may be 12 points
bigger: its node is the editing area inside the 10-point padding of the frame the ring goes
round, where egui's node is the whole frame. Ctrl is pressed as Cmd on macOS. Steps differ from
egui's only where GPUI names a control differently (a header's Filter box is "Filter Keyboard
shortcuts", not "Filter").

### 3. Contrast meets WCAG AA in every Look × Page tone

GPUI's test windows draw text with no glyphs and keep their scene private, so the contrast test
draws in a headless context (as `tests/rendering.rs` does) with the platform's text system
(Linux: the bundled fonts only; macOS: CoreText) and a renderer of its own
(`tests/support/paint.rs`). GPUI hands it each frame's scene; it keeps each glyph's colour,
place, font size and weight and draw order, and each solid fill with its clip. A glyph's
background is the fills drawn before it under its middle, composited over the shell colour;
neighbouring glyphs on a row in one colour on one background are a run. The thresholds are
egui's: 4.5:1, or 3:1 for large text (24 pt, or 18.66 pt bold) and for symbols that are not
words, in Light and Dark; 7:1, or 4.5:1 for large text, in High contrast light and dark; with
each Page tone (Auto, Paper, Sepia, Dark): 16 combinations, every Tab state and overlay of
section 1. Disabled controls and the Theme editor's preview are exempt, as egui's. A stroke (a
border with no fill, such as the Timeline's grid lines, egui's `line_segment`s) is not a
background, as in egui's, which reads text on filled rectangles only; unlike egui's, which
takes a row's background under the row's middle, each glyph's is under its own middle. The recorder
reads glyphs only: the icons, which GPUI draws as SVG sprites (egui as glyphs, which its audit
reads as symbols at 3:1), are not checked against what they are drawn on. They are drawn in the
chrome's text colours (ink, muted, lapis and the like), which `contrast_shorts` below holds to
the text thresholds on every chrome background. Unlike egui's, text laid out by the layout
workers (Resource text, a Note's, the User guide's) is checked too, against what it is drawn
on: about 400,000 runs a pass. The test fails when a surface in some Theme and Page tone shows
no text it read, or the pass reads fewer than 300,000 runs (egui's asks only more than 10,000
in all).

`chrome_text_colours_meet_wcag_aa_on_every_chrome_background` runs
`theme_editor::contrast_shorts` (egui's `theme::contrast_shorts`) on the four built-in themes
and checks the Grid view's heat cells' text at every heat, in every Theme at AA.

The contrast test runs on Linux and macOS (the platforms with a text system it can make off the
main thread); Windows runs the other tests.

**Added with #504:** the Theme editor's colour buttons are `ColorWell`s named "<role> colour"
with the colour as their value ("#202629ff"), as egui's; the colour picker they open is a menu
in the overlays audit, its values named "R value", "G value" and "B value" (their text "R 45"
their value), and its square and hue strip `Slider`s named "Saturation and value" and "Hue"
(egui gives those no role or name). The scroll bar egui's `ScrollArea` draws over the Guides'
pages, the Word Study, Topic Guide and Factbook choosers, Word Info's page and the Atlas,
Timeline and Cross-references lists is a `ScrollBar` node, with no name, while the content
overflows, as egui's; it is not a Tab stop (egui's is not).

## Findings and fixes (GPUI)

Each fix is its own commit after the audit's; `ui-gpui.md` ("Accessibility parity") has the
detail.

| Finding | Fix |
|---|---|
| A Launcher's pane opened from the toolbar's end hung from an unnamed 1-point button | Presentational |
| Alt+H's Home left the keyboard in the Bible's pane, no longer drawn: Tab moved nowhere and no shortcut ran | A control that had the keyboard and is drawn no more gives it to the window (main and floating windows) |
| Shift+F10, Passage Guide, Enter: the keyboard went back to the Bible, so Ctrl+W closed the Bible | An action chosen from the keyboard that shows a Tab gives that Tab the keyboard, as the Command box does |
| Panel dividers were for the pointer only | "Resize Panels" splitters lying as the divider does, Tab stops that the arrow keys move exactly 24 points, as egui's, however fast the keys come |
| In a floating Search Tab whose Bible was being indexed, Enter gave the keyboard to a results list not drawn | The Tool holds it until the list is drawn |
| Dark: the Command box's muted detail on its highlighted row (lapis tint) 4.497:1 | The highlighted row is the selection, framed inside in High contrast, as egui's |
| The User guide in a Page tone not the Theme's (Paper in Dark): the page's ink on the chrome, 1.01:1 | Its lines keep their own page unless the tone's ink, links, accent and verse numbers all read on the chrome, as a Guide's snippets do. egui's User guide had the same fault, which its audit missed (it does not read glyph quads); fixed the same way in #462, its lines on the chrome's field checked by `user_guide_tests::the_guide_text_reads_in_every_theme_and_page_tone` |
| Customize toolbar's focus was not observed for tests | Observed (tests only) |
| High contrast: a Timeline label's glyph where a tick's grid line crosses it read as drawn on the line, black on #8c8c8c 6.25:1, white on #777777 4.48:1 (#392) | The grid lines are strokes, as egui's `line_segment`s, which the labels cross, not fills they sit on |

## Gaps left (GPUI)

- **What the names test reads** is what the app's elements record for tests: a control drawn
  without `.test_support()` is not seen. `components.rs`' controls all record themselves;
  a raw `div().role(…)` must too. The shape of the AccessKit tree (parents, `labelled_by`,
  actions) cannot be checked headlessly (#374); the screen-reader passes below check it.
  The reading pane's synthetic Link nodes (its Tagged words and references) are checked as
  the AccessKit nodes the paragraph hands GPUI's subtree builder
  (`reading::observed::Paragraph::link_nodes`: role, name, description, bounds in device
  pixels, and the key its synthetic id is made from, unique in the paragraph); the builder,
  which hashes that key with the paragraph's id, is GPUI's own and cannot be made outside it,
  and test windows never turn AccessKit on (`cross_references.rs`
  `scripture_ref_and_zero_width_xref_hover_draw_worker_previews`, `reading.rs`
  `every_laid_block_in_view_is_a_paragraph_node_with_its_links`).
- **#414's surfaces** (Books, the historic-Book collections, the Christian Open Library, Sync
  conflicts) are not on GPUI yet. A new Tab kind will not build until `every_tab_kind` opens it;
  a new window or menu is added to `every_overlay`.
- **Upstream** (from #373): on Windows, NVDA and Narrator reach the window's content only after
  focus leaves the window and comes back; cached views lose their accessibility nodes
  (zed-industries/zed#66690); Orca on Wayland was untested upstream.
- egui's gaps that GPUI shares: no keyboard way to dock a Tab elsewhere (Move to a new
  window and the Tab menu's commands are the way), no keyboard caret in Resource text
  (Shift+F10 acts on the Verse at the top of the view).

## Screen-reader QA (owner)

The audit checks what the app publishes; only a screen reader shows what a user hears. Run this
on a release candidate built with `--features gpui`, on each system, with the Starter library
installed (Library → Starter library). Use the default Look and Text size first; repeat
"Reading" in High contrast dark.

### Where to record results

Add one row per run to the table below (system and version, screen reader and version, build,
date, and pass or the issue numbers). File each gap as a GitHub issue labelled
`accessibility`, titled "GPUI screen reader: <system> <screen reader>: <what>", with the step,
what was announced and what was expected; link it from the row. A gap in GPUI itself (not this
app) is filed upstream too and linked.

| System | Screen reader | Build | Date | Reading | Navigating | Searching | Annotating |
|---|---|---|---|---|---|---|---|
| | | | | | | | |

### Each system

Run the four tasks below once for each screen reader, with the keys and reading commands of
that system. Ctrl in the steps is Cmd on macOS.

- **VoiceOver, macOS** (Cmd+F5 to turn it on; VO is Control+Option). Read the Bible's text with
  VO+→ (next item) and VO+A (read from here); interact with the text group with VO+Shift+↓
  first if VoiceOver reads it as one group. Check the rotor (VO+U): the Bible's headings and
  links are listed. Reading, step 2 passes when VO+→ moves paragraph by paragraph through the
  verses; Navigating, step 3, uses Control+Tab. Shift+F10 needs Fn on many Mac keyboards
  (Fn+Shift+F10). VoiceOver's own key for an item's menu, VO+Shift+M, should open the same
  right-click menu: try both in Navigating, step 6, and Annotating, step 1, and file VO+Shift+M
  doing nothing as a gap. Alt+1 is Option+1. Known to check: the menu bar is the window's title
  bar (#297): VO+M reaches the app's menu bar too; a floating window's top tab bar is its title
  bar too, and VoiceOver still reads that window's title ("HEB — Open Bible Software").
- **NVDA, Windows** (Ctrl+Alt+N). Reading, step 2: NVDA+Space switches browse mode on;
  ↓ reads line by line, NVDA+↓ reads all; in focus mode Tab moves between controls. The known
  upstream bug: if the window is silent at Start, Alt+Tab away and back, and record it.
  Navigating: check NVDA+T reads the window's title and NVDA+Tab reads the focused control's
  name and role.
- **Narrator, Windows** (Ctrl+Win+Enter; the Narrator key is Caps Lock or Insert). Reading,
  step 2: scan mode (Narrator+Space), ↓ by line. Navigating: Narrator+Tab (Read item) on each
  control reached reads its name and role. The same upstream bug as NVDA's; record whether
  Alt+Tab was needed.
- **Orca, Linux** (Super+Alt+S, or `orca` from a terminal), on X11 and on Wayland (upstream
  never tried Wayland: record which). Reading, step 2: Orca+A switches browse mode on in the
  document, ↓ reads by line, Orca's Say all reads on. Navigating: Orca's Where am I reads the
  focused control's name and role.

### Start (every system)

1. Start the screen reader, then the app. Pass: the window's title ("Open Bible Software") is
   announced. On Windows, if nothing in the window is announced, press Alt+Tab away and back
   (the known upstream bug): record whether that was needed.
2. Press Tab. Pass: the first control (the menu bar's **File**) is announced as a button or
   menu item with its name.

### Reading

1. Ctrl+L (Cmd+L on macOS), type `jn 3:16`, Enter. Pass: the Command box is announced as a
   text field named "Command box"; while typing, the suggestions are announced as a list
   ("Command box suggestions") with the highlighted one's name and place ("John 3:16, 1 of n");
   after Enter the Bible goes there and the keyboard goes back where it was.
2. Tab to the Bible's text. Pass: a document named for the Bible ("King James Version…") is
   announced; reading by line or paragraph (VoiceOver: VO+→; NVDA and Narrator: ↓ in browse
   or scan mode; Orca: ↓) reads the verses as paragraphs, verse numbers in place.
3. Page Down, then Ctrl+Page Down (next chapter). Pass: the text read next is the new place;
   the reference box ("Go to a reference in KJV") says the new reference when tabbed to.
4. Ctrl+] (Cmd+]). Pass: the next Bible in the same Tab is announced (its tab's name changes);
   "Previous of your Bibles" is reachable with Tab.
5. Repeat 2 in High contrast dark (View → Theme). Pass: the same.

### Navigating

1. F6 and Shift+F6. Pass: the menu bar, the toolbar and each Panel are reached in turn and
   announced.
2. Ctrl+1 and Ctrl+2 (Cmd on macOS). Pass: the keyboard goes to that Panel's Tab, announced.
3. Ctrl+Tab (Control+Tab on macOS), hold Ctrl, Tab again, let go. Pass: the switcher's Tabs
   are announced as you move; letting go opens the chosen one.
4. Tab to a separator between Panels. Pass: "Resize Panels", a splitter; → twice widens the
   left Panel and the keyboard stays on the separator.
5. Alt+T (Tools pane), ↓ to History, Enter. Pass: the pane's items are announced as menu
   items as ↓ moves; History opens and is announced; Ctrl+W closes it.
6. Shift+F10 in the Bible's text. Pass: a menu opens; its targets ("Verse: Gen 1:1") and
   actions ("Passage Guide", "Add Note on verse") are announced as Tab moves; Esc closes it and
   the keyboard returns to the text.
7. Ctrl+, (Cmd+,). Pass: Settings opens with "Search settings" announced; typing `page tone`
   and Tab reaches "Page tone: Sepia"; Space chooses it and its state is announced.

### Searching

1. Ctrl+Shift+F (Cmd+Shift+F). Pass: the Search Tab opens; Tab reaches "Search for", a text
   field.
2. Type `love`, Enter. Pass: the result count is announced or reachable ("n verses"); the
   keyboard is on "Search results", a list; ↓ moves through the hits and each hit's reference
   and text are announced; Enter opens it in the Bible, which reads from that verse.
3. Tab to "Grid", Enter. Pass: the Grid view is announced; its cells are reachable and named.
4. Ctrl+F (Cmd+F) in the Bible's text, type `light`, Enter. Pass: the Find bar's field and its
   match count are announced; Enter moves to the next match.

### Annotating

1. Shift+F10 in the Bible's text, Tab to "Verse: Gen 1:1", Tab to "Add Note on verse", Enter.
   Pass: the Note editor opens with the keyboard in it, a text field named "Note".
2. Type `Light first`, Esc. Pass: the editor closes, the Note is saved (its marker shows by
   the verse), the keyboard is back in the text.
3. Select a verse with a screen reader's selection (or Shift+F10 on the verse), then Alt+1
   (Option+1 on macOS).
   Pass: the Highlight is added; in the selection toolbar, "Highlight: <style>" buttons are
   announced.
4. Open Notes (Ctrl+L `notes`). Pass: the Note's card is announced with its reference and text;
   "Edit the Note on Genesis 1:1" and "Note menu" are reachable with Tab; Esc after editing
   saves.

Pass for a task: every step's pass holds. Anything announced unnamed ("button", "group" with no
name), not announced, or announced wrongly is a gap: file it as above.
