//! #424: the JSON the app stores or exports is the same bytes whichever UI built it.
//!
//! GPUI turns on `serde_json`'s `preserve_order`, and cargo unifies features, so in the GPUI
//! build (and in every whole-workspace test run, `cargo xtask ci` included) a
//! `serde_json::Value` object keeps its keys in insertion order, while in the egui build they
//! are sorted (`obs_model::canonical_json`). This test writes a Backup, an Export everything
//! zip, the theme and Highlight palette exports and a Layout, and compares what they hold with
//! fixtures written by the egui build. It passes both ways:
//!
//! - `cargo test -p obs-engine json_bytes` (keys sorted, as the egui build);
//! - `cargo test -p obs-engine --features serde_json/preserve_order json_bytes`, or the
//!   whole-workspace run (keys in insertion order, as the GPUI build).
//!
//! `cargo xtask ci` runs both. The fixtures are in `tests/json-bytes/`; rewrite them with
//! `UPDATE_GOLDEN=1 cargo test -p obs-engine json_bytes` (keys sorted: the test refuses to
//! rewrite them with `preserve_order` on) and review the diff. Ids made at random are numbered in order of first use, and the app version is a
//! placeholder, so the fixtures do not change from run to run or release to release.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::testing::bibles::{kjv, web, write_library};
use crate::*;

/// 2023-11-14 22:13:20 UTC, the Screenshot gallery's fixed clock.
const FIXED_MS: i64 = 1_700_000_000_000;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("obs-json-bytes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        write_library(&root.join("library"), &[kjv(), web()]);
        Self { root }
    }

    fn session(&self) -> Session {
        let mut s = Session::new(JobMode::Inline);
        assert!(s.library.scan(&self.root.join("library")).is_empty());
        let (store, _) = obs_store::UserStore::open(&self.root.join("user.db")).unwrap();
        s.attach_user(Box::new(store));
        s
    }

    fn file(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
        obs_store::clock::fix(None);
    }
}

/// Whether this build keeps a `Value` object's keys in insertion order (`preserve_order` on).
fn preserve_order() -> bool {
    let v = json!({ "b": 0, "a": 0 });
    v.as_object().unwrap().keys().next().map(String::as_str) == Some("b")
}

/// `text` with each id the app makes at random (a UUID) numbered in order of first use, and
/// the app version as a placeholder.
fn normalized(text: &str, ids: &mut Vec<String>) -> String {
    let version = format!("\"{}\"", env!("CARGO_PKG_VERSION"));
    let text = text.replace(&version, "\"<app version>\"");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while !rest.is_empty() {
        if let Some(id) = uuid_at(rest) {
            let n = match ids.iter().position(|seen| seen == id) {
                Some(n) => n,
                None => {
                    ids.push(id.to_string());
                    ids.len() - 1
                }
            };
            out.push_str(&format!("<id {}>", n + 1));
            rest = &rest[id.len()..];
        } else {
            let c = rest.chars().next().unwrap();
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// The UUID `text` starts with (`8-4-4-4-12` lower-case hex digits), if any.
fn uuid_at(text: &str) -> Option<&str> {
    const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
    let bytes = text.as_bytes();
    let mut at = 0;
    for (i, len) in GROUPS.iter().enumerate() {
        if i > 0 {
            (bytes.get(at) == Some(&b'-')).then_some(())?;
            at += 1;
        }
        let group = bytes.get(at..at + len)?;
        group
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
            .then_some(())?;
        at += len;
    }
    Some(&text[..at])
}

/// Compare `text` with the fixture `name`, or write it there with `UPDATE_GOLDEN`. Fixtures
/// are written only with keys sorted, as the egui build writes them: written in insertion order
/// they would hide a typed record that starts holding a `Value`.
fn check_fixture(name: &str, text: &str, failures: &mut Vec<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/json-bytes")
        .join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        assert!(
            !preserve_order(),
            "UPDATE_GOLDEN with preserve_order on would write keys in insertion order: \
             regenerate with `cargo test -p obs-engine json_bytes`"
        );
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .replace("\r\n", "\n");
    if expected != text {
        failures.push(format!(
            "{name} differs from {}:\n--- expected\n{expected}\n--- written\n{text}",
            path.display()
        ));
    }
}

/// #424 acceptance: a Backup, an Export everything zip, the theme and Highlight palette
/// exports and a Layout are written as the egui build writes them, whether or not
/// `preserve_order` is on.
#[test]
fn json_bytes_of_a_backup_an_export_and_a_layout_match_the_fixtures() {
    obs_store::clock::fix(Some(FIXED_MS));
    let f = Fixture::new();
    let mut s = f.session();
    crate::backups_tests::write_everything(&mut s);
    // The Last session, as the app writes it within a second of a change.
    s.save_last_session().unwrap();
    let mut ids = Vec::new();
    let mut failures = Vec::new();

    // A Layout save, as stored in the User database.
    let layout = s.user.as_ref().unwrap().layout("Study").unwrap().unwrap();
    check_fixture(
        "layout-study.json",
        &(normalized(&layout, &mut ids) + "\n"),
        &mut failures,
    );

    // A Backup: every record the app keeps as text in the User database, as the Backup holds
    // it.
    let backup = f.file("everything.obsbackup");
    s.run("data.back_up", &json!({ "path": backup.to_string_lossy() }))
        .unwrap();
    let (opened, _) = s.user.as_ref().unwrap().open_backup(&backup).unwrap();
    let mut records = String::new();
    let mut preferences = opened.preferences().unwrap();
    preferences.sort();
    for (key, value) in preferences {
        records.push_str(&format!("preference {key}\n{value}\n\n"));
    }
    for name in opened.layouts().unwrap() {
        let json = opened.layout(&name).unwrap().unwrap_or_default();
        records.push_str(&format!("layout {name}\n{json}\n\n"));
    }
    if let Some(json) = opened.last_session().unwrap() {
        records.push_str(&format!("last session\n{json}\n\n"));
    }
    check_fixture(
        "backup-records.txt",
        &normalized(&records, &mut ids),
        &mut failures,
    );

    // Export everything: each JSON file of the zip.
    let zip_path = f.file("everything.zip");
    s.run(
        "data.export",
        &json!({ "path": zip_path.to_string_lossy() }),
    )
    .unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    let mut names: Vec<String> = zip.file_names().map(str::to_string).collect();
    names.sort();
    for name in names.iter().filter(|n| n.ends_with(".json")) {
        let mut text = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        check_fixture(
            &format!("export/{name}"),
            &(normalized(&text, &mut ids) + "\n"),
            &mut failures,
        );
    }

    // The Custom theme and Highlight palette files.
    let theme = s.run("theme.export", &Value::Null).unwrap();
    check_fixture(
        "theme-export.json",
        &(normalized(theme["text"].as_str().unwrap(), &mut ids) + "\n"),
        &mut failures,
    );
    let palette = s.active_highlight_palette().unwrap().id;
    let exported = s
        .run("highlight_palette.export", &json!({ "id": palette }))
        .unwrap();
    check_fixture(
        "highlight-palette-export.json",
        &(normalized(exported["text"].as_str().unwrap(), &mut ids) + "\n"),
        &mut failures,
    );

    assert!(
        failures.is_empty(),
        "with preserve_order {}: regenerate with \
         `UPDATE_GOLDEN=1 cargo test -p obs-engine json_bytes` and review\n\n{}",
        if preserve_order() { "on" } else { "off" },
        failures.join("\n\n")
    );
}
