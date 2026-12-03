//! Headless rendering and goldens for GPUI surfaces (#379, ADR 0019 as amended by #374), and
//! the Screenshot gallery drawn by GPUI (#399, `rendering/gallery.rs`).
//!
//! Its own harness, because GPUI's headless renderer runs on the main thread (as GPUI Kit's
//! own rendering tests do). `cargo test -p obs-ui-gpui --test rendering`:
//! - **Linux:** frames from GPUI's headless renderer (wgpu, Mesa lavapipe on a computer with no
//!   GPU), drawn with the bundled fonts only (no system fonts), are compared with the PNG
//!   goldens in `goldens/linux/` under ADR 0019's tolerance.
//!   `UPDATE_GOLDEN=1` writes goldens that are missing or off; without it a missing golden
//!   fails.
//! - **macOS:** no goldens (its text rasterizer differs from Linux's): each surface is drawn
//!   three times and must be identical and not blank.
//! - **Windows:** skipped; GPUI has no headless renderer there.
//!
//! With no usable headless renderer (Linux without Mesa's Vulkan drivers), the test prints why
//! and passes, unless `OBS_GPUI_REQUIRE_RENDERER=1` (CI) makes that a failure.
//!
//! Frames go to `ui-gpui-frames/` in the target folder (`CARGO_TARGET_DIR`, else the
//! workspace's `target/`) for review. The rendering goldens are 2× (GPUI's headless windows);
//! the gallery draws 1× too, through the patched gpui-pre's headless scale (docs/dev/ui-gpui.md).
//!
//! Test runners call the binary with libtest's arguments: it lists two tests, `rendering` and
//! `gallery`, for `--list` (nextest), and honours a name filter, `--exact` and `--skip`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

/// The tests this harness runs, by the names test runners list and filter them by:
/// `rendering` (the surfaces' goldens, #379) and `gallery` (the Screenshot gallery drawn by
/// GPUI, #399).
const TEST_NAMES: [&str; 2] = ["rendering", "gallery"];

/// What the command line asks of the harness, in the libtest arguments test runners pass:
/// cargo test (`[FILTER...] [--exact] [--skip FILTER]`) and nextest (`--list --format terse`
/// to list, `rendering --exact --nocapture` to run).
#[derive(Debug, PartialEq, Eq)]
enum Request {
    /// `--list`: print the tests, as `rendering: test` (none with `--ignored`; they are not
    /// ignored).
    List { ignored_only: bool },
    /// Run these tests, in this order.
    Run(Vec<&'static str>),
    /// The filters, `--skip` or `--ignored` leave nothing to run.
    Nothing,
}

fn request(args: &[String]) -> Request {
    // libtest options that take a value, so it is not read as a filter.
    const VALUED: [&str; 7] = [
        "--format",
        "--test-threads",
        "--skip",
        "--color",
        "--logfile",
        "--shuffle-seed",
        "-Z",
    ];
    let mut filters = Vec::new();
    let mut skips = Vec::new();
    let (mut list, mut ignored_only, mut exact) = (false, false, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--list" => list = true,
            "--ignored" => ignored_only = true,
            "--exact" => exact = true,
            "--skip" => skips.extend(args.next().cloned()),
            a if VALUED.contains(&a) => {
                args.next();
            }
            a if a.starts_with('-') => {}
            a => filters.push(a.to_owned()),
        }
    }
    if list {
        return Request::List { ignored_only };
    }
    let matches = |name: &str, f: &String| {
        if exact {
            f == name
        } else {
            name.contains(f.as_str())
        }
    };
    let run: Vec<&'static str> = TEST_NAMES
        .into_iter()
        .filter(|name| filters.is_empty() || filters.iter().any(|f| matches(name, f)))
        .filter(|name| !skips.iter().any(|f| matches(name, f)))
        .collect();
    if ignored_only || run.is_empty() {
        Request::Nothing
    } else {
        Request::Run(run)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match request(&args) {
        Request::List { ignored_only } => {
            if !ignored_only {
                for name in TEST_NAMES {
                    println!("{name}: test");
                }
            }
        }
        Request::Nothing => println!("rendering, gallery: filtered out"),
        Request::Run(names) => {
            for name in names {
                match name {
                    "gallery" => run_gallery(),
                    _ => run(),
                }
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn run() {
    println!("rendering: skipped; GPUI has no headless renderer on this platform (ADR 0019, #374)");
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn run_gallery() {
    println!("gallery: skipped; GPUI has no headless renderer on this platform (ADR 0019, #374)");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod support;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run() {
    rendering::run();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run_gallery() {
    rendering::gallery::run();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod rendering {
    use std::sync::Arc;

    use gpui_kit::{
        AnyWindowHandle, Bounds, Entity, HeadlessAppContext, InputEvent as _, Modifiers,
        MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, point, px, size,
    };
    use image::RgbaImage;
    use obs_ui_gpui::Shell;
    use obs_ui_gpui::find::FindStatus;
    use obs_ui_gpui::reading::ReadingPane;
    use serde_json::json;

    use crate::support::{self, Driver as _};

    /// The Looks drawn, by the theme ids of `view.theme`.
    const LOOKS: [&str; 2] = ["light", "dark"];

    /// Goldens are compared on Linux only (ADR 0019 as amended by #374).
    const GOLDENS: bool = cfg!(target_os = "linux");

    /// The GPUI Screenshot gallery (#399): every egui gallery surface drawn by these scenes in
    /// each Look at 1× and 2×.
    pub mod gallery;

    /// A Look of the Screenshot gallery: its file-name slug, and the `view.theme` and
    /// `view.page_tone` it is drawn in (the egui gallery's `LOOKS`: Sepia is the Light theme
    /// over the Sepia Page tone).
    #[derive(Clone, Copy, Debug)]
    pub struct Look {
        pub slug: &'static str,
        pub theme: &'static str,
        pub page_tone: &'static str,
    }

    /// What the gallery asks of the scene it is drawing: its Look, and the window's size in
    /// points where the scene leaves it at the default.
    #[derive(Clone, Copy, Debug)]
    struct GalleryShot {
        look: Look,
        window: (f32, f32),
    }

    thread_local! {
        /// Set while the gallery draws a scene; `None` for the rendering test's own goldens.
        static GALLERY_SHOT: std::cell::Cell<Option<GalleryShot>> =
            const { std::cell::Cell::new(None) };
        /// The gallery's 1× capture of the scene last drawn ([`capture`]).
        static ONE_X: std::cell::RefCell<Option<RgbaImage>> =
            const { std::cell::RefCell::new(None) };
    }

    fn gallery_shot() -> Option<GalleryShot> {
        GALLERY_SHOT.with(std::cell::Cell::get)
    }

    /// A window of `window` points, or of the default size: the gallery's for the surface
    /// being drawn, else the app's first-launch size.
    fn window_size(window: Option<(f32, f32)>) -> (f32, f32) {
        window.unwrap_or_else(|| match gallery_shot() {
            Some(shot) => shot.window,
            None => (
                obs_ui_gpui::tokens::WINDOW_WIDTH,
                obs_ui_gpui::tokens::WINDOW_HEIGHT,
            ),
        })
    }

    /// The window's bounds at the origin, [`window_size`].
    fn window_bounds(window: Option<(f32, f32)>) -> Bounds<Pixels> {
        let (w, h) = window_size(window);
        Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(w), px(h)),
        }
    }

    /// The commands that put a scene in `theme` (a `view.theme` id); while the gallery draws,
    /// in the gallery's Look instead, its Page tone with it.
    fn look_commands(theme: &str) -> Vec<(&'static str, serde_json::Value)> {
        match gallery_shot() {
            Some(GalleryShot { look, .. }) => vec![
                ("view.page_tone", json!({ "value": look.page_tone })),
                ("view.theme", json!({ "value": look.theme })),
            ],
            None => vec![("view.theme", json!({ "value": theme }))],
        }
    }

    /// [`look_commands`] run on the Shell.
    fn apply_look(s: &mut Shell, theme: &str) {
        for (id, params) in look_commands(theme) {
            assert!(s.run(id, &params).is_some(), "{id} {params}");
        }
    }

    /// The fixtures' Session ([`support::session`]); for the gallery with the egui gallery's
    /// launch too (its `launch` and `missing_resource_tests::setup`): Nave's topical index and
    /// the Theographic events, and the mock SWORD repositories and Starter library release that
    /// Get Resources and the Starter library read (nothing reaches the network).
    fn scene_session(name: &str) -> (obs_engine::Session, support::Lab) {
        let (mut session, lab) = support::session(name);
        if gallery_shot().is_some() {
            let repos =
                std::sync::Arc::new(obs_engine::testing::MockRepos::new(&lab.root.join("repos")));
            let release = lab.root.join("release");
            obs_engine::testing::write_starter_bundle(&release, &support::starter_subset());
            session.set_fetch(repos);
            (session.get_bibles).set_cache_path(lab.root.join("sword-catalog.json"));
            session.get_bibles.set_sword_dir(lab.root.join("sword"));
            (session.starter).set_download_base(&obs_engine::sword_repo::file_url(&release));
            let tipnr = obs_engine::testing::tipnr();
            for r in [
                obs_engine::testing::topical_index("nave"),
                obs_engine::testing::theographic(Some(&tipnr)),
            ] {
                add_resource(&mut session, &lab, &r);
            }
        }
        (session, lab)
    }

    /// [`support::add_resource`], unless the library has a Resource of that id already (the
    /// gallery's launch adds some a scene adds too).
    fn add_resource(
        session: &mut obs_engine::Session,
        lab: &support::Lab,
        r: &obs_model::Resource,
    ) {
        if session.library.get(&r.manifest.resource_id).is_none() {
            support::add_resource(session, lab, r);
        }
    }

    /// A scene's last frame. While the gallery draws, the window's display scale is then set to
    /// 1, its panes settle again and a 1× frame is kept for [`take_one_x`].
    fn capture(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> RgbaImage {
        let image = frame(cx, handle);
        if gallery_shot().is_some() {
            cx.simulate_window_scale_factor_change(handle, 1.0);
            settle_panes(cx, handle, shell);
            for _ in 0..3 {
                let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            }
            let one = frame(cx, handle);
            ONE_X.with(|o| *o.borrow_mut() = Some(one));
        }
        image
    }

    /// The 1× frame [`capture`] kept for the gallery.
    fn take_one_x() -> Option<RgbaImage> {
        ONE_X.with(|o| o.borrow_mut().take())
    }

    /// The text system, built once for the run and shared by every context (as GPUI's
    /// `bench_text_system`): a platform built per context only to take its text system leaks
    /// its dispatcher's threads, and their file descriptors on Linux, so the run's contexts
    /// passed a soft limit of 1024 open files.
    ///
    /// On Linux it has no system fonts, only the bundled ones `obs_ui_gpui::install` adds: a
    /// glyph those lack (the empty Library's "→" in Ubuntu Light) would otherwise be drawn
    /// from whichever fallback font the computer has, and the goldens would differ between
    /// computers.
    fn text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
        thread_local! {
            static TEXT_SYSTEM: Arc<dyn gpui_kit::PlatformTextSystem> = platform_text_system();
        }
        TEXT_SYSTEM.with(Arc::clone)
    }

    #[cfg(target_os = "linux")]
    fn platform_text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
        // The system UI font falls back to the app's bundled interface font.
        Arc::new(gpui_wgpu::CosmicTextSystem::new_without_system_fonts(
            obs_ui_gpui::theme::DEFAULT_INTERFACE_FAMILY,
        ))
    }

    #[cfg(target_os = "macos")]
    fn platform_text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
        gpui_kit::platform::current_platform(true).text_system()
    }

    fn context() -> HeadlessAppContext {
        // The app's assets, so the icons draw as the app draws them (#432).
        let mut cx = HeadlessAppContext::with_platform(
            text_system(),
            Arc::new(obs_ui_gpui::icons::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(obs_ui_gpui::install);
        cx
    }

    /// The scaffold's main window over the fixtures' Session, in `look`.
    fn open(
        cx: &mut HeadlessAppContext,
        look: &str,
    ) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
        let (session, lab) = scene_session(&format!("render-{look}"));
        let (handle, shell) = cx
            .update(|cx| {
                let bounds = window_bounds(None);
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.focus = false;
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .unwrap_or_else(|e| panic!("the window did not open: {e}"));
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                apply_look(s, look);
                cx.notify();
            })
        });
        (handle, shell, lab)
    }

    /// The Resource Tabs drawn (#380, #385): golden name, and each Panel's Resource and
    /// reference, left to right.
    const READING: [(&str, &[(&str, &str)]); 5] = [
        ("reading-kjv-gen-1-light-2x", &[("kjv-strongs", "Gen 1:1")]),
        (
            "reading-hebrew-gen-1-light-2x",
            &[("tahot-test", "Gen 1:1")],
        ),
        (
            "reading-greek-john-1-light-2x",
            &[("tagnt-test", "John 1:1")],
        ),
        (
            "workspace-two-panels-light-2x",
            &[("kjv-strongs", "Gen 1:1"), ("bsb", "Gen 1:1")],
        ),
        (
            "workspace-kjv-hebrew-light-2x",
            &[("kjv-strongs", "Gen 1:1"), ("tahot-test", "Gen 1:1")],
        ),
    ];

    /// What is done to a settled reading window before a #381 surface is captured: the window,
    /// the Shell and each Tab's pane.
    type After =
        fn(&mut HeadlessAppContext, AnyWindowHandle, &Entity<Shell>, &[Entity<ReadingPane>]);

    /// A #381 surface: golden name, each Panel's Resource and reference, and what is done
    /// once their layouts settle.
    type Surface = (&'static str, &'static [(&'static str, &'static str)], After);

    /// The reading surfaces of #381 drawn.
    const SURFACES: [Surface; 3] = [
        (
            "reading-find-light-2x",
            &[("kjv-strongs", "Gen 1:1")],
            find_light,
        ),
        (
            "reading-selection-menu-light-2x",
            &[("kjv-strongs", "Gen 1:1")],
            select_and_right_click,
        ),
        (
            "reading-reference-preview-light-2x",
            &[("refs-test", "John 1:1")],
            hover_reference,
        ),
    ];

    /// Highlight, Note, Visual filter and interlinear surfaces (#382, #383).
    const ANNOTATION_SURFACES: [Surface; 11] = [
        (
            "selection-toolbar-light-2x",
            &[("kjv-strongs", "Gen 1:1")],
            selection_toolbar,
        ),
        (
            "a-highlight-over-several-lines-light-2x",
            &[("bsb", "Gen 1:1")],
            highlight_verse_2,
        ),
        (
            "a-note-marker-before-the-next-verse-number-light-2x",
            &[("bsb", "Gen 1:1")],
            note_on_verse_2,
        ),
        (
            "reading-note-margin-light-2x",
            &[("bsb", "Gen 1:1")],
            note_margin_card,
        ),
        (
            "reading-note-margin-rtl-elision-light-2x",
            &[("bsb", "Gen 1:1")],
            wrapped_rtl_note_margin_card,
        ),
        (
            "reading-note-margin-editing-light-2x",
            &[("bsb", "Gen 1:1")],
            note_margin_editing,
        ),
        (
            "workspace-margin-marks-light-2x",
            &[("kjv-strongs", "Gen 1:1"), ("bsb", "Gen 1:1")],
            margin_mark_in_bsb,
        ),
        (
            "filters-menu-light-2x",
            &[("kjv-strongs", "Gen 1:1")],
            open_filters_menu,
        ),
        (
            "reading-visual-filters-light-2x",
            &[("tagnt-grace", "Lk 1:30")],
            divine_names_filter,
        ),
        (
            "tab-resource-interlinear-light-2x",
            &[("tagnt-grace", "Lk 1:30")],
            interlinear_on,
        ),
        (
            "interlinear-lines-menu-light-2x",
            &[("tagnt-grace", "Lk 1:30")],
            open_interlinear_lines_menu,
        ),
    ];

    /// The Tab whose pane is `pane`.
    fn tab_of(
        cx: &mut HeadlessAppContext,
        shell: &Entity<Shell>,
        pane: &Entity<ReadingPane>,
    ) -> obs_engine::TabId {
        cx.update(|cx| {
            let s = shell.read(cx);
            s.session()
                .workspace
                .tabs()
                .map(|t| t.id)
                .find(|t| s.pane(*t) == Some(pane))
                .expect("the pane's Tab")
        })
    }

    /// Frames until every pane's layouts, Visual filters and Note cards have settled.
    fn settle_marked_panes(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        panes: &[Entity<ReadingPane>],
    ) {
        frames_until(cx, handle, |cx| {
            // Headless GPUI queues Note parsing on its own background executor.
            cx.run_until_parked();
            cx.update(|cx| {
                panes.iter().all(|p| {
                    let p = p.read(cx);
                    !p.view().has_pending()
                        && !p.filters().is_pending()
                        && !(p.note_margin_bounds().is_some() && p.margin_layout_pending())
                })
            })
        });
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
    }

    /// The `count`th click in a row at `at`, then the pointer away (no hover shows).
    fn click_at(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        at: Point<Pixels>,
        count: usize,
    ) {
        cx.update_window(handle, |_, window, cx| {
            window.pointer_move(at, cx);
            for n in 1..=count {
                let modifiers = Modifiers::default();
                window.dispatch_event(
                    MouseDownEvent {
                        button: MouseButton::Left,
                        position: at,
                        modifiers,
                        click_count: n,
                        first_mouse: false,
                    }
                    .to_platform_input(),
                    cx,
                );
                window.frame(cx);
                window.dispatch_event(
                    MouseUpEvent {
                        button: MouseButton::Left,
                        position: at,
                        modifiers,
                        click_count: n,
                    }
                    .to_platform_input(),
                    cx,
                );
                window.frame(cx);
            }
            window.pointer_move(point(px(1.0), px(1.0)), cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// Click the element labelled `label`, then move the pointer away.
    fn click_label(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, label: &str) {
        let at = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                window
                    .elements()
                    .into_iter()
                    .find(|e| e.label() == Some(label))
                    .unwrap_or_else(|| panic!("{label:?} is not drawn"))
                    .bounds()
                    .center()
            })
            .unwrap_or_else(|e| panic!("{e}"));
        click_at(cx, handle, at, 1);
    }

    /// The BSB's Genesis 1:2 as command params.
    fn bsb_verse_2(cx: &mut HeadlessAppContext, pane: &Entity<ReadingPane>) -> serde_json::Value {
        cx.update(|cx| {
            let doc = &pane.read(cx).view().doc;
            let verse = obs_scripture::Verse::new(obs_scripture::Book::Genesis, 1, 2);
            let (unit, byte) = doc.verse_position(verse).unwrap();
            let range = doc.verse_range_at(unit, byte).unwrap();
            json!({
                "resource": doc.manifest.resource_id,
                "start_unit": doc.units[unit].id.as_str(),
                "start": range.start,
                "end": range.end,
                "revision": doc.manifest.content_hash,
            })
        })
    }

    /// "beginning" in Genesis 1:1 double-clicked: the selection toolbar over it (the egui
    /// gallery's `selection_toolbar`).
    fn selection_toolbar(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        _: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let at = word_spot(cx, &panes[0], "beginning", 0);
        click_at(cx, handle, at, 2);
        settle_marked_panes(cx, handle, panes);
    }

    /// The BSB's Genesis 1:2, over several lines, highlighted in the palette's first style.
    fn highlight_verse_2(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let mut params = bsb_verse_2(cx, &panes[0]);
        params["style"] = json!("yellow");
        run_all(cx, shell, &[("annotation.highlight", params)]);
        settle_marked_panes(cx, handle, panes);
    }

    /// A Note on the BSB's Genesis 1:2: its marker before the 3.
    fn note_on_verse_2(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let mut params = bsb_verse_2(cx, &panes[0]);
        params["body"] = json!("The Spirit hovering.");
        run_all(cx, shell, &[("annotation.note", params)]);
        settle_marked_panes(cx, handle, panes);
    }

    /// A truncated Note preview with a live reference beside the Genesis 1:2 marker (#383).
    fn note_margin_card(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        note_margin_preview(
            cx,
            handle,
            shell,
            panes,
            "The Spirit hovering.\nSee Gen 1:3.\nA third line.\nBeyond the preview.",
            false,
        );
    }

    /// RTL text and a styled reference in a left-to-right Bible's Note margin (#383).
    fn wrapped_rtl_note_margin_card(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let body = format!(
            "בראשית **Gen 1:3** {}",
            "בראשית ברא אלהים את השמים ואת הארץ. ".repeat(32)
        );
        note_margin_preview(cx, handle, shell, panes, &body, true);
    }

    /// The Genesis 1:2 Note's margin card expanded, then its text clicked: edited in place with
    /// the Note editor (#513; the egui gallery's `note-margin-editing` preview).
    fn note_margin_editing(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let tab = tab_of(cx, shell, &panes[0]);
        let mut params = bsb_verse_2(cx, &panes[0]);
        params["body"] = json!("The Spirit hovering.\nSee Gen 1:3.");
        run_all(
            cx,
            shell,
            &[
                ("annotation.note", params),
                (
                    "view.note_display",
                    json!({ "tab": tab.0, "value": "margin" }),
                ),
            ],
        );
        settle_marked_panes(cx, handle, panes);
        click_label(cx, handle, "Note: The Spirit hovering.");
        settle_marked_panes(cx, handle, panes);
        click_label(cx, handle, "Note: The Spirit hovering.");
        settle_marked_panes(cx, handle, panes);
        let editing = cx.update(|cx| panes[0].read(cx).margin_editor().is_some());
        assert!(editing, "the margin card is edited in place");
    }

    fn note_margin_preview(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
        body: &str,
        inline: bool,
    ) {
        const REFERENCE: &str = "Gen 1:3";
        let tab = tab_of(cx, shell, &panes[0]);
        let mut params = bsb_verse_2(cx, &panes[0]);
        params["body"] = json!(body);
        run_all(
            cx,
            shell,
            &[
                ("annotation.note", params),
                (
                    "view.note_display",
                    json!({ "tab": tab.0, "value": "margin" }),
                ),
            ],
        );
        settle_marked_panes(cx, handle, panes);
        let column = cx.update(|cx| panes[0].read(cx).note_margin_bounds().expect("Note margin"));
        cx.update_window(handle, |_, window, _| {
            assert!(
                window.elements().iter().any(|el| {
                    el.visible()
                        && el.role() == Some(gpui_kit::Role::Link)
                        && el.label() == Some(REFERENCE)
                        && column.contains(&el.bounds().center())
                }),
                "the card's reference should be visible in the Note margin"
            );
            let elements = window.elements();
            let rows: Vec<_> = elements
                .iter()
                .filter(|el| {
                    el.visible()
                        && el.role() == Some(gpui_kit::Role::Label)
                        // The default Notebook label is a header, not a body row.
                        && el.value() != Some("My Notebook")
                        && column.contains(&el.bounds().center())
                })
                .filter_map(|el| el.value())
                .collect();
            if inline {
                assert_eq!(rows.len(), 3, "the preview must fit three rows: {rows:?}");
                assert!(rows.iter().any(|text| *text != "…" && text.ends_with('…')));
            } else {
                assert!(rows.contains(&"…"), "the separate preview cue is visible");
            }
        })
        .unwrap();
    }

    /// "God created" of the KJV's Genesis 1:1 highlighted: the BSB beside it shows a margin
    /// mark at its 1 (#63).
    fn margin_mark_in_bsb(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let params = cx.update(|cx| {
            let doc = &panes[0].read(cx).view().doc;
            let text = &doc.units[0].text;
            let at = text.find("God created").unwrap();
            json!({
                "resource": doc.manifest.resource_id,
                "start_unit": doc.units[0].id.as_str(),
                "start": at,
                "end": at + "God created".len(),
                "style": "green",
            })
        });
        run_all(cx, shell, &[("annotation.highlight", params)]);
        settle_marked_panes(cx, handle, panes);
    }

    /// The KJV header's Filters menu (the egui gallery's `filters-menu`).
    fn open_filters_menu(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        _: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        click_label(cx, handle, obs_ui_gpui::filters::FILTERS_IN_TAB);
        settle_marked_panes(cx, handle, panes);
    }

    /// The built-in Divine names filter on in TAGNT at Luke 1:30: θεῷ and θεοῦ (G2316) boxed.
    fn divine_names_filter(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let tab = tab_of(cx, shell, &panes[0]);
        run_all(
            cx,
            shell,
            &[(
                "tab.visual_filter",
                json!({ "tab": tab.0, "id": "divine-names", "on": true }),
            )],
        );
        settle_marked_panes(cx, handle, panes);
    }

    /// TAGNT at Luke 1:30 with its interlinear lines (the egui gallery's Resource Tab).
    fn interlinear_on(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let tab = tab_of(cx, shell, &panes[0]);
        run_all(
            cx,
            shell,
            &[("tab.interlinear", json!({ "tab": tab.0, "on": true }))],
        );
        settle_marked_panes(cx, handle, panes);
    }

    /// The interlinear lines menu beside the Interlinear toggle (the egui gallery's
    /// `interlinear-lines-menu`).
    fn open_interlinear_lines_menu(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        interlinear_on(cx, handle, shell, panes);
        click_label(cx, handle, "Choose the interlinear lines");
        settle_marked_panes(cx, handle, panes);
    }

    /// Where the `nth` (from 0) `word` of `pane`'s text is drawn: the middle of its first
    /// cluster, in window points.
    fn word_spot(
        cx: &mut HeadlessAppContext,
        pane: &Entity<ReadingPane>,
        word: &str,
        nth: usize,
    ) -> Point<Pixels> {
        let (left, right) = word_edges(cx, pane, word, nth);
        point((left.x + right.x) / 2.0, left.y)
    }

    /// Just inside the left and right edges of the `nth` (from 0) `word` of `pane`'s text, on its
    /// line's middle, in window points.
    fn word_edges(
        cx: &mut HeadlessAppContext,
        pane: &Entity<ReadingPane>,
        word: &str,
        nth: usize,
    ) -> (Point<Pixels>, Point<Pixels>) {
        cx.update(|cx| {
            let p = pane.read(cx);
            let view = p.view();
            let (unit, range) = view
                .doc
                .units
                .iter()
                .enumerate()
                .flat_map(|(u, unit)| {
                    unit.text
                        .match_indices(word)
                        .map(move |(b, w)| (u, b..b + w.len()))
                        .collect::<Vec<_>>()
                })
                .nth(nth)
                .unwrap_or_else(|| panic!("no {word:?} #{nth}"));
            let [ox, oy] = view.text_origin;
            let height = f32::from(p.bounds().size.height);
            for (index, top, laid) in view.laid_in_view(height) {
                if view.doc.blocks[index].unit != unit {
                    continue;
                }
                for line in &laid.lines {
                    let mut span: Option<(f32, f32)> = None;
                    for item in &line.items {
                        for (bytes, x0, x1) in item.clusters() {
                            if let Some(obs_layout::UnitPos::Text(b)) = laid.to_unit(bytes.start)
                                && range.contains(&b)
                            {
                                let (l, r) = span.unwrap_or((x0, x1));
                                span = Some((l.min(x0), r.max(x1)));
                            }
                        }
                    }
                    if let Some((l, r)) = span {
                        let y = px(oy + top + (line.top + line.bottom) / 2.0);
                        return (point(px(ox + l + 1.0), y), point(px(ox + r - 1.0), y));
                    }
                }
            }
            panic!("{word:?} is not laid out in view");
        })
    }

    /// Frames, with time for the workers between them, until `done`.
    fn frames_until(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        mut done: impl FnMut(&mut HeadlessAppContext) -> bool,
    ) {
        for _ in 0..400 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            if done(cx) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the surface never settled");
    }

    /// The Find bar over Genesis 1 with "light" found, the first match current, as Ctrl+F
    /// opens it: the keyboard in its field, its text selected.
    fn find_light(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        _: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let pane = panes[0].clone();
        cx.update(|cx| {
            pane.update(cx, |p, cx| {
                p.open_find(Some("light".into()));
                cx.notify();
            })
        });
        frames_until(cx, handle, |cx| {
            cx.update(|cx| {
                matches!(
                    pane.read(cx).find().map(|b| b.status()),
                    Some(FindStatus::Found {
                        current: Some(_),
                        ..
                    })
                )
            })
        });
        // One more frame, so the bar draws the count the pane settled on.
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
    }

    /// "God created the heaven" in Genesis 1:1 dragged over, then the right-click menu opened
    /// on it.
    fn select_and_right_click(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        _: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let from = word_edges(cx, &panes[0], "God", 0).0;
        let to = word_edges(cx, &panes[0], "heaven", 0).1;
        cx.update_window(handle, |_, window, cx| {
            window.pointer_move(from, cx);
            window.pointer_down(from, cx);
            for k in 1..=8 {
                let t = k as f32 / 8.0;
                window.dispatch_event(
                    MouseMoveEvent {
                        position: point(from.x + (to.x - from.x) * t, from.y),
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::default(),
                    }
                    .to_platform_input(),
                    cx,
                );
                window.frame(cx);
            }
            window.pointer_up(to, cx);
            let at = point(from.x + (to.x - from.x) / 2.0, from.y);
            let modifiers = Modifiers::default();
            window.dispatch_event(
                MouseDownEvent {
                    button: MouseButton::Right,
                    position: at,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
            window.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Right,
                    position: at,
                    modifiers,
                    click_count: 1,
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
    }

    /// The pointer resting on the Commentary's "Genesis 1:1": the preview of the ★ Bible's
    /// text, once the workers have laid it out.
    fn hover_reference(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        _: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        let at = word_spot(cx, &panes[0], "Genesis", 0);
        cx.update_window(handle, |_, window, cx| window.pointer_move(at, cx))
            .unwrap_or_else(|e| panic!("{e}"));
        frames_until(cx, handle, |_| {
            obs_ui_gpui::reading::observed::snippets()
                .iter()
                .any(|t| t.starts_with("In the beginning God created"))
        });
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
    }

    /// A fresh context and window in the Light look showing each of `panels`' Resources at its
    /// reference in a Resource Tab, each Tab in its own Panel at the right of the one before;
    /// their layouts settled; one capture.
    fn shoot_reading(panels: &[(&str, &str)]) -> RgbaImage {
        shoot_surface(panels, None)
    }

    /// [`shoot_reading`], with `after` done once the layouts settle, before the capture.
    fn shoot_surface(panels: &[(&str, &str)], after: Option<After>) -> RgbaImage {
        let mut cx = context();
        let (mut session, lab) = scene_session(&format!("render-reading-{}", panels.len()));
        let mut extra = vec![support::hebrew_genesis_1(), support::greek_john_1()];
        if after.is_some() {
            extra.push(support::commentary_citing_genesis_1_1());
        }
        for r in extra {
            add_resource(&mut session, &lab, &r);
        }
        let (handle, shell) = cx
            .update(|cx| {
                let bounds = window_bounds(None);
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.focus = false;
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .unwrap_or_else(|e| panic!("the window did not open: {e}"));
        let tabs = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                shell.update(cx, |s, cx| {
                    apply_look(s, "light");
                    assert!(
                        s.run("view.reduce_motion", &json!({ "on": true }))
                            .is_some()
                    );
                    let mut tabs = Vec::new();
                    for (i, (resource, reference)) in panels.iter().enumerate() {
                        // Each after the first in a new Panel at the right.
                        let tab = s
                            .run("resource.open", &json!({ "id": resource, "split": i > 0 }))
                            .and_then(|v| v["tab"].as_u64())
                            .unwrap_or_else(|| panic!("{resource} did not open"));
                        s.run("tab.go", &json!({ "tab": tab, "text": reference }))
                            .unwrap_or_else(|| panic!("{resource} at {reference}"));
                        tabs.push(obs_engine::TabId(tab));
                    }
                    cx.notify();
                    tabs
                })
            })
            .unwrap_or_else(|e| panic!("{e}"));
        // One frame opens the panes and puts them at their references.
        let _ = frame(&mut cx, handle);
        let panes: Vec<_> = cx.update(|cx| {
            tabs.iter()
                .map(|t| shell.read(cx).pane(*t).expect("a reading pane").clone())
                .collect()
        });
        // Every block in view laid out (the workers deliver between frames), then one frame.
        for _ in 0..200 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            let busy = cx.update(|cx| panes.iter().any(|p| p.read(cx).view().has_pending()));
            if !busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        past_flash(&mut cx, handle);
        if let Some(after) = after {
            after(&mut cx, handle, &shell, &panes);
        }
        let image = capture(&mut cx, handle, &shell);
        drop(panes);
        close(cx, shell, lab);
        image
    }

    /// A header menu opened over the linked Panels before the capture (#386).
    #[derive(Clone, Copy)]
    enum HeaderMenu {
        /// HNUM's link chip: Not linked, Link set A … D.
        LinkChip,
        /// TB's Parallel resources dropdown: the Bibles in the library.
        Parallel,
    }

    /// The linked-Bibles golden (#386): TB and the Hebrew-numbered HNUM (the egui tests'
    /// `numbered_bible`s) in Link set A, side by side; TB at Gen 31:53, then scrolled by the
    /// wheel; HNUM followed it through its Verse map. Their layouts settled; `menu` opened by a
    /// click, if any; one capture.
    fn shoot_linked_with(menu: Option<HeaderMenu>) -> RgbaImage {
        let mut cx = context();
        let (mut session, lab) = scene_session("render-linked");
        for r in [
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
        ] {
            add_resource(&mut session, &lab, &r);
        }
        let (handle, shell) = cx
            .update(|cx| {
                let bounds = window_bounds(None);
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.focus = false;
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .unwrap_or_else(|e| panic!("the window did not open: {e}"));
        let tabs = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                shell.update(cx, |s, cx| {
                    apply_look(s, "light");
                    assert!(
                        s.run("view.reduce_motion", &json!({ "on": true }))
                            .is_some()
                    );
                    let open = |s: &mut Shell, id: &str, split: bool| {
                        s.run("resource.open", &json!({ "id": id, "split": split }))
                            .and_then(|v| v["tab"].as_u64())
                            .map(obs_engine::TabId)
                            .unwrap_or_else(|| panic!("{id} did not open"))
                    };
                    let tb = open(s, "test-bible", false);
                    s.run("tab.link", &json!({ "tab": tb.0, "set": "A" }));
                    s.session_mut().workspace.user_focused(tb);
                    let hn = open(s, "heb-num", true);
                    s.run("tab.go", &json!({ "tab": tb.0, "text": "Gen 31:53" }));
                    cx.notify();
                    [tb, hn]
                })
            })
            .unwrap_or_else(|e| panic!("{e}"));
        let settle = |cx: &mut HeadlessAppContext| {
            for _ in 0..400 {
                let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
                let busy = cx.update(|cx| {
                    tabs.iter().any(|t| {
                        shell.read(cx).pane(*t).is_none_or(|p| {
                            let v = p.read(cx).view();
                            v.has_pending() || v.is_following()
                        })
                    })
                });
                if !busy {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("the linked panes never settled");
        };
        settle(&mut cx);
        // The wheel over TB: 6 notches' worth of trackpad points.
        let at = cx.update(|cx| {
            let pane = shell.read(cx).pane(tabs[0]).expect("TB's pane").clone();
            pane.read(cx).bounds().center()
        });
        for _ in 0..6 {
            let _ = cx.update_window(handle, |_, window, cx| {
                window.pointer_move(at, cx);
                window.dispatch_event(
                    gpui_kit::InputEvent::to_platform_input(gpui_kit::ScrollEvent {
                        position: at,
                        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(-40.0))),
                        modifiers: gpui_kit::Modifiers::default(),
                        touch_phase: gpui_kit::TouchPhase::Moved,
                        source: Default::default(),
                    }),
                    cx,
                );
                window.frame(cx);
            });
        }
        settle(&mut cx);
        past_flash(&mut cx, handle);
        // The pointer away from the panes, so no tooltip or hover shows.
        let _ = cx.update_window(handle, |_, window, cx| {
            window.pointer_move(point(px(1.0), px(1.0)), cx);
        });
        if let Some(menu) = menu {
            let label = match menu {
                HeaderMenu::LinkChip => {
                    let title = cx.update(|cx| {
                        let ws = &shell.read(cx).session().workspace;
                        ws.tab(tabs[1]).expect("HNUM's tab").title.clone()
                    });
                    format!("Link set A for {title}")
                }
                HeaderMenu::Parallel => {
                    obs_ui_gpui::workspace::parallel_labels("Bibles")[1].clone()
                }
            };
            cx.update_window(handle, |_, window, cx| {
                window.frame(cx);
                // TB's is the leftmost when both Panels have one.
                let at = window
                    .elements()
                    .into_iter()
                    .find(|e| e.label() == Some(label.as_str()))
                    .unwrap_or_else(|| panic!("{label:?} is not drawn"))
                    .bounds()
                    .center();
                window.pointer_move(at, cx);
                window.pointer_down(at, cx);
                window.pointer_up(at, cx);
                // The pointer off the menu, so no row shows hovered.
                window.pointer_move(point(px(1.0), px(1.0)), cx);
            })
            .unwrap_or_else(|e| panic!("{e}"));
        }
        let image = capture(&mut cx, handle, &shell);
        close(cx, shell, lab);
        image
    }

    /// Which window of the floating-window scene (#388) is captured.
    #[derive(Clone, Copy)]
    enum FloatingShot {
        /// The floated HNUM's own window.
        Window,
        /// The main window, TB left alone in it.
        Main,
    }

    /// The floating-window scene (#388), as the egui previews' `floating-window-kittest`: TB
    /// and the Hebrew-numbered HNUM in Link set A, HNUM floated into a window of its own
    /// (700 × 500 points), TB sent to Gen 31:55 and HNUM following it to its own 32:1. Their
    /// layouts settled; one capture of `shot`.
    fn shoot_floating(shot: FloatingShot) -> RgbaImage {
        let mut cx = context();
        let (mut session, lab) = scene_session("render-floating");
        for r in [
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
        ] {
            add_resource(&mut session, &lab, &r);
        }
        let (handle, shell) = cx
            .update(|cx| {
                let bounds = window_bounds(None);
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.focus = false;
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .unwrap_or_else(|e| panic!("the window did not open: {e}"));
        let tabs = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                shell.update(cx, |s, cx| {
                    apply_look(s, "light");
                    assert!(
                        s.run("view.reduce_motion", &json!({ "on": true }))
                            .is_some()
                    );
                    s.set_desktop_units(obs_ui_gpui::floating::DesktopUnits::Points);
                    s.set_window_origins(obs_ui_gpui::floating::WindowOrigins::Global);
                    let open = |s: &mut Shell, id: &str, split: bool| {
                        s.run("resource.open", &json!({ "id": id, "split": split }))
                            .and_then(|v| v["tab"].as_u64())
                            .map(obs_engine::TabId)
                            .unwrap_or_else(|| panic!("{id} did not open"))
                    };
                    let tb = open(s, "test-bible", false);
                    s.run("tab.link", &json!({ "tab": tb.0, "set": "A" }));
                    s.session_mut().workspace.user_focused(tb);
                    let hn = open(s, "heb-num", true);
                    cx.notify();
                    [tb, hn]
                })
            })
            .unwrap_or_else(|e| panic!("{e}"));
        let [tb, hn] = tabs;
        let floating = |cx: &mut HeadlessAppContext| {
            cx.update(|cx| {
                let s = shell.read(cx);
                s.floating_windows()
                    .into_iter()
                    .filter_map(|w| s.floating_window(w))
                    .collect::<Vec<_>>()
            })
        };
        let frame_all = |cx: &mut HeadlessAppContext| {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            cx.run_until_parked();
            for h in floating(cx) {
                let _ = cx.update_window(h, |_, window, cx| window.frame(cx));
                cx.run_until_parked();
            }
        };
        let settle = |cx: &mut HeadlessAppContext| {
            for _ in 0..400 {
                frame_all(cx);
                let busy = cx.update(|cx| {
                    tabs.iter().any(|t| {
                        shell.read(cx).pane(*t).is_none_or(|p| {
                            let v = p.read(cx).view();
                            v.has_pending() || v.is_following()
                        })
                    })
                });
                if !busy {
                    frame_all(cx);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("the floating-window scene never settled");
        };
        settle(&mut cx);
        // HNUM floated, then TB sent to Gen 31:55: HNUM follows in its window.
        let at = obs_engine::WindowPlacement {
            x: 80.0,
            y: 80.0,
            width: 700.0,
            height: 500.0,
            screen: None,
        };
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.session_mut().workspace.float(hn, Some(at));
                cx.notify();
            })
        });
        settle(&mut cx);
        assert_eq!(floating(&mut cx).len(), 1, "HNUM's window is open");
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.run("tab.go", &json!({ "tab": tb.0, "text": "Gen 31:55" }));
                cx.notify();
            })
        });
        settle(&mut cx);
        past_flash(&mut cx, handle);
        frame_all(&mut cx);
        let target = match shot {
            FloatingShot::Window => floating(&mut cx)[0],
            FloatingShot::Main => handle,
        };
        let image = capture(&mut cx, target, &shell);
        close(cx, shell, lab);
        image
    }

    /// What is done to the Light window before a chrome surface (#387) is captured.
    type Setup = fn(&mut HeadlessAppContext, AnyWindowHandle, &Entity<Shell>);

    /// The chrome surfaces drawn (#387): golden name and what is done first.
    const CHROME: [(&str, Setup); 9] = [
        ("menu-view-open-light-2x", open_view_menu),
        // View → Notebooks in text (#395), beside the egui gallery's.
        ("view-menu-notebooks-in-text-light-2x", notebooks_in_text),
        ("toolbar-bottom-light-2x", toolbar_bottom),
        ("toolbar-left-light-2x", toolbar_left),
        ("toolbar-right-light-2x", toolbar_right),
        ("toolbar-left-expanded-light-2x", toolbar_left_expanded),
        ("home-light-2x", home),
        // The First-run tour (#218), beside the egui gallery's first-run-tour.
        ("first-run-tour-light-2x", first_launch),
        ("tour-link-sets-light-2x", tour_link_sets),
    ];

    /// Run `commands` on the Shell. A `view.theme` is the gallery's Look while it draws
    /// ([`apply_look`]).
    fn run_all(
        cx: &mut HeadlessAppContext,
        shell: &Entity<Shell>,
        commands: &[(&str, serde_json::Value)],
    ) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                for (id, params) in commands {
                    match (*id, params["value"].as_str()) {
                        ("view.theme", Some(theme)) => apply_look(s, theme),
                        _ => assert!(s.run(id, params).is_some(), "{id}"),
                    }
                }
                cx.notify();
            })
        });
    }

    /// The View menu, opened with a click on its trigger.
    fn open_view_menu(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, _: &Entity<Shell>) {
        let at = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                window
                    .elements()
                    .into_iter()
                    .find(|e| {
                        e.label() == Some("View") && format!("{:?}", e.path()).contains("menu-View")
                    })
                    .expect("the View menu's trigger")
                    .bounds()
                    .center()
            })
            .unwrap_or_else(|e| panic!("{e}"));
        cx.update_window(handle, |_, window, cx| {
            window.pointer_down(at, cx);
            window.pointer_up(at, cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// The View menu with its Notebooks in text submenu open, a second Notebook made.
    fn notebooks_in_text(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        run_all(
            cx,
            shell,
            &[("notebook.create", json!({ "name": "Study" }))],
        );
        open_view_menu(cx, handle, shell);
        let at = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                window
                    .elements()
                    .into_iter()
                    .find(|e| e.label() == Some("Notebooks in text"))
                    .expect("Notebooks in text")
                    .bounds()
                    .center()
            })
            .unwrap_or_else(|e| panic!("{e}"));
        cx.update_window(handle, |_, window, cx| {
            window.pointer_move(at, cx);
            window.pointer_down(at, cx);
            window.pointer_up(at, cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    fn toolbar_bottom(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(
            cx,
            shell,
            &[("view.toolbar_position", json!({ "value": "bottom" }))],
        );
    }

    fn toolbar_left(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(
            cx,
            shell,
            &[("view.toolbar_position", json!({ "value": "left" }))],
        );
    }

    fn toolbar_right(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(
            cx,
            shell,
            &[("view.toolbar_position", json!({ "value": "right" }))],
        );
    }

    fn toolbar_left_expanded(
        cx: &mut HeadlessAppContext,
        _: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        run_all(
            cx,
            shell,
            &[
                ("view.toolbar_position", json!({ "value": "left" })),
                ("view.toolbar_expanded", json!({ "on": true })),
            ],
        );
    }

    fn home(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("home.open", json!({}))]);
    }

    /// The first launch with this User database: the default layout, Home over it, and the
    /// tour's first Coach mark (the toolbar).
    fn first_launch(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.restore_at_launch();
                cx.notify();
            })
        });
    }

    /// The tour's Link sets Coach mark, on the ★ Bible's link chip.
    fn tour_link_sets(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        first_launch(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[("tour.next", json!({})), ("tour.next", json!({}))],
        );
    }

    /// What is done to the Light window before a Word Info or Word Study surface (#390) is
    /// captured; whether the jobs then run (false: they are held, for a loading state).
    type StudySetup = fn(&mut HeadlessAppContext, AnyWindowHandle, &Entity<Shell>) -> bool;

    /// A Word Info or Word Study surface: golden name, the window's size (the default when
    /// `None`) and what is done first.
    type StudySurface = (&'static str, Option<(f32, f32)>, StudySetup);

    /// The Word Info and Word Study surfaces drawn (#390), beside the egui gallery's
    /// `tab-word-info`, `front-page-word-info`, `tab-word-study` and the Word Study's pane
    /// states: golden name, the window's size (the default when `None`) and what is done first.
    const STUDY: [StudySurface; 9] = [
        ("tab-word-info-light-2x", None, word_info_tab),
        // The front page's Notes and Highlights (#395): beside the egui front page's frame.
        (
            "front-page-notes-and-highlights-light-2x",
            Some((1000.0, 625.0)),
            notes_and_highlights,
        ),
        (
            "front-page-word-info-light-2x",
            Some((1000.0, 625.0)),
            word_info_on_created,
        ),
        ("tab-word-study-light-2x", None, word_study_g26),
        ("word-study-empty-light-2x", None, word_study_unkeyed),
        ("word-study-loading-light-2x", None, word_study_held),
        ("word-study-error-light-2x", None, word_study_failed),
        ("word-study-chooser-loading-light-2x", None, chooser_held),
        ("word-study-chooser-error-light-2x", None, chooser_failed),
    ];

    /// Genesis 1:1-3 in the KJV with Strong's numbers on its words (the egui front page's KJV).
    fn kjv_tagged() -> obs_model::Resource {
        use obs_engine::testing::bibles::{bible, v};
        use obs_scripture::Book;
        let verses = [
            (
                v(Book::Genesis, 1, 1),
                "In the beginning God created the heaven and the earth.",
            ),
            (
                v(Book::Genesis, 1, 2),
                "And the earth was without form, and void; and darkness was upon the face of \
                 the deep. And the Spirit of God moved upon the face of the waters.",
            ),
            (
                v(Book::Genesis, 1, 3),
                "And God said, Let there be light: and there was light.",
            ),
        ];
        let tagged = [
            ("beginning", "H7225"),
            ("God", "H430"),
            ("created", "H1254"),
            ("heaven", "H8064"),
        ];
        bible("kjv-tagged", "KJV", &verses, None, &tagged)
    }

    /// The egui pane states' error detail.
    const DETAIL: &str = "disk read error at block 7";

    /// Guide sections that fail (the egui `pane_states_tests`' `FailingSections`).
    #[derive(Debug)]
    struct FailingSections;

    impl obs_engine::SectionSource for FailingSections {
        fn compute(
            &self,
            _: &obs_engine::Library,
            _: &obs_model::Key,
            _: obs_engine::GuideSection,
            _: &obs_engine::JobContext,
        ) -> Result<obs_engine::SectionData, String> {
            Err(DETAIL.into())
        }
    }

    /// The default layout (the ★ Bible, then the Library and Word Info), as a first launch
    /// without Home.
    fn default_layout(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
    }

    /// The egui front page's `notes_and_highlights`: the KJV alone, Genesis 1:1 highlighted in
    /// the palette's first style and a Note on Genesis 1:3, the Notes Tool beside the Bible.
    fn notes_and_highlights(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let library = (s.session().workspace.tabs())
                    .find(|t| t.kind == obs_engine::TabKind::Library)
                    .map(|t| t.id);
                if let Some(l) = library {
                    s.run("panel.close", &json!({ "tab": l.0 }));
                }
                cx.notify();
            })
        });
        let _ = frame(cx, handle);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let (doc, _) =
                    obs_ui_gpui::reading::open_doc(s.session(), "kjv-tagged").expect("the KJV");
                let verse = |n: u16| {
                    let (unit, byte) = doc
                        .verse_position(obs_scripture::Verse::new(
                            obs_scripture::Book::Genesis,
                            1,
                            n,
                        ))
                        .expect("a Verse of Genesis 1");
                    let range = doc.verse_range_at(unit, byte).expect("its range");
                    json!({
                        "resource": "kjv-tagged",
                        "start_unit": doc.units[unit].id.as_str(),
                        "start": range.start,
                        "end": range.end,
                        "revision": doc.manifest.content_hash,
                    })
                };
                let mut first = verse(1);
                let style = s.highlight_styles().active_styles()[0].id.clone();
                first["style"] = json!(style);
                s.run("annotation.highlight", &first).expect("a Highlight");
                let mut third = verse(3);
                third["body"] = json!("Light before the sun (v. 16): God himself is its source.");
                s.run("annotation.note", &third).expect("a Note");
                s.run("tool.notes", &json!({ "split": true }));
                cx.notify();
            })
        });
        for _ in 0..200 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            let busy = cx.update(|cx| {
                let s = shell.read(cx);
                s.notes_view().is_some_and(|v| v.read(cx).has_pending())
                    || (s.session().workspace.tabs())
                        .filter_map(|t| s.pane(t.id))
                        .any(|p| p.read(cx).view().has_pending())
            });
            if !busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }

    /// Focus the Tab of `kind`.
    fn focus_kind(cx: &mut HeadlessAppContext, shell: &Entity<Shell>, kind: obs_engine::TabKind) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let tab = s
                    .session()
                    .workspace
                    .tabs()
                    .find(|t| t.kind == kind)
                    .map(|t| t.id);
                if let Some(tab) = tab {
                    s.session_mut().workspace.focus(tab);
                }
                cx.notify();
            })
        });
    }

    /// Word Info in the default layout, with nothing shown yet.
    fn word_info_tab(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        focus_kind(
            cx,
            shell,
            obs_engine::TabKind::Tool(obs_engine::Tool::WordInfo),
        );
        true
    }

    /// Word Info on "created" in Genesis 1:1 beside the Bible, the pointer resting on it (the
    /// egui front page's `word_info`).
    fn word_info_on_created(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let library = s
                    .session()
                    .workspace
                    .tabs()
                    .find(|t| t.kind == obs_engine::TabKind::Library)
                    .map(|t| t.id);
                if let Some(l) = library {
                    s.run("tab.close", &json!({ "tab": l.0 }));
                }
                cx.notify();
            })
        });
        focus_kind(
            cx,
            shell,
            obs_engine::TabKind::Tool(obs_engine::Tool::WordInfo),
        );
        let pane = cx.update(|cx| {
            let s = shell.read(cx);
            let kjv = s
                .session()
                .workspace
                .tabs()
                .find(|t| t.kind == obs_engine::TabKind::Resource("kjv-tagged".into()))
                .map(|t| t.id)
                .expect("the KJV");
            s.pane(kjv).expect("the KJV's pane").clone()
        });
        for _ in 0..200 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            if !cx.update(|cx| pane.read(cx).view().has_pending()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let at = word_spot(cx, &pane, "created", 0);
        let _ = cx.update_window(handle, |_, window, cx| window.pointer_move(at, cx));
        // Past Word Info's dwell (the headless executor's clock).
        for _ in 0..3 {
            cx.advance_clock(obs_ui_gpui::word_info::HOVER_DWELL);
            cx.run_until_parked();
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        true
    }

    /// A Word Study of G26 beside the default layout's Bible.
    fn word_study_g26(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[(
                "guide.word_study",
                json!({ "strongs": "G26", "split": true }),
            )],
        );
        true
    }

    /// A Word Study with no Strong's number yet, opened from the Library (no Link set).
    fn word_study_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let ws = &mut s.session_mut().workspace;
                let library = (ws.tabs())
                    .find(|t| t.kind == obs_engine::TabKind::Library)
                    .map(|t| t.id);
                if let Some(l) = library {
                    ws.user_focused(l);
                }
                let request = obs_engine::OpenRequest {
                    panel: None,
                    split: true,
                };
                let kind = obs_engine::TabKind::Guide(obs_engine::Guide::WordStudy);
                let tab = ws.open(kind, "Word Study".into(), request);
                ws.user_focused(tab);
                cx.notify();
            })
        });
        true
    }

    /// A Word Study of G26 whose header and sections are still computing.
    fn word_study_held(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        word_study_g26(cx, handle, shell);
        false
    }

    /// A Word Study of G26 whose sections failed.
    fn word_study_failed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        cx.update(|cx| {
            shell.update(cx, |s, _| {
                s.session_mut()
                    .guides
                    .set_source(std::sync::Arc::new(FailingSections));
            })
        });
        word_study_g26(cx, handle, shell)
    }

    /// The English-word chooser for "love", still looking it up.
    fn chooser_held(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[(
                "word_study.choose",
                json!({ "words": "love", "split": true }),
            )],
        );
        false
    }

    /// The English-word chooser for "love", whose lookup failed.
    fn chooser_failed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        chooser_held(cx, handle, shell);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.session_mut().fail_pending_word_studies(DETAIL);
                cx.notify();
            })
        });
        false
    }

    /// A fresh context and Light window (`window`'s size, else the default), motion reduced,
    /// `setup` done; the jobs run (unless it holds them) and the Resource text laid out; one
    /// capture.
    fn shoot_study(window: Option<(f32, f32)>, setup: StudySetup) -> RgbaImage {
        let mut cx = context();
        let (mut session, lab) = scene_session("render-study");
        // The ★ Bible is the KJV with Strong's numbers in Genesis 1 (the egui gallery's KJV; the
        // Starter subset's KJV has none).
        add_resource(&mut session, &lab, &kjv_tagged());
        let mut order = vec!["kjv-tagged".to_string()];
        order.extend(session.library.preferred_order());
        session.library.set_preferred_order(order);
        let (w, h) = window_size(window);
        let (handle, shell) = cx
            .update(|cx| {
                let bounds = Bounds {
                    origin: point(px(0.), px(0.)),
                    size: size(px(w), px(h)),
                };
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.focus = false;
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .unwrap_or_else(|e| panic!("the window did not open: {e}"));
        run_all(
            &mut cx,
            &shell,
            &[
                ("view.theme", json!({ "value": "light" })),
                ("view.reduce_motion", json!({ "on": true })),
            ],
        );
        let _ = frame(&mut cx, handle);
        let run_jobs = setup(&mut cx, handle, &shell);
        for _ in 0..300 {
            if run_jobs {
                cx.update(|cx| shell.read(cx).session().jobs().pump(16));
            }
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let image = capture(&mut cx, handle, &shell);
        close(cx, shell, lab);
        image
    }

    /// The Passage, Exegetical and Topic Guides' surfaces drawn (#391), beside the egui
    /// gallery's frames of the same names (`docs/previews/gallery/<name>`): golden name, the
    /// window's size (the default when `None`) and what is done first.
    const GUIDES: [StudySurface; 15] = [
        ("tab-passage-guide-light-2x", None, passage_guide_jn_3_16),
        ("passage-guide-empty-light-2x", None, passage_guide_unkeyed),
        ("passage-guide-loading-light-2x", None, passage_guide_held),
        ("passage-guide-error-light-2x", None, passage_guide_failed),
        (
            "tab-exegetical-guide-light-2x",
            None,
            exegetical_guide_jn_3_16,
        ),
        (
            "exegetical-guide-empty-light-2x",
            None,
            exegetical_guide_unkeyed,
        ),
        (
            "exegetical-guide-loading-light-2x",
            None,
            exegetical_guide_held,
        ),
        (
            "exegetical-guide-error-light-2x",
            None,
            exegetical_guide_failed,
        ),
        ("tab-topic-guide-light-2x", None, topic_guide_forgiveness),
        ("topic-guide-empty-light-2x", None, topic_guide_unkeyed),
        ("topic-guide-loading-light-2x", None, topic_guide_held),
        ("topic-guide-error-light-2x", None, topic_guide_failed),
        (
            "guide-collection-chooser-light-2x",
            None,
            guide_collection_chooser,
        ),
        (
            "front-page-exegetical-guide-light-2x",
            Some((1000.0, 625.0)),
            exegetical_guide_gen_1_1_alone,
        ),
        (
            "passage-guide-in-a-side-panel-light-2x",
            None,
            passage_guide_in_a_side_panel,
        ),
    ];

    /// A Guide opened beside the default layout's Bible with `command`'s `params`.
    fn guide_beside(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        command: &str,
        params: serde_json::Value,
    ) {
        default_layout(cx, handle, shell);
        let mut params = params;
        params["split"] = json!(true);
        run_all(cx, shell, &[(command, params)]);
    }

    /// A Guide of `guide` with nothing to show yet, opened from the Library (no Link set), as
    /// the egui pane states' `open_unkeyed`.
    fn guide_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        guide: obs_engine::Guide,
    ) {
        default_layout(cx, handle, shell);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let ws = &mut s.session_mut().workspace;
                let library = (ws.tabs())
                    .find(|t| t.kind == obs_engine::TabKind::Library)
                    .map(|t| t.id);
                if let Some(l) = library {
                    ws.user_focused(l);
                }
                let request = obs_engine::OpenRequest {
                    panel: None,
                    split: true,
                };
                let kind = obs_engine::TabKind::Guide(guide);
                let tab = ws.open(kind, guide.title().into(), request);
                ws.user_focused(tab);
                cx.notify();
            })
        });
    }

    /// Guide sections that fail from here on (the egui pane states' `failed_sections`).
    fn sections_fail(cx: &mut HeadlessAppContext, shell: &Entity<Shell>) {
        cx.update(|cx| {
            shell.update(cx, |s, _| {
                s.session_mut()
                    .guides
                    .set_source(std::sync::Arc::new(FailingSections));
            })
        });
    }

    fn passage_guide_jn_3_16(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        let params = json!({ "passage": "Jn 3:16" });
        guide_beside(cx, handle, shell, "guide.passage_guide", params);
        true
    }

    fn passage_guide_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        guide_unkeyed(cx, handle, shell, obs_engine::Guide::PassageGuide);
        true
    }

    fn passage_guide_held(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        passage_guide_jn_3_16(cx, handle, shell);
        false
    }

    fn passage_guide_failed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        sections_fail(cx, shell);
        passage_guide_jn_3_16(cx, handle, shell)
    }

    fn exegetical_guide_jn_3_16(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        let params = json!({ "passage": "Jn 3:16" });
        guide_beside(cx, handle, shell, "guide.exegetical_guide", params);
        true
    }

    fn exegetical_guide_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        guide_unkeyed(cx, handle, shell, obs_engine::Guide::ExegeticalGuide);
        true
    }

    fn exegetical_guide_held(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        exegetical_guide_jn_3_16(cx, handle, shell);
        false
    }

    fn exegetical_guide_failed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        sections_fail(cx, shell);
        exegetical_guide_jn_3_16(cx, handle, shell)
    }

    fn topic_guide_forgiveness(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        let params = json!({ "topic": "Forgiveness" });
        guide_beside(cx, handle, shell, "guide.topic_guide", params);
        true
    }

    fn topic_guide_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        guide_unkeyed(cx, handle, shell, obs_engine::Guide::TopicGuide);
        true
    }

    fn topic_guide_held(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        topic_guide_forgiveness(cx, handle, shell);
        false
    }

    fn topic_guide_failed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        sections_fail(cx, shell);
        topic_guide_forgiveness(cx, handle, shell)
    }

    /// The Passage Guide's Collection chooser (#153) open over Commentaries, the user having a
    /// Collection (the egui gallery's `night_reading`).
    fn guide_collection_chooser(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        run_all(
            cx,
            shell,
            &[("collection.save", json!({ "name": "Night reading" }))],
        );
        passage_guide_jn_3_16(cx, handle, shell);
        for _ in 0..100 {
            cx.update(|cx| shell.read(cx).session().jobs().pump(16));
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        click_label(cx, handle, obs_ui_gpui::guide::EVERY_RESOURCE);
        // The list's items do not move: the jobs are done.
        false
    }

    /// The Exegetical Guide at Genesis 1:1 alone in the feature window (the egui front page's
    /// `alone`).
    fn exegetical_guide_gen_1_1_alone(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        let params = json!({ "passage": "Gen 1:1" });
        guide_beside(cx, handle, shell, "guide.exegetical_guide", params);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let ws = &s.session().workspace;
                let keep = ws.focused();
                let others: Vec<u64> = (ws.tabs())
                    .filter(|t| Some(t.id) != keep)
                    .map(|t| t.id.0)
                    .collect();
                for t in others {
                    s.run("tab.close", &json!({ "tab": t }));
                }
                if let Some(k) = keep {
                    s.session_mut().workspace.focus(k);
                }
                cx.notify();
            })
        });
        true
    }

    /// A Passage Guide at John 3:16 opened where it opens by default (the side Panel), its
    /// Commentary row a long title (the egui narrow Panels' `passage_guide`).
    fn passage_guide_in_a_side_panel(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[("guide.passage_guide", json!({ "passage": "John 3:16" }))],
        );
        true
    }

    /// The STEPBible Hebrew text (TAHOT) of the formats' test excerpt, Genesis 1:1-5 tagged
    /// with Strong's numbers and Morphology (the egui front page's `tahot`).
    fn tahot() -> obs_model::Resource {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../formats/tests/assets/stepbible/tahot-gen-deu.txt");
        let text = std::fs::read_to_string(path).unwrap();
        let mut import = obs_formats::StepbibleImport::new(obs_formats::StepbibleOptions {
            text: obs_formats::StepbibleText::Tahot,
            resource_id: "tahot".into(),
            title: "Hebrew Old Testament (STEPBible TAHOT)".into(),
            abbreviation: "TAHOT".into(),
            source_file: "tahot-gen-deu.txt".into(),
            tool_version: "test".into(),
            ..Default::default()
        });
        import.add_file("tahot-gen-deu.txt", text);
        let mut tahot = import.finish().unwrap().0;
        tahot.manifest.license = "CC-BY-4.0".into();
        tahot
    }

    /// The Commentary with a long title of the egui narrow Panels' Passage Guide.
    fn jfb() -> obs_model::Resource {
        use obs_scripture::{Book, Passage, Verse};
        obs_engine::testing::commentary(
            "jfb",
            "Commentary Critical and Explanatory on the Whole Bible",
            "JFB",
            &[(
                Passage::verse(Verse::new(Book::John, 3, 16)),
                None,
                "16. For God so loved, &c.--What proclamation of the Gospel has been so oft on \
                 the lips of missionaries and preachers in every age since it was first uttered?",
            )],
        )
    }

    /// A fresh context and Light window over the egui gallery's Library (the fixtures, Nave's
    /// Topical Bible and the Theographic timeline; for the side Panel, JFB too), `window`'s size
    /// (else the default), motion reduced, `setup` done; the jobs run (unless it holds them)
    /// and the Resource text laid out; one capture.
    fn shoot_guide(name: &str, window: Option<(f32, f32)>, setup: StudySetup) -> RgbaImage {
        let mut cx = context();
        let (mut session, lab) = scene_session("render-guide");
        let tipnr = obs_engine::testing::tipnr();
        let mut extra = vec![
            obs_engine::testing::topical_index("nave"),
            obs_engine::testing::theographic(Some(&tipnr)),
        ];
        if name.starts_with("passage-guide-in-a-side-panel") {
            extra.push(jfb());
        }
        if name.starts_with("front-page-exegetical-guide") {
            extra.push(tahot());
        }
        for r in &extra {
            add_resource(&mut session, &lab, r);
        }
        let (w, h) = window_size(window);
        let (handle, shell) = cx
            .update(|cx| {
                let bounds = Bounds {
                    origin: point(px(0.), px(0.)),
                    size: size(px(w), px(h)),
                };
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.focus = false;
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .unwrap_or_else(|e| panic!("the window did not open: {e}"));
        run_all(
            &mut cx,
            &shell,
            &[
                ("view.theme", json!({ "value": "light" })),
                ("view.reduce_motion", json!({ "on": true })),
            ],
        );
        let _ = frame(&mut cx, handle);
        let run_jobs = setup(&mut cx, handle, &shell);
        for _ in 0..300 {
            if run_jobs {
                cx.update(|cx| shell.read(cx).session().jobs().pump(16));
            }
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let image = capture(&mut cx, handle, &shell);
        close(cx, shell, lab);
        image
    }

    /// The Factbook, the Atlas and the Timeline drawn (#392), beside the egui gallery's frames of
    /// the same names (`docs/previews/gallery/<name>`), and in the Dark and High contrast
    /// Looks: golden name, the window's size (the default when `None`) and what is done first
    /// (whether the jobs then run). `factbook-abraham` and `factbook-john-chooser` are the
    /// egui guide tests' previews of the same names (the gallery's Library has no Johns).
    const PEOPLE: [StudySurface; 32] = [
        ("tab-factbook-light-2x", None, factbook_john),
        ("tab-factbook-dark-2x", None, factbook_john),
        ("tab-factbook-high-contrast-2x", None, factbook_john),
        ("factbook-empty-light-2x", None, factbook_unkeyed),
        ("factbook-loading-light-2x", None, factbook_held),
        ("factbook-error-light-2x", None, factbook_failed),
        (
            "factbook-map-a-place-s-several-locations-light-2x",
            None,
            factbook_arimathea,
        ),
        ("factbook-abraham-light-2x", None, factbook_abraham),
        ("factbook-john-chooser-light-2x", None, factbook_johns),
        ("tab-atlas-light-2x", None, atlas_acts_13),
        ("tab-atlas-dark-2x", None, atlas_acts_13),
        ("tab-atlas-high-contrast-2x", None, atlas_acts_13),
        ("atlas-empty-light-2x", None, atlas_unkeyed),
        (
            "atlas-nothing-in-the-library-light-2x",
            None,
            atlas_empty_library,
        ),
        ("atlas-loading-light-2x", None, atlas_held),
        ("atlas-error-light-2x", None, atlas_failed),
        (
            "atlas-in-a-side-panel-light-2x",
            None,
            atlas_in_a_side_panel,
        ),
        (
            "front-page-atlas-light-2x",
            Some((1000.0, 625.0)),
            atlas_front_page,
        ),
        // #504: egui's scroll bar over the place list, the pointer on it (wide).
        (
            "atlas-place-list-scroll-bar-light-2x",
            Some((1000.0, 625.0)),
            atlas_place_list_scroll_bar,
        ),
        ("tab-timeline-light-2x", None, timeline_1_kings_6),
        ("tab-timeline-dark-2x", None, timeline_1_kings_6),
        ("tab-timeline-high-contrast-2x", None, timeline_1_kings_6),
        ("timeline-loading-light-2x", None, timeline_held),
        ("timeline-error-light-2x", None, timeline_failed),
        (
            "timeline-nothing-in-the-library-light-2x",
            None,
            timeline_empty_library,
        ),
        (
            "timeline-in-a-side-panel-light-2x",
            None,
            timeline_in_a_side_panel,
        ),
        (
            "timeline-crowded-1-kings-6-light-2x",
            None,
            timeline_crowded_1_kings_6,
        ),
        (
            "timeline-crowded-in-the-right-panel-light-2x",
            None,
            timeline_crowded_right,
        ),
        (
            "timeline-crowded-whole-light-2x",
            None,
            timeline_crowded_whole,
        ),
        ("timeline-a-chip-s-menu-light-2x", None, timeline_chip_menu),
        (
            "front-page-timeline-light-2x",
            Some((1000.0, 625.0)),
            timeline_front_page,
        ),
        ("timeline-empty-light-2x", None, timeline_unkeyed),
    ];

    /// `resources` added to the library (the egui front page's `add`).
    fn add_resources(
        cx: &mut HeadlessAppContext,
        shell: &Entity<Shell>,
        resources: &[obs_model::Resource],
    ) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                support::add_to_library(s.session_mut(), resources);
                cx.notify();
            })
        });
    }

    /// A Tool or Guide of `kind` with nothing to show yet, opened from the Library (no Link
    /// set), as the egui pane states' `open_unkeyed`.
    fn open_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        kind: obs_engine::TabKind,
        title: &str,
    ) {
        default_layout(cx, handle, shell);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let ws = &mut s.session_mut().workspace;
                let library = (ws.tabs())
                    .find(|t| t.kind == obs_engine::TabKind::Library)
                    .map(|t| t.id);
                if let Some(l) = library {
                    ws.user_focused(l);
                }
                let request = obs_engine::OpenRequest {
                    panel: None,
                    split: true,
                };
                let tab = ws.open(kind, title.into(), request);
                ws.user_focused(tab);
                cx.notify();
            })
        });
    }

    /// The Atlas's, the Timeline's and the Cross-references Tool's reads held (a loading
    /// state).
    fn hold_tool_queries(cx: &mut HeadlessAppContext, shell: &Entity<Shell>) {
        cx.update(|cx| shell.update(cx, |s, _| s.tool_queries_mut().hold(true)));
    }

    /// The held reads failed (an error state), after a frame asked for them.
    fn fail_tool_queries(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        let _ = frame(cx, handle);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.tool_queries_mut().fail_held(DETAIL);
                cx.notify();
            })
        });
    }

    /// The Library emptied (the egui pane states' `empty_library`).
    fn empty_library(cx: &mut HeadlessAppContext, shell: &Entity<Shell>) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.session_mut().library = obs_engine::Library::new();
                cx.notify();
            })
        });
    }

    fn factbook_john(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        guide_beside(
            cx,
            handle,
            shell,
            "guide.factbook",
            json!({ "name": "John" }),
        );
        true
    }

    fn factbook_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        guide_unkeyed(cx, handle, shell, obs_engine::Guide::Factbook);
        true
    }

    fn factbook_held(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        factbook_john(cx, handle, shell);
        false
    }

    fn factbook_failed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        sections_fail(cx, shell);
        let params = json!({ "entity": "Abraham@Gen.11.26-1Pe" });
        guide_beside(cx, handle, shell, "guide.factbook", params);
        true
    }

    /// Arimathea's seven possible locations, from the geocoding excerpt put in the library
    /// (the egui atlas tests' `factbook_maps`).
    fn factbook_arimathea(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        add_resources(cx, shell, &[obs_engine::testing::openbible_geo(None)]);
        guide_beside(
            cx,
            handle,
            shell,
            "guide.factbook",
            json!({ "name": "Arimathea" }),
        );
        true
    }

    /// Abraham's Factbook over the egui guide tests' library (Genesis 12, TIPNR, Easton, Smith,
    /// Hitchcock and the Johns).
    fn factbook_people(cx: &mut HeadlessAppContext, shell: &Entity<Shell>) {
        use obs_engine::testing::{dictionary, hitchcock, johns, kjv_genesis_12};
        add_resources(
            cx,
            shell,
            &[
                kjv_genesis_12(),
                dictionary("easton"),
                dictionary("smith"),
                hitchcock(),
                johns(),
            ],
        );
    }

    fn factbook_abraham(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        factbook_people(cx, shell);
        let params = json!({ "entity": "Abraham@Gen.11.26-1Pe" });
        guide_beside(cx, handle, shell, "guide.factbook", params);
        true
    }

    fn factbook_johns(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        factbook_people(cx, shell);
        guide_beside(
            cx,
            handle,
            shell,
            "guide.factbook",
            json!({ "name": "John" }),
        );
        true
    }

    fn atlas_acts_13(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        guide_beside(
            cx,
            handle,
            shell,
            "tool.atlas",
            json!({ "passage": "Acts 13" }),
        );
        true
    }

    fn atlas_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        let kind = obs_engine::TabKind::Tool(obs_engine::Tool::Atlas);
        open_unkeyed(cx, handle, shell, kind, "Atlas");
        true
    }

    fn atlas_empty_library(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        empty_library(cx, shell);
        run_all(
            cx,
            shell,
            &[("tool.atlas", json!({ "passage": "Acts 13", "split": true }))],
        );
        true
    }

    fn atlas_held(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        hold_tool_queries(cx, shell);
        atlas_acts_13(cx, handle, shell)
    }

    fn atlas_failed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        atlas_held(cx, handle, shell);
        fail_tool_queries(cx, handle, shell);
        true
    }

    /// TIPNR's places of Paul's first journey and the geocoding matched to them.
    fn first_journey(cx: &mut HeadlessAppContext, shell: &Entity<Shell>) {
        let tipnr = obs_engine::testing::tipnr_acts_13();
        let geo = obs_engine::testing::openbible_geo(Some(&tipnr));
        add_resources(cx, shell, &[tipnr, geo]);
    }

    /// The Atlas at Acts 13 where it opens by default (the side Panel), with the places of
    /// Paul's first journey (the egui narrow Panels' `atlas`).
    fn atlas_in_a_side_panel(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        first_journey(cx, shell);
        run_all(
            cx,
            shell,
            &[("tool.atlas", json!({ "passage": "Acts 13" }))],
        );
        true
    }

    /// Only the focused Tab left, in the feature window (the egui front page's `alone`).
    fn alone(cx: &mut HeadlessAppContext, shell: &Entity<Shell>) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let ws = &s.session().workspace;
                let keep = ws.focused();
                let others: Vec<u64> = (ws.tabs())
                    .filter(|t| Some(t.id) != keep)
                    .map(|t| t.id.0)
                    .collect();
                for t in others {
                    s.run("tab.close", &json!({ "tab": t }));
                }
                if let Some(k) = keep {
                    s.session_mut().workspace.focus(k);
                }
                cx.notify();
            })
        });
    }

    fn atlas_front_page(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        first_journey(cx, shell);
        run_all(
            cx,
            shell,
            &[("tool.atlas", json!({ "passage": "Acts 13", "split": true }))],
        );
        alone(cx, shell);
        true
    }

    /// The Atlas's Acts 13 alone, its place list longer than it, the pointer on its scroll bar.
    fn atlas_place_list_scroll_bar(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        atlas_front_page(cx, handle, shell);
        for _ in 0..300 {
            cx.update(|cx| shell.read(cx).session().jobs().pump(16));
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let strip = obs_ui_gpui::scroll_bar::observed::bar("atlas-places-bar")
            .and_then(|b| b.strip)
            .unwrap_or_else(|| panic!("Acts 13's places overflow the list"));
        let _ = cx.update_window(handle, |_, window, cx| {
            window.pointer_move(point(strip.center().x, strip.top() + px(120.0)), cx);
        });
        true
    }

    fn timeline_1_kings_6(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        guide_beside(
            cx,
            handle,
            shell,
            "tool.timeline",
            json!({ "passage": "1 Kings 6" }),
        );
        true
    }

    fn timeline_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        let kind = obs_engine::TabKind::Tool(obs_engine::Tool::Timeline);
        open_unkeyed(cx, handle, shell, kind, "Timeline");
        true
    }

    fn timeline_held(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        hold_tool_queries(cx, shell);
        default_layout(cx, handle, shell);
        run_all(cx, shell, &[("tool.timeline", json!({ "split": true }))]);
        true
    }

    fn timeline_failed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        timeline_held(cx, handle, shell);
        fail_tool_queries(cx, handle, shell);
        true
    }

    fn timeline_empty_library(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        empty_library(cx, shell);
        run_all(cx, shell, &[("tool.timeline", json!({ "split": true }))]);
        true
    }

    /// The Timeline at Genesis 12 where it opens by default (the side Panel), with TIPNR's
    /// people and Theographic's events matched to them (the egui narrow Panels' `timeline`).
    fn timeline_in_a_side_panel(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        let tipnr = obs_engine::testing::tipnr_timeline();
        let events = obs_engine::testing::theographic(Some(&tipnr));
        add_resources(cx, shell, &[tipnr, events]);
        run_all(
            cx,
            shell,
            &[("tool.timeline", json!({ "passage": "Gen 12" }))],
        );
        true
    }

    /// The crowded Timeline (the egui timeline tests' `open_crowded`) opened with `params`.
    fn open_crowded(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        params: serde_json::Value,
    ) {
        default_layout(cx, handle, shell);
        add_resources(cx, shell, &[support::crowded_events()]);
        run_all(cx, shell, &[("tool.timeline", params)]);
    }

    fn timeline_crowded_1_kings_6(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        open_crowded(
            cx,
            handle,
            shell,
            json!({ "passage": "1 Kings 6", "split": true }),
        );
        true
    }

    /// In the narrow right Panel, the Library's.
    fn timeline_crowded_right(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        let right = cx.update(|cx| {
            let s = shell.read(cx);
            let ws = &s.session().workspace;
            let library = (ws.tabs())
                .find(|t| t.kind == obs_engine::TabKind::Library)
                .map(|t| t.id)
                .unwrap();
            ws.panel_of(library).unwrap().0
        });
        open_crowded(
            cx,
            handle,
            shell,
            json!({ "passage": "1 Kings 6", "panel": right }),
        );
        true
    }

    /// The whole Timeline: the Bible leaves its Link set first.
    fn timeline_crowded_whole(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        let bible = cx.update(|cx| {
            let s = shell.read(cx);
            (s.session().workspace.tabs())
                .find(|t| matches!(t.kind, obs_engine::TabKind::Resource(_)))
                .map(|t| t.id.0)
                .unwrap()
        });
        run_all(
            cx,
            shell,
            &[("tab.link", json!({ "tab": bible, "set": "" }))],
        );
        open_crowded(cx, handle, shell, json!({ "split": true }));
        true
    }

    /// A "+N" chip's menu open: the first chip of Events, clicked.
    fn timeline_chip_menu(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        timeline_crowded_1_kings_6(cx, handle, shell);
        for _ in 0..100 {
            cx.update(|cx| shell.read(cx).session().jobs().pump(16));
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        let chip = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                window
                    .elements()
                    .into_iter()
                    .filter_map(|e| e.label().map(str::to_string))
                    .find(|l| l.ends_with(" more Events"))
            })
            .unwrap_or_else(|e| panic!("{e}"))
            .expect("a chip of Events");
        click_label(cx, handle, &chip);
        // The items do not move: the jobs are done.
        false
    }

    /// The whole Timeline alone in the feature window (the egui front page's `timeline`).
    fn timeline_front_page(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        default_layout(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[(
                "tool.timeline",
                json!({ "passage": "Gen 1:1", "split": true }),
            )],
        );
        alone(cx, shell);
        for _ in 0..50 {
            cx.update(|cx| shell.read(cx).session().jobs().pump(16));
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        click_label(cx, handle, obs_ui_gpui::timeline::FIT);
        true
    }

    /// A fresh context and window (the Look its name says: `-dark-`, `-high-contrast-`, else
    /// Light) over the egui gallery's Library (the fixtures, Nave's Topical Bible and the
    /// Theographic timeline), `window`'s size (else the default), motion reduced, `setup` done;
    /// the jobs run (unless it holds them) and the Resource text laid out; one capture.
    fn shoot_people(name: &str, window: Option<(f32, f32)>, setup: StudySetup) -> RgbaImage {
        let mut cx = context();
        let (mut session, lab) = scene_session("render-people");
        let tipnr = obs_engine::testing::tipnr();
        for r in [
            obs_engine::testing::topical_index("nave"),
            obs_engine::testing::theographic(Some(&tipnr)),
        ] {
            add_resource(&mut session, &lab, &r);
        }
        let (w, h) = window_size(window);
        let (handle, shell) = cx
            .update(|cx| {
                let bounds = Bounds {
                    origin: point(px(0.), px(0.)),
                    size: size(px(w), px(h)),
                };
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.focus = false;
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .unwrap_or_else(|e| panic!("the window did not open: {e}"));
        let theme = if name.contains("-dark-") {
            "dark"
        } else if name.contains("-high-contrast-") {
            "high_contrast_light"
        } else {
            "light"
        };
        run_all(
            &mut cx,
            &shell,
            &[
                ("view.theme", json!({ "value": theme })),
                ("view.reduce_motion", json!({ "on": true })),
            ],
        );
        let _ = frame(&mut cx, handle);
        let run_jobs = setup(&mut cx, handle, &shell);
        for _ in 0..300 {
            if run_jobs {
                cx.update(|cx| shell.read(cx).session().jobs().pump(16));
            }
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let image = capture(&mut cx, handle, &shell);
        close(cx, shell, lab);
        image
    }

    /// The Cross-references Tool drawn (#468), beside the egui gallery's frames of the same
    /// names (`docs/previews/gallery/<name>`), and in the Dark and High contrast Looks: golden
    /// name, the window's size (the default when `None`) and what is done first, over the
    /// Factbook's Library (the gallery's: the fixtures, Nave's and Theographic's events).
    const CROSS_REFERENCES: [StudySurface; 6] = [
        (
            "tab-cross-references-light-2x",
            None,
            cross_references_jn_3_16,
        ),
        (
            "tab-cross-references-dark-2x",
            None,
            cross_references_jn_3_16,
        ),
        (
            "tab-cross-references-high-contrast-2x",
            None,
            cross_references_jn_3_16,
        ),
        (
            "cross-references-empty-light-2x",
            None,
            cross_references_unkeyed,
        ),
        (
            "cross-references-loading-light-2x",
            None,
            cross_references_held,
        ),
        (
            "cross-references-error-light-2x",
            None,
            cross_references_failed,
        ),
    ];

    /// The Cross-references Tool at John 3:16 beside the default layout's Bible (the egui
    /// gallery's `cross-references`).
    fn cross_references_jn_3_16(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        let params = json!({ "passage": "Jn 3:16" });
        guide_beside(cx, handle, shell, "tool.cross_references", params);
        true
    }

    fn cross_references_unkeyed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        let kind = obs_engine::TabKind::Tool(obs_engine::Tool::CrossReferences);
        open_unkeyed(cx, handle, shell, kind, "Cross-references");
        true
    }

    fn cross_references_held(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        hold_tool_queries(cx, shell);
        cross_references_jn_3_16(cx, handle, shell)
    }

    fn cross_references_failed(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) -> bool {
        cross_references_held(cx, handle, shell);
        fail_tool_queries(cx, handle, shell);
        true
    }

    /// The Library's surfaces drawn (#389), beside the egui gallery's: golden name and what is
    /// done first. The gallery's frame of each is `docs/previews/gallery/<name>` without the
    /// `-light-2x` (`tab-library`, `library-empty`, …).
    const LIBRARY: [(&str, Setup); 19] = [
        ("tab-library-light-2x", library_tab),
        ("library-empty-light-2x", library_empty),
        ("library-nothing-matches-light-2x", library_nothing_matches),
        (
            "library-rows-larger-interface-size-light-2x",
            library_larger,
        ),
        ("library-row-menu-collections-light-2x", library_row_menu),
        ("new-collection-light-2x", new_collection),
        ("remove-a-resource-light-2x", remove_a_resource),
        ("tab-starter-library-light-2x", starter_library),
        ("tab-get-resources-light-2x", get_resources),
        ("import-a-resource-light-2x", import_a_resource),
        ("tab-import-report-light-2x", import_report),
        (
            "import-report-the-file-does-not-exist-light-2x",
            import_missing_file,
        ),
        ("tab-about-a-resource-light-2x", about_kjv),
        (
            "about-licence-in-words-and-source-link-light-2x",
            about_with_source,
        ),
        ("tab-credits-light-2x", credits),
        ("about-open-bible-light-2x", about_app),
        (
            "get-resources-lexicons-section-gaps-light-2x",
            get_resources_lexicons,
        ),
        (
            "get-resources-nothing-matches-light-2x",
            get_resources_nothing_matches,
        ),
        (
            "library-an-import-with-no-language-or-licence-light-2x",
            library_after_import,
        ),
    ];

    /// Get Resources with the Lexicons filter.
    fn get_resources_lexicons(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        cx.update(|cx| {
            shell.update(cx, |s, _| {
                s.session_mut().get_bibles.set_filter(
                    obs_engine::get_bibles::ResourceFilter::Type(obs_model::ResourceType::Lexicon),
                );
            });
        });
        get_resources(cx, handle, shell);
    }

    /// Get Resources with a search nothing matches.
    fn get_resources_nothing_matches(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        get_resources(cx, handle, shell);
        cx.update_window(handle, |_, window, cx| {
            window.frame(cx);
            let at = window
                .find_by_label(obs_ui_gpui::resources::SEARCH_LABEL)
                .bounds()
                .center();
            window.pointer_down(at, cx);
            window.pointer_up(at, cx);
            window.type_text("zzzz", cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// The Library after an Import of a USFM Genesis with no language and no licence.
    fn library_after_import(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        import_report(cx, handle, shell);
        run_all(cx, shell, &[("library.open", json!({}))]);
    }

    /// The Attribution's layout lands from the workers: frames until it has.
    fn settle_frames(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
        for _ in 0..12 {
            let _ = frame(cx, handle);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// About the KJV, beside it.
    fn about_kjv(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = frame(cx, handle);
        run_all(
            cx,
            shell,
            &[("resource.about", json!({ "id": "kjv-strongs" }))],
        );
        settle_frames(cx, handle);
    }

    /// About the KJV with a Source address: the licence in words and the link.
    fn about_with_source(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        cx.update(|cx| {
            shell.update(cx, |s, _| {
                let lib = &mut s.session_mut().library;
                let mut kjv = lib.get("kjv-strongs").expect("the KJV").clone();
                kjv.manifest.source_url = Some("https://example.org/kjv".into());
                lib.add(kjv);
            });
        });
        about_kjv(cx, handle, shell);
    }

    /// Help → Credits.
    fn credits(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = frame(cx, handle);
        run_all(cx, shell, &[("help.credits", json!({}))]);
    }

    /// Help → About.
    fn about_app(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = frame(cx, handle);
        run_all(cx, shell, &[("help.about", json!({}))]);
    }

    /// Library → Import…: the window that asks what to import.
    fn import_a_resource(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        library_tab(cx, handle, shell);
        run_all(cx, shell, &[("library.import", json!({}))]);
    }

    /// Import `path` and run the Import to its end.
    fn import_path(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        path: &str,
    ) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = frame(cx, handle);
        run_all(cx, shell, &[("import.start", json!({ "path": path }))]);
        for _ in 0..6 {
            cx.update(|cx| shell.update(cx, |s, _| s.session_mut().jobs().pump(64)));
            let _ = frame(cx, handle);
        }
    }

    /// The report of a finished Import of a USFM Genesis (no language, no licence).
    fn import_report(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        // Tests run in the crate's folder: the same path, shown on the report, on every
        // computer (as the egui gallery's).
        let dir = std::path::Path::new("../../target/gallery-gpui/import");
        std::fs::create_dir_all(dir).unwrap();
        let genesis = dir.join("GEN.usfm");
        std::fs::write(
            &genesis,
            "\\id GEN\n\\c 1\n\\p\n\\v 1 In the beginning.\\f + \\ft A note.\\f*\n",
        )
        .unwrap();
        import_path(cx, handle, shell, &genesis.to_string_lossy());
    }

    /// The report of an Import whose file does not exist.
    fn import_missing_file(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        import_path(cx, handle, shell, "/nonexistent/foo.usfm");
    }

    /// The Starter library Tab, the Starter set synced from a bundle.
    fn starter_library(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        cx.update(|cx| {
            shell.update(cx, |s, _| {
                let dir = std::env::temp_dir()
                    .join(format!("obs-ui-gpui-render-starter-{}", std::process::id()));
                obs_engine::testing::write_starter_bundle(
                    &dir,
                    &obs_engine::testing::starter_set(),
                );
                let _ = s.session_mut().sync_starter_library(Some(&dir));
                let _ = std::fs::remove_dir_all(&dir);
            });
        });
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = frame(cx, handle);
        run_all(cx, shell, &[("library.starter", json!({}))]);
    }

    /// Get Resources, with no network: the Open catalogue's rows and the SWORD catalog not
    /// loaded.
    fn get_resources(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = frame(cx, handle);
        run_all(cx, shell, &[("library.get_resources", json!({}))]);
    }

    /// The default arrangement with the Library Tab showing.
    fn library_tab(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = frame(cx, handle);
        run_all(cx, shell, &[("library.open", json!({}))]);
        for _ in 0..2 {
            let _ = frame(cx, handle);
        }
    }

    fn library_empty(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        cx.update(|cx| {
            shell.update(cx, |s, _| {
                s.session_mut().library = obs_engine::Library::new()
            });
        });
        library_tab(cx, handle, shell);
    }

    /// The Library's Filter box says "zzz".
    fn library_nothing_matches(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        library_tab(cx, handle, shell);
        cx.update_window(handle, |_, window, cx| {
            window.frame(cx);
            let at = window.find_by_label("Filter Library").bounds().center();
            window.pointer_down(at, cx);
            window.pointer_up(at, cx);
            window.type_text("zzz", cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    fn library_larger(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(
            cx,
            shell,
            &[("view.interface_size", json!({ "value": "larger" }))],
        );
        library_tab(cx, handle, shell);
    }

    /// A Collection made, and the MHC row's right-click menu open on its Collections submenu.
    fn library_row_menu(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        run_all(
            cx,
            shell,
            &[(
                "collection.save",
                json!({ "name": "Commentaries", "rules": "type:commentary" }),
            )],
        );
        library_tab(cx, handle, shell);
        cx.update_window(handle, |_, window, cx| {
            let tab = shell
                .read(cx)
                .session()
                .workspace
                .tabs()
                .find(|t| t.kind == obs_engine::TabKind::Library)
                .map(|t| t.id)
                .expect("a Library Tab");
            let list = shell.read(cx).library_tab(tab).cloned().expect("its list");
            let at = list
                .read(cx)
                .row_spots()
                .iter()
                .find(|r| r.id == "mhc")
                .map(|r| point(px(r.rect.left + 120.0), px(r.rect.top + 14.0)))
                .expect("the MHC row");
            list.update(cx, |l, cx| {
                l.open_menu("mhc".into(), at, window, cx);
                if let Some(m) = l.menu.as_mut() {
                    m.collections = true;
                }
            });
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// New Collection…, its rules typed.
    fn new_collection(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        library_tab(cx, handle, shell);
        cx.update_window(handle, |_, window, cx| {
            shell.update(cx, |s, cx| s.open_collection_editor(None, window, cx));
            window.frame(cx);
            window.type_text("Commentaries", cx);
            let at = window.find_by_label("Rules").bounds().center();
            window.pointer_down(at, cx);
            window.pointer_up(at, cx);
            window.type_text("type:commentary", cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// Remove… on the KJV: the confirmation.
    fn remove_a_resource(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        library_tab(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[("library.remove", json!({ "id": "kjv-strongs" }))],
        );
    }

    /// A fresh context and Light window, motion reduced, `setup` done, its frames settled; one
    /// capture.
    fn shoot_chrome(setup: Setup) -> RgbaImage {
        let mut cx = context();
        let (handle, shell, lab) = open(&mut cx, "light");
        run_all(
            &mut cx,
            &shell,
            &[("view.reduce_motion", json!({ "on": true }))],
        );
        let _ = frame(&mut cx, handle);
        setup(&mut cx, handle, &shell);
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        let image = capture(&mut cx, handle, &shell);
        close(cx, shell, lab);
        image
    }

    /// Settings, Keyboard shortcuts, Text size and the appearance windows (#396), beside the
    /// egui gallery frames of the same name where there is one
    /// (`docs/previews/gallery/<name>-light-*.png`).
    const SETTINGS_SURFACES: [(&str, Setup); 16] = [
        // No gallery frame: the egui preview `settings-tab`.
        ("settings-light-2x", settings_alone),
        (
            "settings-in-a-side-panel-keyboard-shortcuts-light-2x",
            settings_side_keys,
        ),
        ("text-size-popover-light-2x", text_size_popover),
        ("highlight-styles-light-2x", highlight_styles),
        (
            "highlight-styles-palette-chooser-light-2x",
            highlight_styles_palettes,
        ),
        (
            "highlight-styles-look-chooser-light-2x",
            highlight_styles_looks,
        ),
        (
            "highlight-styles-colour-presets-light-2x",
            highlight_styles_presets,
        ),
        (
            "highlight-styles-where-a-deleted-style-s-highlights-go-light-2x",
            highlight_styles_deleting,
        ),
        ("visual-filters-light-2x", visual_filters),
        (
            "visual-filters-also-colour-chooser-light-2x",
            visual_filters_also,
        ),
        ("visual-filters-look-chooser-light-2x", visual_filters_looks),
        // No gallery frame: the egui preview `keyboard-shortcuts`.
        ("keyboard-shortcuts-light-2x", keyboard_shortcuts),
        // No installed fonts in the headless context: the bundled ones only.
        ("fonts-light-2x", fonts_window),
        ("fonts-font-chooser-light-2x", fonts_chooser),
        ("theme-editor-light-2x", theme_editor),
        (
            "theme-editor-colour-picker-light-2x",
            theme_editor_colour_picker,
        ),
    ];

    /// #432, beside the egui gallery's frames of the same name: the Panel's + menu open under
    /// the left Panel's + (`add-tab-menu`), and the Layout-name prompt (`save-layout-as`).
    const CHROME_GAPS: [(&str, Setup); 2] = [
        ("add-tab-menu-light-2x", add_tab_menu),
        ("save-layout-as-light-2x", save_layout_as),
    ];

    /// The gallery's Workspace, the left Panel's + menu open.
    fn add_tab_menu(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        settle_panes(cx, handle, shell);
        click_label(cx, handle, obs_ui_gpui::workspace::PLUS_NAME);
        // The pointer away, so no tooltip shows.
        let _ = cx.update_window(handle, |_, window, cx| {
            window.pointer_move(point(px(1.0), px(1.0)), cx);
        });
    }

    /// The gallery's Workspace, Save layout as…'s prompt.
    fn save_layout_as(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        settle_panes(cx, handle, shell);
        run_all(cx, shell, &[("layout.save", json!({}))]);
    }

    /// #478, beside the egui gallery's frames of the same names: each Launcher's pane over the
    /// gallery's Workspace (the Library's while a search is typed too), and Customize toolbar.
    const LAUNCHER_PANES: [(&str, Setup); 6] = [
        ("library-pane-light-2x", library_pane),
        ("library-pane-searching-light-2x", library_pane_searching),
        ("guides-pane-light-2x", guides_pane),
        ("tools-pane-light-2x", tools_pane),
        ("layouts-pane-light-2x", layouts_pane),
        ("customize-toolbar-light-2x", customize_toolbar),
    ];

    /// The gallery's Workspace, then `key` pressed (and `typed` typed), the pointer away.
    fn pane_by_key(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        key: &str,
        typed: &str,
    ) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        settle_panes(cx, handle, shell);
        let _ = cx.update_window(handle, |_, window, cx| {
            window.press(key, cx);
            if !typed.is_empty() {
                window.type_text(typed, cx);
            }
            window.pointer_move(point(px(1.0), px(799.0)), cx);
        });
    }

    fn library_pane(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        pane_by_key(cx, handle, shell, "alt-l", "");
    }

    fn library_pane_searching(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        pane_by_key(cx, handle, shell, "alt-l", "kjv");
    }

    fn guides_pane(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        pane_by_key(cx, handle, shell, "alt-g", "");
    }

    fn tools_pane(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        pane_by_key(cx, handle, shell, "alt-t", "");
    }

    /// As the egui gallery's: no saved Layout yet, the Built-in ones.
    fn layouts_pane(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        pane_by_key(cx, handle, shell, "alt-y", "");
    }

    fn customize_toolbar(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        settle_panes(cx, handle, shell);
        run_all(cx, shell, &[("view.toolbar_customize", json!({}))]);
    }

    /// #482, beside the egui gallery's frame of the same name: the Page tone hint.
    const PAGE_TONE: [(&str, Setup); 1] = [("page-tone-hint-light-2x", page_tone_hint)];

    /// #481, beside the egui gallery's frame of the same name: the Tab switcher, over its Panel.
    const TAB_SWITCHER: [(&str, Setup); 1] = [("tab-switcher-light-2x", tab_switcher)];

    /// The gallery's Workspace, Search and History opened, then Ctrl+Tab with Ctrl still held:
    /// the Tab switcher over the focused Panel (the egui gallery's).
    fn tab_switcher(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        settle_panes(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[("tool.search", json!({})), ("tool.history", json!({}))],
        );
        settle_panes(cx, handle, shell);
        let ctrl = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        let _ = cx.update_window(handle, |_, window, cx| {
            window.hold(ctrl, cx);
            window.press("ctrl-tab", cx);
        });
        assert!(
            cx.update(|cx| shell.read(cx).tab_switcher().is_some()),
            "the Tab switcher is up"
        );
    }

    /// The gallery's Workspace, the Page tone hint open (the egui gallery's): Paper chosen,
    /// the theme turned dark and back to the Look's (Light), the hint still unanswered.
    fn page_tone_hint(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        settle_panes(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[("view.page_tone", json!({ "value": "paper" }))],
        );
        for theme in ["light", "dark", "light"] {
            run_all(cx, shell, &[("view.theme", json!({ "value": theme }))]);
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        assert!(
            cx.update(|cx| shell.read(cx).page_tone_hint().is_some()),
            "the Page tone hint is open"
        );
    }

    /// The Looks over #396's Settings and over the reading surfaces of #382 and #383 (a Look
    /// chosen from Settings applies to the marks, the interlinear lines and the jump flash),
    /// beside the egui gallery's frames of the same name where there is one (no High
    /// contrast frames there).
    const LOOK_SURFACES: [(&str, Setup); 5] = [
        ("tab-settings-light-2x", tab_settings),
        ("tab-settings-dark-2x", tab_settings_dark),
        ("tab-settings-high-contrast-2x", tab_settings_high_contrast),
        ("tab-keyboard-shortcuts-light-2x", tab_keyboard_shortcuts),
        ("the-jump-flash-over-several-lines-dark-2x", jump_flash_dark),
    ];

    /// The reading surfaces of #382 in the Dark and High contrast Looks.
    const LOOK_READING_SURFACES: [Surface; 3] = [
        (
            "a-highlight-over-several-lines-dark-2x",
            &[("bsb", "Gen 1:1")],
            highlight_verse_2_dark,
        ),
        (
            "a-highlight-over-several-lines-high-contrast-2x",
            &[("bsb", "Gen 1:1")],
            highlight_verse_2_high_contrast,
        ),
        (
            "tab-resource-interlinear-dark-2x",
            &[("tagnt-grace", "Lk 1:30")],
            interlinear_on_dark,
        ),
    ];

    /// The Look `theme` (a `view.theme` id) made current.
    fn in_look(cx: &mut HeadlessAppContext, shell: &Entity<Shell>, theme: &str) {
        run_all(cx, shell, &[("view.theme", json!({ "value": theme }))]);
    }

    /// The gallery's Workspace (Layout reset), Settings opened in its middle Panel (the egui
    /// gallery's `tab-settings`).
    fn tab_settings(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = frame(cx, handle);
        run_all(cx, shell, &[("app.settings", json!({}))]);
        settle_panes(cx, handle, shell);
    }

    fn tab_settings_dark(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        in_look(cx, shell, "dark");
        tab_settings(cx, handle, shell);
    }

    /// High contrast (light): its Reset links underlined at rest.
    fn tab_settings_high_contrast(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        in_look(cx, shell, "high_contrast_light");
        tab_settings(cx, handle, shell);
    }

    /// The gallery's Workspace, Help → Keyboard shortcuts in its middle Panel (the egui
    /// gallery's `tab-keyboard-shortcuts`).
    fn tab_keyboard_shortcuts(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        run_all(cx, shell, &[("layout.reset", json!({}))]);
        let _ = frame(cx, handle);
        run_all(cx, shell, &[("help.keyboard_shortcuts", json!({}))]);
        settle_panes(cx, handle, shell);
    }

    fn jump_flash_dark(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        in_look(cx, shell, "dark");
        jump_flash(cx, handle, shell);
    }

    fn highlight_verse_2_dark(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        in_look(cx, shell, "dark");
        highlight_verse_2(cx, handle, shell, panes);
    }

    fn highlight_verse_2_high_contrast(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        in_look(cx, shell, "high_contrast_light");
        highlight_verse_2(cx, handle, shell, panes);
    }

    fn interlinear_on_dark(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        in_look(cx, shell, "dark");
        interlinear_on(cx, handle, shell, panes);
    }

    /// View → Theme editor over KJV at Genesis 1:1, the Custom theme not in use.
    fn theme_editor(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                open_kjv(s);
                cx.notify();
            })
        });
        settle_panes(cx, handle, shell);
        run_all(cx, shell, &[("view.theme_editor", json!({}))]);
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
    }

    /// The Theme editor with egui's colour picker open on the Text colour (#504), the pointer
    /// away.
    fn theme_editor_colour_picker(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        theme_editor(cx, handle, shell);
        click_label(cx, handle, "Text colour");
        let _ = cx.update_window(handle, |_, window, cx| {
            window.pointer_move(point(px(1.0), px(1.0)), cx);
        });
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
    }

    /// View → Fonts over KJV at Genesis 1:1.
    fn fonts_window(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                open_kjv(s);
                cx.notify();
            })
        });
        settle_panes(cx, handle, shell);
        run_all(cx, shell, &[("view.fonts", json!({}))]);
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
    }

    fn fonts_chooser(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        fonts_window(cx, handle, shell);
        click_named(cx, handle, "Latin text font");
        pointer_away(cx, handle);
    }

    /// The pointer away, so no tooltip or hover shows.
    fn pointer_away(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
        let _ = cx.update_window(handle, |_, window, cx| {
            window.pointer_move(point(px(1.0), px(1.0)), cx);
        });
    }

    /// View → Highlight styles over KJV at Genesis 1:1.
    fn highlight_styles(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                open_kjv(s);
                cx.notify();
            })
        });
        settle_panes(cx, handle, shell);
        run_all(cx, shell, &[("view.highlight_styles", json!({}))]);
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
    }

    fn highlight_styles_palettes(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        highlight_styles(cx, handle, shell);
        click_named(cx, handle, "Palette: Standard");
        pointer_away(cx, handle);
    }

    fn highlight_styles_looks(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        highlight_styles(cx, handle, shell);
        click_named(cx, handle, "Look of Yellow");
        pointer_away(cx, handle);
    }

    fn highlight_styles_presets(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        highlight_styles(cx, handle, shell);
        click_named(cx, handle, "Preset colours for Yellow");
        pointer_away(cx, handle);
    }

    /// Gen 1:1 highlighted Yellow, then Delete Yellow: where its Highlight goes.
    fn highlight_styles_deleting(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                open_kjv(s);
                cx.notify();
            })
        });
        settle_panes(cx, handle, shell);
        cx.update(|cx| {
            let params = {
                let s = shell.read(cx);
                let tab = s.session().workspace.focused().expect("KJV");
                let pane = s.pane(tab).expect("its pane").read(cx);
                let doc = &pane.view().doc;
                let verse = obs_scripture::Verse::new(obs_scripture::Book::Genesis, 1, 1);
                let (unit, start) = doc.verse_position(verse).expect("Gen 1:1");
                let range = doc.verse_range_at(unit, start).expect("its range");
                let unit_id = doc.units[unit].id.as_str().to_string();
                json!({
                    "resource": "kjv-strongs", "start_unit": unit_id, "start": range.start,
                    "end_unit": unit_id, "end": range.end, "style": "yellow",
                })
            };
            shell.update(cx, |s, cx| {
                assert!(s.run("annotation.highlight", &params).is_some());
                assert!(s.run("view.highlight_styles", &json!({})).is_some());
                cx.notify();
            });
        });
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        click_named(cx, handle, "Delete Yellow");
        pointer_away(cx, handle);
    }

    /// View → Visual filters over KJV at Genesis 1:1.
    fn visual_filters(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                open_kjv(s);
                cx.notify();
            })
        });
        settle_panes(cx, handle, shell);
        run_all(cx, shell, &[("view.visual_filters", json!({}))]);
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
    }

    fn visual_filters_also(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        visual_filters(cx, handle, shell);
        click_named(cx, handle, "New filter…");
        click_named(cx, handle, "Also colour marked text");
        pointer_away(cx, handle);
    }

    fn visual_filters_looks(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        visual_filters(cx, handle, shell);
        click_named(cx, handle, "New filter…");
        click_named(cx, handle, "Filter look");
        pointer_away(cx, handle);
    }

    /// Help → Keyboard shortcuts alone in the window.
    fn keyboard_shortcuts(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("help.keyboard_shortcuts", json!({}))]);
    }

    /// Click the visible element named `label` (the lowest of them).
    fn click_named(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, label: &str) {
        cx.update_window(handle, |_, window, cx| {
            window.frame(cx);
            let at = window
                .elements()
                .into_iter()
                .filter(|e| e.label() == Some(label) && e.visible())
                .max_by(|a, b| {
                    f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
                })
                .unwrap_or_else(|| panic!("{label:?} is not drawn"))
                .bounds()
                .center();
            window.pointer_move(at, cx);
            window.pointer_down(at, cx);
            window.pointer_up(at, cx);
            window.frame(cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// Settings alone in the window, at its top.
    fn settings_alone(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("app.settings", json!({}))]);
    }

    /// KJV at Genesis 1:1 and Settings in a Panel beside it, scrolled to Keyboard shortcuts
    /// (the egui panel_fit case "Settings in a side Panel, Keyboard shortcuts").
    fn settings_side_keys(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                open_kjv(s);
                assert!(s.run("app.settings", &json!({ "split": true })).is_some());
                cx.notify();
            })
        });
        settle_panes(cx, handle, shell);
        let tab = cx.update(|cx| {
            shell
                .read(cx)
                .session()
                .workspace
                .focused()
                .expect("Settings")
        });
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        cx.update(|cx| {
            let page = shell
                .read(cx)
                .settings_page(tab)
                .cloned()
                .expect("its page");
            page.update(cx, |p, cx| {
                p.scroll_to_heading(obs_engine::SettingsSection::KeyboardShortcuts.title());
                cx.notify();
            });
        });
    }

    /// KJV at Genesis 1:1, its Aa popover open.
    fn text_size_popover(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                open_kjv(s);
                cx.notify();
            })
        });
        settle_panes(cx, handle, shell);
        let name = cx.update(|cx| {
            let s = shell.read(cx).session();
            let tab = s.workspace.focused().expect("KJV");
            let resource = s.text_size_resource(tab).expect("its Resource");
            obs_ui_gpui::text_size::aa_name(&s.text_size_name(&resource))
        });
        click_named(cx, handle, &name);
        // The pointer away, so no tooltip shows.
        let _ = cx.update_window(handle, |_, window, cx| {
            window.pointer_move(point(px(1.0), px(1.0)), cx);
        });
    }

    /// How a Search Tool surface (#394) is set up: runs engine commands on the Shell (a
    /// Search Tab opened, a search run); returns the Search Tab.
    type SearchSetup = fn(&mut Shell) -> obs_engine::TabId;

    /// What is clicked once the search has settled, by accessible name, lowest first match
    /// (a drop-down's opener, then its item…); a name starting with `right:` is right-clicked.
    type SearchClicks = &'static [&'static str];

    /// The Search Tool's surfaces drawn (#394), beside the egui gallery's of the same name
    /// (`docs/previews/gallery/<name>-light-*.png`): golden name, setup, clicks.
    const SEARCH_SURFACES: [(&str, SearchSetup, SearchClicks); 12] = [
        ("search-in-a-side-panel-light-2x", search_side_panel, &[]),
        (
            "search-analysis-in-a-centre-panel-light-2x",
            search_analysis_centre,
            &[],
        ),
        (
            "search-analysis-in-a-side-panel-light-2x",
            search_analysis_side,
            &[],
        ),
        ("search-empty-light-2x", search_alone, &[]),
        ("search-nothing-matches-light-2x", search_nothing, &[]),
        (
            "search-unknown-book-in-the-scope-light-2x",
            search_unknown_book,
            &[],
        ),
        (
            "search-morphology-chooser-light-2x",
            search_god,
            &["Morphology…", "Part of speech: Any"],
        ),
        ("search-grid-light-2x", search_grid, &[]),
        (
            "search-chart-chooser-light-2x",
            search_chart,
            &["Chart chapters of"],
        ),
        (
            "saved-search-menu-light-2x",
            search_saved,
            &["right:Creation"],
        ),
        ("search-library-light-2x", search_library, &[]),
        ("search-add-a-bible-light-2x", search_god, &["+ Bible"]),
    ];

    fn open_search(s: &mut Shell, params: serde_json::Value) -> obs_engine::TabId {
        s.run("tool.search", &params)
            .and_then(|v| v["tab"].as_u64())
            .map(obs_engine::TabId)
            .expect("a Search Tab")
    }

    fn open_kjv(s: &mut Shell) -> obs_engine::TabId {
        let kjv = s
            .run("resource.open", &json!({ "id": "kjv-strongs" }))
            .and_then(|v| v["tab"].as_u64())
            .map(obs_engine::TabId)
            .expect("KJV");
        s.run("tab.go", &json!({ "tab": kjv.0, "text": "Gen 1:1" }));
        kjv
    }

    /// SEARCH-1: KJV at Genesis 1:1, Search in a Panel beside it, a phrase searched.
    fn search_side_panel(s: &mut Shell) -> obs_engine::TabId {
        open_kjv(s);
        let tab = open_search(s, json!({ "split": true }));
        s.run(
            "search.run",
            &json!({ "tab": tab.0, "text": "\"the earth was without form\"" }),
        );
        tab
    }

    /// SEARCH-2: `strong:G26` over KJV and TAGNT in the Analysis view, the Search Tab in
    /// KJV's Panel (`centre`) or a Panel beside it.
    fn search_analysis(s: &mut Shell, centre: bool) -> obs_engine::TabId {
        let kjv = open_kjv(s);
        let params = if centre {
            let panel = s.session().workspace.panel_of(kjv).expect("KJV's Panel");
            json!({ "panel": panel.0 })
        } else {
            json!({ "split": true })
        };
        let tab = open_search(s, params);
        s.run(
            "search.run",
            &json!({ "tab": tab.0, "text": "strong:G26", "bibles": "kjv-strongs,tagnt-love" }),
        );
        s.run("search.view", &json!({ "tab": tab.0, "value": "analysis" }));
        tab
    }

    fn search_analysis_centre(s: &mut Shell) -> obs_engine::TabId {
        search_analysis(s, true)
    }

    fn search_analysis_side(s: &mut Shell) -> obs_engine::TabId {
        search_analysis(s, false)
    }

    /// The Search Tab alone, nothing searched: its empty state.
    fn search_alone(s: &mut Shell) -> obs_engine::TabId {
        open_search(s, json!({}))
    }

    /// The Search Tab alone, having searched for "God" (the egui gallery's `search`).
    fn search_god(s: &mut Shell) -> obs_engine::TabId {
        let tab = open_search(s, json!({}));
        s.run("search.run", &json!({ "tab": tab.0, "text": "God" }));
        tab
    }

    fn search_nothing(s: &mut Shell) -> obs_engine::TabId {
        let tab = open_search(s, json!({}));
        s.run("search.run", &json!({ "tab": tab.0, "text": "xyzzy" }));
        tab
    }

    fn search_unknown_book(s: &mut Shell) -> obs_engine::TabId {
        let tab = open_search(s, json!({}));
        s.run(
            "search.run",
            &json!({ "tab": tab.0, "text": "love", "scope": "Foo 3" }),
        );
        tab
    }

    fn search_grid(s: &mut Shell) -> obs_engine::TabId {
        let tab = search_god(s);
        s.run("search.view", &json!({ "tab": tab.0, "value": "grid" }));
        tab
    }

    fn search_chart(s: &mut Shell) -> obs_engine::TabId {
        let tab = search_god(s);
        s.run("search.view", &json!({ "tab": tab.0, "value": "chart" }));
        tab
    }

    fn search_saved(s: &mut Shell) -> obs_engine::TabId {
        let tab = search_god(s);
        s.run("search.save", &json!({ "tab": tab.0, "name": "Creation" }));
        tab
    }

    fn search_library(s: &mut Shell) -> obs_engine::TabId {
        let tab = open_search(s, json!({}));
        s.run("search.mode", &json!({ "tab": tab.0, "value": "library" }));
        s.run("search.run", &json!({ "tab": tab.0, "text": "God" }));
        tab
    }

    /// A Search Tool surface: the fixtures' Session with its Search indexes built (into
    /// `cache`, kept between captures), `setup` run, every job and layout settled, `clicks`
    /// made; one capture.
    fn shoot_search(
        setup: SearchSetup,
        clicks: SearchClicks,
        cache: &std::path::Path,
    ) -> RgbaImage {
        let mut cx = context();
        let (mut session, lab) = scene_session("render-search");
        session.set_search_cache_dir(cache.to_path_buf());
        session.refresh_search_indexes();
        let (handle, shell) = cx
            .update(|cx| {
                let bounds = window_bounds(None);
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.focus = false;
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .unwrap_or_else(|e| panic!("the window did not open: {e}"));
        let pump = |cx: &mut HeadlessAppContext| {
            cx.update(|cx| shell.update(cx, |s, _| while s.session().jobs().pump(16) > 0 {}));
        };
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        // The indexes first, as the app builds them at launch.
        pump(&mut cx);
        let tab = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                shell.update(cx, |s, cx| {
                    apply_look(s, "light");
                    assert!(
                        s.run("view.reduce_motion", &json!({ "on": true }))
                            .is_some()
                    );
                    let tab = setup(s);
                    cx.notify();
                    tab
                })
            })
            .unwrap_or_else(|e| panic!("{e}"));
        let settle = |cx: &mut HeadlessAppContext| {
            for _ in 0..400 {
                pump(cx);
                let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
                let busy = cx.update(|cx| {
                    let sh = shell.read(cx);
                    let s = sh.session();
                    let list = sh
                        .search_tool(tab)
                        .is_some_and(|t| t.read(cx).list.has_pending());
                    let panes = s
                        .workspace
                        .tabs()
                        .filter_map(|t| sh.pane(t.id))
                        .any(|p| p.read(cx).view().has_pending());
                    let analysis = s.search_tab(tab).is_some_and(|t| t.analysis_running());
                    s.search.is_building()
                        || s.bible_search_running()
                        || s.bible_search.is_reading_ahead()
                        || list
                        || panes
                        || analysis
                });
                if !busy {
                    // A frame more for what the last one laid out.
                    let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("the Search surface never settled");
        };
        settle(&mut cx);
        // Analysis cells and snippets laid out by the workers between frames.
        for _ in 0..20 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        settle(&mut cx);
        past_flash(&mut cx, handle);
        for click in clicks {
            let (right, label) = match click.strip_prefix("right:") {
                Some(l) => (true, l),
                None => (false, *click),
            };
            cx.update_window(handle, |_, window, cx| {
                window.frame(cx);
                let at = window
                    .elements()
                    .into_iter()
                    .filter(|e| e.label() == Some(label) && e.visible())
                    .max_by(|a, b| {
                        f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
                    })
                    .unwrap_or_else(|| panic!("{label:?} is not drawn"))
                    .bounds()
                    .center();
                window.pointer_move(at, cx);
                let button = if right {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
                window.dispatch_event(
                    MouseDownEvent {
                        button,
                        position: at,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }
                    .to_platform_input(),
                    cx,
                );
                window.dispatch_event(
                    MouseUpEvent {
                        button,
                        position: at,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .to_platform_input(),
                    cx,
                );
                window.frame(cx);
            })
            .unwrap_or_else(|e| panic!("{e}"));
        }
        // The pointer away, so no tooltip or hover shows.
        let _ = cx.update_window(handle, |_, window, cx| {
            window.pointer_move(point(px(1.0), px(1.0)), cx);
        });
        let image = capture(&mut cx, handle, &shell);
        close(cx, shell, lab);
        image
    }

    /// The in-text extras and a Resource Tab's states drawn (#383), beside the egui gallery's
    /// frames of the same names: golden name and what is done first.
    const EXTRAS: [(&str, Setup); 6] = [
        ("footnote-popover-light-2x", footnote_popover),
        ("the-jump-flash-over-several-lines-light-2x", jump_flash),
        ("contents-empty-light-2x", contents_empty),
        ("contents-loading-light-2x", contents_loading),
        (
            "resource-nothing-to-read-light-2x",
            resource_nothing_to_read,
        ),
        ("resource-error-light-2x", resource_error),
    ];

    /// Open Resource `id` in a Panel of its own, at `reference` if any, the Contents pane open
    /// if `contents`: its Tab.
    fn open_resource(
        cx: &mut HeadlessAppContext,
        shell: &Entity<Shell>,
        id: &str,
        reference: Option<&str>,
        contents: bool,
    ) -> obs_engine::TabId {
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let tab = s
                    .run("resource.open", &json!({ "id": id, "split": true }))
                    .and_then(|v| v["tab"].as_u64())
                    .unwrap_or_else(|| panic!("{id} did not open"));
                if let Some(reference) = reference {
                    assert!(
                        s.run("tab.go", &json!({ "tab": tab, "text": reference }))
                            .is_some()
                    );
                }
                if contents {
                    assert!(
                        s.run("tab.contents", &json!({ "tab": tab, "on": true }))
                            .is_some()
                    );
                }
                cx.notify();
                obs_engine::TabId(tab)
            })
        })
    }

    /// Frames until every pane's blocks are laid out and no Contents is being built (unless
    /// held), with time for the workers between them.
    fn settle_panes(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        for _ in 0..200 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            cx.run_until_parked();
            let busy = cx.update(|cx| {
                let s = shell.read(cx);
                let held = s.contents_panes().cache.hold;
                (s.contents_panes().cache.is_building() && !held)
                    || s.session().workspace.tabs().any(|t| {
                        s.pane(t.id)
                            .is_some_and(|p| p.read(cx).view().has_pending())
                    })
            });
            if !busy {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Past the jump flash of a Tab just put at its reference (the egui gallery's frames come
    /// later than it): the executor's clock moved on, and the frame that shows it.
    fn past_flash(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
        cx.advance_clock(std::time::Duration::from_secs_f64(
            obs_reading::reading_tokens::motion::FLASH,
        ));
        cx.run_until_parked();
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
    }

    /// The BSB at Genesis 1:1 with the pointer on its Footnote's marker, past Word Info's
    /// dwell: the popover shown on hover, its note laid out.
    fn footnote_popover(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        let tab = open_resource(cx, shell, "bsb", Some("Gen 1:1"), false);
        settle_panes(cx, handle, shell);
        past_flash(cx, handle);
        let at = cx.update(|cx| {
            let pane = shell.read(cx).pane(tab).expect("a reading pane").read(cx);
            (pane.footnote_markers().iter())
                .find(|m| m.kind == obs_model::NoteKind::Footnote)
                .map(|m| m.rect.center())
                .expect("a Footnote's marker on screen")
        });
        cx.update_window(handle, |_, window, cx| window.pointer_move(at, cx))
            .unwrap_or_else(|e| panic!("{e}"));
        cx.advance_clock(
            obs_ui_gpui::word_info::HOVER_DWELL + std::time::Duration::from_millis(20),
        );
        cx.run_until_parked();
        frames_until(cx, handle, |_| {
            obs_ui_gpui::reading::observed::snippets()
                .iter()
                .any(|t| t.starts_with("Cited in 2 Corinthians"))
        });
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
    }

    /// The BSB jumped from Genesis 1:1 to 1:2: the flash on its Verse, at full strength
    /// (motion is reduced, and the executor's clock stands still between frames).
    fn jump_flash(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        let tab = open_resource(cx, shell, "bsb", Some("Gen 1:1"), false);
        settle_panes(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[("tab.go", json!({ "tab": tab.0, "text": "Gen 1:2" }))],
        );
        settle_panes(cx, handle, shell);
    }

    /// TIPNR (no text) with its Contents pane open: it has none to list.
    fn contents_empty(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        open_resource(cx, shell, "tipnr", None, true);
        settle_panes(cx, handle, shell);
    }

    /// The KJV with its Contents pane open while its Contents is still being built.
    fn contents_loading(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        cx.update(|cx| shell.update(cx, |s, _| s.hold_contents(true)));
        open_resource(cx, shell, "kjv-strongs", Some("Gen 1:1"), true);
        settle_panes(cx, handle, shell);
        past_flash(cx, handle);
    }

    /// TIPNR in a Resource Tab: no text to read, and where its data shows.
    fn resource_nothing_to_read(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        open_resource(cx, shell, "tipnr", None, false);
        settle_panes(cx, handle, shell);
    }

    /// Matthew Henry's Commentary with its file gone: it could not be opened.
    fn resource_error(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        let path = cx.update(|cx| {
            let s = shell.read(cx);
            s.session().library.get("mhc").expect("mhc").path.clone()
        });
        std::fs::rename(&path, path.with_extension("obr-away")).unwrap_or_else(|e| panic!("{e}"));
        open_resource(cx, shell, "mhc", None, false);
        settle_panes(cx, handle, shell);
    }

    /// How a surface of #397 is set up: engine commands run on the Shell (KJV opened at
    /// Genesis 1:1 first, as the egui gallery's launch has it).
    type ToolSetup = fn(&mut Shell);

    /// The Favorites, History, Reading plans, User guide and Back up & restore surfaces drawn
    /// (#397), beside the egui gallery frames of the same name
    /// (`docs/previews/gallery/<name>-light-*.png`): golden name, setup, clicks (by accessible
    /// name, lowest first match; `right:` right-clicks). Report a problem has none, as in the
    /// egui gallery: it shows the operating system and the log.
    const TOOL_SURFACES: [(&str, ToolSetup, SearchClicks); 9] = [
        ("tab-favorites-light-2x", favorites_one, &[]),
        ("favorites-empty-light-2x", favorites_none, &[]),
        (
            "favorite-menu-move-to-folder-light-2x",
            favorites_in_a_folder,
            &["right:Genesis 1:1 · KJV", "Move to folder"],
        ),
        (
            "tab-menu-add-to-favorites-folder-light-2x",
            kjv_alone,
            &["More for KJV", "Add to Favorites folder"],
        ),
        ("tab-history-light-2x", history_visited, &[]),
        ("history-empty-light-2x", history_none, &[]),
        ("tab-reading-plans-light-2x", reading_plan_started, &[]),
        (
            "reading-plan-bible-chooser-light-2x",
            reading_plans_new,
            &["Bible: First Bible (in your Preferred order)"],
        ),
        ("tab-user-guide-light-2x", user_guide, &[]),
    ];

    /// #397's surfaces in the Dark and High contrast Looks (a Look chosen in Settings, #396,
    /// applies to them), beside the egui gallery's Dark frames of the same name (no High
    /// contrast frames there).
    const LOOK_TOOL_SURFACES: [(&str, ToolSetup, SearchClicks); 4] = [
        ("tab-favorites-dark-2x", favorites_one_dark, &[]),
        ("tab-reading-plans-dark-2x", reading_plan_started_dark, &[]),
        ("tab-user-guide-dark-2x", user_guide_dark, &[]),
        (
            "tab-user-guide-high-contrast-2x",
            user_guide_high_contrast,
            &[],
        ),
    ];

    /// The Look `theme` (a `view.theme` id) made current, in a [`ToolSetup`].
    fn look(s: &mut Shell, theme: &str) {
        apply_look(s, theme);
    }

    fn favorites_one_dark(s: &mut Shell) {
        look(s, "dark");
        favorites_one(s);
    }

    fn reading_plan_started_dark(s: &mut Shell) {
        look(s, "dark");
        reading_plan_started(s);
    }

    fn user_guide_dark(s: &mut Shell) {
        look(s, "dark");
        user_guide(s);
    }

    fn user_guide_high_contrast(s: &mut Shell) {
        look(s, "high_contrast_light");
        user_guide(s);
    }

    /// Back up & restore, beside the egui gallery's `tab-back-up-restore`.
    const BACKUP_SURFACE: (&str, ToolSetup, SearchClicks) =
        ("tab-back-up-restore-light-2x", backups, &[]);

    /// The Notes Tool's surfaces (#395), beside the egui gallery frames of the same name: the
    /// KJV at Genesis 1:1 and the Notes Tool beside it with a Note on Genesis 1:1 (the egui
    /// gallery's `a_note`), its menus and dialog, its empty state, in a narrow Panel, a card
    /// being edited, and in the Dark and High contrast Looks.
    const NOTES_SURFACES: [(&str, ToolSetup, SearchClicks); 13] = [
        ("tab-notes-light-2x", notes_one, &[]),
        ("notes-empty-light-2x", notes_none, &[]),
        ("notes-in-a-side-panel-light-2x", notes_side_panel, &[]),
        ("notebook-menu-light-2x", notes_one, &["right:My Notebook"]),
        (
            "note-card-menu-move-to-notebook-light-2x",
            notes_alone_with_study,
            &["Note menu", "Move to Notebook"],
        ),
        (
            "highlight-card-menu-highlight-style-light-2x",
            notes_alone_with_highlight,
            &["Note menu", "Highlight style"],
        ),
        ("notes-export-menu-light-2x", notes_one, &["Export…"]),
        (
            "delete-notebook-light-2x",
            notes_in_study,
            &["right:Study", "Delete…"],
        ),
        (
            "notes-card-editing-light-2x",
            notes_one,
            &["Edit the Note on Genesis 1:1"],
        ),
        ("notes-needs-attention-light-2x", notes_needs_attention, &[]),
        ("tab-notes-dark-2x", notes_one_dark, &[]),
        ("tab-notes-high-contrast-2x", notes_one_high_contrast, &[]),
        (
            "search-notebook-chooser-light-2x",
            search_notes_mode,
            &["Notebook: All Notebooks"],
        ),
    ];

    /// The egui gallery's `a_note`: a Note on Genesis 1:1.
    fn a_note(s: &mut Shell) {
        s.run(
            "annotation.note",
            &json!({ "passage": "Gen 1:1", "body": "**Beginnings**: before all things." }),
        )
        .expect("a Note");
    }

    fn notes_one(s: &mut Shell) {
        open_kjv(s);
        a_note(s);
        split(s, "tool.notes");
    }

    fn notes_none(s: &mut Shell) {
        open_kjv(s);
        split(s, "tool.notes");
    }

    /// The Notes Tool in a third of the window: the KJV, the BSB and Notes side by side.
    fn notes_side_panel(s: &mut Shell) {
        open_kjv(s);
        a_note(s);
        assert!(
            s.run("resource.open", &json!({ "id": "bsb", "split": true }))
                .is_some()
        );
        split(s, "tool.notes");
    }

    /// The Notes Tab alone in the window (the egui gallery's `notes_alone`).
    fn notes_alone(s: &mut Shell) {
        split(s, "tool.notes");
        let notes = s.session().workspace.focused().expect("Notes");
        let others: Vec<obs_engine::TabId> = (s.session().workspace.tabs())
            .filter(|t| t.id != notes)
            .map(|t| t.id)
            .collect();
        for t in others {
            s.run("tab.close", &json!({ "tab": t.0 }));
        }
    }

    fn notes_alone_with_study(s: &mut Shell) {
        open_kjv(s);
        s.run("notebook.create", &json!({ "name": "Study" }));
        a_note(s);
        notes_alone(s);
    }

    /// "beginning" in Genesis 1:1 highlighted in the palette's first style (the egui gallery's
    /// `highlight_a_word`), the Notes Tab alone.
    fn notes_alone_with_highlight(s: &mut Shell) {
        open_kjv(s);
        let (doc, _) = obs_ui_gpui::reading::open_doc(s.session(), "kjv-strongs").expect("KJV");
        let (unit, byte) = doc
            .verse_position(obs_scripture::Verse::new(
                obs_scripture::Book::Genesis,
                1,
                1,
            ))
            .expect("Gen 1:1");
        let text = &doc.units[unit].text;
        let at = byte + text[byte..].find("beginning").expect("beginning");
        s.run(
            "annotation.highlight",
            &json!({
                "resource": "kjv-strongs",
                "start_unit": doc.units[unit].id.as_str(),
                "start": at,
                "end": at + "beginning".len(),
                "revision": doc.manifest.content_hash,
                "style": "yellow",
            }),
        )
        .expect("a Highlight");
        notes_alone(s);
    }

    /// A Note in the Notebook Study, the Notes Tool beside the KJV.
    fn notes_in_study(s: &mut Shell) {
        open_kjv(s);
        let study = s
            .run("notebook.create", &json!({ "name": "Study" }))
            .expect("Study")["id"]
            .as_str()
            .unwrap()
            .to_string();
        s.run(
            "annotation.note",
            &json!({ "passage": "Gen 1:1", "body": "Beginnings", "notebook": study }),
        );
        split(s, "tool.notes");
    }

    /// An Orphaned Highlight (its text not found in the KJV after it changed), listed under
    /// Needs attention with Re-attach here.
    fn notes_needs_attention(s: &mut Shell) {
        open_kjv(s);
        let (doc, _) = obs_ui_gpui::reading::open_doc(s.session(), "kjv-strongs").expect("KJV");
        let (unit, byte) = doc
            .verse_position(obs_scripture::Verse::new(
                obs_scripture::Book::Genesis,
                1,
                1,
            ))
            .expect("Gen 1:1");
        let session = s.session_mut();
        let notebook = session.default_notebook().expect("a Notebook").id;
        let gone = obs_engine::Annotation {
            id: "01a1bfdb-0000-7000-8000-000000000001".into(),
            notebook_id: notebook,
            content: obs_engine::Content::Highlight {
                style: "yellow".into(),
            },
            anchor: Some(obs_engine::Anchor::TextRange {
                range: obs_engine::TextRange {
                    resource_id: "kjv-strongs".into(),
                    unit: doc.units[unit].id.clone(),
                    start: byte as u32,
                    end: byte as u32 + 14,
                    quote: "vanished words".into(),
                    prefix: String::new(),
                    suffix: String::new(),
                    content_hash: "sha256:an-older-revision".into(),
                    native_ref: None,
                    whole_verses: false,
                    orphaned: true,
                    checked_hash: None,
                },
            }),
            created_at: 1,
            modified_at: 1,
        };
        session
            .user
            .as_ref()
            .expect("the User database")
            .apply_changes(&[obs_engine::Change::insert(obs_engine::Row::Annotation(
                gone,
            ))])
            .expect("an Orphaned annotation");
        split(s, "tool.notes");
        s.run("notes.notebook", &json!({ "value": "attention" }));
    }

    fn notes_one_dark(s: &mut Shell) {
        look(s, "dark");
        notes_one(s);
    }

    fn notes_one_high_contrast(s: &mut Shell) {
        look(s, "high_contrast_light");
        notes_one(s);
    }

    /// The Search Tool in Notes mode beside the KJV, with a Note (the egui gallery's "Search,
    /// Notebook chooser").
    fn search_notes_mode(s: &mut Shell) {
        open_kjv(s);
        a_note(s);
        let tab = s
            .run("tool.search", &json!({ "split": true }))
            .and_then(|v| v["tab"].as_u64())
            .expect("Search");
        s.run("search.mode", &json!({ "tab": tab, "value": "notes" }));
    }

    /// The popup Note editor, the Move Note box and Copy verses (#395), over the KJV at
    /// Genesis 1:1, beside the egui gallery frames of the same name.
    const NOTE_WINDOW_SURFACES: [Surface; 5] = [
        (
            "note-editor-light-2x",
            &[("kjv-strongs", "Gen 1:1")],
            note_editor,
        ),
        (
            "note-editor-notebook-chooser-light-2x",
            &[("kjv-strongs", "Gen 1:1")],
            note_editor_notebook_chooser,
        ),
        (
            "move-note-light-2x",
            &[("kjv-strongs", "Gen 1:1")],
            move_note,
        ),
        (
            "copy-verses-light-2x",
            &[("kjv-strongs", "Gen 1:1")],
            copy_verses,
        ),
        (
            "copy-verses-preset-chooser-light-2x",
            &[("kjv-strongs", "Gen 1:1")],
            copy_verses_preset_chooser,
        ),
    ];

    /// "beginning" selected, Note on the selection toolbar, a line typed (the egui gallery's
    /// `note_editor`).
    fn note_editor(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        selection_toolbar(cx, handle, shell, panes);
        click_named(cx, handle, "Note");
        cx.update_window(handle, |_, window, cx| {
            window.type_text("In the beginning: before all things.", cx);
            window.frame(cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let _ = frame(cx, handle);
    }

    fn note_editor_notebook_chooser(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        note_editor(cx, handle, shell, panes);
        click_named(cx, handle, "Notebook: My Notebook");
    }

    /// The Move Note box: a Note on Genesis 1:1 onto Genesis 1:2 (the egui gallery's).
    fn move_note(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        _: &[Entity<ReadingPane>],
    ) {
        let kjv = cx.update(|cx| shell.read(cx).session().workspace.focused().expect("KJV"));
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.confirm_reanchor(
                    "n".into(),
                    "Genesis 1:1 (KJV)".into(),
                    kjv,
                    json!({}),
                    "Genesis 1:2 (KJV)".into(),
                );
                cx.notify();
            })
        });
        let _ = frame(cx, handle);
    }

    /// Edit → Copy verses… at the KJV's Genesis 1:1, its preview laid out.
    fn copy_verses(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        _: &[Entity<ReadingPane>],
    ) {
        run_all(
            cx,
            shell,
            &[("tool.copy_verses", json!({ "passages": "Gen 1:1-3" }))],
        );
        frames_until(cx, handle, |cx| {
            cx.update(|cx| {
                shell
                    .read(cx)
                    .copy_window()
                    .is_some_and(|w| !w.read(cx).has_pending())
            })
        });
        let _ = frame(cx, handle);
    }

    fn copy_verses_preset_chooser(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        panes: &[Entity<ReadingPane>],
    ) {
        copy_verses(cx, handle, shell, panes);
        click_named(cx, handle, "Preset: Custom");
    }

    fn split(s: &mut Shell, id: &str) {
        assert!(s.run(id, &json!({ "split": true })).is_some(), "{id}");
    }

    fn kjv_alone(s: &mut Shell) {
        open_kjv(s);
    }

    fn favorites_one(s: &mut Shell) {
        let kjv = open_kjv(s);
        s.run("favorite.add", &json!({ "tab": kjv.0 }));
        split(s, "tool.favorites");
    }

    fn favorites_none(s: &mut Shell) {
        open_kjv(s);
        split(s, "tool.favorites");
    }

    fn favorites_in_a_folder(s: &mut Shell) {
        let kjv = open_kjv(s);
        s.run(
            "favorite.add",
            &json!({ "tab": kjv.0, "folder": "Sermons" }),
        );
        split(s, "tool.favorites");
    }

    fn history_visited(s: &mut Shell) {
        let kjv = open_kjv(s);
        for place in ["Gen 1:2", "Gen 1:3"] {
            s.run("tab.go", &json!({ "tab": kjv.0, "text": place }));
            s.session_mut().record_history();
        }
        split(s, "tool.history");
    }

    fn history_none(s: &mut Shell) {
        open_kjv(s);
        s.run("history.clear", &json!({}));
        split(s, "tool.history");
    }

    fn reading_plan_started(s: &mut Shell) {
        open_kjv(s);
        s.run(
            "reading_plan.create",
            &json!({ "template": "bible-canonical" }),
        );
        split(s, "tool.reading_plans");
    }

    fn reading_plans_new(s: &mut Shell) {
        open_kjv(s);
        split(s, "tool.reading_plans");
    }

    fn user_guide(s: &mut Shell) {
        open_kjv(s);
        assert!(s.run("help.user_guide", &json!({})).is_some());
    }

    /// With no kept Backup: one taken at this run's launch is dated today, which no golden
    /// can show.
    fn backups(s: &mut Shell) {
        open_kjv(s);
        for b in s.session().kept_backups() {
            std::fs::remove_file(&b.path).expect("a kept Backup removed");
        }
        split(s, "data.backups");
    }

    /// A #397 surface: the fixtures' Session, `setup` run, its panes, the User guide's lines
    /// and its screenshots settled, `clicks` made; one capture.
    fn shoot_tool(setup: ToolSetup, clicks: SearchClicks) -> RgbaImage {
        let mut cx = context();
        let (handle, shell, lab) = open(&mut cx, "light");
        run_all(
            &mut cx,
            &shell,
            &[("view.reduce_motion", json!({ "on": true }))],
        );
        let _ = frame(&mut cx, handle);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                setup(s);
                cx.notify();
            })
        });
        let settle = |cx: &mut HeadlessAppContext| {
            for _ in 0..400 {
                let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
                let busy = cx.update(|cx| {
                    let sh = shell.read(cx);
                    let s = sh.session();
                    let panes = (s.workspace.tabs())
                        .filter_map(|t| sh.pane(t.id))
                        .any(|p| p.read(cx).view().has_pending());
                    let guide = (s.workspace.tabs())
                        .filter_map(|t| sh.tool_view(t.id).cloned())
                        .filter_map(|v| v.downcast::<obs_ui_gpui::user_guide::GuideView>().ok())
                        .any(|g| g.read(cx).has_pending());
                    // The Notes Tool's lines (#395).
                    let notes = sh.notes_view().is_some_and(|v| v.read(cx).has_pending());
                    panes || guide || notes
                });
                if !busy {
                    let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("the surface never settled");
        };
        settle(&mut cx);
        // Screenshots are decoded off the UI thread: their tasks are run, a few frames on.
        for _ in 0..20 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
            std::thread::sleep(std::time::Duration::from_millis(5));
            cx.run_until_parked();
        }
        settle(&mut cx);
        for click in clicks {
            let (right, label) = match click.strip_prefix("right:") {
                Some(l) => (true, l),
                None => (false, *click),
            };
            cx.update_window(handle, |_, window, cx| {
                window.frame(cx);
                let at = window
                    .elements()
                    .into_iter()
                    .filter(|e| e.label() == Some(label) && e.visible())
                    .max_by(|a, b| {
                        f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
                    })
                    .unwrap_or_else(|| panic!("{label:?} is not drawn"))
                    .bounds()
                    .center();
                window.pointer_move(at, cx);
                let button = if right {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
                window.dispatch_event(
                    MouseDownEvent {
                        button,
                        position: at,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }
                    .to_platform_input(),
                    cx,
                );
                window.dispatch_event(
                    MouseUpEvent {
                        button,
                        position: at,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .to_platform_input(),
                    cx,
                );
                window.frame(cx);
            })
            .unwrap_or_else(|e| panic!("{e}"));
        }
        // The pointer away, so no tooltip or hover shows.
        let _ = cx.update_window(handle, |_, window, cx| {
            window.pointer_move(point(px(1.0), px(1.0)), cx);
        });
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        let image = capture(&mut cx, handle, &shell);
        close(cx, shell, lab);
        image
    }

    /// How a Text Comparison surface (#393) is set up: what is done to the window first.
    type ComparisonSetup = fn(&mut HeadlessAppContext, AnyWindowHandle, &Entity<Shell>);

    /// The library a Text Comparison surface is drawn over.
    #[derive(Clone, Copy)]
    enum ComparisonLibrary {
        /// The fixtures' Session.
        Fixtures,
        /// The front page's Bibles alone (KJV, WEB and TAHOT).
        FrontPage,
        /// The fixtures, the Bibles with Matthew 3:13-14 and the BSB's Parallel passages (the
        /// egui narrow Panels' `comparison_from_parallels`).
        Parallels,
    }

    /// The Text Comparison surfaces drawn (#393), beside the egui gallery's
    /// `tab-text-comparison`, `text-comparison-add-a-bible`, `text-comparison-error`,
    /// `front-page-text-comparison` and `text-comparison-beside-a-passage-guide`; with its empty
    /// state, its Find bar, and the Tab in the Dark and High contrast Looks: golden name, the
    /// window's size (the default when `None`), the Look, its library, what is done first, and
    /// the clicks then made (by accessible name).
    type ComparisonSurface = (
        &'static str,
        Option<(f32, f32)>,
        &'static str,
        ComparisonLibrary,
        ComparisonSetup,
        SearchClicks,
    );

    const COMPARISON: [ComparisonSurface; 9] = [
        (
            "tab-text-comparison-light-2x",
            None,
            "light",
            ComparisonLibrary::Fixtures,
            comparison_beside_kjv,
            &[],
        ),
        (
            "text-comparison-add-a-bible-light-2x",
            None,
            "light",
            ComparisonLibrary::Fixtures,
            comparison_beside_kjv,
            &["+ Bible"],
        ),
        (
            "text-comparison-error-light-2x",
            None,
            "light",
            ComparisonLibrary::Fixtures,
            comparison_kjv_unreadable,
            &[],
        ),
        (
            "front-page-text-comparison-light-2x",
            Some((1000.0, 625.0)),
            "light",
            ComparisonLibrary::FrontPage,
            comparison_alone,
            &[],
        ),
        (
            "text-comparison-empty-light-2x",
            None,
            "light",
            ComparisonLibrary::Fixtures,
            comparison_nowhere,
            &[],
        ),
        (
            "text-comparison-find-light-2x",
            None,
            "light",
            ComparisonLibrary::Fixtures,
            comparison_find,
            &[],
        ),
        (
            "tab-text-comparison-dark-2x",
            None,
            "dark",
            ComparisonLibrary::Fixtures,
            comparison_beside_kjv,
            &[],
        ),
        (
            "tab-text-comparison-high-contrast-2x",
            None,
            "high_contrast_light",
            ComparisonLibrary::Fixtures,
            comparison_beside_kjv,
            &[],
        ),
        (
            "text-comparison-beside-a-passage-guide-light-2x",
            None,
            "light",
            ComparisonLibrary::Parallels,
            comparison_from_parallels,
            &[],
        ),
    ];

    /// The front page's Bibles: the KJV and the WEB of the formats' USFM excerpts and TAHOT
    /// (the egui front page's library, its Bibles).
    fn front_page_bibles() -> Vec<obs_model::Resource> {
        let assets =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../formats/tests/assets");
        let read = |p: &str| {
            std::fs::read_to_string(assets.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"))
        };
        let usfm = |id: &str, title: &str, abbreviation: &str, dir: &str| {
            let mut import = obs_formats::UsfmImport::new(obs_formats::UsfmOptions {
                resource_id: id.into(),
                title: title.into(),
                abbreviation: abbreviation.into(),
                language: "en".into(),
                source_file: dir.into(),
                tool_version: "test".into(),
                ..Default::default()
            });
            import
                .add_book("GEN.usfm", read(&format!("usfm/{dir}/GEN.usfm")))
                .unwrap_or_else(|e| panic!("{dir}: {e}"));
            let mut bible = import.finish().unwrap_or_else(|e| panic!("{e}")).0;
            bible.manifest.license = "LicenseRef-PublicDomain".into();
            bible
        };
        let mut import = obs_formats::StepbibleImport::new(obs_formats::StepbibleOptions {
            text: obs_formats::StepbibleText::Tahot,
            resource_id: "tahot".into(),
            title: "Hebrew Old Testament (STEPBible TAHOT)".into(),
            abbreviation: "TAHOT".into(),
            source_file: "tahot-gen-deu.txt".into(),
            tool_version: "test".into(),
            ..Default::default()
        });
        import.add_file("tahot-gen-deu.txt", read("stepbible/tahot-gen-deu.txt"));
        let mut tahot = import.finish().unwrap_or_else(|e| panic!("{e}")).0;
        tahot.manifest.license = "CC-BY-4.0".into();
        vec![
            usfm(
                "kjv-strongs",
                "King James Version with Strong's Numbers",
                "KJV",
                "kjv2006",
            ),
            usfm("web", "World English Bible", "WEB", "web"),
            tahot,
        ]
    }

    /// The egui gallery's Tab surface: the default layout (the KJV at Genesis 1:1, the Library
    /// and Word Info), and a Text Comparison at Genesis 1:1 split beside the KJV.
    fn comparison_beside_kjv(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        default_layout(cx, handle, shell);
        focus_kind(
            cx,
            shell,
            obs_engine::TabKind::Resource("kjv-strongs".into()),
        );
        run_all(
            cx,
            shell,
            &[(
                "tool.text_comparison",
                json!({ "passage": "Gen 1:1", "split": true }),
            )],
        );
    }

    /// The KJV's file gone after the default layout read it, and the KJV let go as on Removed:
    /// a Text Comparison at Genesis 1:1 cannot open it (the egui pane state "Text Comparison:
    /// error", which takes the KJV out of the Shell's `docs`).
    fn comparison_kjv_unreadable(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        default_layout(cx, handle, shell);
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        let path = cx.update(|cx| {
            let s = shell.read(cx);
            s.session()
                .library
                .get("kjv-strongs")
                .expect("kjv-strongs")
                .path
                .clone()
        });
        std::fs::rename(&path, path.with_extension("obr-away")).unwrap_or_else(|e| panic!("{e}"));
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                (s.session_mut().workspace)
                    .push_effect(obs_engine::Effect::Removed("kjv-strongs".into()));
                cx.notify();
            })
        });
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        run_all(
            cx,
            shell,
            &[(
                "tool.text_comparison",
                json!({ "passage": "Gen 1:1", "split": true }),
            )],
        );
    }

    /// The front page's (the egui `alone`): a Text Comparison of Genesis 1:1-3 split beside
    /// the KJV of the default layout, then alone in the window.
    fn comparison_alone(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        default_layout(cx, handle, shell);
        focus_kind(
            cx,
            shell,
            obs_engine::TabKind::Resource("kjv-strongs".into()),
        );
        run_all(
            cx,
            shell,
            &[(
                "tool.text_comparison",
                json!({ "passage": "Gen 1:1-3", "split": true }),
            )],
        );
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let ws = &s.session().workspace;
                let keep = ws.focused().expect("the Text Comparison");
                let others: Vec<u64> = ws.tabs().filter(|t| t.id != keep).map(|t| t.id.0).collect();
                for t in others {
                    s.run("tab.close", &json!({ "tab": t }));
                }
                s.session_mut().workspace.focus(keep);
                cx.notify();
            })
        });
    }

    /// The egui narrow Panels' `comparison_from_parallels`: the default layout, a Passage
    /// Guide at Mark 1:9-11 where it opens (beside the KJV), its Commentaries and
    /// Cross-references folded away, then a click on "Matt 3:13-17" under Parallel passages,
    /// which opens the Text Comparison in a Panel beside the Guide.
    fn comparison_from_parallels(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        default_layout(cx, handle, shell);
        run_all(
            cx,
            shell,
            &[("guide.passage_guide", json!({ "passage": "Mark 1:9-11" }))],
        );
        for section in ["commentaries", "cross_references"] {
            run_all(
                cx,
                shell,
                &[(
                    "guide.collapse_section",
                    json!({ "guide": "passage_guide", "section": section, "collapsed": true }),
                )],
            );
        }
        let link = (0..600)
            .find_map(|_| {
                cx.update(|cx| shell.read(cx).session().jobs().pump(16));
                cx.update_window(handle, |_, window, cx| {
                    window.frame(cx);
                    gpui_base::test_support::texts(window)
                        .into_iter()
                        .find(|t| t.visible() && t.text() == "Matt 3:13-17")
                        .map(|t| t.bounds().center())
                })
                .unwrap_or_else(|e| panic!("{e}"))
            })
            .expect("the Parallel passages");
        cx.update_window(handle, |_, window, cx| {
            window.pointer_move(link, cx);
            window.pointer_down(link, cx);
            window.pointer_up(link, cx);
            window.frame(cx);
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// A Text Comparison with nowhere to compare: what to do.
    fn comparison_nowhere(cx: &mut HeadlessAppContext, _: AnyWindowHandle, shell: &Entity<Shell>) {
        run_all(cx, shell, &[("tool.text_comparison", json!({}))]);
    }

    /// The Tab surface with its Find bar finding "God" (the current match the first).
    fn comparison_find(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
    ) {
        comparison_beside_kjv(cx, handle, shell);
        let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        let tab = cx.update(|cx| {
            let s = shell.read(cx);
            s.session()
                .workspace
                .tabs()
                .find(|t| t.kind == obs_engine::TabKind::Tool(obs_engine::Tool::TextComparison))
                .map(|t| t.id)
                .expect("the Text Comparison")
        });
        run_all(
            cx,
            shell,
            &[("tab.find", json!({ "tab": tab.0, "text": "God" }))],
        );
    }

    /// A Text Comparison surface (#393): the fixtures' Session (or the front page's Bibles
    /// alone) in `look`, `window`'s size, `setup` done, the panes and rows laid out and the
    /// Find bar's worker done, `clicks` made; one capture.
    fn shoot_comparison(
        window: Option<(f32, f32)>,
        look: &str,
        library: ComparisonLibrary,
        setup: ComparisonSetup,
        clicks: SearchClicks,
    ) -> RgbaImage {
        let mut cx = context();
        let (mut session, lab) = scene_session("render-compare");
        match library {
            ComparisonLibrary::Fixtures => {}
            ComparisonLibrary::FrontPage => support::only(&mut session, &lab, &front_page_bibles()),
            ComparisonLibrary::Parallels => {
                let mut extra = support::matthew_bibles();
                extra.push(obs_engine::testing::bsb_parallels());
                for r in &extra {
                    add_resource(&mut session, &lab, r);
                }
            }
        }
        let (w, h) = window_size(window);
        let (handle, shell) = cx
            .update(|cx| {
                let bounds = Bounds {
                    origin: point(px(0.), px(0.)),
                    size: size(px(w), px(h)),
                };
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.focus = false;
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .unwrap_or_else(|e| panic!("the window did not open: {e}"));
        run_all(
            &mut cx,
            &shell,
            &[
                ("view.theme", json!({ "value": look })),
                ("view.reduce_motion", json!({ "on": true })),
            ],
        );
        let _ = frame(&mut cx, handle);
        setup(&mut cx, handle, &shell);
        let settle = |cx: &mut HeadlessAppContext| {
            for _ in 0..400 {
                cx.update(|cx| shell.read(cx).session().jobs().pump(16));
                let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
                cx.run_until_parked();
                let busy = cx.update(|cx| {
                    let sh = shell.read(cx);
                    sh.session().workspace.tabs().any(|t| {
                        sh.pane(t.id)
                            .is_some_and(|p| p.read(cx).view().has_pending())
                            || sh.comparison(t.id).is_some_and(|p| {
                                let p = p.read(cx);
                                p.view().has_pending() || p.find().is_some_and(|b| b.is_finding())
                            })
                    })
                });
                if !busy {
                    let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("the Text Comparison never settled");
        };
        settle(&mut cx);
        past_flash(&mut cx, handle);
        settle(&mut cx);
        for label in clicks {
            cx.update_window(handle, |_, window, cx| {
                window.frame(cx);
                let at = window
                    .elements()
                    .into_iter()
                    .filter(|e| e.label() == Some(*label) && e.visible())
                    .max_by(|a, b| {
                        f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
                    })
                    .unwrap_or_else(|| panic!("{label:?} is not drawn"))
                    .bounds()
                    .center();
                window.pointer_move(at, cx);
                window.pointer_down(at, cx);
                window.pointer_up(at, cx);
                window.frame(cx);
            })
            .unwrap_or_else(|e| panic!("{e}"));
        }
        // The pointer away, so no tooltip or hover shows.
        let _ = cx.update_window(handle, |_, window, cx| {
            window.pointer_move(point(px(1.0), px(1.0)), cx);
        });
        for _ in 0..3 {
            let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
        }
        let image = capture(&mut cx, handle, &shell);
        close(cx, shell, lab);
        image
    }

    /// The menu bar's strip at the top of `window`'s capture (2×).
    fn menu_bar_strip(window: &RgbaImage) -> RgbaImage {
        let height = (obs_ui_gpui::tokens::TITLE_BAR_HEIGHT * 2.0).ceil() as u32;
        image::imageops::crop_imm(window, 0, 0, window.width(), height.min(window.height()))
            .to_image()
    }

    /// Three captures of `name`: saved for review, drawn, identical, and (on Linux) its golden.
    fn check_surface(name: &str, shots: &[RgbaImage], failures: &mut Vec<String>) {
        let first = &shots[0];
        save(first, &support::frame_dir().join(format!("{name}.png")));
        if !support::not_blank(first) {
            failures.push(format!("{name}: the frame is blank"));
        }
        let identical = shots.iter().all(|s| s.as_raw() == first.as_raw());
        if !identical {
            failures.push(format!("{name}: the three captures differ"));
        }
        println!(
            "determinism: {name}: 3 captures, {}x{} px, identical: {identical}",
            first.width(),
            first.height()
        );
        if GOLDENS && let Some(failure) = check_golden(name, first) {
            failures.push(failure);
        }
    }

    fn frame(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> RgbaImage {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap_or_else(|e| panic!("render_frame: {e}"));
        cx.capture_screenshot(handle)
            .unwrap_or_else(|e| panic!("capture: {e}"))
    }

    /// A fresh context and window in `look`, one frame, one capture.
    fn shoot(look: &str) -> RgbaImage {
        let mut cx = context();
        let (handle, shell, lab) = open(&mut cx, look);
        let image = capture(&mut cx, handle, &shell);
        close(cx, shell, lab);
        image
    }

    /// Shut the app down, so the Session closes its User database, before the Lab removes the
    /// scratch folder (Windows cannot remove a file that is open).
    fn close(cx: HeadlessAppContext, shell: Entity<Shell>, lab: support::Lab) {
        drop(shell);
        drop(cx);
        let root = lab.root.clone();
        drop(lab);
        assert!(!root.exists(), "{} is left behind", root.display());
    }

    /// A scene: one surface drawn in a fresh context, captured.
    type Scene = Box<dyn Fn() -> RgbaImage>;

    /// The Search indexes' cache, built once per run and shared by its Search scenes.
    fn search_cache() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "obs-ui-gpui-render-search-cache-{}",
            std::process::id()
        ))
    }

    /// Every scene with a golden of its own, by golden name, in the order the rendering test
    /// checks them (the empty Workspace and the menu bar aside). The gallery (#399) draws them
    /// too, by these names.
    fn scenes() -> Vec<(&'static str, Scene)> {
        let mut out: Vec<(&'static str, Scene)> = Vec::new();
        // An open menu, the toolbar at the Bottom, Left (Collapsed and Expanded) and Right,
        // Home, and the First-run tour's Coach marks (#387, #218).
        for (name, setup) in CHROME
            .into_iter()
            // Footnotes, the jump flash, the Contents pane's states and a Resource Tab's
            // (#383).
            .chain(EXTRAS)
        {
            out.push((name, Box::new(move || shoot_chrome(setup))));
        }
        // Word Info and the Word Study Guide (#390).
        for (name, window, setup) in STUDY {
            out.push((name, Box::new(move || shoot_study(window, setup))));
        }
        // The Factbook, the Atlas and the Timeline (#392).
        for (name, window, setup) in PEOPLE {
            out.push((name, Box::new(move || shoot_people(name, window, setup))));
        }
        // The Cross-references Tool (#468).
        for (name, window, setup) in CROSS_REFERENCES {
            out.push((name, Box::new(move || shoot_people(name, window, setup))));
        }
        // The Passage, Exegetical and Topic Guides (#391).
        for (name, window, setup) in GUIDES {
            out.push((name, Box::new(move || shoot_guide(name, window, setup))));
        }
        // The Library (#389); the + menu and the Layout-name prompt (#432); the Page tone
        // hint (#482); the Tab switcher (#481); Settings, Text size and the appearance
        // windows (#396).
        for (name, setup) in LIBRARY
            .into_iter()
            .chain(CHROME_GAPS)
            .chain(LAUNCHER_PANES)
            .chain(PAGE_TONE)
            .chain(TAB_SWITCHER)
            .chain(SETTINGS_SURFACES)
            .chain(LOOK_SURFACES)
        {
            out.push((name, Box::new(move || shoot_chrome(setup))));
        }
        // The reading pane (#380): Latin, Hebrew (right to left, with points and
        // cantillation) and Greek, each through our layout and GPUI's glyph painter.
        for (name, panels) in READING {
            out.push((name, Box::new(move || shoot_reading(panels))));
        }
        // Two Bibles in one Link set after a scroll (#386): HNUM followed TB through its
        // Verse map; and the header menus, beside the egui gallery's link-set-menu and
        // parallel-resources-chooser.
        for (name, menu) in [
            ("workspace-linked-scrolled-light-2x", None),
            ("link-set-menu-light-2x", Some(HeaderMenu::LinkChip)),
            (
                "parallel-resources-menu-light-2x",
                Some(HeaderMenu::Parallel),
            ),
        ] {
            out.push((name, Box::new(move || shoot_linked_with(menu))));
        }
        // A Tab floated into a window of its own, following its Link set (#388), beside the
        // egui previews' floating-window-kittest (the egui gallery has no floating window).
        for (name, shot) in [
            ("floating-window-light-2x", FloatingShot::Window),
            ("floating-window-main-light-2x", FloatingShot::Main),
        ] {
            out.push((name, Box::new(move || shoot_floating(shot))));
        }
        // Selection and its menu, Find and the reference preview (#381); Highlights, the
        // selection toolbar, Visual filters and interlinear lines (#382); the popup Note
        // editor, the Move Note box and Copy verses (#395).
        for (name, panels, after) in SURFACES
            .into_iter()
            .chain(ANNOTATION_SURFACES)
            .chain(LOOK_READING_SURFACES)
            .chain(NOTE_WINDOW_SURFACES)
        {
            out.push((name, Box::new(move || shoot_surface(panels, Some(after)))));
        }
        // The Search Tool (#394), beside the egui gallery's Search surfaces.
        for (name, setup, clicks) in SEARCH_SURFACES {
            out.push((
                name,
                Box::new(move || shoot_search(setup, clicks, &search_cache())),
            ));
        }
        // Favorites, History, Reading plans, the User guide and Back up & restore (#397); the
        // Notes Tool (#395).
        for (name, setup, clicks) in TOOL_SURFACES
            .into_iter()
            .chain([BACKUP_SURFACE])
            .chain(LOOK_TOOL_SURFACES)
            .chain(NOTES_SURFACES)
        {
            out.push((name, Box::new(move || shoot_tool(setup, clicks))));
        }
        // Text Comparison (#393), beside the egui gallery's.
        for (name, window, look, library, setup, clicks) in COMPARISON {
            out.push((
                name,
                Box::new(move || shoot_comparison(window, look, library, setup, clicks)),
            ));
        }
        out
    }

    pub fn run() {
        let require = std::env::var("OBS_GPUI_REQUIRE_RENDERER").as_deref() == Ok("1");
        if let Err(why) = renderer_available() {
            let message = format!(
                "rendering: no headless renderer ({why}); on Linux install Mesa's Vulkan \
                 drivers (mesa-vulkan-drivers)"
            );
            if require {
                eprintln!("FAIL: {message}");
                std::process::exit(1);
            }
            println!("{message}: skipped");
            return;
        }
        let mut failures = Vec::new();
        for look in LOOKS {
            let name = format!("workspace-empty-{look}-2x");
            // Three captures from fresh contexts: the pixels must be identical, and drawn.
            let shots: Vec<RgbaImage> = (0..3).map(|_| shoot(look)).collect();
            let first = &shots[0];
            save(first, &support::frame_dir().join(format!("{name}.png")));
            if !support::not_blank(first) {
                failures.push(format!("{name}: the frame is blank"));
            }
            for (i, shot) in shots.iter().enumerate().skip(1) {
                if shot.as_raw() != first.as_raw() {
                    let c = support::compare(first, shot);
                    failures.push(format!(
                        "{name}: capture {} differs from capture 1 ({} of {} pixels, max {})",
                        i + 1,
                        c.off,
                        c.total,
                        c.max
                    ));
                }
            }
            println!(
                "determinism: {name}: 3 captures, {}x{} px, identical: {}",
                first.width(),
                first.height(),
                shots.iter().all(|s| s.as_raw() == first.as_raw())
            );
            if GOLDENS && let Some(failure) = check_golden(&name, first) {
                failures.push(failure);
            }
        }
        // The chrome (#387): the menu bar (the top of the empty Light window); then every
        // other surface (`scenes`).
        let strips: Vec<RgbaImage> = (0..3).map(|_| menu_bar_strip(&shoot("light"))).collect();
        check_surface("menu-bar-light-2x", &strips, &mut failures);
        for (name, scene) in scenes() {
            let shots: Vec<RgbaImage> = (0..3).map(|_| scene()).collect();
            check_surface(name, &shots, &mut failures);
        }
        let _ = std::fs::remove_dir_all(search_cache());
        if GOLDENS && let Some(failure) = seeded_change() {
            failures.push(failure);
        }
        if failures.is_empty() {
            println!(
                "rendering: passed ({}, goldens: {GOLDENS})",
                std::env::consts::OS
            );
        } else {
            for f in &failures {
                eprintln!("FAIL: {f}");
            }
            std::process::exit(1);
        }
    }

    /// Whether GPUI can draw headlessly here (a wgpu adapter on Linux, Metal on macOS).
    fn renderer_available() -> Result<(), String> {
        match gpui_kit::platform::current_headless_renderer() {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err("none on this platform".into()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// A golden: an opaque frame as RGB at the best compression (about 40 % smaller than
    /// [`save`]'s, the same pixels), as the egui gallery writes its goldens.
    fn save_golden(image: &RgbaImage, path: &std::path::Path) {
        use image::ImageEncoder as _;
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        if image.pixels().any(|p| p.0[3] != u8::MAX) {
            return save(image, path);
        }
        let rgb = image::DynamicImage::ImageRgba8(image.clone()).to_rgb8();
        let file =
            std::fs::File::create(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        PngEncoder::new_with_quality(
            std::io::BufWriter::new(file),
            CompressionType::Best,
            FilterType::Adaptive,
        )
        .write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }

    fn save(image: &RgbaImage, path: &std::path::Path) {
        image
            .save(path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }

    /// Compare `frame` with its golden; `UPDATE_GOLDEN=1` writes it when it is missing or off.
    /// A missing golden fails otherwise, so a golden left out of a commit is noticed.
    fn check_golden(name: &str, frame: &RgbaImage) -> Option<String> {
        check_golden_in(&support::golden_dir(), name, frame)
    }

    /// [`check_golden`] against the goldens in `dir`.
    fn check_golden_in(dir: &std::path::Path, name: &str, frame: &RgbaImage) -> Option<String> {
        let path = dir.join(format!("{name}.png"));
        if !path.exists() {
            if support::bless() {
                std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
                save_golden(frame, &path);
                println!("golden: wrote {} (new)", path.display());
                return None;
            }
            save(
                frame,
                &support::frame_dir().join(format!("{name}-actual.png")),
            );
            return Some(format!(
                "{name} has no golden ({}); rerun with UPDATE_GOLDEN=1 and review",
                path.display()
            ));
        }
        let golden = image::open(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .to_rgba8();
        let c = support::compare(&golden, frame);
        println!(
            "golden: {name}: {} of {} pixels off by more than {} (max {}): {}",
            c.off,
            c.total,
            support::CHANNEL_TOLERANCE,
            c.max,
            if c.matches { "match" } else { "MISMATCH" }
        );
        if c.matches {
            return None;
        }
        if support::bless() {
            save_golden(frame, &path);
            println!("golden: rewrote {}", path.display());
            return None;
        }
        save(
            frame,
            &support::frame_dir().join(format!("{name}-actual.png")),
        );
        Some(format!(
            "{name} is off its golden: {} of {} pixels; rerun with UPDATE_GOLDEN=1 and review",
            c.off, c.total
        ))
    }

    /// One colour token changed on purpose (the Workspace's surface, by a few levels) must
    /// fail the comparison with the Light golden: the gallery catches a token change.
    fn seeded_change() -> Option<String> {
        let golden_path = support::golden_dir().join("workspace-empty-light-2x.png");
        let golden = match image::open(&golden_path) {
            Ok(golden) => golden.to_rgba8(),
            Err(e) => {
                return Some(format!(
                    "seeded change: no Light golden to compare with ({}: {e})",
                    golden_path.display()
                ));
            }
        };
        let mut cx = context();
        let (handle, shell, lab) = open(&mut cx, "light");
        let mut seeded = obs_ui_gpui::tokens::LIGHT;
        // `surface` (244, 246, 244) to (240, 242, 240): 4 levels, past the ±2 channel tolerance.
        seeded.surface = obs_engine::Rgb::new(240, 242, 240);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.override_chrome(Some(seeded));
                cx.notify();
            })
        });
        let changed = frame(&mut cx, handle);
        close(cx, shell, lab);
        save(
            &changed,
            &support::frame_dir().join("workspace-empty-light-2x-seeded.png"),
        );
        let c = support::compare(&golden, &changed);
        println!(
            "seeded change (surface token, 4 levels): {} of {} pixels off (max {}); caught: {}",
            c.off, c.total, c.max, !c.matches
        );
        if c.matches {
            Some("a changed colour token went unnoticed by the golden comparison".into())
        } else {
            None
        }
    }
}
