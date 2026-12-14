# The reading core (`obs-reading`, L5)

`crates/reading` holds what a reading pane knows without egui (ADR 0021, plan
`docs/plans/mobile-ios.md` S01), so the desktop and the Mobile app read Resources the same way.
It depends on the engine, the text pipeline (`obs-layout`, `obs-fonts`), `obs-render`,
`obs-search` and `serde`, and never on egui, eframe, winit, rfd or GPUI:
`cargo tree -p obs-reading --edges normal | grep -c egui` is `0`, and `cargo xtask layers` and
`cargo xtask wasm` check it like every library crate.

## What lives there

| Module | What |
|---|---|
| `bench` | `cargo xtask bench`'s scenarios below the UI (#19): `BenchConfig`, `BenchReport`, `ScenarioReport`, `Samples`, `run` (the reading scenarios: steady, fling, jumps, interlinear, reading-layout, find, filters, resize; then the UI's Shell-driven ones through its `shell` argument), the documents it reads (`synthetic_bible`, `synthetic_hebrew_bible`, `large_reference_doc`) and the feature scenarios' libraries (`bench::library`) |
| `doc` | `ReadingDoc`, `DocBlock`: a Resource opened as one document (units, blocks, Bible Verses, Keys), and its `ComparedBible`/`CopiedBible` impls |
| `view` | `ReadingView`: virtualized blocks, heights, scrolling anchored to a block, jumps and glides, the Current location, Footnote markers, `Frame` |
| `find` | Find in Resource (#175): `FindMatch`, `Found`, `FindSource`, `FindStatus`, and `FindBar<R>` (what is typed, its options, the matches found on a worker; `R` is the UI's rectangle for its arrows) |
| `filters` | Visual filters (#211): `FilterSource`, `OriginalBible`, `block_matches`, and `FilterPainter` (each block's matches found on a worker, their rectangles per layout) |
| `heights` | `HeightIndex`: estimated then measured block heights |
| `tokens` | The chrome's design tokens (#221) in plain points and colours (`obs_engine::Rgb`, unmultiplied RGBA `[u8; 4]`): `text`, `radius`, `stroke`, `alpha`, `size`, `elevation`, `inset`, `Chrome` and its themes, `MapColors`, the colour presets, `scale`, `mark`, `note_margin`, `chart`, `share`, the spacings; `reading_tokens`' modules re-exported |
| `selection` | `Selection`, `DocPos`, `Granularity`; selection rects, word at a point, copied text |
| `marks` | `Mark`, `MarkKind`, `marks_for`, `HighlightLooks`: Annotations over document positions |
| `interlinear` | `InterlinearSource`: what the lines under each Tagged word read |
| `workers` | `LayoutClient`, `SnippetCache`, `lay_out`: layout off the UI thread |
| `note_margin` | `split` (`MarginSplit`), `stack`, `fit`: the Note margin's text and card columns and where each card goes (#210) |
| `motion` | `SystemMotion`, `NoSystemMotion`: the operating system's Reduce motion setting (#225) |
| `palette` | `TonePalette` over `Rgb`: the six Page tone constants, `derive`, `check`, `contrast`, `text_on`, `paint` (→ `StylePaint`), `color`, `overlays`, `inks` (ADR 0012) |
| `references` | Cross-references and reference popups' data: `Queries` (a worker's queries, by key), `TargetKey`/`TargetCache`/`targets`/`standard_targets` (a reference's targets in the Standard versification), `References`, `whole_lines_height` |
| `reading_tokens` | The design tokens these modules measure with: `space`, `motion`, `size::TEXT_MIN`, `mark::FOOTNOTE_BOX`, `note_margin` (ADR 0015) |

The feature `test-support` turns on the layout workers' hold and release hooks
(`ReadingView::hold_layouts`, `release_layouts`, `worker_layouts`) for tests in dependent
crates; `obs-ui-egui` enables it in its dev-dependencies only.

## What stays in `obs-ui-egui`

Everything that paints or takes egui input: the reading pane (`pane.rs`), the glyph atlas
texture, Text Comparison and Search views, the Find bar and the Visual filters' drawing,
the Cross-references Tool and reference popups (`references.rs`), the Shell and every Tool,
and the bench's egui runner (`bench.rs`: `bench::run` and the Shell-driven scenarios of
`bench/tools.rs`, `text_size.rs`, `search_preview.rs`, `scale.rs`). `obs_ui_egui::Palette` is
`TonePalette` in egui's `Color32` (built by `From<TonePalette>`, its methods converting and
asking `TonePalette`), and `obs_ui_egui::tokens` re-exports `obs_reading::tokens` and gives
the egui types (`Vec2`, `Margin`, `Shadow`, `Color32`, its `Chrome` and `MapColors`) built
from them. `obs_ui_egui` re-exports the reading core's public names, and its `lib.rs` brings the
moved modules in by name (`use obs_reading::{doc, view, …}`), so `crate::view::ReadingView`
and the like still resolve in the painting code.

## Rules

- No egui type in `crates/reading`; a colour is `obs_engine::Rgb`, a rect `[f32; 4]`. A worker
  that finds something to draw calls a `Repaint` (`Arc<dyn Fn() + Send + Sync>`), which
  `obs-ui-egui` makes from its `egui::Context` (`crate::repaint`).
- The design-token lint (`crates/ui-egui/src/design_tokens_tests.rs`) scans `crates/reading/src`;
  its allowlist names those files `reading/<file>`. A new measurement goes in
  `reading_tokens.rs`, a chrome token in `tokens.rs` (see `docs/dev/design-tokens.md`).
- A change here is a change to what the desktop draws: the Screenshot gallery
  (`cargo xtask gallery`) and `cargo xtask bench` cover it, and its PR is a UI change (ADR
  0020 rule 4).
