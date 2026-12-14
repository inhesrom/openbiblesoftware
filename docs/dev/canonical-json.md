# JSON bytes that do not depend on the UI (#424)

GPUI turns on `serde_json`'s `preserve_order` feature (and `raw_value`; a whole-workspace build
also gets `unbounded_depth`, from xtask's `cargo_metadata`), and cargo unifies features across a
build. So:

- **GPUI build** (`--features gpui`), and **every whole-workspace build** (`cargo test
  --workspace`, `cargo xtask ci`): a `serde_json::Value` object keeps its keys in insertion
  order, or in the order of the text it was parsed from.
- **egui build** (the default app, `cargo test -p obs-engine`): the same object's keys are
  sorted.

Typed structs are not affected: they are written in field order either way, so
`Resource::content_hash` and every record written from a typed struct is the same in both.

## The rule

- JSON text built from a `Value` (`json!`, `Map`) that is **stored, exported, compared as text,
  hashed or printed** goes through `obs_model::canonical_json` first: keys sorted at every level,
  arrays in order, which is what the egui build has always written.
- Prefer a typed struct for a new record. A `BTreeMap` field is sorted in both builds; a
  `HashMap` field is not deterministic in either. A typed struct holding a `Value` or
  `serde_json::Map` field is **not** the same in both builds: canonicalize it, or type the field.
- Code that **reads** a JSON object never depends on the order of its keys: it reads by key,
  or iterates in sorted order (`BTreeMap`, `min`) when two keys can decide the same thing.
- A `Value` that only lives in memory (command parameters and results, the USJ tree) may keep
  any order; equality of two `Value`s ignores key order in both builds.

## The check

`obs-engine`'s `json_bytes_tests.rs` makes a Session use every setting and record the app keeps
(the trial restore's `write_everything`), saves a Layout and the Last session, backs up and
exports everything, and compares the Layout's stored JSON, every text record the Backup holds,
each JSON file of the Export everything zip and the Custom theme and Highlight palette exports
with the fixtures in `crates/engine/tests/json-bytes/`. The fixtures were written by the egui
build before #424 and did not change (the Last session's were added after it). It passes both
ways:

```sh
cargo test -p obs-engine json_bytes                                        # egui: keys sorted
cargo test -p obs-engine --features serde_json/preserve_order json_bytes   # GPUI: insertion order
```

`cargo xtask ci` runs it both ways: the second as part of the whole-workspace test run, then the
first on its own (gate `test`). Rewrite the fixtures with `UPDATE_GOLDEN=1` the first way only
(with `preserve_order` on the test refuses, as it would write keys in insertion order) and review
the diff. `obs-cli`'s
`run_writes_its_output_with_sorted_keys` checks `obs-cli run`'s output the same way.

## The audit (#424)

Every non-test place that turns JSON into text, at the time of #424 (paths are relative to
`crates/`, except those starting `apps/` or `xtask/`). **Canonical**: built from a
`Value`, now written through `canonical_json`. **Typed**: written from a typed struct, so the
same in both builds. **Doesn't matter**: the text is only parsed back, or the `Value` never
becomes stored text.

### Canonical (14)

| Site | Where | What |
|---|---|---|
| View settings (`view`) | `engine/src/session.rs:334` | `appearance::to_json`, with the font choices `Map` |
| Update settings (`updates`) | `engine/src/updates.rs:1212` | `Updates::to_json` |
| Keyboard shortcuts (`key_bindings`) | `engine/src/key_bindings.rs:607` | `KeyBindings::to_json` (a `Map`) |
| Toolbar (`toolbar`) | `engine/src/toolbar_settings.rs:235` | `ToolbarSettings::to_json` |
| Resources' own Text sizes | `engine/src/resource_text_size.rs:150` | `ResourceTextSizes::to_json` (a `Map`) |
| First-run tour (`tour`) | `engine/src/tour.rs:163` | `{"shown": true}`: one key, canonical for the rule's sake |
| Export everything | `engine/src/backups.rs:327` | `manifest`, `annotations`, `layouts`, `last-session`, `favorites`, `history`, `reading-plans`, `preferred-order` and `settings.json`: typed rows and stored JSON put in `json!` objects |
| Trial restore: view | `engine/src/backup_check.rs:248` | what the app would write back, the same text as the writer (`written_value`, line 69); only parsed back and compared as JSON, so canonical for consistency, not because the bytes matter |
| Trial restore: toolbar | `engine/src/backup_check.rs:258` | as above |
| Trial restore: keyboard shortcuts | `engine/src/backup_check.rs:309` | as above |
| Trial restore: Update settings | `engine/src/backup_check.rs:319` | as above |
| Trial restore: tour | `engine/src/backup_check.rs:324` | as above |
| Trial restore: Text sizes | `engine/src/backup_check.rs:329` | as above |
| `obs-cli run` | `apps/obs-cli/src/main.rs:119` | a command's result, printed |

### Typed (33)

| Site | Where |
|---|---|
| Layouts and the Last session (`WorkspaceSnapshot::to_json`) | `engine/src/persist.rs:229` |
| Home (`HomeSettings::to_json`) | `engine/src/home.rs:181` |
| Guide arrangements | `engine/src/guide.rs:579` |
| Import record | `engine/src/import.rs:243` |
| Starter library state | `engine/src/starter.rs:591` |
| Custom theme (preference) | `engine/src/custom_theme.rs:201` |
| Custom theme file (`theme.export`) | `engine/src/custom_theme.rs:353` |
| Highlight palette file (`highlight_palette.export`) | `engine/src/highlight_styles.rs:901` |
| Saved searches and Search history | `engine/src/saved_searches.rs:382` |
| Recent searches | `engine/src/bible_search.rs:902` |
| Recent Command box entries | `engine/src/command_box.rs:759` |
| Copy verses options | `engine/src/copy_verses.rs:597` |
| Copy presets | `engine/src/copy_verses.rs:598` |
| Visual filters | `engine/src/visual_filters.rs:932` |
| Collections | `engine/src/collections.rs:288` |
| Resource tags (`BTreeMap`) | `engine/src/collections.rs:289` |
| Kept Attribution (Notes export) | `engine/src/notes_export.rs:535` |
| Favorite and Visit locations | `engine/src/favorites.rs:83` |
| Alias tables (Starter cache file) | `engine/src/aliases.rs:101` |
| Get Bibles catalogue cache | `engine/src/get_bibles.rs:1080` |
| Remembered Panel slots in a snapshot | `engine/src/workspace.rs:1882` |
| Trial restore: typed records (`written`) | `engine/src/backup_check.rs:65` |
| Span order tie-break (`compare_spans`) | `model/src/builder.rs:523` |
| `Resource::content_hash` (hashed) | `model/src/builder.rs:566` |
| Store columns (`codec::json`: entity `other_names` and `relations`, event `people` and `places`, manifest `key_schemes`; `store/src/obr.rs:530-531,607-608,695`) | `store/src/codec.rs:36` |
| `obs-cli inspect` span kinds | `apps/obs-cli/src/inspect.rs:179` |
| `openbible --bench` report | `apps/openbible/src/main.rs:119` |
| `openbible --bench --scale` report | `apps/openbible/src/main.rs:237` |
| Bench catalogue cache | `ui-egui/src/bench/tools.rs:743` |
| Scale bench catalogue | `ui-egui/src/bench/scale.rs:416` |
| Licence listing | `xtask/src/licenses.rs:187` |
| Starter goldens | `xtask/src/starter/goldens.rs:279` |
| Starter release manifest | `xtask/src/starter/mod.rs:297` |

The Notes export writes Markdown and HTML, no JSON.

### Doesn't matter (9)

| Site | Where | Why |
|---|---|---|
| Command results | every command's `Result<Value, _>` in `obs-engine` | in memory, read by key; the one place one is printed is `obs-cli run` (canonical) |
| Command parameters | `json!` in `ui-egui` and `ui-gpui`, `settings.rs` resets | in memory, read by key |
| USJ tree | `formats/src/usfm_tree.rs` | in memory, read by key; arrays keep their order |
| Mock Starter manifest | `engine/src/testing.rs:2587` | test support; parsed back |
| Mock GitHub releases | `engine/src/testing.rs:2910`, `:2916` | test support; parsed back |
| Update e2e scripts | `xtask/src/update_e2e.rs:245`, `:285` | parsed by the app's automation |
| Update e2e Starter manifest | `xtask/src/update_e2e.rs:573` | parsed by the app |
| Update e2e latest release | `xtask/src/update_e2e.rs:603` | parsed by the app |
| Parsed-only JSON | `formats/src/theographic.rs`, `formats/src/openbible_geo.rs`, `xtask/src/language_names.rs`, `xtask/src/atlas_basemap.rs`, `engine/src/updates.rs:251` | read, never written |

### Reading a `Map` in order

| Where | Decision |
|---|---|
| `engine/src/command.rs:154` (`CommandSpec::validate`) | **Fixed:** the unknown parameter named is the first in sorted order (was the first in the object's order). |
| `engine/src/key_bindings.rs:225` (`KeyBindings::from_json`) | **Fixed:** read in sorted id order, so a record holding a Selection key under its old and its new id gives the old id's key, as the egui build has always read it. |
| `engine/src/key_bindings.rs:204` (`upgrade_record`) | Order-independent: the old id is kept where the new one is there too, so no two keys meet; the result is only compared (`holds`). |
| `engine/src/resource_text_size.rs:59` (`from_json`) | Order-independent: collected into a `BTreeMap`; an object's keys are unique. |
| `engine/src/appearance.rs:418` (`upgrade_record`) | Order-independent: get, insert and remove by key; the result is read by key and compared (`holds`). |
| `engine/src/backup_check.rs:467` (`holds`), `:393` (`restored_whole`), `carries_nothing` | Order-independent: every key must hold (`all`), lists match as multisets. |
| `formats/src/usfm_tree.rs:43` (`parse_attributes`) | Order-independent: fields read by key. |
| `xtask/src/language_names.rs:138`, `:173` | Order-independent: collected into `BTreeMap`s. |
