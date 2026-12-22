# The GPUI UI (`obs-ui-gpui`)

The desktop UI is moving from egui to GPUI (ADR 0025; the map is #371). Until the cutover
(#401), `crates/ui-gpui` (package `obs-ui-gpui`, layer 6) is built beside `crates/ui-egui`, and
the egui app is the one that ships.

## Build and run

The UI is a cargo feature of `apps/openbible` (ADR 0025, rule 2):

```sh
cargo run -p openbible                                         # the egui app (default)
cargo run -p openbible --features gpui                         # the GPUI app (egui compiled in too)
cargo run -p openbible --no-default-features --features gpui   # the GPUI app, no egui at all
cargo run -p openbible --features gpui -- --smoke              # open, draw a frame, quit
```

With both features on, the GPUI app opens. The benchmarks (`openbible --bench`) need egui; GPUI's
headless bench is `cargo bench -p obs-ui-gpui --bench headless`, and the windowed bench needs
both UIs (`--features bench-windowed`; docs/dev/bench.md).
`--smoke` prints how long after start the first frame was drawn and exits with 0, or exits
with 1 if no frame is drawn within a minute; CI runs it on Linux, macOS and Windows (the
`gpui-smoke` job).

Both apps open the same Session: `obs_engine::launch::open_session` adds the library, the
User database, the Starter library, the Search index and alias caches and the Log folder, and
`obs_engine::launch::start_update_checks` sets up the update checks. The app adds the Fetch
transport and the OS language.

## The Workspace (#385)

`crates/ui-gpui/src/workspace.rs` draws the engine's Panels and Tabs in `gpui-base`'s
`DockArea` (docs/research/gpui-stack.md), kept in step as the egui Shell keeps `egui_tiles`:

- **Engine → dock:** each frame applies the engine's Effects: `Opened` puts the Tab where its
  `Placement` says (into a Panel, or a new Panel on a side of another, `levels` out), `Focus`
  and `Activate` show it, `Closed` removes it, `Rebuild` builds the dock from
  `Workspace::arrangement` (a Layout or the Last session), `ResetLayout` makes the default
  arrangement, `PromptLayoutName` asks for a Layout's name, `Message` shows a toast. Moving
  views and Tools' windows come with their tickets.
- **Floating windows** (#388) are GPUI windows of their own, each with its own dock: see
  [Floating windows](#floating-windows-388) below. A Tab is never closed because a dock left
  it out: a Tab the arrangement misses goes into its Panel (`workspace::with_every_tab`).
- **Dock → engine:** after every change of the dock (a drag, a split, a ×) the Shell tells the
  engine each Panel's Tabs (`sync_panels`: a Tab no Panel shows is closed and goes to
  Recently closed, #214) and records the arrangement for Layouts and the Last session. A dock
  tab group is an engine Panel (`DockMap::groups`); a dock panel is a `TabView`, one per Tab.
- **A Tab:** its header strip (link chip, ‹ ›, the reference or Key box running `tab.go`,
  title, the Parallel resources switcher, Interlinear and its lines menu, Filters, Aa (only with a
  Text size Resource, #396, below; egui's order on screen, so Tab follows it), ⋯ with the Text
  size row and Find… (a reading Tab), Close Tab and Reopen closed Tab; in a
  narrow Panel a Resource Tab's own controls go to a second line, as egui's) over `workspace::tab_content`: the hook the
  reading pane (#380) and the Tools plug into, one `match` arm per Tab kind. A Tool shows a
  placeholder until its ticket.
  - **As egui's `header` (#475):** the title is egui's `title` (a Resource Tab's Resource's
    own title, "KJV (test)", not the Tab's "KJV"), muted and small, cut short with "…", and
    sits right before the controls after it (egui lays them, then the title, out right to
    left): before the Parallel resources' ‹ in a Resource Tab, before Aa, ★ or ⋯ in another.
    As egui's, it shows only with `size::HEADER_TITLE_MIN` (72 points) of room and in a header
    with `size::HEADER_NARROW` (430 points) or more inside its `inset::BAR` (`space::M` each
    side, so a header 446 points wide or more): the header's width and the title's room
    are those of the last frame's layout (`measure`, which asks for a frame when one
    changes; the first frame shows it).
    The Parallel resources dropdown is egui's ComboBox (`components::combo_box`): at least 72
    points (`size::HEADER_CHOOSER`, egui's `ComboBox::width`, a least width: a longer
    abbreviation widens it and shows whole, with no "…"), the abbreviation small, egui's filled
    triangle at its right
    (`paint_default_icon`, 0.7 × 0.45 of egui's 14-point icon width) in the ink, and while
    its list is open egui's open widget (the selection fill, a lapis edge, lapis text and
    triangle); an AccessKit ComboBox, expanded while open. The Link set's colour runs down
    the header's left edge and its Find bar's (`link_set_bar`, egui's `link_color`, the
    unlinked grey for none), `space::XS` wide on the focused Tab and `space::XXS` on the
    others, and the focused Tab's header is on the field colour, the others' on the surface,
    as egui's. The strip is inset as egui's (`inset::BAR` and the `space::XS` before the link
    chip), and laid out as egui's from the widths of the last frame (`measure`): Aa, ★ and ⋯
    (egui's `header_controls`), a Resource Tab's own controls (the Parallel resources,
    Interlinear, Filters; egui's `header_resource_controls`) and the room from the box on. A
    Resource Tab's controls go to a second line, alone and at the right, when they would leave
    the box less than `size::HEADER_BOX_NARROW` (egui's `second_line`, #303); Aa, ★ and ⋯ stay
    on the first. The box (a reference, a Key, a filter) is the room the controls after it
    leave, at most `size::HEADER_BOX` (140 points; `size::HEADER_BOX_NARROW`, 110, in a narrow
    header) and at least `size::FIELD_NUMBER` (48), and the controls after it are laid out
    from the header's right edge, as egui's right-to-left layout: without room they run over
    the box, and ⋯ stays at the right. Nothing wraps. ← → are egui's frameless buttons
    (`history_buttons`, `frame(false)`: `components::frameless_icon_button`),
    `size::CONTROL_COMPACT` (22 points) wide with no fill or edge, hovered or not; the
    keyboard's focus ring still goes round them. ⋯ stays a framed `components::icon_button`:
    egui's is a framed `MenuButton`.
    Tests: `tests/gpui/tab_header.rs`
    (`the_resource_title_sits_right_before_the_parallel_controls`,
    `the_parallel_chooser_is_a_combo_box_with_its_triangle`,
    `the_parallel_chooser_grows_to_a_long_abbreviation`,
    `the_link_set_bar_runs_down_each_header_wider_on_the_focused_tab`,
    `the_title_gives_way_without_room_for_it`,
    `the_header_box_is_egui_s_width_and_narrower_in_a_narrow_header`,
    `the_resource_controls_go_to_a_second_line_as_egui_s`,
    `the_history_buttons_are_egui_s_frameless_buttons`).
  - **← → and the box only with a Key (#489):** as egui's `header`, ← → show only before a
    Key box (`history_buttons` after a reference, a Lexicon's or Dictionary's entry, a word,
    a name or a topic: `HeaderBox::Reference`, `Lexicon`, `Headword`, `Word`, `Name`,
    `Topic`), a Filter Tab (the Library, Notes, Favorites, History, Settings, Keyboard
    shortcuts, the User guide) has its Filter box alone, and a Tab with no Key
    (`HeaderBox::Keyless`: Home, Search, About, Credits, Get Resources, the Starter library,
    the Import report, Back up & restore, Reading plans) has neither, so its title and Aa ★ ⋯
    follow the link chip. Test: `tab_header.rs`
    `history_and_the_box_show_only_for_a_tab_with_a_key`.
  - **Intended differences:** egui's narrow header with a Resource's controls on its first
    line (the chooser 52 points, `size::HEADER_CHOOSER_NARROW`, "Int.", and Filters in ⋯'s
    Visual filters submenu) is not drawn: Filters stays in the header (⋯ has no submenu here),
    and with it a Resource's controls (187 points or more for every Resource of the test
    library) never leave a narrow header's box `size::HEADER_BOX_NARROW` (its room is about
    238 points at most), so they go to the second line, which egui draws full size too.
    egui keeps that first line only while its compact controls, measured there, leave the box
    110 points: they are at least 120 points (‹ and ›, `components::button`s 30 points wide
    with their padding, and the 52-point chooser, `space::XS` apart; a Bible's "Int." more),
    so it needs about 234 points of room after Aa ★ ⋯, more than a header under 430 points
    leaves once its link chip, Contents button and ← → are laid out. Its next frame puts them
    on the second line at full size, where they stay: the compact first line is only ever a
    first frame in egui, so it is not ported (#489).
- **A Resource Tab** has one reading pane (`workspace::ResourcePane`), made when the Tab
  opens and kept, across frames and drags, until it closes; a Layout restored makes every
  pane again, as egui does. Its Resource is read from its file once, for every Tab, Text
  Comparison and Word Study Open in … link, and kept until it is removed or replaced
  (`Shell::resource_doc`, the egui Shell's `doc` and `docs`). As the egui Shell's `load`, the
  Tab learns the Resource's numbering and Keys, and the pane starts at the Tab's location (else
  its Link set's, else another Bible's, else the first Verse).
  - A Lexicon or Dictionary starts at the Tab's Key (else its Link set's, else its first entry).
  - The Tab's navigation moves the pane: the engine's `Navigate` and `NavigateEntry` Effects
    (`tab.go`, the header's reference or Key box, Back, Forward) jump it; `NavigateStandard`
    and `NavigateOpened` go through the engine first. A parallel Resource switched in is loaded
    into the pane again, and a Resource file replaced is read again.
  - Where the pane is scrolled is the Tab's location (`Workspace::scrolled`), and in a Lexicon
    or Dictionary the user scrolled, the entry at its top is the Tab's Key, so the header box
    and Back follow it. Only a pane drawn in the last frame is asked where it is: a pane not
    shown never lays text out outside a frame's budget. Its Link set follows (#386, below).
  - A Resource with no text (a Cross-reference set, a People & places index) says where its
    data shows, with one button that goes there. A Resource that cannot be read says so, with
    Retry and Details; the error shows only after Details (#223).
- **Overlays** (the + menu, the ⋯ menu, the Layout-name dialog) occlude what is under them,
  so a click on them never reaches a reading pane. How each opens, closes and gives the
  keyboard back: [#432](#menus-popovers-dialogs-and-toasts-the--menu-aa-and-tab-drags-432).
- **The Panel's +** opens its menu under it: each Resource, the Library, the Guides and the
  Tools, in that Panel (Ctrl/Cmd-click: a new split beside it), as egui's (#432).
- **Layouts** are engine data: save (the name dialog), restore, rename and delete run the
  `layout.*` commands; a Layout saved by the egui app restores in GPUI, in its proportions.
  Each split preserves its raw saved weights. Resizing changes their proportions without
  changing their total.
- **The Last session:** the GPUI app restores it at launch and writes it as egui does: as
  the Workspace changes (a Panel or Tab change at once), at the end of each frame at most once
  a second (the egui Shell's `save_session`; a save skipped inside the second waits on a timer,
  not a frame, and wakes nothing more:
  `workspace::once_the_last_session_is_saved_the_idle_app_draws_no_frames_and_arms_no_timers`),
  in the main window's turn outside its frames while floating windows are open and it draws
  none (as eframe's root update runs while hidden;
  `floating_windows::a_tab_moved_in_a_floating_window_is_saved_within_a_second_while_no_window_draws`),
  at quit, before Restart now (#276) and when a floating window is moved or
  resized. So where each Tab is scrolled and History's Visits survive a crash, and History's
  day headings and Reading plans' today move on after midnight (`Session::save_last_session`
  refreshes both). Writing starts with `Shell::restore_at_launch` (`Shell::set_save_session`):
  GPUI draws the window's first frame before the Workspace is restored, and a save then would
  write an empty Workspace over the Last session. The component catalogue
  (`OBS_GPUI_CATALOGUE`) restores nothing and writes nothing; a run with `OBS_GPUI_READ`
  restores it but writes nothing (`Shell::read_at_launch`). A Last session and a Layout
  GPUI writes restore in the egui Shell with the same Panels, Tabs, rows and shares, and
  egui's restore in GPUI
  (`workspace::a_last_session_and_a_layout_written_by_gpui_restore_in_the_egui_shell`,
  `workspace::a_last_session_written_by_the_egui_shell_restores_in_gpui`, both new; the
  per-frame save: `workspace::a_tab_moved_with_nothing_else_done_is_saved_within_a_second`,
  new, and `report_problem::the_last_session_is_saved_within_a_second_of_a_change_so_a_crash_keeps_it`).
- **At launch** (`Shell::show_launch`, the egui `App::with_file` and its first frame): over
  the restored Workspace a Crash report is offered (#219), the Resource of a file given on the
  command line shows on top (its most recent Tab focused, else it opens:
  `Shell::show_startup_resource`, as egui's), the first problem the launch met (a file or
  the User database that could not be read) is shown as a message, and with no Starter library
  bundle Library → Starter library opens to offer its download (#131). Tests:
  `launch::a_file_given_at_startup_shows_over_home_even_when_it_is_the_star_bible`,
  `launch::without_a_bundle_the_starter_library_offer_opens_beside_home_not_over_it` (ports of
  the egui `home_tests`) and `launch::the_first_problem_the_launch_met_is_shown_as_a_message`
  (new: egui has no test of it).
- **A Tab opened beside another** (Ctrl/Cmd-click in the + menu or the Library pane, a
  Command box or Guide `split`, the Library drag's right quarter, a Parallel passage's Text
  Comparison, Reopen closed Tab beside its neighbour; every `Placement::NewPanel`) goes in as
  egui's `attach_beside` puts it (#455): when the row (or column) holding the Panel it opens
  beside runs the same way, the new Panel joins it, and the row is shared as egui_tiles shares
  a Linear given a child: the new Panel gets weight `1.0`, and the others keep their raw
  weights. For example, the reset layout's `2:1` becomes `2:1:1`, not an extra third
  (`workspace::sizes_with_new` undoes the dock's half-anchor sizing). Otherwise the Panel and
  the new one become a new row (or column) of two halves in the Panel's slot, and that slot
  weighs `1.0`, as egui's (its `replace_child` leaves the slot's share behind): Reopen closed
  Tab below a Panel holding `2` of a `2:1` row makes the row `1:1`
  (`workspace::sizes_with_wrapper`). With nothing to open beside (no focused Tab) the new
  Panel goes beside the whole dock, egui's root: the dock's one-child root split is not a
  level of its own, its child is egui's root. When what the new Panel goes beside (the whole
  dock, or where a `levels` walk stops) is a row running the new Panel's way, it is wrapped
  with it and merged as egui_tiles' simplify merges it: its weights scaled to sum `1.0`, the
  new Panel `1.0`, so a `2:1` row becomes `[0.667, 0.333, 1]` (`workspace::sizes_merged`;
  the dock splices the row too, but leaves the new Panel unsized); when that row is itself
  in a column, the wrapper's slot of the column weighs `1.0`, as egui's `replace_child` leaves
  it (Reopen closed Tab beside `b` a level out of Column[Row[a, b], c] makes a `3:1` column
  `1:1`). Closing keeps egui_tiles'
  simplify: a row closed down to one Panel leaves no weight behind (the next Panel beside it
  gets half), and a row or column closed down to one Panel hands its slot's weight to it, in
  the main window and in a floating one (`DockMap::remember_split_shares`). A Tab opened beside another may write the
  Last session more than once: the dock reports each of its edits (add, move, resize, select)
  as a layout change. A Text Comparison
  opened from a Guide in the reset layout gets a quarter of the row (about 320 points at
  1280), as egui's. Tests: `tests/gpui/workspace.rs`
  `a_tab_opened_beside_a_panel_in_a_row_gets_a_share_of_the_row`,
  `equal_looking_saved_rows_keep_their_distinct_weights_when_splitting`,
  `closing_a_split_keeps_only_the_surviving_layout_weights`,
  `promoting_a_row_after_two_closes_keeps_its_weights`,
  `a_tab_opened_below_a_panel_in_a_row_wraps_it_in_a_column_of_weight_one` and
  `a_tab_opened_beside_the_whole_dock_shares_it_as_egui_wraps_its_root`, and
  `a_tab_reopened_beside_a_row_a_level_out_shares_it_as_egui_wraps_and_merges`;
  `tests/gpui/floating_windows.rs`
  `closing_a_split_in_a_floating_window_keeps_only_the_surviving_layout_weights`; the widths in
  `overlays.rs` `the_plus_menu_opens_under_its_panels_plus_and_runs_there`, `toolbar.rs`
  `a_resource_dragged_out_of_the_library_pane_docks_where_it_is_dropped` and
  `text_comparison.rs` `a_text_comparison_beside_a_guide_wraps_its_chips_and_each_bibles_text`.

## Link sets, Parallel resources and keyboard navigation (#386)

- **Link sets** follow continuously, as the egui Shell's reading pane does:
  - The leader is the pane the user scrolled (wheel, keys, thumb) or jumped. In `sync_panes`
    a pane the user moved calls `Workspace::user_scrolled`; the engine moves every other
    member through each Bible's Verse map and queues `Effect::Follow`. A pane that moved by
    itself (a follow landing, a new width) only updates its own Tab (`Workspace::scrolled`).
  - The followers' Effects are applied in the same frame (`Shell::apply_effects` after
    `sync_panes`). `ReadingPane::follow` lays nothing out on the UI thread: a block not laid
    out yet shows as a placeholder and the follow lands when a worker delivers it, a block
    already laid out eases in unless motion is reduced. Followers settle within 3 frames
    (#19 rule 3), which `tests/gpui/link_sets.rs` checks with paced frames.
  - In a Lexicon or Dictionary Tab the user scrolled, the entry at the top goes to
    `Workspace::user_scrolled_entry`, and the other Lexicons and Dictionaries of its Link set
    go to the same entry (`Effect::NavigateEntry`).
  - The link chip, and a right click on a linkable Tab's tab, open the egui Link set menu:
    Not linked, then Link set A to D (`obs_engine::LINK_SETS`), the current one marked.
    A right click on a tab the Panel is not showing shows that Tab first.
  - The header menus (Link set, Parallel resources, ⋯) take the keyboard on their first item
    when they open; Up and Down move in them, and Esc or a click outside closes them with the
    keyboard back on the control that opened them. The current item is the selected one, for
    screen readers too.
- **Parallel resources** (#151): a Resource Tab's header has ◀, a dropdown (egui's ComboBox,
  #475, above) of the Resources of the Tab's Resource type in Preferred order
  (`obs_engine::parallel_resources`), and ▶. They
  run `tab.parallel_previous`, `tab.parallel` and `tab.parallel_next` on the Tab, made the
  focused one first; the other Resource opens in the same Tab and Link set, at the same place
  in its own numbering. With no other Resource of the type, the three are disabled and say so.
  The pane is loaded again (`Effect::Switched`) and keeps the keyboard, so Ctrl+] again goes on.
  Back or Forward across a switch returns to where the pane was scrolled, inside a long
  Commentary section too (#436, below).
- **Keyboard navigation and shortcuts** (`keyboard.rs`, the egui `shortcuts` and
  `keyboard_nav`, #215):
  - A key typed in the window runs the command bound to it (`Session::shortcut`, the user's
    keys of #177), on the Tab the keyboard is in. A focused control's own key bindings come
    first; a reading pane leaves keys with Ctrl, Alt or Cmd to the shortcuts (Ctrl+Page Down
    is the next chapter, Alt+← is Back). With nothing else focused, the window has the
    keyboard, so shortcuts still run. On macOS Ctrl is Cmd, and the Control key runs only
    Ctrl+Tab, since Cmd+Tab switches apps. Ctrl+= and Ctrl++ are Ctrl+Plus (#137).
  - While a text field has the keyboard, the keys it uses that GPUI's field does not bind
    everywhere (`keyboard::TEXT_FIELD_KEYS`, the egui list of #292: Ctrl+Z, Ctrl+Shift+Z, Esc,
    Alt+← and Alt+→, Ctrl+Alt+Plus, Minus and 0), AltGr (Ctrl+Alt typing a character, as
    Windows reports it) and, on macOS, Option typing a character run no shortcut.
  - The Tab switcher: Ctrl+Tab and Ctrl+Shift+Tab list the Panel's Tabs, last used first,
    while Ctrl is held; letting go shows the pick, Esc leaves things as they were. It shows in
    the window it was opened in, centred on its Panel as egui's (`tab_switcher_ui` pivots it on
    the Panel's middle; #481, before which it was in the middle of the main window whatever
    the Panel): `Shell::panel_bounds` reads where the last frame laid the Panel out (the
    separators' record, #398), and the list is kept inside the window across and down by its
    real size, as egui keeps its Area on screen (spacers around it, `centred_in_window`; at
    most the Panel's width, at least `1.5 × size::MENU_COLUMN`, and the window's height, its
    rows scrolling past that; the #485 review's N4,
    `keyboard_navigation.rs` `the_tab_switcher_stays_inside_its_window`). A floating window
    that loses the keyboard closes the switcher opened in it, as
    the main window does (`keyboard_navigation.rs` `the_tab_switcher_shows_over_its_panel`,
    `floating_windows.rs` `the_tab_switcher_shows_over_its_panel_in_a_floating_window`; scene
    `tab-switcher-light-2x`, as the egui gallery's).
  - Ctrl+1…9, the switcher and F6 put the keyboard on the Tab's tab in its Panel's tab bar
    (`Effect::KeyboardToTab`), where its focus ring shows. F6 and Shift+F6 go round the main
    window's areas as egui's `cycle_area` (`Effect::NextArea`, #504): the menu bar (its first
    menu, File), the Toolbar while it is drawn (its first Launcher; when every Launcher
    overflows, the » button; at a side with every Launcher hidden, the pop-out control; not
    while it is Auto-hidden and away), then the Panels in screen order, from the area the
    keyboard is in (the menu bar's and the Toolbar's key contexts, `keyboard::AreaStops`; the
    Toolbar at the Top is inside the menu bar and counts as the Toolbar), else from the focused
    Tab's Panel. F6 typed in a floating window goes round that window's Panels only, as
    egui's `area_stops(Some(window))` (`floating_windows.rs`
    `f6_in_a_floating_window_goes_round_its_own_panels_only`); a window gaining the keyboard
    makes F6 run from a menu go round that window's areas (`AreaStops::keys_in`). With
    every Launcher hidden at a side, the stop is the pop-out control (`keyboard_navigation.rs`
    `f6_lands_on_the_pop_out_control_when_every_launcher_is_hidden`). Intended differences:
    F6 in the main window goes on to every floating window's Panels after its own (#388; egui
    stays in the main window), and the menu bar's stop brings the main window to the front; a
    Launcher's pane is part of the Toolbar's key context, so F6 from a control in an open
    pane starts from the Toolbar, where egui starts from the Panel under the pane's centre.
- **Panel motion** (#225, the egui `panel_motion`): when the set of Panels changes (a Tab split
  off, docked or closed), each Panel takes its new size at once, so its text is laid out once;
  an outline then eases from each resized Panel's old bounds to its new ones, and a new Panel
  fades in, over `tokens::motion::PANEL`. Nothing moves with Reduce motion, nor when a divider
  or the window resizes a Panel. Each Panel's frame records its bounds in prepaint, and the
  motion layer, prepainted after the dock, compares them with the last frame's there: a change
  settles from the frame that shows it, and asks for the frames it settles over.
- **Not yet:**
  - Lexicon and Dictionary followers lay their entry out on the UI thread
    (`ReadingView::jump_to_entry`), as in egui: settling off the UI thread (#19) needs an
    `obs_reading` change, with its ticket;
  - the Link-set follow time on a real display: `cargo xtask bench --windowed` (#384) times
    the followers frame by frame and holds GPUI to 3 frames, a manual gate run on the owner's
    desktop (docs/dev/bench.md). In CI the 3-frame target is checked by
    `tests/gpui/link_sets.rs`, `tests/gpui/windowed_bench.rs` and the headless bench's `jumps`
    (`cargo xtask bench --ui gpui`).

System motion is handed to the egui Shell only: its trait lives in `obs-ui-egui` and moves
down when a GPUI surface needs it. The system fonts and the rich clipboard have their own
copies of the traits here (`fonts::SystemFonts`, `copy_verses::RichClipboard`), which
`apps/openbible` hands `run_with` in a `SystemServices` (#396): its `fontdb` source and its
`arboard` clipboard, the ones it hands the egui app.

### Linux build dependencies

GPUI links fontconfig, xkbcommon, xkbcommon-x11 and xcb, and draws with Vulkan:

```sh
sudo apt-get install libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev \
  libvulkan1 mesa-vulkan-drivers
```

Without the fontconfig `-dev` package, `RUST_FONTCONFIG_DLOPEN=1` loads fontconfig at run time
instead.

## Automation, the smoke run and releases (#400)

The egui app's automation works in the GPUI app with the same variables, step language and
screenshots (`src/automation.rs`, the egui `App::with_automation_from_env` and `steps.rs`):

- **`OBS_SCRIPT="frame command {json}; …"`** runs commands through the registry at the given
  frames (`"tab": "focused"` is the focused Tab). A frame is one drawing of the main window:
  the automation runs on the frame just drawn, before the next (`Window::on_next_frame`), and
  asks for frames while anything is left to do, as egui's asks for repaints.
- **`OBS_INPUT`** is a JSON array of `[frame, event]` in egui's `Event` JSON, sent to the main
  window before that frame is drawn (frame 1's when the automation starts, as egui sends them
  before its first frame): `PointerMoved`, `PointerButton` (Primary, Secondary,
  Middle), `Text` (a keystroke a character), `Key` (egui's key names: `ArrowDown`, `Enter`,
  `Num1`, `A`, `F5`; `command` is Cmd on macOS, Ctrl elsewhere) and `MouseWheel` (points, lines,
  pages as 20 lines). Coordinates are the window's logical points. egui's other events (`Copy`,
  `Zoom`, …) are left out with a warning.
- **`OBS_STEPS`** is a JSON array of steps (`when`, `click`, `after_file`, `after_secs`,
  `skip_if`, `shot`), as egui's, with the same settling (3 frames, 0.4 s). A step reads the main
  window's last drawn frame from its **frame record** (#469, below): each shown element's
  accessible role, name, value and bounds, and each line of text the frame painted. `when`
  matches part of a name, a value or painted text; `click` an enabled Button, MenuItem, Link or
  ColorWell (egui exposes its menu items and links as buttons; a colour button is a ColorWell in
  both) named exactly that, clicked at its centre with pointer events on the `OBS_INPUT` queue.
  Of several matches it takes the first on screen: top to bottom, then left to right (the menu
  bar's Tools before the toolbar's). The reading pane's text is painted glyph by glyph, not as
  lines: wait for a Tab by its close button (`"Close KJV"`).
- **`OBS_SHOT=out.ppm`** saves the main window at `OBS_SHOT_FRAME` (default 60) as a binary PPM
  (`P6 W H 255`, written beside it and renamed) and closes the window; it closes 240 frames
  later without one. Floating windows are not photographed (egui's are not either).
- A scripted run skips the First-run tour unless `OBS_TOUR=1`, and `OBS_RELAUNCH_<NAME>` is
  handed to the restarted app as egui's (`notices::relaunch_env`).
- **The frame record** (#469): egui's steps turn its AccessKit tree on (`enable_accesskit`) and
  read each node's name, value and bounds. GPUI builds its tree only while an assistive
  technology is connected, and its debug dump has no bounds, so the vendored `gpui-pre` has a
  small patch (`vendor/README.md`): `Window::set_frame_record(true)` makes each frame the window
  draws record every element with an id that has an accessible role, name or value (the
  AccessKit node GPUI would build for it, written by the element's own `write_a11y_info`) with
  its bounds and whether it showed (inside the window and its clip, not transparent), and every
  line of text painted through GPUI's `ShapedLine` and `WrappedLine` with its bounds.
  `Window::frame_record` reads the last drawn frame's. The automation turns it on for the main
  window while it has steps to run and off after; a run without `OBS_STEPS` never turns it on,
  and while it is off painting only checks that it is off. It records what was painted, so a
  masked field shows its mask (`•••`), never its text, and a field's value is found as the text
  it shows (GPUI writes a field's value into its node only while an assistive technology is
  connected). It finds more than #400's test-support snapshots did, which held only the
  elements marked `.test_support()` and the text marked `.test_text(…)` or drawn by
  `gpui-base`'s text: every named element and every line GPUI paints, as egui's tree has every
  widget.
- **Screenshots** (`OBS_SHOT` and a step's `shot`): the main window read back from the
  platform, in device pixels, its title bar left out. On Linux from the X server (`x11rb`
  `GetImage`): X11 and Xvfb, not a Wayland window (run it under Xvfb or XWayland). On macOS
  from the window server (`CGWindowListCreateImage` of the app's own window, which needs no
  Screen Recording permission; it photographs what the window shows, so a window on a locked
  screen, which GPUI does not draw, is not photographed either). On Windows the window's first
  frame from Windows' Graphics Capture (`windows-capture`, which GPUI's screen capture uses).
  GPUI's own `render_to_image` exists only with its test support. They need the **`automation`
  feature** of `obs-ui-gpui`, which `openbible`'s `gpui` feature turns on: it adds these
  platform crates and nothing of GPUI's or `gpui-base`'s test support (#469; until then it
  turned on `gpui-base/test-support` and `gpui-pre-platform/test-support`, #400's D1). On Linux
  and macOS they are in the build through GPUI already; on Windows `windows-capture` brings
  `windows` 0.61 and its eight helper crates beside GPUI's `windows` 0.62 (all in `Cargo.lock`
  already, through GPUI's screen capture; the workspace forbids `unsafe`, and `windows-capture`
  is the safe way to Graphics Capture). `OBS_SCRIPT`, `OBS_INPUT` and the steps work
  without it; without it a screenshot says it cannot. CI's `gpui-smoke` job checks that no
  `test-support` feature is in the GPUI build's graph (`cargo tree -e features`).
- **Tests:** `src/automation.rs` (the egui `automation_injects_input_before_its_scheduled_ui_frame`,
  the egui-to-GPUI event translation, the script and step parsing) and `tests/gpui/automation.rs`
  (the egui `automation_steps_wait_for_what_they_need_then_click_a_button_by_its_label`, on a
  GPUI window: the same frames, shots and click;
  `automation_steps_find_painted_text_and_named_buttons_without_test_support`: plain text, a
  plain named button and a masked field none of the test support observes, found in the frame
  record, the field by its name and mask and never its text; and frame 1's input reaching the main window
  before frame 1 is drawn).

### Every surface, photographed (`cargo xtask gpui-smoke`)

`cargo xtask gpui-smoke` builds the GPUI app (`--no-default-features --features gpui`) and
opens every surface in it, one launch each, on a library of the test fixtures (the GPUI tests'
Starter subset, a Dictionary, a topical index, the Atlas's and the Timeline's datasets, the WEB
and the TAHOT): every Tab kind (Home, the Library, a Bible, a Commentary, a Lexicon, a
Dictionary, About, an Import report, Get Resources and Get Bibles, the Starter library,
Credits, Keyboard shortcuts, Settings, Back up & restore, the User guide), the five Guides, the
ten Tools, the windows and dialogs (Help → About, Copy verses, the Theme editor, Fonts,
Highlight styles, Visual filters, Customize toolbar, Report a problem, Save diagnostics as zip,
the Layout name, the First-run tour, an Update check that fails), the Find bar, a floating
window, the right-click menu, the + and ⋯ menus, the Command box, the Tab switcher (Ctrl+Tab
held), the Theme editor's colour picker, the Page tone hint (the Theme turned dark over Paper),
the toolbar's four Launchers' panes (each waited for by its own field or note) and the menu
bar's seven menus: 63 launches (`--list`). Drags across the Workspace are not photographed
(egui's automation photographs none either: its steps only click). Each must show its text (an
`OBS_STEPS` `when`), draw a frame that has colours and differs from the app with nothing opened
in more than 0.2 % of its pixels, and close by itself, successfully, with no Crash report.
A `when` is text the app shows only once its surface has opened: the screenshot's step counts
its second from the first frame, and a slow runner reaches it before the command's frame (30).
The default Workspace opens with the Library and Word Info Tabs, so those two surfaces wait
for their pages' text (`New Collection`, `Follows hover`), not their Tabs' names; Word Info is
shown at frame 1 so the Library's page shows again only once `library.open` has run.
Screenshots are PNGs in `target/gpui-smoke/shots/` (a surface that never showed its text keeps
the frame the app closed on as `<surface>-failed.png`); `--only a,b` runs some, `--bin` takes
a built app. It needs a display: CI's `gpui-smoke` job runs it on Linux under `xvfb-run` and
uploads the screenshots (`gpui-smoke-shots`); it takes about 7.5 minutes there (mini-ryzen,
debug build, Xvfb with lavapipe). The run touches no network: the Get Resources catalog cache
(`OBS_SWORD_CATALOG`) is seeded before the launches with a catalog read just then from the
engine's mock `file://` SWORD repositories (`obs_engine::testing::MockRepos`), fresh and of the
current `CATALOG_VERSION`, so Get Resources and Get Bibles show it and never refresh it; the
Starter library's release source (`OBS_STARTER_URL`) is a `file://` folder that does not exist;
the Update checks (`OBS_UPDATE_URL`) ask a loopback port nothing listens on. The floating
window is checked by what the main window shows: the Library Tab is floated from its ⋯ menu,
then the main window must show Word Info in its place and no longer show the Library
(`skip_if`).

What it shows today: the Starter library says its list could not be loaded (no release
source in the run). macOS and Windows run `--smoke` only in CI; their screenshots (the window
server, Graphics Capture) are checked there by `update-e2e --gpui`, not by this run.

### The update end to end on GPUI

`cargo xtask update-e2e --gpui` (#276) builds vN and vN+1 of the GPUI app and runs the same
test as for egui: the same `OBS_STEPS` (the notice, Update now, the progress, Restart now)
and the relaunched vN+1's Help → About, found by the same texts. CI's `update-e2e` job runs it
for both UIs on Linux (Xvfb), macOS and Windows until the cutover. `--real-release X.Y.Z
--gpui` updates a GPUI build from a published (egui) release.

`cargo xtask update-e2e --egui-to-gpui` runs the update every user takes at the cutover: vN
is the egui app, vN+1 the GPUI app, and the GPUI app must start from the same folder with the
User database and the Library the egui app left. CI does not run it; it is run on each system
before the cutover tag (#401; Linux under `xvfb-run`). After the tag, and before the release
is announced, `cargo xtask update-e2e --real-release <cutover version>` (an egui build, the
default) updates from egui to the published GPUI release itself.

### Crash reports and logs (#219, #249)

Both builds start the logger and the panic hook in `apps/openbible`'s `main` before the UI
(`start_diagnostics`); GPUI installs no panic hook of its own, so a panic anywhere in the GPUI
app writes the Crash report. GPUI's log records go to the same Log folder under the egui
path's privacy rule (ADR 0016): the warnings and errors of `gpui` and of its renderers
(`gpui_wgpu`, and `gpui_windows`' DirectX and platform modules) are written as they are,
vetted like egui's graphics crates (`VETTED_WARNING_TARGETS` in
`crates/engine/src/diagnostics.rs`, for gpui-pre 0.3.12); their info and debug records, and
every record of GPUI's other platform modules (which can quote a typed key, a dropped file's
path or a web address), are written as the source file and line only.

When the window cannot open (no Vulkan driver on Linux, a DirectX 11 failure on Windows),
`run` ends with `Outcome::WindowNotOpened`, and `apps/openbible` logs the reason, writes a
Crash report with it (`diagnostics::report_window_failure`) and prints what the user can do
(`diagnostics::window_failure_message`). **Difference:** the egui app only prints eframe's
error (`openbible: <error>`) and writes neither. GPUI draws with Vulkan (Linux) or DirectX 11
(Windows) where the egui app draws with OpenGL, so a computer the egui app ran on may not open
the GPUI window, and the report says why.
`apps/openbible/tests/crash_report.rs` passes on the GPUI build too (CI's `gpui-smoke` job runs
it); the offer at the next launch, Report a problem and Save diagnostics as zip are GPUI's
`report_problem.rs` (#397, `tests/gpui/report_problem.rs`).

### Binary size

`cargo build --release -p openbible` (the release workflow's profile: no LTO, not stripped),
sizes in MB (10⁶ bytes):

| Build | macOS arm64 | stripped | gzip -9 | Linux x86_64 | stripped | gzip -9 |
|---|---:|---:|---:|---:|---:|---:|
| egui (default) | 47.58 | 40.19 | 19.18 | 65.14 | 52.31 | 23.50 |
| GPUI (`--no-default-features --features gpui`) | 58.04 | 47.82 | 22.59 | 95.68 | 74.59 | 33.16 |
| GPUI without `automation` | 57.15 | 47.14 | 22.28 | 94.66 | 73.88 | 32.81 |

Measured on 2026-12-03 at this branch (Mac mini, mini-ryzen). The GPUI build is about a fifth
larger on macOS (+22 %) and half again on Linux (+47 %, +41 % gzipped): GPUI, its platform
crates and, on Linux, wgpu with its shader compiler, against eframe, egui and glow. A Release
archive is gzipped with the Starter library, which is most of its size. Until #469 the
`automation` feature carried GPUI's and `gpui-base`'s test support: 20 crates in the GPUI
build's graph (`proptest`, `postage`, `futures-concurrency`, `rand`, …) and about 1 MB, the
difference between the two GPUI rows. Since #469 it carries only the screenshots' platform
crates, so the shipped GPUI build is about the size of the 'GPUI without `automation`' row: on macOS arm64 at the
commit before #469, 59.50 MB (48.88 stripped, 23.15 gzipped) with the test support and
58.75 MB (48.30, 22.86) with #469.

### Releases

The **Release** workflow builds the GPUI app when it is run by hand with `ui: gpui`: a release
candidate, never published (a tag push builds egui until the cutover), that reports its own
version (`0.2.0-gpui.17`: About, `--version`, Crash reports) and is never offered an egui
release by its Update check; `macos_sign: true` signs and notarizes the macOS executable.
[Releasing](releasing.md#a-gpui-release-candidate-400)
has the workflow and the owner's release-candidate checklist.

## Dependency

`gpui-kit = { version = "=0.10.0", default-features = false }` in the workspace: GPUI (the
`gpui-pre` snapshot of Zed `main` the kit pins) and `gpui-base`, without the styled component
layer (docs/research/gpui-stack.md, #373). It is pinned exactly, because every weekly release
may break the API; bump it on purpose, in its own pull request, as a UI change (ADR 0020).

`gpui-pre` turns on `serde_json`'s `preserve_order`, so in this build a `serde_json::Value`
keeps its keys in insertion order. JSON the app stores or exports goes through
`obs_model::canonical_json` so it is the same bytes as the egui build's: see
[canonical-json.md](canonical-json.md) (#424).

## Gates

- **Layers:** GPUI and GPUI Kit crates (every crate named `gpui`, `gpui-…` or `gpui_…`) are UI
  crates: `cargo xtask layers` fails if one appears below layer 6.
- **Networking:** unchanged. GPUI's HTTP client is a trait with no transport, so no crate on
  the networking list is in the tree. The GPUI app must never install an HTTP client.
- **wasm32:** `cargo xtask wasm` checks every library crate except `obs-ui-gpui` (rule 7).
- **Licences:** `about.toml` accepts MPL-2.0 for unmodified dependencies (rule 8). Both builds
  embed one listing (Help → Credits), made over the app built with both UIs (`--features
  gpui`, with the GPUI build's `automation` feature, #400): Cargo features only add, so it
  holds every crate of the egui build and every crate of the GPUI build. Each build's Credits
  name every crate it is built with, and the other UI's crates too; an unaccepted licence in
  either build fails `cargo xtask licenses --check`. At the cutover (#401) the listing is
  regenerated (`cargo xtask licenses`) for the new default; once egui is removed it is the
  GPUI build's alone.
- **Clippy:** `cargo xtask clippy` lints the workspace, then `openbible` with `--features gpui`,
  with `--features gpui,bench-windowed` (the windowed bench, #384) and with
  `--no-default-features --features gpui`.

## Tests

`cargo test -p obs-ui-gpui` runs the GPUI UI's headless tests (#379; ADR 0019 as amended by
#374). They need no display: run them with `DISPLAY` and `WAYLAND_DISPLAY` unset.

- **Three test binaries:** on Linux every integration test binary links all of GPUI with debug
  info (about 1.35 GB each), and one per file filled CI's disk. So:
  - **`gpui`** (`tests/gpui/main.rs`): every TestPlatform test, one module per file in
    `tests/gpui/`. A new test file goes there with a `mod` line in `main.rs`, not in `tests/`.
    One file's tests: `cargo test -p obs-ui-gpui --test gpui guides::` (or
    `cargo nextest run -p obs-ui-gpui -E 'binary(gpui) & test(/^guides::/)'`); test names are
    `<file>::<test>`.
  - **`rendering`** (`tests/rendering.rs`) and **`previews`** (`tests/previews.rs`): their own
    binaries, below.
  - **One process:** `cargo test` runs the `gpui` tests as threads of one process, nextest
    each in its own. What a test counts is per thread (`obs_ui_gpui::job_polls`, the fixed
    clock) and scratch folders are named by process and thread, so both give the same results.
    A new global counter must be per thread too.

- **The driver** (`crates/ui-gpui/tests/support`):
  - **A Session over the egui tests' fixtures:** the accessibility audit's Starter subset and
    the BSB's Genesis 1, in a scratch Library with a User database, with jobs run inline and
    the clock fixed at the gallery's time (`obs_store::clock`).
  - **Commands:** `Shell::run(command, params)` runs engine commands, as the egui tests do.
  - **The `Driver` trait on `Window`:** draws frames, finds elements by accessible label or
    role, and sends pointer and keyboard input.
  - **What it reads:** the elements come from the accessibility snapshots `gpui-base` records
    under its `test-support` feature: the role, label, value, focus and bounds GPUI writes
    into each AccessKit node.
  - **Not GPUI Kit's test API:** its `test-support` feature names the kit's optional styled
    and GPUI Fast layers. GPUI Fast is in `Cargo.lock` already, as an optional dependency of
    `gpui-base`, but in no build. The feature would add the styled layer's and GPUI Fast's
    platform crates and an HTTP client, and fail `cargo xtask layers`. So the crate's dev-dependencies name GPUI (`gpui-pre`,
    `gpui-pre-platform`) and `gpui-base` directly, at the versions `gpui-kit` pins. Bump them
    together with `gpui-kit`.
  - **Not checkable yet:** the shape of the AccessKit tree. GPUI's test windows never turn
    accessibility on, so only single nodes can be checked (#374).
- **Interaction tests** (`tests/gpui/interaction.rs`): `#[gpui_kit::test]` on GPUI's
  TestPlatform, on Linux, macOS and Windows alike: the menu bar's Home button found by its
  accessible label and clicked, and reached and pressed from the keyboard (they reached a Quit
  button until #480 took it out, as egui's menu bar has none).
- **The accessibility audit** (`tests/gpui/a11y_audit.rs`, #398): the egui
  `a11y_audit_tests.rs` by the same names (every Tab kind's and overlay's controls named, each
  surface by keyboard alone with its focus ring, the chrome's colours, and every text painted
  in each Look × Page tone at WCAG AA, AAA in High contrast). The contrast test draws in a
  headless context through `tests/support/paint.rs`, a renderer that records each frame's
  glyphs and fills (`support::paint::context`). `accessibility.md` has what it covers and how
  to run it. The Guides' Page tone test (`tests/gpui/page_tone.rs`, #453) reads its frames the
  same way.
- **Component tests** (`tests/gpui/components.rs`, #378): the shared components and the
  catalogue, on the same driver and TestPlatform. The IME is driven through the field's own
  `ElementInputHandler`.
- **Rendering** (`tests/rendering.rs`): its own harness on the main thread, drawn by GPUI's
  headless renderer.
  - **Linux:** wgpu; on a computer with no GPU, Mesa's software Vulkan driver, lavapipe
    (`mesa-vulkan-drivers`). Frames are compared with the PNG goldens in
    `crates/ui-gpui/goldens/linux/`. A pixel matches when no channel is more than 2 levels
    off, and a frame matches when at most 0.01 % of its pixels are off.
  - **macOS:** Metal. There are no goldens, because Core Text draws text differently from
    Linux. Each surface is drawn three times, and the captures must be identical and not
    blank.
  - **Windows:** skipped. GPUI has no headless renderer there.
  - **Without a headless renderer** (Linux without Mesa's Vulkan drivers), the test says why
    and passes. `OBS_GPUI_REQUIRE_RENDERER=1` makes that a failure, as CI should.
  - **Blessing:** `UPDATE_GOLDEN=1 cargo test -p obs-ui-gpui --test rendering` writes goldens
    that are missing or off. Review the diff. Without it, a missing golden fails.
  - **Review copies:** frames, including `*-actual.png` for a mismatch or a missing golden,
    are written to `ui-gpui-frames/` in `CARGO_TARGET_DIR`, or in the workspace's `target/`.
  - **Test runners:** the harness lists two tests, `rendering` and `gallery` (#399), so
    `cargo nextest run` (and `cargo xtask ci`) runs them, and it honours a test-name filter,
    `--exact` and `--skip` as `cargo test` does.
  - **The seeded change:** a test-only override (`Shell::override_chrome`, under the crate's
    `test-support` feature) changes the surface colour by 4 levels. The comparison must then
    fail, which checks that the gallery catches a token change.
- **Surfaces with goldens so far:**
  - the window with an empty Workspace, in Light and Dark;
  - a two-Panel Workspace in Light: KJV and BSB (#385), and KJV beside the Hebrew fixture
    (`workspace-kjv-hebrew`, #380), each Bible at Gen 1:1 in its Resource Tab;
  - two Bibles in Link set A after a wheel scroll (`workspace-linked-scrolled`, #386): TB
    scrolled from Gen 31:53 to 31:55 and the Hebrew-numbered HNUM followed it to its 32:1;
    drawn three times, which must be identical;
  - a Resource Tab's reading pane (#380) in Light: `reading-kjv-gen-1` (the Starter KJV), `reading-hebrew-gen-1`
    (Gen 1:1-5 with points and cantillation, one right-to-left paragraph) and
    `reading-greek-john-1` (John 1:1-5). Each is drawn three times from a fresh context and must
    be identical. The egui app's counterparts are the gallery's reading surfaces in
    `docs/previews/gallery/`.
  - Highlights, the selection toolbar, Visual filters and interlinear lines (#382), beside the
    egui gallery's frames of the same names: `selection-toolbar-light-2x`,
    `a-highlight-over-several-lines-light-2x`,
    `a-note-marker-before-the-next-verse-number-light-2x`, `filters-menu-light-2x`,
    `interlinear-lines-menu-light-2x` and `tab-resource-interlinear-light-2x` (the gallery's
    Resource Tab, TAGNT at Luke 1:30 with its lines); and `workspace-margin-marks-light-2x`
    (a part-verse Highlight in the KJV, a margin mark in the BSB) and
    `reading-visual-filters-light-2x` (Divine names boxed in TAGNT).

  - a floating window (#388): `floating-window-light-2x` (HNUM floated into a 700 × 500
    window, following TB in Link set A to its own Gen 32:1) and
    `floating-window-main-light-2x` (the main window, TB at Gen 31:55), beside the egui
    previews' `floating-window-kittest` (the egui gallery has no floating-window frame);
  - the chrome (#387) in Light: `menu-bar-light-2x` (the top strip of the empty window),
    `menu-view-open-light-2x` (the View menu open), `toolbar-bottom-light-2x`,
    `toolbar-left-light-2x`, `toolbar-left-expanded-light-2x` (#291), `toolbar-right-light-2x`
    and `home-light-2x`. The toolbar at the Top is in every other frame. Motion is reduced, and
    each is drawn three times from a fresh context and must be identical.
  - the Search Tool (#394), each beside the egui gallery frame of the same name where there is
    one: `search-in-a-side-panel`, `search-analysis-in-a-centre-panel`,
    `search-analysis-in-a-side-panel`, `search-empty`, `search-nothing-matches`,
    `search-unknown-book-in-the-scope`, `search-morphology-chooser`, `search-chart-chooser`,
    `saved-search-menu`, `search-add-a-bible`, and `search-grid` and `search-library` (no
    gallery frame: the egui previews `search-grid-g26` and `library-search-in-a-side-panel`
    are the nearest). The Search indexes are built once per run into a scratch cache.
  - Favorites, History, Reading plans, the User guide and Back up & restore (#397), each beside
    the egui gallery frame of the same name, KJV at Genesis 1:1 in the left Panel as the egui
    gallery's launch has it: `tab-favorites`, `favorites-empty`,
    `favorite-menu-move-to-folder`, `tab-menu-add-to-favorites-folder`, `tab-history`,
    `history-empty`, `tab-reading-plans`, `reading-plan-bible-chooser`, `tab-user-guide` (its
    screenshot decoded before the capture) and `tab-back-up-restore` (with no kept Backup:
    one taken at this run's launch is dated today); and in the Dark and High contrast Looks
    (#396), `tab-favorites-dark`, `tab-reading-plans-dark`, `tab-user-guide-dark` and
    `tab-user-guide-high-contrast` (no High contrast frames in the egui gallery). Report a
    problem has none, as in the egui gallery: it shows the operating system and the log. The
    header's star (#155) moved every golden that shows a Tab header with a location (the star
    sits between Aa and ⋯); their Linux goldens are blessed on Linux.

  - the in-text extras and a Resource Tab's states (#383) in Light, beside the egui gallery's
    frames of the same names: `footnote-popover-light-2x` (the BSB's Footnote shown on hover),
    `the-jump-flash-over-several-lines-light-2x` (the BSB jumped to Gen 1:2),
    `contents-empty-light-2x` (TIPNR's Contents pane), `contents-loading-light-2x` (the KJV's,
    its build held), `resource-nothing-to-read-light-2x` (TIPNR) and `resource-error-light-2x`
    (MHC with its file gone). The executor's clock stands still between frames, so the flash is
    at full strength; the other frames move it past the flash first. Their Linux goldens are
    blessed on Linux.

  - Word Info and the Word Study Guide (#390) in Light, beside the egui gallery's
    `tab-word-info`, `front-page-word-info`, `tab-word-study` and the Word Study's pane states:
    `tab-word-info-light-2x`, `front-page-word-info-light-2x` (1000×625, the pointer resting on
    "created"), `tab-word-study-light-2x` (G26 beside the default layout), `word-study-empty-light-2x`,
    `word-study-loading-light-2x`, `word-study-error-light-2x`,
    `word-study-chooser-loading-light-2x` and `word-study-chooser-error-light-2x`. Their ★ Bible
    is a KJV Genesis 1 with Strong's numbers (the Starter subset's KJV has none), as the egui
    gallery's is; each is drawn three times from a fresh context and must be identical.

  - the Factbook, the Atlas and the Timeline (#392), beside the egui gallery's frames of the
    same names, with the Dark and High contrast Looks of each Tab: the list is in that
    section's Scenes bullet.
  - the + menu and the Layout-name prompt (#432): `add-tab-menu-light-2x` and
    `save-layout-as-light-2x`, beside the egui gallery's frames of the same names.

  The headless context draws with the app's asset source (`icons::Assets`, #432), so every
  frame shows its icons as the app does.
- **Workspace tests** (`tests/gpui/workspace.rs`, #385): on the TestPlatform, ported from the egui
  tests' behaviour.
- **Floating-window tests** (`tests/gpui/floating_windows.rs`, #388): the egui
  `floating_windows_tests` by the same names, and the floating-window tests of the egui
  `keyboard_navigation_tests` and `tab_focus_tests` (`a11y_audit_tests`'
  `keyboard_only_floating_window` is in `tests/gpui/a11y_audit.rs`, #398). The TestPlatform opens
  a second window as it opens the main one (a `TestWindow`), so each test draws a frame of
  every window in turn. Its windows are all at scale 2 and cannot be moved, so the mixed-scale
  test checks the place a window is opened at and read back at 2×.
- **Resource Tab tests** (`tests/gpui/resource_tabs.rs`): the header box, Back, Forward and
  `tab.go` move the Tab's one pane; scrolling moves the Tab's location; a closed Tab's pane
  goes; and the egui `pane_states_tests` behaviours of a Resource Tab (nothing to read, and an
  unreadable Resource with Retry and Details). A Lexicon Tab (the egui tests' study Lexicon,
  `support::study_lexicon`) starts at its first entry, its Key box, Back and Forward move its
  pane, a restored Workspace reopens it at its Key, and scrolling moves its Key. A pane not
  shown lays nothing out between frames.
- **Link-set tests** (`tests/gpui/link_sets.rs`, #386), ported from the egui `shell_tests`: a
  scroll to Gen 31:55 moves a linked Hebrew-numbered Bible to 32:1 within 3 frames, a jump
  moves every member (Back too, with no history added to followers), the link chip and the
  tab's right click change the Link set, a relaunch restores Link sets that still follow, and
  a scrolled Lexicon moves the other Lexicon of its Link set.
- **Parallel resources tests** (`tests/gpui/parallel_resources.rs`), ported from the egui
  `parallel_resources_tests`: ▶ from the BSB at Ps 3:1 lands on TAHOT at its Ps 3:2 and Back
  returns, Ctrl+] and Ctrl+[ cycle in Preferred order, the dropdown, the disabled control for
  a type with one Resource, the reference box beside the controls in a narrow Panel, and Back
  across a switch returning to where a long Commentary section was scrolled (#436).
- **Text-jump tests** (`tests/gpui/text_jumps.rs`, #436), each naming the egui or engine test it
  ports: a Library hit opening scrolled to its paragraph (the reading side: the hit's
  `navigate_text`, without the Search Tool of #394), a Text-range anchor followed brought into
  view, Back and Forward returning to the unit each history entry showed (without the
  Contents pane's highlighted line), a closed Tab reopening scrolled where it closed whatever
  happens after (a restart and a Layout too), and a reopened Tab not yet drawn following its
  Link set. Also: a jump into a hidden pane's text waiting until it is shown, and the jump
  flash on a Library hit's paragraph and a revealed anchor's Verse (#383). Their `settle` waits
  only for the panes shown (each Panel's active Tab): a pane behind another draws nothing, so
  layouts it asked for before it was hidden stay pending until it shows. The `settle` helpers
  of `link_sets.rs`, `contents_pane.rs`, `drag_drop.rs` (`settle_all`) and
  `floating_windows.rs` wait the same way (a floating window's Tab is its Panel's active one
  too), as #509 made `text_jumps.rs`'s.
- **Keyboard navigation tests** (`tests/gpui/keyboard_navigation.rs`), ported from the egui
  `keyboard_navigation_tests`: the Tab switcher, the macOS Control key, Ctrl+1…9, Ctrl+Page
  keys and Alt+arrows, F6 and Shift+F6 round the menu bar, the Toolbar (or its » button when
  every Launcher overflows) and the Panels (#504); and Panel motion, from the egui
  `panel_motion` and `motion_tests`. Ctrl is pressed as `secondary-` (Cmd on macOS), so they
  run on every host. Also: a focused text field keeping its keys (#292), and Panel motion in
  the frame of the change, with only the frames it asks for.
- **Reading pane tests** (`tests/gpui/reading.rs`, #380), on the TestPlatform. Each names the egui
  test it ports: Scroll speed for wheel lines and trackpad points, Ctrl+wheel, the arrow and page
  keys, motion against Reduce motion, the Text size and Resource text size keeping the Current
  location, and Hebrew right to left and never hyphenated. Also: Greek breaks between words, a
  jump into a long paragraph is drawn in its first frame, the paragraph nodes, Tab reaching
  the pane (a Document named by its Resource's title), and a thumb drag let go outside the
  pane ending.
  - GPUI's test windows never turn accessibility on, so each block records the node it writes
    (`reading::observed`, under `test-support`), and the tests read that.
- **Selection, Find and context-menu tests** (`tests/gpui/selection.rs`, `tests/gpui/find.rs`,
  `tests/gpui/context_menu.rs`, #381), on the TestPlatform through the pane's own pointer and
  keyboard input (`tests/support/pane.rs`). Each names the egui test it ports: the egui
  `find_tests.rs`, `context_menu_tests.rs`, the pane's part of `copy_export_tests.rs`, and the
  selection and Word Info hover tests (`tests.rs`, `word_info_tests.rs`), in English, Greek and
  Hebrew. The pane records what it painted with its text (the selection, the matches, the
  underline: `reading::observed::overlays`). Word Info's dwell is driven by the TestPlatform's
  clock (`advance_clock`).
- **Chrome tests** (`tests/gpui/chrome.rs`, #387): the menu bar, the toolbar, the Command box,
  Home and toasts on the TestPlatform. Each names the egui test it ports (`menu_audit_tests`,
  `toolbar_tests`, `toolbar_position_tests`, `command_box_tests`, `home_tests`), or the egui
  Shell code it follows (a Launcher's key toggling its pane, Customize toolbar… closing it).
- **Footnote tests** (`tests/gpui/footnotes.rs`, #383): the egui `footnotes_tests.rs`, and the
  state machine's tests in the egui `shell/footnotes.rs`, by the same names, on the
  TestPlatform; Word Info's dwell passes on its clock (`advance_clock`).
- **Contents pane tests** (`tests/gpui/contents_pane.rs`, #383): the egui `contents_pane_tests.rs`
  by the same names.
- **Pane state tests** (`tests/gpui/pane_states.rs`, #383): the egui `pane_states_tests.rs`'s
  Resource Tab and Contents states.
- **The jump flash** (#383): `tests/gpui/link_sets.rs` (`a_jump_moves_every_member_and_flashes_the_target`,
  `with_motion_a_link_set_jump_eases_into_place_and_flashes_the_target_verse`,
  `reduce_motion_makes_every_change_instant`) and `tests/gpui/resource_tabs.rs`
  (`commentary_tab_follows_bible_to_nearest_earlier_section_and_flashes_without_feedback`).
- **In a floating window** (#383 on #388): `tests/gpui/floating_windows.rs`
  (`a_floating_tabs_footnotes_and_contents_work_in_its_window`): a marker clicked in a floating
  window pins its popover, drawn there and not in the main window, Esc there closes it, and
  the Tab's Contents pane shows and highlights its chapter there;
  `a_floated_tabs_contents_filter_takes_the_keyboard_in_its_window`: a Contents filter box
  opened in the main window takes the keyboard in the window its Tab floats to, and Enter
  there and, docked back, in the main window opens the first match;
  `esc_in_the_main_window_leaves_a_floating_windows_footnote_popover_open`: Esc in the main
  window closes its Tab's Find bar and leaves a popover pinned in a floating window open.
- **Update notice tests** (`tests/gpui/update_notice.rs`, #276): the egui `update_notice_tests`,
  one for one and by the same names, against the engine's mock release source with jobs on a
  worker thread. The launch check's delay passes on the executor's simulated clock.
- **Search tests** (`tests/gpui/search.rs`, #394), on the TestPlatform with jobs run inline and
  pumped by the test (`settle`, which watches the Search lists' layouts but not the Shell's
  snippets: Word Info's Search this word is clicked once the window stops asking for frames,
  `scheduled_frames`, as the card's word and Lemma lay out on the workers and move the
  buttons down). Each names the egui test it ports from `search_tests.rs` and
  `saved_searches_tests.rs`, plus the egui `a11y_audit_tests::keyboard_only_search_views`
  (extended: the query box, ↓ and Enter on the results, a drop-down opened with Enter and left
  with Esc), a hit moving the Search Tab's Link set, and a Saved search's right-click menu.
  Also the egui `a11y_audit_tests` unnamed-node audit over the Search Tab
  (`every_search_control_and_item_has_a_name`: no visible button, list item, cell, switch or
  field without a name, in each results view and mode).
  The Search half of the egui `context_menu_tests.rs` (`search_results_copy_the_hit_with_its_reference`,
  `a_right_click_with_nothing_to_act_on_never_shows_the_last_menu`,
  `native_references_cover_bridges_and_several_verses`) is in `tests/gpui/context_menu.rs`.
  What the results list painted is read from `search_results::ResultsList` (`last`,
  `row_rects`) and `reading::observed::tints` (the search-hit bands); the Grid's cells and the
  Chart's bars from `search_views::observed`. GPUI's own:
  `the_grid_and_chart_of_every_book_build_every_row_in_view_or_out` (#499's review: every row
  built, as egui's).
- **Word Info and Word Study tests** (`tests/gpui/word_info_tab.rs`, `tests/gpui/word_study.rs`, #390): the
  egui `word_info_tests.rs` tests of the Tab, `word_study_tests.rs`, and the Word Study's tests of
  `missing_resource_tests.rs`, under the same names; the Guide arrangement of `guide_tests.rs` on
  two Word Studies; the keyboard on Word Info's buttons, on the chooser (Cancel, Esc) and on a long
  Word Study's page (Tab into view, Page Down, Home, End; #390 review). Jobs run
  inline: the tests pump them (`jobs().pump`), as the egui harness's frames do. Each Tab
  floated into a window of its own (#388) draws there; the floated Word Study gets its
  sections with one poll a tick while both windows draw, and from the deferred poll while only
  it draws. The Word Study case of the one poll a frame is in `tests/gpui/chrome.rs`, and the egui
  `word_info_search_this_word_searches_its_bible` in `tests/gpui/search.rs`.
- **Favorites, History, Reading plans, User guide, Back up & restore and Report a problem
  tests** (`tests/gpui/favorites.rs`, `tests/gpui/reading_plans.rs`, `tests/gpui/user_guide.rs`,
  `tests/gpui/backups.rs`, `tests/gpui/report_problem.rs`, #397), on the TestPlatform through
  `tests/support/tool_tabs.rs` (a library and a User database in a scratch folder, launched,
  quit and launched again as the app does, without the First-run tour or Home). Each names
  the egui test it ports, from `favorites_tests.rs`, `reading_plans_tests.rs`,
  `user_guide_tests.rs`, `backups_tests.rs` and `report_problem_tests.rs`, all of them; plus a
  keyboard-only test in each file and `tests/gpui/tool_tabs.rs`: the egui `a11y_audit_tests`
  unnamed-node audit over every one of these Tabs and windows, Favorites and Reading plans
  used in a floating window (#388), and a Reading plans field typed in the main window, the
  Tab floated and the field typed into again there. On master's surfaces: the egui
  `a11y_audit_tests` `keyboard_only_favorites`, `keyboard_only_reading_plans` and
  `keyboard_only_toolbar_pane_and_history` by the same names (the last with egui's steps
  since #478: `history` typed into Filter tools); `tests/gpui/user_guide.rs`
  `the_guide_search_typed_in_then_floated_keeps_its_text_and_searches_in_its_window` (the
  one Filter-box mechanism, #389/#396, in a floating window and docked back);
  `favorites.rs` `the_tab_menu_has_add_to_favorites_folder_in_egui_order`; and
  `interlinear.rs`'s header-order test now ends with the star and ⋯. The file dialogs and the file
  managers are answered in their place (`Shell::set_data_dialog`, `set_zip_dialog`,
  `set_folder_opener`, `set_file_revealer`); a file manager's exit is seen on the executor's
  clock (`advance_clock`). Adapted: `the_last_session_is_saved_within_a_second_of_a_change_so_a_crash_keeps_it`
  checks that the Last session written as the Workspace changes (`set_save_session`) survives
  a run that stops without quitting; the GPUI Shell writes it on each change rather than within
  a second. `the_history_tool_shows_the_last_sessions_locations_in_order` checks that History
  is empty after Clear History… and a restart with BSB's Tab restored at John 3:16: the
  harness scans the library before restoring the Last session, as the app does, where egui's
  `launch_full` restores first and drops the BSB Tab. A restored Tab adds no Visit. The egui tests' `UPDATE_PREVIEWS` screenshots are replaced by the rendering scenes.
- **Fonts:** the Shell draws its chrome in the default Interface font (egui's Ubuntu Light,
  asked for by its Light weight, so an installed Ubuntu Regular is not drawn instead) and its
  wordmark in Gentium Plus. Both are bundled, so frames are the same on every computer.

**1× and 2×.** gpui-pre 0.3.12's headless windows are fixed at 2×. The workspace carries
gpui-pre 0.3.12 with one added method, `HeadlessAppContext::simulate_window_scale_factor_change`
(`vendor/gpui-pre-0.3.12`, put in place by `[patch.crates-io]` in the root `Cargo.toml`; ADR 0019
as amended by #374, rule 4; `vendor/README.md`), so the Screenshot gallery drawn by GPUI (#399)
draws each surface at 1× as well. The rendering test's own goldens stay 2×.

**The Screenshot gallery drawn by GPUI (#399):** the harness's second test, `gallery`
(`tests/rendering/gallery.rs`): every surface of the egui gallery, drawn by these scenes (or by
the gallery's own steps from the egui gallery's launch) in Light, Dark and Sepia at 1× and 2×,
against `crates/ui-gpui/goldens/gallery/` on Linux. `cargo xtask gallery --gpui [--bless]` runs
it; `cargo xtask gallery --side-by-side` writes the owner's egui | GPUI review page.
docs/dev/screenshot-gallery.md has the details.

## Floating windows (#388)

`floating.rs`: the egui app's `shell/floating.rs` (#152, ADR 0008 as amended by ADR 0025). A
Floating window is a GPUI window of the one app, drawing Tabs of the one Workspace and Session,
so Link sets, focus, commands, History and saving work across windows with no extra plumbing.

- **Floating a Tab:** a tab's right-click menu and the Tab's ⋯ menu offer **Float in new
  window** (unless it is alone in a floating window) and, in a floating window, **Move to main
  window** (`tab.float`, `tab.dock`), after the Link set choices as in egui. A Tab dragged out
  of its window (released outside it, or the pointer leaving the window while it is dragged)
  floats where the pointer left, the pointer on the new window's title bar; the only Tab of a
  floating window is not torn out again. A Tab floated from a menu opens cascaded from the main
  window's corner at its Panel's size.
- **A floating window** has its own dock: drag Tabs within it to split and stack Panels, and
  its + opens new Tabs there. Tabs opened from one of its Tabs follow the placement rules, so
  they may land in it. Its title is its Panels' active Tabs, then the app's name. Closing it
  moves its Panels, as they were, to the right of the main window; nothing is closed. A window
  left with no Tabs closes. The main window closing quits the app.
- **The docks:** each window is a `FloatingDock` (its `DockArea`, its `DockMap` and its
  place); `Workspace::floating` is written from them after every change
  (`Shell::record_layout`, with every window's Panels in `sync_panels`), so Layouts and the
  Last session save each window's arrangement and place, and `Effect::Rebuild` opens them
  again. A dock's `DockArea` and `TabView`s belong to their window: the Shell queues the
  changes (`DockOp`: insert, remove, show, keyboard to a Tab or to one of its controls) and
  the window makes them in its own frame (`FloatingView`), or through its window handle
  outside its frames (`wake_floating_windows`); until it has, the engine is told nothing.
- **No window has to draw:** macOS draws no frames in a hidden window (covered, minimized, on
  another Space), so nothing waits for one. While floating windows are open, each Shell change
  is settled through the main window's handle outside its frames (`Shell::settle_soon`: the
  panes synced, the Effects applied), and each floating window's queued changes are made through
  its own handle. The engine's job events (searches and their snippet pages, #394; Guide and
  Word Study sections, #390) are applied once a tick: in each main window frame, and, while jobs
  run, from a floating window's frame through the main window's handle when no main frame has
  applied them for `JOBS_POLLED_EVERY` (150 ms, `Shell::poll_soon`), so a search run in a
  floating window finishes and draws while the main window is hidden. The main window is not
  slowed while it is inactive (`inactive_frame_interval: None`), so a Link set led from a
  floating window follows there at once. A floating window docking back keeps the main window's
  Tab views (what is half typed in a header box stays). A dock panel does not move from one
  window's `DockArea` to another's (`DockArea::move_panel` ignores a panel it does not own): a
  Tab floated or docked gets a new `TabView` in its new window and keeps its reading pane; a
  Search Tab gets a new `SearchTool` made with that window (its fields' focus listeners are the
  window's), its fields filled in from the engine's state (`Shell::sync_search_tools`). Word
  Info and a Word Study keep their page per Tab (`Shell::tab_pages`), drawn by whichever window
  shows the Tab; they make no text field of their own (the chooser's words are in the Tab's
  header box, its `TabView`'s). Likewise Get Resources' search and language fields, an About
  Tab's Tags field (`Shell::library_frame`) and the Library Tab's Filter box
  (`library::sync_filter_box`) are made with the window showing their Tab, what is typed kept
  (#389). The Library's dialogs (the Collection window, Remove…, Import…, Help → About) are the
  main window's, as egui's are: the Collection window asked for from a floating window's
  Library Tab opens through the main window's handle, its fields made with it. A floating
  window is in gpui-base's `Root`, as the main window.
- **Places** are kept in desktop units, as the egui app saves them, so a Layout or Last session
  of either app restores in the other: pixels on Windows and Linux, points on macOS
  (`DesktopUnits`); a window's inside is in egui points (GPUI pixels over the Interface size).
  A window is opened at its place over its display's scale; its place is read back each frame
  at its own scale. The connected displays are read from GPUI (`cx.displays()`, the main
  window's first, one screen per display) every 2 s while floating windows are open, and a
  window restored where too little of its title bar would be on any of them is moved onto the
  main window's display (`WindowPlacement::on_screen`). The display the main window is on
  (`Window::display`, which lists every display) is looked up each frame only while floating
  windows are open, and when the displays are read (before a Tab floats); with none open its
  frames look nothing up. `Shell::set_screens` tells them instead (tests). A window moved or
  resized is saved to the Last session with nothing else done, at most once a second (as
  egui saves it). Quitting saves it too: macOS's Quit (Cmd+Q, `app_menu.rs`) through
  `on_app_quit`, and closing the main window (the usual quit) through the Shell's release
  (`on_release`), which comes before the quit's shutdown, when `on_app_quit` could no longer
  reach the Shell.
- **Where GPUI measures places from** differs by platform (`WindowOrigins`, from the
  gpui-pre 0.3.12 platform crates): on macOS a display's bounds are at 0,0, a window's bounds
  are from the corner of its own display, and a window opens at a corner from the corner of
  the display it is given (`display_id`). So on macOS each display's place on the desktop is
  read with `CGDisplayBounds` (the `core-graphics` crate GPUI's macOS platform builds), a
  window's corner is its display's corner plus the corner GPUI reports, and a window opens on
  the display whose desktop rectangle holds its place, at its place less that display's
  corner. On Windows every place is from the desktop's corner (each at its display's scale)
  and on X11 too (one X screen spans every monitor); on Wayland a window cannot place itself.
  GPUI's TestPlatform measures from the desktop's corner, so the tests set
  `WindowOrigins::Global`; the per-display conversions are unit-tested against a table of
  displays (`per_monitor_window_places_are_turned_into_desktop_places_and_back`,
  `two_monitors_of_one_size_are_two_screens`,
  `an_egui_place_on_a_second_monitor_opens_there_and_reads_back_the_same`).
- **The keyboard is per window:** keys typed in a window act on that window's Tab (the one with
  the keyboard there, else the focused Tab if it is there, else the one last focused there).
  A window gaining the keyboard (a click, Alt-Tab, Cmd-Tab) makes its Tab the focused one.
  Ctrl+1…9 and F6 reach a floating window's Panels and bring its window to the front, and back.
  The Command box and the Launchers asked for from a floating window bring the main window to
  the front and act on the floating Tab (#256). The right-click menu and the reference preview
  of a Tab in a floating window are drawn in its window; so are its selection toolbar and its
  Note markers' preview (#382, `Shell::annotation_overlays` for that window), and its
  Selection keys act on that window's Tab, even with the focused Tab in another window
  (`a_floated_bibles_selection_toolbar_keys_and_note_preview_work_in_its_window`). After the
  toolbar or the right-click menu acts, the keyboard goes back to the pane in its own window
  (`Shell::focus_after_in`: a `DockOp::Focus` for a floating window;
  `a_floated_bibles_toolbar_and_menu_give_the_keyboard_back_to_its_pane_in_its_window`).
  The popup Note editor and the Move Note box of a floating Bible are drawn in its window too,
  the Note editor's field made there (#395, `Shell::note_overlays`).
- **Differences from egui:**
  - GPUI cannot move a window once it is open: a window the system opens somewhere other than
    asked (at another display's scale) stays there; egui moves it, up to three times.
  - GPUI does not tell a display's scale factor: on Windows and Linux every display is listed
    at the main window's scale, which is exact with one scale (X11 always has one) and only
    approximate for a display of another scale on Windows; a window's own place is exact.
  - On Wayland a window cannot place itself; the compositor puts it.
  - A Tab dragged out floats where the pointer left the window's outer corner plus the pointer,
    which on a system title bar is off by the title bar's height.
- **macOS (#297): a floating window's top tab bars are its title bar**, as the main window's
  menu bar is (`floating::floating_window_options`): its title bar is transparent (the title
  kept, not shown), the traffic lights sit at its top left, centred on the system's title bar
  height (`size::TITLE_BAR`), and the window's top margin centres its top tab bars on them as
  near as they fit (`Shell::floating_top_margin`, egui's floating window margin). A tab bar
  that starts left of the traffic lights' right edge (`size::TRAFFIC_LIGHTS`) and reaches into
  that height, as laid out in the last frame (`Separators::slot`), starts with the room up to
  that edge (`Shell::title_bar_room`, egui's `tab_bar_left_ui`): a press there moves the window
  (`Window::start_window_move`; the window owns its title bar's drag,
  `app_owns_titlebar_drag`, so AppKit moves it from nowhere else in that row and a Tab's tab
  there is still dragged as a Tab, #432) and a double-click zooms or minimizes it as the system
  setting says (`Window::titlebar_double_click`). In full screen there is no room and the usual
  margin. Elsewhere the system's title bar stays. `Shell::set_unified_title_bar` draws either
  on any platform (`a_floating_windows_top_tab_bar_is_its_title_bar`); the window itself is
  made as the platform's `UNIFIED_TITLE_BAR` says, and its look, dragging and double-click are
  checked by hand on a Mac.
- **Toasts, the Layout-name prompt, Customize toolbar and the Update notice** show in the
  main window, as egui's (its Shell's `overlays` and `customize_window` draw in the main
  viewport only), whichever window what asked for them was done in
  (`toasts_the_layout_name_prompt_and_customize_toolbar_show_in_the_main_window`,
  `update_notice.rs` `the_notice_shows_in_the_main_window_with_a_floating_window_open`); the
  Tab switcher shows in the window it was opened in (#481), as egui's.
- **A floating Library** (#389): a Resource dragged out of it lands in its own window's
  Panels (Drag and drop, below; `a_resource_dragged_out_of_a_floating_library_tab_opens_in_that_window`),
  and Ctrl/Cmd held there opens a row in a new Panel
  (`ctrl_held_in_a_floating_library_opens_in_a_new_panel`).
- **Not yet:**
  - the hand test with two monitors on one OS (#388's acceptance) is the owner's, including:
    minimize the main window (or cover it, or move it to another Space) and use a floating
    window (Ctrl/Cmd+W, a reference typed into its header box, its +, a Link set it leads);
    move a floating window and quit with nothing else done, then relaunch (it comes back
    there); move a floating window onto monitor 2, save a
    Layout and relaunch; on Windows, drag a tab into the system title bar (whether the
    pointer leaving the window's inside floats it early).

## Screen readers

GPUI's AccessKit is on by default: a screen reader reaches the menu bar's menus, Launchers,
Home and the Command box, and the Workspace (check them with VoiceOver on macOS, NVDA on
Windows and Orca on Linux). The menu bar had a Quit button for G0 (#377), so a screen reader
had something to reach; egui's menu bar has none, so #480 took it out. The app quits as
egui's does: on macOS from the application menu or Cmd+Q (`app_menu.rs`, winit's default menu
that eframe's window has), elsewhere by closing the main window. A known upstream bug on Windows: the window's content
is reachable only after focus leaves the window and comes back. The audit that runs headlessly
and the owner's screen-reader checklist for each system are in `accessibility.md` (#398).

## The look and the shared components (#378)

- `tokens.rs`: the design tokens (ADR 0015), the egui app's: spacing, type scale, radii,
  strokes, alpha, scale, share, motion durations, the chrome colour roles (Light, Dark, High
  contrast light and dark) and the Highlight and Visual filter presets are re-exported from
  `obs_reading::tokens`, which egui's `tokens.rs` re-exports too; insets, elevations, sizes,
  marks, charts, the map colours and the page colours of each Page tone are copied from the
  egui app's `tokens.rs` and `Palette` in GPUI's shapes (tuples, not arrays).
  `tests/gpui/tokens.rs` fails if any value differs from the egui one.
- `theme.rs`: the `Look`, a GPUI global that holds the chrome, page, Interface font, Interface
  size and the app's own Reduce motion setting. It is resolved from the Session's appearance
  and Custom theme (ADR 0018) as the egui app's `theme.rs` does. `set_look` replaces it and
  refreshes every window, so a theme change shows in the next frame. It also sets gpui-base's
  reduce motion preference from the app's setting alone: Reduce when the app asks, else
  System (the operating system's setting, which gpui-base keeps current). Code that animates
  reads `cx.reduce_motion()`, not the Look. The Shell makes the Session's Look current when the Session's appearance
  changes (a command such as `view.theme`, or Follow system when the window's appearance
  changes); the catalogue keeps the Look its buttons choose.
  - **Intended difference — Follow system on Linux:** GPUI reads the desktop's preference through
    the XDG desktop portal (dark when it says PreferDark, otherwise light). egui's winit never
    reports a system theme on Linux, so egui's Follow system falls back to egui's default, Dark,
    whatever the desktop says. GPUI is the one that follows the system; a Linux user on the
    default theme with a light desktop (or no preference) sees the app turn light at the cutover,
    which the cutover release notes say. macOS and Windows match.
- `icons.rs`: the Lucide set from `crates/ui-egui/assets/icons`, compiled in with the egui
  app's names and drawn as SVG masks in a theme role's colour. `icons::Assets` is the app's
  asset source.
- `components.rs`: buttons, icon buttons, text and search fields, switches, radios, chips,
  section headers, the Tab page, cards, notices, menus and menu items, popovers, tooltips,
  toasts, dialogs, the empty, loading and error states, and a custom-drawn view's scroll bar
  thumb (egui's `scroll_thumb`). egui's `ScrollArea` bar over a scrolled page is
  `scroll_bar.rs` (#504, under Word Info and the Word Study Guide); egui's colour picker is
  `colour_picker.rs` (#504, under The Theme editor).
  - The empty state (`components::empty_state`, #223) is egui's: the text at the top left of
    where it is put, then its Button under it at its left, `EMPTY_STATE_GAP` (egui's item
    spacing and the `space::XS` its `empty_state` adds) between them. Until #472 GPUI's was
    centred, `space::XXXL` lower; every user of it is drawn at the top left in egui (the
    Guides with no Key, the Factbook's, a Resource with nothing to read, the Contents pane, the
    Library, Favorites and History, the Notes Tool, the Search Tool, Home's Today's reading
    with no Reading plan since #486), so all moved; the Tools'
    hint (`atlas::tool_hint`) shares the gap
    (`pane_states.rs` `empty_states_sit_at_the_top_left_of_their_page`).
  - Get Resources' two (the SWORD catalog not loaded with Load catalog, and Nothing matches
    with Show everything) are a row in egui (`get_bibles_tab.rs` puts `empty_state` in a
    `ui.horizontal`), so GPUI draws them with `components::empty_state_row`: the text, then
    the Button to its right, centred on the text's lines, `EMPTY_STATE_ROW_GAP` (egui's
    item spacing across, `space::M`, and the `space::XS`) between them (`resources.rs`
    `get_resources_empty_states_put_the_button_beside_the_text`). Intended difference: the
    text wraps to leave the Button its width, where egui's wrapping label takes the row's
    width and pushes the Button past the Panel's edge in a narrow Panel.
  - What egui puts around an `empty_state` call, GPUI puts around its user too: the Notes
    Tool's `space::XXXL` above it (`notes_tab.rs` `add_space`, the #485 review's B1), the
    Search Tool's band with `space::M` above (`search.rs` `results_state`, `no_matches`), the
    Contents pane's `space::XXS` under the filter (its frame's gap), and the Tab page
    (`components::page`, egui's `page_frame`) of the Library, Favorites, History, the Guides
    with no Key and a Resource with nothing to read. The other egui callers (the Atlas and
    Cross-references hints, a Guide section's Collection filter, the Library's filter) add
    nothing.
  - **Windows and dialogs (#477)** are egui's `Window` (`components::dialog`,
    `dialog_with_close`): a title band across the top on egui's open widget fill
    (`widgets.open.weak_bg_fill`, the selection colour, as egui fills it while the window is
    on top), `inset::WINDOW` round the title row (a line of the heading face, Gentium Plus Bold
    at `text::TITLE`: its row is (2250 + 750) / 2048 of the size, egui's `row_height`), the
    title in the ink centred in it (cut short with "…"), the window's rule under it, then the
    body on the window fill (the field colour, egui's `window_fill`), `space::L` apart, inside
    the window margin. A window egui gives Close (`Window::open`: Highlight styles, Visual
    filters, Fonts, the Theme editor, Copy verses, Customize toolbar, a Collection's window,
    Import's chooser, Report a problem, Help → About) has egui's × at the band's right
    (`components::window_close_button`, egui's `close_button`: an `icon_width` square, 14
    points, centred in a square of the title row `space::M` after the title, its × drawn
    `space::XXS` in from its corners in a hairline of the ink; pressed or with the keyboard,
    egui's active stroke, `stroke::MEDIUM` in lapis), which does what Esc does;
    the others (the Update notice and its first-run note, the Layout name, Move Note, Delete
    Notebook, Remove…) have none, as egui's. Help → About's window has only the ×, as egui's
    (its Close button went). Tests: `tests/gpui/window_chrome.rs`
    `a_window_has_egui_s_title_band_with_its_title_centred_and_close`,
    `a_windows_close_is_drawn_in_egui_s_active_stroke_while_pressed`, `update_notice.rs`
    `the_notice_heads_with_its_title_centred_in_egui_s_title_band`; the × of About, Import,
    a Collection, Customize toolbar and Report a problem is clicked in `about.rs`,
    `import.rs`, `library.rs`, `chrome.rs` and `report_problem.rs`.
    Intended difference: every window's band is tinted. egui tints only the window on top
    (`on_top`, the top `Order::Middle` layer), which shows only with two windows open at once
    (the appearance windows and Copy verses); GPUI draws those in a fixed order, with no
    click to bring one to the front, so which is on top would have to be worked out from that
    order in every window's code.
  - Controls are built on gpui-base's primitives (`Button`, `Switch`, `Radio`, and
    `InputBase` over `InputState`). Those give them activation, keyboard focus, IME, undo and
    the clipboard, plus their AccessKit roles.
  - Where a page has hundreds of buttons drawn every frame (#499) they are
    `components::LightButton`s: the `Stateful<Div>` gpui-base's `Button` renders an enabled,
    unselected button as (its centring and line height, its role, a button unless `.role` says
    otherwise, accessible name and description, a focus handle that is a Tab stop at index 0,
    activation by pointer, Enter and Space, the hover and focus styles given), built straight
    and boxed. A `Button` keeps three style refinements inline (6 KB, moved by each builder
    call) and renders through a component each frame; most of a Topic Guide frame went in
    moving them. A LightButton has no focus handle of its own: its owner keeps one while it is
    drawn and through the one frame after the last that draws it, where a Button's keyed state
    lets its own go with the first frame that does not draw it (`components::FocusKeeper`; a
    Guide page's through `guide::PageScroll`, which notes what had the keyboard as its frame
    began by a weak handle, so a hidden Tab's page keeps no other view's control alive). A
    second `.hover` replaces the first, as on a Button. They are a Guide page's links
    (`PageScroll::link`: the Topic Guide's Passage, see and article links, the Passage,
    Factbook and Word Study pages' links, the Timeline's Passage links), Word by word's rows,
    the Atlas's and Timeline's `selectable_label` and `onward`, and the Search Grid's books and
    cells and the Chart's bars that have Verses (a cell or bar with none stays a disabled
    `Button`). A Grid cell that has the keyboard keeps it when a search run again drops its
    count to 0, as egui's cell does, and Tab goes on from it; a Chart bar lets it go, as
    egui's (sensing only the pointer with no Verses) does (#502). Difference: egui's Grid cell
    with no Verses is a Tab stop too; GPUI's, a disabled `Button`, is passed over. Test:
    `tests/gpui/components.rs`
    `a_light_button_is_a_button_to_screen_readers_the_keyboard_and_the_pointer` (the same
    AccessKit node, box, Tab order, and pointer, Enter and Space clicks as a Button built
    alike), `a_light_buttons_second_hover_style_replaces_the_first_as_a_buttons_does`,
    `guide.rs` `a_page_does_not_keep_the_focus_handle_of_what_had_the_keyboard`, `search.rs`
    `a_focused_grid_cell_keeps_the_keyboard_when_its_count_drops_to_0` and
    `a_focused_chart_bar_lets_the_keyboard_go_when_its_count_drops_to_0`, with the in-app
    `guides.rs`
    `a_subtopics_passage_link_is_a_tab_stop_that_enter_and_space_follow`, `search.rs`
    `the_grid_cells_and_chart_bars_are_tab_stops_that_enter_and_space_press` and `atlas.rs`
    `the_place_lists_buttons_are_tab_stops_that_enter_and_space_press`.
  - Every component has an accessible name, and every control has a visible keyboard focus
    ring (heavy in High contrast). A primary button's ring is two rings, the label's colour
    inside and lapis around it, as lapis alone would not show on its lapis fill. Switches,
    radios, menu items and a chip's Close button keep a transparent border the ring's width,
    so focus does not move them.
  - An icon button shows its name in a tooltip while the pointer rests on it.
  - Containers (menus, dialogs, notices, states) get their role and name through a stateful
    element. Call `.test_support()` on the finished element to make it findable by name in
    headless tests.

### The component catalogue

`OBS_GPUI_CATALOGUE=<Look> cargo run -p openbible --features gpui` opens the catalogue instead
of the Workspace:
- the Look is `Light`, `Dark`, `Sepia`, `High contrast` or `High contrast dark`;
- `OBS_GPUI_ZOOM=1.25` sets the Interface size;
- buttons at the catalogue's top switch the Look while it runs.

`OBS_GPUI_PREVIEWS=1 cargo test -p obs-ui-gpui --test previews` draws the catalogue in every
Look with GPUI's headless renderer, at 2×, into `crates/ui-gpui/previews/`. The same test file
checks the pixels of the focus rings a colour could hide (the primary button's, a chip's Close
button's, a menu item's). Without a headless renderer these tests are skipped, unless
`OBS_GPUI_REQUIRE_RENDERER=1`.

## The reading pane (#380)

`reading.rs`: a `ReadingPane` reads one Resource through `obs-reading`'s `ReadingView`, the same
reading core the egui app and the mobile app use. ADR 0004's #372 amendment decides how it paints:
- **Fonts:** the bundled reading fonts (Gentium Plus, Ezra SIL) are registered with GPUI's text
  system by `install`. `ReadingFonts` maps each `obs_fonts::FaceId` to its GPUI `FontId` once.
- **Painting:** every glyph our pipeline laid out (harfrust shaping, unicode-bidi, our line
  breaking) is painted with `Window::paint_glyph`, at our position, in the Page tone's colour for
  its role. GPUI's own text system never lays out Resource text.
- **Layout:** in the pane element's prepaint, where its size is known: the Reading column (#209)
  centred as in the egui pane, then `ReadingView::frame` within `SYNC_BUDGET`. Other blocks go to
  the layout workers and show as faint bars until they arrive. The block a jump lands in is laid
  out at once. While a glide or a worker layout is pending, the pane asks for another frame.
- **Input:**
  - Wheel lines (40 points each) and trackpad points scroll at the Scroll speed (#293). Ctrl or
    Cmd with the wheel never scrolls.
  - Page Down, Space and Page Up move 0.9 of the pane; the arrows move 40 points at the Scroll
    speed. Keys and jumps glide unless motion is reduced (#225).
  - The scroll bar's thumb follows the position and can be dragged; the drag ends when the
    button comes up, over the pane or outside it. Unlike egui, a press in the track jumps the
    thumb to the pointer as the button goes down (egui's pane waits for a drag, its
    `drag_started()`; the Text Comparison waits too).
  - Tab reaches the pane, as it reaches the Tab's header controls.
  - Unlike egui, the wheel is not smoothed over frames.
- **Settings:** each frame the Shell hands the pane the Resource's Text settings (the Text size,
  or the Resource's own text size), its Tab's own Reading layout over the defaults in Settings
  (`Session::reading_layout(tab)`, as the egui Shell's pane; About's attribution, a pane of no
  Tab, takes the defaults), the Interface size, the Page tone and the Scroll speed. A change
  lays the text out again and keeps the Current location. View → Reading layout acts on the
  focused Tab only (#209): `tests/gpui/reading_layout.rs` ports the egui `reading_layout_tests`
  under their names (`reading.rs` has `hebrew_stays_right_to_left_and_is_never_hyphenated`).
- **The Interface size (#137)** scales the pane as egui's `zoom_factor` scales its points: the
  text is laid out at the Text size times the zoom (so its Reading column, in ems, is that much
  wider), and the pane's margins, its scroll bar, the Note margin's split, a wheel line and an
  arrow key's step are points times the zoom. A change lays the text out again and keeps the
  Current location (`reading::the_interface_size_scales_the_reading_text_and_keeps_the_current_location`,
  new: egui's `text_size_tests` check its zoom factor, which GPUI has no counterpart of).
- **Accessibility:** the pane is one element with `Role::Document`, named by its Resource's
  title, as the egui pane publishes it. Each laid block in view is one element with
  `Role::Paragraph`, its text and its direction. Its Tagged words and references are synthetic
  `Role::Link` children, with bounds relative to the window in device pixels, described as
  egui's `a11y::links` describes them: a Tagged word "Strong's G5485" (its numbers, joined by
  commas), a reference "Go to <references>". Each node's synthetic id is made from its span's
  index, unique in its paragraph; the tests read the nodes the paragraph hands GPUI
  (`reading::observed::Paragraph::link_nodes`), as GPUI's test windows build no AccessKit tree.
- **Not yet:**
  - a face loaded from the computer (#138) that GPUI cannot load is not drawn: its script
    stays in the bundled font (see Fonts). That is some variable faces: on macOS New York, SF
    and the other SF script faces (an optical-size axis), on Linux one whose default instance
    is not `wght` 400 (cosmic-text loads it at 400; when its advances do not change with
    weight it is drawn at 400 instead); and on macOS a symbol font that maps its characters,
    `m` among them, only at U+F020–U+F0FF in a symbol `cmap` (Hoefler Text Ornaments):
    CoreText loads it now that `m` is mapped at U+006D too, but does not look for a character
    at U+F0xx, so GPUI measures none of the face's characters and `gpui_font_for` refuses it.

### Moves into the text, and where the pane is (#436)

`text_jumps.rs`: the egui Shell's handling of the engine's text-position Effects and its
reports, on the same reading core:
- **The Effects:** `NavigateText` (a Library search hit's paragraph, #60, or a Contents line
  its Key alone does not reach; text the pane does not show falls back on the Key, else "“…”
  is not shown in this Resource"), `RevealText` (the Notes Tool following a Text-range anchor,
  #64; else "That text is no longer in this Resource"), `ShowUnit` (Back or Forward to a
  history entry that showed another unit at the same Verse or Key, #176) and `RestoreScroll`
  (a Tab reopened from Recently closed, #214).
  - Each moves only the pane of the Tab it names, and lands when that pane is next drawn
    (`ReadingPane::jump_later`): in its prepaint, at its width, before the frame. A pane not
    shown waits until it is, and lays nothing out meanwhile. The block it lands in is laid out
    then, at once, as any jump's is (ADR 0004, #19). The one exception: text the pane does not
    show falls back on its Key at once (`NavigateText`), as Navigate does.
  - A jump, a follow or a scroll before then wins, as in egui: a reopened Tab whose Link set
    moves before it is drawn shows where the Link set went.
- **Parked scroll positions (#151):** a Tab switched to a parallel Resource parks where its
  pane was scrolled, one place per unit at a location (a book introduction and the section
  sharing its first Verse apart, #176), at most `PARKED_LIMIT`; Back or Forward to that place
  scrolls there again.
- **Reports:**
  - the unit at the top of each pane (`Workspace::view_shows`, #176), after each batch of
    Effects; a Bible reports none, a move still waiting the unit it goes to;
  - where each pane drawn is scrolled (`Workspace::view_scrolled`, #214), which Recently
    closed keeps.

  Neither lays text out: a pane whose top block is not laid out yet (a follow waiting for a
  worker) reports where it is scrolled once it is, and parks nothing.
- **Intended differences:** egui moves a hidden pane at once, laying its block out; GPUI waits
  until it is drawn.

### Selection, copy, Find, Word Info hover and the context menu (#381)

What the egui pane's `handle_selection`, the Find bar, Word Info's dwell and the right-click
menu do, on the same reading core:
- **Selection** (`reading.rs`): `obs-reading`'s `Selection` in document coordinates, so it
  survives scrolling and virtualization. A drag selects (across blocks), a double-click selects
  the word, a triple-click the Verse, a click clears it. While the left button is down after a
  press in the pane, the pane follows the pointer through a window-level mouse-move listener
  (`PaneElement::paint`), outside its bounds too: held past its top or bottom edge, the text
  scrolls a share of the distance each frame (the egui pane's) and the selection follows. Positions are hit-tested through `obs-layout`'s laid lines
  (`ReadingView::pos_at`), so right-to-left Hebrew selects the glyphs under the pointer. The
  selection is painted under the glyphs in the Page tone's selection colour. A press is a
  click until it moves 6 points (`CLICK_SLOP`, egui's).
- **Copy:** Ctrl+C (Cmd+C) puts the selection on the clipboard with its reference and the
  Resource's abbreviation (`obs-reading`'s `copy_text`).
- **Find** (`find.rs`): `tab.find` (Ctrl+F, or the shortcut it is bound to) opens the Tab's
  Find bar under its header through the engine's `Find` Effect, with the selection when it is
  short and on one line; `tab.find_next` and `tab.find_previous` step it (`FindStep`). As in the
  egui app: every match in the Resource is found on a worker by `obs-search`'s `Finder` (Ignore
  diacritics on by default, so Greek typed without accents and Hebrew without points match),
  the count reads "3 of 12", Enter and Shift+Enter (or Previous and Next) step, scrolling a
  match out of view to the top, Esc (in the bar, or in the Tab while no field has the
  keyboard) closes the bar and clears the matches, Match case, Whole word and Ignore
  diacritics narrow it, and Search all Resources hands the text to Search.
  Matches are painted over the clusters (letters only, never a verse number), the current one
  in the search-hit colour with an outline. The pane finds and steps in its prepaint, after the
  Tab has drawn the bar, so when the matches, the current one or "Finding…" change it asks for
  another frame, which draws the count. The Tab's ⋯ menu offers Find… with its key. The
  buttons are named and tipped as egui's: Match case, "Previous match (Shift+Enter)", "Next
  match (Enter)". A shortcut the user rebinds is read in the engine's key names
  (`canonical_key`) and matched to GPUI's ("Ctrl+Plus" is `+`, or `=`); Ctrl in it is Ctrl,
  and Cmd too on macOS, never the Super key (`shortcut_matches_on`, egui's `command`).
- **Word Info** (`word_info.rs`): the Tagged word under the pointer is underlined at once; once
  the pointer has rested on it 150 ms (`HOVER_DWELL`, timed on GPUI's executor clock) it is
  shown in the engine's Word Info, which keeps it when the pointer leaves (sticky). A click
  pins it (`WordInfo::pin`); Esc unpins (`word_info.unpin`). A click on a Strong's link outside
  a Bible opens its Word Study. The Word Info Tab draws it (#390, below).
- **Reference previews** (`references.rs`): the pointer on a Scripture reference shows its
  Standard targets at once, each with a faint bar (and another frame asked for) until
  `PassagePreviews` has read the ★ Bible's text of it on a worker
  (`cross_references::preferred_preview_cached`, egui's `preview_body` through its `previews`
  queue; #471) and the layout workers have laid it out (`obs_reading::SnippetCache` on the
  Shell); then it is painted with `paint_glyph` (`reading::SnippetElement`), as ADR 0004 asks
  of hover popups. Over each part's text, the filled star and the ★ Bible's abbreviation on a
  row of their own, as egui's `preview_body` draws every full preview. Each part's text shows
  in whole lines up to the popover's height (`size::POPOVER`, the egui `whole_lines_height`,
  #308), and a preview cut short (or with more Passages than it shows) adds egui's line,
  "Preview shortened — click the reference to read". A part that could not be read says so
  as egui's `preview_body` does (#223): with no Bible, "Add a Bible to your library to see
  previews."; else "The preview could not be read." in the warn colour, the error on hover
  (and as its AccessKit description). A library change drops a preview already read, so a
  resting pointer reads it again (`Shell::poll_jobs_now`; `selection.rs`
  `a_resting_reference_preview_is_read_again_when_the_library_changes`). It is kept inside the
  window (`anchored().snap_to_window()`), and shows and goes in the frame drawn for the
  pointer's move; a floating window's popover reads in that window's own frames
  (`cross_references.rs` `a_cold_reading_hover_finishes_in_its_floating_window`). Inline
  markers at the same byte each have their own hover hit and AccessKit Link with its own
  bounds and `Go to <reference>` description. The pointer is a hand over a reference.
- **A click on a reference** (#504, the egui pane's `reference_clicked`): a click (a press
  that never moved) on a Scripture reference or a Cross-reference marker in the text goes to
  its first target in the Standard versification (`references::first_target`, the same
  target as its preview's first part, and as egui's), through `Shell::reference_navigate`:
  the Tab's Link set goes there; unlinked, a new Tab of the ★ Bible opens there once its
  Resource is read (egui's "from a Resource's own text a new Tab opens"; the new Tab's
  pending Passage is kept while its Tab is in the Workspace, though it has no pane until the
  next frame, as egui's `References::retain_tabs`); Ctrl/Cmd-click opens the new Tab even
  when linked (`cross_references.rs`
  `a_ctrl_or_cmd_click_on_a_reference_in_a_pane_opens_it_in_a_new_tab`,
  `an_unlinked_panes_reference_click_opens_the_star_bible_in_a_new_tab`). A Lexicon's
  references move its Link set, not the Lexicon. A press held past egui's
  `max_click_duration` (`reading::MAX_CLICK_DURATION`, 0.8 s) is no click on a reference
  (`a_reference_pressed_longer_than_a_click_does_not_go_there`). The click's other parts stay
  (Word Info pins a Tagged word under it, the selection clears). The pointer is a hand over a
  reference (`the_pointer_on_a_reference_in_a_pane_is_a_pointing_hand`, read from
  `reading::observed::Overlay::pointing_hand`, as the TestPlatform's cursor is not public).
  Intended difference: those other parts of a click (a Tagged word's, a Note marker's, the
  selection cleared) still count a still press held past 0.8 s, as they did before #504;
  egui counts none of them.
  Intended difference: egui reads a reference's targets on a worker and holds the click
  (`pending_clicks`) until they come, dropping it when a Layout is restored meanwhile; GPUI's
  pane resolves them as the click lands (the Verse map is the open document's, in memory, as
  the hover's preview and the right-click menu read it), so no click is ever pending.
- **The pointer and scrolling:** the pane hit-tests the pointer again in each frame's prepaint,
  as the egui pane does with `hover_pos`, so text scrolled under a pointer that rests (the
  wheel, a key, a Find step, a drag past the edge) moves the underline, Word Info's dwell and
  the reference preview to what is now under it; when they change it asks for another frame,
  in which the Shell sees them.
- **The right-click menu** (`context_menu.rs`, #142): the egui menu's two columns. The left
  lists the targets (the selection, or the word right-clicked, which becomes it; the Verse; a
  Tagged word's Lemma, Strong's number and Morphology; a Scripture reference's first target);
  hovering or clicking one chooses it. The right lists its actions, run as engine commands
  (`word_study.open`, `lexicon.open`, `search.run`, `dictionary.lookup`, `word_study.choose`,
  `guide.passage_guide`, `guide.exegetical_guide`, `tool.cross_references`,
  `tool.text_comparison`, `tool.word_info`), with Ctrl/Cmd for a new Tab: Copy, Copy with
  reference, Copy of a Morphology, Note… on the selection and Add Note on verse on the Verse
  (the popup Note editor, #395). Shift+F10 opens it from the keyboard; Esc or a click outside closes
  it and gives the keyboard back to the pane; with nothing to act on it does not open. Tab and
  Shift+Tab stay in it (a focus trap); the keyboard on a target chooses it, and a resting
  pointer does not take it back. It is kept inside the window (`anchored().snap_to_window()`).
- **Drags out of the pane** (#216, `drag_drop.rs`, the egui pane's `DragOut`): a press on a
  Scripture reference, or inside the selection (the text exactly under the pointer, not the
  nearest caret: the right part of its last glyph is in it, the margin beside it is not),
  carries it out of the pane when dragged, and the selection stays as it is; any other press
  selects as before (`ReadingPane::press`, `carry_at`). What it carries and where it lands are
  the Workspace's drag and drop, below under Drag and drop.
- **Not yet:**
  - the Menu key (GPUI names no such key); Alt+Enter in the Find bar (gpui-base's field
    reports only Enter, Shift+Enter and the secondary Enter).

`OBS_GPUI_READ` opens a Resource in a Resource Tab at launch:

```sh
OBS_GPUI_READ=kjv-strongs cargo run -p openbible --features gpui              # at its start
OBS_GPUI_READ='tahot@Gen 1:1' cargo run -p openbible --features gpui          # at a reference
```

The reference is typed as into the header box (`tab.go`), in the Resource's own numbering.
The pane opens with the keyboard. A run with the hook does not save the Last session
(`Shell::read_at_launch`): the Resource it opens is not written over the user's own.

### Highlights, the selection toolbar, Visual filters and interlinear lines (#382)

What the egui pane draws with its text besides it, and the controls round it, on the same
reading core (`obs_reading::marks`, `obs_reading::palette`, `obs_reading::interlinear`):
- **The Marks** (`annotate.rs`, `marks.rs`): the Shell's `MarkCache` reads the Annotations
  shown in text and the Highlight styles from the User database only when the engine's
  annotation revision moves (an Annotation made, edited, undone or redone; a Notebook's Show in
  text; View → Show Highlights; a style or palette edited or switched), and makes each
  Resource's Marks once (`marks_for`); a Resource being re-anchored (#65) shows none until the
  job is applied. Each frame, before the panes are drawn, `Shell::sync_reading_extras` hands
  every pane drawn (last frame, or its tab group's shown Tab now) its Marks, its Tab's Note
  display, Visual filters and interlinear lines; a Tab behind another gets them when shown, as
  egui syncs only the panes it draws.
- **Painting** (`marks::layer`, as the egui `reading_pane`): Visual filters' and Highlights'
  backgrounds under the glyphs, oldest first (filters first), over the text's band of the line;
  text-colour Highlights recolour the glyphs inside them, deepened to read on whatever is painted
  under each glyph (`TonePalette::text_on`); underlines and boxes over the glyphs, unbroken along
  each line of their range; a Highlight made over part of a Verse in another Bible as a margin
  mark beside the number of each Verse it touches, and a Note from another Bible as its marker
  there, laid outward from the column (right of it in right-to-left text), inside the pane and
  clear of the scroll bar. Every colour is the Page tone's (`TonePalette::paint`), so a tone or
  theme switch lays nothing out again.
- **Note markers** (Note display Icons; Hidden draws none): just past the Note's last word, in
  room the text leaves there (`ReadingView::set_note_ends`, #305). The pointer on one previews
  the Note (its Notebook, its first lines, "Click to open it in Notes"); a click on one in the
  text runs `notes.open` (a new split with Ctrl/Cmd); one beside a verse number (a Note from
  another Bible) only previews, as in egui.
- **The selection toolbar:** a selection made in the focused Tab (a drag let go, a word or Verse
  double- or triple-clicked) shows it just above the selection, or below it at the top of the
  pane, kept inside the pane on both sides: the active palette's swatches ("Highlight: Yellow", the key in the tooltip), Highlight
  styles (…, its window: #396), Note, Copy (with the interlinear lines, #143) and Search this (Ctrl/Cmd: a new
  Tab). A press on the text, a right-click, Shift+F10 or Esc (with the keyboard anywhere in the
  Tab) puts it away. A Highlight clears the
  selection, so its colour shows at once.
- **The Selection keys** (`Shell::selection_key`, from `keyboard.rs`): Alt+1…9 (as the user has
  them bound, #177) highlight the selection with the active palette's first nine styles, before
  any command's key; a key with nothing selected, a place with no style, or a text field with
  the keyboard leaves the key to the shortcuts. Ctrl+= runs a key bound to Ctrl+Plus, and a
  digit with Shift runs the digit's key (AZERTY), as for commands.
- **The right-click menu's Selection** lists the active palette's styles (a swatch of the
  style's colour, its name underlined for an underline style, its key), then Highlight styles,
  before Copy (#181).
- **Visual filters** (`filters.rs`, #211): each pane matches its Tab's filters on a worker
  (`obs_engine::block_hits`, Strong's alignment through the first Hebrew or Greek Bible in
  Preferred order, ADR 0017) for the blocks in view and a few round them, keeps each block's
  rectangles for its layout, and asks for frames while matches are being found. A Resource
  Tab's header has the Filters button ("Filters 2" when two show), whose menu switches each
  filter for the Tab (`tab.visual_filter`), then Visual filters, which opens its window
  (`view.visual_filters`, #396).
- **Interlinear lines** (`interlinear.rs`, #143, #243, ADR 0015): a Bible Tab with Tagged words
  has the Interlinear toggle (`tab.interlinear`) and after it the lines menu (⌄: a switch per
  line; the last line picked stays) in its header. The lines are built again only when the lines, or the
  Lexicons they are looked up in (or their revisions or files), change, or a Lexicon is replaced
  in place (`Effect::Replaced`); each Lexicon is read once. When a line has shown nothing under
  any word, a hint over the text says what is missing, with the #135 buttons (Get …, Add the
  Starter library…, Import a file…: `missing.rs`'s missing-resource state) and Close, which
  keeps it closed on that Tab. A click on a
  line opens its Tagged word's right-click menu, acting on the whole word.
- **Tests:** `tests/gpui/annotations.rs`, `tests/gpui/highlight_styles.rs`, `tests/gpui/annotations_across.rs`,
  `tests/gpui/visual_filters.rs`, `tests/gpui/interlinear.rs`, each naming the egui test it ports. The pane
  records what it painted of its Marks (`reading::observed::overlays()[i].marks`, with the pane's
  bounds) and each glyph's colour (`observed::Paragraph::glyph_colors`).
- **Intended differences:**
  - the Visual filters painter is egui's, shared in `obs_reading::filters` (#376) and
    re-exported by `filters.rs`; the GPUI pane gives it no repaint callback and asks for
    frames while matches are pending instead of being woken by the worker;
  - the Filters button stays in the header in a narrow Panel, on the second line with the
    Resource's other controls (#303): with Filters among them they would leave a narrow
    header's box too little room on the first (the Tab header's Intended differences), where
    egui moves it into the ⋯ menu; the Interlinear toggle is always "Interlinear" (egui
    shortens it to "Int." when narrow);
  - the selection toolbar's buttons are text only (the egui ones have icons); the right-click
    menu's actions have egui's icons since #479 (`context_menu::action_icon`, egui's
    `with_icon`: Note, Copy, Search, the Dictionary's, Word Study, the Guides, Text
    Comparison, the Lexicon, Pin; none for Highlight styles, as egui's);
  - the Note marker's preview shows the Note's lines plainly (egui bolds a heading).
- **The Note margin** (Note display Margin, #210): see #383 below. Icons remains the
  fallback when the pane is too narrow for the margin.

## Footnotes, the Note margin, the Contents pane, the jump flash and a Resource Tab's states (#383)

**The Interface size (#137):** a Footnote popover's note and a reference preview's text (a
reference in a Resource's text or in a Footnote, a Guide's or the Cross-references Tool's
target, Home's Verse of the day) are laid out at the Text size times the zoom, as egui's
`zoom_factor` draws them, at the popover's width in points times the zoom
(`footnotes::the_interface_size_scales_a_footnotes_text` and
`cross_references::the_interface_size_scales_the_tools_previews_and_a_targets_popover`, new).

The reading pane's in-text extras, as the egui Shell's `footnotes.rs`, `contents_pane.rs` and
its pane's flash:
- **Footnote and cross-reference markers** (`footnotes.rs`, #208): the pane finds the markers in
  view (`ReadingView::footnote_markers`) and makes each a control of its own over the text: a
  `Button` named "Footnote a" (a cross-reference note: "Cross-reference note"), its note as
  its description, reached by Tab after the pane, in text order, with its focus ring. A screen
  reader's click on it (AccessKit `Click`, VoiceOver's VO+Space) is its Enter, as egui's; the
  marker has no click listener of its own, so the pointer's press and release stay the pane's
  and nothing fires twice. Moving the pointer onto or off a marker redraws the pane (GPUI
  draws no frame for a hit-test change), so the dwell starts in untagged text too. Resting
  the pointer (or the keyboard) on one for Word Info's dwell (150 ms, on the executor's clock)
  shows its popover; a click, Enter or Space pins it until Esc, its × ("Close footnote"), a
  click elsewhere or another click on the marker. A dismissed marker stays dismissed while the
  pointer or keyboard rests on it; one popover is pinned at a time, and a pin keeps the other
  Tabs' markers from showing one on hover. The state machine (`footnotes::next`) is the egui
  app's, table and all.
  - **The popover**, beside its marker and kept inside the window: the line naming it
    ("Footnote a · John 1:5"), the note laid out by our pipeline on the layout workers at the
    popover's text width inside its padding, its page-coloured box reaching `XS` past the text
    (egui's page fill, `rect.expand(XS)`), and painted with `paint_glyph`, scrolling past a popover's height (or the window's room), and,
    shown on hover, "Click the marker to keep this open". Its Bible references (marked by the
    importer, or found in its text) are read in the Bible's own numbering for the books it has
    and in the Standard for the others, item by item; each is a `Link`: the pointer or the
    keyboard on it previews it as a reference in the text does (read on a worker, the ★ Bible
    on its own row over the text, as egui's `preview_body`; #495,
    `a_footnote_link_s_preview_is_read_on_a_worker_under_its_star_bible_row`), and a click,
    Enter or Space goes there (the Tab's Link set follows, else a Bible opens there) and
    closes the popover;
    with Ctrl held, or Cmd on macOS (`command_held`, egui's `command || ctrl`), a new Tab
    opens there. A link's preview cut short says egui's whole line, "Preview shortened —
    click the reference to read" (#472; `a_shortened_reference_preview_says_so_once`).
    Pinned from the keyboard, the keyboard goes to its first link (its ×, with none) once the
    note is laid out. A link that takes the keyboard (that way, or by Tab) outside what a long
    note shows is scrolled into view inside the popover, the least distance, once, as egui's
    scroll area brings a focused widget into view (#504, `footnotes::follow_focused_link`;
    `a_link_focused_in_a_long_footnote_is_scrolled_into_view`); the wheel still scrolls the
    note while it keeps the keyboard.
  - **Esc** on a popover on screen closes it before anything else bound to Esc (Word Info's
    pin, the Find bar), from the Shell's capture listener, after the Tab switcher's and the
    First-run tour's (egui skips the tour at the frame's start, before any pane's popover
    sees the key); a pinned one gives the keyboard back
    to its marker. With no popover on screen, Esc dismisses a marker still in its dwell (in a
    pane drawn last frame), as egui sends Esc to any phase with a marker, and goes on to the
    rest. Esc is read per window, as egui reads it per viewport: only the popovers and
    markers of the Tabs in the window it is pressed in see it.
  - **View → Footnote markers** (`view.footnote_markers`) hides and shows them per Tab.
  - **In a floating window** (#388): each window follows the markers of the panes it shows,
    with its own pointer and keyboard, before it draws them, and draws their popover over its
    dock (`Shell::footnotes_frame` for that window, `floating_overlays`).
- **The Contents pane** (`contents.rs`, #176): the header's Contents button (after the link
  chip) shows or hides it (`tab.contents`) beside the text: a Bible's books and chapters, a
  Commentary's volumes, books, chapters and sections, a Lexicon's or Dictionary's entries A–Z
  with a filter box ("Filter A–Z"; Enter opens the first match). The Current location's line is
  highlighted (selected, for screen readers) and brought to the middle of the list when it is
  out of view, among the matches while filtering; a click, or Enter or Space on a line Tabbed
  to, jumps the Tab (and its Link set), and a line with children opens. The lines and their
  disclosure triangles are gpui-base `Button`s (egui's selectable buttons), reached by Tab,
  with an inset focus ring. Hidden, the pane keeps its filter and its open lines for its Tab
  (egui's Tab `contents`); a Layout restored drops them. Only a pane drawn last frame is asked
  where it is (#380): a Tab behind another lays no text out for its Contents. The outline
  (`obs_engine::contents::Contents`) is built on a worker the first time, and shared by every
  Tab of that Resource; the build records the document it was asked for, so one that finishes
  after its panes closed is dropped. "Loading contents…" while it is built; with nothing to list, it
  says so with Close Contents; a filter matching nothing offers Clear the filter. A line
  that goes to a unit no Passage reaches (a Commentary's book introduction) moves the pane
  there (`Effect::NavigateText`, #436), and Back returns to where the Tab was. In a floating
  window, that window keeps its Tabs' Contents up to date before it draws them (#388). The
  filter box is made with the window showing its Tab (its caret, focus events and Enter are
  that window's): a Tab floated or docked gets one made with its new window, its text kept,
  as a Search Tab's fields (`Shell::sync_search_tools`).
- **The jump flash**: a jump (`tab.go`, the header box, Back, Forward), a Link set's follow of
  a jump and a parallel switch flash the Verse they land on, in the Page tone's flash colour,
  fading over `motion::FLASH`; with Reduce motion it holds, then goes at once (a timer on the
  executor wakes the pane). A scroll's followers do not flash. A move into the text (#436)
  flashes as egui's: a Library search hit's paragraph (`Effect::NavigateText`, the range
  itself) and a revealed Text-range anchor (`Effect::RevealText`, the Verse holding it);
  Back or Forward to another unit (`Effect::ShowUnit`) ends the flash, as it marks a place in
  the unit left.
- **The Note margin** (#210): `obs_reading::note_margin::{split, stack, fit}` sets the
  column on the side where lines end, keeps cards in reading order, and falls back to Icons
  in narrow panes; at the Interface size the split is worked out in points and drawn at the
  zoom, as egui's, and the cards' text is the Small size at the zoom. Cards use the Page tone
  and show formatted text with live reference links. Expand a card by pointer or keyboard; the expanded body scrolls within the visible
  column. Links keep their keyboard stop across visible wrapped fragments. When a focused
  link scrolls out, focus returns to the card, or to the reading pane if the card is gone.
  The card's Notebook name is a passive label, as in egui. The card's text is a button named
  "Note: …" (its first line), collapsed or expanded, as egui's; resting the pointer on it says
  "Click to show the whole Note" or, expanded, "Click to edit this Note" (nothing over a Bible
  reference in it, which previews its Passage), with the Text cursor over an expanded card's
  text, and the chevrons say "Expand Note" and "Collapse Note".
  **Editing in place (#513):** a click on an expanded card's text (or Enter on it) edits it with
  the Note editor (`note_margin.rs`, egui's `margin_editor`), through the Notes Tool's
  `CardEdit` at `EditPlace::Margin(tab)`: it saves `AUTOSAVE_SECS` after the last keystroke,
  and when the keyboard leaves it, a press outside it, Esc or Ctrl+Enter; while the editing
  pass lasts the card has no chevron, grows to the editor (four rows at least, egui's) and
  scrolls inside past `EXPANDED` of the pane, to the caret as it moves or the text grows
  (egui's text field asks its scroll area so), the wheel going on to the text as over an
  expanded card's, and a save that fails says so under the editor and tries again. One Note
  is edited at a time, here, in another margin or in the Notes Tool: the same Note's card
  pressed in another place takes the edit with the text typed so far, saved or not (the
  press moves it before the editor it leaves hears the press leave it), and another Note's
  card saves it first. The pass ends, saved, as soon as its card is not drawn (scrolled out
  of the pane, the Tab covered, too narrow for the margin, or no longer in Margin mode). The
  editor is made in the window drawing the pane (#388), laid out on its own so its card is as
  tall as it in the same frame, and keeps its keys from the pane (Space, Ctrl+C, Shift+F10).
  Tests: `tests/gpui/note_margin_editing.rs` (egui's
  `editing_a_note_in_another_margin_keeps_its_unsaved_text` and
  `a_note_edited_in_the_narrowest_margin_keeps_every_toolbar_button_in_its_card`, by their
  names; saving as you type, on losing the keys, on Ctrl+Enter and Esc; one Note at a time
  with the Notes Tool, between margins with the press and the release in separate frames, and
  not by a reference in its Notes Tool card or in its margin card, which is followed; a press
  on a link dragged off it, which clicks nothing; the caret kept in view; the wheel inside a
  long card being edited; a save that fails; Ctrl+C and Shift+F10 in the editor; the
  tooltips and the text's name; the editor moving with its Tab to a floating window) and the
  editing half of `annotations.rs`
  `the_wheel_over_a_margin_card_moves_the_text_and_its_link_set`; scene
  `reading-note-margin-editing-light-2x` (the egui preview `note-margin-editing-kittest`).
  A press on a card is the card's: it does not reach the reading pane's
  selection, its double-click word select or its right-click menu, and does not take the
  keyboard from the card (egui's card body and chevron take the click); the wheel over a card
  and a selection drag let go over one still reach the pane, as in egui.
  Differences from egui's margin (`shell/note_margin.rs`):
  - a collapsed paragraph keeps its own base direction when cut, so in mixed Hebrew/Latin text
    the "…" ends the third row inline. egui's `card_lines` lays each line out as one galley
    with `TextWrapping { max_rows, overflow_character: Some('…') }` and no base direction per
    paragraph, so its "…" goes where the galley's last row ends;
  - the chevron, the card body (collapsed or expanded) and each visible link (Bible
    references, web links and User guide links; one stop per link across its wrapped pieces)
    are keyboard stops; egui's margin links have none. Up/Down, Page Up/Page Down, Home and
    End scroll an expanded card that has the keyboard, and focus falls back to the card, its
    chevron or the reading pane when what had it scrolls out;
  - Esc or Ctrl+Enter in a card's editor leaves the keyboard on that card's text (egui leaves
    nothing focused), as in the Notes Tool;
  - the same Note's card in a margin (another one) or in the Notes Tool takes the edit on the
    press, not on the click as in egui: pressing it and letting go off it still moves the edit
    (egui leaves it where it was). GPUI's editor hears a press outside it as leaving it, which
    ends the edit, so the move has to come first for the text typed to go with it unsaved; no
    text is lost either way. A press on a link in that card is the link's and moves nothing:
    its release follows the link even when the press's save laid the card out again in
    between (the card's text, or the reading pane when the card was not drawn for a frame,
    follows it, `notes::card_click`), and a release past `CLICK_SLOP` from the press is a
    drag that clicks nothing (egui's `max_click_dist`), as in the Notes Tool.
- **A Resource Tab's states** (#223, since #380): nothing to read (where the Resource's data
  shows, and a button that goes there) and could not be opened (Retry and Details).
- **Intended differences:**
  - keys go to the control with the keyboard: Space pages the pane the user clicked or Tabbed
    to, not the pane under the pointer (the egui pane takes Space under the pointer). The ported
    tests click the pane first;
  - the pointer on a shown popover keeps it, even when the popover covers a dismissed marker
    that has the keyboard (the egui popover gives way to it);
  - a click on a marker is a press and a release on it (as egui's), but the click away from a
    popover is the press, as GPUI's `on_mouse_down_out` reports it;
  - the Contents pane is about a third of the Tab, between 180 and 280 points; in a Tab
    narrower than 360 points egui caps it at half the Tab, GPUI at 180 points;
  - the Contents' disclosure triangles are buttons named "Expand Genesis" or "Collapse
    Genesis" (egui's have no accessible name);
  - a Contents is shared by the Resource's Tabs by content hash, kept while a pane of that
    content is open.
- **Loading:** while its Contents is built the pane shows egui's `loading_state`: "Loading
  contents…" in a hint line over the skeleton (`components::loading_skeleton`: a faint bar per
  `share::SKELETON` share of the pane's room, at most `size::PROSE`, across a label line's
  x-height). **Intended difference:** the bars do not shimmer (GPUI draws no shimmer yet, as the
  Search preview's bar). Tested by
  `pane_states::the_contents_pane_loading_state_draws_the_skeleton_bars` (new).

## The chrome (#387)

The menu bar, the toolbar, the Command box, Home, the Update notice, toasts and the First-run
tour: the egui app's `Shell::menu_bar`, `shell/toolbar*.rs`, `shell/command_box.rs`,
`shell/home_tab.rs`, `shell/update_notice.rs` and `shell/tour_ui.rs`, drawn from the same engine
data.

- **The menu bar** (`menu_bar.rs`, `menus.rs`): the wordmark, the engine's `MENUS` (File · Edit
  · View · Go · Tools · Window · Help), the toolbar's Launchers when it is at the Top, then Home,
  Today's reading and the Command box, as egui's (`Shell::menu_bar`): no Quit button and no
  search icon before the box (#480).
  - **macOS's application menu** (`app_menu.rs`): winit's default one, which egui's window
    has: Services, Hide (Cmd+H), Hide Others (Cmd+Option+H), Show All and Quit (Cmd+Q). Quit
    saves a Note being written first, or the app stays (#395), as closing the main window does.
    Windows and Linux have none, as in egui (Alt+F4 is the window manager's). Intended
    difference: winit's About item (macOS's standard About panel) is left out; Help → About is
    the app's own.
  - **Today's reading (#147):** with a Reading plan, the first plan with something to read
    today (or missed): "Today: Gen 1-3" opens it in the plan's Bible with one click
    (Ctrl/Cmd-click: in a new split); once read, "Today's reading" with a check opens Reading
    plans; "Behind by N days", in the warning colour, opens Reading plans.
  - Every item is its engine command, with its label, its Keyboard shortcut as the platform
    writes it (`Ctrl+W`, `⌘W`), a toggle's or a choice's check, and, when it cannot run, why
    (its tooltip and accessible description). A command that needs a Tab runs on the focused one.
    Choices (Theme, Page tone…), Reading layout, Notebooks in text, Recently closed and Go to
    Panel are submenus that open beside their item.
  - **As egui's menus (#479):** a menu is on the window fill (the field colour, egui's
    `Frame::menu`) inside egui's menu margin (`inset::POPOVER`), its rows a control tall
    (`size::ROW`) and egui's item spacing (`space::S`) apart (`components::menu`), a
    separator a row of that spacing with the rule across it; a row is padded `space::XXS`
    across inside its focus ring's room (egui's `menu_style`, `components::menu_row_padding`).
    A command's row (`menus::row_button_with_icon`) has its icon (`icons::for_command`, egui's
    map: Library, Import…, Get Resources…, the Guides, the Tools, Copy verses, Home), a
    toggle's check, or a blank of the icon's room, in the muted colour at `size::ICON` (egui's
    `icons::with_icon`, `icons::blank`), then its label `space::XS` after it (egui's
    `icon_spacing`), and its shortcut at the right in the label's size, muted (egui's
    `shortcut_text`), at least `space::M` after the label. A submenu's row ends in egui's ▸
    (`components::submenu_arrow`, egui's `SubMenuButton::arrow_atom`: a filled triangle
    pointing right, 0.35 × 0.55 of egui's 14-point `icon_width`, in the ink), not a ›
    chevron. Every menu made with `components::menu` and `menu_item` (the Tab's ⋯, the
    right-click menus, the Link set menu…) has the fill, margin, spacing, padding and
    shortcut size too; the right-click menu's actions their egui icons
    (`components::menu_item_with_icon`), both its columns egui's item spacing between rows
    (egui's `ui.vertical`s) and egui's separators after Highlight styles and after the Verse
    Guides. A separator in any of them is `components::menu_separator`. A menu bar menu is as tall as
    its rows up to the window's height under the menu bar (egui keeps a menu on screen), then
    scrolls; a row keeps its height in a menu taller than its room (`flex_none`; until #479 the
    rows of the View menu and the + menu were squeezed to fit). egui's own long menus (the +
    menu with a full library) run off the window's bottom instead, so an intended difference:
    GPUI's scroll. Test: `tests/gpui/menu_look.rs`
    `menus_have_egui_s_icons_spacing_and_submenu_arrows`; the + menu tests (`overlays.rs`
    `the_plus_menu_opens_under_its_panels_plus_and_runs_there`, `floating_windows.rs`
    `a_floating_panels_plus_menu_opens_under_its_plus_and_runs_in_its_panel`) wheel the menu
    to Cross-references; `overlays.rs` `every_menu_closes_on_a_press_outside` presses near the
    KJV pane's bottom left corner, since the View and Go menus now reach past its middle.
  - Each menu is a `gpui-base` `Popover`: a click, Enter or Space on its trigger opens it and
    the keyboard goes in; ↑ and ↓ (and Tab) move through its items; Enter or Space runs one;
    ← and → close the menu and open the one beside it, wrapping at the ends; Escape, or a press
    outside, closes it and the keyboard goes back. Running an item closes its menu and every
    menu it was opened from. On a submenu's item, → opens the submenu with the keyboard in it
    (as Enter does), and ← in the submenu closes it with the keyboard back on its item, its
    menu still open, as egui's `SubMenu` (#504; `chrome.rs`
    `right_on_a_submenus_item_opens_it_and_left_closes_it`). Intended difference: ↓ or ↑ onto
    a submenu's item only puts the keyboard on it; egui's `SubMenu` also opens the submenu
    beside it without the keyboard going in (`focus_open`). A `gpui-base` `Popover` that opens
    takes the keyboard, so GPUI's submenu opens only from →, Enter, Space or a click.
  - Its role is `MenuBar`; items are `MenuItem` or `MenuItemCheckBox`, with their shortcut
    as `aria-keyshortcuts`; a menu's trigger (a submenu's too) is expanded while its menu is
    open.
- **macOS (#297):** the menu bar is the window's title bar. The window's title bar is
  transparent (`TitlebarOptions::appears_transparent`), the traffic lights sit centred on the
  menu bar at its start, which leaves them room (none in full screen), and the menu bar's
  empty space drags the window, and a double-click on it zooms or minimizes, as the system
  setting says. The window keeps its title for the Window menu, Mission Control and VoiceOver.
  This needs no change in `apps/openbible`. Elsewhere the window keeps the system's title bar.
  The traffic lights are moved to stay centred on the menu bar as the Interface size changes
  its height (`Window::set_traffic_light_position`). `Shell::set_unified_title_bar` draws
  either layout on any platform, so `tests/gpui/chrome.rs` checks the macOS one on Linux too (the
  title_bar_tests ports); the window's own title bar is still made as the platform's
  `UNIFIED_TITLE_BAR` says. Dragging and double-clicking are the system's and are checked by
  hand on a Mac. A floating window's top tab bars are its title bar the same way (Floating
  windows, above).
- **The toolbar** (`toolbar.rs`): the grip, the Launchers (Library, Guides, Tools, Layouts)
  and, at a side, the pop-out control.
  - **The toolbar's menu** (Position, Expanded and Collapsed, Auto-hide, Customize…, egui's
    `toolbar_menu`): a right-click on the toolbar (a Launcher, the grip, the pop-out control or
    between them) opens it at the pointer (over it on a Bottom toolbar), as egui's
    `context_menu`s; the » button takes no right-click, as egui's.
  - **The grip:** pressed and moved past 6 points (egui's `max_click_dist`) it drags the
    toolbar: the window edge under the menu bar nearest the pointer is marked (a lapis-tinted
    band as thick as the toolbar will be there, Expanded's width at a side), and letting go
    moves the toolbar there (`view.toolbar_position`, egui's `grip_target`); a click does
    nothing. Its tooltip is egui's. Its dots are lapis while the pointer is on it or it drags
    the toolbar, muted otherwise (egui's `toolbar_look::grip`). Tested by `chrome.rs`
    `right_click_moves_the_toolbar_and_the_grip_drags_it_to_an_edge` (egui's, by its name) and
    `the_toolbar_grips_dots_turn_lapis_under_the_pointer` (#528 review; egui has no test).
  - **The Library Launcher's badge:** with updates to install, the Library Launcher carries
    their count (egui's `launcher_button`): a Gilt pill `size::BADGE` tall after its label
    (`space::XS` from it, and in the Launcher's length, so the » fits it), on the button's top
    right corner when it shows icons only; an Expanded row says it in its detail line instead.
    Tested by `resources.rs`
    `an_update_shows_on_its_row_and_in_the_library_menu_and_update_all_reloads_open_tabs`.
  - **Positions:** Top (in the menu bar, after the menus), Bottom (a band under the
    Workspace), Left and Right (a column beside it, icons only, the names in tooltips).
  - **Auto-hide:** the toolbar leaves its edge (and the menu bar) and the Workspace takes its
    room. It shows over the Workspace at its edge (under the menu bar at the Top) while the
    pointer is at that edge, and stays while the pointer is on it; while Alt is held; and
    while one of its panes or menus is open, so a Launcher's command opens its pane by its
    button.
  - **Expanded (#291):** at the Left or Right, the pop-out control (named for what it does and
    the state it is in) flips the column between icons only and each Launcher's icon, label
    and detail line (its shortcut, the Library's updates): `view.toolbar_expanded`.
  - **Overflow:** Launchers the window has no room for go into the » button's menu ("More
    launchers"), which opens their panes. As egui's `menu_bar` (#480), the room is what the
    menu bar's right side (Home, Today's reading, the Command box) leaves after the menus, as
    laid out in the last frame (`Shell::launcher_room`, less egui's three `space::XS` item
    spacings: one after its menus, two in its `reserve`; an estimate before the first layout),
    and each Launcher's length is its padding, focus ring, icon and label as the Interface font
    lays it out (egui's `launcher_size`); the » its padding, focus ring and icon as laid out
    (36 points; egui's is 34), so the Launchers shown and » stay that clear of Home. At
    the gallery's 1400 points all four show; with the bundled fonts the Layouts Launcher goes
    into » below 1286 points (measured on Linux, and the same on macOS's test platform with
    them), so the 1280-point goldens show Library, Guides, Tools and ». Tests: `chrome.rs`
    `the_menu_bar_has_room_for_every_launcher_at_1400_points`,
    `a_launcher_goes_into_the_more_button_only_without_room_for_it`. macOS's test platform
    lays text out wider than the bundled fonts (Linux's lays it out with them), so there the
    overlay and tour tests, which click the Library and Guides Launchers (and »), draw at the
    gallery's 1400 points; elsewhere at 1280.
  - **Customize toolbar…** (`view.toolbar_customize`, #478): egui's window and sections, 320
    points wide inside the window margin (egui's window is not resizable and keeps `Resize`'s
    default width): **Launchers** (each shown or hidden, Move up, Move down; "A hidden Launcher
    still opens from its shortcut and the Command box."), **Buttons show** (Icons and labels,
    Icons only, Labels only), **At the left or right** (Collapsed, Expanded, and egui's note),
    **Position** (Top, Bottom, Left, Right), the **Auto-hide** switch (its label wrapping in
    the window), then **Reset** and **Done**. A section's title is egui's `.strong()` label (the
    lapis, regular); its rows egui's item spacing (`space::S`) apart, `space::S` more before
    each title and `space::M` before the buttons; its radio buttons egui's item spacing
    (`space::M`) apart and 10.5 points from a circle's centre to its label (egui's
    `icon_width` / 2 + `icon_spacing`). Escape, Done or its × closes it and the
    keyboard goes back. Tests: `chrome.rs` `customize_hides_reorders_and_picks_icons_or_labels`
    (egui's steps; it opens again by its command, the View menu's item being past this
    window's bottom where the menu scrolls) and
    `customize_toolbar_s_sections_set_expanded_the_position_and_auto_hide` (the Customize part
    of egui's `right_click_customize_the_command_box_and_the_shortcut_expand_and_collapse_it`,
    and Position and Auto-hide); new: `customize_toolbar_s_radio_buttons_are_spaced_as_egui_s`
    (a radio's label is observed for it, `components::radio`). Intended differences: the switches are `components::toggle`'s
    (egui's check boxes, as every egui toggle on GPUI); Move up and Move down are named "Move
    Library up" (egui's buttons are named by their label alone; their tooltips "Move Library
    earlier" are egui's).
  - A Launcher's command (Alt+L …, the Command box) opens its pane from its button, from the
    » button when it is overflowed (under », from its left, as egui's), or from the toolbar's
    start when it is hidden in Customize toolbar (egui's `pane_anchor`); the pane hangs from
    a line of no width along that edge, so it takes no press; run again, it closes the pane (egui's
    `toolbar.toggle`). Customize toolbar… closes the open pane first. When Customize closes,
    the keyboard goes back where it was if that is still drawn (not the pane it closed), else
    to the window.
  - **The Launchers' panes** (`launcher_panes.rs`, #478): egui's panes (`shell/toolbar.rs`,
    `toolbar_look.rs`), each a `gpui-base` `Popover` under its button (`space::S` from it,
    egui's gap; above it at the Bottom, beside it at a side), on egui's popover frame (the
    field colour, a hairline, `inset::POPOVER`, the popup elevation). Rows are a Launcher tall
    (`size::LAUNCHER`) and egui's item spacing apart; the picked row has the selection fill and
    egui's lapis bar at its left, a row under the pointer the hover colour.
    - **Library:** the search field ("Find a Resource: title, abbreviation, type, language"),
      then Recent, Favorites (the first four, nothing typed) and each type's first Preferred
      rows, or Best matches while searching ("No Resource matches “…”" when none), under egui's
      small capital headings; each row the abbreviation in a 58-point chip (a Favorite's star),
      the title, and the type and language (the language alone under a type) at the right. The
      list scrolls past 460 points or the room to the window's edge, less egui's room for the
      footer; under it a rule and the footer links (Open full Library, Import…, Get
      Resources… with its count of updates, Get Bibles…, Starter library), which egui's pane
      lets run past its 480-point list, as here. A click or Enter opens a Resource in the
      focused Panel (`toolbar.open_resource`), Ctrl/Cmd in a new split. A row dragged onto a
      Panel opens it there, onto a Panel's right quarter (egui's `DROP_EDGE`) in a new Panel
      beside it: egui's ghost follows the pointer, and the Panel under it, or its right
      quarter, is marked as egui's `drop_target` marks it (the lapis at `alpha::TINT` inside a
      thick lapis edge); over the pane nothing is. The drag is the Library's own
      (`LibraryDrag`, caught by each Panel's frame in `TabStrip::frame`), not the dock's host
      drag, whose edge zones would preview splits the drop does not make.
    - **Guides:** each Guide's icon and name (180 points, a button that opens it as its menu
      item did) and its box (egui's hint, named "Passage Guide: Passage, e.g. Jn 3:16"), a row
      `size::LAUNCHER` + `space::M` tall and `space::XXS` apart (40 points a row, as egui's:
      its `ui.put` of each box leaves the cursor 2 points under the row, not its item
      spacing), then, `space::XXS` + `space::XXS` under them (egui's 4 points), "Enter opens
      the Guide at what you typed"; the pane about 240 points tall (egui's 232: the rest is
      GPUI's taller line of text under the note). The
      keyboard starts in the first box; ↑ ↓ move it to the box above or below; a box getting
      the keyboard (Tab) picks its row. Enter opens the Guide at what was typed (Word Study
      reads it as the Command box reads `ws …`), and the box empties.
    - **Tools:** "Filter tools", then the Tools Launcher's commands, each with its icon (in the
      lapis) and, at the right, the key the user has for it now (#177), "No tool matches" when
      none; Ctrl/Cmd-click or Ctrl/Cmd+Enter runs a Tool that takes a split in a new split.
    - **Layouts:** "Filter layouts", then Saved layouts ("None yet: Save Layout as… keeps the
      Workspace as it is now", or "No saved layout matches") and Built-in, as 150 × 122-point
      cards four across (each row, the last too, `space::XS` and egui's item spacing over
      what follows): a thumbnail of the Layout's Panels (each its active Tab's title, a
      Link set's colour along its top; a Built-in this library cannot make greyed, its reason
      under its name and in its tooltip; hovered it is filled as any card, Tab reaches it, and a
      click or Enter on it says why), and the name. A saved
      card hovered or picked has Rename and Delete; F2 renames the picked one in place (its
      box holds the name; Enter keeps the name typed, Escape only stops renaming, F2 again is
      ignored), Delete with the filter empty (or only spaces) deletes it (typed or pasted text
      goes into the filter first). The cards
      scroll and the footer (Save Layout as…, Reset Layout) stays in the window; the cards
      are read from the User database once while the pane is open.
    - **Keyboard:** the pane's field has the keyboard as it opens (from its command the
      popover gives it there; opened by its button, the pane puts it there as it first draws,
      so nothing is made for a closed pane);
      typing filters, ↑ ↓ pick a row (in the Layouts' cards, with the filter empty, the card
      above or below as drawn, and ← →), Enter runs the picked row as the list is after what
      was typed, Escape or a press outside closes the pane and the keyboard goes back to where
      it was (its button, when clicked open). A row that runs gives the keyboard back first
      (to where it was when the pane opened from the keyboard, else to the window), as a menu
      gives it back as its item runs; the command then puts it where it goes. The fields are
      made with the window that shows them (`favorites::field_in`).
    - **Screen readers:** each row is a button named for what it opens ("KJV — KJV (test)",
      "Search" with its key as `aria-keyshortcuts`, "Layout Reading only"; a Built-in this
      library cannot make has its reason as its description), the footer links
      are links, the fields text inputs named by their hints, the pane a group named for its
      Launcher.
    - **Tests** (`tests/gpui/toolbar.rs`, egui's `toolbar_tests.rs` under their names):
      `opening_any_resource_takes_two_interactions_library_then_type_and_enter`,
      `the_library_pane_lists_recent_and_preferred_rows_and_its_links_work_from_the_keyboard`,
      `a_resource_dragged_out_of_the_library_pane_docks_where_it_is_dropped`,
      `the_guides_pane_opens_each_guide_at_what_is_typed`,
      `the_tools_pane_filters_as_you_type_and_runs_from_the_keyboard`,
      `the_tools_pane_shows_a_rebound_or_cleared_key`,
      `the_layouts_pane_shows_thumbnails_and_loads_a_layout_in_one_click`,
      `an_unavailable_built_in_card_is_hovered_and_tabbed_to_and_enter_says_why`,
      `layout_cards_load_rename_and_delete_from_the_keyboard`,
      `typing_or_pasting_then_delete_in_one_frame_keeps_the_picked_saved_layout`,
      `typing_and_enter_in_one_frame_run_the_row_for_what_was_typed`,
      `arrows_reach_every_layout_card_and_footer_link_filtered_or_not`,
      `many_saved_layouts_scroll_and_the_footer_stays_in_the_window`; egui's
      `each_launcher_is_a_named_button_with_a_shortcut` is `chrome.rs`
      `each_launcher_is_a_named_button_and_its_command_opens_its_pane`. Adapted to the GPUI
      fixtures (the Starter subset): its Resources (MHC, BDB, a Greek search), Gen 1 for Gen
      31, the Layouts test's Library without MHC (egui's fixtures have no Commentary, so
      Bible + Commentary says why it cannot be made), and the drops' Panels found from the
      Panels' frames; egui's "between the two" is read
      from where the Panels are drawn (the engine's Panel order is not the screen's). The
      `previews` are the scenes. `overlays.rs` has the panes opened by their buttons and keys,
      searching and with a Guide's box picked (Escape, a press outside, the keyboard back).
      New: `an_open_pane_redraws_nothing_while_nothing_happens` (where a pane drops from is
      noted as it is laid out, `anchor_probe`, and redraws the Shell only when that moved
      while the pane is open; the shared field's hint is set only when it changes).
    - **Scenes** (`tests/rendering.rs`, `LAUNCHER_PANES`, beside the gallery's frames of the
      same names, each `-light-2x`): `library-pane`, `library-pane-searching`, `guides-pane`,
      `tools-pane`, `layouts-pane` (no saved Layout, as the gallery's) and
      `customize-toolbar`, over the gallery's Workspace. At 1280 points the Layouts Launcher is
      in », so its pane hangs from the » button, under the toolbar.
    - **Intended differences:** at the Left or Right a pane is centred on its button's height
      (`Anchor::LeftCenter`; GPUI's anchors have no top corner beside a button), where egui's
      top is level with the button's (an overflowed or hidden Launcher's pane is centred on a
      Launcher's height at the top of » or of the toolbar). A Built-in this library cannot
      make is not reported disabled to screen readers (gpui-base's `a11y_disabled` is
      `pub(crate)`, and a disabled gpui-base Button loses its hover fill and Tab stop, which
      egui's card keeps); egui's `WidgetInfo` says disabled, so its reason is the card's
      description instead.
- **The Command box** (`command_box.rs`, #139): on the menu bar's right, `size::FIELD_WIDE`
  (280 points) wide with no icon before it, as egui's (#480). Its dropdown opens
  under it, its right edge under the box's, half the window wide (at most 640 pt) and at most
  60 % of it tall, inside the window. `command_box.focus`
  (Ctrl+L) puts the keyboard in it with its text selected. The engine ranks the suggestions
  (`Session::command_box_suggestions`), and they are drawn under their headings; under the
  Search row comes the Search preview (#295): the matching Verses in the ★ Bible once the typing
  stops (`update_search_preview`, debounced on the executor's clock), Show all, or why there
  are none. ↑ ↓, Page Up and Page Down (by the rows that fit), Home and End move the highlight,
  and the list scrolls to keep it in view (made again, the list shows from its top); each
  option's name says where it is ("Close Tab, 3 of 99"). Enter runs it, Alt+Enter in a new
  Tab; a click runs a row; Escape leaves the box and the keyboard goes back. After a command
  runs, the keyboard goes back too, unless the command focused another Tab (a Guide or Tool
  opened, a Tab switched to): then it leaves the box and goes to that Tab's tab
  (`Effect::KeyboardToTab`, in that Tab's window when it floats), so Ctrl+W closes the Tab
  just opened, as egui's keys act on the focused Tab (#391; see the keyboard-follow
  difference there). A command's key is
  written as the platform writes it (`⌘W` on macOS). An empty box lists the recent entries, and
  `>` lists every command (Help → All commands). The box takes its keys (the arrows, Page Up
  and Down, Home, End, Enter, Escape) before the window's shortcuts (`keyboard.rs`, #386); only
  the Tab switcher's Esc comes first.
  - **A suggestion** is its label and its detail, with no icon, as egui's (its rows are a
    label and a detail; its dropdown's one icon is the "N more" pill's chevron, below under
    Not yet). #504 listed "icons" from an earlier reading of the egui app: there are none to add.
  - **The Search preview's Verses** (#504, the egui `paint_hit`): a row `size::ROW +
    text::LABEL_LINE` tall, the reference, then the first line of the Verse as Resource text:
    laid out by the layout workers (`obs_reading::SnippetCache`, the Shell's) in the Reading
    fonts at the chrome's Body size (`text::BODY` at the Interface size), drawn with
    `paint_glyph` (`reading::SnippetElement`) in `command_box::hit_palette` (Paper's or Dark's
    by the Theme, their High contrast palettes in High contrast, never the Page tone's: its ink
    and its Search hit tint read on the chrome), the matches tinted under the glyphs. A
    right-to-left Bible's line lies flush right; a line cut short ends with "…" (before it in
    right-to-left text) and its tooltip shows the whole Verse through the pipeline too,
    `size::POPOVER_TEXT` wide. The text's room is the dropdown's width less its border and
    its and the row's insets, and at least `size::TEXT_MIN` points (times the zoom). A faint
    bar where the text's x-height will be (egui's `text_placeholder`: from 0.3 of the line
    down, 0.35 of it tall, `scale::PLACEHOLDER_TOP` and `PLACEHOLDER_HEIGHT`) stands for the
    text until a worker has laid it out, where the text will start (after the room for "…" in
    right-to-left text), and the next frame is asked for; the tooltip's is the same bar. Its
    option is named "<reference> · <text>, 3 of 9", as egui's. **Intended difference:** the
    bar does not shimmer (egui's sweeps the skeleton shimmer, #225, over it; GPUI draws no
    shimmer yet). Tested by `chrome::a_right_to_left_verses_placeholder_and_text_keep_eguis_room`
    (new).
- **Shortcuts:** the keys the menus, the Launchers' tooltips and the box's placeholder show run
  through the window's shortcuts (`keyboard.rs`, #386), as every other key does.
- **Home** (`home.rs`, #178): the Home Tab's page, with Today's reading, Continue where you left
  off, History and Favorites, the Verse of the day, Quick start and the library summary, in two
  columns. Each card's header moves it up or down or hides it; the line under the title turns
  Open Home at launch on or off, resets the cards and shows hidden ones again. The menu bar's
  Home button opens it. A row opens its place with one click, a Ctrl/Cmd-click in a new split
  (as its tooltip says); "Behind by N days" is in the warning colour. Narrower than
  `size::TWO_COLUMNS` (760 points) the cards stack in one column in their order, as egui's
  `home_body`. The Verse of the day's reference is followed by its text in the ★ Bible (egui's
  `preview(…, false)`, `Shell::passage_preview`): the ★ Bible's name by a star on a row of its
  own, then the Verse as Resource text, read on a worker and laid out by the layout workers as
  wide as the card, in whole lines up to a popover's height on the Page tone, with "Preview
  shortened" under it when text is left out. Tested by `chrome.rs`
  `the_verse_of_the_day_opens_in_the_star_bible_not_in_another_open_bible` (egui's `starred`
  check, ported) and `home_stacks_its_cards_in_one_column_in_a_narrow_panel` (new). **Intended
  differences:** the page's and the card's widths are the last frame's (GPUI lays a frame out
  after building it): a Home made narrower or wider changes columns, and lays its Verse out
  again, a frame later, and a Home's first frame is two columns; until the Verse is read and laid
  out a faint bar stands for it, where egui's leaves the line blank. With no Reading plan,
  Today's reading is egui's empty state (`home_tab.rs` calls `components::empty_state`):
  "No Reading plan yet." with a Start a Reading plan… Button under it (#486; before it, a muted
  line over a link; `chrome.rs` `todays_reading_without_a_plan_is_an_empty_state`).
- **The Update notice** (`notices.rs`, #276): the launch Update check starts
  `LAUNCH_CHECK_DELAY_SECS` after the first frame (`Shell::arm_launch_update_check`, which
  `run` calls), on a worker. The notice sits at the window's bottom right and does not block:
  the new version and its release notes, Update now, Later and Skip this version, the
  download's progress with Cancel, then Restart now. A failure says what went wrong and offers
  the download page. The first launch that checks says so once, with Turn off. Restart now
  starts the new app without this run's automation settings (`relaunch_env`).
- **Toasts:** an engine `Message` shows near the window's bottom for `TOAST_SECS` (4 s); a
  newer one replaces it.
- **The First-run tour** (`tour.rs`, #218): the egui app's `shell/tour_ui.rs`. The engine's
  `Tour` says which Coach mark shows; `Shell::restore_at_launch` starts it over Home at the first
  launch with a User database (`start_tour_at_first_launch`), and Help → Take the tour
  (`help.tour`) replays it.
  - Each Coach mark rings what it explains (lapis, `stroke::HEAVY`, `space::XS` out) and its
    card ("Tour · 2 of 6", the title, the text, Skip tour, Back, Next or Done on the last) sits
    under it when there is room (`size::POPOVER_ROOM` twice), else above it, else to its right,
    else in the middle of the window, inside the window. The targets: the menu bar with the
    toolbar's band, the Library and Guides Launchers' buttons, the focused Tab's link chip and
    Bible text (else another Bible Tab's), the menu bar's Home button. The engine shows a Bible
    Tab for the Link sets and Word Study marks. A target not drawn (the toolbar Auto-hidden or
    overflowed, no Bible open) puts the card in the middle of the window.
  - Each target notes where it is laid out (`TourUi::mark`, a canvas of no size, only while the
    tour runs); a Coach mark is placed by the frame before's layout, and a frame is asked for
    when its target has moved since (`request_animation_frame`). The tour's first frame draws
    no card (no target has been laid out yet) and asks for the next, so the card never shows
    in the middle for a frame before going to its target. The card stays inside the window
    wherever it goes: beside its target only when the whole card fits there, and moved up or
    down to fit (egui's `constrain`).
  - Esc skips the tour (the root's capture listener, before a Tab's own Esc and any command
    bound to Esc), unless something else takes Esc first: a menu or pop-up (a `gpui-base`
    popover, a Tab header's menu, the + menu, the right-click menu), a Launcher's pane, a text
    field with the keyboard (the Command box's too), Customize toolbar…, the Layout-name prompt
    or the Tab switcher. The card does not block the window; it is a `Dialog` named by its
    title, and its buttons are in the window's Tab order.
  - `tests/gpui/tour.rs` ports the six egui `tour_tests.rs` tests under their names; the Esc test
    uses Customize toolbar… where egui's uses the Fonts window. Scenes:
    `first-run-tour-light-2x` (the first launch, beside the gallery's `first-run-tour`) and
    `tour-link-sets-light-2x`. Also tested: the card inside small windows, and at its target
    from the tour's first frame.
  - **Intended differences:** the Coach mark follows a moved target one frame later (GPUI lays
    a frame out after building it; egui notes its targets in the same frame); the card is a
    popover wide (egui: at most); the card is an AccessKit `Dialog` (egui's area has no role).
    A scripted run (`OBS_SCRIPT`, `OBS_STEPS`, …) skips the tour unless `OBS_TOUR=1`, as egui's
    (#400); `--smoke` is not scripted, so it shows the tour on a User database that never has.
- **Tests of the Search preview's Verses (#504):** `tests/gpui/chrome.rs` ports
  `command_box_tests`' `the_search_preview_highlights_read_in_every_theme_and_page_tone`,
  `a_right_to_left_bibles_hits_are_laid_out_from_the_right` and
  `a_cut_hit_is_shown_whole_on_hover_through_the_text_pipeline` under their names (the glyphs
  and tints a snippet painted: `reading::observed::snippet_glyphs` and `tints`). The
  contrast test also checks the ink on the GPUI dropdown's fill (the surface colour; egui's
  popover is the field colour, which it checks too). Not ported:
  `the_search_preview_is_drawn_when_its_search_starts_with_no_input` (egui's repaint delay;
  the GPUI preview's frames are `the_search_preview_shows_the_star_bibles_hits_as_you_type`'s),
  and the Hebrew label tests (`a_long_hebrew_title_is_cut_with_an_ellipsis_and_shown_whole_on_hover`,
  `a_hebrew_lemma_suggestion_is_drawn_by_the_text_pipeline_in_reading_order`: a suggestion's
  label through the pipeline, not a preview Verse; outside #504).
- **The Command box's overflow (#295):** when its rows do not all fit, the list shows a solid
  scroll bar (`scroll_bar::ScrollBar::solid`, egui's `ScrollStyle::solid()` with its handle
  always opaque: `size::SCROLLBAR` wide on a field-coloured track beside the rows, which keep
  it and egui's 4-point margin clear, its handle muted at half strength, muted under the
  pointer, the ink while pressed), and while pickable rows have their middle below its bottom
  edge, egui's `paint_more` over the bottom row: a band fading into the dropdown's fill and a
  "N more" pill with a chevron down at its right (`CommandBox::more`). A label cut with "…"
  where it comes within `space::XXL` of its detail (the detail is never cut) shows whole in its
  tooltip (egui's `paint_line` `on_hover_text`). Tested by `chrome.rs`
  `rows_that_overflow_show_a_scroll_bar_and_how_many_more_follow` and
  `long_labels_are_cut_and_shown_whole_on_hover` (egui's, by their names; the fitting KJV
  title is checked by its having no tooltip, as a cut label's text is whole to the tests).
  **Intended differences:** the overflow is the last frame's layout scrolled to now (new rows
  that change it are drawn again in the next frame); the fade is into the dropdown's surface
  colour, its fill (egui's popover is the field colour).
- **Intended differences (the toolbar):** the grip is a Tab stop, and Enter or Space on it
  opens the toolbar's menu under it (egui's grip is not a Tab stop: View → Toolbar position
  moves the toolbar from the keyboard); a right press gives the control pressed the keyboard,
  as any press does in GPUI, so the menu gives it back there.
- **Not yet:**
  - the macOS title bar has no screenshot from a Mac (#297's criterion).

## The Search Tool (#394)

`search.rs`, `search_results.rs` and `search_views.rs`: the egui `shell/search_tab.rs`,
`shell/search_sidebar.rs`, `shell/search_views.rs` and `search_view.rs` on GPUI. Every command
goes through the engine (`search.*`), as in egui.
- **Job events:** `Shell::render` applies the engine's job events once a frame
  (`Shell::poll_jobs`, the egui `poll_imports`), before the Effects. While jobs run on the
  Session's worker threads it asks for the next frame (searches, snippet pages, Guides,
  imports), or for one every 250 ms while a Search index is built (the egui
  `background_repaint`). Inline jobs (the tests') run only when pumped, so they ask for none.
  Searches started anywhere (the right-click menu, Search all Resources) now get results.
  Exactly once a frame, before the Tabs draw: the engine cancels a pending Guide or Word
  Study job no Tab has asked for since the last poll, so a second poll in the same frame would
  cancel them all (`Shell::poll_session_jobs`; tested in `tests/gpui/chrome.rs`). The Command box
  only asks for the next frame while its Search preview runs (the preview starts after
  `poll_jobs`); it polls itself only in the catalogue (`OBS_GPUI_CATALOGUE`), which skips
  `poll_jobs`, and on a click between frames (`row_still_shown`).
- **The Tab:** a `search::SearchTool` per Search Tab, kept on the Shell from the Tab's opening
  to its closing (`Shell::search_tool`). The Bible / Library / Notes switch, Morphology… and
  Saved & history; the query box ("Search for"; Enter runs it and gives the keyboard to the
  results, as egui's box gives it up), Search, Recent, Save… (a name field, the query to start
  with; Enter or Save keeps the query and Scope as typed) and Word forms; inline errors under
  their field (`inline_error_text`); the Morphology chooser (a menu per kind of grammar, Add to
  query, Add and search, Clear); the Scope field and its presets; the Bibles' chips and
  + Bible; Library mode's chips and Choose… (switches by Collection, type and Resource); Notes
  mode's Notebook menu; the notice of a Saved search over something gone. A search run from
  elsewhere (a Saved search, the history, another Tool) replaces what is typed.
- **The results list** (`search_results.rs`): virtualized as egui's, rows positioned from a
  `HeightIndex` of estimates until laid out, their snippets laid out by the layout workers
  (`obs_reading::SnippetCache`) and painted with `paint_glyph` (`reading::SnippetElement`,
  hits tinted under the glyphs), only the pages in view (and a third of a page more) fetched
  (`request_search_snippets`). Nothing is laid out on the UI thread: a row not laid out yet
  is a faint bar and the list asks for another frame. Bible rows (reference, each Bible's
  abbreviation and its own number where it differs), Library rows under their group's header
  (the name gives way to the count in a narrow Tab), Notes rows. The wheel at the Scroll
  speed, Page Up and Page Down, the thumb dragged; ↑/↓ choose a row and Enter opens it
  (Ctrl/Cmd+Enter in a new Tab); a click opens the hit under it, Ctrl/Cmd-click in a new Tab.
  Opening a hit is the engine's `search.open`: the Search Tab's Link set goes there, else the
  most recently used Tab of its Bible, else a new Tab. The hit clicked is the Resource the Text
  size controls change (`clicked_into`, #292). A right-click on a Bible hit (else its row's
  first hit) opens the reading pane's context menu (`context_menu.rs`) with only its Verse, as
  the egui `search_menu`: Passage Guide, Exegetical Guide, Cross-references, Text Comparison,
  and Copy with reference (the hit's text as shown, its reference in the Bible's own
  numbering); Library and Notes rows and the space below the rows have none.
- **Results views** (`search_views.rs`): the Verses / Grid / Chart / Analysis switch and the
  Results filter's chip; the Grid (cells shaded by heat, a book name or cell filtering the
  list); the Chart (by book, or the chapters of one book from its menu; a bar filters the
  list); the Analysis table (sortable headers, the sorted one's chevron, rows in a
  `uniform_list` so only those in view are made, words, Lemmas and Context as Resource text,
  the Morphology cell's code in its tooltip, a row opening its Verse, Export CSV…). Every Grid
  book row and Chart bar is built, in view or out, as egui's: each is a Tab stop and an
  accessible control (#499's review).
- **The sidebar:** shown by itself in a Tab at least `size::SIDEBAR_TAB` wide, until toggled;
  its left edge drags its width (`size::FIELD` to `size::PROSE`). Saved searches (a click runs
  one, Ctrl/Cmd-click in a new split; the right-click menu: Run in a new split, Delete Saved
  search), the Search history (a click runs it again; Clear asks first). Each row's tooltip
  says its Search scope's details.
- **Keyboard and screen readers:** every control is a named button, switch, chip or field;
  each drop-down takes the keyboard on its first item when it opens, Up and Down move in it,
  Esc or a click outside closes it with the keyboard back on its opener; a second click on its
  opener closes it. The Morphology and Notebook menus' buttons name their value ("Part of
  speech: Any", "Notebook: All Notebooks"). The results list is a Tab stop (its place kept
  when the keyboard comes back) and a `List` named "Search results", each hit a `ListItem`
  named "<Bible> — <reference>", selected in the chosen row; the summary and notices are
  `Status` nodes, errors `Alert`s.
- **Intended differences:**
  - Word forms is the shared switch component (egui draws a checkbox);
  - a chip's × is named "Remove <label>" (the shared chip), without egui's tooltip ("Do not
    search this Bible");
  - the Analysis CSV's save dialog is GPUI's (`prompt_for_new_path`, starting in the home
    folder: `USERPROFILE` on Windows, else `HOME`), not `rfd`'s; the export and its toast are the egui ones;
  - the sidebar's width and whether it shows follow the Tab's width of the frame before (the
    first frame of a wide Tab draws without it), as egui's measured rows settle a frame later.
- **The Interface size (#504)** scales the results list as egui's points do: its chrome
  (labels, the Bible label column, the indents and insets, the row gaps, the scroll bar) is in
  points times the zoom (`ResultsList::set_zoom`), and its Resource text is laid out at the Text
  size (or the Resource's own) times the zoom (`ResultsList::settings_of`), in every mode
  (Bible, Library and Notes rows), its least text width (`size::TEXT_MIN`) too. A Library
  group's header may be as wide as the rows (both in window points). A change of Interface
  size lays the hits out again, as a Text size change does. Tested by
  `search::the_interface_size_scales_the_search_results_list`,
  `search::a_library_group_header_is_as_wide_as_the_rows_at_the_interface_size` and
  `search_results`'s unit test `the_least_text_width_is_scaled_by_the_interface_size` (new;
  egui has no test of it). The reading pane is scaled too (under The reading pane).
- **Not yet:**
  - the egui `library_search_previews` (an `UPDATE_PREVIEWS` screenshot) is replaced by
    the rendering scenes, and `real_library_search_timing` (ignored, the real Starter library)
    by the windowed bench (#384).

## Word Info and the Word Study Guide (#390)

The egui app's `shell/word_info_tab.rs`, `shell/word_study_tab.rs`,
`shell/word_sections_view.rs` and the Guide page of `shell/guide_tab.rs`, drawn from the same
engine data. Both Tabs draw with the Session at hand: the Tab's view asks the Shell for its page
(`Shell::tool_content`), and every other Tab kind keeps `workspace::tab_content`.

- **The Word Info Tab** (`word_info_tab.rs`): with no word yet, what to do. Then the word as
  written (Resource text, headword size), its transliteration and contextual “gloss”, its
  reference; the main Lemma card (Strong's number and gloss, the Lemma, the Morphology with its
  code in a tooltip, or "Morphology not read"; the Lexicon's gloss, or "<abbr>: no short gloss"
  with Open in …, which opens that Lexicon at the entry, or "No Lexicon entry"); Word Study of this
  word and Search this word (disabled, with why on hover and as their description to a screen
  reader, when they cannot run); Factbook: <name> for the
  people and places the number names (#149); Copy (the cards, through `Effect::CopyText`); and
  PARTS, a card for each prefix and suffix. The header shows "Pinned" (a pill with the pin; a
  click or Esc unpins) or "Follows hover" in place of the box and Back and Forward
  (`HeaderBox::FollowsHover`).
- **The Guide page** (`guide.rs`, shared by every Guide; the Passage, Exegetical and Topic
  Guides use it too since #391): the
  Guide's Key, then its sections in the Guide arrangement's order, each computed on the job queue
  (Loading…, an error with Retry and Details, the missing-resource state of `missing.rs` with the
  buttons that fill it — Get Resources at its filter, Add the Starter library…, Import a file…,
  which opens the Import… window (#389) — or its rows). A section header (grip, chevron, icon, title, count) is a Button: a click, Enter or Space collapses or
  expands the section for every Guide of the kind; dragging it moves the section (a lapis line
  shows where it lands; Esc cancels); its × hides it, and "Show <section>" under the sections
  brings it back. The Tab's ⋯ menu lists the sections under a "Sections" caption (checked when
  shown) and Reset arrangement (its tooltip says what it puts back), then a rule.
- **The Word Study** (`word_study.rs`): with no number, the hint and Show G26 (love). The header:
  the number and part of speech, the Lemma, transliteration, “gloss” — Lexicon (or "No short
  gloss"), and the occurrences. English words typed in the box show the chooser: the numbers the
  tagged English Bible renders them with, most frequent first (number, Lemma, ×count, gloss); a
  click studies one (Ctrl/Cmd-click: a new Word Study); Cancel or Esc goes back to the number
  before; the box shows the words while choosing. The sections: Lexicon entries (in Preferred
  order, the first expanded, each title a Button that expands or collapses it, Open in <abbr>,
  See <numbers> as links); Translated as (each rendering a link to Search, Show all N / Show
  fewer past 16); Occurrences (a bar per Bible book, the first 50 Verses with their preview,
  the word highlighted, laid out inside the row's border, Show all in Search; a row opens its
  Verse); Forms (each form toggles the
  Occurrences filter; Clear). A Lexicon entry, a Lemma and a preview are Resource text, laid out by
  the layout workers at the page's width measured the frame before, and painted with
  `paint_glyph` (`reading::SnippetElement`); a faint bar shows until a worker has laid it out.
- **Jobs:** the sections, the header, the chooser and the previews are computed on the job queue,
  and the tick's one poll of the job events (`Shell::poll_jobs` in a main window frame, or a
  floating window's deferred poll, #388) applies them before the Tabs ask again, and asks for
  frames while they run on worker threads. A second poll before the Tabs ask again would cancel
  every job no Tab had asked for since the first.
- **Accessibility:** section headers are Buttons named "<section> section, expanded/collapsed"
  with `aria-expanded`; a Lexicon entry's title "<title>, expanded/collapsed"; a chooser row a
  Link "Study G26 (2 times)"; an Occurrences row a Link "Open Luke 1:30"; a form a toggle; a
  book's bar a Label "Luke: 3"; Resource text a Label with its text; so is each line of content
  text outside a control (a card's Strong's number, Morphology and Lexicon gloss, PARTS, the
  header's lines, the intros and summaries, "Form: …"), with an id of its own in the Tab
  (`guide::labelled`). Every control is in the Tab order and runs with Enter or Space.
- **Keyboard scrolling:** Word Info's page, a Guide's sections and the chooser's list each have a
  `ScrollHandle` (`guide::PageScroll`). With the keyboard in them (a click on them puts it there)
  and not in a text field, Page Down and Page Up move 0.9 of the viewport, ↑ and ↓ 40 points at
  the Scroll speed, Home and End to the top and the bottom, as the reading pane's keys. A control
  newly focused outside the viewport (Tab to Show all in Search) is scrolled into it, with a
  little room, as egui's `scroll_focus_into_view` (#182): each control takes its focus handle from
  the page and notes where it is drawn while focused, and the content's last child moves the
  offset once it is laid out.
- **Intended differences:** a section's × has an accessible name ("Hide <section>"; egui's has
  only its tooltip); the transliteration is drawn upright (the bundled Interface face has no
  italic); a row's hover is its outline (egui paints the outline around it); Esc in the box
  with the chooser open also takes the keyboard out of the box, as egui's box lets go of it.
- **The Interface size (#137):** the Word Study's Resource text (its Lexicon entries, the
  headword, the chooser's Lemmas and the occurrences' previews) is laid out at the Text size
  times the zoom, as egui's `zoom_factor` draws it, and the chooser's Lemma column is points
  times the zoom (`word_study::the_interface_size_scales_the_word_study_text`, new).
- **The Interface size over Word Info's Resource text (#137):** the word and the Lemma cards'
  Lemmas are laid out at the Text size times the zoom, as egui's `zoom_factor` draws them
  (`word_info_tab::the_interface_size_scales_word_infos_resource_text`, new). The Guides, the
  Factbook, the Cross-references Tool, Footnote popovers and reference previews are scaled too
  (each in its own section below).

### egui's scroll bar on the scrolled pages (#504)

`scroll_bar.rs`: the bar egui's `ScrollArea` draws, in the egui app's default
`ScrollStyle::floating()`, over every page scrolled by a `guide::PageScroll` (`PageScroll::bar`,
the scrolled content's last child): a Guide's page (the Passage, Exegetical and Topic Guides,
the Word Study and the Factbook) and its chooser's list (the Word Study's, the Topic Guide's,
the Factbook's), Word Info's page, the Atlas's place list, the Timeline's event list and the
Cross-references Tool's groups, each an egui `ScrollArea` there. Home, the Library, Settings and
the other GPUI pages still have none (#504 asked for these).
- **Look:** drawn over the content at the page's right edge, only while the content is taller
  than the page. Hidden while the pointer is away from the page (or a drag is under way); over
  the page (the bar's strip is over the page too, as egui's `is_hovering_outer_rect` is where
  the pointer is), 2 points wide, its handle in the ink at 60 % on the field colour at 40 %; over the
  bar's 10-point strip, or pressed, 10 points wide, the handle opaque on the track at 70 %,
  lapis while pressed (egui's `widgets.active` stroke); rounded at `radius::M`; the handle at
  least 12 points long. Widening and fading ease over the egui app's animation time
  (`motion::POPOVER`, egui's `animate_bool_responsive` with `cubic_out`), at once with Reduce
  motion; the bar's first showing grows in the same way. As egui's, the page's fade is not
  eased while the bar is hovered or pressed: it is held, so the pointer going from the bar
  back onto the page finds the handle at 60 % at once; and a fade starting after an idle
  frame moves one frame's time (egui's `predicted_dt`), not the whole pause. A fade on its
  way moves the time since its last frame, but at most a sixtieth of a second (egui moves it at
  most its `stable_dt`), so a bar not drawn for a while mid-fade (its Tab switched away) moves
  on by one frame when drawn again. Every size is in points, so the Interface size scales it.
- **Pointer:** the strip takes the pointer from the content under it whenever the content
  overflows, visible or not, as egui's bar does (`BlockMouseExceptScroll`: the wheel still
  scrolls the page). Pressing the handle grabs it where it was pressed; pressing the track moves
  the handle's middle there at once; the handle then follows the pointer anywhere until the
  button comes up (egui's `interact_pointer_pos`). The bar is not a Tab stop (egui senses click
  and drag, not focus); a screen reader sees a `ScrollBar` node while the content overflows,
  with no name, as egui's.
- **Frames:** the pointer coming onto or off the page, the strip or the handle redraws; frames
  are asked for only while the bar eases.
- **Intended differences:** egui hides the bar while any widget is dragged
  (`ctx.dragged_id()`); here only while a GPUI drag (a Tab, a section header, a Library row)
  is under way, so panning the Atlas's map with the pointer over the list shows the thin bar.
  A fade's frames slower than a sixtieth of a second move a sixtieth each, so on such frames it
  takes longer than egui's, whose `stable_dt` is the frame's own time (GPUI cannot tell a slow
  frame from one after a pause in drawing the bar).
- **Tests** (new; egui has no test of its bars): `tests/support/scroll_bar.rs`'s
  `behaves_as_eguis` (hidden, thin, wide, the handle dragged, the track pressed, dragged past
  the top, hidden again, no frames once idle; then, with motion, the handle at 60 % at once
  back on the page from the bar, and one frame into its fade in going onto the page from a bar
  the pointer came to from outside the page), run on each page by
  `atlas::the_atlas_place_list_has_eguis_scroll_bar`,
  `timeline::the_timeline_event_list_has_eguis_scroll_bar`,
  `cross_references::the_cross_references_groups_have_eguis_scroll_bar`,
  `guides::a_guides_page_has_eguis_scroll_bar`,
  `guides::the_factbook_chooser_has_eguis_scroll_bar`,
  `guides::the_topic_chooser_has_eguis_scroll_bar`,
  `word_study::the_chooser_has_eguis_scroll_bar` and
  `word_info_tab::the_word_info_page_has_eguis_scroll_bar`; what a bar drew is
  `scroll_bar::observed::bar`; the step's cap in `scroll_bar`'s unit test
  `a_moving_step_is_capped_at_a_frame`.
- **Scene:** `atlas-place-list-scroll-bar-light-2x` (the Atlas alone at Acts 13, the pointer on
  its list's bar; the egui gallery shows no bar, the pointer being away).

## The Passage, Exegetical and Topic Guides (#391)

**The Interface size (#137):** a Guide's Resource text (`Shell::guide_snippet`: Commentary
rows, Key words, Word by word, Lexicon summaries, Dictionary articles; and the one-line
previews of `one_line_preview`) is laid out at the Text size times the zoom, as egui's
`zoom_factor` draws it, and so are the rows it sets: Key words' and Word by word's row heights
and their Lemma and word columns (`size::LABEL_COLUMN_WIDE`, points times the zoom). A long
topic's subtopic rows are measured again at a new zoom (`RowPlaces`). Tests (new):
`guides::the_interface_size_scales_a_passage_guides_resource_text`,
`the_interface_size_scales_word_by_word`, `the_interface_size_scales_the_topic_guides_resource_text`
and `a_larger_interface_size_remeasures_topic_rows_out_of_view`.

The egui app's `shell/guide_tab.rs` (`passage_keyed_guide_body`, the Commentary rows, the
Collection chooser), `guide_words.rs`, `guide_parallels.rs`, `exegetical_guide.rs`,
`topic_guide_tab.rs` and `references.rs` (`reference_groups`, `preview`), drawn from the same
engine data on #390's Guide page (`guide.rs`): `passage_guide.rs`, `exegetical_guide.rs` and
`topic_guide.rs`. The Tabs draw with the Session at hand (`Shell::tool_content`).

- **The Passage Guide:** with no Passage, the hint and Show John 3:16-18. Then the Passage
  (Long style) and its sections:
  - **Commentaries:** a row per Commentary — its title and section reference, the section's
    heading and first three lines (Resource text) — a Link "Open <title> at <reference>"; hovering
    shows a popover with more of it (fourteen lines) and "Click to open this section ·
    Ctrl/Cmd-click opens a new Tab". A click opens the Commentary at the section (its open Tab,
    jumping unless it follows the Guide's Link set; else a new Tab in the Guide's Link set without
    moving it; Ctrl/Cmd: a new Tab). With Collections, the chooser over the rows (#153): a
    ComboBox naming the choice ("Every Resource" or a Collection) whose list opens under it with
    the keyboard on its first item (↑ ↓, Enter, Esc, a press outside); a Collection with nothing
    on the Passage says so, with Show every Resource.
  - **Cross-references:** grouped by source Verse (its reference in lapis), the top eight of
    each with Show all / Show less, each a Link with the ★ Bible's first line of it under it;
    hovering a link reads it in the reference popover (#381's, its first line the egui link's
    tooltip, "<set> · N votes"); a click moves the Guide's Link set there (the most recent Bible
    Tab when unlinked, a new ★ Bible Tab with Ctrl/Cmd: `Shell::reference_navigate`, shared with
    the Footnote links).
  - **Parallel passages (#212):** with several parts, "In all:" and every parallel first; each
    part's rows ("Beside <part>" when it is not the whole Passage), a link with the heading
    beside it and the ★ Bible's first line; a click compares it in Text Comparison
    (`compare.parallel`).
  - **Key words (#54):** rarest first, twelve with Show all N / Show fewer: the Lemma (Resource
    text), transliteration, Gloss and "1× · 4 in KJV", a Link "Word Study on G25" (its tooltip the
    part of speech and Gloss); a click moves the open Word Study there (Ctrl/Cmd: a new one); the
    function words left out under them.
  - **People & places (#54):** the name as the Passage gives it (a Link "Factbook: <usual
    name>", which runs `guide.factbook`; the Factbook's page since #392), the usual name, kind and
    region, the facts (each value list a Label, all of them on hover), "Mentioned in" for a range,
    and the Dictionary article links ("Easton: Abraham" opens Easton at the article, its open Tab
    or a new one).
- **The Exegetical Guide (#144):** the Passage, then Word by word (each Verse's reference in the
  Bible read, with "<Standard> in English Bibles" when it numbers it differently; a two-line row
  a word — the word as written, transliteration and Gloss; its Lemma in the accent colour, the
  Strong's number and Morphology — a Link "Word Study on G5485 (χάριν)" with the number, the
  Morphology and its code on hover), Lexicon summaries (Lemma, transliteration, the number and
  the Lexicon as links, "N× here", the summary; twelve with Show all) and Grammatical notes (the
  term, its kind, the explanation, the words that use it). A chapter's Word by word draws only
  the rows near the viewport, each keeping its place (egui #183), from where each Verse's rows
  were laid out the frame before, in the page's content (so a scroll since does not move it):
  the rows a row's worth past the viewport, and the rows out of view between two drawn as one
  box (#499). A frame whose viewport size or scroll offset is not the one its rows were chosen
  by (GPUI clamps the offset into shorter content while laying it out) asks for one more.
- **The Topic Guide (#148):** with no topic, the hint and Show Forgiveness. Text typed into the
  box shows the chooser (Looking up…, its error, "N topics for “…”. Choose one:", rows as Links
  "Topic Guide: <topic>"; no topic, or the missing-resource state with no Dictionary); Cancel or
  Esc goes back to the topic before, and the box shows the typed text meanwhile. The topic's
  title (the topical index's, else the headword), then Topical Bible entries (each index's entry
  with its link, the subtopics with their Passage links, "(from …)", see-links to other topics;
  a subtopic's toggle "Show the Passages' text here" shows the first eight Passages' first lines
  under it; twelve subtopics an entry with Show all N subtopics), Dictionary articles (the link
  and the start of the article), Key Passages ("cited N×" and the first line) and Search (hands
  the topic to the Search Tool's Library mode). A subtopic row out of view (a row's worth
  around the viewport aside) is a box of the height it was laid out at, as egui's
  `topic_rows` (#183, #499): `guide::RowPlaces` keeps each row's place in the page's content
  and its height, measured again at another width, Interface font or Interface size (egui's
  `forget_topic_row_heights`), focus ring width (High contrast's is heavier, and a link's box
  with it) and for another topic; a row not measured yet is built. A frame whose viewport size
  or scroll offset is not the one it chose its rows by (Show fewer at the end of the list: GPUI
  clamps the offset while laying out) asks for one more. A link's hover popup whose row the last
  frame did not build is closed (it never hears the pointer leave). Of a page's controls only
  the one that had the keyboard as the frame began notes where it is drawn for
  `PageScroll::follow` (#499: a canvas under each of hundreds of links cost a tenth of the
  frame), and Resource text out of the page's view is laid out but its glyphs are not painted.
- **Resource text:** headings, excerpts, Lemmas, words and articles are laid out by the layout
  workers (`Shell::guide_snippet`, #390's `Shell::snippet`) and painted with `paint_glyph`. A
  row's one-line preview of a Passage is read from the ★ Bible on a worker
  (`references::PassagePreviews`, the egui `References::previews`: a cache miss only submits the
  read, so no frame reads a Resource; frames are asked for until it comes), then laid out the
  same way; with no Bible, "Add a Bible to your library to see previews."; a failed read, "The
  preview could not be read." with the error on hover. Retry forgets the failed previews too. A
  hover popover's Passage is read once per link hovered, as a reference in the text is (#381);
  since #468 on a worker too (`PassagePreviews`), as egui's.
- **Jobs:** the sections are the engine's Guide jobs: the tick's one poll applies them
  (`Shell::poll_jobs`; a floating window's deferred poll), never a second.
- **Text fields:** the Passage and topic box is the Tab header's box, made with the window that
  shows the Tab (a floated Guide's in its own window, #388); the Guides add no field of their own.
- **Keyboard:** every row, link, toggle and button is in the Tab order and runs with Enter or
  Space; the page scrolls with the page keys and keeps the focused control in view (#390's
  `PageScroll`). A control pressed from the keyboard that shows another Tab takes the keyboard
  to that Tab's tab (the keyboard-follow difference below).
- **Intended differences:** a Passage link's egui tooltip is the first line of its preview
  popover, not a second tooltip beside it; the subtopic toggle is a compact icon button named for
  what it does (egui's small button has the chevron only); transliterations and "see" are upright
  (no italic face); a row's hover is its outline; the Collection chooser's list is a menu under
  its button (egui's ComboBox popup); Abram's name is a lapis link (egui's a lapis `.strong()`
  label that senses clicks; regular, as egui's, since #452).
  - **Rows near the view.** egui builds only the Topic Guide subtopic rows and Word by word rows
    its clip shows; GPUI also builds those a row's worth (`size::ROW_TRIPLE`) past the view, so
    Tab usually finds the next row's control built (`guide::row_margin`). Like egui's, a row
    further out is not built: it is no Tab stop and not in AccessKit until scrolled near.
  - **Keyboard-follow.** egui's shortcuts act on the focused Tab wherever its widget focus is;
    GPUI's act on the Tab the keyboard is in (#386). So that Ctrl+W, Ctrl+Tab and the rest reach
    the Tab egui's would, a control pressed from the keyboard (Enter, Space) that focuses another
    Tab takes the keyboard to that Tab's tab (`Effect::KeyboardToTab`), and a topic chosen in
    the Topic Guide's chooser or by a subtopic's "see" link to the Guide's own tab (the page,
    and the pressed control with it, is replaced). Shortcut targeting then matches egui's; Tab
    order does not: on a Guide's page egui leaves its focus on the pressed control, so Tab goes
    on from the Guide, where GPUI's goes on from the new Tab's tab; from the Command box egui
    drops its focus (`surrender_focus`), where GPUI's keyboard goes to the new Tab's tab. It
    covers:
    - every Guide control (`Shell::page_click`): a word's or Key word's Word Study, a
      Commentary row, a Passage link that focuses a Bible Tab, a Parallel passage (to its Text
      Comparison's tab, #393), a Dictionary article, a Factbook link, the Topic Guide's Search;
    - the Factbook's links and rows, the Atlas's Factbook › and a Timeline entry or list link
      (#392);
    - every `missing.rs` offer (`missing::run_later`: Get Resources, Add the Starter library…,
      Import a file…), wherever it shows: the Passage, Exegetical and Topic Guides' empty
      sections and chooser, the Word Study's empty sections and chooser (#390) and the
      interlinear lines' hint (#382), which before #391 left the keyboard where it was;
    - the Command box (#387): a command that focuses another Tab. The box's window's keyboard
      leaves the box first (back where Ctrl+L found it, or nowhere), so when that Tab is in a
      floating window, which takes the keyboard there, the main window shows no dropdown and
      what is typed there next does not go into the box.
    Other surfaces that open a Tab still leave the keyboard where it was, as before: the Starter
    library's and Get Resources' rows, Home's places, Favorites and History (#397), a Reading
    plan's Passages (#397), the Library's rows, the Launcher panes and the Notes Tool's cards
    and their links (#395).
  - **Previews near the viewport.** A row's one-line preview is read when the row was drawn
    within a viewport's height of the page's viewport in the last frame (egui reads only the
    rows its clip shows); a row's first frame shows its faint bar, and a row that moved, or
    whose viewport changed since the last frame, asks for one more (Word by word's rows, and
    the rows `guide::RowPlaces` keeps, when their place in the content, their viewport's size
    or the scroll offset their rows were chosen by changed).
    Past 256 kept previews, those the last frame did not ask for are forgotten
    (`PassagePreviews::begin_frame`, after the frame's job poll).
  - **Word by word's first frame** draws 40 rows in all before any Verse is laid out; then
    only the rows near the viewport (egui knows its row heights at once).
- **Tests** (`tests/gpui/guides.rs`, by the egui names):
  - **Ported** from `guide_tests.rs`: `sections_appear_as_they_finish_without_blocking_frames`,
    `with_no_commentaries_in_the_library_the_section_shows_its_hint`,
    `arrangement_changes_apply_to_every_passage_guide_and_persist_across_restarts`,
    `clicks_follow_the_navigation_rules`, `the_guide_box_takes_a_passage_range`,
    `key_words_lead_with_rare_words_and_a_click_opens_a_word_study`,
    `gen_12_1_lists_abram_and_its_link_opens_eastons_abraham`,
    `the_exegetical_guide_lists_john_3_16_word_by_word_and_a_word_opens_its_word_study`,
    `the_exegetical_guide_at_english_ps_3_1_shows_tahots_ps_3_2`,
    `a_chapter_or_range_command_shows_its_later_verses`,
    `topic_guide_on_forgiveness_shows_naves_subtopics_and_a_passage_moves_the_link_set`,
    `the_reference_box_shows_a_guides_whole_range_and_enter_keeps_it`,
    `parallel_passages_list_the_baptism_and_a_click_compares_it` (with the Text Comparison's
    page, #393); from
    `missing_resource_tests.rs`: `every_passage_guide_section_empty_state_has_a_working_action`,
    `untagged_bibles_still_offer_the_starter_library_for_key_words_and_forms`,
    `a_strongs_only_greek_bible_still_offers_the_starter_library_for_forms`,
    `word_study_g26_with_an_empty_library_gets_a_lexicon_in_one_more_click_and_refreshes`,
    `word_study_g26_adds_the_starter_library_in_one_more_click_and_refreshes`; from
    `a11y_audit_tests.rs`: `keyboard_only_exegetical_guide`, `keyboard_only_topic_guide` (egui's
    steps as written), `keyboard_only_missing_resource_buttons`; the Guide half of
    `collections_tests.rs::a_rows_collections_submenu_adds_by_hand_and_the_guide_filters_commentaries`
    (its Library half is in `tests/gpui/library.rs`).
  - **Whole since #392:** `abram_opens_his_factbook_and_the_john_chooser_lists_the_johns`,
    partial in #391.
  - **Moved to the audit (#398):** the Guides' part of
    `every_tab_kind_names_its_interactive_nodes` (the three Guides, the Factbook, the Atlas and
    the Timeline, with resources and with an empty Library, each also with no Key, which egui's
    does not open) is in `tests/gpui/a11y_audit.rs`'s, over every Tab kind.
  - **Adapted:** `an_unlinked_guides_reference_moves_the_most_recent_bible_tab` goes through
    link clicks, and the sample Bible has only John 3:16-17, so each click goes 3:16 → 3:17
    with `tab.go` back to 3:16 between them: the 3:17 → 3:16 step itself is not clicked (the
    #391 review's N6). The keyboard tests wait for the sections (`until`) where egui's settle.
  - **Not ported:** `the_cross_references_tool_offers_the_starter_library_and_refreshes` (the
    Cross-references Tool's, ported with it in #468); the tests' screenshot steps (`UPDATE_PREVIEWS`) are
    the scenes. The Factbook and Atlas tests listed here before are #392's (below).
  - **The Page tone (#453):** `page_tone_tests.rs::every_guide_is_on_the_page_tone_its_snippets_are_on`
    is in `tests/gpui/page_tone.rs`, by that name, for every Guide (the Word Study, the
    Passage, Exegetical and Topic Guides and the Factbook), each opened in a Panel of its own
    after Reset Layout, in Light with Page tone Auto (Paper), Dark with Auto (Dark) and Light
    with Sepia, as egui's: the largest fill in the Guide's Panel (its page, `guide_frame`) is
    the tone's page, no other tone's page is painted on it (the Resource snippets' pages are
    the Guide's), and the Passage and Exegetical Guides' Resource text is in the tone's ink. It
    reads what the frame painted as the contrast audit does (`support::paint`: a headless
    context with a recording renderer, Linux and macOS), and the Panel's bounds from
    `PanelMotion::drawn` (egui's tile rect). Its screenshot step (`UPDATE_PREVIEWS`) is not
    ported. `page_tone_tests.rs`' other two Guide tests,
    `a_guide_keeps_the_field_when_the_page_tone_is_not_the_themes` and
    `the_chrome_text_reads_on_the_page_tones_of_its_own_ground`, are not ported yet.
- **Scenes** (`tests/rendering.rs`, `GUIDES`, beside the gallery's frames of the same names):
  `tab-passage-guide`, `passage-guide-empty`, `-loading`, `-error`, `tab-exegetical-guide`,
  `exegetical-guide-empty`, `-loading`, `-error`, `tab-topic-guide`, `topic-guide-empty`,
  `-loading`, `-error`, `guide-collection-chooser`, `front-page-exegetical-guide` and
  `passage-guide-in-a-side-panel`, each `-light-2x` (`text-comparison-beside-a-passage-guide`
  is the Text Comparison's, #393). `guides-pane` is the chrome's (#478). The gallery draws
  `front-page-bible-commentary-and-word-study` in a scene of its own over egui's front page
  library (#483).
  - **New:** `the_topic_chooser_goes_back_with_cancel_or_esc`,
    `a_floated_passage_guide_takes_its_box_and_gets_its_sections_in_its_window`,
    `a_long_word_by_word_draws_only_the_rows_near_the_viewport`,
    `a_long_word_by_words_first_frame_draws_a_few_rows`,
    `a_long_topic_shown_in_full_draws_only_the_subtopic_rows_near_the_viewport` (#499);
    #499's review:
    `show_fewer_at_a_long_topics_end_builds_the_subtopic_rows_it_brings_into_view`,
    `a_taller_window_builds_the_subtopic_rows_it_brings_into_view`,
    `a_high_contrast_theme_remeasures_topic_rows_out_of_view`,
    `a_subtopic_links_popup_does_not_come_back_with_its_row`,
    `a_long_word_by_words_rows_keep_their_place_as_the_rows_above_leave_the_view`,
    `collapsing_the_sections_under_a_long_word_by_word_builds_the_rows_it_brings_into_view`
    (with the taller window's, it reads `guide::observed::take_rechosen`: the frames asked
    for because rows were chosen by another viewport size or offset);
    `a_chapter_passage_guide_with_many_previews_settles` (and
    `references::tests::more_previews_than_kept_are_each_read_once`,
    `references::tests::previews_not_asked_for_are_dropped_past_the_kept_count`),
    `a_word_pressed_from_the_keyboard_takes_it_to_the_word_study_already_focused`; in
    `tests/gpui/chrome.rs`, `a_command_box_command_that_shows_another_tab_takes_the_keyboard_there`;
    in `tests/gpui/floating_windows.rs`,
    `a_command_box_command_that_focuses_a_floating_tab_leaves_the_command_box`; in
    `tests/gpui/favorites.rs` (with #397), `a_passage_guides_tab_menu_has_its_sections_then_add_to_favorites_folder`
    (the ⋯ menu's Guide items, then Add to Favorites folder, in egui's order, and the ☆).

## The Factbook, the Atlas and the Timeline (#392)

**The Interface size (#137):** the Factbook's Resource text (its Dictionary articles) is laid
out at the Text size times the zoom, as egui's `zoom_factor` draws it
(`guides::the_interface_size_scales_the_factbooks_resource_text`, new).

The egui app's `shell/factbook_tab.rs`, `shell/atlas_tab.rs` and `shell/timeline_tab.rs`,
drawn from the same engine data (`obs_engine::factbook`, `atlas`, `base_map`, `timeline`):
`factbook.rs` (on the Guide page of `guide.rs`), `map.rs`, `atlas.rs`, `timeline.rs` and
`tool_queries.rs`. The Tabs draw with the Session at hand (`Shell::tool_content`).

- **The Factbook (#149):** with no person or place, the hint and Show Abraham. A name typed into
  the box shows the chooser: "“John”" (Cancel and Esc go back to the person or place shown
  before), Looking up…, its error, "N people and places called “…”. Choose one:" (or whose
  names start with it), each a row — the title (`John (son of Zebedee)`) in lapis, "also
  called …", the details under it — a Link "Factbook: <title>" (a click shows it here,
  Ctrl/Cmd-click in a new Factbook); none: "No person or place is called …", or with no People &
  places index the missing-resource state. The People & places directory is loaded on the
  Session's job queue (`Session::people_directory`), so a chooser opened first thing loads it
  by itself. Then the header (the name, what tells it apart, kind, region, where the Bible
  names it; Loading <name>…, or its error with Retry and Details) and the Guide's sections:
  - **Summary:** Also called, Name means "…" with its Dictionary's link ("— Hitchcock"), and the
    family (Father, Siblings, Partners…), each relative a link to their Factbook ("Name (?)"
    where the source is unsure; plain text when the directory has no Factbook for them), the
    comma right after its name (#261).
  - **Map (#150):** the map of `map.rs`, 240 points tall: a place at every location it may have
    had, fitted to them (0.25° at the least, so they spread apart, #304), each "<location> ·
    <confidence>" under it; a person's places with the land around them (7°), each a link
    "<place> · <location> · <confidence>" to its Factbook, as a click on its marker is.
  - **Key Passages:** by Bible book ("Genesis · 94"), each Passage a link in its book's numbering
    without the book ("12:1"); forty with Show all N / Show fewer (kept from one person or
    place to the next, as egui's Factbook keeps `guide_expanded`); a click moves the Link set
    there (the most recent Bible Tab when unlinked, `Shell::reference_navigate`).
  - **Dictionary articles:** the Topic Guide's section (#391), shared as egui shares it.
  - **Related people and places:** chooser-like rows with how they relate, twelve with Show all.
  - The header box shows the chooser's text, else the entity's name (from the directory when it
    is loaded: `DirectoryCache::current` never reads a file), as egui's `location_text`.
- **The map (`map.rs`, #150):** the built-in base map, its land and lakes as GPUI path triangles
  from the engine's meshes and its coasts, shores and rivers (rivers by rank as the view zooms)
  as thin quads per segment, in the egui map colours (`tokens::MAP_LIGHT`, `MAP_DARK`);
  triangles and segments wholly off the map are left out, and so are lines whose box misses the
  view. Markers: filled for high confidence, half-filled for medium, hollow for low; larger
  where the Tab's Verse names the place; ringed in gilt when picked, drawn last. Labels: each
  where it covers no label already placed and, where it can, no marker (#301, #304), on a halo;
  one that fits nowhere is left out. The pointer on a marker shows its tooltip (the place, the
  location and how sure, "N of M possible locations", the Verses, "Click for its Factbook");
  a click opens its Factbook (Ctrl/Cmd: a new one). It is laid out in its canvas's prepaint
  with its own bounds, and asks for no frame.
- **The Atlas (#150):** with no Passage, the hint and Show Acts 13 (at the top left, as egui's,
  since #468); with no People & places
  index, the missing-resource state (`Session::atlas_empty_state`); Finding the places of …,
  or its error with Retry and Details. Then: the search box ("Find a place…", named "Find a
  place on the map"), Zoom out, Zoom in, Fit (every place of the Passage again) and "Acts 13 ·
  12 places[, N without a location]", beside the controls where it fits, else on a row of its
  own under them, cut short with "…" (the whole text its tooltip) only when even that row is
  too narrow (egui's `toolbar_summary`, `atlas::toolbar_summary`, as the Timeline's); what is
  typed lists up to eight places on the map
  (`Session::atlas_search`; Looking up places…, its error, "No place called … is on the map"),
  and one picked is ringed and centred. The map takes the rest, the place list beside it (220
  points) when the Tab is 2.4 times that wide, else under it (the map 62 % of the room, at least
  240 points): each located place's name (picks it on the map, centred; again: unpicks it) and
  Factbook ›, where it was and how sure, and the Verses that name it; then "Not on the map
  (location unknown)". Another Passage's list starts at its top; back at one shown before, its
  list is where it was left, as egui's (its list's scroll area is salted with the Passage,
  `("atlas-places", tab, passage)`; `guide::PassageScroll`, as the Cross-references Tool's,
  #468). Every place in the list is built, in view or out, as egui's (a screen reader and Tab
  reach each one; #499's review). A press is a drag once the pointer has gone past 6 points
  (`reading::CLICK_SLOP`, egui's `max_click_dist`: a shorter press is a click) or off the map
  (no click can come then, egui's `click_and_drag` decision), and pans by the movement from
  then on (egui's `drag_delta`: the map lags the pointer by the first points, as egui's), and
  keeps panning past the map's edge; the wheel (the same at every Scroll speed, #293) and a pinch zoom about the pointer; a
  double-click zooms in. The map is fitted to the Passage's places
  when the Passage changes, when Fit is pressed and, until the user moves it, when its size
  does.
- **The Timeline (#185):** Reading the Timeline…, or its error; with no index that has events,
  the missing-resource state. Then Earlier, Later (a third of the axis), Zoom out, Zoom in,
  Fit (the whole Timeline), Passage (with a focus: back to it) and what the Passage brings out
  ("1 Kings 6 · 2 events", "… · no event on the Timeline", or "Enter a Bible reference or join a
  Link set to bring its events out"). The axis: year ticks; the Eras' band, alternately lapis
  and verdigris, stronger for the Passage's, shading the axis under them; up to three rows of
  Lifespans, then rows of Events, each entry in the first row where its bar or diamond and its
  label fit, emphasised ones first; the focus ringed in gilt; entries with no room counted in
  "+N" chips (#304) whose menu lists them ("title · dates", opening as the entry; it closes
  when its chip is no longer drawn or the keyboard leaves it). Drag (following the pointer
  past the axis's edge; one past 6 points clicks no entry, as egui's) and a
  sideways swipe pan, the wheel and a pinch zoom. Each Era, Lifespan and Event on the axis is a
  button named "Era: Patriarchs, 1996–1635 BC" with its tooltip: an Event opens its Passage, a
  Lifespan its person's Factbook (or says they are in no index), an Era fits the view to it.
  Under the axis, "In 1 Kings 6" and the Passage's events (the title shows it on the axis; its
  Passages; its people's Factbooks), then "Dates as … gives them".
- **Jobs and frames:** the Factbook's directory and sections are the Session's jobs, applied by
  the tick's one poll (`Shell::poll_jobs`, a floating window's deferred poll), never a second.
  The Atlas's places and the Timeline are read as egui reads them, on a queue of their own
  (`ToolQueries`, the egui `References::places` and `timeline`: a worker thread when the
  Session's jobs run on threads, else the tests' inline queue, one read an ask), kept until the
  library changes (checked once a frame after the poll) or, failed, until Retry; while one is
  read the Tab asks for frames, and once it is read none. Moving the map or the axis draws only
  the frames GPUI schedules for the change; the Timeline's axis and the Atlas's map-and-list
  split are laid out for the room measured in the last frame (a new size asks for one frame
  more). `ToolQueries::hold` (tests and the gallery) holds an inline queue only, where egui's
  `hold` makes a threaded one inline; every caller's queue is inline.
- **Text fields:** the Atlas's search box is made in the window that shows the Tab
  (`favorites::field_in`, #388): floated, the Tab's box is made again there with what was
  typed. The Factbook's name is typed into the Tab header's box, made with its window.
- **Keyboard:** every control is in the Tab order: the Factbook's links and rows, the maps (as
  egui's focusable map: named "Map of Acts 13: Antioch, …" in the Atlas, "Map: …" in the
  Factbook, ringed in lapis inside their edge while they have the keyboard, with no key of
  their own), the Atlas's controls and its list's names and Factbook ›, the Timeline's
  controls, each entry and chip on the axis (the keyboard stays on an entry as the view moves)
  and the list's links. A chip's menu takes the keyboard on its first item (↑ ↓, Enter, Esc
  back to the chip, a press outside). A control pressed from the keyboard that focuses another Tab takes the keyboard to
  its tab (#391's keyboard-follow: a Factbook link or row opening a new Factbook, the Atlas's
  Factbook ›, a Timeline entry or list link); a Factbook link that shows another person in the
  same Tab takes it to the Factbook's own tab, as the Topic Guide's chooser does.
- **Per-Tab state:** a Workspace rebuilt (a Layout or the Last session restored) starts every
  Tab's page afresh, as egui's `rebuild` makes each `TabUi` again: the Atlas's map, search and
  list places,
  the Timeline's view, and the Guide pages (`Shell::tab_pages`: what is expanded, the
  Factbook's Map, and since #392 the Word Study's and #391's Guides' too, which before kept a
  reused Tab id's page). A Resource replaced keeps them, as egui's; the places and the Timeline
  are read again when the library changes.
- **Intended differences:**
  - A Timeline entry's or chip's tooltip shows where the pointer rested when it came (GPUI
    places every tooltip at the pointer then); egui's `on_hover_text_at_pointer` follows the
    pointer as it moves over the entry.
  - A marker's tooltip shows at the pointer from the next frame (egui's in the same frame);
    lines are drawn a quad a segment, with no joins (hairlines: not visible at 1 point).
  - The Atlas's map-and-list split and the Timeline's axis follow a new size one frame later
    (egui lays them out for the room it has in the same frame).
  - A chip's menu opens under the chip, inside the window (egui's popup may open above it).
  - A focused map's ring is drawn inside its edge, square, and shows only when the keyboard
    brought it there (`focus_width` lapis, painted by the map's canvas: the parents clip
    anything outside the map). egui's `focus_ring` (shell.rs) draws it outside, 1 point out,
    radius S, on the Foreground layer whenever the map has focus; egui never focuses a map
    on a click, so its ring too shows only from the keyboard, where a GPUI click focuses the
    map and the ring stays hidden.
  - A Guide section's empty-state controls are named with their section too (the Factbook's
    sections can share one message).
- **Matches egui (not a difference):** egui's "strong" text is lapis in its regular weight
  (`RichText::strong` only sets `strong_text_color`, egui's `widgets.active` lapis; egui bolds
  nothing), and so it is here: a chooser row's title, a place's name in the list, the
  Timeline's list titles. Since #452 #390's and #391's pages draw theirs so too, where they
  were bold: the Topic Guide's chooser rows, article titles and first-level subtopic labels;
  the Passage Guide's Commentary titles and popovers, cross-reference headings, "In all:" and
  people's names; the Word Study's chooser numbers, Lexicon titles, "Form: …", Occurrences'
  Verses and the chosen form; the Exegetical Guide's Verses and grammar terms; Word Info's
  Strong's numbers and PARTS; and a reference popover's part names (egui's `ui.strong`, lapis;
  the Guides' links and the reading pane share it). The bundled interface face (Ubuntu Light)
  has no bold, so a bold weight asked of it drew the same face: the difference showed with an
  interface font that has one (#138). `tests/gpui/strong_text.rs` draws the Guides, a
  popover and Word Info in Gentium Plus and finds no bold glyph but the titles'.
  The Passage Guide's Key-word and the Exegetical Guide's word tooltips are egui's
  `on_hover_ui` lines (`components::TipLine`, `WithTip::with_tip_lines`): the Strong's number
  heading them `.strong()`, lapis; the Gloss or Morphology in the ink, both in egui's Body
  size (`text::BODY`); "Code: …" and the click hint muted and small (`hint_text`,
  `text::SMALL`); egui's item spacing (`space::S`) between the lines
  (`word_tooltips_head_with_egui_strong_text`). A one-line tooltip (`components::tooltip`) is
  still small throughout, where egui's `on_hover_text` is in the Body size: outside #452.
  Other surfaces' egui `.strong()` texts (the Library, Get Resources, Settings, the Notes
  Tool…) are outside #452.
- **Scroll bars (#504):** the Atlas's place list and the Timeline's event list show egui's
  scroll bar (`scroll_bar.rs`, under Word Info and the Word Study Guide).
- **Tests** (`tests/gpui/atlas.rs`, `tests/gpui/timeline.rs`, `tests/gpui/guides.rs`,
  `tests/gpui/pane_states.rs`; the driver in `tests/support/people.rs`; what a map drew is read
  from `Shell::atlas_ui` and `Shell::factbook_map`, its labels being painted):
  - **Ported** from `atlas_tests.rs`, all of them:
    `acts_13_shows_the_first_journey_and_a_place_opens_its_factbook`,
    `a_picked_place_sharing_a_spot_is_the_one_clicked`,
    `the_search_box_finds_a_place_and_shows_it`,
    `the_atlas_follows_its_link_sets_bible_to_another_chapter`,
    `the_wheel_zooms_the_map_the_same_at_every_scroll_speed`,
    `a_places_factbook_map_fits_its_several_locations`,
    `jerusalems_factbook_map_fits_its_four_locations` (drawn in a window of its own, as egui's
    draws `map_canvas` into a bare context); from `timeline_tests.rs`, all of them:
    `opening_1_kings_6_emphasises_the_temple_and_clicks_open_factbooks_and_passages`,
    `the_patriarchs_kingdom_and_exile_eras_show_with_davids_life`,
    `the_whole_timeline_opens_without_a_passage_and_says_when_it_has_no_events`,
    `fit_shows_the_whole_timeline_across_the_whole_axis`,
    `the_wheel_zooms_the_timeline_the_same_at_every_scroll_speed`,
    `crowded_entries_are_counted_in_chips_not_piled_up`,
    `a_chips_menu_lists_its_events_and_opens_one`; from `narrow_panels_tests.rs`:
    `an_atlas_in_a_side_panel_keeps_labels_clear_of_markers`,
    `a_timeline_in_a_side_panel_shows_its_whole_summary`,
    `a_timeline_in_a_wide_panel_keeps_its_summary_beside_the_controls`; from `guide_tests.rs`:
    `abram_opens_his_factbook_and_the_john_chooser_lists_the_johns` (whole now),
    `a_cold_factbook_chooser_loads_the_directory_by_itself` (on threads: the directory loading,
    frames asked for, at most one poll a frame, none once loaded); from
    `missing_resource_tests.rs`: `every_factbook_section_and_its_chooser_have_a_working_action`,
    `factbook_dictionary_articles_without_tipnr_offer_tipnr_and_refresh`,
    `the_atlas_without_a_people_and_places_index_offers_the_starter_library`; the Factbook and
    `factbook_tab.rs` unit
    tests `the_chooser_heading_tells_exact_names_from_longer_ones` and
    `in_book_drops_the_whole_book_abbreviation` (`src/factbook.rs`).
  - **In the audit (#398):** `a11y_audit_tests.rs`' `keyboard_only_factbook` and
    `keyboard_only_timeline`, and the Factbook, Atlas and Timeline parts of
    `every_tab_kind_names_its_interactive_nodes` (both passes, and each with no Key) and of
    `every_surface_meets_wcag_aa_contrast_in_every_theme_and_page_tone`, are in
    `tests/gpui/a11y_audit.rs` (Accessibility parity).
  - **Partial:** from `pane_states_tests.rs`, their parts of
    `error_states_hide_the_error_until_details_and_retry_asks_again`,
    `empty_states_offer_a_button_that_fills_the_tab` ("Atlas: empty") and
    `no_tab_is_blank_in_an_empty_library` (`tests/gpui/pane_states.rs`, `people_states`).
  - **Adapted:** `keyboard_only_factbook` (in the audit) has egui's steps since #478 (Tab to
    the Guides pane's Factbook box, the name, Enter; Terah's link, Ctrl+W). The map tests read
    the labels and markers the map drew (`MapDrawn`) where egui's read its painted shapes. The
    narrow-Panel ones look for any text drawn past the Panel's edge (`spills`: past the map
    and list, or the axis, which fill it) as egui's `check` does, and for text cut with "…"
    as egui's `elided` does (any label egui truncates): in the Timeline any text of its Tab,
    the summary and the axis's labels (egui cuts both, `toolbar_summary` and
    `components::elided`); in the Atlas the summary only, the one text egui's Atlas cuts.
  - **Not ported:** `comma_list_puts_each_comma_right_after_its_item` (egui's painter; the
    comma here is a text right after its name in one row item); the tests' screenshot steps
    (`UPDATE_PREVIEWS`) are the scenes. The
    egui context-menu, text-size
    and other narrow-Panel tests have no Factbook, Atlas or Timeline part.
  - **The Page tone (#453):** the Factbook part of
    `page_tone_tests.rs::every_guide_is_on_the_page_tone_its_snippets_are_on` is in
    `tests/gpui/page_tone.rs`, with every Guide's (#391's section).
  - **New:** `the_factbook_chooser_goes_back_with_cancel_or_esc`;
    `the_atlas_asks_for_no_frames_once_idle_after_zoom_and_pan` and
    `the_timeline_asks_for_no_frames_once_idle_after_zoom_and_pan` (only the frames GPUI
    schedules, after the wheel, a drag and a button);
    `a_chips_menu_takes_the_keyboard_and_esc_gives_it_back`;
    `an_atlas_search_typed_then_floated_finds_places_in_its_window` and
    `a_floated_timeline_draws_its_axis_and_opens_a_factbook_in_its_window` (#388; the Atlas one
    also checks one `job_polls()` a tick with both windows drawing, as #391's does);
    `a_restored_layouts_atlas_starts_afresh`;
    `going_back_to_a_passage_scrolls_the_atlas_list_back` (#468's review, N2);
    `the_atlas_list_builds_every_place_in_view_or_out` (#499's review);
    `the_atlas_and_factbook_maps_are_tab_stops_named_for_their_places`;
    `a_summary_too_long_for_its_row_is_cut_short`;
    `a_drag_from_an_era_or_a_bar_pans_and_clicks_nothing`, `a_drag_from_a_chip_opens_no_menu` and
    `a_jittery_click_opens_a_place_and_a_drag_pans_past_the_maps_edge` (no click after a drag,
    egui's `max_click_dist`; the drag past the edge);
    `a_drag_pans_the_map_only_by_its_movement_past_the_click_distance` (egui's `drag_delta`;
    a press leaving the map is a drag at once);
    `the_factbook_keeps_show_all_from_one_person_to_the_next`;
    `tab_out_of_a_chips_menu_closes_it`; `tests/gpui/tokens.rs` checks the new `chart` tokens
    and the map colours against egui's.
- **Scenes** (`tests/rendering.rs`, `PEOPLE`, the gallery's Library: the fixtures, Nave's and
  Theographic's events), beside the egui gallery's frames of the same names, each `-light-2x`:
  `tab-factbook` (the gallery's Library has no John: "No person or place is called"),
  `factbook-empty`, `-loading`, `-error`, `factbook-map-a-place-s-several-locations`,
  `tab-atlas` (no geocoding: "Acts 13 · 0 places"), `atlas-empty`,
  `atlas-nothing-in-the-library`, `atlas-loading`, `atlas-error`, `atlas-in-a-side-panel`,
  `front-page-atlas` (1000×625), `tab-timeline`, `timeline-loading`, `timeline-error`,
  `timeline-nothing-in-the-library`, `timeline-in-a-side-panel`, `timeline-crowded-1-kings-6`,
  `timeline-crowded-in-the-right-panel`, `timeline-crowded-whole`, `timeline-a-chip-s-menu`
  and `front-page-timeline` (1000×625); the Dark and High contrast Looks of each Tab:
  `tab-factbook-dark-2x`, `tab-factbook-high-contrast-2x`, `tab-atlas-dark-2x`,
  `tab-atlas-high-contrast-2x`, `tab-timeline-dark-2x`, `tab-timeline-high-contrast-2x`; and
  `factbook-abraham` and `factbook-john-chooser` (the egui guide tests' previews of those
  names) and `timeline-empty` (the whole Timeline with no Passage), which the gallery lacks.

## The Cross-references Tool (#468)

**The Interface size (#137):** the Tool's one-line previews and a target's popover (the
reference preview, `Shell::preview_popover`) are laid out at the Text size times the zoom, as
egui's `zoom_factor` draws them
(`cross_references::the_interface_size_scales_the_tools_previews_and_a_targets_popover`, new).

The egui app's `references.rs` (`cross_references_body`, sharing `reference_groups` and
`preview` with the Passage Guide), drawn from the same engine data
(`obs_engine::cross_references::library_references`): `cross_references.rs`, which draws the
groups with the Passage Guide's Cross-references section (#391's `Shell::reference_groups`,
`passage_guide.rs`). The Tab draws with the Session at hand (`Shell::tool_content`).

- **States:** with no Passage, the hint "Enter a Bible reference (John 3:16) in the box above,
  or put this Tool in a Bible's Link set to follow it." and Show John 3:16 (`tab.go` Jn 3:16),
  at the top left of its body, the Button under the text at its left, as egui's
  `components::empty_state` (`atlas::tool_hint`, the Atlas's too; since the #468 review's N4,
  before which it was centred and lower, as GPUI's other empty states were until #472);
  while the groups are read, Loading Cross-references…; their error, "Cross-references could
  not be loaded." with Retry and Details (#223); none for the Passage, the missing-resource
  state of the Cross-references section (`Session::guide_empty_state`, #135: "None in your
  library. Add a Cross-reference set to see related Passages." with Add the Starter library…
  and Import a file…, or "None in your library: …" when the Library has a set). Each on the
  Panel's ground with no inset, as egui's Tool body (and the Atlas's).
- **The groups:** by source Verse (its reference in lapis), the top eight targets of each with
  Show all / Show less, each a Link named for its Passage, its text flush with the heading as
  egui's link is (`guide::link_inset`: the link's padding and focus ring's room drawn left of
  it, since the #468 review's N5; the Passage Guide's Cross-references too), with the ★
  Bible's first line under it (on the Page tone, as egui's snippet); scrolled by the wheel and the page keys, the
  focused control kept in view (#390's `PageScroll`).
- **The Link set:** the Tool follows its Link set as every Tab does (the box above, a Bible
  moved, a Guide's link); a click on a target moves the Tool's Link set there (the Bible
  follows); unlinked, the most recent Bible Tab goes there; Ctrl/Cmd-click opens the ★ Bible in
  a new Tab in the Tool's Link set, at the target once its Verse map is read
  (`Shell::reference_navigate`, shared with the Guides and the Footnotes). Another Passage
  starts Show all again (egui's `reference_at`; `TabPage::show_key`) and its list at the top;
  back at a Passage shown before, its list is where it was left (egui's scroll area is salted
  with the Passage and keeps its place for the session; `guide::PassageScroll`, given back
  once the rows' previews are in and the list is tall enough again; the frame after the rows
  reach the place only stops giving it back, so a scroll the user makes then is kept). A
  Workspace rebuilt forgets the places with the rest of the Tab's state.
- **Previews:** a row's one-line preview is read on a worker (#391's `PassagePreviews`, only
  the rows near the viewport) and laid out by the layout workers; with no Bible, "Add a Bible
  to your library to see previews."; a failed read, "The preview could not be read.", the
  error on hover. The pointer on a target shows its popover: "<set> · N votes" (egui's
  tooltip), then the target, the ★ Bible on a row of its own (the filled star and its
  abbreviation, as egui's `preview_body`; before #495 a suffix, "text (KJV)";
  `a_targets_popover_names_the_star_bible_above_its_text`) and its text; with no Bible, "Add a
  Bible to your library to see previews."; a failed read, "The preview could not be read." in
  the warn colour, the error on hover (egui's `preview_body`, never the raw error); cut short,
  "Preview shortened — click the reference to read" (egui's line: a click on a target goes
  there). Since #468 that popover's Passage is read on a worker too (`PassagePreviews`, as
  egui's `reference_popup` reads through its `previews` queue), a faint bar where the text goes
  until it is in, so no frame reads a Resource; asked each frame while the pointer rests
  there, it is read again when the library changes, as egui's `refresh` clears its previews
  (#468 review N3). This changes every Guide link's popover (the Passage Guide's
  Cross-references and Parallel passages, the Topic Guide's Passages), which #391 read on the
  UI thread once per link hovered. Reading-pane hovers also use `PassagePreviews` (#471), and
  Footnote popover links and Note card references since #495.
- **The right-click menu:** a Verse's Cross-references (`MenuAction::CrossReferences`, #381)
  opens the Tool at that Verse, from a reading pane, a Text Comparison block or a Search result
  row; a Cross-reference set's Resource Tab's Show John 3:16 opens it too (#383).
- **Jobs and frames:** the groups are read as egui reads them, on a queue of their own
  (#392's `ToolQueries`, the egui `References::groups`: a worker thread when the Session's jobs
  run on threads, else the tests' inline queue), kept until the library changes (checked once
  a frame after the tick's one job poll, so a Cross-reference set added fills the Tool in;
  each Resource's id, revision, content and file, as egui's `refresh` keys it, so a file moved
  is a change too: `tool_queries::LibraryKey`, the previews' as well) or,
  failed, until Retry (which forgets the failed previews too). While they are read the Tab
  asks for frames; once they and the previews are in, none. No job poll of its own.
- **Text fields:** none of its own: the Passage is typed into the Tab header's box, made with
  the window that shows the Tab (floated, in its own window, #388).
- **Keyboard and AccessKit:** each target is a Link named for its Passage, Show all / Show less
  a Button, the hint's Show John 3:16 and the states' Retry, Details and offers Buttons, the
  source Verse and the previews Labels; every control is in the Tab order and runs with Enter
  or Space. A target pressed from the keyboard that focuses a Bible Tab (unlinked) takes the
  keyboard to its tab (#391's keyboard-follow); linked, the keyboard stays on the Tool.
- **Per-Tab state:** a Workspace rebuilt (a Layout or the Last session restored) starts the
  Tool's page afresh (Show all), as egui's `rebuild` makes each `TabUi` again; a Resource
  replaced keeps it, as egui's; the groups are read again when the library changes.
- **Intended differences:** the popover's "<set> · N votes" is its first line,
  as the Guides' links' (#391's), not a second tooltip; a popover still being read shows a
  faint bar where egui's leaves the line blank until the text comes.
- **Scroll bar (#504):** the scrolled groups show egui's `ScrollArea` bar (`scroll_bar.rs`),
  as the Guides' pages do.
- **Tests** (`tests/gpui/cross_references.rs`; the missing-resource one in
  `tests/gpui/guides.rs`, the right-click menu's in `tests/gpui/context_menu.rs`):
  - **Ported** from `reference_tests.rs`:
    `cross_references_follow_john_3_16_ranked_snapshot_and_show_all`,
    `reference_new_tab_inherits_link_set_and_jumps_after_loading_verse_map`,
    `range_and_split_map_reference_popups_keep_one_preview_per_written_target` (a reference in
    the sample Bible's text, #381's hover popover; each revision its own library, where egui
    swaps them into the open one); the tests of a click on a reference in a Resource's text
    (#504), whose `setup` opens the Tool to watch its Link set:
    `scripture_ref_and_zero_width_xref_hover_draw_worker_previews` (its hover half since #471,
    its click half with #504: each reference clicked moves the Link set to its preview's
    target; the Bible put in Link set A first, as the egui `setup`'s default layout has it),
    `linked_lexicon_reference_click_moves_bible_without_moving_lexicon`,
    `descending_scripture_reference_click_keeps_first_written_target` (the Bible read with its
    Verse map through `Shell::set_resource_doc`, as egui's `docs.insert`) and
    `reference_clicks_preserve_standard_target_with_non_reversible_maps` (its existing-Tab half
    through `Shell::reference_navigate`, its new-Tab half a Ctrl/Cmd-click on the Tool's
    target); from
    `missing_resource_tests.rs`: `the_cross_references_tool_offers_the_starter_library_and_refreshes`;
    from `pane_states_tests.rs`: `an_unreadable_cross_reference_preview_says_so_plainly`.
  - **Partial:** from `pane_states_tests.rs`, the Tool's parts of
    `error_states_hide_the_error_until_details_and_retry_asks_again` ("Cross-references:
    loading" and "Cross-references: error", then the groups once let go),
    `empty_states_offer_a_button_that_fills_the_tab` ("Cross-references: empty") and
    `no_tab_is_blank_in_an_empty_library`; from `context_menu_tests.rs`, the Search half of
    `text_comparison_and_search_rows_offer_their_verse` (a Search row's Cross-references; its
    Text Comparison half is #393's). From `reference_tests.rs`,
    `a_pending_reference_click_does_not_move_a_restored_layout`: GPUI holds no click for its
    targets (they are resolved as it lands, above), so the test checks that the click moved
    the Bible at once and that the restored Layout stays where its snapshot put it; egui's
    held target cache (`TargetCache::held`) has no GPUI counterpart.
  - **In the audit (#398):** the Tool's parts of `every_tab_kind_names_its_interactive_nodes`
    and `every_surface_meets_wcag_aa_contrast_in_every_theme_and_page_tone` (Jn 3:16, with the
    Starter subset and with an empty Library) were in `tests/gpui/a11y_audit.rs` over the
    placeholder and now read the Tool; it is also opened there with no Key (its hint page),
    which egui's audit does not do (`UNKEYED`). egui's audit has no keyboard-only test of the
    Tool.
  - **Not ported:** from `reference_tests.rs`,
    `replacing_a_library_resource_leaves_a_worker_open_earlier_revision_untouched` (the egui
    tests' `add_file` helper and `obs_store`, no UI). The tests' screenshot steps are the
    scenes.
  - **New:** `a_targets_popover_reads_its_passage_on_a_worker`,
    `a_targets_popover_says_plainly_that_its_preview_could_not_be_read`,
    `a_targets_popover_with_no_bible_says_to_add_one`,
    `a_shortened_targets_popover_says_click_the_reference_to_read` (the #468 review's B1),
    `a_targets_popover_is_read_again_when_the_library_changes` (N3),
    `a_resources_file_moving_reads_the_cross_references_again` (N7),
    `another_passages_cross_references_start_at_their_top`,
    `going_back_to_a_passage_scrolls_its_cross_references_back` (the #468 review's N2),
    `guide.rs` `a_scroll_right_after_the_place_is_given_back_is_kept` (the fix review's P2,
    `PassageScroll` on a plain scroll area),
    `the_cross_references_tool_asks_for_no_frames_once_idle`,
    `the_tools_hint_asks_for_no_frames_once_idle`,
    `the_tools_missing_resource_state_asks_for_no_frames_once_idle`,
    `the_tools_error_state_asks_for_no_frames_once_idle` (N6),
    `the_tools_hint_is_at_its_top_left` (N4), `the_targets_are_flush_with_their_groups_heading`
    (N5),
    `the_cross_references_are_read_on_a_worker_and_frames_stop_once_read` (on threads: one job
    poll a frame, frames while read, none after), `the_tools_targets_and_show_all_work_from_the_keyboard`,
    `a_restored_layouts_cross_references_start_afresh` and
    `a_floated_cross_references_tool_draws_and_follows_in_its_window` (#388: one job poll a tick
    with both windows drawing, a click there moving the Link set).
- **Scenes** (`tests/rendering.rs`, `CROSS_REFERENCES`, the Factbook's Library: the gallery's),
  beside the egui gallery's frames of the same names, each `-light-2x`: `tab-cross-references`
  (the gallery's KJV has no John: "— not in this Bible —" previews, as egui's),
  `cross-references-empty`, `cross-references-loading`, `cross-references-error`; and the Dark
  and High contrast Looks of the Tab: `tab-cross-references-dark-2x`,
  `tab-cross-references-high-contrast-2x`.

## The Library (#389)

The egui app's `shell/library_tab.rs` and `shell/collections_ui.rs`, on the same engine data and
commands (`library.*`, `collection.*`, `resource.open`, `resource.about`).

- **The Library Tab** (`library.rs`): each Library Tab has a `LibraryTab` on the Shell
  (`Shell::library_tab`), from its opening to its closing.
  - Resources grouped by Resource type, each type in Preferred order with ★ on its first. Each
    row's abbreviation, title, language (its name, never its code) and licence badge (in words)
    sit in one column each (`RowColumns::fit`, #302); a narrow Panel or a Larger Interface size
    drops the badge, then the language, before the title gets narrower than
    `size::TITLE_MIN`. Text that does not fit ends in "…" (`library::elided`, measured with
    GPUI's text system); a title cut before the part the Filter matched shows from that word
    on (`filter_match`).
  - Only the rows in view are drawn (#227), from the list's scroll position in the last frame;
    every row keeps its place, for dragging, and its keyboard focus as the list scrolls.
  - The Tab header's box is the Filter: what is typed filters the list (it never runs
    `tab.go`; `library::sync_filter_box`). The language chips and the Collection chips (All,
    one per Collection, New Collection…, and Edit… and Delete for the chosen one) narrow it
    too. "Nothing matches the filter." offers Clear the filter; the empty Library offers Add
    the Starter library….
  - A click selects a row; a double-click, or Enter on it, opens it (Ctrl/Cmd: in a new
    split); Enter opens the selected row while the Tab itself has the keyboard and nothing in
    it does (egui's `focused().is_none()`), so Enter on a chip or button is that control's;
    Shift+F10 likewise opens the focused row's menu, never the selected row's from a chip. The
    row's handle drags it in the Preferred order: a line marks the gap it would drop into
    (`drop_slot`), the pointer is followed outside the list too, and Esc, or a drop away from
    the rows of its type, cancels. The right-click menu (Shift+F10 from the keyboard): Open, About,
    Collections ▸ (a check per Collection; one its rules take in is ticked and disabled), Move
    up, Move down, Remove….
  - Every row is an AccessKit `ListItem` named by its abbreviation and title, selected when
    it is, in a `List` named "Resources in the Library" (`library::ROWS_LIST`); chips are
    buttons, selected when on; the type headings are `Heading`s.
  - **As egui's `library_body` (#476):** the page is on the page white (egui's
    `components::page_frame`, the field colour, inset `inset::PAGE`), under the Panel ground
    egui leaves between every Tab's header and its body (`tab_body` lays the body out after
    the header, its `item_spacing.y`, `space::S`: `TabView` draws that strip for every Tab).
    The language chips (`Button::selectable`) are a control tall (`size::CONTROL`, egui's
    `interact_size.y`) with egui's button padding (`space::M`), and their row and the
    Collections row (`horizontal_wrapped`) are each a control tall, `space::M` between their
    items and `space::S` between the rows; the list starts `space::S` and `space::XS` under
    the Collections row (egui's `add_space(space::XS)`). Its header has the Filter box alone,
    no ← → (#489). Test: `tests/gpui/library_page.rs`
    `the_library_is_on_the_page_white_with_egui_s_spacing`.
- **The Shell's Library dialogs** (`LibraryUi`): the New Collection… / Edit… window (Name,
  Rules with what they match now or why they do not parse, the Resources chosen by hand, a
  Resource chosen before it left the library kept until unticked, Save, Cancel, Esc) and the
  Remove… confirmation (the engine's `ConfirmRemove` Effect; Remove, Cancel, Esc). Both are
  modal and keep the keyboard in them.
- **Tests** (`tests/gpui/library.rs`): the egui `library_tab.rs` unit tests (drop slots, columns,
  filter matches), `shell_tests::library` (grouping, the big library, drags, the drop line,
  filters, Remove…, opening, Tab and Enter), `library_rows_tests`, `library_wording_tests`'
  `licence_names_read_in_words`, and the Library halves of `collections_tests`; also Shift+F10
  moving a row from the keyboard, Enter and Shift+F10 on a chip staying the chip's,
  Ctrl/Cmd+Enter on a focused row and the empty Library's button. In
  `tests/gpui/floating_windows.rs`: a floated Library keeps its filter and opens its Collection
  window in the main window, whose Name field takes the keyboard there; a floated Get Resources'
  search and a floated About Tab's Tags field take the keyboard in their window.
- **Scenes** (`tests/rendering.rs`, beside the gallery's frames of the same name without
  `-light-2x`): `tab-library-light-2x`, `library-empty-light-2x`,
  `library-nothing-matches-light-2x`, `library-rows-larger-interface-size-light-2x`,
  `library-row-menu-collections-light-2x`, `new-collection-light-2x`,
  `remove-a-resource-light-2x`.
- **Intended differences:**
  - the row menu's items take the keyboard when it opens, as every GPUI menu's do, so Enter
    runs the item that has it (egui's menu takes Enter without running one); Space on a row
    opens it too, as Enter does (gpui-base's button activates on both);
  - the list has no visible scroll bar (egui's `ScrollArea` bar is drawn since #504 on the
    Guides' pages, the Word Study, Topic Guide and Factbook choosers, Word Info's page and the
    Atlas, Timeline and Cross-references lists, not on the Library's).
- **A row dragged onto a Panel** (#216) opens its Resource there (the Workspace's drag and drop,
  below under Drag and drop); its handle still orders it. A row's tooltip says so, as egui's:
  "… — double-click or Enter to open, or drag it onto a Panel; right-click for more"
  (`a_rows_tooltip_says_how_to_open_it_or_drag_it_onto_a_panel`).
- **Not yet:**
  - the Collections tests' Search-scope half (the Search Tool's Choose… narrowing a Library
    search to a Collection) came with #395 (`tests/gpui/library.rs`); their Passage Guide half is
    in `tests/gpui/guides.rs` (#391).
- **Narrow Panels:** the gallery (#399) draws `library-rows-narrow-panel` and
  `library-rows-filter-match-in-a-cut-title` in egui's 690-point window, and
  `tests/gpui/library.rs` checks both behaviours at that width.

### Get Resources and the Starter library (#389)

`resources.rs`: the egui app's `shell/get_bibles_tab.rs` and `shell/starter_tab.rs`.

- **Get Resources** (`GetResources`, one for the app, kept when its Tab closes as egui keeps
  its search): the catalog's state (loading; offline, with Retry and Details; not loaded,
  with Load catalog on its right, `components::empty_state_row`), the updates line with Update all, the type filter, the licence filter
  (each a row of chips, selected when on), the search field and the language filter (a
  button opening a searchable list of language names with how many Resources each has; Enter
  takes the first match, Esc closes it), Refresh, then the Featured sections, the Open
  catalogue and "All …". Only the rows in view are drawn. Each row: its title; its licence
  badge in its class's colour, Strong's and Morphology badges, type, abbreviation, language
  (its code on hover), size and source; what uses it (an Open catalogue row's Licence
  evidence link); its Download (disabled, with the reason, for a module Import refuses),
  progress and Cancel, Installed and Open, Update available, Open and Update, or Failed and
  Retry. Every button is named for its row ("Download New American Standard Bible …"). The
  list keeps the scroll bar's room clear (LIBRARY-14).
- **The Starter library** (`starter_content`): the intro (bundled, downloaded, or without it,
  LIBRARY-6), the Add or Download button for what is missing, the download's progress with
  Cancel, the list loading, why the last attempt failed with Retry and Details, then Not in
  your Library and In your Library, each row with its title, licence, type, abbreviation,
  size, what it powers (a hint, LIBRARY-7) and Open, Add back, Add, Download or Update.
- **Job events:** applied exactly once a frame by `Shell::poll_jobs` (the Search Tool's
  "Job events" above); right after its one poll, a restored Starter library Tab's released
  list is loaded (`load_starter_manifest_for_open_tab`), and while Get Resources refreshes its
  catalog on the Session's worker threads (`get_bibles.is_refreshing`) the next frame is asked
  for, as `Shell::jobs_busy` asks for it while downloads, Imports and the Starter library's
  jobs run. Tested in `tests/gpui/chrome.rs` with the Library, Get Resources and the Starter
  library open.
- **Tests** (`tests/gpui/resources.rs`): `starter_library_tests` (the list and Add back, the
  one-click download, a failed verification and Retry, Retry after a failed Add back, a
  restored Tab loading the released list, a downloaded revision reloading the open Tab with
  its Highlight, #382), `library_wording_tests`' Starter library and Get
  Resources tests (section gaps, rows clear of the scroll bar), every `open_catalogue_tests`
  test, and `shell_tests::get_bibles` (the NASB flow, search and language, the searchable
  language filter, a row's language code on hover, offline, the filters combining and Show
  everything, a refused module, the Lexicons and Hebrew & Greek filters' one-click installs,
  Retry after a failed download, and the updates: Update all, one Update, the Library
  Launcher's "Get Resources… (1 update)" until Update all, a new Attribution in an open About
  Tab, offline never "up to date"); and from the keyboard alone, the
  `a11y_audit_tests` `keyboard_only_starter_library`, `keyboard_only_get_resources` and
  `keyboard_only_collections` (the Command box, Tab, Enter, Esc, Ctrl/Cmd+W).
- **The Starter library's released list** is fetched for a Starter library Tab restored with
  the session (`load_starter_manifest_for_open_tab`, each frame, as egui does).
- **Scenes:** `tab-starter-library-light-2x`, `tab-get-resources-light-2x` (no network: the
  Open catalogue's rows while the SWORD catalog is checked),
  `get-resources-lexicons-section-gaps-light-2x`, `get-resources-nothing-matches-light-2x`.
- **Intended differences:** a language is named with its own name too ("Bangla — বাংলা")
  wherever GPUI's font fallback can draw it (egui checks its own fonts first).

### Import and the Import report (#389)

`import.rs`: the egui app's `shell/import_tab.rs`.

- **Import…** (`library.import`, the Library Tab's ⋯ menu, the engine's `PickImport`): a
  window asks for a USFM file, a USFM folder or a SWORD module's `.conf`; GPUI's
  `prompt_for_paths` then asks the system, without the UI thread waiting, and the choice
  starts `import.start`. Esc or Cancel closes the window.
- **A Resource file dropped on the window** from the system (the empty Library says to) joins
  the library and opens (`Shell::files_dropped`, the root's `on_drop` of `ExternalPaths`);
  one that is not a Resource file says why in a toast.
- **The Import report Tab:** Download, Parse and the Search index with their live progress and
  Cancel; then the summary in the words of what was imported (`summary_counts`, LIBRARY-10),
  Unmapped and Absent verses, the licence, and Dropped markup, Warnings and Source files and
  Bible books (each a heading that opens on Enter or a click, `aria-expanded`), with Open,
  About and Remove import…. A failed Import says what went wrong in plain words, the error
  itself after Details, then Import another… (not after a download) and Close (LIBRARY-13).
- **Tests** (`tests/gpui/import.rs`): `library_wording_tests`' Import tests (the report's counts, a
  failed Import, the Library's rows after an Import with no language or licence) and every
  `shell_tests::import` test (the report filling in live while the worker is held, frames
  never waiting; a SWORD `.conf`; the finished report with Open and Remove import…; the
  background Search index build), the egui `tests.rs`
  `a_resource_file_dropped_on_the_window_from_the_system_joins_the_library_and_opens`, and
  Import… from the Library Tab's ⋯ menu.
- **Scenes:** `import-a-resource-light-2x`, `tab-import-report-light-2x`,
  `import-report-the-file-does-not-exist-light-2x`,
  `library-an-import-with-no-language-or-licence-light-2x`.
- **Intended differences:** the system picker has no file-type filter (`*.usfm`, `*.conf`):
  GPUI's `PathPromptOptions` has none.
- **Picker:** GPUI's TestPlatform cannot answer the system picker, so the tests give
  `import.start` the path the picker would hand back (as the egui tests' `pick`).

### About, Help → About and Credits (#389)

`about.rs`: the egui app's `about_body` (`shell/library_tab.rs`), its text window and
`shell/credits_tab.rs`.

- **About a Resource** (`AboutView`, one per About Tab): the title, abbreviation, type and
  language; the manifest's fields (the licence in words, its SPDX id on hover, LIBRARY-8; a
  Source's address a link, LIBRARY-12); Tags (#153), saved with `resource.tags` when the field
  loses the keyboard; the Attribution, verbatim, in a reading pane over
  `ReadingDoc::from_text` (our text pipeline, ADR 0004), as tall as its text up to
  `size::DIALOG`'s height and following the Text settings; Changes we made and a CC BY Starter
  Resource's published change record; the source file; the Annotations that refer to it;
  Open, Latest Import report and Remove….
  - The change record's file and the Annotations' count are read once, when the Tab is first
    drawn (`Shell::sync_about_tabs`), not each frame as egui does (ADR 0004's #19 rule: no
    file or SQL reads per frame). An About Tab opened again reads them again.
- **Help → About** (the engine's `Show`): a dialog with the app's text and Close; Esc closes it.
- **Credits:** every section of `obs_engine::credits` and the open Resources downloaded; each
  credit's name, licence in words (its SPDX id on hover) and deed, Source and Attribution
  with their addresses as links (`linked_text`: one wrapped text, a click on an address opens
  it, Enter or Space on it opens the first; one `Link` for a screen reader), Edition, Used
  for, Changes we made, Change record (its address read when Credits opens), and its licence
  texts; then the third-party crates and their licence texts, each part opening on demand.
- **Tests** (`tests/gpui/about.rs`): `shell_tests::library`'s About tests (a SWORD import's
  licence, Attribution and Source; the fields and the Annotations' count; the live Text size
  and line spacing; none recorded; Remove… from About), `library_wording_tests`'
  `about_names_the_licence_in_words_and_links_the_source`, every `credits_tests` test, and
  `credits_tab.rs`' `urls_in_credit_text_become_their_own_segments`; also Help → About.
- **Scenes:** `tab-about-a-resource-light-2x`, `about-licence-in-words-and-source-link-light-2x`,
  `tab-credits-light-2x`, `about-open-bible-light-2x`.

### The missing-resource states (#389)

- `missing.rs`: the egui app's `shell/missing_resource.rs`. `missing_resource` draws what is
  missing and, from the engine's `MissingResource`, Get Resources at the right filter, Add the
  Starter library… (its tooltip names what it would add, `starter_hover`) and the Import a
  file… link; each runs its command on the Shell. The Word Study's empty sections and its
  chooser show it (#390; `Shell::missing_resource` in `guide.rs` keeps each button in view while
  focused, `PageScroll::keep`), and so do the interlinear lines' hint (#382) and the Passage,
  Exegetical and Topic Guides' empty sections and topic chooser (#391), and the Factbook's
  sections and chooser, the Atlas and the Timeline (#392), and the Cross-references Tool
  (#468). Since #391 an offer pressed from the keyboard that focuses another Tab (Get
  Resources, the Starter library) takes the keyboard to that Tab's tab (`missing::run_later`),
  in every one of these, the Word Study's and the interlinear hint's included: an intended
  difference, the keyboard-follow one of #391's section. A Resource Tab's own states (nothing to read; could not
  be opened, with Retry and Details) are `workspace.rs`'s (#380), drawn in #383's scenes
  (`resource-nothing-to-read-light-2x`, `resource-error-light-2x`).
- **Tests** (`tests/gpui/missing.rs`): the state hosted in a window of its own over the Shell's
  Session: its message and three offers, each doing what it says (the egui
  `missing_resource_tests`' `expect_get_resources`, `expect_starter_library` and
  `expect_import`), no Get Resources for a type the repositories do not offer, and the Starter
  button's tooltip. Of the egui `missing_resource_tests` themselves, the Word Study's are in
  `tests/gpui/word_study.rs` (each section's Import a file… asks for a file, `expect_import`), the
  Passage Guide's and the Word Study G26 ones in `tests/gpui/guides.rs` (#391); the
  Factbook and Atlas ones in `tests/gpui/guides.rs` (#392); the Cross-references one ports with
  its Tool.

## Settings, Keyboard shortcuts and Text size (#396)

`settings.rs`, `keys.rs` and `text_size.rs`: the egui `shell/settings_tab.rs`,
`shell/keys_tab.rs` and `shell/text_size_controls.rs` on GPUI. Every change runs the command
the View menu, the toolbar, Home or Search already run, through the engine.
- **Settings** (Ctrl+, `app.settings`): a `settings::SettingsPage` per Settings Tab (and per
  Keyboard shortcuts Tab), kept on the Shell (`Shell::settings_page`) while the Tab is open
  and made with the window showing the Tab (`Shell::sync_settings_pages`, as a Search Tab's
  Tool): a Tab floated or docked gets one made with its new window (#388). Every Setting of `obs_engine::SETTINGS` under its section: a switch for an on/off
  one, radios for a choice (each named "<Setting>: <choice>"; Page tone's line says the tone the
  pages are in now), − and + with the size for the Text size, the Scroll speed slider
  (logarithmic, 0.25× to 4×), each Resource's own size with its Reset, each font with Choose…
  (the Fonts window), each Notebook's Show in text, Home cards and Customize toolbar…, the Guide
  sections, the library folder, and the actions (Clear History… asks Clear or Cancel first;
  `ConfirmSetting` from the Command box shows that row). Each Setting's Reset link ("Reset
  <Setting>", "Reset all" for the own sizes) runs `settings.reset`, disabled at the default.
- **The search box** is the Tab header's box (`HeaderBox::Filter`, hint and accessible name
  "Search settings" as egui's; the User guide's "Search the guide", `workspace::header_box_label`):
  it filters as it is typed in, and takes the keyboard when the Tab becomes the focused
  one, in whichever window shows it (`Shell::tab_view`), so Ctrl+, opens Settings ready to type. Every Filter box (the Library's, #389, and
  Settings' and Keyboard shortcuts') is one mechanism, as the egui Shell's per-Tab `filter`:
  `workspace::sync_filter_box` keeps the box and `Shell::tab_filter` in step each frame the
  Tab's header draws; `Shell::set_tab_filter` (the Library's "Clear the filter", a Setting
  asking Clear or Cancel) puts a filter into the box, and a box made again in another window
  is given the filter as typed. "No setting matches “…”." when none
  does. Keyboard shortcuts is embedded: the search finds a binding by its name, key or menu.
- **Scrolling:** the wheel scrolls the page at the Scroll speed (a capture listener before the
  list's own scrolling), so a new speed is its own live preview; the row the keyboard goes into
  (Tab, Shift+Tab) is scrolled into view.
- **Keyboard shortcuts** (`keys.rs`, #177; Help → Keyboard shortcuts and Settings): every
  binding under its menu's heading, its name in a column beside its shortcut, Clear and Reset (the
  name above them when the Panel is too narrow for the column, egui's rule). A click on a shortcut
  records the next key pressed: a keystroke interceptor (`App::intercept_keystrokes`) takes it
  before any key binding or listener, so the key runs nothing else (Tab too). Esc cancels; a key
  that cannot be bound says why; a key another binding has shows the conflict with Swap keys
  (disabled, with the reason, when the other binding may not take the old key) and Cancel.
  Recording stops when the rows are not drawn in a frame of the window it records in (each
  window's frame checks its own, `Shell::keys_frame`: the main window draws frames of its own,
  a caret blinking, while a floating window shows the rows), when that window closes, when the
  window stops being the active one, on a press anywhere but the shortcut, and when a key is
  typed in another window (which runs as usual).
- **Help → Keyboard shortcuts** (`help.keyboard_shortcuts`, #177) is a Tab of its own on the
  same page type: its title, Reset all, and the rows, filtered by the header's box ("No
  shortcut matches “…”." when none does), which takes the keyboard only when clicked (egui
  gives it to Settings' box alone). Tests: `tests/gpui/keyboard_shortcuts.rs`, the egui
  `keyboard_shortcuts_tests.rs` by the same names, but
  `every_key_name_the_engine_accepts_is_an_egui_key`, which is
  `every_key_name_the_engine_accepts_is_a_gpui_key` here (every engine key name typed as GPUI
  names it reads back as itself); `every_row_fits_in_wide_and_narrow_panels` narrows the
  window to 420 points (egui's 900 put the Tab in a Panel of its default arrangement); and
  `recording_stops_when_another_os_window_is_used` checks the window losing the keyboard (the
  floating windows of its egui half come with #388).
- **Text size** (`text_size.rs`, #292): the Aa button of a Tab with a Text size Resource
  ("Text size for <Resource>") opens the Text size row alone; the ⋯ menu has the same row at
  its top. A−, the slider ("Text size for <Resource>, N points", the arrows step it), A+, the
  size and Reset; each runs its command at once on the Tab's Resource, and the menu stays open.
  The slider is `gpui-base`'s (`text_size::slider`, also Settings' Scroll speed). Each Tab's
  slider is kept on the Shell, and the Shell hears it, so it outlives the dock's rebuild (new
  Tab views for the same Tabs).
- **Notebooks** are read from the User database when the page is made, when its Tab is focused
  again and when `Session::annotations_revision` moves, as `StylesWindow` does (a toggle, its
  Reset, undo, the Notes Tool); not every frame, as egui reads them.
- **Tests** (`tests/gpui/settings.rs`): the egui `settings_tests.rs` (9) and
  `resource_text_size_tests.rs` (4: the ⋯ row, Aa and its keyboard, the Ctrl+Alt keys, Settings'
  own sizes), by the same names. `every_tab_of_the_resource_keeps_its_current_location` is in
  `tests/gpui/reading.rs` (#380). `a_text_comparison_draws_each_row_…` came with the Text
  Comparison (`tests/gpui/text_comparison.rs`, #393). Its two Search ones
  (`a_search_draws_each_bibles_hits_at_its_size_and_sizes_the_one_clicked_into`,
  `a_library_search_sizes_the_resource_clicked_into`) are in `tests/gpui/search.rs`. From the
  #396 review: `notebooks_in_text_shows_its_reset_and_outside_changes_at_once`,
  `the_slider_still_works_after_the_dock_is_rebuilt` and
  `the_aa_menu_closes_when_the_tab_loses_its_text_size_resource`. From the rebase onto
  #382–#394: `floating_windows.rs::a_floated_settings_tab_keeps_its_search_and_its_page_is_made_with_its_window`
  and the egui keyboard_navigation_tests' `every_navigation_key_shows_in_help_keyboard_shortcuts`
  (in `tests/gpui/keyboard_shortcuts.rs`). From the rebase's review:
  `floating_windows.rs::recording_a_key_in_a_floated_keyboard_shortcuts_tab_outlasts_main_window_frames`,
  `the_settings_and_user_guide_search_boxes_are_named_as_egui_names_them`,
  `keyboard_shortcuts.rs::the_keyboard_shortcuts_box_takes_the_keyboard_only_when_clicked` and
  `library.rs::clear_the_filter_notifies_the_shell`.
  The test windows' helpers are `tests/support/windows.rs`.
- **Scenes:** `settings-light-2x` (the egui preview `settings-tab`),
  `settings-in-a-side-panel-keyboard-shortcuts-light-2x`, `text-size-popover-light-2x`, and
  the gallery's Workspace with Settings or Keyboard shortcuts in its middle Panel:
  `tab-settings-light-2x`, `tab-settings-dark-2x`, `tab-settings-high-contrast-2x` (its Reset
  links underlined at rest, the egui `components::link_enabled`) and
  `tab-keyboard-shortcuts-light-2x`. A Look chosen here applies to the reading surfaces too:
  `a-highlight-over-several-lines-dark-2x`, `a-highlight-over-several-lines-high-contrast-2x`,
  `tab-resource-interlinear-dark-2x` and `the-jump-flash-over-several-lines-dark-2x`.
- **Intended differences:** the Aa button shows only on a Tab with a Text size Resource, as in
  egui (it was always drawn before); in the ⋯ menu Up and Down reach the Text size row's
  controls after the menu's commands, so the keyboard still opens the menu on its first
  command; section headings are the shared component's (egui writes them in capitals); the
  library folder is plain text (egui's can be selected); Settings' choices are radios named
  "<Setting>: <choice>" (egui names them so too, but draws only the choice); the other Filter
  boxes (the Library's, Keyboard shortcuts', Notes…) are named "Filter <Tab>" (`box_label`, as
  #389 named the Library's), where egui names each plain "Filter", so two shown at once are
  told apart.
- **Links in High contrast** (#504): every link is underlined at rest in High contrast light
  and dark, as egui's `components::link` underlines every link, and only while the pointer is
  on it in the other Looks (`components::link_underline`): the Guides' and Tools' links
  (`guide::link`, `PageScroll::link`: the Passage, Exegetical and Topic Guides, the
  Cross-references Tool, Word Study, Word Info, the Factbook and the Timeline), Home's links
  (All History…, Open the Library) and its Verse of the day (a frameless button egui underlines
  so; its other places and the Behind link are not links), Settings' Reset links, the Text size popover's and the Theme editor's
  Reset (links, as egui's `link_enabled`; before #504 framed buttons), the User
  guide's and Note cards' links, the tour's Skip tour, the About and Credits pages' addresses,
  Get Resources' Licence evidence and the missing-resource state's Import a file… (the last
  four underlined in every Look before #504). The Launcher panes' footer links are egui's
  `footer_link`, never underlined. Test: `a11y_audit.rs`
  `the_high_contrast_themes_draw_aaa_chrome_heavy_focus_rings_and_underlined_links` (its links;
  the recording renderer keeps the frame's underlines). Settings' Reset links (`settings::link`,
  the Text size popover's and the Theme editor's Reset too) are underlined while the pointer is
  on them with nothing filled behind, as egui's `Link` (until the #506 review a hover fill):
  `a_settings_reset_link_underlines_while_hovered_as_egui_s_link`.

### Highlight styles and Visual filters (#396)

`highlight_styles.rs` and `visual_filters.rs`: the egui `shell/highlight_styles_window.rs` and
`shell/visual_filters_window.rs` on GPUI, opened by View → Highlight styles and View → Visual
filters (`ShowHighlightStyles`, `ShowVisualFilters`), Settings' rows and the right-click menu.
- **The windows** are entities kept on the Shell while open (`Shell::styles_window`,
  `Shell::filters_window`), drawn at the top of the main window over the Workspace without
  blocking it, as egui's windows; each is an AccessKit `Dialog` named by its title, with "Close
  <title>"; Esc in it closes it and the keyboard goes back to the window. With the keyboard in
  a Panel or nowhere (not in a menu or text field), Esc closes the one in front (the last
  drawn: Theme editor, Visual filters, Highlight styles, Fonts), as egui's
  `escape_closes_window`; the First-run tour leaves Esc to an open one, as egui's.
- **Highlight styles:** the palette row (Palette: <name> drop-down, New palette…, Rename… with
  the name field, Delete palette…, Export… and Import… through GPUI's file dialogs), each style
  (its swatch "Show <style> in each page tone", its key, "Name of <style>", "Look of <style>",
  "Colour of <style>" and "Preset colours for <style>", Move up and down, "Delete <style>"),
  + New style, the question a used style's deletion asks ("Move the Highlights to", Delete and
  move, Cancel, how to undo it), and the chosen style in each Page tone (a sample on the tone's
  page, its colour, derived or adjusted, its contrast, "<Tone> colour of <style>" and Derive). A
  tone colour that fails WCAG AA is refused with why. Every change is an engine command (one
  undo step). The styles are read from the User database when the window opens and when the
  engine's annotation revision moves.
- **Visual filters:** each filter (swatch, name, what it finds, "<filter> on in all Tabs",
  Edit…, Delete), New filter…, and the form (Filter name, Filter search query, Also colour
  marked text, Filter Passages, Filter look, Filter colour with its presets "Colour <name>", On
  in all Tabs, Save, Cancel); a refusal shows under the form.
- **Fields** (`drafts.rs`): a field over a stored value shows it while the keyboard is not in it
  (so it follows undo and redo) and applies what was typed on Enter or on leaving it changed,
  as egui's `draft_field`. **Drop-downs** (`popups.rs`): the Search Tool's pattern, shared.
- **Tests:** `tests/gpui/highlight_styles_window.rs` (the egui `highlight_styles_tests` window parts:
  `deleting_a_used_style_in_the_window_moves_its_highlight_and_ctrl_z_restores_both`,
  `a_tone_adjustment_that_fails_aa_is_refused_and_never_drawn`,
  `undoing_a_rename_typed_in_the_window_refreshes_the_field_and_keeps_redo`,
  `a_new_colour_empties_the_adjusted_tone_field_for_good`,
  `a_palette_exported_from_the_window_imports_as_a_new_active_palette`,
  `the_styles_window_symbols_are_in_the_chrome_fonts`; plus Esc and Close, and the keyboard
  alone) and `tests/gpui/visual_filters_window.rs`
  (`the_visual_filters_window_makes_a_filter_and_says_why_it_refuses_one`). What the reading
  pane paints with them (the egui tests' other halves, `promises_as_a_gold_box_…`,
  `the_keys_and_the_right_click_menu_follow_the_active_palette`,
  `text_coloured_over_a_background_…`, `derived_colours_meet_wcag_aa_…`,
  `imperatives_in_romans_12_…`) is #382's (`tests/gpui/highlight_styles.rs`,
  `tests/gpui/visual_filters.rs`). Those files now check that the selection toolbar's …, the
  right-click menu's Highlight styles and the Filters menu's Visual filters are enabled and
  open the windows (`the_toolbar_and_the_right_click_menu_open_the_highlight_styles_window`,
  `the_filters_menus_visual_filters_opens_its_window`).
- **Scenes:** `highlight-styles-light-2x`, `highlight-styles-palette-chooser-light-2x`,
  `highlight-styles-look-chooser-light-2x`, `highlight-styles-colour-presets-light-2x`,
  `highlight-styles-where-a-deleted-style-s-highlights-go-light-2x`, `visual-filters-light-2x`,
  `visual-filters-also-colour-chooser-light-2x`, `visual-filters-look-chooser-light-2x`, and
  `keyboard-shortcuts-light-2x` (no gallery frame).
- **Shared with #382:** the windows use `annotate::StyleBook` and `annotate::swatch`, the
  ones the reading pane, the selection toolbar and the Filters menu draw with.
- **Intended differences:** the windows cannot be dragged (egui's are anchored at the top
  too); the Highlight styles rows wrap instead of lining up in a grid; a sample's line and box
  are drawn with borders.

### Fonts (#138, #396)

`fonts.rs`: the egui `shell/fonts_window.rs` on GPUI, opened by View → Fonts (`ShowFonts`) and
Settings' Choose… buttons.
- **Installed fonts** come from a `fonts::SystemFonts` (the egui trait's copy: `obs-ui-egui`
  is not in the GPUI-only build). The app passes one to `run_with` (`SystemServices::fonts`,
  installed with `fonts::install_system_fonts` before the main window opens; `run` passes
  none), or hands one over later (`Shell::set_system_fonts`). `apps/openbible` passes its
  `fontdb` source (`apps/openbible/src/fonts.rs`), which implements both UIs' traits over the
  same lists and files (#396).
- **Without a source** only the bundled fonts can be chosen, and a chosen font is unknown, not
  missing: no notice, `missing_noticed` is left alone, the reading scripts keep the bundled
  faces, and the interface family is still the Look's (GPUI finds it on the computer, as
  before the Fonts window). The window says "Installed fonts are not available in this
  build" (`fonts::NOT_AVAILABLE`); a source with no fonts says `fonts::NONE_FOUND`.
- **Applying the choices** (`Shell::apply_fonts`, each frame, work only when a choice changed):
  each reading script's family is loaded (its four faces, each file once) into the Text settings
  (`session.text.fonts`), so every pane lays its text out again at once; a font not installed or
  without outlines falls back to the bundled one, with the egui notice once (`font_missing`).
  Every face is painted from the face it was listed from, as egui paints it (#515): each face
  (not its whole file: one face of a `.ttc`) is added to GPUI's text system once, as a font file
  of its own whose family, full and PostScript names are its own (`fonts::gpui_family`, "OBS
  Face" and a number made from the face's file and index; `fonts/renamed_face.rs` rewrites the
  `name` table, leaves out `DSIG`, whose signature would no longer hold, and rewrites
  `head.checkSumAdjustment` and the table checksums; every other table is the face's byte for
  byte, so glyph ids, outlines and metrics are the face's, but `cmap` in a face without an `m`,
  below). A `name` record that cannot be read, or has a language tag (format 1), is left out
  rather than refusing the face, and identical strings are stored once. GPUI then resolves no
  other face for it: not another width of its family (Condensed, which GPUI's `Font` cannot ask
  for: CoreText, DirectWrite and cosmic-text are all asked for the normal width), and not a
  family the platform knows by another name than fontdb lists. A reading face's GPUI font (#396
  review N1, `fonts::gpui_font_for`) is that family in the face's weight and slant, used only
  when GPUI resolved that family itself (not a fallback for it: `TextSystem::get_font_for_id`)
  and it measures as the face does (the same units per em, and the same advance for each of a
  few Latin, Greek and Hebrew letters the face maps; a face that maps none of them, such as a
  font for another script, is measured by the first 8 characters after the space it maps, #517).
  GPUI does not expose a character's glyph id, so glyph ids are not compared; a font of another
  family cannot pass the family check. Under test (`App::is_test`) GPUI's test platform's text
  system, which lists no fonts and draws none, cannot be checked: there the resolved font is
  taken. The interface font is its face, added the same way, as the Look's family
  (`FontsUi::painted_family`; GPUI falls back per glyph to the system's fonts), one face for
  every weight, as egui draws it; a face GPUI cannot load, or without an `m`, leaves the Look
  with the family's name, as before #515. One not installed or without outlines is not used.
  Added faces stay in GPUI's text system for the app's life (GPUI cannot remove fonts); egui
  unloads its faces when the choice changes.
  - **A face without an `m`** (#517): GPUI's CoreText and cosmic-text systems refuse a font
    that does not map `m` (they measure an `em` by it; DirectWrite does not check): every
    Hebrew-only font (Raanana, New Peninim, Corsiva Hebrew), script-only Noto fonts, symbol
    fonts. egui draws them. So `fonts/cmap_with_m.rs` maps `m` in the face added to GPUI: each
    Unicode or symbol `cmap` subtable of format 4 or 12 that lacks it gets an entry (format 4:
    a segment of its own, cut out of a segment that mapped `m` to nothing, with the other
    segments' `idRangeOffset`s moved and the search fields worked out again; format 12: a group
    of its own), mapped to the glyph `m` has in another of the face's Unicode or symbol
    subtables (at U+006D, else in a symbol one at U+F06D, where skrifa, harfrust and swash look
    for it but CoreText does not: a symbol subtable that maps `m` only there gets U+006D too,
    and a Unicode subtable beside it the same glyph, not a stand-in), else of the face's mem,
    else mu, else its first character after the space. Every other mapping is unchanged; the
    patched subtables are added after the table's own bytes and their records pointed at them
    (records that shared one still share one). A subtable that cannot be read or would pass
    64 KiB is left as it is, and the face refused as before. That `m` is never drawn: a reading
    face is painted by glyph id, and `obs-fonts` lays it out from the original file, which has
    no `m`. The Fonts window's preview, which GPUI lays out in the face's family, has no `m` (a
    unit test keeps it so). An interface face without an `m` is not painted from its own: GPUI
    lays the interface's text out and would draw the stand-in for every `m`, so the Look keeps
    the family's name, as for a face GPUI cannot load (egui draws its letters and the rest from
    the bundled interface font).
  - **A face GPUI cannot load** would paint the wrong glyphs: a bold or italic one is replaced by
    the family's upright face, and an upright one leaves its script in the bundled font with the
    notice "cannot be drawn by this app's text system" (`Unusable::GpuiCannotLoad`, from the
    upright face only; egui has no such case: it paints the face it lays out). That is a face
    that cannot be made a font file of its own (a table past the end of the file); on macOS a
    variable face whose advances CoreText reports other than its default instance's (New York,
    SF and the SF script faces, CJK Symbols Fallback, ADT Numeric: an optical-size or other
    axis); and on macOS a symbol font whose characters, `m` among them, are mapped only at
    U+F020–U+F0FF in a symbol subtable (Hoefler Text Ornaments). CoreText loads that one now
    that its `m` is mapped at U+006D too (above), but it does not look for a character at
    U+F0xx, so GPUI measures none of the letters the face covers and `gpui_font_for` refuses
    it (the face's glyphs would be painted by id; only the check fails). On Linux
    cosmic-text loads every face at `wght` 400, so a variable face whose default instance is
    another weight is refused when its advances change with weight, and drawn at 400 when they
    do not.
  - Of the 787 faces installed on the Mac it was checked on (a one-off run, not committed), 752
    are painted (303 of them without an `m`; before #517, 449), 1 has no outlines, and 34 are
    refused: 33 variable faces (New York, SF and the SF Arabic, Armenian, Georgian, Hebrew and
    India faces, CJK Symbols Fallback, ADT Numeric) and Hoefler Text Ornaments (a symbol font,
    above);
    every Avenir Next Condensed face and DIN Condensed Bold are painted.
- **The window:** "Filter installed fonts", then each slot ("<slot> font" drop-down with the
  bundled one first, "<slot> style" when a family is chosen), why a chosen font is not used,
  the coverage note ("This font has no Hebrew letters; Ezra SIL will be used."), and a
  preview: Jn 1:1 in English and Greek, Gen 1:1 in Hebrew.
- **Tests** (`tests/gpui/fonts.rs`): the egui `fonts_tests.rs` by the same names, on the egui
  tests' TestFonts (the pointed Gen 1 stands for its Hebrew Bible); plus Settings' Choose…
  opening the window and the keyboard choosing a family, and (#396 review B3) the choices
  unknown, not missing, without a source. The interface-font test checks the
  Look's family (egui checks its own font list), and the outline test the faces laid out
  (egui checks its atlas). `an_interface_font_change_remeasures_topic_rows_out_of_view` (#499's
  review) checks that every subtopic row, in view or out, is built in the first frame in the new
  family (egui compares the rows' heights; the TestPlatform lays out every family alike); it
  sets the Look's family the frame `view.font` would, so that first frame is the one it sees.
  `painted_from_the_listed_face` (#396 review N1, #515, Linux and macOS: the contrast audit's
  headless context with a real text system) checks that Gentium Plus's Bold style chosen is
  painted from the Bold face (and its italic from Bold Italic), not the family's Regular; that
  a Condensed style and its bold (faces made from the Bold and Regular files with a Condensed
  width) are painted from those faces, not the normal-width ones GPUI resolves for the family
  name; that a family GPUI does not know by its listed name ("Test Serif") and an interface
  font in the Condensed style are painted from their faces; (#517) that a Hebrew-only face
  (Ezra SIL without Latin letters) and a face without Latin in a format 12 cmap too (Gentium
  Plus without them, for Greek) are painted from themselves, GPUI laying their letters out in
  that face with the glyph ids `obs-fonts` lays out, that a face of Hebrew points and
  punctuation only (no letter `gpui_font_for` measures by) is painted, and that a face without
  an `m` is not the interface font; and that a face GPUI cannot load (Ezra SIL without Latin
  letters and with a table past the file's end) leaves Hebrew in the bundled font with the
  notice. `fonts::cmap_with_m`'s unit tests check the patched subtables against a decoder that
  follows the OpenType specification (every other character's glyph unchanged, the structure
  valid), the cases left as they are, `m` given the glyph it has in another subtable (a symbol
  one's at U+F06D), a closing 0xFFFF segment with an `idRangeOffset` written as the
  specification has it, and no panic on every prefix of the bundled fonts' cmaps (with and
  without Latin letters) or on every copy with a byte flipped; `fonts`' unit test that no
  preview has an `m`.
  `a_fallback_that_measures_as_the_face_is_not_taken_for_its_family` checks the family check
  alone: a fallback that measures as the face is still not taken. `fonts::renamed_face`'s unit
  tests check the renamed file: only the family, full and PostScript names change, every other
  table is the face's byte for byte, the checksums hold, and a face of a `.ttc` is the one
  asked for (not one past its count); 4096 tables give no file (and no overflow); language-tag
  and unreadable `name` records are left out; identical strings are stored once.
- **Scenes:** `fonts-light-2x`, `fonts-font-chooser-light-2x` (no installed-fonts source
  headless: the bundled ones only, and `NOT_AVAILABLE`).
- **Intended difference:** the previews are GPUI text in the chosen face (egui lays them out
  with the reading pipeline).

### The Theme editor (#224, #396)

`theme_editor.rs`: the egui `shell/theme_editor_window.rs` on GPUI, opened by View → Theme
editor (`ShowThemeEditor`) and Settings' row.
- Start from a built-in theme ("Start from <theme>"; with changed colours it asks first:
  Replace or Keep my colours), "Use the Custom theme" while it is not the Theme, the preview (an
  AccessKit `Image` named "Preview of the Custom theme"), the contrast line or the warnings
  ("Low contrast: …", `theme_editor::contrast_shorts`, the egui `theme::contrast_shorts`), each
  colour role (its colour button, "<role> hex colour", "Reset <role>"), Export… and Import…
  (GPUI's file dialogs). Every change runs `theme.set_color` or `theme.start_from`, which makes
  the Custom theme the Theme, so the whole window is the live preview.
- **egui's colour picker** (#504, `colour_picker.rs`; egui's `color_edit_button_srgb`):
  - **The button:** the colour inside a 1-point edge in the button's fill (the field colour; the
    hover colour hovered; the selection while open), 40 × `size::CONTROL` points, rounded at
    `radius::M` (egui's `color_button`). A `ColorWell` named "<role> colour", its value as egui
    writes it ("#202629ff"). A click, Enter or Space opens the picker under it and closes it
    again (`popups::with_popup`).
  - **The picker** (a menu frame, 275 points wide: egui's `COLOR_SLIDER_WIDTH`): a row with
    "U8" (0–255 gamma values; pressed, "F": 0–1 linear values, three decimals, egui's
    `NumericColorSpace`, kept while the app runs), the copy button (its values, "45, 78, 134",
    to the clipboard) and R, G and B; the colour picked ("Selected color" on hover); the
    saturation and value square (saturation rightwards, value upwards) with its circle; the
    hue strip ("Hue") with its triangle. The square and the strip are drawn as egui draws
    them: a 37 × 37 (37 × 1) grid of egui's `HsvaGamma` colours filtered between its points
    in linear light, as egui's sRGB texture is sampled, made into a picture
    (`RenderImage`): the square's of four texels to each cell of the grid (`TEXELS`, 144
    across, whatever its size in device pixels), made again only when the hue changes and
    stretched over the square by the GPU; the strip's one row as wide as the strip in device
    pixels, made again only when that changes; each with its edge texels laid just outside
    the part, so the filtering at its edges takes nothing else from the atlas; their edge in the border colour
    (hovered: the hover edge; pressed: lapis), the marker's outline black or white against
    its colour (egui's `contrast_color`).
  - **Pointer:** pressing the square or the strip picks the colour under the pointer at once
    and follows it anywhere until let go (clamped to the square or strip). A value (egui's
    `DragValue`: "R 45", the resize cursor) dragged past egui's click distance changes by half
    a unit a point right or up (0.003 in F; a tenth of that with Shift); a click edits it.
  - **Keyboard:** the picker takes the keyboard on its first control when it opens; ↑ ↓ move
    through its controls, as a menu's; a value with the keyboard is edited as text (egui's
    `is_kb_editing`), its text selected: ↑ and ↓ step it by half a unit, rounded as egui
    rounds (half to even: 201 goes to 202, 202 stays), Enter or leaving it applies what was
    typed (clamped to its range); Esc applies nothing typed. Esc, a press outside or a second
    press on the button closes the picker, the keyboard back on the button; the window stays
    open (egui's window leaves Esc to an open popup).
  - **Live:** every change runs `theme.set_color` at once; while the pointer is held (the square,
    the strip, a value dragged) with `"save": false`, so the window shows it unsaved, then once
    more when let go, saving it (egui's `dragging` and `save_dragged_color`): the Shell keeps
    the role being dragged (`SettingsUi::theme_dragging`), so a picker or the Theme editor
    itself closed with Esc while held still saves it when the pointer is let go. A typed or
    stepped value is saved at once. A grey keeps the hue the strip gave it (egui's colour
    cache), so the square then picks in that hue.
  - **Intended differences:** the picker takes the keyboard on its first control however it
    opens, as every GPUI drop-down's (egui's menu does when opened from the keyboard); the copy
    button shows the copy icon and is named by its tooltip, "Click
    to copy color values" (egui's is the "📋" glyph of its emoji font, with that tooltip); the
    square and the strip are `Slider`s named "Saturation and value" and "Hue" for a screen
    reader (egui's have no role or name), and Tab stops ringed in lapis; a value's AccessKit
    node has no Increment, Decrement or SetValue actions (egui's `DragValue` has), and its
    cursor is the two-way resize arrow at its range's ends too (egui's points one way there);
    a dragged value is rounded to its decimals (egui picks the roundest value within the
    pointer's aim radius, then rounds).
- **Tests** (`tests/gpui/theme_editor.rs`): the egui `theme_editor_tests.rs` (3) by the same names,
  from the keyboard alone as they are; `page_tone_tests::settings_shows_the_page_tone_in_effect`
  is in `tests/gpui/settings.rs`. The other `page_tone_tests` are the reading surfaces' (#380,
  #383) and the Guides'; the Text Comparison surface of `every_reading_surface_follows_the_theme_…` is
  in `tests/gpui/text_comparison.rs` (#393), `every_guide_is_on_the_page_tone_…` in
  `tests/gpui/page_tone.rs` (#453).
- **Tests of the colour picker (#504)** (new: egui's tests drive the hex fields only):
  `theme_editor::a_colour_button_opens_eguis_picker_and_esc_closes_it`,
  `the_picker_previews_a_drag_live_and_saves_it_when_let_go`,
  `the_pickers_values_take_steps_typing_and_drags_as_eguis`,
  `a_drag_the_picker_closed_on_is_saved_when_let_go`,
  `a_drag_the_theme_editor_closed_on_is_saved_when_let_go`; the picker in
  `a11y_audit::every_pane_menu_and_window_names_its_interactive_nodes`; the colour
  conversions, egui's rounding and the square's picture size in `colour_picker`'s unit tests.
- **Scenes:** `theme-editor-light-2x`, `theme-editor-colour-picker-light-2x` (the picker open
  on the Text colour; the egui gallery has no frame of it).

The appearance windows sit `size::DIALOG_TOP` from the window's top, their lists at most the
window's height less `size::DIALOG_ROOM`, as egui's; the Fonts window is centred in the window,
its list at most `share::DIALOG` of the window's height, as egui's (`Align2::CENTER_CENTER`).
The installed families are listed once, kept on `FontsUi` (egui's `fonts_ui`), not each time
the window opens.

### The Page tone hint (#240, #482)

`page_tone.rs`: the egui `shell/page_tone.rs` on GPUI. A light Page tone the user chose (Paper
or Sepia) is kept in a dark theme, so the first time the chrome turns dark with one (Theme →
Dark, or Follow system with the OS turning dark), a hint offers Auto: "Page tone is set to
Paper. Use Auto to follow the theme?", with Use Auto (runs View → Page tone → Auto) and Keep
Paper (closes it).
- Each frame of the main window, once its Look is known, compares the chrome's darkness with
  the last frame's; the turn to dark asks `Session::page_tone_hint_due`, which says yes once per
  User database and remembers it there (preference `page-tone-hint`), so it appears neither on
  the next switch nor after a restart. A Page tone changed elsewhere closes it.
- It stays until answered, back in a light theme too, over the bottom of the main window in its
  middle, `2 × size::TOAST_RISE` above the edge (above a toast), in a popover frame named by its
  question (an AccessKit Dialog); at most `share::DIALOG` of the window wide. It asks for no
  frames.
- **Intended differences:** it shows at once (egui's Area fades in); like egui's, Escape does
  not close it (its buttons do); it is at most `share::DIALOG` of the window wide,
  where egui's Area has no width cap and is only kept on screen (popover_frame's
  `size::POPOVER` cap would wrap the row at normal widths; at those the two look the same).
- **Tests** (`tests/gpui/page_tone_hint.rs`): the egui `page_tone_tests` hint tests by the same names,
  `an_explicit_paper_choice_is_kept_and_the_hint_appears_once` (Keep Paper, not again on the
  next switch nor after a restart over the same User database) and
  `the_page_tone_hint_use_auto_follows_the_theme` (the BSB's page from Sepia to Dark); and
  `the_page_tone_hint_sits_above_a_toast_until_answered` (its place, above a toast on screen,
  no frame asked for once idle, closed by a Page tone changed from the View menu).
- **Scene:** `page-tone-hint-light-2x`, as the egui gallery's: the gallery's Workspace, Paper
  chosen, the theme turned dark and back to Light, the hint unanswered.

## Favorites, History, Reading plans, the User guide, Back up & restore and Report a problem (#397)

The egui app's `shell/favorites_tab.rs`, `shell/reading_plans_tab.rs`,
`shell/user_guide_tab.rs`, `shell/backups_tab.rs` and `shell/report_problem.rs`, drawn from the
same engine data and commands.
- **Their views** (`tool_views.rs`): each of these Tabs has a view entity of its own, made with
  the Search Tools (`Shell::sync_tool_views`, from `sync_search_tools`, so in every window and
  outside frames too) and dropped when the Tab closes; `workspace::tab_content` shows it
  (`Shell::tool_view`). A view whose text fields belong to a window makes them again in the
  window that draws it (`favorites::field_in`), so a Tab floated or docked (#388) keeps
  working.
- **The header filter:** Favorites, History and the User guide filter by their header's Filter
  box through the one mechanism every Filter box uses (`Shell::tab_filter`, kept in step with
  each window's box by `workspace::sync_filter_box`, #389, #396); Clear the filter and a page
  link set it with `Shell::set_tab_filter`, which the box shows. The User guide's box is named
  and hinted "Search the guide" (`workspace::header_box_label`, `filter_hint`), as egui names it.
- **No per-frame file or database reads:** Favorites, History and the Reading plans are the
  Session's, in memory. The Backups the app keeps are read from their folder when the Tab is
  first drawn and again after each change it makes or a restore made anywhere, not in every
  frame (egui reads them each frame). The User guide's pages are parsed once each, its search
  run again only when the query changes, and its lines laid out by the layout workers.

### Favorites and History (#155)

`favorites.rs`. The Favorites Tab lists each Favorite under its folder's heading; a click opens
it (`favorite.open`; Ctrl/Cmd-click: in a new split), and its right-click menu (or Shift+F10 on
its row) offers Open in a new split, Move to folder (a submenu beside it: No folder, the other
folders, a New folder field with Add) and Remove from Favorites. The History Tab lists each day
(Today, Yesterday, …) and its Visits, newest first, only the rows in view made (`uniform_list`,
egui's `show_rows`); a row goes back there (`history.open`), and Clear History… asks first.
Each says how to fill it when empty (Open the Library), and offers Clear the filter when the
filter hides everything; without a User database it says so.
- **The header's star:** every Tab with a Current location has ☆ in its header, between Aa and
  ⋯ (★ in gilt when the place is a Favorite): a click adds the place (`favorite.add`) or removes
  it (`favorite.remove`). The Tab menu (⋯) of such a Tab offers **Add to Favorites folder**: each
  folder, and a New folder field (it has the keyboard when there is no folder yet). It comes
  where egui's `tab_menu` puts it: after Find…, Import… and a Guide's items, before Float in
  new window or Move to main window, Close Tab and Reopen closed Tab.
- **Intended differences:**
  - the star is named "Add <Tab> to Favorites" or "Remove <Tab> from Favorites", as the GPUI
    header names each control for its Tab (egui: "Add to Favorites (Ctrl+D)"); its tooltip is
    egui's text with the key;
  - the right-click menu opens on the right button's release (the row's button takes the
    keyboard on the press); Shift+F10 on the row opens it from the keyboard;
  - Add to Favorites folder replaces the Tab menu instead of opening beside it;
  - folder headings are the shared section header (egui draws them in capitals).

### Reading plans (#147)

`reading_plans.rs`. Each plan's card: its name and Delete… (asks first), its summary (Bible,
weekdays, read count, last day), the "Behind by N days" band with Catch up and Reschedule,
Finished, then Today, Missed (seven, then "and N more") and Next, each Reading with its tick and
its Passages (a click opens one in the plan's Bible, Ctrl/Cmd: in a new split). The New plan
form (always shown with no plan; New plan… otherwise): the templates (each one's description in
its tooltip and under the list) and Custom (Books, over N days), Start, the Bible drop-down (★
First Bible, then each Bible), Read on (Mon…Sun), Start plan (only with a weekday, and books for
a Custom plan) and Cancel. Today's reading is the menu bar's (#387).
- **Intended differences:** a Reading's tick is the shared switch, named "Mark <Reading> read"
  or "… unread" (egui's toggle has no name); the Bible chooser is a drop-down menu (egui's
  combo box); the weekdays are buttons with a selected state (egui's selectable labels).

### The User guide (#218)

`user_guide.rs`. The pages in a column beside the page (a row of links above it when the Tab is
narrower than `size::SIDEBAR_TAB`, by its width in the frame before; a new width asks for
another frame), the one shown selected,
and Take the tour. A page's lines are drawn as a Note's (Note formatting: headings at the
heading scales, bold, italic, links, list markers, quotes) through our pipeline: laid out by the
layout workers (`SnippetCache::get_formatted`, a faint bar until a worker has laid it out) and
painted with `paint_glyph`, at the Text size times the Interface size's zoom (as egui's
`zoom_factor` draws it; `user_guide::the_interface_size_scales_the_user_guides_lines`, new), in
the Page tone's colours. Its screenshots are
compiled in (`GUIDE_IMAGES`), as wide as the page and never wider than taken (their size read
from the PNG header), decoded by GPUI off the UI thread, their description under them. Each
link and Bible reference is a button over its text (a `Link` named by its text, one keyboard stop
and one screen-reader node however many lines it wraps over): another page shows it (`help.user_guide`), Next page: …
shows the next, a Bible reference opens as in a Note (`notes.show_passage`; Ctrl/Cmd: in a new
Tab), a web address opens in the browser. The header box searches every page: each page that
holds every word, with the lines that hold one; a click shows the page and clears the search.
- **High contrast:** Take the tour, Next page and the search's page links are underlined at
  rest, as egui's `components::link` and Settings' Reset links (#396); a link in a page is
  underlined in every Look.
- **Intended differences:** links are buttons the keyboard reaches (egui's are pointer-only);
  the page list's width test uses the Tab's width in the frame before, and the frame after a
  change of width is drawn for the new one.
- **Reference previews** (#504): the pointer on a Bible reference in a page shows egui's
  reference preview popup (the egui `note_link`'s `reference_popup`), as a Note card's does
  (`Shell::note_link_hovered`, read on a worker under its ★ Bible row; a shortened one says
  "Preview shortened — click the reference to read"), instead of a tooltip naming the
  Passage (`user_guide.rs` `a_bible_reference_in_a_page_shows_its_reference_preview`). The
  Notes Tool's cards (#395) find their links with the same `user_guide::link_targets`. A
  reference wrapped over lines is one button a line; the pointer is kept by the line's piece
  it is on (`NoteLinkHover::fragment`), and leaving a piece hides the preview only if no other
  piece took the pointer first, since GPUI tells the piece painted last first, so a move
  straight onto the next line's piece enters it before it leaves this one (`notes.rs`
  `a_wrapped_note_reference_keeps_its_preview_moving_between_its_lines`; a margin card's,
  `annotations.rs` `a_wrapped_margin_reference_keeps_its_preview_moving_between_its_rows`).
  egui tests every piece each frame, so its preview also hides while the pointer crosses the
  plain text between two pieces, as GPUI's does.

### Back up & restore (#217)

`backups.rs`. Back up now… (`data.back_up`, the suggested `Open Bible backup <day>.obsbackup`),
Restore from backup… (the preview first: what is replaced, Now and After restoring for each
count, what comes back and what goes by name, an older format upgraded, or why the file is
refused with what the app could not read; Restore and Cancel), Undo restore after a restore, the
Backups the app keeps (Restore… on each, its path in the tooltip, when it was taken and why) and
Export everything… (`data.export`). Each says what it did in a toast.
- **File dialogs:** GPUI's (`prompt_for_new_path`, starting in the home folder, and
  `prompt_for_paths`), answered on the executor, never waited for on the UI thread; while one is
  open the Tab's buttons wait. An answer that comes after the Tab closed still lands, as egui's
  lands in its State: the Shell backs up or exports, and a Backup chosen to restore is previewed
  when the Tab opens next. egui's `rfd` dialogs also filter by file type (`.obsbackup`,
  `.zip`) and title the save dialog: GPUI's take no filter or title.
- **A Note being written** is saved before a restore or its undo replaces the User database
  (egui's `settle_note_editors`, in `Shell::run`, #395); one that cannot be saved holds the
  restore back.

### Report a problem, crash reports and the Log folder (#219, #249)

`report_problem.rs`. At launch (`run`), a Crash report the last run left is offered
(`Shell::offer_crash_report`): Report a problem… or Not now, and it is not offered again. Help →
Report a problem… (`Effect::ReportProblem`) shows the newest Crash report, else a problem report
made now; the window says what each button does before any is clicked, shows the whole report,
then lists what Save report as zip… saves (each file, what it is and its size, and what is not
in it), with Copy report, Open GitHub issue… (the report in the new-issue form's address),
Save report as zip…, Open log folder, Delete report and Close. Help → Save diagnostics as
zip… (`Effect::SaveDiagnosticsZip`) lists the log files' zip; Save as zip… saves it and closes
the window. A zip saves exactly the files the window listed (`help.save_diagnostics_zip` with
`listed`), beside a file of that name rather than over it, and is shown in the file manager.
Help → Open log folder (`Effect::OpenFolder`) shows the Log folder. A file manager that cannot
start, or exits with an error, says where the folder or file is.
- **Keyboard and screen readers:** the window is a `Dialog` named by its title; its first button
  has the keyboard when it opens; Tab moves through its buttons; Esc closes it (Not now for the
  offer) and gives the keyboard back to the window. The report is a read-only multi-line field
  (`TextareaState`, `MultilineTextInput`) named "Report", as egui's read-only `TextEdit` is:
  screen readers read its text, and it is selected and copied but not changed. It is made in
  the window that shows it.
- **Intended differences:** the window sits in the middle of the main window and is not moved
  (egui's can be); its ✕ is in its title band, as egui's Close is (Esc and its buttons close
  it too); the report is in the
  bundled Hack face (egui's own monospace); the save dialog is GPUI's, starting in Downloads, the Desktop or the home folder, without
  a `.zip` filter; a file manager still running is looked at every 100 ms on the executor's clock
  (egui: each frame).
- **As egui:** the window shows in the main window only, as the toasts do (egui draws both in
  the main window's overlays).

## Text Comparison (#393)

The egui app's `compare_view.rs` and the Shell's `comparison_body`, `comparison_chips` and
`comparison_menu`, on the engine's same `Comparison` and `verse_blocks` (#18 rules 11–14), in
`comparison.rs`. The Shell keeps each Text Comparison Tab's `ComparisonPane` from the Tab's
opening to its closing (`Shell::comparison`), made afresh when a Bible is replaced or the
Workspace rebuilt, as egui gives each a new `TabUi` then (its failures and Find bar go, and it
reads its Bibles again without Retry; which Details are open goes with the pane, where egui's
memory, keyed by the Tab, keeps them); it has no text field of its own (the Find bar's
field is the Tab view's, made in the window that shows the Tab), so one pane serves the Tab in
the main window and in a floating one.

- **The Bible chips**, under the header: one per Bible compared, in row order, each with ☆ (★ on
  the base; "Compare the others with KJV", `compare.base`), its abbreviation and × ("Remove KJV",
  `compare.bible`); + Bible, a menu of the library's other Bibles ("KJV — King James Version",
  or "Every Bible is shown"; the keyboard goes to its first item, or stays on + Bible when every
  Bible is shown, ↑/↓ move, Esc closes it and gives the keyboard back to + Bible, a press
  outside closes it); the Differences switch
  (`compare.differences`); and a typed range's chip ("Gen 31:50-32:2" with ×, tip "Show the
  whole chapter", `compare.clear_range`). They wrap whole onto the next line in a narrow Panel.
- **The Verse blocks**: a block per Standard Verse of the chapter (or of the typed range), a row
  per Bible: its abbreviation (the base's with a star), the Bible's own number where it differs
  ("32:1"), "not compared" beside a row in another language than the base, then its text, "—
  not in this Bible —" for an Absent verse, or "31:55 is shown at 32:1" for a merged Verse (these
  two wrap in the text column); a rule under each block. Each row's text is laid out by our text pipeline on the layout workers
  (`obs_reading::SnippetCache`, a Hebrew row right to left, at its Bible's own Text size, #292)
  and painted with `paint_glyph` (`reading::SnippetElement`); a faint bar shows until a worker
  has laid it out, and the pane asks for frames until then. The blocks are virtualized as the
  egui view is (a `HeightIndex` of estimates until a block is drawn); the last block can reach
  the top, then its overflow. With no blocks: "Go to a passage, or link this Tab to a Bible".
- **The marks**: the words that differ from the ★ base (`obs_engine::word_diff`) tinted in the
  Page tone's search-hit colour (one band per stretch of a line, a ligature whole), and ‸ (a
  `PathBuilder` stroke in the underline colour) where base words are missing, as egui draws them.
- **Following**: the blocks follow the Tab's location (its Link set, the reference box, Back and
  Forward); the wheel, the scroll bar's thumb and the keys move the Tab's Link set
  (`Workspace::user_scrolled`, each Bible through its Verse map), applied in the frame that
  follows (`Shell::comparison_reports` before the panes' Link sets, `Shell::sync_comparisons`
  after the frame's last Effects). A click in a row, or in the scroll bar's track beside it, makes
  its Bible the one the Tab's Text size controls change (`Workspace::clicked_into`), as the
  button comes up: the row beside where the button went down, as the pane was drawn then; a
  drag (past `reading::CLICK_SLOP`, the thumb's too) is no click, as egui's `clicked()`. A press
  in the track does not scroll: the thumb jumps to the pointer, and follows it, only once the
  press moves past `CLICK_SLOP` (egui's `click_and_drag` is `dragged()` from there); the reading
  pane's track still jumps as the button goes down (see its Input). Unlike egui, only a press in
  the track drags the thumb, and the drag keeps following the pointer out of the track (egui
  scrolls while any drag on the pane is in the track), and a press held still is a click however
  long it is held (egui's is a drag after `max_click_duration`; the reading pane is the same).
- **A Bible that cannot be opened** keeps its row with the plain message ("Bible unavailable: it
  could not be opened." — the base's says differences are not shown) and the error state above
  the blocks ("KJV could not be opened.", Retry, Details showing the error, #223). The failure
  is kept until Retry, as egui keeps it; Details is kept open per message, as egui keeps it in
  its memory (`ComparisonPane::details_open`): the same message again, after a Retry that read
  the Bible, shows its error still open; a different one shows folded away. A Bible is read on
  the UI thread when first compared or first opened in a Resource Tab, and kept for every Tab
  and Text Comparison (`Shell::resource_doc` and `Comparisons::docs`, the egui Shell's `doc`
  and its one `docs`) until it is removed or replaced (a replaced one is let go first, then its
  Tabs and the comparisons read it again), so a Bible open in a Tab, or read for a Tab since
  closed, is compared without reading it, a compared Bible opens in a Tab without reading it,
  and × then + Bible, or a Text Comparison closed and opened again, reads nothing; there is no
  loading state, as in egui. The tests and the `text-comparison-error` scene make a Bible
  unreadable as egui's do: its file moved away and the Bible let go (here through `Removed`).
- **The Find bar** (#175): Ctrl+F (or ⋯ → Find…) in a Text Comparison opens the Tab's bar; it
  finds in every row's text on a worker (`find::FindBar::update_comparison`, the egui
  `update_comparison`; a match is its Verse block, row and bytes), the count reads "3 of 12",
  Enter and Shift+Enter step, scrolling a match's block to the top and then within a block
  taller than the view until the match is in it; Esc closes it. Matches are painted as the
  reading pane's are. The Tab view's Find row serves both through `find::FindHost`.
- **The right-click menu** (#142): on a Verse block, its Standard Verse ("Gen 31:55") with the
  Verse actions; on a row with text, Copy with reference copies that row as shown, in its
  Bible's own numbering ("Genesis 32:1 (HNUM)") (`Shell::open_comparison_menu`).
- **Keyboard and screen readers:** the chips' ☆ and ×, + Bible and its items, the switch and the
  range chip are buttons in the Tab order, named as above; the blocks are a `Document` named
  "Text Comparison" in the Tab order (a click puts the keyboard there), and Page Down / Page Up
  (0.9 of the view), ↓ / ↑ (40 points at the Scroll speed), Home and End scroll it. Each row in
  view is a `Paragraph` named "KJV — Genesis 1:1 — base Bible — 32:1 — not compared" (its
  Bible, its Verse and its notes, as egui's) whose value is its text (or its message). A
  Parallel passage pressed from the keyboard, or a Command box command, that opens or shows a
  Text Comparison takes the keyboard to its tab (#391's keyboard-follow difference).
- **Jobs:** no new poll and no job of the engine's: the rows are laid out by the layout workers
  and the Find bar by its own thread, and the pane asks for frames while they run. The tick's one
  `Session::poll_imports` is untouched.
- **Intended differences:** a row's text is its paragraph's value (the GPUI reading pane's
  paragraphs, #380), not a TextRun per line as egui adds; the ☆ is named for what it does
  ("Compare the others with HNUM", selected on the base; egui's has only its tooltip) and the ×
  "Remove HNUM" (egui: "Remove"); the stars are not tinted on hover; ↑/↓/Home/End scroll the
  blocks with the keyboard in them, and the keys need the keyboard in the blocks (egui: Page
  Up/Down with the pointer over them); the Differences switch is `components::toggle`'s switch
  (egui's checkbox, as every egui toggle on GPUI); the error state is GPUI's (`could_not_open`'s
  look) rather than egui's framed box; "— not in this Bible —" and "31:55 is shown at 32:1"
  wrap in the text column when it is narrower than they are (egui paints them on one line).
- **The Interface size (#137):** the rows' text is laid out at the Text size (or the Bible's
  own) times the zoom, and the view's points (the margins, the Bible label column, the gaps
  between rows and blocks, the labels' offsets and the scroll bar) are points times the zoom,
  as egui's `zoom_factor` draws them; a change lays the rows out again on the same Verse block
  (`text_comparison::the_interface_size_scales_the_comparison_rows`, new).
- **Shown Tabs only:** the Shell compares each frame only the Text Comparisons shown, as egui
  compares as it draws: those their dock shows (`Shell::dock_shown_tabs`, as the reading panes'
  extras; a tab dropped onto a group shows there before the engine's Panel takes it) and those
  shown in their Panels (`Workspace::active_in`; a floating window shows a Tab as it draws). One
  behind another Tab reads no Bible and makes no Verse blocks until it shows.
- **Bench:** `text-size-tools` (#459) changes the Text size over a Text Comparison until its
  glyphs are drawn at the new size (`ComparisonPane::bench_text_paint`, feature `bench`).
- **Scenes** (`tests/rendering.rs`, `COMPARISON`): `tab-text-comparison`,
  `text-comparison-add-a-bible`, `text-comparison-error`, `front-page-text-comparison`
  (1000×625, the front page's KJV, WEB and TAHOT) and `text-comparison-beside-a-passage-guide`
  (the Bibles with Matthew 3:13-14 and the BSB's Parallel passages added; a Passage Guide at
  Mark 1:9-11, "Matt 3:13-17" clicked under Parallel passages) beside the egui gallery's; and
  `text-comparison-empty`, `text-comparison-find`, `tab-text-comparison-dark-2x` and
  `tab-text-comparison-high-contrast-2x`.
- **Tests** (`tests/gpui/text_comparison.rs`, by the egui names): the `text_comparison` module of
  `shell_tests.rs` (`gen_31_32_…`, `scrolling_the_comparison_drives_linked_bibles`,
  `chips_choose_the_base_…`, `a_typed_range_shows_as_a_removable_chip`, `diff_marks_known_…`,
  `unavailable_selected_bibles_…`, `comparison_publishes_visible_bible_text_…`,
  `comparison_body_labels_use_page_colours_…`, `chip_symbols_are_in_the_chrome_fonts`);
  `page_tone_tests::every_reading_surface_follows_the_theme_with_page_tone_auto`'s Text
  Comparison surface (Page tone Auto: the blocks' page and labels in Paper in Light, Dark in
  Dark); `compare_view.rs`'s (`jn_3_16_web_differences_…`, `hebrew_rows_are_laid_out_right_to_left`,
  `chapter_layout_is_virtualized_…`, both `pending_layouts_drain_…`, `wheel_exposes_the_bottom_…`,
  `a_range_inside_a_ligature_marks_the_ligature`, `tiny_and_nonpositive_viewports_…`,
  `a_reading_doc_answers_as_a_compared_bible`); `find_tests.rs`' two Text Comparison tests and
  `find.rs`' `a_superseded_comparison_search_stops_at_the_next_row` (in `src/find.rs`);
  `resource_text_size_tests.rs`' `a_text_comparison_draws_each_row_…`; `context_menu_tests.rs`'
  `text_comparison_and_search_rows_offer_their_verse` (its Text Comparison half) and
  `comparison_copy_cites_the_rows_own_numbering`; `narrow_panels_tests.rs`'
  `a_text_comparison_beside_a_guide_wraps_…` (egui's case: the Text Comparison a Passage
  Guide's Parallel passage opens in a side Panel; egui's checks, the ASV, WEB and TAHOT chips
  inside its right edge and nothing drawn past it, plus the KJV, TAGNT and range chips too,
  each chip's left edge, the range chip under the first, no text cut short, and the side
  Panel a quarter of the reset layout, as egui's, #455);
  `guide_tests::parallel_passages_…`'s check that the Text Comparison's page shows Matthew 3:13
  under its range chip (in `tests/gpui/guides.rs`); and the Text Comparison parts of `pane_states_tests.rs`'
  `error_states_hide_the_error_until_details_and_retry_asks_again` and
  `no_tab_is_blank_in_an_empty_library`. Its part of `a11y_audit_tests.rs`'
  `every_tab_kind_names_its_interactive_nodes` (with its + Bible menu open too) is in
  `tests/gpui/a11y_audit.rs` (#398). New: `keyboard_only_text_comparison`,
  `a_floated_text_comparison_finds_and_scrolls_in_its_window`,
  `a_compared_bible_is_read_once_and_kept`,
  `a_bible_read_for_a_closed_tab_is_compared_without_reading_it`,
  `a_compared_bible_opens_in_a_tab_without_reading_it`,
  `a_replaced_bible_or_a_rebuild_starts_the_comparison_afresh`,
  `a_text_comparison_behind_another_tab_compares_when_it_shows`,
  `a_text_comparison_dropped_onto_another_group_compares_as_it_shows`,
  `a_text_comparison_dropped_in_a_floating_window_compares_as_it_shows`,
  `a_click_in_the_scroll_bar_beside_a_row_clicks_into_its_bible_without_scrolling`,
  `a_thumb_drag_beside_a_row_does_not_click_into_its_bible` and
  `details_stay_open_for_the_same_message_after_a_retry`; in `tests/gpui/guides.rs`,
  `a_parallel_passage_pressed_from_the_keyboard_takes_it_to_its_text_comparison`. Not ported:
  the `previews` screenshot test (the scenes replace it). Narrower than egui:
  `comparison_body_labels_use_page_colours_…` checks every Theme and Page tone in the test
  window's own (light) appearance; egui's OS Light/Dark loop is not driven, as GPUI's test
  windows cannot change their appearance from outside GPUI (`tests/gpui/interaction.rs`), so Follow
  system with a dark OS is not checked there (it draws Dark's palette, checked under Dark);
  `tiny_and_nonpositive_viewports_…` shrinks the window until the pane is under a row tall and
  then empty, but no lower: GPUI's layout gives no negative height (egui's -5).

## The Notes Tool, the Note editor, Copy verses and Notes export (#395)

The egui app's `shell/notes_tab.rs`, `shell/note_editor.rs`, the popup half of
`shell/annotate.rs`, `shell/copy_window.rs` and `shell/export.rs`, on the same engine data and
commands (`notes.*`, `notebook.*`, `annotation.*`, `copy_verses.*`, `notes.export`).
- **The Notes Tool** (`notes.rs`, a `NotesView` per Notes Tab): the Notebook column (All, Needs
  attention while anything is Orphaned or while it is chosen, each Notebook with its
  Show-in-text eye and count, + New notebook, Export…) beside the cards. A Notebook's
  right-click menu (and Shift+F10) offers Rename… (in place; a double-click too) and Delete…
  (moved to the default Notebook, pre-selected, or deleted; undo brings everything back). The
  cards, in Bible order or by last change and narrowed by the header's Filter box, are a GPUI
  `list`: only the cards in view are made, their text laid out by the layout workers (Note
  formatting, the reading pane's `SnippetCache`) and painted with `paint_glyph`; a faint bar
  stands in until a card's lines come back. A card's reference follows its anchor (Ctrl/Cmd: a
  new Tab); its links and Bible references are buttons over their text (a reference previews
  its Passage as the reading pane's does, read on a worker with the ★ Bible on its own row,
  #495: `a_note_card_reference_s_preview_is_read_on_a_worker_under_its_star_bible_row`); a
  Highlight card shows its style's swatch; a Note card's Note icon is its grip ("Drag to move
  this Note"), dragged onto a Resource's text (Drag and drop, below), and a Tab stop that does
  nothing from the keyboard, as egui's (`Sense::drag` is focusable and takes no Enter or Space;
  `a11y_audit::keyboard_only_note_card_grip`). Its … button and right-click menu: Go to text, Go to text in a new Tab, Move to Notebook ▸, Move to
  selected text… (the Move Note box), Highlight style ▸ and Delete. An Orphaned card offers
  Re-attach here, Keep without anchor and Delete. Empty states: Open the Library, Show every
  Notebook, Clear the filter, `space::XXXL` under the header, as egui's. A restore or its undo forgets a rename or new name half typed and
  the Delete Notebook dialog, as egui (`Shell::forget_notes_drafts`; the view forgets its own
  when next drawn).
- **Editing a card in place:** a click on a Note's text (or Enter on it) makes the Note editor
  there. It saves `AUTOSAVE_SECS` after the last keystroke on the executor's clock (one undo
  step for the pass), and when the keyboard leaves it, a press outside it, Esc or Ctrl+Enter;
  a save the User database refuses keeps the text and the error, tries again on the same timer
  (no frames while it waits) and offers Discard changes. The pass ends, saved, as soon as the
  Notes Tab is not shown (another Tab covers it, or it closes: its editor gives the keyboard
  back, so Tab never stops in a field that is not drawn), before a restore or its undo
  (`Shell::run`; also from a key or the Command box), when the main window closes and when the
  app quits or restarts; a Note that cannot be saved keeps the window open, its card shown.
  A Note card in a reading pane's Note margin is edited through the same `CardEdit`, at
  `EditPlace::Margin(tab)` (`EditPlace::NotesTool` here): one Note is edited at a time,
  wherever it is, and pressing its card in the other place moves the edit there with its text
  (the Note margin under #383).
- **The Note editor** (`note_editor.rs`; its text logic `note_format.rs`, a copy of the egui
  editor's): gpui-base's `Textarea` (IME, selection, clipboard, undo) with the Markdown drawn
  as written (text decorations: headings bold in the strong colour, bold, italics, markup
  dimmed, links and references underlined in the link colour), a toolbar (Bold, Italic,
  Heading, bulleted and numbered list, quote, link; each off, with why, where it would change
  more than it says), Ctrl/Cmd+B and +I, Ctrl+Shift+Z, Enter continuing a list or quote and
  ending an empty item, Ctrl+Enter and Esc finishing, Tab and Shift+Tab leaving the field.
- **The popup Note editor** (`note_popup.rs`): the selection toolbar's Note, the right-click
  menu's Note… and Add Note on verse, Ctrl+Shift+N. Beside the selection, in the window
  showing its Tab; the Notebook it goes into (the last used first), Save (Ctrl+Enter), Open in
  Notes and Discard; it saves on a press outside it, Esc or Ctrl+Enter, never saves only white
  space, keeps the text and the error when the save fails, and a new revision arriving under
  it never changes its quote (#259; the new revision is checked through `Shell::resource_doc`,
  the read its Tabs have just made).
- **The Move Note box** (`Shell::reanchor`): from the card menu's Move to selected text…; Move
  re-anchors the Note (undoable), Cancel or Esc leaves it. It is drawn in the window showing the
  Bible.
- **Copy verses** (`copy_verses.rs`, Edit → Copy verses…, `ShowCopyVerses`): Passages, the
  Bibles (switches), the Copy presets (a chooser, Save preset), the options, the preview (Plain
  text, Rich text, Markdown; each line laid out by the layout workers, Hebrew right to left),
  Copy plain text, Copy rich text, Copy Markdown and Print…. Rich text goes on the system
  clipboard as HTML with its plain form through the clipboard `apps/openbible` hands `run_with`
  (`SystemServices::rich_clipboard`, its `arboard` one, as egui's; #396). It is the main
  window's, over the Workspace without blocking it, a `Dialog` with its ×; Esc in it closes it
  only (#182). What it
  copies is made again only when its choices, the options or a chosen Bible change. Its Bibles
  are the one shared read (`Shell::resource_doc`, egui's `doc`): one open in a Tab, or read for
  a Tab since closed or a Text Comparison, is copied without reading it again.
- **Notes export and printing** (`export.rs`, #154): the Notes Tool's Export… menu and the
  Search Tool's Notes-mode Export… (Markdown, HTML, Print / Save as PDF). The save dialog is
  GPUI's, answered on the executor; printing writes the print page to a folder kept for the
  app's life and opens it in the browser, whose print dialog prints or saves a PDF.
- **Collections:** the Library's (#389); this ticket adds the Search Tool's Choose… narrowing
  a Library search to a Collection to the tests.
- **Text fields in the window showing the Tab** (#388): the Filter box (`Shell::tab_filter`,
  `workspace::sync_filter_box`), a Notebook's rename and new-name fields, a card's Note editor
  (in the Notes Tool or a Note margin) and the popup Note editor are made in the window that
  shows their Tab, and made again, with
  their text, when the Tab floats or docks. A field no longer drawn that still has its window's
  keyboard is not left: a rename is not committed, nor a new name dropped, until the keyboard
  goes somewhere else.
- **Frames:** the Notes Tool asks for frames only while its cards' lines are being laid out;
  the autosave and the retry are executor timers. No second `poll_imports`.
- **Intended differences:**
  - Delete Notebook's undo hint names the key of the platform it runs on (`⌘Z` on macOS,
    `Ctrl+Z` elsewhere; the egui test forces macOS's);
  - the Note editor's field shows headings at the field's size (gpui-base's decorations set
    colour, weight, slant and underline, not size);
  - Redo is Ctrl+Shift+Z everywhere (gpui-base binds it on macOS only), and Ctrl+Y redoes too
    off macOS (gpui-base's);
  - the Copy verses window's Bibles are switches and its Preset a chooser button (egui:
    checkboxes and a combo box); the window is not moved by dragging its title;
  - the export's save dialog is GPUI's (no file-type filter, no title);
  - Esc or Ctrl+Enter in a card's editor leaves the keyboard on that card's text (egui leaves
    nothing focused), so the keyboard goes on from where the user was;
  - the port of `the_note_editor_saves_white_space_as_typed` pastes its text rather than typing
    it: Tab in the Note editor's field moves the keyboard on (above), so the tab inside the
    text comes in by pasting; what it checks, the text saved as written, is the same.
- **As egui's:** the Copy verses window and the export menus show in the main window only.
- **The Interface size (#137):** a card's Note text and quote are laid out at the Text size
  times the zoom, as egui's `zoom_factor` draws them
  (`notes::the_interface_size_scales_a_notes_card_text`, new).
- **Tests:** `tests/gpui/notes.rs` (all 32 egui `notes_tests`, by the same names; the Notes Tool's
  part of `panel_fit_tests::notes_header_and_cards_fit_a_side_panel` at a 690-point window,
  as `tests/gpui/library.rs`; the Notes cards' part of
  `page_tone_tests::every_reading_surface_follows_the_theme_with_page_tone_auto`; empty states,
  Move to selected text… and no frames once idle); `tests/gpui/annotations.rs` (the popup Note's
  `annotation_tests`: `a_note_saves_on_blur_and_survives_restart`,
  `an_empty_note_is_not_saved_and_esc_saves_a_written_one`,
  `the_note_editor_saves_white_space_as_typed`, `a_note_that_fails_to_save_keeps_its_text`,
  `a_revision_arriving_under_an_open_note_never_changes_its_quote`,
  `reattach_moves_an_orphaned_annotation_to_the_selection_and_clears_its_warning`);
  `tests/gpui/copy_export.rs` (all five `copy_export_tests`); `tests/gpui/notes_keyboard.rs`
  (`keyboard_only_copy_verses`, `escape_closes_the_window_with_the_keyboard_not_the_one_behind`,
  `escape_in_the_note_editor_leaves_the_window_behind_open`, the Notes Tool from the keyboard,
  and the Notes and Copy verses parts of `every_tab_kind_names_its_interactive_nodes` as
  `every_notes_surface_names_its_controls`); `tests/gpui/floating_windows.rs`
  (`a_note_on_a_floating_bible_is_written_in_its_window`,
  `the_move_note_box_for_a_floating_bible_is_shown_in_its_window`, and a card's and the popup's
  editor moving with their Tab to a floating window and back with their text);
  `tests/gpui/context_menu.rs` (`the_verse_target_copies_with_reference_and_adds_a_note_on_the_verse`);
  `tests/gpui/library.rs` (the Search-scope half of
  `a_rule_collection_made_with_new_collection_filters_the_library_and_scopes_a_search`);
  `tests/gpui/pane_states.rs` ("Notes: empty"); `tests/gpui/tour.rs` (Esc leaves a Note being edited or
  Copy verses before it skips the tour); the egui editor's and export's unit tests in
  `note_format.rs` and `export.rs`. The highlight-card swatch test checks the swatch's
  accessible name, where egui reads its painted colour.
- **Scenes** (`tests/rendering.rs`, beside the egui gallery's frames of the same name without
  `-light-2x`): `tab-notes-light-2x`, `note-editor-light-2x`,
  `note-editor-notebook-chooser-light-2x`, `move-note-light-2x`, `copy-verses-light-2x`,
  `copy-verses-preset-chooser-light-2x`, `delete-notebook-light-2x`, `notebook-menu-light-2x`,
  `note-card-menu-move-to-notebook-light-2x`, `highlight-card-menu-highlight-style-light-2x`,
  `notes-export-menu-light-2x`, `view-menu-notebooks-in-text-light-2x`,
  `search-notebook-chooser-light-2x`, `front-page-notes-and-highlights-light-2x`; states:
  `notes-empty-light-2x`, `notes-in-a-side-panel-light-2x`, `notes-card-editing-light-2x`,
  `notes-needs-attention-light-2x`; Looks: `tab-notes-dark-2x`, `tab-notes-high-contrast-2x`.

## Drag and drop (#216)

`drag_drop.rs`: the egui Shell's `shell/drag_drop.rs`, besides the dock's own Tab drags (#432)
and a Resource dragged out of the Library launcher's pane (#478, `LibraryDrag`), which are
unchanged.
- **What is carried** (`Dragged`, GPUI's drag value `WorkspaceDrag`): a Scripture reference
  pressed in a reading pane (its first Passage in the Standard versification, worked out
  through the Bible's Verse map as the reference preview does, `references::first_target`, and
  the reference as written); the selection pressed inside (its text, from its Tab, in a
  Bible's numbering); a Library Tab row's Resource (the row, not its handle); a Note card's
  Note, by its grip. The ghost egui draws (`toolbar_look::drag_ghost`, the carried text on
  one line, 40 characters at most) follows the pointer, `space::L` right of and `space::M`
  under it.
- **Drop targets** (CONTEXT.md), as egui's `target_at`: a Panel's right quarter (a new Panel
  beside it), its Tab's text below its tab bar (`workspace.drop` with `tab`; a Search Tab
  searches for a reference as written; a Resource opens in that Tab's Panel), its tab bar (a
  new Tab in it). The target under the pointer is marked as egui's `drop_target` marks it
  (the lapis at `alpha::TINT` inside a thick lapis edge, `drag_drop::drop_mark`, which #478's
  mark now shares). Nothing drops back on the Tab it came from, and Esc cancels a drag from
  the moment it starts, before any Panel has heard it move (the window's capture of Esc, before
  any control's); the key goes on to do its usual job too (it closes the Find bar of the Tab
  with the keyboard, say), as egui's `workspace_drag` reads it without taking it. A Note drops
  only on a Resource's text, its Panel's body marked (the right quarter too, no new Panel), not on the pane's margins, the
  Tab's header or Contents (`ReadingView::text_under`); there the Move Note box asks first
  (the selection when it was dropped inside it, else the Verse or the word under the
  pointer), as Move to selected text… does. A reference with no Standard equivalent says so in
  a toast.
- **How:** each Panel's frame (`TabStrip::frame`, in every window) hears the drag move
  (`on_drag_move`) and marks its target (`Shell::workspace_drag_moved`), and lands it
  (`on_drop`, `Shell::workspace_drag_landed`); the mark is drawn by the window it is in, and
  goes when the drag ends. A drag drops in the window it was started in, as egui's (GPUI sends
  the pointer to that window while its button is held). A reading pane offers GPUI a drag on
  every press; one whose press carries nothing (it selects, or is on the scroll bar) is stopped
  as it starts, and its selection goes on (`ReadingPane::carried`). A pane of no Tab (the About
  Tab's Attribution) carries nothing, so its selection stays, as egui's `about_body` throws its
  pane's drags away. The drag draws frames only as the pointer moves; no second `poll_imports`, nothing read from disk.
- **Intended differences:**
  - a press on a reference, in the selection, on a Library Tab row or on a Note card's grip
    becomes a drag once the pointer moves past GPUI's 2 points (`DRAG_THRESHOLD`; #478's Library
    pane rows too): moved further than 2 points and let go there, it is no click. In egui
    (`interaction.rs`) a widget that senses clicks too (the reading pane, a Library Tab row)
    starts its drag past its 6-point click distance (`max_click_dist`), after
    `max_click_duration`, or once the pointer leaves it; the Note grip, which senses drags
    only, starts its drag as the press goes down;
  - a dropped reference goes where it was dropped at once: its Passage was worked out as the
    drag started, where egui waits for its reference worker (`pending_drop`).
- **Tests:** `tests/gpui/drag_drop.rs` (all nine egui `drag_drop_tests` by the same names,
  through GPUI's pointer events: `a_reference_selected_in_a_hebrew_numbered_bible_moves_an_english_one_to_the_same_verse`
  selects "Genesis 32:1" in a Hebrew-numbered Bible's own text and drags it, where egui hands
  the drag its text; and no frames once a drop has landed; a drag inside the About Tab's
  Attribution's selection carries nothing; Esc cancels a drag before it moves again, and also
  closes the Find bar); `tests/gpui/floating_windows.rs`
  (`a_resource_dragged_out_of_a_floating_library_tab_opens_in_that_window`); the egui
  `previews` (an `UPDATE_PREVIEWS` screenshot) is not ported.

## Accessibility parity (#398)

The egui accessibility audit runs on GPUI (`tests/gpui/a11y_audit.rs`; what it covers, how to run
it and the owner's screen-reader checklist are in `accessibility.md`). What it found, fixed to
match egui:

- **The keyboard leaves a control no longer drawn** (`Shell::drop_stale_focus`, and the same in
  each floating window): a control that had the keyboard and was drawn, and is drawn no more
  (the Bible's pane under Alt+H's Home), gives it to the window. GPUI sent keys from there to
  the window's root, past the app's shortcuts and Tab. A control given the keyboard before it
  is first drawn keeps it.
- **Search holds the keyboard for its results:** after Enter in the query box the Tool has it
  until the results list is drawn (the search running, a Bible being indexed, no match, the
  Grid), then the list takes it.
- **The right-click menu from the keyboard:** an action chosen with Enter or Space that shows
  another Tab (a Guide, a Tool) gives that Tab the keyboard, to its tab, as the Command box
  does, so Ctrl+W closes it, as in egui.
- **Panel separators from the keyboard** (`separators.rs`, egui's `shell/tile_handles.rs`): a
  splitter named "Resize Panels" over each divider of the dock's splits, in the main window and
  each floating window, a Tab stop after the Panels with the focus ring, lying as the divider
  does (upright between Panels side by side); ← and → (↑ and ↓) move it exactly 24 points, no
  Panel left narrower than 120 points (egui's `resize`). Each Panel's slot is recorded as the
  dock lays it out (its frame with the frame's margin and border), so the sizes a key reads are
  the dock's own. A key reads them when it comes: those the last key gave until a frame lays a
  Panel of the split out anew (then the layout, which may be a drag or a Layout restored), so
  keys faster than frames each move it; a Panel laid out anew asks for the frame that draws its
  separators there. What they keep goes with the node or window. The dock still draws and drags
  them.
- **The Command box's highlighted row** is the selection, framed in the Borders colour in High
  contrast (egui's `components::selected_row`; the frame drawn inside the row, so rows lie the
  same in every Theme), not the lapis tint (Dark's muted detail read 4.497:1 on it).
- **The User guide's lines** keep their own page (the Page tone's ground) when the Page tone is
  not the Theme's (Paper in Dark), as a Guide's snippets do (#306): its lines are drawn in the
  tone's colours on the chrome's surface, which made the page's ink 1.01:1 there. They keep the
  chrome's surface only when the tone's ink, links, accent and verse numbers all read on it.
  egui's User guide drew the same way and its audit, which reads text shapes, not glyph
  quads, did not see it; it keeps its lines' own page the same way since #462.
- **The Timeline's grid lines** (#392) are strokes the labels cross (a border with no fill), as
  egui's `line_segment`s: drawn as fills, a label's glyph where a line crosses it read as drawn
  on the line, black on #8c8c8c (6.25:1) in High contrast light and white on #777777 (4.48:1)
  in High contrast dark, where AAA needs 7:1. The same hairline in the same colour.
- **The toolbar's hidden-Launcher anchor** (a 1-point button a pane opened from the toolbar's
  end hangs from) is presentational, not an unnamed button.
- **Customize toolbar's focus** is observed for headless tests (`.test_support().track_focus`).
- **Intended differences:** a header's Filter box is named for its Tab ("Filter Keyboard
  shortcuts"), where egui's is "Filter"; GPUI's Link set chip is a button with the set's mark,
  not a filled chip, so the chip-text check of egui's colour test has nothing to read.
- **Where the audit differs from egui's** (`accessibility.md` has the detail): a text field's
  focus ring may be 12 points bigger than its node, not 8 (the node is the editing area inside
  the frame's padding); the contrast test reads laid text too but not SVG icons (egui's icons
  are glyphs it reads), and takes each glyph's background under the glyph (egui's, under its
  row's middle); like egui's, it takes fills, not strokes, as backgrounds. The names and
  contrast tests also open the Guides, the Factbook, the Atlas, the Timeline and the
  Cross-references Tool (#468) with no Key (in an empty Library), which egui's do not.

## Menus, popovers, dialogs and toasts; the + menu, Aa and Tab drags (#432)

The chrome's interactive gaps left by #378 and #385. Every menu, popover, dialog and toast was
audited against egui; those already right were left alone.

- **Menus and popovers:** each opens (a click, or Enter or Space on its control), closes on
  Escape and on a press outside it, and gives the keyboard back to the control that opened it.
  The menu bar's menus, the toolbar's menu, » More launchers, the Launchers' panes and the +
  menu are `gpui-base` `Popover`s (`menus.rs`); the Tab header's menus (Link set, Parallel
  resources, Filters, Interlinear lines, Aa, ⋯ and its Add to Favorites folder, a tab's
  right-click menu) keep their `MenuState`, the appearance windows' drop-downs `popups.rs`, and
  the Tools' menus their own (#386, #394–#397). The Command box's dropdown and the right-click
  menu leave the keyboard where it was before them. The Library's row menu opened its
  Collections submenu with the keyboard on a first item that is not drawn when there is no
  Collection yet, so Escape did nothing there; with no Collection the keyboard stays on
  "Collections".
- **The + menu** (`workspace::plus_menu`) was pinned to the window's top right and neither
  Escape nor a press outside closed it. It is a `Popover` under the + of the Panel it was
  opened from (in a floating window too), kept inside the window, with egui's rows: each
  Resource as "KJV — King James Version", then the Library, the Guides and the Tools of
  egui's `top_bar_right_ui` (each named by its command), a rule between the two (drawn with
  no Resource too, as egui's), and "Ctrl/Cmd-click opens a new split"; its Cancel row is gone, as egui's menu has none. A row opens in that
  Panel; with Ctrl (Cmd on macOS) held, in a new split beside it. The + is named "Open a Tab
  in this Panel", as egui's.
- **Dialogs give the keyboard back** (`dialogs.rs`): a dialog that takes the keyboard when it
  opens notes where the keyboard was; in the first frame it is no longer drawn, the keyboard
  goes back there, or to the window when that is gone too, as Customize toolbar… did. Only
  when the dialog still had the keyboard as it closed: one the user clicked away from leaves
  the keyboard where it is, and so does one that closes in the frame something else takes the
  keyboard (a button of it that opens a Tab leaves the keyboard with that Tab). A floating
  window that closes forgets its dialogs' notes; one drawn again in the main window (Move Note
  over a Tab docked back) takes the keyboard there anew. Help → About's window, Remove…, Import…, New and Edit Collection,
  Move Note (in a floating window too), Report a problem and the Fonts, Highlight styles,
  Visual filters and Theme editor windows; before, the keyboard was left on a control no
  longer drawn (or the window). This keeps #398's rule (the keyboard leaves a control no
  longer drawn, `Shell::drop_stale_focus`): the place a dialog gives it back to must be drawn
  in the frame the dialog closes in, else the window takes it (a dialog opened from a Bible
  that Home has since replaced in its Panel); the stale rule alone would not take it out of
  that pane, which has not had the keyboard in a frame that drew it since.
- **The Layout-name prompt** (Save layout as…, Rename…) is egui's `layout_prompt`: its box
  takes the keyboard when it opens, Enter saves, Escape or Cancel closes it, and an empty name
  leaves it open with the keyboard back in its box (egui's box asks for it every frame). Titled "Save layout as" and "Rename layout", as egui's. Before, Escape and
  Enter did nothing and Save ran with an empty name.
- **Toasts** show at the bottom of the window in its middle, `size::TOAST_RISE` above its
  edge, at most three quarters of it wide, the message in lapis, as egui's (they were at the
  bottom left, in ink). A toast takes no keyboard; Escape leaves it, as egui's (no window Esc
  closes), and it goes after `TOAST_SECS`.
- **Aa** opens the Text size row of the Tab's Text size Resource (#396), as egui's
  `text_size_button` does: Reading layout is not in egui's Aa popover (it is View → Reading
  layout), so it is not in GPUI's.
- **Dragging a Tab:** the dock's tab groups draw egui_tiles' default drag preview
  (`TabStrip::render_drop_indicator`), which nothing drew before: the Panel under the pointer
  outlined in a lapis hairline, and the part the Tab would take (the half at the edge it is
  over, or the whole Panel to join its Tabs) washed in lapis at half strength with a lapis
  hairline, corners of 1 pt.
- **The catalogue** marks the Look it opens in (`catalogue::look_name_of`, from the Look's
  chrome and page colours); it marked Light for Sepia and High contrast, Dark for High contrast
  dark.
- **Headless frames have icons:** the rendering harness's context has the app's asset source
  (`icons::Assets`), so every golden moved and was blessed again on Linux; so does the
  accessibility audit's contrast test (`support::paint::context`, since #453), so it reads the
  frames the goldens show. The icons are SVG sprites with no glyph behind them, which its
  recorder does not read (`accessibility.md`): it reads the same 444,716 text runs with them
  as without (macOS). GPUI's TestPlatform
  (`#[gpui_kit::test]`) makes its own context with no asset source and draws no pixels, so
  there is nothing to register there.
- **Intended differences:**
  - focus returns: menus are not a difference: a menu that closes gives the keyboard back to
    its control, where egui leaves it when the menu was opened from the keyboard. Dialogs
    are: egui leaves the keyboard nowhere when a dialog closes (the widget that had it is
    gone); GPUI gives it back to the control that opened it, or where it was, as #432's
    criterion asks. A dialog opened from a menu bar menu gives it back to that
    menu's button ("File" for Save Layout as…): the menu gives the keyboard to its button as it
    runs the item, before the dialog opens and notes where it is (`overlays.rs`
    `a_dialog_opened_from_the_menu_bar_gives_the_keyboard_back_to_its_menu`);
  - no dialog traps the keyboard where egui's would not: egui's dialogs are `egui::Window`s,
    which never trap it. The modal ones GPUI already had (About, Remove…, Import…, the
    Collection window, Move Note, Delete Notebook) keep their focus trap; the Layout-name
    prompt keeps blocking the pointer, as since #385;
  - the drop preview shows where the Tab would go at once: egui_tiles eases it there over about
    50 ms (`smooth_preview_rect`), whatever Reduce motion says. Where the pointer must be for
    each edge is `gpui-base`'s (its outer 35 % on each side), where egui_tiles picks the zone
    whose middle is nearest the pointer;
  - menus opened from the keyboard put it on their first item (#386), where egui's leave it on
    the control.
- **Tests:**
  - `tests/gpui/overlays.rs`: `every_overlay_opens_closes_on_escape_and_gives_the_keyboard_back`
    opens 42 menus, panes, pop-ups and dialogs as the user does (a click on their control, a
    key, a command), checks each shows, closes it with one Escape (none needs two: a field
    with the keyboard in a dialog passes Escape on, and the Command box's dropdown closes on
    the first, as egui's `clicking_a_suggestion_runs_it_and_esc_leaves_the_box`) and checks the keyboard is back
    on its control (or where it was), every dialog of the list above among them (Save layout
    as and Rename layout, Visual filters, Move Note, New and Edit Collection…);
    `every_menu_closes_on_a_press_outside` closes each menu
    and pop-up with a click in the text; `a_toast_shows_at_the_bottom_middle_takes_no_keyboard_and_goes`;
    `the_plus_menu_opens_under_its_panels_plus_and_runs_there` (the + part of the egui
    `shell_tests::menu_items_are_dispatched_through_the_command_registry`: Cross-references
    from the left Panel's + opens there, a Ctrl/Cmd-clicked Resource in a new split, and the
    menu under that +, not at the window's corner).
    `tests/gpui/floating_windows.rs`
    `the_move_note_box_in_a_floating_window_gives_the_keyboard_back_to_its_bible`: a click in
    a floating Bible's text, the Move Note box over it, Escape there, and the keyboard is back
    on the node it was on in that Bible's pane;
    `a_floating_window_closed_under_its_move_note_box_forgets_its_keyboard`;
    `overlays.rs` `an_empty_save_keeps_the_layout_prompt_open_with_the_keyboard_in_its_box`
    `a_dialog_closing_as_the_keyboard_goes_to_a_tab_leaves_it_there` and
    `a_dialog_whose_opener_is_no_longer_drawn_gives_the_keyboard_to_the_window` (with #398's
    stale-keyboard rule);
    `a_floating_panels_plus_menu_opens_under_its_plus_and_runs_in_its_panel` (the menu under
    the floating Panel's +, kept inside that narrow window; Cross-references opens in that
    Panel there while the main window's Tab is the focused one).
    The list includes the Library's row menu (by right-click and by Shift+F10; Escape gives
    the keyboard back to the row) and its Collections submenu (Escape closes the submenu and
    gives the keyboard back to "Collections"). The overlays not in the list, each tested where
    it lives, and why:
    - shown by hovering or by a selection, with no control that opens them: the Footnote
      popover and reference preview (`footnotes.rs`), the selection toolbar and a Note
      marker's preview (`annotations.rs`), a Cross-references target's popover, shared with
      the Passage Guide (#468; `cross_references.rs`, which reads it on a worker, says a failed
      read plainly and reads it again when the library changes; the Tool has no menu or
      dialog of its own);
    - opened by a key on a selection or by holding a key: the popup Note editor
      (`annotations.rs`, `notes_keyboard.rs`), the Tab switcher (`keyboard_navigation.rs`);
    - in a Tool Tab or a Tab state the default Workspace does not show: the Tools' menus and
      choosers (`search.rs` `keyboard_only_search_views`, `favorites.rs`,
      `notes_keyboard.rs`, `reading_plans.rs`, `word_study.rs`,
      `highlight_styles_window.rs`, `timeline.rs`
      `a_chips_menu_takes_the_keyboard_and_esc_gives_it_back`), the Guides' Collection
      chooser (`guides.rs`, Escape), Interlinear lines (shown only while a Bible's lines are
      on; `interlinear.rs`, Escape) and Delete Notebook (`notes.rs`, which gives the keyboard
      back itself);
    - shown only at launch or from outside: the First-run tour (`tour.rs`), the Update
      notice (`update_notice.rs`; egui's closes with its buttons, not Escape) and the Page tone
      hint (`page_tone.rs`, #482; egui's too);

    `a11y_audit.rs` `every_pane_menu_and_window_names_its_interactive_nodes` keeps its own
    list of 16 overlays (#398, egui's names test): it checks their names, where
    `overlays.rs` checks one Escape and where the keyboard goes; most are in both, and the
    tour and the Library pane while searching only there;
  - `tests/gpui/workspace.rs`
    `a_tab_dragged_by_the_pointer_to_another_panels_edge_splits_it`: a Tab's tab pressed,
    moved with the button held to the bottom of another Panel, and let go: the drop preview
    shows that Panel's lower half while it is over it, and the Tab gets a Panel of its own under
    that one, in the dock and the engine (`workspace::observed::drop_preview`, under
    `test-support`);
  - `tests/gpui/components.rs` `the_catalogue_marks_the_look_it_opens_in_in_every_look`;
  - scenes: `add-tab-menu-light-2x`, `save-layout-as-light-2x`; every golden blessed again
    with its icons.
