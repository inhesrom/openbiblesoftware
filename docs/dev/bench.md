# `cargo xtask bench`: the performance gate

`cargo xtask bench` runs the headless bench of both UIs in release mode, the egui app's
(`openbible --bench`) and then GPUI's (`crates/ui-gpui/benches/headless.rs`, [below](#gpui-384)),
and fails if any number of either is past its threshold in `xtask/bench.toml`. Both are held to
the same thresholds until the cutover (ADR 0025, #401). `--ui egui` or `--ui gpui` runs one.
CI runs it on every pull request (the `xtask bench` job), then again with seeded slowdowns that
must fail it (below). The budgets are the #19 performance targets.

Two more benches are manual gates: the scale scenario (`--scale`, [below](#the-scale-scenario-227))
and the windowed bench (`--windowed`, [below](#the-windowed-bench-384)), the #19 targets at the
display's refresh rate in a real window, GPUI against egui.

## Scenarios

The reading scenarios drive 4 reading panes headlessly over a synthetic Torah (Genesis to
Deuteronomy, Tagged words), frame by frame at 60 Hz (`crates/reading/src/bench.rs`, below the
UI; `crates/ui-egui/src/bench.rs` runs them and adds the feature scenarios):

| Scenario | What it does | Budget |
|---|---|---|
| `steady` | wheel scrolling | ≤ 1% missed frames, no placeholders |
| `fling` | flings up and down | ≤ 5% missed frames, no placeholders |
| `jumps` | Link-set jumps | origin settles in ≤ 1 frame, followers in ≤ 3 |
| `interlinear` | every pane with interlinear lines (#143), scrolling | ≤ 1% missed, no placeholders |
| `reading-layout` | every Reading layout option on in every pane (#209: one verse per line, drop numerals, justified and hyphenated, Narrow, no headings), scrolling | ≤ 1% missed, no placeholders |
| `find` | Find next (#175) through matches far apart | ≤ 1% missed, each step ≤ 1 frame |
| `resize` | every pane's width dragged a point a frame, to and fro (#255) | ≤ 1% missed |

The feature scenarios (#183) drive the whole Shell (`crates/ui-egui/src/bench/tools.rs`):
each writes a library of synthetic Resources sized like the real data
(`crates/reading/src/bench/library.rs`) to a temporary folder, opens the feature with its
commands, pointer and keys through a headless egui context, waits (untimed) until it shows its
data, then times what a user does with it. A frame's time is `Shell::ui` plus egui's
tessellation, the UI thread's work before the GPU.

| Scenario | Data | What it does | Settle budget |
|---|---|---|---|
| `atlas` | 1,300 located places; 8–37 per chapter, 120 in each book's chapter 15 | pans and zooms the map, then the Bible moves chapter (the Atlas follows) | ≤ 6 frames |
| `search-grid` | three whole Bibles, `LORD` found in about 18,000 verses | switches to Grid and scrolls it | ≤ 1 frame |
| `search-chart` | the same search | Chart by book, then by chapter of Psalms, scrolled | ≤ 1 frame |
| `exegetical-guide` | a Tagged Hebrew Torah (10–30 words a verse) and its Lexicon | Genesis 24 word by word scrolled, then other chapters | ≤ 6 frames |
| `topic-guide` | two topical indexes of 1,000 topics; Prayer has 60 subtopics of 20 Passages each | scrolls, shows every subtopic, scrolls, switches topic | ≤ 6 frames |
| `get-resources` | a 3,000-row catalog (the live SWORD repositories list about 2,200) | types a search a key at a time, erases it, switches the type filter to Bibles and back, scrolls | ≤ 1 frame |
| `text-size` | two whole Bibles (verses of 15–35 words, one with Strong's numbers) and a whole-Bible Commentary, each in its own Tab at Psalm 119 | Ctrl+Plus and Ctrl+Minus in turn, then Ctrl+Plus held for 10 steps (a key repeat every other frame), the first Bible scrolled between | ≤ 6 frames and ≤ 100 ms |
| `text-size-tools` | the same two Bibles in a Text Comparison over Psalm 119 and a whole-Bible Search's Verses | the same presses, the Text Comparison scrolled between | ≤ 6 frames and ≤ 100 ms |
| `resource-text-size` | the first of those Bibles in two Tabs beside the second, at Psalm 119 | the first Bible's own Text size slider (#292) stepped up and down in turn, then dragged 10 steps a step a frame, the first Tab scrolled between | ≤ 6 frames and ≤ 100 ms |
| `search-preview` | the same two Bibles, the first the ★ Bible, their Search indexes built | types `LORD` (in nearly every Verse), `every man`, `said unto`, `shall be` into the Command box a key every 4 frames, Esc between | ≤ 9 frames and ≤ 150 ms |

Every feature scenario has the steady-scrolling budget: at most 1% missed frames. A settle
budget counts frames from an action until the feature shows its result (0: its own frame). A
synchronous action is a jump's origin (≤ 1 frame); work read from the library on a worker has
the #19 search budget, 100 ms (6 frames at 60 Hz). A feature scenario that cannot be set up,
or one listed in `bench.toml` but missing from the report, fails the gate.

Every feature scenario also has the #19 synchronous-work budget: at most 2 ms a frame (p99).
Work that fits in a frame but takes longer than that still fails the gate, though no frame is
missed at 60 Hz.

- `interlinear`, `reading-layout`, `find` and `resize` measure the reading panes' UI-thread
  layout, as the reading scenarios do. A `resize` frame's new width (every block's height
  estimated again, the block at the top laid out at once to keep the reader's place) is exempt
  as a jump is, and held to the missed-frame budget: before #255 it styled every block again,
  about 720 ms a frame.
- The Shell-driven scenarios measure the feature Tab's own drawing (its body, egui text
  layout included). Every timed frame must draw it. When an action's result is made off the
  UI thread or drawn afresh (the Atlas following a Link set, a Search view switched, a Guide
  moved), the frames from the action until its result shows are exempt, as #19 exempts the
  block a jump lands in. Those frames are held to the settle and missed-frame budgets
  instead. Get Resources filters and sorts its catalog on the UI thread in the frame a search
  key is typed or the type filter changes; those frames are not exempt.
- `text-size`, `text-size-tools` (#299) and `resource-text-size` (#292) time each Text size
  change in milliseconds too,
  from the key press's frame starting to the end of the first frame that draws every open
  Tab's text at the new size with no placeholder (`action_ms_max`, held to `max_action_ms`:
  100 ms). Held keys are timed from the last repeat: earlier steps' layouts must not queue up
  ahead of it. Before #299 a press styled every block of each whole-Bible Tab again on the UI
  thread, about 700 ms.
- `search-preview` (#295) times each query in milliseconds the same way, from its last key's
  frame starting to the end of the first frame drawing the Command box's Search preview hits
  for it, every Verse's text laid out: the 80 ms debounce, the search on a worker
  (`JobMode::default_for_host`, as the app runs it), the text pipeline's layout of the Verses
  on its workers and the frame showing them. The synchronous work timed is the Bible Tab under
  the dropdown's; the dropdown itself is held to the missed-frame budget with the whole
  Shell. About 120 ms on a 16-thread Ryzen (#295).

## GPUI (#384)

`cargo bench -p obs-ui-gpui --bench headless` (`cargo xtask bench --ui gpui` runs it) is the
same reading scenarios drawn through GPUI: four bare `ReadingPane`s, 480 × 900 points each, side
by side in one window over the same synthetic Torah, frame by frame at 60 Hz, paced in real
time. A frame is GPUI's whole `Window::draw` of them (layout, prepaint and paint, our glyphs
through `Window::paint_glyph` with the platform's own text system rasterizing them: Core Text on
macOS, cosmic-text over the bundled fonts on Linux), the counterpart of the egui bench's views
and atlas quads. It runs on GPUI's `HeadlessAppContext` (its test platform with a real text
system and no renderer), so, as egui's, it stops before the GPU. It is a bench target, not part
of the app: it needs GPUI's test support, a dev-dependency of `obs-ui-gpui`, and reads the
synthetic Bible from `obs_reading::bench`, as egui's does. It turns off what the reading
panes record of each painted block for the tests (`reading::observed::record_paragraphs`):
the app records nothing, and since each block's record lists its links (#494), it took about
ten times the frame.

- The scenarios: `steady`, `fling`, `jumps` (Link-set routing through the engine's
  `Workspace`, the origin jumping at once and the followers following off the UI thread, as
  egui's), `interlinear`, `reading-layout`, `find`, `filters` and `resize`, with egui's
  budgets.
- The panes share one 2 ms layout budget a frame, as the egui bench's do
  (`reading::bench_budget`, only built with `obs-ui-gpui`'s `bench` feature). **The app does
  not:** in both apps each pane has a 2 ms budget of its own (egui `pane.rs`, GPUI
  `reading.rs`), so a frame with four Panels may spend about 8 ms laying out on the UI thread,
  and #19's 2 ms a frame (p99) is not what the app holds. Measured with each pane given its own
  budget, as the app does, GPUI's `resize` spends p99 2.1 ms a frame on Linux (Ryzen 7 7840HS)
  and 4.0 ms on macOS (Apple M-series, loaded), both over 2 ms; with the shared budget, the
  gate's, it is within it. The headless gate therefore does not see the app's real per-frame
  layout; the windowed bench reports it (below). **Decided (#461):** the per-pane budget stays
  as it is in both UIs; neither app changes how it lays out, the headless gate keeps its one
  shared budget (so both UIs' benches compare alike), and the windowed bench reports every
  pane's layout together, not held.
- The Shell-driven feature scenarios (#459, `benches/headless/feature.rs`): the real GPUI Shell
  in a 1400 × 900 window over the egui bench's fixtures, driven by the same inputs (keys, clicks
  and wheel events dispatched to the window), each checked to have drawn its result (the
  requested text size in every Tab's glyphs, the typed query's hits in the Command box's rows,
  each Verse's text laid out and its glyphs painted through the text pipeline, the filtered
  catalog rows). The feature Tab's own work a frame, its element's build, `request_layout`,
  prepaint and paint (`obs_ui_gpui::feature_bench`, feature `bench`, as egui's `TimedTab`), is
  held to the 2 ms budget; an action's settle frames and milliseconds as egui's. GPUI's layout
  solve (taffy, for the whole window, between those calls) is not in it, where egui's `TimedTab`
  includes egui's layout: it counts only in the frame's CPU time and missed frames. These
  scenarios' reading panes each lay out within their own 2 ms, as in the app (and as egui's
  Shell scenarios do): the reading scenarios' shared budget ends with each of their frames
  (`reading::bench_budget::shared`). Held: `text-size`, `text-size-tools`,
  `resource-text-size` and `search-preview`.
- Not held on GPUI yet, so reported and not held (`[gpui] not_yet` in `xtask/bench.toml`, with
  the numbers there): `atlas`, `exegetical-guide`, `search-grid`, `search-chart` and
  `topic-guide`, driven (`--only NAME`) but over budget on Linux with #499's work in (#500,
  #501): synchronous p99 5.79, 3.39, 4.09, 3.67 and 3.03 ms a frame; `get-resources`, within
  2 ms on the 16-thread Ryzen (1.55–1.70 ms) but 2.16 ms on CI's 4-vCPU runner, so not
  reliably within it on CI's hardware; and the text GPU memory
  (GPUI's sprite atlas is its own; the headless test platform does not tell its size;
  [below](#text-gpu-memory-on-gpui-459)). A scenario in `not_yet` that the GPUI bench measures
  fails the gate, so the list shrinks as they land. CI drives each of them alone
  (`--quick --only NAME`) after the gate, so a driver that no longer reaches its result fails;
  their numbers are not held. **Decided (#499):** #19's 2 ms a frame stays their goal, and each
  stays in `not_yet`, with its number, until it meets it. The cutover does not wait on this
  list: its bar is the windowed bench at the display's refresh rate (#371's checklist,
  [below](#the-owners-120-hz-check-372-386)), where what counts is frames missed, not a
  headless budget.
- **Missed frames are reported on GPUI, not held** (`[gpui] hold_missed_frames = false`): the
  gate prints each GPUI missed-frame budget broken as `WARN …: reported, not held` and fails
  on none, in every scenario, the reading panes' too. It holds GPUI to the rest: synchronous
  work, settle frames, placeholders, the UI-thread layout and each action's milliseconds.
  **Decided (#459):** the headless bench's missed frames depend on the runner's cores. On CI's
  runner (GitHub's `ubuntu-latest`, 4 vCPUs) `text-size`, `text-size-tools` and
  `resource-text-size` missed 6.04%, 4.15% and 5.47% of their frames, where the 16-thread Ryzen
  misses within 1%; their synchronous work was within 2 ms on both. GPUI's missed frames are
  held by the owner's windowed run on real hardware (#384's owner step, the cutover's bar,
  [below](#the-owners-120-hz-check-372-386)). egui's missed frames stay held in the gate.

### Text GPU memory on GPUI (#459)

`[budget] max_text_gpu_mib` (32 MiB, #19) is held for egui, whose bench counts the glyph atlas
it uploads. GPUI's report leaves it out and the gate does not hold it: GPUI keeps its sprite
atlas in each renderer (`gpui-pre-wgpu`'s `wgpu_atlas.rs`, `gpui-pre-apple`'s `metal_atlas.rs`,
`gpui-pre-windows`'s `directx_atlas.rs`) and `PlatformAtlas` tells no size, and the headless test
platform has no renderer. What can be measured is the atlas's logical texture storage, by a
counter of its pages in the renderer: a diagnostic one on Linux (wgpu over lavapipe, under
Xvfb, 2,000 Resources) counted 5 MiB (a 1024 × 1024 page each of monochrome and colour
sprites) through the Library scrolled 180 steps, glyphs and icons together: under the 32 MiB.
That needs a patch to GPUI's renderers, and is the textures' size, not the driver's memory:
holding it in the gate is the owner's decision (#459).

## The seeded slowdowns

CI runs the gate six more times, each with a seeded slowdown that must fail it, on a
threshold: the step passes only when the run exits non-zero and its output says
`performance threshold(s) exceeded` (a panic, a build error or the OOM killer fails it):

- `OBS_BENCH_SLOWDOWN_MS=3` adds 3 ms to every reading layout (`obs_reading::set_layout_slowdown`,
  the layout both UIs share), once with `--ui egui` and once with `--ui gpui`.
- `OBS_BENCH_FEATURE_SLOWDOWN_MS=3` adds 3 ms to every frame of each feature Tab, which still
  fits in a 60 Hz frame, once with `--ui egui` and once with `--ui gpui`; GPUI's step also
  requires each held Shell scenario (`text-size`, `text-size-tools`, `resource-text-size`,
  `search-preview`) to fail on its own synchronous budget.
- `OBS_BENCH_ACTION_SLOWDOWN_MS=3` adds 3 ms to each feature Tab only in an action's own
  frame: in Get Resources, each frame its catalog query or type filter changes; in the
  Search preview, the frame its query's last key is typed. Once with `--ui egui`, once with
  `--ui gpui` (where `search-preview` must fail on its synchronous budget; GPUI's
  `get-resources` is not held yet).

The GPUI one, by hand (Linux, Ryzen 7 7840HS, pinned to 4 cores with `taskset -c 0-3`):

```
$ OBS_BENCH_SLOWDOWN_MS=3 cargo xtask bench --ui gpui
…
bench (gpui): WARN resize: 99.17% missed frames (max 1%): reported, not held ([gpui] hold_missed_frames)
bench (gpui): WARN resource-text-size: 6.25% missed frames (max 1%): reported, not held ([gpui] hold_missed_frames)
bench (gpui): WARN text-size: 6.04% missed frames (max 1%): reported, not held ([gpui] hold_missed_frames)
bench (gpui): WARN text-size-tools: 3.72% missed frames (max 1%): reported, not held ([gpui] hold_missed_frames)
bench (gpui): REGRESSION jumps: all panes settled in 6 frames (max 3)
bench (gpui): REGRESSION UI-thread layout p99 4.01 ms (max 2)
bench (gpui): REGRESSION find: synchronous work p99 4.58 ms a frame (max 2)
bench (gpui): REGRESSION resize: synchronous work p99 4.69 ms a frame (max 2)
xtask: 4 performance threshold(s) exceeded
```

## Running it

- `cargo xtask bench`: the gate, as CI runs it, both UIs; `--ui egui` or `--ui gpui` runs one,
  `--quick` shorter scenarios. The reports go to `bench-report-egui.json` and
  `bench-report-gpui.json` in the target folder (`CARGO_TARGET_DIR`, else `target/`).
- `cargo run --release -p openbible -- --bench --quick`: egui's, shorter, for a quick look;
  `--no-shell-scenarios` leaves out the feature scenarios, `--json OUT` writes the report.
- `cargo bench -p obs-ui-gpui --bench headless -- --quick [--json OUT] [--reduce-motion]`:
  GPUI's, the same way; `--only NAME` runs one Shell-driven scenario alone (one not held
  too: `atlas`, `exegetical-guide`, `search-grid`, `search-chart`, `topic-guide`,
  `get-resources`) and prints its report.
- `cargo test -p obs-ui-egui -- every_shell_scenario`: every feature scenario sets up and
  shows its feature (unpaced, a few frames each).
- `cargo test -p obs-ui-egui -- get_resources_holds`: catalog filtering frames count toward
  the 2 ms budget.

## The scale scenario (#227)

`cargo xtask bench --scale` runs the app over a library of 2,000 Resources, as Get Resources
makes possible, and holds it to `[scale]` in `xtask/bench.toml`: the egui app, then the GPUI
app (#459; `--ui egui` or `--ui gpui` runs one). It is a manual gate, not run in CI: its
library is about 22 GB of `.obr` files and Search index caches, more than a CI runner's disk.
Run it before a release, and after any change to the launch, the Library Tab, Library search
or the Passage Guide.

- `cargo xtask bench --scale [--ui egui|gpui|both] [--dir DIR] [--quick]`: the gate. Both UIs
  run over one library. The library is generated under
  `DIR` (default `target/bench-scale`) the first time, in seconds, and kept for later runs
  (it is made again when the generator or the Search index format changes). On a filesystem
  that clones files (APFS, Btrfs, XFS) its copies share their data, so it takes about 4 GB of
  disk; elsewhere the full 22 GB. Delete the folder when done. `DIR` must be new, empty or
  a scale folder from an earlier run (it has a `stamp` file): any other folder is refused,
  never cleared.
- `cargo run --release -p openbible -- --bench --scale --dir DIR [--resources N] [--quick]
  [--json OUT]`: egui's scenario alone, with a smaller library for a quick look (the gate
  needs 2,000).
- `cargo run --release -p openbible --features bench-windowed -- --bench-scale-gpui --dir DIR
  [--resources N] [--library] [--get-resources] [--library-search] [--passage-guide]
  [--six-panel-rss] [--json OUT]`: GPUI's alone, cold start only or with the steps asked for
  (the gate asks for all). It opens a real window, so it needs a display with frames (on
  Linux without one, Xvfb; a Mac whose display sleeps delivers none).

The library (`crates/ui-egui/src/bench/scale.rs`) mixes kinds as the live SWORD repositories
do: 880 whole Bibles and New Testaments of about 25 words a verse (one in eight with Strong's
numbers), 120 Commentaries about the size of Jamieson-Fausset-Brown, 80 Dictionaries about
Easton's size and 40 Lexicons about Strong's size, in about 40 languages, plus a People & places
index. Fifteen templates are built once with their Search index caches, then copied under
2,000 identities (`obs_store::copy_obr_as`, `obs_store::copy_search_index_as`). Every app
folder (library, User database, caches, logs, Starter library) is inside `DIR`, so a run never
reads or writes the user's own.

The app is launched once to save the default layout as the Last session (a returning user),
then again for the measured run, from `main`:

| Measure | What it is | Budget |
|---|---|---|
| cold start | `main` to the first frame drawing the ★ Bible's text | ≤ 3 s (twice #19's 1.5 s) |
| Library filter | each key typed into the Library Tab's Filter box, to the frame showing the list | ≤ 50 ms |
| `scale library` | the Library Tab typed into, then scrolled | the feature budgets: ≤ 1% missed, sync ≤ 2 ms p99, ≤ 1 settle frame |
| peak RSS | the process's resident set, at its peak over the run, with 6 Panels open at the end | ≤ 500 MB (476.8 MiB) |

Get Resources (its catalog typed into and scrolled), a Library search for `lord` across every
Commentary, Dictionary and Lexicon, and a Passage Guide (Romans 8:28, then moved to 9:1) are
measured and reported, not gated: the regular gate holds their per-frame budgets. On Linux the
peak RSS is the kernel's; on macOS a thread samples the resident set (`ps`) every 250 ms.
Where the resident set cannot be read (Windows, which has neither), the peak is 0 and the
gate fails: memory not measured is not memory met.

### On GPUI (#459)

GPUI's run (`openbible --bench-scale-gpui`, `apps/openbible/src/bench_scale_gpui.rs` and
`obs_ui_gpui::windowed_bench`, feature `bench-windowed`) is the real GPUI app in a real window
over the same library: a preparation process saves the Last session, then the measured
process launches from `main`, proves the Last session was restored and waits for the ★ Bible's
own glyphs (not chrome or a placeholder), then takes egui's steps with real keys and wheel
events, each checked on screen before the next: the Library's Filter typed and erased a key at
a time and the list scrolled both ways; Get Resources the same (over a catalog written fresh
for the run, so it is not refreshed); the Library search, until its results are drawn; the
Passage Guide opened and moved, until every section is drawn; then six Panels, each Bible's
text drawn. The peak RSS is the kernel's (Linux) or sampled (macOS) over the whole run.

It is held to `[scale]` less `[gpui] scale_not_yet`: the Library's frames (the run times its
keys and scrolls it but does not record its frames yet), and the peak RSS, which is over the
cap. Both are reported. The Library's frames measured fail the gate until they leave the
list. The peak RSS within the cap only warns (`WARN … report it to #459`): a run on real
hardware (Metal, or a hardware Vulkan driver) may meet the cap that every Xvfb run breaks, so
the budget stays in the list until the owner decides.

**Decided (RSS, #459):** #19's cap, 476.8 MiB, stays, and this run's peak stays reported, not
held. Under Xvfb GPUI renders with lavapipe, a software Vulkan, so its textures and buffers
count in the app's own resident set, where a hardware GPU keeps them outside it. **Nothing
holds GPUI's RSS to #19's cap yet.** The owner's windowed run on real hardware (#384's owner
step, [below](#the-owners-120-hz-check-372-386)) reports each UI's peak RSS in its
`summary.md` and checks none; the owner compares GPUI's with egui's and with the cap. That run
is 4 synthetic Bibles in 4 Panels, not #19's 2,000 Resources with 6 Panels: for #19's own
measure the owner runs `cargo xtask bench --scale --ui gpui` on real hardware.

On Linux (Ryzen 7 7840HS, under Xvfb, software rendering, 60 Hz), 2,000 Resources, at
`master` 4f0afbbf. The Library search and the Passage Guide read the library and its Search
indexes from disk: **cold** is a run with them dropped from the page cache first
(`posix_fadvise(DONTNEED)` over the 20 GiB library), **warm** the run right after it.

| | GPUI cold | GPUI warm | Budget |
|---|---|---|---|
| cold start | 1,888 ms (launch 907 ms) | 1,898 ms (launch 911 ms) | ≤ 3 s |
| Library filter, slowest key | 30.9 ms (median 22.9 ms) | 30.7 ms (median 15.6 ms) | ≤ 50 ms |
| Get Resources filter, slowest key | 28.6 ms | 22.4 ms | reported |
| Library search `lord` (240 Resources, 192,434 hits) | 2,015 ms | 579 ms | reported |
| Passage Guide opened / moved | 3,334 / 186 ms | 1,647 / 193 ms | reported |
| RSS with 6 Panels (peak) | 626 MiB | 621 MiB | ≤ 476.8 MiB, not held |

RSS after each step (cold), MiB: startup 423, Library 462, Get Resources 474, Library search
567, Passage Guide 626, 6 Panels 625. The growth is anonymous memory (file-backed RSS stays flat).
Measured and ruled out as its cause: GPUI's glyph atlas (5 MiB, constant while the Library
scrolls), its line layout caches and Cosmic's pending glyph images (steady), the Library Tab's
row geometry and focus handles (under 0.2 MiB). Measured contributions, by diagnostic builds
not in the app: the Library search opening every Search index before its worker (about
36 MiB), then grouping its 192,434 hits (about 19 MiB); the Passage Guide keeping every
Commentary's whole navigation (about 38 MiB).

### Results (egui)

On a Mac mini (Apple M6, 16 GB), 2,000 Resources and a People & places index, 60 Hz, before
and after the fixes made with the scenario (before: the same harness over the earlier code,
`--quick`; after: five runs, `--quick` and full, with other builds running on the machine):

| | before | after |
|---|---|---|
| cold start | 2,462 ms | 1,073–1,462 ms |
| Library filter, slowest key | 23 ms | 5.7–12 ms (median 0.9–2.4 ms) |
| Library Tab, synchronous work p99 | 6.0 ms (over 2 ms) | 0.45–1.0 ms |
| Library search `lord` (240 Resources, 192,434 hits) | 837 ms | 398–976 ms |
| Passage Guide opened / moved | 2,016 / 124 ms | 970–2,136 / 103–179 ms |
| RSS with 6 Panels (peak) | 792 MiB | 391–426 MiB |

The gate holds cold start to twice #19's floor-machine target (1.5 s). Of the launch, the
scale library itself costs about 0.4 s over one of 100 Resources: reading 2,000 manifests
(about 0.2 s) and checking 2,000 Search index caches (about 0.2 s). Doing either on several
threads made it about three times slower on macOS, so both stay on one.

The fixes:

- **Preferred order** (`obs_engine::Library`): each Resource's rank was a linear search of
  the saved order, and applying it re-inserted every Resource one by one, quadratic in the
  library's size; ranks are now a map and the order is applied in one pass. Recording the
  known Resource names at launch (`reanchor`) checks a set, not a list.
- **The Library Tab** lays out only the rows in view (every row keeps its place, for dragging
  and drop lines), instead of all 2,000 every frame.
- **The Passage Guide** keeps each Commentary's Passage Keys compact (`CommentarySections`:
  sorted, each unit id once), about a fifth of a reading Tab's navigation, so 120
  Commentaries' stay in memory.
- **Library search** moves each Resource's hits into the result rows instead of copying them,
  and closes each Search index once searched: a search finding 190,000 paragraphs no longer
  holds them twice or every index's page cache at once.

## The windowed bench (#384)

`cargo xtask bench --windowed` runs the GPUI prototype's windowed scenario
(`prototype/gpui-shell/scenario.json` on the `prototype-gpui-instead-of-egui` branch, less its
screenshots) in a real window, in the GPUI app and in the egui app, alternating, and writes
each run's JSON report and a summary, GPUI against egui. It is a manual gate (ADR 0025 rule 9,
the cutover bar): it needs a real display, and only a real display's numbers count (frame
pacing differs on Xvfb; a window that is hidden, covered or on a sleeping display gets no
frames, and the run stops after 30 s without one).

It builds the app with both UIs (`cargo build --release -p openbible --features
bench-windowed`), writes four synthetic Bibles to `bench-windowed/library` in the target folder
the first time (two whole English Bibles, the first with Strong's numbers, a Hebrew Torah of
TAHOT's size and a third English Bible: `openbible --bench-windowed-prepare DIR`), then runs
`openbible --bench-windowed --ui gpui|egui` over them.

The scenario, the same script in both UIs: the four Bibles side by side, each in a Panel of its
own, all in Link set A, in a 1400 × 900 window, Light, motion reduced (jumps land at once),
no User database. Once every Panel shows its text: still 60 frames; the leader scrolled 600
frames at 12 points a frame; flung three times (150 points a frame, slowing by 6 % a frame,
then 20 still frames, counted `idle` so the fling's share is of moving frames only); jumped (`tab.go`) to Psalm 119:1, John 3:16, Isaiah 53:1, Romans 8:28,
Genesis 50:1, Revelation 22:1, Exodus 20:1 and Matthew 5:1, 30 frames each; scrolled back 300
frames; still 30 frames. The scroll is trackpad scroll events over the leader, applied in full
the frame they arrive; the followers follow as they do for a user. Every frame is drawn.

Measured, by phase (`idle`, `scroll`, `fling`, `jump`, and `all`):

| Measure | What it is |
|---|---|
| frame interval | from a frame's start to the next's: what the user sees. A frame is **missed** when its interval is over 1.5 refresh intervals, and counts once however many refreshes it took (a 50 ms hitch at 120 Hz is one missed frame, not five: the same for both UIs, so they compare, but lenient against a target in refreshes); the `jump` phase's frames include the 29 still frames after each jump, while its followers settle; intervals over 1 s are stalls, counted apart (`stalls_over_1s`, in the summary's interval table). |
| UI-thread layout | each frame's synchronous layout on the UI thread, every reading pane's together (each pane within its own 2 ms, as in the app: GPUI's panes tally it with the `bench` feature, egui's views keep their last frame's). Reported against #19's 2 ms (p99), not held: the app's budget is per pane (#461). |
| frame work | from a frame's start to the end of the UI's paint: GPUI's Shell painted (`obs-ui-gpui`'s `bench` feature), egui's UI pass. egui's report has eframe's own CPU time of each frame beside it (the UI pass, tessellation and the GL calls, not the swap); GPUI has no such hook. |
| Link-set follow | after each jump, the frames until every follower shows its place (no placeholder, not waiting for a layout); 0 is the jump's own frame. A jump not settled in 30 frames is counted apart. An entry-keyed Lexicon follower is not measured: it settles off the UI thread only once #433 lands (the report says so). |
| load | the window's drawn size (`window_drawn`, beside the asked `window`: a tiling desktop may tile it smaller) and, GPUI only, the glyphs its reading panes painted each frame (`glyphs`: the `bench` feature counts them; egui's pane has no such hook). #372's check wants about 2,800 a frame. |
| CPU | the process's CPU time, every thread, over the scripted frames, and per frame (Linux `/proc`, `ps` on macOS; none on Windows) |
| RSS | the process's peak resident set (Linux's peak; sampled every 250 ms elsewhere) |
| startup | from `main` to the first frame begun, the first frame painted, and every Panel showing its text |

The display's refresh rate is read from Hyprland (`hyprctl monitors -j`, the focused
monitor), wlroots compositors (`wlr-randr`, the first output), X11 (`xrandr`, the primary
output), macOS (`system_profiler SPDisplaysDataType`) or Windows (`Win32_VideoController`),
else `--hz` gives it (else 60, with a warning). Outputs at different rates bring a warning
naming the one taken. GPUI's own reading of the window's display (`ui_refresh_hz`, as of the
run's last frame) is in its reports, and the run **fails** when it is more than 5 % from the
rate the frames were timed at (a 120 Hz display read as 60 Hz lets a frame take 25 ms before
it counts as missed), naming the `--hz` to give. X11 does not tell GPUI the rate: there the
check warns, and the rate is xrandr's primary output's.

The run fails unless the GPUI runs meet #19, each run counting: at most 1 % of frames missed
while scrolling and while flinging, and no stall there (#372's 120 Hz check: a stall is left
out of the missed share, so it fails the check on its own), and every Link-set follower settled
within 3 frames of each jump, every jump going (`tab.go` refusing one fails it) (#386). The
egui runs are measured beside it, not held.

The app's UI-thread layout a frame (every Panel's together) is checked against #19's 2 ms p99
and reported as `PASS` or `WARN`, never `FAIL`: the app gives each pane 2 ms of its own by
design, and #461 keeps that rule in both UIs, so holding the sum to 2 ms would fail the
cutover bar on a rule the app does not have, not on a regression.

- `cargo xtask bench --windowed [--ui gpui|egui|both] [--runs N] [--hz N] [--quick]
  [--out DIR] [--no-build]`: both UIs once by default. `--runs 3` alternates GPUI, egui three
  times; the summary takes each measure's median over runs, the checks each one's worst.
- `--library DIR --bibles a,b,c,d`: four Bibles of a library of your own instead (read only;
  nothing is written to it), the leader first, such as
  `--library ~/.local/share/OpenBible/library --bibles kjv-strongs,web,tahot,tagnt`.
- Out: `bench-windowed/run-<time>-<host>/` in the target folder (or `--out`):
  `system.txt` (what it ran on), `gpui-N.json`, `egui-N.json` (every frame's interval and work
  under `raw`), each run's log, and `summary.md`, which is also printed.

### The owner's 120 Hz check (#372, #386)

On the owner's 120 Hz desktop (Linux), before the cutover:

1. Log in to the desktop session itself (not over SSH, not Xvfb). Set the monitor the window
   opens on to 120 Hz, and leave nothing else running that draws (a video, a game, a build).
   On a tiling desktop (Hyprland, Sway, i3), make the app's window float at its own size
   (Hyprland: `windowrulev2 = float, title:^(Open Bible Software)$`), or it is tiled smaller
   and draws less text than #372 asks.
2. In the repository, at the commit to check:
   `cargo xtask bench --windowed --runs 3`
   It builds the app, then opens its window six times (GPUI, egui, three times over), about
   20 s each. Keep each window in front and uncovered until it closes by itself; do not move
   the pointer over it or touch the keyboard.
3. Check the header it prints: `display_hz: 120 (…)` read from the right source (Hyprland,
   wlr-randr or xrandr). If it says `assumed`, run again with `--hz 120`. The summary's line
   "GPUI reads the display as 120.0 Hz" should agree; when it is more than 5 % off, the
   `GPUI refresh` check fails and names the `--hz` to run again with.
4. Read the end of `summary.md` (printed, and in the folder it names), `## #19 checks`:
   - **Pass:** `PASS GPUI refresh: …`, `PASS GPUI scroll: …% of frames missed, 0 stalls over
     1 s (at most 1% and no stall…), N glyphs a frame`, `PASS GPUI fling: …`,
     `PASS GPUI Link-set follow: followers settled in at most N frames, 0 jumps never (at most
     3…)`, and the command exits 0 (`bench --windowed: reports and summary in …` with no
     `FAIL` line).
   - `PASS GPUI load: N glyphs a frame while scrolling …, the window drawn 1400 × 900 as
     asked`. A `WARN` here (under 2,500 glyphs, or another window size) means the run was
     lighter than #372's: float the window (step 1) and run again.
   - `GPUI UI-thread layout a frame …` is `PASS` or `WARN`, never `FAIL` (the budget is per
     pane, #461); note its p99 in the report to #384.
   - `SKIP … entry-keyed Lexicon` is expected until #433.
   - Note GPUI's `Peak RSS (MiB)` beside egui's and compare them: the run reports it and
     checks nothing, and it is over 4 Bibles in 4 Panels, not #19's 2,000 Resources with 6
     Panels (476.8 MiB). Nothing holds GPUI's RSS yet (#459): the scale run's, under Xvfb, is
     reported only.
5. Look at the frame interval table, `scroll` and `fling` rows: GPUI's `p50_ms` near 8.33 and
   its `missed_pct` beside egui's in the same run, which #372 compares against.
6. Optionally again over the real Bibles:
   `cargo xtask bench --windowed --runs 3 --library ~/.local/share/OpenBible/library --bibles kjv-strongs,web,tahot,tagnt`.
7. Attach the folder's `summary.md` and `system.txt` to #384 (and the JSON files if a check
   failed).
8. #19's own memory measure, on the same machine and desktop session (real hardware, not
   Xvfb): `cargo xtask bench --scale --ui gpui` ([The scale scenario](#the-scale-scenario-227);
   its 2,000-Resource library takes about 4 GB of disk where files are cloned, 22 GB
   elsewhere). Note its `scale: peak RSS … MiB` line against
   #19's cap of 476.8 MiB and beside egui's (`--ui both` runs egui too), and attach its report
   to #384: it is reported, not held (`[gpui] scale_not_yet`), so the owner decides whether it
   meets the cap or waives it.
