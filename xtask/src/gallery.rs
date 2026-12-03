//! `cargo xtask gallery`: the Screenshot gallery (#222, `docs/dev/screenshot-gallery.md`).
//!
//! The gallery is the `obs-ui-egui` tests in `crates/ui-egui/src/gallery_tests.rs`: every Tab
//! kind, toolbar pane, menu, window, dialog and popover drawn headlessly in Light, Dark and
//! Sepia at 1× and 2× and compared with its golden in `docs/previews/gallery/`. The `test` gate
//! runs them too; this task runs only them, and with `--bless` accepts what they draw.
//!
//! `--gpui` runs the same gallery drawn by GPUI instead (#399): the `gallery` test of
//! `crates/ui-gpui/tests/rendering.rs`, against `crates/ui-gpui/goldens/gallery/` (Linux
//! frames). `--side-by-side` writes the owner's review page of the two (`gallery_review.rs`).

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

const USAGE: &str = "usage: cargo xtask gallery [--gpui] [--bless] | --side-by-side

  (no option)     draw every surface and compare it with its golden in docs/previews/gallery/;
                  a difference fails, with golden | new | diff images in target/gallery/
  --bless         write the goldens that differ or are new, remove those of surfaces no longer
                  drawn, and write docs/previews/gallery.md
  --gpui          the same gallery drawn by GPUI (#399), against crates/ui-gpui/goldens/gallery/
                  (compared on Linux only; macOS checks every image is drawn; Windows skips);
                  with --bless, write its goldens and crates/ui-gpui/goldens/gallery.md
  --side-by-side  write target/gallery-review/index.html: egui | GPUI for every surface, Look
                  and scale, with their pixel difference, from the committed goldens; and add any
                  new surface to the owner's checklist, docs/previews/gallery-gpui-review.md";

/// The environment variable the tests bless under.
const BLESS: &str = "OBS_GALLERY_BLESS";
/// The environment variable the GPUI rendering harness blesses under.
const GPUI_BLESS: &str = "UPDATE_GOLDEN";
/// The tests' module path, as a test-name filter.
const TESTS: &str = "shell::tests::gallery::";
/// Where a failing run leaves its new and diff images.
const OUT: &str = "target/gallery";

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
enum Request {
    Help,
    /// The egui gallery (`gpui` false) or the GPUI one, blessed or compared.
    Draw {
        gpui: bool,
        bless: bool,
    },
    SideBySide,
}

fn request(args: &[String]) -> Result<Request> {
    let (mut gpui, mut bless, mut side) = (false, false, false);
    for a in args {
        match a.as_str() {
            "--gpui" => gpui = true,
            "--bless" => bless = true,
            "--side-by-side" => side = true,
            "--help" | "-h" => return Ok(Request::Help),
            _ => bail!("unexpected argument {a:?}\n\n{USAGE}"),
        }
    }
    match (side, gpui || bless) {
        (true, true) => bail!("--side-by-side takes no other option\n\n{USAGE}"),
        (true, false) => Ok(Request::SideBySide),
        (false, _) => Ok(Request::Draw { gpui, bless }),
    }
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    match request(args)? {
        Request::Help => {
            println!("{USAGE}");
            Ok(())
        }
        Request::SideBySide => crate::gallery_review::run(root),
        Request::Draw { gpui: false, bless } => run_egui(root, bless),
        Request::Draw { gpui: true, bless } => run_gpui(root, bless),
    }
}

fn run_egui(root: &Path, bless: bool) -> Result<()> {
    // Images from an earlier run would read as this run's.
    for dir in ["new", "diff"] {
        let dir = root.join(OUT).join(dir);
        if dir.exists() {
            std::fs::remove_dir_all(&dir).with_context(|| format!("removing {}", dir.display()))?;
        }
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(&cargo);
    cmd.args([
        "test",
        "--locked",
        "-p",
        "obs-ui-egui",
        "--lib",
        "--",
        TESTS,
    ])
    .current_dir(root);
    if bless {
        cmd.env(BLESS, "1");
    } else {
        cmd.env_remove(BLESS);
    }
    let status = cmd
        .status()
        .with_context(|| format!("could not run `{cargo}`"))?;
    if !status.success() {
        bail!(
            "the Screenshot gallery differs from its goldens: see the list above and \
             {OUT}/diff/ (golden | new | diff). If the change is intended, run \
             `cargo xtask gallery --bless` and commit docs/previews/gallery/."
        );
    }
    if bless {
        eprintln!("xtask gallery: goldens and docs/previews/gallery.md are up to date");
    }
    Ok(())
}

fn run_gpui(root: &Path, bless: bool) -> Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(&cargo);
    cmd.args([
        "test",
        "--locked",
        "-p",
        "obs-ui-gpui",
        "--test",
        "rendering",
        "--",
        "gallery",
        "--exact",
    ])
    .current_dir(root);
    if bless {
        cmd.env(GPUI_BLESS, "1");
    } else {
        cmd.env_remove(GPUI_BLESS);
    }
    let status = cmd
        .status()
        .with_context(|| format!("could not run `{cargo}`"))?;
    if !status.success() {
        bail!(
            "the GPUI Screenshot gallery failed: see the list above, and the frames (with \
             `*-actual.png` for a mismatch) in ui-gpui-frames/ in the target folder. If the \
             change is intended, run `cargo xtask gallery --gpui --bless` on Linux and commit \
             crates/ui-gpui/goldens/gallery/ and crates/ui-gpui/goldens/gallery.md."
        );
    }
    if bless {
        eprintln!(
            "xtask gallery: the GPUI goldens (on Linux) and crates/ui-gpui/goldens/gallery.md \
             are up to date"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_options_pick_the_gallery_and_what_is_done() {
        let r = |a: &[&str]| request(&args(a)).unwrap();
        assert_eq!(
            r(&[]),
            Request::Draw {
                gpui: false,
                bless: false
            }
        );
        assert_eq!(
            r(&["--bless"]),
            Request::Draw {
                gpui: false,
                bless: true
            }
        );
        assert_eq!(
            r(&["--bless", "--gpui"]),
            Request::Draw {
                gpui: true,
                bless: true
            }
        );
        assert_eq!(r(&["--side-by-side"]), Request::SideBySide);
        assert_eq!(r(&["-h"]), Request::Help);
        assert!(request(&args(&["--side-by-side", "--gpui"])).is_err());
        assert!(request(&args(&["--frobnicate"])).is_err());
    }
}
