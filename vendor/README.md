# Vendored crates

## `gpui-pre-0.3.12`

gpui-pre 0.3.12 from crates.io (the version `gpui-kit` 0.10.0 pins), Apache-2.0, with one
change: `HeadlessAppContext::simulate_window_scale_factor_change` in
`src/app/headless_app_context.rs`, which changes a headless window's display scale. Without it
gpui-pre's headless windows draw at 2x only, and the GPUI Screenshot gallery needs 1x too
(ADR 0019 as amended by #374, rule 4; #399). The root `Cargo.toml` puts it in place with
`[patch.crates-io]` and excludes it from the workspace.

Left out of the published crate: `examples/`, `tests/`, `benches/` and `docs/`, the
`[[example]]` and `[[test]]` entries in `Cargo.toml` that point into them (the published
`Cargo.toml` has no `[[bench]]` entry), and `Cargo.lock`, `Cargo.toml.orig` and `.cargo-ok`.
Nothing in the library reads the folders left out outside its own `#[cfg(test)]` code. So
`Cargo.toml` differs too, in those entries only.

To check the copy, unpack the published crate and diff it (expect the one method in
`src/app/headless_app_context.rs`; `build.rs`, `resources/`, `README.md` and `LICENSE-APACHE`
are identical):

    diff -r ~/.cargo/registry/src/*/gpui-pre-0.3.12/src vendor/gpui-pre-0.3.12/src

To drop it: when a gpui-pre release that `gpui-kit` pins has the method (or one like it),
delete this folder, the `[patch.crates-io]` entry and the `exclude` line in the root
`Cargo.toml`, and point `crates/ui-gpui/tests/rendering.rs` at the upstream method. Bumping
`gpui-kit` to a release that pins another gpui-pre means re-vendoring that version with the
same change, or dropping the patch.
