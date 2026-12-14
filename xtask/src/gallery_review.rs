//! `cargo xtask gallery --side-by-side` (#399): the owner's review of the Screenshot gallery
//! drawn by GPUI, beside egui's (ADR 0020 as amended by the GPUI port, rule 3; ADR 0025 rule 9).
//!
//! It writes `target/gallery-review/index.html`, a static page (no script, no network): for
//! every surface of `docs/previews/gallery.md`, in each Look at 1× and 2×, the egui golden
//! (`docs/previews/gallery/`) beside the GPUI one (`crates/ui-gpui/goldens/gallery/`, the same
//! file name), with how far apart they are: the share of pixels with a channel more than
//! [`CHANNEL_TOLERANCE`] levels off, and the mean channel difference. The images are linked
//! from the repository, not copied. A surface GPUI does not draw yet says why, from
//! `crates/ui-gpui/goldens/gallery.md`.
//!
//! The owner's verdicts are kept in `docs/previews/gallery-gpui-review.md`, a checklist with a
//! line per surface: each run adds the surfaces that are new and keeps every tick and note
//! already there, and the page shows them.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};

/// A channel more than this many levels off counts as a different pixel (the gallery's own
/// tolerance, ADR 0019).
const CHANNEL_TOLERANCE: u8 = 2;
const LOOKS: [(&str, &str); 3] = [("light", "Light"), ("dark", "Dark"), ("sepia", "Sepia")];
const SCALES: [&str; 2] = ["1x", "2x"];

const EGUI_PAGE: &str = "docs/previews/gallery.md";
const EGUI_DIR: &str = "docs/previews/gallery";
const GPUI_DIR: &str = "crates/ui-gpui/goldens/gallery";
const GPUI_LIST: &str = "crates/ui-gpui/goldens/gallery.md";
const CHECKLIST: &str = "docs/previews/gallery-gpui-review.md";
const OUT: &str = "target/gallery-review";
/// Between a surface's title and the owner's note in the checklist.
const ARROW: &str = "→";

/// A surface of the egui gallery's page.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Surface {
    section: String,
    title: String,
    slug: String,
}

/// How GPUI draws a surface, from `crates/ui-gpui/goldens/gallery.md`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Drawn {
    by: String,
    note: String,
}

/// The owner's verdict on a surface: ticked, and the note after the title.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Verdict {
    approved: bool,
    note: String,
    /// The line had no arrow, so `note` is all the text after the slug, title included; the
    /// checklist takes the title off when it writes the line again.
    titled: bool,
}

/// How an egui image and its GPUI counterpart compare.
#[derive(Debug, Clone, PartialEq)]
enum Pair {
    /// Both drawn at the same size: the share of pixels off (0 to 1) and the mean channel
    /// difference (0 to 255).
    Same { off: f64, mean: f64 },
    /// Both drawn, at different sizes (pixels).
    Sizes { egui: (u32, u32), gpui: (u32, u32) },
    /// Only one of them is drawn, or neither.
    Missing { egui: bool, gpui: bool },
}

pub fn run(root: &Path) -> Result<()> {
    let page = std::fs::read_to_string(root.join(EGUI_PAGE))
        .with_context(|| format!("reading {EGUI_PAGE}"))?;
    let surfaces = surfaces(&page);
    if surfaces.is_empty() {
        bail!("{EGUI_PAGE} lists no surface");
    }
    let drawn = match std::fs::read_to_string(root.join(GPUI_LIST)) {
        Ok(text) => drawn(&text),
        Err(_) => BTreeMap::new(),
    };
    let checklist_path = root.join(CHECKLIST);
    let old = std::fs::read_to_string(&checklist_path).unwrap_or_default();
    let (overall, verdicts) = verdicts(&old);
    let checklist = checklist(&surfaces, overall.as_ref(), &verdicts);
    if checklist != old {
        std::fs::write(&checklist_path, &checklist)
            .with_context(|| format!("writing {CHECKLIST}"))?;
        eprintln!("xtask gallery: updated {CHECKLIST}");
    }
    let pairs = compare_all(root, &surfaces);
    let out = root.join(OUT);
    std::fs::create_dir_all(&out).with_context(|| format!("creating {}", out.display()))?;
    let html = html(&surfaces, &drawn, overall.as_ref(), &verdicts, &pairs);
    let index = out.join("index.html");
    std::fs::write(&index, html).with_context(|| format!("writing {}", index.display()))?;
    let gpui = surfaces
        .iter()
        .filter(|s| {
            pairs
                .get(&(s.slug.clone(), "light", "1x"))
                .is_some_and(|p| !matches!(p, Pair::Missing { gpui: false, .. }))
        })
        .count();
    eprintln!(
        "xtask gallery: wrote {} ({} surfaces, {gpui} drawn by GPUI); open it in a browser",
        index.display(),
        surfaces.len()
    );
    Ok(())
}

/// The surfaces of the egui gallery's page, in its order: each `### Title` and the slug of
/// its Light 1× image, under its `## Section`.
fn surfaces(page: &str) -> Vec<Surface> {
    let mut out = Vec::new();
    let mut section = String::new();
    let mut title: Option<String> = None;
    for line in page.lines() {
        if let Some(h) = line.strip_prefix("### ") {
            title = Some(h.trim().to_string());
        } else if let Some(h) = line.strip_prefix("## ") {
            section = h.trim().to_string();
            title = None;
        } else if let Some(t) = title.as_ref()
            && let Some(at) = line.find("(gallery/")
            && let Some(len) = line[at + 9..].find("-light-1x.png)")
        {
            out.push(Surface {
                section: section.clone(),
                title: t.clone(),
                slug: line[at + 9..at + 9 + len].to_string(),
            });
            title = None;
        }
    }
    out
}

/// The GPUI gallery's list: `| `slug` | drawn by | note |` rows.
fn drawn(text: &str) -> BTreeMap<String, Drawn> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("| `") else {
            continue;
        };
        let cells: Vec<&str> = rest.split(" | ").collect();
        let Some(slug) = cells.first().and_then(|c| c.strip_suffix('`')) else {
            continue;
        };
        let by = cells.get(1).unwrap_or(&"").trim().to_string();
        let note = cells
            .get(2)
            .map(|c| c.trim_end_matches('|').trim().to_string())
            .unwrap_or_default();
        out.insert(slug.to_string(), Drawn { by, note });
    }
    out
}

/// The checklist's overall line and each surface's verdict. A surface's line is
/// `- [ ] `slug` Title → note` (`[x]` when approved; titles have colons, never an arrow).
fn verdicts(text: &str) -> (Option<Verdict>, BTreeMap<String, Verdict>) {
    let mut overall = None;
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim_start();
        let (approved, rest) = if let Some(r) = line.strip_prefix("- [x] ") {
            (true, r)
        } else if let Some(r) = line.strip_prefix("- [X] ") {
            (true, r)
        } else if let Some(r) = line.strip_prefix("- [ ] ") {
            (false, r)
        } else {
            continue;
        };
        if let Some(note) = rest.strip_prefix("**The whole GPUI gallery is approved**") {
            overall = Some(Verdict {
                approved,
                note: note.trim_start_matches(':').trim().to_string(),
                titled: false,
            });
            continue;
        }
        let Some(rest) = rest.strip_prefix('`') else {
            continue;
        };
        let Some(end) = rest.find('`') else {
            continue;
        };
        let slug = rest[..end].to_string();
        // A line whose arrow was deleted keeps everything after the slug, so no note is lost.
        let tail = &rest[end + 1..];
        let (note, titled) = match tail.split_once(ARROW) {
            Some((_, n)) => (n.trim().to_string(), false),
            None => (tail.trim().to_string(), true),
        };
        out.insert(
            slug,
            Verdict {
                approved,
                note,
                titled,
            },
        );
    }
    (overall, out)
}

/// The checklist, every surface of the page in its order, with the verdicts kept.
fn checklist(
    surfaces: &[Surface],
    overall: Option<&Verdict>,
    verdicts: &BTreeMap<String, Verdict>,
) -> String {
    let mut md = String::from(
        "# The GPUI Screenshot gallery: the owner's review (#399)\n\n\
         <!-- `cargo xtask gallery --side-by-side` adds new surfaces here and keeps every tick \
         and note; edit the ticks and notes by hand. -->\n\n\
         ADR 0020 (as amended by the GPUI port) has the owner review the whole GPUI UI here, \
         before the cutover (#401). Open `target/gallery-review/index.html` (written by `cargo \
         xtask gallery --side-by-side`; docs/dev/screenshot-gallery.md), compare each surface's \
         egui and GPUI images, and record here: tick a surface when its GPUI images are \
         approved, and write after its arrow what must change when they are not. Tick the \
         first line when the whole gallery is approved, then approve the pull request that \
         carries this file.\n\n",
    );
    let line = |v: Option<&Verdict>| {
        let v = v.cloned().unwrap_or_default();
        let tick = if v.approved { "x" } else { " " };
        (tick, v.note)
    };
    let (tick, note) = line(overall);
    let _ = writeln!(
        md,
        "- [{tick}] **The whole GPUI gallery is approved**:{}",
        if note.is_empty() {
            String::new()
        } else {
            format!(" {note}")
        }
    );
    let mut section = "";
    for s in surfaces {
        if s.section != section {
            section = &s.section;
            let _ = write!(md, "\n## {section}\n\n");
        }
        let (tick, note) = line(verdicts.get(&s.slug));
        let note = match verdicts.get(&s.slug) {
            Some(v) if v.titled => note
                .strip_prefix(s.title.as_str())
                .map_or(note.as_str(), str::trim)
                .to_string(),
            _ => note,
        };
        let _ = writeln!(
            md,
            "- [{tick}] `{}` {} {ARROW}{}",
            s.slug,
            s.title,
            if note.is_empty() {
                String::new()
            } else {
                format!(" {note}")
            }
        );
    }
    md
}

/// An image's width, height and RGB bytes.
type Rgb = (u32, u32, Vec<u8>);

fn read_png(path: &Path) -> Option<Rgb> {
    let file = std::fs::File::open(path).ok()?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let channels = info.color_type.samples();
    let rgb = buf
        .chunks(channels)
        .flat_map(|p| match channels {
            1 | 2 => [p[0], p[0], p[0]],
            _ => [p[0], p[1], p[2]],
        })
        .collect();
    Some((info.width, info.height, rgb))
}

fn compare(egui: Option<Rgb>, gpui: Option<Rgb>) -> Pair {
    let (Some(a), Some(b)) = (egui.as_ref(), gpui.as_ref()) else {
        return Pair::Missing {
            egui: egui.is_some(),
            gpui: gpui.is_some(),
        };
    };
    if (a.0, a.1) != (b.0, b.1) {
        return Pair::Sizes {
            egui: (a.0, a.1),
            gpui: (b.0, b.1),
        };
    }
    let (mut off, mut sum) = (0usize, 0u64);
    for (p, q) in a.2.chunks(3).zip(b.2.chunks(3)) {
        let mut worst = 0;
        for (x, y) in p.iter().zip(q) {
            let d = x.abs_diff(*y);
            sum += u64::from(d);
            worst = worst.max(d);
        }
        if worst > CHANNEL_TOLERANCE {
            off += 1;
        }
    }
    let pixels = (a.0 as usize) * (a.1 as usize);
    Pair::Same {
        off: off as f64 / pixels.max(1) as f64,
        mean: sum as f64 / (pixels.max(1) * 3) as f64,
    }
}

type Key = (String, &'static str, &'static str);

/// Every surface × Look × scale compared, on a few threads.
fn compare_all(root: &Path, surfaces: &[Surface]) -> BTreeMap<Key, Pair> {
    let jobs: Vec<Key> = surfaces
        .iter()
        .flat_map(|s| {
            LOOKS.iter().flat_map(move |(look, _)| {
                SCALES
                    .iter()
                    .map(move |scale| (s.slug.clone(), *look, *scale))
            })
        })
        .collect();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().min(8))
        .unwrap_or(4);
    let chunk = jobs.len().div_ceil(threads).max(1);
    let mut out = BTreeMap::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|key| {
                            let name = file_name(key);
                            let pair = compare(
                                read_png(&root.join(EGUI_DIR).join(&name)),
                                read_png(&root.join(GPUI_DIR).join(&name)),
                            );
                            (key.clone(), pair)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            if let Ok(part) = h.join() {
                out.extend(part);
            }
        }
    });
    out
}

fn file_name((slug, look, scale): &Key) -> String {
    format!("{slug}-{look}-{scale}.png")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// What a pair's caption says.
fn describe(pair: &Pair) -> String {
    match pair {
        Pair::Same { off, mean } => format!(
            "{:.1} % of pixels differ (more than {CHANNEL_TOLERANCE} levels); \
             mean difference {:.1} levels",
            off * 100.0,
            mean
        ),
        Pair::Sizes { egui, gpui } => format!(
            "sizes differ: egui {} × {}, GPUI {} × {}",
            egui.0, egui.1, gpui.0, gpui.1
        ),
        Pair::Missing { egui, gpui } => match (egui, gpui) {
            (true, false) => "not drawn by GPUI yet".into(),
            (false, true) => "no egui golden".into(),
            _ => "neither drawn".into(),
        },
    }
}

/// The page's own folder to a repository path.
fn from_page(path: &str) -> String {
    let up = "../".repeat(OUT.split('/').count());
    format!("{up}{path}")
}

fn html(
    surfaces: &[Surface],
    drawn: &BTreeMap<String, Drawn>,
    overall: Option<&Verdict>,
    verdicts: &BTreeMap<String, Verdict>,
    pairs: &BTreeMap<Key, Pair>,
) -> String {
    let mut h = String::from(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>Screenshot gallery: egui | GPUI (#399)</title>\n<style>\n\
         body { font-family: system-ui, sans-serif; margin: 1.5rem; color: #222; }\n\
         h2 { border-bottom: 2px solid #ccc; margin-top: 2.5rem; }\n\
         section.surface { border-top: 1px solid #ddd; padding-top: .5rem; margin-top: 1.5rem; }\n\
         table.pair { border-collapse: collapse; width: 100%; table-layout: fixed; }\n\
         table.pair td, table.pair th { vertical-align: top; padding: 4px; }\n\
         table.pair img { width: 100%; border: 1px solid #bbb; }\n\
         .note { color: #555; font-size: .9rem; }\n\
         .ok { color: #176f2c; } .todo { color: #9a5b00; } .gap { color: #a11; }\n\
         nav ol { columns: 3; font-size: .9rem; }\n\
         </style>\n</head>\n<body>\n\
         <h1>Screenshot gallery: egui | GPUI (#399)</h1>\n",
    );
    let approved = verdicts.values().filter(|v| v.approved).count();
    let _ = write!(
        h,
        "<p>Every surface of the Screenshot gallery in each Look at 1× and 2×: the egui golden \
         (<code>{EGUI_DIR}/</code>) on the left, the GPUI golden (<code>{GPUI_DIR}/</code>, drawn \
         on Linux) on the right. Each pair says how far apart they are. Click an image to open it \
         at full size. Record your verdicts in <code>{CHECKLIST}</code> (tick a surface when its \
         GPUI images are approved; write what must change after its arrow), then run \
         <code>cargo xtask gallery --side-by-side</code> again to see them here. \
         docs/dev/screenshot-gallery.md says more.</p>\n\
         <p>Approved so far: <strong>{approved} of {}</strong> surfaces. The whole gallery: \
         <strong>{}</strong>.</p>\n",
        surfaces.len(),
        if overall.is_some_and(|v| v.approved) {
            "approved"
        } else {
            "not approved yet"
        }
    );
    h.push_str("<nav><ol>\n");
    for s in surfaces {
        let _ = writeln!(
            h,
            "<li><a href=\"#{}\">{}</a></li>",
            escape(&s.slug),
            escape(&s.title)
        );
    }
    h.push_str("</ol></nav>\n");
    let mut section = "";
    for s in surfaces {
        if s.section != section {
            section = &s.section;
            let _ = writeln!(h, "<h2>{}</h2>", escape(section));
        }
        let _ = writeln!(
            h,
            "<section class=\"surface\" id=\"{}\">\n<h3>{} <code>{}</code></h3>",
            escape(&s.slug),
            escape(&s.title),
            escape(&s.slug)
        );
        if let Some(d) = drawn.get(&s.slug) {
            let class = if d.by.starts_with("not") {
                "gap"
            } else {
                "note"
            };
            let _ = writeln!(
                h,
                "<p class=\"{class}\">GPUI: {}{}</p>",
                escape(&d.by),
                if d.note.is_empty() {
                    String::new()
                } else {
                    format!(" — {}", escape(&d.note))
                }
            );
        }
        match verdicts.get(&s.slug) {
            Some(v) if v.approved => {
                let _ = writeln!(
                    h,
                    "<p class=\"ok\">Owner: approved{}</p>",
                    if v.note.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", escape(&v.note))
                    }
                );
            }
            Some(v) if !v.note.is_empty() => {
                let _ = writeln!(h, "<p class=\"todo\">Owner: {}</p>", escape(&v.note));
            }
            _ => {
                let _ = writeln!(h, "<p class=\"todo\">Owner: not reviewed yet</p>");
            }
        }
        h.push_str("<table class=\"pair\">\n<tr><th>egui</th><th>GPUI</th></tr>\n");
        for (look, look_title) in LOOKS {
            for scale in SCALES {
                let key = (s.slug.clone(), look, scale);
                let name = file_name(&key);
                let pair = pairs.get(&key).cloned().unwrap_or(Pair::Missing {
                    egui: false,
                    gpui: false,
                });
                let cell = |dir: &str, present: bool| {
                    if present {
                        let src = escape(&from_page(&format!("{dir}/{name}")));
                        format!(
                            "<a href=\"{src}\"><img loading=\"lazy\" src=\"{src}\" \
                             alt=\"{} — {look_title} {scale}\"></a>",
                            escape(&s.title)
                        )
                    } else {
                        "<p class=\"gap\">not drawn</p>".into()
                    }
                };
                let (egui, gpui) = match &pair {
                    Pair::Missing { egui, gpui } => (*egui, *gpui),
                    _ => (true, true),
                };
                let _ = writeln!(
                    h,
                    "<tr><td colspan=\"2\" class=\"note\">{look_title} {scale}: {}</td></tr>\n\
                     <tr><td>{}</td><td>{}</td></tr>",
                    escape(&describe(&pair)),
                    cell(EGUI_DIR, egui),
                    cell(GPUI_DIR, gpui)
                );
            }
        }
        h.push_str("</table>\n</section>\n");
    }
    h.push_str("</body>\n</html>\n");
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "# Screenshot gallery\n\n## Tabs\n\n### Library\n\n\
        | Light | Dark | Sepia |\n|---|---|---|\n| ![Library, Light](gallery/tab-library-light-1x.png) | x | y |\n\n\
        ## Dialogs and popovers\n\n### Find bar\n\n| Light |\n|---|\n\
        | ![Find bar, Light](gallery/find-bar-light-1x.png) |\n";

    #[test]
    fn the_surfaces_are_read_from_the_egui_page_in_order() {
        let s = surfaces(PAGE);
        assert_eq!(
            s,
            vec![
                Surface {
                    section: "Tabs".into(),
                    title: "Library".into(),
                    slug: "tab-library".into()
                },
                Surface {
                    section: "Dialogs and popovers".into(),
                    title: "Find bar".into(),
                    slug: "find-bar".into()
                },
            ]
        );
    }

    #[test]
    fn the_checklist_keeps_ticks_and_notes_and_adds_new_surfaces() {
        let s = surfaces(PAGE);
        let first = checklist(&s, None, &BTreeMap::new());
        assert!(first.contains("- [ ] **The whole GPUI gallery is approved**:\n"));
        assert!(first.contains("- [ ] `tab-library` Library →\n"));
        // The owner ticks one and notes the other.
        let edited = first
            .replace(
                "- [ ] `tab-library` Library →",
                "- [x] `tab-library` Library → fine",
            )
            .replace(
                "- [ ] `find-bar` Find bar →",
                "- [ ] `find-bar` Find bar → the count is cut: see 2x",
            );
        let (overall, v) = verdicts(&edited);
        assert_eq!(overall, Some(Verdict::default()));
        assert_eq!(
            v["tab-library"],
            Verdict {
                approved: true,
                note: "fine".into(),
                titled: false,
            }
        );
        assert_eq!(v["find-bar"].note, "the count is cut: see 2x");
        let again = checklist(&s, overall.as_ref(), &v);
        assert_eq!(again, edited, "a run changes nothing the owner wrote");
        // A title with a colon keeps its note whole.
        let colon = vec![Surface {
            section: "Tabs".into(),
            title: "Library rows: narrow Panel".into(),
            slug: "library-rows-narrow-panel".into(),
        }];
        let noted = checklist(&colon, None, &BTreeMap::new())
            .replace("narrow Panel →", "narrow Panel → cut: the badge");
        let (_, v2) = verdicts(&noted);
        assert_eq!(v2["library-rows-narrow-panel"].note, "cut: the badge");
        assert_eq!(checklist(&colon, None, &v2), noted);
        // A surface added to the gallery is added unticked.
        let mut more = s.clone();
        more.push(Surface {
            section: "Dialogs and popovers".into(),
            title: "Move Note".into(),
            slug: "move-note".into(),
        });
        let grown = checklist(&more, overall.as_ref(), &v);
        assert!(grown.contains("- [x] `tab-library` Library → fine\n"));
        assert!(grown.contains("- [ ] `move-note` Move Note →\n"));
        // A note whose arrow was deleted is kept, and the arrow comes back.
        let no_arrow = first.replace(
            "- [ ] `find-bar` Find bar →",
            "- [ ] `find-bar` Find bar the count is cut",
        );
        let (_, v3) = verdicts(&no_arrow);
        assert!(
            checklist(&s, None, &v3).contains("- [ ] `find-bar` Find bar → the count is cut\n")
        );
        // So is one whose title was edited too.
        let retitled = first.replace(
            "- [ ] `find-bar` Find bar →",
            "- [x] `find-bar` the count is cut",
        );
        let (_, v4) = verdicts(&retitled);
        assert!(
            checklist(&s, None, &v4).contains("- [x] `find-bar` Find bar → the count is cut\n")
        );
    }

    #[test]
    fn the_gpui_list_says_how_each_surface_is_drawn() {
        let d = drawn(
            "| Surface | Drawn by | Note |\n|---|---|---|\n\
             | `tab-library` | scene `tab-library` |  |\n\
             | `library-pane-searching` | not yet | the pane has no search field |\n",
        );
        assert_eq!(d["tab-library"].by, "scene `tab-library`");
        assert_eq!(d["library-pane-searching"].by, "not yet");
        assert_eq!(
            d["library-pane-searching"].note,
            "the pane has no search field"
        );
    }

    #[test]
    fn a_pair_says_how_far_apart_it_is() {
        let img = |w, h, v: u8| Some((w, h, vec![v; (w * h * 3) as usize]));
        assert_eq!(
            compare(img(2, 2, 10), img(2, 2, 11)),
            Pair::Same {
                off: 0.0,
                mean: 1.0
            }
        );
        let mut b = img(2, 2, 10).unwrap();
        b.2[0] = 20;
        match compare(img(2, 2, 10), Some(b)) {
            Pair::Same { off, .. } => assert!((off - 0.25).abs() < 1e-9),
            p => panic!("{p:?}"),
        }
        assert_eq!(
            compare(img(2, 2, 0), img(4, 4, 0)),
            Pair::Sizes {
                egui: (2, 2),
                gpui: (4, 4)
            }
        );
        assert_eq!(
            compare(img(2, 2, 0), None),
            Pair::Missing {
                egui: true,
                gpui: false
            }
        );
        assert_eq!(
            describe(&Pair::Missing {
                egui: true,
                gpui: false
            }),
            "not drawn by GPUI yet"
        );
    }

    #[test]
    fn the_page_links_both_goldens_from_the_repository() {
        let s = surfaces(PAGE);
        let mut pairs = BTreeMap::new();
        pairs.insert(
            ("tab-library".to_string(), "light", "1x"),
            Pair::Same {
                off: 0.5,
                mean: 3.0,
            },
        );
        let page = html(&s, &BTreeMap::new(), None, &BTreeMap::new(), &pairs);
        assert!(page.contains("src=\"../../docs/previews/gallery/tab-library-light-1x.png\""));
        assert!(
            page.contains("src=\"../../crates/ui-gpui/goldens/gallery/tab-library-light-1x.png\"")
        );
        assert!(page.contains("50.0 % of pixels differ"));
        assert!(!page.contains("<script"), "no script");
        assert!(!page.contains("http"), "nothing from the network");
    }
}
