//! View → Fonts (#138) on GPUI (#396), on GPUI's TestPlatform: the egui `fonts_tests.rs`, by
//! the same names. Reading fonts per script, the interface font, coverage warnings, restarts
//! and fonts missing on another computer. The installed fonts are the egui tests' TestFonts,
//! made from the bundled files.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use obs_fonts::{FaceId, FaceSet, ReadingFaces, ReadingScript};
use obs_ui_gpui::Shell;
use obs_ui_gpui::fonts::{FontFile, InstalledFamily, SystemFonts, TITLE};
use serde_json::json;
use support::Driver;
use support::windows::*;

/// Installed fonts for tests, made from the bundled files: "Test Serif" (no Hebrew letters),
/// "Test Hebrew" and "Test Bitmap" (no outlines).
struct TestFonts;

/// Gentium Plus Regular with its `glyf` and `loca` tables renamed away: the cmap still maps
/// every letter, but no glyph has an outline, as in a bitmap-only font.
fn without_outlines(bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let tables = usize::from(u16::from_be_bytes([out[4], out[5]]));
    for i in 0..tables {
        let tag = 12 + i * 16;
        match &out[tag..tag + 4] {
            b"glyf" => out[tag + 3] = b'F',
            b"loca" => out[tag + 3] = b'A',
            _ => {}
        }
    }
    out
}

impl SystemFonts for TestFonts {
    fn families(&self) -> Vec<InstalledFamily> {
        vec![
            InstalledFamily {
                name: "Test Bitmap".into(),
                styles: vec!["Regular".into()],
            },
            InstalledFamily {
                name: "Test Hebrew".into(),
                styles: vec!["Regular".into()],
            },
            InstalledFamily {
                name: "Test Serif".into(),
                styles: vec!["Regular".into(), "Italic".into()],
            },
        ]
    }

    fn load(&self, family: &str, style: &str, _bold: bool, italic: bool) -> Option<FontFile> {
        if family == "Test Bitmap" {
            return Some(FontFile {
                data: Arc::new(without_outlines(FaceId::Regular.bundled_bytes()?)),
                index: 0,
                key: "Test Bitmap/bitmap.ttf".into(),
            });
        }
        let file = match family {
            "Test Serif" if italic || style == "Italic" => FaceId::BoldItalic,
            "Test Serif" => FaceId::Bold,
            "Test Hebrew" => FaceId::Hebrew,
            _ => return None,
        };
        Some(FontFile {
            data: Arc::new(file.bundled_bytes()?.to_vec()),
            index: 0,
            key: format!("{family}/{}", file.file()),
        })
    }
}

/// The window over `session` with the TestFonts installed (`fonts`) or none.
fn with_fonts(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
    fonts: bool,
) -> (AnyWindowHandle, Entity<Shell>) {
    let source: Arc<dyn SystemFonts> = if fonts {
        Arc::new(TestFonts)
    } else {
        Arc::new(obs_ui_gpui::fonts::NoSystemFonts)
    };
    open_with(cx, session, Some(source))
}

/// The window over `session`, with `source` installed for the app's windows or (`None`) no
/// installed-fonts source at all, as the app before it is wired to one.
fn open_with(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
    source: Option<Arc<dyn SystemFonts>>,
) -> (AnyWindowHandle, Entity<Shell>) {
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        if let Some(source) = source {
            obs_ui_gpui::fonts::install_system_fonts(cx, source);
        }
        let bounds = gpui_kit::Bounds {
            origin: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            size: gpui_kit::size(
                gpui_kit::px(obs_ui_gpui::tokens::WINDOW_WIDTH),
                gpui_kit::px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    settle(cx, handle);
    (handle, shell)
}

/// The fixtures' Session plus the two Hebrew test Bibles.
fn session(name: &str) -> (obs_engine::Session, support::Lab) {
    let (mut session, lab) = support::session(name);
    // The egui tests' Hebrew Bible is the pointed Gen 1 here (`tahot-test`); the others
    // are English.
    for r in [
        support::hebrew_genesis_1(),
        support::numbered_bible("heb-num", "Hebrew numbering", "HNUM", true),
        support::numbered_bible("test-bible", "Test Bible", "TB", false),
    ] {
        support::add_resource(&mut session, &lab, &r);
    }
    (session, lab)
}

fn open_bibles(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    run(cx, shell, "resource.open", json!({ "id": "test-bible" }));
    for id in ["tahot-test", "heb-num"] {
        run(
            cx,
            shell,
            "resource.open",
            json!({ "id": id, "split": true }),
        );
    }
    settle_panes(cx, handle, shell);
}

/// Frames until every pane's layouts have arrived.
fn settle_panes(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    for _ in 0..200 {
        settle(cx, handle);
        let busy = cx.update(|cx| {
            let s = shell.read(cx);
            (s.session().workspace.tabs())
                .filter_map(|t| s.pane(t.id))
                .any(|p| p.read(cx).view().has_pending())
        });
        if !busy {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The faces each open reading view has laid out in view, by Resource id.
fn faces_in_view(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
) -> BTreeMap<String, BTreeSet<FaceId>> {
    cx.update(|cx| {
        let s = shell.read(cx);
        let mut out: BTreeMap<String, BTreeSet<FaceId>> = BTreeMap::new();
        for t in s.session().workspace.tabs() {
            if let Some(p) = s.pane(t.id) {
                let v = p.read(cx).view();
                let faces = out.entry(v.doc.manifest.resource_id.clone()).or_default();
                for (_, _, block) in v.laid_in_view(2000.0) {
                    for item in block.lines.iter().flat_map(|l| &l.items) {
                        faces.insert(item.style.face);
                    }
                }
            }
        }
        out
    })
}

/// Hebrew-text items (right-to-left body text at Hebrew size) in view in `id`'s views: their
/// faces and any `.notdef` glyphs.
fn hebrew_items(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    id: &str,
) -> (BTreeSet<FaceId>, usize) {
    cx.update(|cx| {
        let s = shell.read(cx);
        let mut faces = BTreeSet::new();
        let mut missing = 0;
        for t in s.session().workspace.tabs() {
            let Some(p) = s.pane(t.id) else { continue };
            let v = p.read(cx).view();
            if v.doc.manifest.resource_id != id {
                continue;
            }
            let hebrew_size = v.settings().size * v.settings().hebrew_scale;
            for (_, _, block) in v.laid_in_view(2000.0) {
                for item in block.lines.iter().flat_map(|l| &l.items) {
                    let text = item.style.role == obs_layout::ColorRole::Ink;
                    if text && item.rtl && (item.style.size - hebrew_size).abs() < 0.01 {
                        faces.insert(item.style.face);
                        missing += item.shaped.missing_glyphs();
                    }
                }
            }
        }
        (faces, missing)
    })
}

fn user_faces(set: &BTreeSet<FaceId>) -> Vec<FaceId> {
    set.iter().copied().filter(|f| !f.is_bundled()).collect()
}

fn reading_fonts(cx: &mut TestAppContext, shell: &Entity<Shell>) -> ReadingFaces {
    cx.update(|cx| shell.read(cx).session().text.fonts)
}

fn toast(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Option<String> {
    cx.update(|cx| shell.read(cx).toast().map(str::to_string))
}

#[gpui_kit::test]
fn a_system_serif_for_latin_changes_every_bible_pane_at_once(cx: &mut TestAppContext) {
    let (session, lab) = session("fonts-serif");
    let (handle, shell) = with_fonts(cx, session, true);
    open_bibles(cx, handle, &shell);
    let before = faces_in_view(cx, &shell);
    assert_eq!(before.len(), 3, "{before:?}");
    assert!(before.values().all(|f| user_faces(f).is_empty()));
    // A selection and each pane's location, which a font change must keep.
    let selection = obs_reading::Selection {
        anchor: obs_reading::DocPos { unit: 0, byte: 4 },
        head: obs_reading::DocPos { unit: 0, byte: 40 },
        granularity: Default::default(),
    };
    let locations: Vec<_> = cx
        .update(|cx| {
            let s = shell.read(cx);
            (s.session().workspace.tabs())
                .filter_map(|t| s.pane(t.id).cloned())
                .collect::<Vec<_>>()
        })
        .into_iter()
        .map(|p| {
            p.update(cx, |p, _| {
                p.view_mut().selection = Some(selection);
                p.view_mut().current_location()
            })
        })
        .collect();

    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "latin", "family": "Test Serif", "style": "Regular" }),
    );
    settle(cx, handle);
    // One frame later every pane has the new Text settings.
    let fonts = reading_fonts(cx, &shell);
    let serif = fonts.latin.regular;
    assert!(!serif.is_bundled());
    assert_eq!(fonts.latin.italic, fonts.latin.bold_italic);
    assert_ne!(
        fonts.latin.italic, serif,
        "the family's italic is its own face"
    );
    assert_eq!(fonts.greek, FaceSet::bundled(ReadingScript::Greek));
    assert_eq!(fonts.hebrew, FaceSet::bundled(ReadingScript::Hebrew));
    cx.update(|cx| {
        let s = shell.read(cx);
        for t in s.session().workspace.tabs() {
            if let Some(p) = s.pane(t.id) {
                let v = p.read(cx).view();
                assert_eq!(v.settings().fonts, fonts, "{}", v.doc.manifest.resource_id);
            }
        }
    });
    settle_panes(cx, handle, &shell);
    let after = faces_in_view(cx, &shell);
    for (id, faces) in &after {
        assert!(faces.contains(&serif), "{id}: {faces:?}");
        assert!(
            !faces.contains(&FaceId::Regular),
            "{id}: Latin text left in Gentium"
        );
    }
    let now: Vec<_> = cx
        .update(|cx| {
            let s = shell.read(cx);
            (s.session().workspace.tabs())
                .filter_map(|t| s.pane(t.id).cloned())
                .collect::<Vec<_>>()
        })
        .into_iter()
        .map(|p| {
            p.update(cx, |p, _| {
                assert_eq!(p.selection(), Some(selection), "selection kept");
                p.view_mut().current_location()
            })
        })
        .collect();
    assert_eq!(now, locations, "location kept");
    // Hebrew is unaffected: still Ezra SIL, every glyph present.
    assert_eq!(
        hebrew_items(cx, &shell, "tahot-test"),
        (BTreeSet::from([FaceId::Hebrew]), 0)
    );

    // Back to the bundled font.
    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "latin", "family": "" }),
    );
    settle_panes(cx, handle, &shell);
    assert_eq!(reading_fonts(cx, &shell), ReadingFaces::default());
    assert!(
        faces_in_view(cx, &shell)
            .values()
            .all(|f| user_faces(f).is_empty())
    );
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn a_font_without_hebrew_is_flagged_and_hebrew_still_renders(cx: &mut TestAppContext) {
    let (session, lab) = session("fonts-hebrew");
    let (handle, shell) = with_fonts(cx, session, true);
    open_bibles(cx, handle, &shell);
    run(cx, &shell, "view.fonts", json!({}));
    settle(cx, handle);
    assert!(shows(cx, handle, TITLE), "{:?}", all_shown(cx, handle));
    assert!(!shows(cx, handle, "Test Serif"), "nothing chosen yet");
    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "hebrew", "family": "Test Serif" }),
    );
    settle(cx, handle);
    let flagged = "This font has no Hebrew letters; Ezra SIL will be used.";
    assert!(shows(cx, handle, flagged), "{:?}", all_shown(cx, handle));
    settle_panes(cx, handle, &shell);
    assert!(!reading_fonts(cx, &shell).hebrew.regular.is_bundled());
    assert_eq!(
        hebrew_items(cx, &shell, "tahot-test"),
        (BTreeSet::from([FaceId::Hebrew]), 0),
        "Hebrew falls back to Ezra SIL"
    );
    // A Hebrew font is not flagged.
    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "hebrew", "family": "Test Hebrew" }),
    );
    settle(cx, handle);
    assert!(!shows(cx, handle, flagged));
    settle_panes(cx, handle, &shell);
    let hebrew = reading_fonts(cx, &shell).hebrew.regular;
    assert_eq!(
        hebrew_items(cx, &shell, "tahot-test"),
        (BTreeSet::from([hebrew]), 0)
    );
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn the_choice_survives_a_restart_and_a_missing_font_falls_back_once(cx: &mut TestAppContext) {
    let (session, lab) = session("fonts-restart");
    let (handle, shell) = with_fonts(cx, session, true);
    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "latin", "family": "Test Serif", "style": "Italic" }),
    );
    settle(cx, handle);
    close_window(cx, handle, shell);

    // Restart on this computer: the font is loaded again.
    let (handle, shell) = with_fonts(cx, support::reopen(&lab), true);
    let latin = reading_fonts(cx, &shell).latin;
    assert!(!latin.regular.is_bundled());
    assert_eq!(latin.regular, latin.italic, "Italic chosen as the style");
    assert_eq!(toast(cx, &shell), None);
    close_window(cx, handle, shell);

    // Another computer without the font: the bundled font, with a notice once.
    let (handle, shell) = with_fonts(cx, support::reopen(&lab), false);
    assert_eq!(reading_fonts(cx, &shell), ReadingFaces::default());
    assert_eq!(
        toast(cx, &shell).as_deref(),
        Some(
            "The font “Test Serif Italic” is not installed on this computer; Gentium Plus is used for Latin text."
        )
    );
    run(cx, &shell, "view.fonts", json!({}));
    settle(cx, handle);
    assert!(shows(
        cx,
        handle,
        "Not installed on this computer; Gentium Plus is used."
    ));
    close_window(cx, handle, shell);
    let (handle, shell) = with_fonts(cx, support::reopen(&lab), false);
    assert_eq!(toast(cx, &shell), None, "told once");
    let family = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .fonts
            .get(obs_engine::FontSlot::Latin)
            .unwrap()
            .family
            .clone()
    });
    assert_eq!(
        family, "Test Serif",
        "the choice is kept for computers that have the font"
    );
    close(cx, handle, shell, lab);
}

/// The GPUI family TestFonts' face of `family` in `style` is painted in (#515).
fn painted_family(family: &str, style: &str) -> String {
    obs_ui_gpui::fonts::gpui_family(&TestFonts.load(family, style, false, false).unwrap().key)
}

/// GPUI's counterpart of the egui test: the chosen interface face is the Look's interface
/// family, under the family GPUI paints it in (#515; GPUI falls back per glyph to the system's
/// fonts, so symbols keep drawing); the reading fonts are separate, and choosing none brings
/// the bundled font back.
#[gpui_kit::test]
fn the_interface_font_goes_first_and_keeps_the_symbol_fallbacks(cx: &mut TestAppContext) {
    let (session, lab) = session("fonts-interface");
    let (handle, shell) = with_fonts(cx, session, true);
    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "interface", "family": "Test Serif" }),
    );
    settle(cx, handle);
    let family = cx.update(|cx| obs_ui_gpui::theme::look(cx).interface_family);
    assert_eq!(
        family,
        painted_family("Test Serif", "Regular"),
        "the chosen face, as GPUI paints it (#515)"
    );
    assert_eq!(
        reading_fonts(cx, &shell),
        ReadingFaces::default(),
        "reading fonts are separate"
    );
    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "interface", "family": "" }),
    );
    settle(cx, handle);
    let family = cx.update(|cx| obs_ui_gpui::theme::look(cx).interface_family);
    assert_eq!(family, obs_ui_gpui::theme::DEFAULT_INTERFACE_FAMILY);
    close(cx, handle, shell, lab);
}

/// A bitmap-only font maps letters in its cmap but has no outlines to paint: it is refused,
/// and the text is laid out in the bundled font instead of disappearing.
#[gpui_kit::test]
fn a_font_without_outlines_is_refused_and_text_still_paints(cx: &mut TestAppContext) {
    let (session, lab) = session("fonts-bitmap");
    let (handle, shell) = with_fonts(cx, session, true);
    open_bibles(cx, handle, &shell);
    let before = faces_in_view(cx, &shell);
    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "latin", "family": "Test Bitmap" }),
    );
    settle(cx, handle);
    assert_eq!(reading_fonts(cx, &shell), ReadingFaces::default());
    assert_eq!(
        toast(cx, &shell).as_deref(),
        Some(
            "The font “Test Bitmap Regular” cannot be drawn (no outline glyphs, or not a readable \
             font); Gentium Plus is used for Latin text."
        )
    );
    settle_panes(cx, handle, &shell);
    assert_eq!(
        faces_in_view(cx, &shell),
        before,
        "every glyph still in the bundled faces"
    );
    run(cx, &shell, "view.fonts", json!({}));
    settle(cx, handle);
    assert!(
        shows(
            cx,
            handle,
            "Cannot be drawn (no outline glyphs); Gentium Plus is used."
        ),
        "{:?}",
        all_shown(cx, handle)
    );

    // The interface font is refused the same way: the bundled one stays.
    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "interface", "family": "Test Bitmap" }),
    );
    settle(cx, handle);
    let family = cx.update(|cx| obs_ui_gpui::theme::look(cx).interface_family);
    assert_eq!(family, obs_ui_gpui::theme::DEFAULT_INTERFACE_FAMILY);
    close(cx, handle, shell, lab);
}

/// Settings' font row opens the Fonts window (the egui
/// `settings_tests::rows_open_the_windows_and_tabs_that_change_them`'s Fonts part), and the
/// window chooses a family from the keyboard alone.
#[gpui_kit::test]
fn settings_choose_opens_the_fonts_window_and_the_keyboard_picks_a_family(cx: &mut TestAppContext) {
    let (session, lab) = session("fonts-from-settings");
    let (handle, shell) = with_fonts(cx, session, true);
    run(cx, &shell, "app.settings", json!({}));
    settle(cx, handle);
    let tab = tab_titled(cx, &shell, "Settings");
    cx.update(|cx| shell.update(cx, |s, _| s.set_tab_filter(tab, "Greek text font")));
    settle(cx, handle);
    click_label(cx, handle, "Choose the Greek text font");
    assert!(cx.update(|cx| shell.read(cx).fonts_window().is_some()));
    for _ in 0..40 {
        if focused_label(cx, handle).as_deref() == Some("Greek text font") {
            break;
        }
        press(cx, handle, "tab");
    }
    assert_eq!(
        focused_label(cx, handle).as_deref(),
        Some("Greek text font")
    );
    press(cx, handle, "enter");
    press(cx, handle, "down");
    press(cx, handle, "down");
    press(cx, handle, "down");
    assert_eq!(focused_label(cx, handle).as_deref(), Some("Test Serif"));
    press(cx, handle, "enter");
    let greek = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .fonts
            .get(obs_engine::FontSlot::Greek)
            .map(|c| c.family.clone())
    });
    assert_eq!(greek.as_deref(), Some("Test Serif"));
    press(cx, handle, "escape");
    assert!(cx.update(|cx| shell.read(cx).fonts_window().is_none()));
    close(cx, handle, shell, lab);
}

/// #396 review B3: with no installed-fonts source (the app not yet wired to one) the chosen
/// fonts are unknown, not missing: no notice, nothing noted in the User database, and the
/// interface family is handed to GPUI, which finds it on the computer. The Fonts window says
/// installed fonts are not available in this build.
#[gpui_kit::test]
fn without_an_installed_fonts_source_the_choices_are_unknown_not_missing(cx: &mut TestAppContext) {
    let (mut session, lab) = session("fonts-no-source");
    for slot in ["interface", "latin"] {
        session
            .run(
                "view.font",
                &json!({ "slot": slot, "family": "Test Serif", "style": "Regular" }),
            )
            .unwrap();
    }
    let (handle, shell) = open_with(cx, session, None);
    assert_eq!(toast(cx, &shell), None, "no notice");
    let family = cx.update(|cx| obs_ui_gpui::theme::look(cx).interface_family);
    assert_eq!(family, "Test Serif", "the interface family is kept");
    assert_eq!(reading_fonts(cx, &shell), ReadingFaces::default());
    cx.update(|cx| {
        let s = shell.read(cx);
        for slot in [obs_engine::FontSlot::Interface, obs_engine::FontSlot::Latin] {
            let chosen = s.session().fonts.get(slot).unwrap();
            assert!(!chosen.missing_noticed, "{slot:?}");
            assert_eq!(s.fonts_ui().missing(slot), None, "{slot:?}");
        }
    });
    run(cx, &shell, "view.fonts", json!({}));
    settle(cx, handle);
    assert!(
        shows(cx, handle, obs_ui_gpui::fonts::NOT_AVAILABLE),
        "{:?}",
        all_shown(cx, handle)
    );
    assert!(!shows(cx, handle, obs_ui_gpui::fonts::NONE_FOUND));
    assert!(!shows(
        cx,
        handle,
        "Not installed on this computer; Gentium Plus is used."
    ));
    close(cx, handle, shell, lab);
}

/// The TestFonts, counting how often the families are listed.
struct CountingFonts(std::sync::atomic::AtomicUsize);

impl SystemFonts for CountingFonts {
    fn families(&self) -> Vec<InstalledFamily> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        TestFonts.families()
    }

    fn load(&self, family: &str, style: &str, bold: bool, italic: bool) -> Option<FontFile> {
        TestFonts.load(family, style, bold, italic)
    }
}

/// #396 review N2: the installed families are listed once, as egui keeps them on its
/// `fonts_ui`, not again each time the Fonts window opens.
#[gpui_kit::test]
fn the_installed_families_are_listed_once_across_openings(cx: &mut TestAppContext) {
    let (session, lab) = session("fonts-listed-once");
    let source = Arc::new(CountingFonts(Default::default()));
    let (handle, shell) = open_with(cx, session, Some(source.clone()));
    for _ in 0..2 {
        run(cx, &shell, "view.fonts", json!({}));
        settle(cx, handle);
        assert!(shows(cx, handle, TITLE));
        press(cx, handle, "escape");
        assert!(cx.update(|cx| shell.read(cx).fonts_window().is_none()));
    }
    assert_eq!(source.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    close(cx, handle, shell, lab);
}

/// #396 review N3: the Fonts window is centred in the main window, as egui's
/// (`Align2::CENTER_CENTER`), and its list is at most `share::DIALOG` of the window's height.
#[gpui_kit::test]
fn the_fonts_window_is_centred(cx: &mut TestAppContext) {
    let (session, lab) = session("fonts-centred");
    let (handle, shell) = with_fonts(cx, session, true);
    run(cx, &shell, "view.fonts", json!({}));
    settle(cx, handle);
    let (dialog, viewport) = with_window(cx, handle, |w, _| {
        let d = (w.elements().into_iter())
            .find(|e| e.role() == Some(gpui_kit::Role::Dialog) && e.label() == Some(TITLE))
            .expect("the Fonts window")
            .bounds();
        (d, w.viewport_size())
    });
    let (cx_, cy) = (f32::from(dialog.center().x), f32::from(dialog.center().y));
    let (w, h) = (f32::from(viewport.width), f32::from(viewport.height));
    assert!((cx_ - w / 2.0).abs() <= 1.0, "{dialog:?} in {viewport:?}");
    assert!((cy - h / 2.0).abs() <= 1.0, "{dialog:?} in {viewport:?}");
    assert!(
        f32::from(dialog.size.height) <= h,
        "{dialog:?} in {viewport:?}"
    );
    close(cx, handle, shell, lab);
}

/// The Topic Guide's subtopic row heights (#183; `guide::RowPlaces`, #499), measured in the old
/// interface font, are forgotten when the font changes, even when the rows keep their width:
/// every row, in view or not, is measured again in the new face (built in its first frame), so
/// the Guide's scroll height never mixes the two.
#[gpui_kit::test]
fn an_interface_font_change_remeasures_topic_rows_out_of_view(cx: &mut TestAppContext) {
    let (mut session, lab) = session("fonts-topic");
    support::add_resource(&mut session, &lab, &support::long_topical_index());
    session.appearance.reduce_motion = true;
    let (handle, shell) = with_fonts(cx, session, true);
    let out = shell.update(cx, |s, cx| {
        let out = s.run(
            "guide.topic_guide",
            &json!({ "topic": "Prayer", "split": true }),
        );
        cx.notify();
        out
    });
    let tab = obs_engine::TabId(out.unwrap()["tab"].as_u64().unwrap());
    let show_all = "Show all 60 subtopics";
    // The Guide's sections, read by the jobs (inline here) and laid out.
    let jobs = |cx: &mut TestAppContext| {
        for _ in 0..60 {
            shell.read_with(cx, |s, _| s.session().jobs().pump(16));
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(16));
            settle(cx, handle);
        }
    };
    jobs(cx);
    let scope = format!("\"guide-scroll\", {})", tab.0);
    let page = with_window(cx, handle, |w, _| {
        (w.elements().into_iter())
            .find(|e| (e.path().last()).is_some_and(|i| format!("{i:?}").contains(&scope)))
            .expect("the Topic Guide's page")
            .bounds()
            .center()
    });
    let down = |dy: f32| {
        gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(-dy)))
    };
    for _ in 0..60 {
        if shows(cx, handle, show_all) {
            break;
        }
        wheel(cx, handle, page, down(60.0));
    }
    // Well inside the page, not at its clipped edge.
    wheel(cx, handle, page, down(120.0));
    click_label(cx, handle, show_all);
    jobs(cx);
    assert!(
        shows(cx, handle, "Subtopic 12"),
        "the rest of the subtopics"
    );
    for _ in 0..10 {
        wheel(cx, handle, page, down(-20_000.0));
    }
    // The subtopic rows built in the last frame, in view or out.
    let built = |cx: &mut TestAppContext| -> usize {
        cx.run_until_parked();
        let rows: BTreeSet<String> = cx
            .update_window(handle, |_, w, _| {
                gpui_base::test_support::texts(w)
                    .iter()
                    .map(|t| t.text().to_string())
                    .filter(|t| t.starts_with("Subtopic "))
                    .collect()
            })
            .unwrap();
        rows.len()
    };
    settle(cx, handle);
    assert!(built(cx) < 60, "only the rows near the view are built");
    // The Look in the font, and the one frame it asks for: every row measured again.
    // (`view.font` makes that Look current while drawing, a frame more before the test could
    // see the first.)
    cx.update(|cx| {
        let look = obs_ui_gpui::theme::look(cx);
        obs_ui_gpui::theme::set_look(
            obs_ui_gpui::theme::Look {
                interface_family: painted_family("Test Serif", "Regular"),
                ..look
            },
            cx,
        );
    });
    assert_eq!(built(cx), 60);
    settle(cx, handle);
    run(
        cx,
        &shell,
        "view.font",
        json!({ "slot": "interface", "family": "Test Serif" }),
    );
    settle(cx, handle);
    assert_eq!(
        cx.update(|cx| obs_ui_gpui::theme::look(cx).interface_family),
        painted_family("Test Serif", "Regular")
    );
    assert!(
        built(cx) < 60,
        "measured, the rows out of view are boxes again"
    );
    close(cx, handle, shell, lab);
}

/// What a computer font is painted with (#396 review N1, #515), on a real text system (the
/// contrast audit's headless context, `support::paint`): each face is painted from the face it
/// was listed from, as egui paints it, never from another face of its family; a face without
/// an `m` (#517), which GPUI's text systems refuse, is painted from itself too; only a face
/// GPUI cannot load leaves its script in the bundled font.
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod painted_from_the_listed_face {
    use super::*;

    use crate::page_tone::{Open, close, launch, run, settle};
    use gpui_kit::HeadlessAppContext;
    use obs_engine::FontSlot;
    use obs_ui_gpui::fonts::renamed_face::renamed_face;
    use obs_ui_gpui::fonts::{Unusable, gpui_family, gpui_font_for};
    use obs_ui_gpui::reading::ReadingFonts;
    use std::borrow::Cow;

    /// The table `tag` of a font file: where it starts and its length.
    fn table(bytes: &[u8], tag: &[u8; 4]) -> (usize, usize) {
        let n = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
        let r = (0..n)
            .map(|i| 12 + 16 * i)
            .find(|r| &bytes[*r..*r + 4] == tag)
            .unwrap();
        let word = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        (word(r + 8), word(r + 12))
    }

    /// `bytes` restyled as a Condensed face of weight `weight` (its OS/2 width and weight
    /// class, bold bits and `head` style): another face of the same family, as Avenir Next
    /// Condensed is of Avenir Next. Its outlines and advances stay its own.
    fn condensed(bytes: &[u8], weight: u16) -> Vec<u8> {
        let mut out = bytes.to_vec();
        let (os2, _) = table(&out, b"OS/2");
        out[os2 + 4..os2 + 6].copy_from_slice(&weight.to_be_bytes());
        out[os2 + 6..os2 + 8].copy_from_slice(&3u16.to_be_bytes());
        let bold = weight >= 700;
        // fsSelection: BOLD (bit 5) or REGULAR (bit 6), never ITALIC.
        let selection = if bold { 1u16 << 5 } else { 1 << 6 };
        out[os2 + 62..os2 + 64].copy_from_slice(&selection.to_be_bytes());
        let (head, _) = table(&out, b"head");
        // macStyle: bold (bit 0) and condensed (bit 5).
        let style = u16::from(bold) | 1 << 5;
        out[head + 44..head + 46].copy_from_slice(&style.to_be_bytes());
        out
    }

    /// A bundled font without Latin letters, as a Hebrew-only (Ezra SIL) or Greek-only
    /// (Gentium Plus) font: its cmaps no longer map `A`–`~` (the Unicode subtables' segment or
    /// group for them ends at `@`). GPUI's text systems refuse a font without an `m`; egui
    /// draws it.
    fn without_latin(bytes: &[u8]) -> Vec<u8> {
        let mut out = bytes.to_vec();
        let (cmap, _) = table(bytes, b"cmap");
        let at = |o: usize| u16::from_be_bytes([bytes[o], bytes[o + 1]]) as usize;
        for i in 0..at(cmap + 2) {
            let sub = cmap
                + u32::from_be_bytes(bytes[cmap + 8 + 8 * i..][..4].try_into().unwrap()) as usize;
            match at(sub) {
                // Byte encoding: glyph ids by character code.
                0 => out[sub + 6 + 0x41..=sub + 6 + 0x7E].fill(0),
                4 => {
                    let segments = at(sub + 6) / 2;
                    for k in 0..segments {
                        let (end, start) = (sub + 14 + 2 * k, sub + 16 + 2 * (segments + k));
                        if at(start) <= 0x6D && 0x6D <= at(end) {
                            out[end..end + 2].copy_from_slice(&0x40u16.to_be_bytes());
                        }
                    }
                }
                12 => {
                    let word = |o: usize| u32::from_be_bytes(bytes[o..o + 4].try_into().unwrap());
                    for k in 0..word(sub + 12) as usize {
                        let group = sub + 16 + 12 * k;
                        if word(group) <= 0x6D && 0x6D <= word(group + 4) {
                            out[group + 4..group + 8].copy_from_slice(&0x40u32.to_be_bytes());
                        }
                    }
                }
                other => panic!("cmap format {other}"),
            }
        }
        out
    }

    /// Ezra SIL with none of its letters or digits, Latin or Hebrew (a font of Hebrew points,
    /// accents and punctuation only, as a font for another script maps none of them): its
    /// Unicode subtable's run from the space ends at `/`, and its alef–tav segment is moved to
    /// U+05C8, which no character is assigned; its byte-encoding subtable maps none of `0`–`~`.
    fn without_letters(bytes: &[u8]) -> Vec<u8> {
        let mut out = bytes.to_vec();
        let (cmap, _) = table(bytes, b"cmap");
        let at = |o: usize| u16::from_be_bytes([bytes[o], bytes[o + 1]]) as usize;
        for i in 0..at(cmap + 2) {
            let sub = cmap
                + u32::from_be_bytes(bytes[cmap + 8 + 8 * i..][..4].try_into().unwrap()) as usize;
            match at(sub) {
                0 => out[sub + 6 + 0x30..=sub + 6 + 0x7E].fill(0),
                4 => {
                    let segments = at(sub + 6) / 2;
                    for k in 0..segments {
                        let (end, start) = (sub + 14 + 2 * k, sub + 16 + 2 * (segments + k));
                        let range_offset = sub + 16 + 2 * (3 * segments + k);
                        if at(start) == 0x20 {
                            out[end..end + 2].copy_from_slice(&0x2Fu16.to_be_bytes());
                        }
                        if at(start) == 0x5D0 {
                            assert_eq!(at(range_offset), 0, "alef–tav by idDelta");
                            for word in [start, end] {
                                out[word..word + 2].copy_from_slice(&0x5C8u16.to_be_bytes());
                            }
                        }
                    }
                }
                other => panic!("cmap format {other}"),
            }
        }
        out
    }

    /// `bytes` with its `LTSH` table (which neither `obs-fonts` nor GPUI reads) listed as
    /// running past the end of the file: `obs-fonts` lays the face out, but it cannot be made a
    /// font file of its own to add to GPUI's text system.
    fn with_a_table_past_the_end(bytes: &[u8]) -> Vec<u8> {
        let mut out = bytes.to_vec();
        let n = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
        let record = (0..n)
            .map(|i| 12 + 16 * i)
            .find(|r| &bytes[*r..*r + 4] == b"LTSH")
            .unwrap();
        out[record + 12..record + 16].copy_from_slice(&(bytes.len() as u32).to_be_bytes());
        out
    }

    /// Gentium Plus installed with its four styles (the bundled files, as fontdb lists them),
    /// plus a Condensed style and its bold (`condensed`, made from the Bold and Regular
    /// files so each measures unlike the face GPUI resolves for "Gentium Plus"); "Hebrew Only"
    /// and "Greek Only" (`without_latin`, from Ezra SIL and Gentium Plus Regular); "Hebrew Marks
    /// Only" (`without_letters`); and "Hebrew Only Damaged" (Hebrew Only
    /// `with_a_table_past_the_end`).
    struct InstalledGentium;

    impl SystemFonts for InstalledGentium {
        fn families(&self) -> Vec<InstalledFamily> {
            vec![
                InstalledFamily {
                    name: "Gentium Plus".into(),
                    styles: ["Regular", "Italic", "Bold", "Bold Italic", "Condensed"]
                        .map(Into::into)
                        .to_vec(),
                },
                InstalledFamily {
                    name: "Hebrew Only".into(),
                    styles: vec!["Regular".into()],
                },
                InstalledFamily {
                    name: "Greek Only".into(),
                    styles: vec!["Regular".into()],
                },
                InstalledFamily {
                    name: "Hebrew Only Damaged".into(),
                    styles: vec!["Regular".into()],
                },
                InstalledFamily {
                    name: "Hebrew Marks Only".into(),
                    styles: vec!["Regular".into()],
                },
            ]
        }

        fn load(&self, family: &str, style: &str, bold: bool, italic: bool) -> Option<FontFile> {
            let file = |data: Vec<u8>, key: &str| FontFile {
                data: Arc::new(data),
                index: 0,
                key: format!("installed/{key}"),
            };
            match family {
                "Hebrew Only" => {
                    let bytes = without_latin(FaceId::Hebrew.bundled_bytes()?);
                    return Some(file(bytes, "HebrewOnly.ttf"));
                }
                "Greek Only" => {
                    let bytes = without_latin(FaceId::Regular.bundled_bytes()?);
                    return Some(file(bytes, "GreekOnly.ttf"));
                }
                "Hebrew Marks Only" => {
                    let bytes = without_letters(FaceId::Hebrew.bundled_bytes()?);
                    return Some(file(bytes, "HebrewMarksOnly.ttf"));
                }
                "Hebrew Only Damaged" => {
                    let hebrew_only = without_latin(FaceId::Hebrew.bundled_bytes()?);
                    let bytes = with_a_table_past_the_end(&hebrew_only);
                    return Some(file(bytes, "HebrewOnlyDamaged.ttf"));
                }
                _ => {}
            }
            if family != "Gentium Plus" {
                return TestFonts.load(family, style, bold, italic);
            }
            if style == "Condensed" {
                return match (bold, italic) {
                    (false, false) => {
                        let bytes = condensed(FaceId::Bold.bundled_bytes()?, 400);
                        Some(file(bytes, "GentiumPlus-Condensed.ttf"))
                    }
                    (true, false) => {
                        let bytes = condensed(FaceId::Regular.bundled_bytes()?, 700);
                        Some(file(bytes, "GentiumPlus-CondensedBold.ttf"))
                    }
                    // No Condensed Italic: the upright face stands for it.
                    _ => None,
                };
            }
            let bold = bold || style.starts_with("Bold");
            let italic = italic || style.ends_with("Italic");
            let face = match (bold, italic) {
                (false, false) => FaceId::Regular,
                (false, true) => FaceId::Italic,
                (true, false) => FaceId::Bold,
                (true, true) => FaceId::BoldItalic,
            };
            Some(file(face.bundled_bytes()?.to_vec(), face.file()))
        }
    }

    fn open(cx: &mut HeadlessAppContext, name: &str) -> Open {
        cx.update(|cx| obs_ui_gpui::fonts::install_system_fonts(cx, Arc::new(InstalledGentium)));
        launch(cx, name)
    }

    fn choose(cx: &mut HeadlessAppContext, o: &Open, slot: &str, family: &str, style: &str) {
        run(
            cx,
            o,
            "view.font",
            json!({ "slot": slot, "family": family, "style": style }),
        );
        settle(cx, o);
    }

    /// The advance of `m` in the GPUI font that paints `face`, at its file's units per em.
    fn painted_advance(cx: &mut HeadlessAppContext, face: FaceId) -> Option<f32> {
        painted_advance_of(cx, face, 'm')
    }

    /// The advance of `c` in the GPUI font that paints `face`, at its file's units per em.
    fn painted_advance_of(cx: &mut HeadlessAppContext, face: FaceId, c: char) -> Option<f32> {
        cx.update(|cx| {
            let font = cx.global::<ReadingFonts>().get(face)?;
            let em = gpui_kit::px(cx.text_system().units_per_em(font) as f32);
            let advance = cx.text_system().advance(font, em, c).ok()?;
            Some(f32::from(advance.width))
        })
    }

    /// `text` laid out by GPUI's own text system in `family` (as the Fonts window's preview
    /// is): each glyph's font and glyph id, sorted.
    fn gpui_glyphs(
        cx: &mut HeadlessAppContext,
        o: &Open,
        family: &str,
        text: &str,
    ) -> Vec<(gpui_kit::FontId, u32)> {
        let run = gpui_kit::TextRun {
            len: text.len(),
            font: gpui_kit::font(family.to_string()),
            ..Default::default()
        };
        let layout = cx
            .update_window(o.handle, |_, window, _| {
                window
                    .text_system()
                    .layout_line(text, gpui_kit::px(32.), &[run], None)
            })
            .unwrap();
        let mut glyphs: Vec<_> = (layout.runs.iter())
            .flat_map(|r| r.glyphs.iter().map(|g| (r.font_id, g.id.0)))
            .collect();
        glyphs.sort_by_key(|(font, id)| (font.0, *id));
        glyphs
    }

    /// `text`'s glyph ids as `obs-fonts` shapes it in `face` (the ids the reading pane paints),
    /// sorted.
    fn laid_out_glyphs(face: FaceId, text: &str, rtl: bool) -> Vec<u32> {
        let style = obs_fonts::ShapeStyle::new(face, 32.0, false, rtl);
        let run = obs_fonts::shape_uncached(text, style).unwrap();
        assert_eq!(run.missing_glyphs(), 0, "{text}");
        let mut ids: Vec<u32> = run.glyphs.iter().map(|g| g.id).collect();
        ids.sort_unstable();
        ids
    }

    /// The face a script's chosen font is painted from, in GPUI and by `obs-fonts`, checked
    /// against each other: its GPUI font measures `letters` as the face does, and GPUI's own
    /// text system lays `letters` out in the face's GPUI family (the Fonts window's preview)
    /// with that font and the glyph ids the reading pane paints. Before #517 a face without an
    /// `m` was refused and its script kept the bundled font.
    fn assert_painted_from_itself(
        cx: &mut HeadlessAppContext,
        o: &Open,
        slot: FontSlot,
        letters: &str,
        rtl: bool,
    ) {
        let script = slot.script().unwrap();
        let set = cx.update(|cx| *o.shell.read(cx).session().text.fonts.get(script));
        let missing = cx.update(|cx| o.shell.read(cx).fonts_ui().missing(slot));
        assert_eq!((missing, toast(cx, o)), (None, None));
        assert!(!set.regular.is_bundled(), "{set:?}");
        let face = obs_fonts::face(set.regular).unwrap();
        assert!(!face.covers('m'), "the face itself still has no m");
        for c in letters.chars() {
            assert_eq!(
                painted_advance_of(cx, set.regular, c),
                face.advance_of(c),
                "{c}"
            );
        }
        let font = cx
            .update(|cx| cx.global::<ReadingFonts>().get(set.regular))
            .unwrap();
        let family = cx.update(|cx| {
            o.shell
                .read(cx)
                .fonts_ui()
                .painted_family(slot)
                .unwrap()
                .to_string()
        });
        let gpui = gpui_glyphs(cx, o, &family, letters);
        let ours: Vec<_> = (laid_out_glyphs(set.regular, letters, rtl).into_iter())
            .map(|id| (font, id))
            .collect();
        assert_eq!(
            gpui, ours,
            "GPUI lays {letters} out in the face, as obs-fonts does"
        );
    }

    fn advance(face: FaceId) -> f32 {
        obs_fonts::face(face).unwrap().advance_of('m').unwrap()
    }

    fn toast(cx: &mut HeadlessAppContext, o: &Open) -> Option<String> {
        cx.update(|cx| o.shell.read(cx).toast().map(str::to_string))
    }

    /// Choosing Gentium Plus's Bold style: its upright face is the Bold file, which GPUI must
    /// paint from the Bold face, not from the family's Regular (what asking GPUI for the family
    /// alone gives). Its italic is the Bold Italic file, painted from that face.
    #[test]
    fn a_chosen_style_is_painted_from_the_face_it_was_listed_from() {
        let mut cx = support::paint::context();
        let o = open(&mut cx, "fonts-painted-style");
        choose(&mut cx, &o, "latin", "Gentium Plus", "Bold");
        let latin = cx.update(|cx| o.shell.read(cx).session().text.fonts.latin);
        assert!(!latin.regular.is_bundled(), "{latin:?}");
        assert!(!latin.italic.is_bundled(), "{latin:?}");
        assert_eq!(
            painted_advance(&mut cx, latin.regular),
            Some(advance(FaceId::Bold)),
            "the Bold style painted from the Bold face"
        );
        assert_ne!(advance(FaceId::Bold), advance(FaceId::Regular));
        assert_eq!(
            painted_advance(&mut cx, latin.italic),
            Some(advance(FaceId::BoldItalic)),
            "its italic painted from the Bold Italic face"
        );
        assert_eq!(toast(&mut cx, &o), None);
        close(&mut cx, o);
    }

    /// #515: a Condensed style (a width GPUI's `Font` cannot ask for: asked for "Gentium
    /// Plus", GPUI resolves the normal-width face) is painted from the Condensed face, and its
    /// bold from the Condensed Bold face, as egui paints them; no notice. Before #515 the
    /// script kept the bundled font with "cannot be drawn in that style here".
    #[test]
    fn a_condensed_style_and_its_bold_are_painted_from_their_faces() {
        let mut cx = support::paint::context();
        let o = open(&mut cx, "fonts-painted-condensed");
        choose(&mut cx, &o, "latin", "Gentium Plus", "Condensed");
        let latin = cx.update(|cx| o.shell.read(cx).session().text.fonts.latin);
        let missing = cx.update(|cx| o.shell.read(cx).fonts_ui().missing(FontSlot::Latin));
        assert_eq!((missing, toast(&mut cx, &o)), (None, None));
        assert!(!latin.regular.is_bundled(), "{latin:?}");
        assert_ne!(
            latin.bold, latin.regular,
            "the Condensed Bold face is its own"
        );
        assert_eq!(
            painted_advance(&mut cx, latin.regular),
            Some(advance(FaceId::Bold)),
            "the Condensed face (made from the Bold file) painted from itself"
        );
        assert_eq!(
            painted_advance(&mut cx, latin.bold),
            Some(advance(FaceId::Regular)),
            "the Condensed Bold face (made from the Regular file) painted from itself"
        );
        close(&mut cx, o);
    }

    /// #515: a family GPUI does not know by the name it was listed under ("Test Serif", the
    /// Bold and Bold Italic files) and an interface font in a Condensed style are painted from
    /// the faces they were listed from.
    #[test]
    fn a_family_gpui_knows_by_another_name_and_the_interface_font_are_painted_from_their_faces() {
        let mut cx = support::paint::context();
        let o = open(&mut cx, "fonts-painted-renamed");
        choose(&mut cx, &o, "latin", "Test Serif", "Regular");
        choose(&mut cx, &o, "interface", "Gentium Plus", "Condensed");
        let latin = cx.update(|cx| o.shell.read(cx).session().text.fonts.latin);
        assert_eq!(toast(&mut cx, &o), None);
        assert_eq!(
            painted_advance(&mut cx, latin.regular),
            Some(advance(FaceId::Bold))
        );
        assert_eq!(
            painted_advance(&mut cx, latin.italic),
            Some(advance(FaceId::BoldItalic))
        );
        let condensed = InstalledGentium
            .load("Gentium Plus", "Condensed", false, false)
            .unwrap();
        let family = cx.update(|cx| obs_ui_gpui::theme::look(cx).interface_family);
        assert_eq!(family, obs_ui_gpui::fonts::gpui_family(&condensed.key));
        let interface = cx.update(|cx| {
            let font = cx
                .text_system()
                .resolve_font(&gpui_kit::font(family.clone()));
            let em = gpui_kit::px(cx.text_system().units_per_em(font) as f32);
            f32::from(cx.text_system().advance(font, em, 'm').unwrap().width)
        });
        assert_eq!(
            interface,
            advance(FaceId::Bold),
            "the interface in the Condensed face"
        );
        close(&mut cx, o);
    }

    /// `gpui_font_for`'s family check alone: a family GPUI has no font for resolves to the
    /// first of GPUI's fallbacks (`.ZedMono`, which is "Lilex": here Gentium Plus Regular under
    /// that name), which measures as Gentium Plus Regular does; it is still not that family's
    /// font. Asked for by its own name, the same font passes.
    #[test]
    fn a_fallback_that_measures_as_the_face_is_not_taken_for_its_family() {
        let mut cx = support::paint::context();
        let regular = FaceId::Regular.bundled_bytes().unwrap();
        let lilex = renamed_face(regular, 0, "Lilex", "Lilex-Regular").unwrap();
        cx.update(|cx| cx.text_system().add_fonts(vec![Cow::Owned(lilex)]))
            .unwrap();
        let face = obs_fonts::face(FaceId::Regular).unwrap();
        let unregistered = gpui_family("installed/NotAdded.ttf");
        let (lilex, fallback) = cx.update(|cx| {
            (
                gpui_font_for(cx, "Lilex", &face),
                gpui_font_for(cx, &unregistered, &face),
            )
        });
        assert!(lilex.is_some(), "the fallback measures as the face");
        assert_eq!(fallback, None, "a fallback is not the family's font");
    }

    /// #517: a Hebrew-only face (Ezra SIL without Latin letters, so without an `m`, which
    /// GPUI's text systems refuse) is painted from itself, as egui paints it; no notice.
    #[test]
    fn a_hebrew_only_face_is_painted_from_itself() {
        let mut cx = support::paint::context();
        let o = open(&mut cx, "fonts-painted-hebrew-only");
        choose(&mut cx, &o, "hebrew", "Hebrew Only", "Regular");
        assert_painted_from_itself(&mut cx, &o, FontSlot::Hebrew, "בראשית", true);
        close(&mut cx, o);
    }

    /// #517: a face without Latin letters in a format 12 cmap too (Gentium Plus without them,
    /// a Greek-only font) is painted from itself.
    #[test]
    fn a_face_without_latin_is_painted_from_itself() {
        let mut cx = support::paint::context();
        let o = open(&mut cx, "fonts-painted-greek-only");
        choose(&mut cx, &o, "greek", "Greek Only", "Regular");
        assert_painted_from_itself(&mut cx, &o, FontSlot::Greek, "λόγος", false);
        close(&mut cx, o);
    }

    /// #517: a face that maps none of the letters `gpui_font_for` measures by (a font for
    /// another script, here one of Hebrew points, accents and punctuation) is measured by the
    /// first characters it maps instead, and painted from itself: egui draws its characters.
    #[test]
    fn a_face_without_any_letter_measured_is_measured_by_its_own_characters() {
        let mut cx = support::paint::context();
        let o = open(&mut cx, "fonts-painted-marks-only");
        choose(&mut cx, &o, "hebrew", "Hebrew Marks Only", "Regular");
        let hebrew = cx.update(|cx| o.shell.read(cx).session().text.fonts.hebrew);
        let missing = cx.update(|cx| o.shell.read(cx).fonts_ui().missing(FontSlot::Hebrew));
        assert_eq!((missing, toast(&mut cx, &o)), (None, None));
        assert!(!hebrew.regular.is_bundled(), "{hebrew:?}");
        let face = obs_fonts::face(hebrew.regular).unwrap();
        assert!(!face.covers('א') && !face.covers('0') && face.covers('\u{05BE}'));
        for c in ['!', '\u{05BE}', '\u{05C3}'] {
            let painted = painted_advance_of(&mut cx, hebrew.regular, c);
            assert_eq!(painted, face.advance_of(c), "{c:?}");
        }
        close(&mut cx, o);
    }

    /// #517: a face without an `m` is not the interface font: GPUI lays the interface's text
    /// out, and the glyph its `m` was mapped to would be drawn for every `m`. The Look keeps
    /// the family's name, as for a face GPUI cannot load.
    #[test]
    fn a_face_without_an_m_is_not_the_interface_font() {
        let mut cx = support::paint::context();
        let o = open(&mut cx, "fonts-painted-interface-without-m");
        // Painted from itself for Hebrew first: the face is in GPUI's text system with an `m`.
        choose(&mut cx, &o, "hebrew", "Hebrew Only", "Regular");
        choose(&mut cx, &o, "interface", "Hebrew Only", "Regular");
        let painted = cx.update(|cx| {
            let fonts = o.shell.read(cx).fonts_ui();
            (
                fonts.painted_family(FontSlot::Hebrew).is_some(),
                fonts
                    .painted_family(FontSlot::Interface)
                    .map(str::to_string),
            )
        });
        assert_eq!(painted, (true, None));
        let family = cx.update(|cx| obs_ui_gpui::theme::look(cx).interface_family);
        assert_eq!(family, "Hebrew Only");
        close(&mut cx, o);
    }

    /// A face GPUI cannot load (here one that cannot be made a font file of its own) would
    /// paint the wrong glyphs: the script keeps the bundled font, with a notice, as for a font
    /// without outlines.
    #[test]
    fn a_face_gpui_cannot_load_falls_back_to_the_bundled_font() {
        let mut cx = support::paint::context();
        let o = open(&mut cx, "fonts-painted-unloadable");
        choose(&mut cx, &o, "hebrew", "Hebrew Only Damaged", "Regular");
        let fonts = cx.update(|cx| o.shell.read(cx).session().text.fonts);
        assert_eq!(fonts, ReadingFaces::default());
        let missing = cx.update(|cx| o.shell.read(cx).fonts_ui().missing(FontSlot::Hebrew));
        assert_eq!(missing, Some(Unusable::GpuiCannotLoad));
        assert_eq!(
            toast(&mut cx, &o).as_deref(),
            Some(
                "The font “Hebrew Only Damaged Regular” cannot be drawn by this app's text \
                 system; Ezra SIL is used for Hebrew text."
            )
        );
        close(&mut cx, o);
    }
}
