# Vendored crates

## `gpui-pre-0.3.12`

gpui-pre 0.3.12 from crates.io (the version `gpui-kit` 0.10.0 pins), Apache-2.0, with two
changes:

- `HeadlessAppContext::simulate_window_scale_factor_change` in
  `src/app/headless_app_context.rs`, which changes a headless window's display scale. Without
  it gpui-pre's headless windows draw at 2x only, and the GPUI Screenshot gallery needs 1x too
  (ADR 0019 as amended by #374, rule 4; #399).
- The frame record (#469): `Window::set_frame_record` and `Window::frame_record`, in the new
  `src/window/frame_record.rs`, and the four places that fill it: a `frame_record` field of
  `Window` (`src/window.rs`, cleared as `draw_roots` starts a frame), `Drawable::paint`
  (`src/element.rs`, each element with an id, before it paints), and `ShapedLine::
  paint_with_underline_handler` and `WrappedLine::paint` (`src/text_system/line.rs`, each line
  of text). While a window records, each frame it draws keeps every element's accessible role,
  name, value and bounds and every line of text painted, with whether it showed; while it does
  not (the default), each of those places only checks that it does not. The GPUI app's
  automation (`OBS_STEPS`, `crates/ui-gpui/src/automation.rs`) finds text and buttons in it, so
  the shipped build needs neither GPUI's nor `gpui-base`'s test support (#400's D1).

The root `Cargo.toml` puts it in place with `[patch.crates-io]` and excludes it from the
workspace.

Left out of the published crate: `examples/`, `tests/`, `benches/` and `docs/`, the
`[[example]]` and `[[test]]` entries in `Cargo.toml` that point into them (the published
`Cargo.toml` has no `[[bench]]` entry), and `Cargo.lock`, `Cargo.toml.orig` and `.cargo-ok`.
Nothing in the library reads the folders left out outside its own `#[cfg(test)]` code. So
`Cargo.toml` differs too, in those entries only.

To check the copy, unpack the published crate and diff it (expect the one method in
`src/app/headless_app_context.rs`, the new `src/window/frame_record.rs` and the frame record's
lines in `src/window.rs`, `src/element.rs` and `src/text_system/line.rs`; `build.rs`,
`resources/`, `README.md` and `LICENSE-APACHE` are identical):

    diff -r ~/.cargo/registry/src/*/gpui-pre-0.3.12/src vendor/gpui-pre-0.3.12/src

To drop it: when a gpui-pre release that `gpui-kit` pins has the method and a way to read
what a frame showed without an assistive technology or test support (or ones like them),
delete this folder, the `[patch.crates-io]` entry and the `exclude` line in the root
`Cargo.toml`, and point `crates/ui-gpui/tests/rendering.rs` and `WindowScreen` in
`crates/ui-gpui/src/automation.rs` at the upstream ones. Bumping `gpui-kit` to a release that
pins another gpui-pre means re-vendoring that version with the same changes, or dropping the
patch.

The frame record does not see a cached view's (`AnyView::cached`) replayed paint or deferred draws on the frames they are reused; the app uses neither (no `.cached(` in `crates/ui-gpui/src`).
