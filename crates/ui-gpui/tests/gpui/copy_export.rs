//! Copy verses, Export Notes and Print (#154) on GPUI (#395): the Copy verses window opened
//! from the Edit menu, a Copy preset saved and chosen again, the preview, the three Copy buttons
//! and Print; the Notes Tool's Export menu writing a Markdown file and its Print page. Each test
//! names the egui test it ports (`crates/ui-egui/src/copy_export_tests.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::{AppContext as _, Bounds, Pixels, TestAppContext};
use obs_engine::testing::bibles::{bible, paragraphed_bible, v};
use obs_model::Direction;
use obs_scripture::{Book, Verse};
use obs_ui_gpui::copy_verses::{PreviewLine, RichClipboard};
use serde_json::json;
use support::Driver as _;
use support::pane::{self, Open};

const KJV: [&str; 3] = [
    "¶ For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.",
    "For God sent not his Son into the world to condemn the world; but that the world through him might be saved.",
    "¶ He that believeth on him is not condemned: but he that believeth not is condemned already, because he hath not believed in the name of the only begotten Son of God.",
];

const BSB: [&str; 3] = [
    "For God so loved the world that He gave His one and only Son, that everyone who believes in Him shall not perish but have eternal life.",
    "For God did not send His Son into the world to condemn the world, but to save the world through Him.",
    "Whoever believes in Him is not condemned, but whoever does not believe has already been condemned, because he has not believed in the name of God’s one and only Son.",
];

fn john(text: [&str; 3]) -> Vec<(Verse, &str)> {
    let mut verses = vec![(v(Book::John, 3, 15), "Verse fifteen.")];
    verses.extend((16..=18).zip(text).map(|(n, t)| (v(Book::John, 3, n), t)));
    verses.push((v(Book::John, 3, 19), "Verse nineteen."));
    verses
}

/// TB at Genesis 30:1 (the egui harness's launch), with the KJV (each verse its own
/// paragraph) and the BSB (one paragraph) of John 3:15-19 in the library.
fn launch(cx: &mut TestAppContext, name: &str) -> Open {
    let o = pane::open(
        cx,
        name,
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            bible("kjv", "KJV", &john(KJV), None, &[]),
            paragraphed_bible("bsb", "BSB", &john(BSB), Direction::Ltr),
        ],
        "test-bible",
        "Gen 30:1",
    );
    let root = o.lab.root.clone();
    o.shell.update(cx, |s, _| s.set_print_folder(root));
    cx.update_window(o.handle, |_, window, _| window.activate_window())
        .unwrap();
    o
}

/// Rich text the app put on the clipboard: (HTML, plain text).
#[derive(Default)]
struct Clipboard(Mutex<Vec<(String, String)>>);

impl RichClipboard for Clipboard {
    fn copy_html(&self, html: &str, plain: &str) -> Result<(), String> {
        self.0.lock().unwrap().push((html.into(), plain.into()));
        Ok(())
    }
}

/// The Copy verses window's bounds, while it is open.
fn window_bounds(cx: &mut TestAppContext, o: &Open) -> Option<Bounds<Pixels>> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .find(|e| {
                e.role() == Some(gpui_kit::Role::Dialog)
                    && e.label() == Some(obs_ui_gpui::copy_verses::TITLE)
            })
            .map(|e| e.bounds())
    })
    .unwrap()
}

fn is_open(cx: &mut TestAppContext, o: &Open) -> bool {
    o.shell.read_with(cx, |s, _| s.copy_window().is_some())
}

/// Click the element labelled `label` inside the Copy verses window.
fn click_in_window(cx: &mut TestAppContext, o: &Open, label: &str) {
    settle_preview(cx, o);
    let w = window_bounds(cx, o).expect("the Copy verses window is open");
    let at = cx
        .update_window(o.handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .filter(|e| e.label() == Some(label) && e.visible())
                .find(|e| w.contains(&e.bounds().center()))
                .map(|e| e.bounds().center())
        })
        .unwrap()
        .unwrap_or_else(|| panic!("no {label:?} in the window: {:?}", pane::labels(cx, o)));
    pane::click(cx, o, at);
}

/// Replace a field's text: click it, select all, type.
fn type_into(cx: &mut TestAppContext, o: &Open, label: &str, text: &str) {
    click_in_window(cx, o, label);
    pane::press(cx, o, "secondary-a");
    pane::type_text(cx, o, text);
}

/// The preview's lines drawn last frame, with their layouts once laid out.
fn shown(
    cx: &mut TestAppContext,
    o: &Open,
) -> Vec<(PreviewLine, Option<Arc<obs_layout::LaidBlock>>)> {
    o.shell.read_with(cx, |s, cx| {
        s.copy_window()
            .map(|w| w.read(cx).shown().to_vec())
            .unwrap_or_default()
    })
}

/// Frames until the preview's lines are laid out.
fn settle_preview(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..400 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        let pending = o.shell.read_with(cx, |s, cx| {
            s.copy_window().is_some_and(|w| w.read(cx).has_pending())
        });
        let laid = shown(cx, o)
            .iter()
            .all(|(line, laid)| line.text.is_empty() || laid.is_some());
        if !pending && laid {
            pane::frames(cx, o.handle, 1);
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The preview's text once laid out, a line per preview line.
fn preview_text(cx: &mut TestAppContext, o: &Open) -> String {
    settle_preview(cx, o);
    let lines = shown(cx, o);
    assert!(
        lines
            .iter()
            .all(|(line, laid)| line.text.is_empty() || laid.is_some()),
        "the preview settles"
    );
    let text: Vec<String> = lines.into_iter().map(|(line, _)| line.text).collect();
    text.join("\n")
}

/// The print page the app last opened in the browser (a `file://` URL).
fn print_page(cx: &mut TestAppContext) -> String {
    let url = cx.opened_url().expect("a page was opened");
    let encoded = url.strip_prefix("file://").unwrap().as_bytes();
    let mut bytes = Vec::new();
    let mut i = 0;
    while i < encoded.len() {
        if encoded[i] == b'%' {
            let hex = std::str::from_utf8(&encoded[i + 1..i + 3]).unwrap();
            bytes.push(u8::from_str_radix(hex, 16).unwrap());
            i += 3;
        } else {
            bytes.push(encoded[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(bytes).unwrap();
    let path = match path.as_bytes() {
        [b'/', _, b':', ..] => &path[1..],
        _ => &path,
    };
    assert!(!url.contains(' '), "{url}");
    std::fs::read_to_string(path).unwrap()
}

fn expected_markdown() -> String {
    format!(
        "John 3:16-18 (KJV)\n\n“**16** {}\n\n**17** {}\n\n**18** {}”\n\n\
         John 3:16-18 (BSB)\n\n“**16** {} **17** {} **18** {}”",
        KJV[0], KJV[1], KJV[2], BSB[0], BSB[1], BSB[2]
    )
}

fn expected_html() -> String {
    let n = |n: u16| format!("<sup>{n}</sup>\u{a0}");
    format!(
        "<p dir=\"auto\">John 3:16-18 (KJV)</p>\n<p dir=\"auto\">“{}{}</p>\n<p dir=\"auto\">{}{}</p>\n<p dir=\"auto\">{}{}”</p>\n\
         <p dir=\"auto\">John 3:16-18 (BSB)</p>\n<p dir=\"auto\">“{}{} {}{} {}{}”</p>",
        n(16),
        KJV[0],
        n(17),
        KJV[1],
        n(18),
        KJV[2],
        n(16),
        BSB[0],
        n(17),
        BSB[1],
        n(18),
        BSB[2]
    )
}

/// The texts the chrome's text system drew last frame (the egui harness's `texts`): not the
/// Resource text our pipeline paints.
fn chrome_texts(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        gpui_base::test_support::texts(window)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| t.text().to_string())
            .collect()
    })
    .unwrap()
}

/// Click Bible `id`'s switch in the window (two Bibles can share an abbreviation).
fn click_bible(cx: &mut TestAppContext, o: &Open, id: &str) {
    settle_preview(cx, o);
    let name = format!("copy-bible-{id}");
    let at = cx
        .update_window(o.handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .find(|e| {
                    e.path()
                        .iter()
                        .any(|p| format!("{p:?}").contains(&format!("\"{name}\"")))
                })
                .map(|e| e.bounds().center())
        })
        .unwrap()
        .unwrap_or_else(|| panic!("no switch for {id}"));
    pane::click(cx, o, at);
}

fn copy_ui<R>(
    cx: &mut TestAppContext,
    o: &Open,
    f: impl FnOnce(&obs_ui_gpui::copy_verses::CopyUi) -> R,
) -> R {
    o.shell.read_with(cx, |s, _| f(s.copy_ui()))
}

#[gpui_kit::test]
fn copy_verses_copies_jn_3_16_18_in_kjv_and_bsb_with_a_preset_as_markdown_and_rich_text(
    cx: &mut TestAppContext,
) {
    let o = launch(cx, "copy-window");
    let clipboard = Arc::new(Clipboard::default());
    o.shell
        .update(cx, |s, _| s.set_rich_clipboard(clipboard.clone()));
    pane::click_label(cx, &o, "Edit");
    pane::click_label(cx, &o, "Copy verses…");
    assert!(is_open(cx, &o), "Edit → Copy verses… opens the window");
    // It opens where the Bible Tab is, with that Bible chosen.
    assert_eq!(copy_ui(cx, &o, |c| c.passages.clone()), "Gen 30:1");
    assert_eq!(copy_ui(cx, &o, |c| c.bibles.clone()), ["test-bible"]);
    // Passages and Bibles, as a user picks them.
    type_into(cx, &o, "Passages", "Jn 3:16-18");
    click_bible(cx, &o, "test-bible");
    click_bible(cx, &o, "kjv");
    click_bible(cx, &o, "bsb");
    assert_eq!(copy_ui(cx, &o, |c| c.bibles.clone()), ["kjv", "bsb"]);
    // The Handout options, saved as a preset.
    click_in_window(cx, &o, "Reference: Before the text");
    click_in_window(cx, &o, "Quotation marks: On");
    type_into(cx, &o, "Preset name", "Handout");
    click_in_window(cx, &o, "Save preset");
    let presets = o
        .shell
        .read_with(cx, |s, _| s.session().copy_verses.presets.len());
    assert_eq!(presets, 1);
    // Something else, then the preset chosen again from the list.
    click_in_window(cx, &o, "Layout: One verse per line");
    let current = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.session()
                .copy_verses
                .current_preset()
                .map(|p| p.name.clone())
        })
    };
    assert!(current(cx).is_none());
    click_in_window(cx, &o, "Preset: Custom");
    pane::click_label(cx, &o, "Handout");
    assert_eq!(current(cx).as_deref(), Some("Handout"));

    // The Markdown preview, then Copy Markdown.
    click_in_window(cx, &o, "Markdown");
    let markdown = expected_markdown();
    assert_eq!(preview_text(cx, &o), markdown);
    // Resource text goes through the text pipeline (ADR 0004), not the chrome's text.
    let texts = chrome_texts(cx, &o);
    assert!(
        !texts.iter().any(|t| t.contains("loved the world")),
        "{texts:?}"
    );
    click_in_window(cx, &o, "Copy Markdown");
    assert_eq!(pane::clipboard(cx), Some(markdown));
    // Rich text: HTML with its plain-text form.
    click_in_window(cx, &o, "Rich text");
    let rich = preview_text(cx, &o);
    assert!(
        rich.starts_with(&format!("John 3:16-18 (KJV)\n\n“16\u{a0}{}", KJV[0])),
        "{rich}"
    );
    let numbers = shown(cx, &o)[2].0.clone();
    assert_eq!(&numbers.text[numbers.numbers[0].clone()], "16");
    click_in_window(cx, &o, "Copy rich text");
    let (html, plain) = clipboard.0.lock().unwrap().last().cloned().unwrap();
    assert_eq!(html, expected_html());
    assert!(plain.starts_with(&format!("John 3:16-18 (KJV)\n“16 {}", KJV[0])));
    click_in_window(cx, &o, "Copy plain text");
    assert_eq!(pane::clipboard(cx), Some(plain));

    // Print / Save as PDF: a print page opened in the browser.
    click_in_window(cx, &o, "Print…");
    let page = print_page(cx);
    assert!(page.contains(&expected_html()) && page.contains("window.print()"));
    pane::close(cx, o);
}

#[gpui_kit::test]
fn without_a_rich_clipboard_rich_text_is_copied_as_plain_text(cx: &mut TestAppContext) {
    let o = launch(cx, "copy-plain");
    pane::run(
        cx,
        &o,
        "tool.copy_verses",
        json!({ "passages": "Jn 3:16", "bibles": "bsb" }),
    );
    click_in_window(cx, &o, "Copy rich text");
    assert_eq!(
        pane::clipboard(cx),
        Some(format!("16 {}\nJohn 3:16 (BSB)", BSB[0]))
    );
    // A reference that does not parse says so and copies nothing.
    type_into(cx, &o, "Passages", "Hezekiah 3:16");
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("before".into()));
    click_in_window(cx, &o, "Copy Markdown");
    assert_eq!(pane::clipboard(cx).as_deref(), Some("before"));
    let texts = support::windows::all_shown(cx, o.handle);
    assert!(
        texts.iter().any(|t| t.contains("Hezekiah")),
        "the error names what did not parse: {texts:?}"
    );
    pane::close(cx, o);
}

#[gpui_kit::test]
fn the_notes_tool_exports_its_notebook_to_markdown_and_prints_it(cx: &mut TestAppContext) {
    let o = launch(cx, "copy-notes");
    let notebook = o.shell.update(cx, |s, _| {
        s.run("notebook.create", &json!({ "name": "Sermon prep" }))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    });
    pane::run(
        cx,
        &o,
        "annotation.note",
        json!({ "passage": "Jn 3:16", "body": "God's love\n# for the world", "notebook": notebook }),
    );
    pane::run(cx, &o, "tool.notes", json!({}));
    pane::run(cx, &o, "notes.notebook", json!({ "value": notebook }));
    let saved = o.lab.root.join("export.md");
    let to = saved.clone();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&asked);
    o.shell.update(cx, |s, _| {
        s.set_export_dialog(Arc::new(move |name, format| {
            log.lock().unwrap().push((name.to_string(), format));
            Some(to.clone())
        }))
    });
    pane::click_label(cx, &o, obs_ui_gpui::notes::EXPORT);
    pane::click_label(cx, &o, "Export as Markdown…");
    for _ in 0..200 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        if saved.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        asked.lock().unwrap().as_slice(),
        [(
            "Sermon prep.md".to_string(),
            obs_engine::NotesFormat::Markdown
        )]
    );
    let markdown = std::fs::read_to_string(&saved).unwrap();
    assert_eq!(
        markdown,
        // The Note as typed, its heading included (Note formatting, #186).
        "# Sermon prep\n\n## John 3:16\n\nGod's love\n# for the world\n"
    );
    pane::click_label(cx, &o, obs_ui_gpui::notes::EXPORT);
    pane::click_label(cx, &o, "Print / Save as PDF…");
    let page = print_page(cx);
    assert!(page.contains("<h1>Sermon prep</h1>") && page.contains("<h2>John 3:16</h2>"));
    pane::close(cx, o);
}

/// The egui Shell's one `doc` read (#395 review N3): a Bible read for a Tab since closed is
/// copied without reading it again (`Shell::resource_doc`).
#[gpui_kit::test]
fn a_bible_read_for_a_closed_tab_is_copied_without_reading_it(cx: &mut TestAppContext) {
    let o = launch(cx, "copy-read-once");
    let before = obs_ui_gpui::comparison::resource_reads();
    let tab = o.shell.update(cx, |s, cx| {
        let out = s.run("resource.open", &json!({ "id": "kjv" })).unwrap();
        cx.notify();
        out["tab"].as_u64().unwrap()
    });
    pane::frames(cx, o.handle, 2);
    assert_eq!(
        obs_ui_gpui::comparison::resource_reads() - before,
        1,
        "KJV read for its Tab"
    );
    pane::run(cx, &o, "tab.close", json!({ "tab": tab }));
    pane::run(
        cx,
        &o,
        "tool.copy_verses",
        json!({ "passages": "Jn 3:16", "bibles": "kjv" }),
    );
    click_in_window(cx, &o, "Copy plain text");
    let copied = pane::clipboard(cx).unwrap_or_default();
    assert!(copied.contains("For God so loved the world"), "{copied}");
    assert_eq!(
        obs_ui_gpui::comparison::resource_reads() - before,
        1,
        "KJV copied without reading it again"
    );
    pane::close(cx, o);
}

const GEN_1_1_2: [&str; 2] = ["בְּרֵאשִׁ֖ית בָּרָ֣א אֱלֹהִ֑ים אֵ֥ת הַשָּׁמַ֖יִם וְאֵ֥ת הָאָֽרֶץ׃", "וְהָאָ֗רֶץ הָיְתָ֥ה תֹ֙הוּ֙ וָבֹ֔הוּ"];

#[gpui_kit::test]
fn a_hebrew_bibles_preview_reads_right_to_left_through_the_text_pipeline(cx: &mut TestAppContext) {
    let verses: Vec<(Verse, &str)> = (1..=2)
        .zip(GEN_1_1_2)
        .map(|(n, t)| (v(Book::Genesis, 1, n), t))
        .collect();
    let o = pane::open(
        cx,
        "copy-hebrew",
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            paragraphed_bible("heb-gen", "HGEN", &verses, Direction::Rtl),
        ],
        "test-bible",
        "Gen 30:1",
    );
    pane::run(
        cx,
        &o,
        "tool.copy_verses",
        json!({ "passages": "Gen 1:1-2", "bibles": "heb-gen" }),
    );
    let first_word = "בְּרֵאשִׁ֖ית";
    let last_word = "הָאָֽרֶץ׃";
    for (format, label) in [
        (obs_engine::CopyFormat::PlainText, "Plain text"),
        (obs_engine::CopyFormat::RichText, "Rich text"),
        (obs_engine::CopyFormat::Markdown, "Markdown"),
    ] {
        click_in_window(cx, &o, label);
        assert_eq!(copy_ui(cx, &o, |c| c.preview), format);
        let text = preview_text(cx, &o);
        assert!(text.contains(first_word), "{text}");
        let texts = chrome_texts(cx, &o);
        assert!(
            !texts.iter().any(|t| t.contains(first_word)),
            "{label}: Hebrew is not drawn by the chrome's text: {texts:?}"
        );
        let settings = o.shell.read_with(cx, |s, _| s.session().text);
        let hebrew_size = settings.size * settings.hebrew_scale;
        let mut hebrew_lines = 0;
        for (line, laid) in shown(cx, &o) {
            let Some(laid) = laid else { continue };
            if !line.text.contains(first_word) {
                assert!(!line.rtl, "{label}: {:?} reads left to right", line.text);
                continue;
            }
            assert!(line.rtl, "{label}: {:?} reads right to left", line.text);
            // In the Hebrew Reading font's size, the first word to the right of the last.
            let at = |word: &str| {
                let start = line.text.find(word).unwrap();
                let (row, item) = (laid.lines.iter().enumerate())
                    .flat_map(|(row, l)| l.items.iter().map(move |i| (row, i)))
                    .find(|(_, i)| i.bytes.contains(&start))
                    .unwrap_or_else(|| panic!("{label}: no item for {word}"));
                assert!(item.rtl && (item.style.size - hebrew_size).abs() < 0.01);
                (row, -item.x)
            };
            assert!(
                at(first_word) < at(last_word),
                "{label}: Hebrew runs right to left"
            );
            hebrew_lines += 1;
        }
        assert!(hebrew_lines > 0, "{label}: a Hebrew line was laid out");
    }
    pane::close(cx, o);
}

#[gpui_kit::test]
fn updating_or_removing_a_chosen_bible_with_the_window_open_copies_the_library_as_it_is(
    cx: &mut TestAppContext,
) {
    let o = launch(cx, "copy-library-change");
    pane::run(
        cx,
        &o,
        "tool.copy_verses",
        json!({ "passages": "Jn 3:16", "bibles": "kjv,bsb" }),
    );
    click_in_window(cx, &o, "Copy plain text");
    let before = pane::clipboard(cx).unwrap();
    assert!(
        before.contains(KJV[0]) && before.contains(BSB[0]),
        "{before}"
    );
    // An update of the KJV comes in while the window is open.
    let updated = [
        "UPDATED For God so loved the world.",
        "UPDATED For God sent not his Son.",
        "UPDATED He that believeth on him.",
    ];
    let mut kjv = bible("kjv", "KJV", &john(updated), None, &[]);
    kjv.manifest.revision = 2;
    kjv.manifest.license = "CC-BY-4.0".into();
    kjv.manifest.attribution = "KJV update, CC BY 4.0.".into();
    let dir = o.lab.root.join("update");
    obs_engine::testing::bibles::write_library(&dir, &[kjv]);
    o.shell.update(cx, |s, cx| {
        s.session_mut()
            .library
            .add_file(&dir.join("kjv.obr"))
            .unwrap();
        s.session_mut()
            .workspace
            .push_effect(obs_engine::Effect::Replaced("kjv".into()));
        cx.notify();
    });
    pane::frames(cx, o.handle, 3);
    click_in_window(cx, &o, "Copy plain text");
    assert_eq!(
        pane::clipboard(cx).unwrap(),
        format!(
            "16 {}\nJohn 3:16 (KJV)\n\n16 {}\nJohn 3:16 (BSB)\n\nKJV update, CC BY 4.0.",
            updated[0], BSB[0]
        )
    );
    // The BSB is removed: it is no longer chosen, and the copy is the KJV's alone.
    pane::run(
        cx,
        &o,
        "library.remove",
        json!({ "id": "bsb", "confirm": true }),
    );
    assert_eq!(copy_ui(cx, &o, |c| c.bibles.clone()), ["kjv"]);
    click_in_window(cx, &o, "Copy plain text");
    assert_eq!(
        pane::clipboard(cx).unwrap(),
        format!(
            "16 {}\nJohn 3:16 (KJV)\n\nKJV update, CC BY 4.0.",
            updated[0]
        )
    );
    // With no Bible left, nothing is copied.
    pane::run(
        cx,
        &o,
        "library.remove",
        json!({ "id": "kjv", "confirm": true }),
    );
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("before".into()));
    click_in_window(cx, &o, "Copy plain text");
    assert_eq!(
        pane::clipboard(cx).as_deref(),
        Some("before"),
        "a removed Bible's cached copy is gone"
    );
    pane::close(cx, o);
}
