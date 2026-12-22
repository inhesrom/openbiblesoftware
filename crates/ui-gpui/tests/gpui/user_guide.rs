//! Help → User guide on GPUI (#218, #397), driven headlessly. Each test ports the egui test of
//! the same name (`crates/ui-egui/src/user_guide_tests.rs`): the Tab from the Help menu, its
//! pages drawn as a Note's text is with their screenshots, links between pages, and its
//! search box. Also: the keyboard alone moves between the pages.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::time::Duration;

use gpui_base::test_support::ElementSnapshot;
use gpui_kit::{Entity, Role, TestAppContext, VisualTestContext};
use obs_engine::testing::bibles::{bible, v, write_library};
use obs_engine::{GuideBlock, TabId, TabKind, USER_GUIDE, guide_blocks, guide_images};
use obs_model::NoteLineKind;
use obs_scripture::Book;
use obs_ui_gpui::user_guide::{GUIDE_IMAGES, GuideView};
use serde_json::json;
use support::tool_tabs::*;

fn launch_guide(cx: &mut TestAppContext, name: &str) -> T {
    let root = scratch(name);
    write_library(
        &root.join("library"),
        &[bible(
            "tb",
            "TB",
            &[(v(Book::Genesis, 1, 1), "In the beginning God created.")],
            None,
            &[],
        )],
    );
    launch(cx, &root, &["tb"])
}

fn guide_tab(cx: &mut TestAppContext, t: &T) -> TabId {
    tab_of(cx, t, &TabKind::UserGuide).expect("a User guide Tab")
}

fn view(cx: &mut TestAppContext, t: &T) -> Entity<GuideView> {
    let tab = guide_tab(cx, t);
    cx.update(|cx| {
        (t.shell.read(cx).tool_view(tab).cloned())
            .and_then(|v| v.downcast::<GuideView>().ok())
            .expect("the User guide's view")
    })
}

/// Frames until the page's lines are laid out (by the layout workers).
fn settle_guide(cx: &mut TestAppContext, t: &T) {
    let mut idle = 0;
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(2));
        frame(cx, t);
        let busy = cx.update(|cx| {
            let tab = (t.shell.read(cx).session().workspace.tabs())
                .find(|tab| tab.kind == TabKind::UserGuide)
                .map(|tab| tab.id);
            tab.and_then(|tab| t.shell.read(cx).tool_view(tab).cloned())
                .and_then(|v| v.downcast::<GuideView>().ok())
                .is_some_and(|v| v.read(cx).has_pending())
        });
        idle = if busy { 0 } else { idle + 1 };
        if idle >= 3 {
            return;
        }
    }
    panic!("the guide's lines were never laid out");
}

fn page(cx: &mut TestAppContext, t: &T) -> &'static str {
    cx.update(|cx| t.shell.read(cx).session().user_guide().page().id)
}

fn drawn(cx: &mut TestAppContext, t: &T) -> Vec<String> {
    let v = view(cx, t);
    cx.update(|cx| v.read(cx).drawn().to_vec())
}

/// The visible link (in the page, not the page list) named `label`.
fn link(cx: &mut TestAppContext, t: &T, label: &str) -> Option<ElementSnapshot> {
    elements(cx, t)
        .into_iter()
        .find(|e| e.role() == Some(Role::Link) && e.label() == Some(label) && e.visible())
}

/// The page `title` in the page list.
fn listed(cx: &mut TestAppContext, t: &T, title: &str) -> ElementSnapshot {
    elements(cx, t)
        .into_iter()
        .find(|e| e.label() == Some(title) && format!("{:?}", e.path()).contains("guide-page-"))
        .unwrap_or_else(|| panic!("{title} not listed"))
}

/// Wheel the page down until the link `label` is in view, then click it.
fn wheel_to_link(cx: &mut TestAppContext, t: &T, label: &str) {
    let page = lowest(cx, t, "User guide pages").bounds();
    let at = gpui_kit::point(
        page.origin.x + page.size.width + gpui_kit::px(200.0),
        page.center().y,
    );
    for _ in 0..200 {
        frame(cx, t);
        if let Some(l) = link(cx, t, label) {
            // Wheeled on a little more, so it is well inside the page.
            wheel(cx, t, at, -120.0);
            let l = link(cx, t, label).unwrap_or(l);
            click_at(cx, t, l.bounds().center());
            return;
        }
        wheel(cx, t, at, -60.0);
    }
    panic!("{label} never scrolled into view: {:?}", labels(cx, t));
}

/// Ports `user_guide_tests.rs::help_user_guide_opens_every_page_in_one_tab_with_its_screenshots`:
/// Help → User guide opens the offline guide in a Tab, with a page for every main feature,
/// drawn as a Note's text is, with its screenshots.
#[gpui_kit::test]
fn help_user_guide_opens_every_page_in_one_tab_with_its_screenshots(cx: &mut TestAppContext) {
    let t = launch_guide(cx, "guide-pages");
    let tb = tab_of(cx, &t, &TabKind::Resource("tb".into())).expect("TB");
    menu_command(cx, &t, "Help", "User guide");
    let tab = guide_tab(cx, &t);
    // It wants the room: it opens with the Bibles, not beside the Library.
    let (a, b) = cx.update(|cx| {
        let ws = &t.shell.read(cx).session().workspace;
        (ws.panel_of(tab), ws.panel_of(tb))
    });
    assert_eq!(a, b);
    settle_guide(cx, &t);
    assert_eq!(page(cx, &t), "getting-started");
    // Every page is listed.
    for p in USER_GUIDE {
        assert_shows(cx, &t, p.title);
    }
    let shown = drawn(cx, &t);
    assert_eq!(shown[0], "Getting started");
    assert!(
        shown
            .iter()
            .any(|l| l.starts_with("The window: the menu bar"))
    );
    // Its heading is a Note's heading, drawn as a line of its own.
    let GuideBlock::Text(lines) = &guide_blocks(&USER_GUIDE[0])[0] else {
        panic!("the page starts with text");
    };
    assert_eq!(lines[0].line.kind, NoteLineKind::Heading(1));
    let heading = elements(cx, &t)
        .into_iter()
        .find(|e| e.label() == Some("Getting started") && e.role() == Some(Role::Label));
    assert!(heading.is_some_and(|h| h.visible()), "the heading line");
    // The screenshot is made into an image and drawn.
    let v = view(cx, &t);
    assert!(cx.update(|cx| v.read(cx).has_image("user-guide-window.png")));
    assert!(
        elements(cx, &t)
            .iter()
            .any(|e| e.role() == Some(Role::Image) && e.visible()),
        "the screenshot was not drawn"
    );

    // Each page shows when clicked in the list.
    for p in USER_GUIDE.iter().skip(1) {
        let item = listed(cx, &t, p.title);
        click_at(cx, &t, item.bounds().center());
        settle_guide(cx, &t);
        assert_eq!(page(cx, &t), p.id);
        assert_eq!(drawn(cx, &t)[0], p.title);
        for file in guide_images(p) {
            assert!(cx.update(|cx| v.read(cx).has_image(&file)), "{file}");
        }
    }
    // F1 brings it back to the front, the same Tab.
    run_ok(cx, &t, "tab.close", json!({ "tab": tab.0 }));
    run_ok(cx, &t, "help.user_guide", json!({}));
    let guides = cx.update(|cx| {
        (t.shell.read(cx).session().workspace.tabs())
            .filter(|t| t.kind == TabKind::UserGuide)
            .count()
    });
    assert_eq!(guides, 1);
    close(cx, t);
}

/// Ports `user_guide_tests.rs::a_link_to_another_page_shows_it`: a link to another page shows
/// that page; Next at the bottom shows the next one.
#[gpui_kit::test]
fn a_link_to_another_page_shows_it(cx: &mut TestAppContext) {
    let t = launch_guide(cx, "guide-link");
    run_ok(cx, &t, "help.user_guide", json!({}));
    settle_guide(cx, &t);
    assert!(
        drawn(cx, &t)
            .iter()
            .any(|l| l.starts_with("Read on in this guide"))
    );
    wheel_to_link(cx, &t, "Link sets");
    settle_guide(cx, &t);
    assert_eq!(page(cx, &t), "link-sets");
    // Scrolled to the bottom, Next shows the next page.
    wheel_to_link(cx, &t, "Next page: Guides");
    settle_guide(cx, &t);
    assert_eq!(page(cx, &t), "guides");
    close(cx, t);
}

/// Ports `user_guide_tests.rs::the_guide_search_lists_the_pages_that_match_and_a_click_shows_one`:
/// the header box searches every page; a result shows its page, and clears the search.
#[gpui_kit::test]
fn the_guide_search_lists_the_pages_that_match_and_a_click_shows_one(cx: &mut TestAppContext) {
    let t = launch_guide(cx, "guide-search");
    run_ok(cx, &t, "help.user_guide", json!({}));
    settle_guide(cx, &t);
    let tab = guide_tab(cx, &t);
    click(cx, &t, "Search the guide");
    type_text(cx, &t, "@aorist");
    let shown = drawn(cx, &t);
    assert_eq!(shown[0], "Search", "{shown:?}");
    assert!(shown[1].contains("@aorist imperative"), "{shown:?}");
    let result = link(cx, &t, "Search").expect("the Search page's result");
    click_at(cx, &t, result.bounds().center());
    settle_guide(cx, &t);
    assert_eq!(page(cx, &t), "search");
    assert_eq!(drawn(cx, &t)[0], "Search");
    assert_eq!(
        cx.update(|cx| t.shell.read(cx).tab_filter(tab).to_string()),
        ""
    );

    cx.update(|cx| t.shell.update(cx, |s, _| s.set_tab_filter(tab, "zzyzx")));
    frames(cx, &t, 2);
    assert_eq!(
        drawn(cx, &t),
        ["Nothing in the User guide matches “zzyzx”."]
    );
    close(cx, t);
}

/// Ports `user_guide_tests.rs::every_guide_screenshot_is_compiled_in_and_decodes`: every
/// screenshot a page names is compiled in and decodes, and every one compiled in is used.
#[test]
fn every_guide_screenshot_is_compiled_in_and_decodes() {
    let mut used = Vec::new();
    for p in USER_GUIDE {
        for block in guide_blocks(p) {
            if let GuideBlock::Image { file, alt } = block {
                assert!(!alt.is_empty(), "{file} has a description");
                let bytes = (GUIDE_IMAGES.iter())
                    .find(|(f, _)| *f == file)
                    .unwrap_or_else(|| panic!("{file} is not compiled in"))
                    .1;
                let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                    .unwrap_or_else(|e| panic!("{file} is not a PNG: {e}"));
                assert!(image.width() >= 800, "{file} is too small to read");
                assert_eq!(
                    obs_ui_gpui::user_guide::png_size(bytes),
                    Some((image.width(), image.height()))
                );
                used.push(file);
            }
        }
    }
    for (file, _) in GUIDE_IMAGES {
        assert!(
            used.iter().any(|u| u == file),
            "{file} is compiled in but unused"
        );
    }
}

/// The pages are a column beside the page in a wide Tab, and the keyboard alone moves between
/// them: Shift+Tab to the page before in the list, Enter to show it.
#[gpui_kit::test]
fn the_keyboard_alone_moves_between_the_guides_pages(cx: &mut TestAppContext) {
    let t = launch_guide(cx, "guide-keys");
    run_ok(cx, &t, "help.user_guide", json!({}));
    settle_guide(cx, &t);
    // Wide: the list is a column beside the page.
    let first = lowest(cx, &t, USER_GUIDE[0].title);
    let second = lowest(cx, &t, USER_GUIDE[1].title);
    assert!(second.bounds().origin.y > first.bounds().origin.y);
    let item = listed(cx, &t, "Keyboard");
    click_at(cx, &t, item.bounds().center());
    settle_guide(cx, &t);
    assert_eq!(page(cx, &t), "keyboard");
    assert_eq!(focused(cx, &t).as_deref(), Some("Keyboard"));
    press(cx, &t, "shift-tab");
    press(cx, &t, "enter");
    settle_guide(cx, &t);
    assert_eq!(page(cx, &t), "layouts");
    close(cx, t);
}

/// #397 review N3: the guide is laid out for the width it is given, with only the frames GPUI
/// schedules: made narrower (the window resized), its page list becomes a row of links above
/// the page, and wider again, a column beside it.
#[gpui_kit::test]
fn the_guide_lays_out_for_a_new_width_with_only_the_frames_gpui_schedules(cx: &mut TestAppContext) {
    let t = launch_guide(cx, "guide-width");
    menu_command(cx, &t, "Help", "User guide");
    settle_guide(cx, &t);
    // In a row: the first two pages side by side.
    let in_a_row = |cx: &mut TestAppContext| {
        let a = listed(cx, &t, USER_GUIDE[0].title).bounds();
        let b = listed(cx, &t, USER_GUIDE[1].title).bounds();
        a.origin.y == b.origin.y && b.origin.x > a.origin.x
    };
    assert!(!in_a_row(cx), "a column in the wide window");
    let resize = |cx: &mut TestAppContext, width: f32| {
        VisualTestContext::from_window(t.handle, cx)
            .simulate_resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(800.0)));
        scheduled_frames(cx, &t);
    };
    resize(cx, 700.0);
    assert!(in_a_row(cx), "a row in the narrow window");
    resize(cx, obs_ui_gpui::tokens::WINDOW_WIDTH);
    assert!(!in_a_row(cx), "a column again");
    close(cx, t);
}

/// #397 review N7: a link that wraps over several lines is one node for screen readers (as it
/// is one stop for the keyboard): its other lines' parts are not links of their own.
#[gpui_kit::test]
fn a_link_wrapped_over_lines_is_one_link_for_screen_readers(cx: &mut TestAppContext) {
    let t = launch_guide(cx, "guide-wrapped-links");
    menu_command(cx, &t, "Help", "User guide");
    VisualTestContext::from_window(t.handle, cx)
        .simulate_resize(gpui_kit::size(gpui_kit::px(560.0), gpui_kit::px(800.0)));
    settle_guide(cx, &t);
    let mut links = 0;
    for p in USER_GUIDE {
        run_ok(cx, &t, "help.user_guide", json!({ "page": p.id }));
        settle_guide(cx, &t);
        // Each link's parts are `guide-link-<line>-<k>-<part>`: only part 0 is a node.
        for e in elements(cx, &t) {
            let Some(id) = e.path().last().map(|id| format!("{id:?}")) else {
                continue;
            };
            if e.role() != Some(Role::Link) || !id.contains("guide-link-") {
                continue;
            }
            links += 1;
            let part = id.trim_end_matches(['"', ')']).rsplit('-').next();
            assert_eq!(part, Some("0"), "{id} in {}", p.id);
        }
    }
    assert!(links > 0, "the pages have links");
    close(cx, t);
}

/// #397 on #388 and #396: the User guide's search box, typed into in the main window, keeps
/// its text when the Tab floats (the box is made again with the floating window, filled from
/// `Shell::tab_filter`); typed into there, it searches, and the floating window draws the
/// results. Docked back, the main window's box has all of it.
#[gpui_kit::test]
fn the_guide_search_typed_in_then_floated_keeps_its_text_and_searches_in_its_window(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{AnyWindowHandle, AppContext as _};
    use obs_ui_gpui::floating::{DesktopUnits, WindowOrigins};
    use support::Driver as _;
    let t = launch_guide(cx, "guide-search-floated");
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_desktop_units(DesktopUnits::Points);
            s.set_window_origins(WindowOrigins::Global);
        })
    });
    run_ok(cx, &t, "help.user_guide", json!({}));
    settle_guide(cx, &t);
    let tab = guide_tab(cx, &t);
    click(cx, &t, "Search the guide");
    type_text(cx, &t, "@aor");
    frames(cx, &t, 2);
    let filter =
        |cx: &mut TestAppContext| cx.update(|cx| t.shell.read(cx).tab_filter(tab).to_string());
    assert_eq!(filter(cx), "@aor");

    let floating = |cx: &mut TestAppContext| -> Vec<AnyWindowHandle> {
        cx.update(|cx| {
            let s = t.shell.read(cx);
            (s.floating_windows().into_iter())
                .filter_map(|w| s.floating_window(w))
                .collect()
        })
    };
    let all_frames = |cx: &mut TestAppContext| {
        for _ in 0..3 {
            frame(cx, &t);
            for h in floating(cx) {
                let _ = cx.update_window(h, |_, window, cx| window.frame(cx));
                cx.run_until_parked();
            }
        }
    };
    // The box labelled "Search the guide" in window `h`: its value.
    let search_box = |cx: &mut TestAppContext, h: AnyWindowHandle| -> Option<String> {
        cx.update_window(h, |_, window, cx| {
            window.frame(cx);
            (window.find_all_by_role(Role::TextInput).into_iter())
                .find(|e| e.label() == Some("Search the guide") && e.visible())
                .map(|e| e.value().unwrap_or_default().to_string())
        })
        .unwrap()
    };
    run_ok(cx, &t, "tab.float", json!({ "tab": tab.0 }));
    all_frames(cx);
    let windows = floating(cx);
    assert_eq!(windows.len(), 1, "the User guide floated");
    let fw = windows[0];
    cx.update_window(fw, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    all_frames(cx);
    assert_eq!(filter(cx), "@aor", "the floated Tab keeps its search");
    assert_eq!(search_box(cx, fw).as_deref(), Some("@aor"));
    assert_eq!(
        search_box(cx, t.handle),
        None,
        "no box left in the main window"
    );

    cx.update_window(fw, |_, window, cx| {
        window.click_label("Search the guide", cx);
        window.press("end", cx);
        window.type_text("ist", cx);
    })
    .unwrap();
    cx.run_until_parked();
    all_frames(cx);
    assert_eq!(filter(cx), "@aorist", "typed in its window, it searches");
    let shown = drawn(cx, &t);
    assert_eq!(shown[0], "Search", "{shown:?}");
    assert!(shown[1].contains("@aorist imperative"), "{shown:?}");

    run_ok(cx, &t, "tab.dock", json!({ "tab": tab.0 }));
    all_frames(cx);
    assert!(floating(cx).is_empty(), "docked back");
    assert_eq!(search_box(cx, t.handle).as_deref(), Some("@aorist"));
    assert_eq!(filter(cx), "@aorist");
    close(cx, t);
}

/// #504: a Bible reference in a page shows egui's reference preview while the pointer is on
/// it (the egui `note_link`'s `reference_popup`, as a Note card's reference does): the
/// Passage, then the ★ Bible's text of it, and no tooltip of its own. Off it, the preview goes.
#[gpui_kit::test]
fn a_bible_reference_in_a_page_shows_its_reference_preview(cx: &mut TestAppContext) {
    use gpui_kit::AppContext as _;
    use support::Driver as _;
    let root = scratch("guide-reference-preview");
    write_library(
        &root.join("library"),
        &[bible(
            "tb",
            "TB",
            &[(v(Book::John, 3, 16), "For God so loved the world.")],
            None,
            &[],
        )],
    );
    let t = launch(cx, &root, &["tb"]);
    menu_command(cx, &t, "Help", "User guide");
    run_ok(
        cx,
        &t,
        "help.user_guide",
        json!({ "page": "getting-started" }),
    );
    settle_guide(cx, &t);
    let page = lowest(cx, &t, "User guide pages").bounds();
    let side = gpui_kit::point(
        page.origin.x + page.size.width + gpui_kit::px(200.0),
        page.center().y,
    );
    let mut at = None;
    for _ in 0..200 {
        frame(cx, &t);
        if let Some(l) = link(cx, &t, "Jn 3:16") {
            at = Some(l.bounds().center());
            break;
        }
        wheel(cx, &t, side, -60.0);
    }
    let at = at.unwrap_or_else(|| panic!("Jn 3:16 never scrolled into view: {:?}", labels(cx, &t)));
    cx.update_window(t.handle, |_, window, cx| window.pointer_move(at, cx))
        .unwrap();
    let preview =
        |cx: &mut TestAppContext| cx.update(|cx| t.shell.read(cx).reference_preview().cloned());
    // The preview's Passage is read by the session's inline jobs, but its text is laid out by
    // the layout worker threads, so no count of frames is enough under load: frames until it
    // is drawn, for as long as the workers take (up to 10 s).
    let drawn = || {
        obs_ui_gpui::reading::observed::snippets()
            .iter()
            .any(|s| s.starts_with("For God so loved"))
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    frame(cx, &t);
    while !drawn() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
        frame(cx, &t);
    }
    let p = preview(cx).expect("the reference preview");
    assert_eq!(
        p.parts
            .iter()
            .map(|part| part.label.as_str())
            .collect::<Vec<_>>(),
        ["John 3:16"]
    );
    assert!(
        labels(cx, &t).iter().any(|l| l == "Reference preview"),
        "{:?}",
        labels(cx, &t)
    );
    assert!(
        obs_ui_gpui::reading::observed::snippets()
            .iter()
            .any(|s| s.starts_with("For God so loved")),
        "the ★ Bible's text of it is drawn"
    );
    assert!(
        !shown_texts(cx, &t)
            .iter()
            .any(|s| s.contains("Ctrl/Cmd-click: in a new Tab")),
        "no tooltip of its own"
    );
    // Off the reference, onto the page list: the preview goes.
    cx.update_window(t.handle, |_, window, cx| {
        window.pointer_move(page.center(), cx)
    })
    .unwrap();
    frames(cx, &t, 2);
    assert!(preview(cx).is_none());
    close(cx, t);
}

/// New (#137: egui's `zoom_factor` draws the whole window's points larger, the User guide's
/// lines with them; `text_size_tests::interface_size_scales_the_chrome_survives_a_restart_and_text_keys_never_change_it`
/// checks the zoom): at Larger the page's lines are laid out at the Text size times the zoom.
#[gpui_kit::test]
fn the_interface_size_scales_the_user_guides_lines(cx: &mut TestAppContext) {
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let t = launch_guide(cx, "guide-interface-size");
    run_ok(cx, &t, "help.user_guide", json!({}));
    let line = |cx: &mut TestAppContext| {
        settle_guide(cx, &t);
        support::shortest_snippet()
    };
    let before = line(cx);
    assert!(before < 100.0, "a line of the page: {before}");
    run_ok(cx, &t, "view.interface_size", json!({ "value": "larger" }));
    support::near_scaled(line(cx), before * zoom, "a line of the page");
    close(cx, t);
}
