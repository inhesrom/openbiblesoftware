//! Link sets on GPUI (#386): Tabs in one Link set follow the one the user scrolled or jumped,
//! continuously, through each Bible's Verse map, and the followers settle within 3 frames
//! (#19). Driven headlessly on the TestPlatform. Each test names the egui test it ports; the
//! engine's own `link_tests` cover the broadcast itself.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, point, px,
    size,
};
use obs_engine::{TabId, TabKind};
use obs_model::Key;
use obs_scripture::{Book, Verse};
use obs_ui_gpui::Shell;
use serde_json::json;
use support::Driver;

fn open(
    cx: &mut TestAppContext,
    name: &str,
    extra: &[obs_model::Resource],
) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (mut session, lab) = support::session(name);
    for r in extra {
        support::add_resource(&mut session, &lab, r);
    }
    session.appearance.reduce_motion = true;
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(
                px(obs_ui_gpui::tokens::WINDOW_WIDTH),
                px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    (handle, shell, lab)
}

fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

fn frame(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.frame(cx))
        .unwrap();
    cx.run_until_parked();
}

/// A frame a frame's time after the last (the egui harness's `paced_frame`): the layout
/// workers get the time a frame at 120 Hz leaves them.
fn paced_frame(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    std::thread::sleep(std::time::Duration::from_millis(8));
    frame(cx, handle);
}

/// Frames until every shown pane's workers are done. A pane not shown (its Tab behind another
/// in its Panel) is not waited for: it draws nothing, so its layouts wait until it shows.
fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    for _ in 0..400 {
        frame(cx, handle);
        let busy = cx.update(|cx| {
            let s = shell.read(cx);
            let ws = &s.session().workspace;
            ws.tabs().any(|t| {
                let shown = ws.panel_of(t.id).and_then(|p| ws.active_in(p)) == Some(t.id);
                shown
                    && s.pane(t.id).is_some_and(|p| {
                        p.read(cx).view().has_pending() || p.read(cx).view().is_following()
                    })
            })
        });
        if !busy {
            frame(cx, handle);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the panes never settled");
}

fn run(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str, params: serde_json::Value) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run(id, &params)
                .unwrap_or_else(|| panic!("{id} {params} failed"));
            cx.notify();
        })
    });
}

fn open_tab(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str, split: bool) -> TabId {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            cx.notify();
            s.run("resource.open", &json!({ "id": id, "split": split }))
        })
    })
    .and_then(|v| v["tab"].as_u64())
    .map(TabId)
    .unwrap_or_else(|| panic!("{id} did not open"))
}

fn ge(c: u16, v: u16) -> Option<Verse> {
    Some(Verse::new(Book::Genesis, c, v))
}

/// Where Tab `tab`'s pane is.
fn location(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).expect("the Tab's pane").clone();
        pane.update(cx, |p, _| p.view_mut().current_location())
    })
}

/// The Verse Tab `tab`'s pane flashes, while it does.
fn flashing(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab)?.read(cx);
        match pane.flashing()? {
            obs_ui_gpui::reading::Flash::Verse(v) => Some(*v),
            obs_ui_gpui::reading::Flash::Text { .. } => None,
        }
    })
}

/// The alpha of the jump flash Tab `tab`'s pane painted in the last frame (0: none), as the
/// egui `motion_tests::flash_alpha` reads it.
fn flash_alpha(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> f32 {
    let bounds = cx.update(|cx| shell.read(cx).pane(tab).unwrap().read(cx).bounds());
    obs_ui_gpui::reading::observed::overlays()
        .into_iter()
        .filter(|o| o.flash.iter().any(|r| bounds.contains(&r.center())))
        .map(|o| o.flash_alpha)
        .fold(0.0, f32::max)
}

/// The follower has its target block laid out and is showing it (the egui tests' `settled`).
fn settled(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> bool {
    cx.update(|cx| {
        shell
            .read(cx)
            .pane(tab)
            .is_some_and(|p| !p.read(cx).view().is_following())
    })
}

fn link_of(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<char> {
    cx.update(|cx| shell.read(cx).session().workspace.tab(tab).unwrap().link)
}

fn title(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> String {
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tab(tab).unwrap().title.clone()
    })
}

/// The egui `shell_tests::linked_harness`: TB in Link set A, and the Hebrew-numbered HNUM opened
/// from it in a new Panel, in the same Link set.
fn linked(
    cx: &mut TestAppContext,
    name: &str,
) -> (AnyWindowHandle, Entity<Shell>, support::Lab, TabId, TabId) {
    let (handle, shell, lab) = open(
        cx,
        name,
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
        ],
    );
    frame(cx, handle);
    let tb = open_tab(cx, &shell, "test-bible", false);
    run(cx, &shell, "tab.link", json!({ "tab": tb.0, "set": "A" }));
    cx.update(|cx| {
        shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb));
    });
    let hn = open_tab(cx, &shell, "heb-num", true);
    settle(cx, handle, &shell);
    assert_eq!(link_of(cx, &shell, hn), Some('A'));
    (handle, shell, lab, tb, hn)
}

/// Turn the mouse wheel `dy` points over Tab `tab`'s pane, then draw a frame.
fn wheel(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
    dy: f32,
) {
    let at = cx.update(|cx| shell.read(cx).pane(tab).unwrap().read(cx).bounds().center());
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, cx);
        window.dispatch_event(
            ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: Default::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// Port of shell_tests `scrolling_to_gen_31_55_moves_a_linked_hebrew_numbered_bible_to_32_1`:
/// the user scrolls TB to Gen 31:55, and HNUM, linked to it, settles within 3 frames on 32:1,
/// its own number for that Verse; its header box shows its own numbering.
#[gpui_kit::test]
fn scrolling_to_gen_31_55_moves_a_linked_hebrew_numbered_bible_to_32_1(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, hn) = linked(cx, "link-scroll");
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 31:53" }),
    );
    settle(cx, handle, &shell);
    assert_eq!(location(cx, &shell, hn), ge(31, 53));
    // Wheel-scroll TB a little at a time until it reports 31:55.
    let mut steps = 0;
    while location(cx, &shell, tb) != ge(31, 55) {
        wheel(cx, handle, &shell, tb, -6.0);
        steps += 1;
        assert!(steps < 400, "TB stuck at {:?}", location(cx, &shell, tb));
    }
    // The follower settles within 3 frames on 32:1, its own number for KJV 31:55.
    let mut frames = 0;
    while !(location(cx, &shell, hn) == ge(32, 1) && settled(cx, &shell, hn)) {
        paced_frame(cx, handle);
        frames += 1;
        assert!(
            frames <= 3,
            "HNUM at {:?} after {frames} frames",
            location(cx, &shell, hn)
        );
    }
    // The header shows the follower's own numbering.
    let name = title(cx, &shell, hn);
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let field = window.find_by_label(&format!("Go to a reference in {name}"));
        assert_eq!(field.value(), Some("Genesis 32:1"));
    })
    .unwrap();
    close(cx, handle, shell, lab);
}

/// Port of shell_tests `a_jump_moves_every_member_and_flashes_the_target`: a jump in TB moves
/// HNUM within 3 frames, and both flash the target (#383); a jump in HNUM moves TB back the
/// other way; Back in HNUM moves the set back too, and following adds no history.
#[gpui_kit::test]
fn a_jump_moves_every_member_and_flashes_the_target(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, hn) = linked(cx, "link-jump");
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 32:10" }),
    );
    let mut frames = 0;
    while !(location(cx, &shell, hn) == ge(32, 11) && settled(cx, &shell, hn)) {
        paced_frame(cx, handle);
        frames += 1;
        assert!(frames <= 3, "HNUM at {:?}", location(cx, &shell, hn));
    }
    for (t, verse) in [(tb, ge(32, 10)), (hn, ge(32, 11))] {
        assert_eq!(flashing(cx, &shell, t), verse, "no flash in {t:?}");
        assert!(
            flash_alpha(cx, &shell, t) > 0.0,
            "{t:?}: the flash is drawn"
        );
    }
    run(cx, &shell, "tab.go", json!({ "tab": hn.0, "text": "33:3" }));
    settle(cx, handle, &shell);
    assert_eq!(location(cx, &shell, tb), ge(33, 3));
    run(cx, &shell, "tab.back", json!({ "tab": hn.0 }));
    settle(cx, handle, &shell);
    assert_eq!(location(cx, &shell, hn), ge(32, 11));
    assert_eq!(location(cx, &shell, tb), ge(32, 10));
    let forward = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tab(tb).unwrap().history.can_go_forward()
    });
    assert!(!forward, "following added history to TB");
    close(cx, handle, shell, lab);
}

/// Port of shell_tests `the_link_chip_and_the_tab_title_change_the_link_set`: the link chip
/// opens the Link set menu (Not linked, Link set A …); in Link set B, HNUM no longer follows
/// TB; the tab title's right click offers the same menu, and back in Link set A, HNUM moves to
/// A's location.
#[gpui_kit::test]
fn the_link_chip_and_the_tab_title_change_the_link_set(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, hn) = linked(cx, "link-chip");
    let name = title(cx, &shell, hn);
    cx.update_window(handle, |_, window, cx| {
        window.click_label(&format!("Link set A for {name}"), cx);
        window.frame(cx);
        for item in [
            "Not linked",
            "Link set A",
            "Link set B",
            "Link set C",
            "Link set D",
        ] {
            assert!(window.find_by_label(item).visible(), "{item} not offered");
        }
        window.click_label("Link set B", cx);
    })
    .unwrap();
    settle(cx, handle, &shell);
    assert_eq!(link_of(cx, &shell, hn), Some('B'));
    // Now TB jumps alone.
    let before = location(cx, &shell, hn);
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 33:1" }),
    );
    settle(cx, handle, &shell);
    assert_eq!(location(cx, &shell, hn), before);
    // Right-click the HNUM tab title: back into A, and it moves to A's location.
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let tab = window
            .find_all_by_role(gpui_kit::Role::Tab)
            .into_iter()
            .find(|e| e.label() == Some(name.as_str()))
            .expect("HNUM's tab");
        let at = tab.bounds().center();
        window.pointer_move(at, cx);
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
    })
    .unwrap();
    // The menu opens once the press is over (the tab is shown first).
    frame(cx, handle);
    cx.update_window(handle, |_, window, cx| window.click_label("Link set A", cx))
        .unwrap();
    settle(cx, handle, &shell);
    assert_eq!(link_of(cx, &shell, hn), Some('A'));
    assert_eq!(location(cx, &shell, hn), ge(33, 1));
    close(cx, handle, shell, lab);
}

/// Whether a quad filled with `fill` is painted inside the node named `label` (to a point),
/// as wide and tall as the node: the chip's pill, not a ring or the header behind it.
fn filled_with(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    label: &str,
    fill: obs_engine::Rgb,
) -> bool {
    cx.update_window(handle, |_, window, _| {
        let bounds = window.find_by_label(label).bounds();
        let scale = window.scale_factor();
        let want = obs_ui_gpui::tokens::rgba(fill);
        let pt = |v: gpui_kit::ScaledPixels| v.0 / scale;
        let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
        let (x1, y1) = (f32::from(bounds.right()), f32::from(bounds.bottom()));
        window.painted_quads().iter().any(|q| {
            let solid = q.background.as_solid().is_some_and(|b| {
                let b = gpui_kit::Rgba::from(b);
                (b.r - want.r).abs() < 0.01
                    && (b.g - want.g).abs() < 0.01
                    && (b.b - want.b).abs() < 0.01
                    && b.a > 0.99
            });
            let (qx0, qy0) = (pt(q.bounds.origin.x), pt(q.bounds.origin.y));
            let (qx1, qy1) = (
                qx0 + pt(q.bounds.size.width),
                qy0 + pt(q.bounds.size.height),
            );
            solid
                && (qx0 - x0).abs() <= 1.0
                && (qy0 - y0).abs() <= 1.0
                && (qx1 - x1).abs() <= 1.0
                && (qy1 - y1).abs() <= 1.0
        })
    })
    .unwrap()
}

/// Port of the egui `link_chip` (#399): a Tab header's link chip is a pill filled with its
/// Link set's colour (A lapis, B verdigris), and the unlinked grey when the Tab is in none.
#[gpui_kit::test]
fn the_link_chip_is_filled_with_its_link_sets_colour(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, hn) = linked(cx, "link-chip-colour");
    run(cx, &shell, "tab.link", json!({ "tab": hn.0, "set": "B" }));
    settle(cx, handle, &shell);
    let look = cx.update(|cx| obs_ui_gpui::theme::look(cx));
    let chip = |link: Option<char>, name: &str| match link {
        Some(c) => format!("Link set {c} for {name}"),
        None => format!("Not linked: {name}"),
    };
    let (tb_name, hn_name) = (title(cx, &shell, tb), title(cx, &shell, hn));
    for (link, name) in [(Some('A'), &tb_name), (Some('B'), &hn_name)] {
        let fill = obs_ui_gpui::components::link_colour(link, &look);
        assert!(
            filled_with(cx, handle, &chip(link, name), fill),
            "{name}'s chip is not filled with Link set {link:?}'s colour"
        );
    }
    assert_ne!(look.chrome.lapis, look.chrome.verdigris);
    run(cx, &shell, "tab.link", json!({ "tab": hn.0, "set": "" }));
    settle(cx, handle, &shell);
    assert!(
        filled_with(cx, handle, &chip(None, &hn_name), look.chrome.unlinked),
        "an unlinked Tab's chip is the unlinked grey"
    );
    close(cx, handle, shell, lab);
}

fn strongs(number: &str) -> Option<Key> {
    Some(Key::StrongsNumber(number.parse().unwrap()))
}

/// The egui Shell's `user_scrolled_entry` (#386): the user scrolls a Lexicon Tab, and the
/// other Lexicon in its Link set goes to the same entry.
#[gpui_kit::test]
fn scrolling_a_linked_lexicon_moves_the_other_lexicon_in_its_link_set(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(
        cx,
        "link-lexicon",
        &[
            support::long_lexicon_as("lex-one", "Lexicon One"),
            support::long_lexicon_as("lex-two", "Lexicon Two"),
        ],
    );
    frame(cx, handle);
    let one = open_tab(cx, &shell, "lex-one", false);
    let two = open_tab(cx, &shell, "lex-two", true);
    for t in [one, two] {
        run(cx, &shell, "tab.link", json!({ "tab": t.0, "set": "C" }));
    }
    settle(cx, handle, &shell);
    let focus = cx.update(|cx| {
        shell
            .read(cx)
            .pane(one)
            .unwrap()
            .read(cx)
            .focus_handle()
            .clone()
    });
    cx.update_window(handle, |_, window, cx| window.focus(&focus, cx))
        .unwrap();
    for _ in 0..3 {
        cx.update_window(handle, |_, window, cx| window.press("pagedown", cx))
            .unwrap();
        settle(cx, handle, &shell);
    }
    let keys = cx.update(|cx| {
        let s = shell.read(cx);
        let ws = &s.session().workspace;
        let shown = s.pane(two).unwrap().read(cx).view().current_entry();
        (
            ws.tab(one).unwrap().entry_history.current(),
            ws.tab(two).unwrap().entry_history.current(),
            shown,
        )
    });
    assert_ne!(keys.0, strongs("G1"), "Lexicon One moved");
    assert_eq!(keys.1, keys.0, "Lexicon Two's Key follows");
    assert_eq!(keys.2, keys.0, "Lexicon Two's pane shows it");
    let kinds = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tab(two).map(|t| t.kind.clone())
    });
    assert_eq!(kinds, Some(TabKind::Resource("lex-two".into())));
    close(cx, handle, shell, lab);
}

/// The Tab of Resource `id`.
fn tab_of(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str) -> TabId {
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs()
            .find(|t| t.kind == TabKind::Resource(id.into()))
            .map(|t| t.id)
            .unwrap_or_else(|| panic!("no Tab of {id}"))
    })
}

/// Port of shell_tests `quit_and_relaunch_restores_panels_tabs_locations_and_link_sets` (its
/// Link-set part): TB at Gen 32:10 and HNUM, which followed it to 32:11, both in Link set A;
/// the Last session written, and opened by a new Shell: both Tabs are back in Link set A at
/// their locations, and they still follow each other.
#[gpui_kit::test]
fn a_relaunch_restores_link_sets_and_they_still_follow(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, hn) = linked(cx, "link-relaunch");
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 32:10" }),
    );
    settle(cx, handle, &shell);
    assert_eq!(location(cx, &shell, hn), ge(32, 11));
    let json = cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.session_mut().save_last_session().unwrap();
            s.session().user.as_ref().unwrap().last_session().unwrap()
        })
    });
    let json = json.expect("the Last session was written");
    close(cx, handle, shell, lab);

    // Relaunch: a new Shell over the same Library, with that Last session.
    let (handle, shell, lab) = open(
        cx,
        "link-relaunched",
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
        ],
    );
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let user = s.session().user.as_ref().unwrap();
            user.save_last_session(&json).unwrap();
            s.restore_at_launch();
            cx.notify();
        })
    });
    settle(cx, handle, &shell);
    let (tb, hn) = (
        tab_of(cx, &shell, "test-bible"),
        tab_of(cx, &shell, "heb-num"),
    );
    assert_eq!(link_of(cx, &shell, tb), Some('A'));
    assert_eq!(link_of(cx, &shell, hn), Some('A'));
    assert_eq!(location(cx, &shell, tb), ge(32, 10));
    assert_eq!(location(cx, &shell, hn), ge(32, 11));
    // Still linked: a jump in HNUM moves TB.
    run(cx, &shell, "tab.go", json!({ "tab": hn.0, "text": "33:3" }));
    settle(cx, handle, &shell);
    assert_eq!(location(cx, &shell, tb), ge(33, 3));
    close(cx, handle, shell, lab);
}

/// How many elements the last frame exposed with accessible name `label`.
fn count(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) -> usize {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        (window.elements().iter())
            .filter(|e| e.label() == Some(label))
            .count()
    })
    .unwrap()
}

fn focused(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) -> Option<bool> {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window.find_by_label(label).focused()
    })
    .unwrap()
}

fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    cx.update_window(handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    frame(cx, handle);
}

/// The egui menus (#215, check 5 of the review of #386): the link chip's menu takes the
/// keyboard when it opens, from a click or from Enter on the chip; Up and Down move in it, and
/// the current Link set is its selected item; Esc closes it with the keyboard back on the chip;
/// a click outside closes it, and a second click on the chip too. ⋯ does the same.
#[gpui_kit::test]
fn header_menus_take_the_keyboard_and_close_on_esc_or_a_click_away(cx: &mut TestAppContext) {
    let (handle, shell, lab, _, hn) = linked(cx, "link-menu-keys");
    let name = title(cx, &shell, hn);
    let chip = format!("Link set A for {name}");
    cx.update_window(handle, |_, window, cx| window.click_label(&chip, cx))
        .unwrap();
    frame(cx, handle);
    assert_eq!(focused(cx, handle, "Not linked"), Some(true));
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        assert_eq!(window.find_by_label("Link set A").selected(), Some(true));
        assert_eq!(window.find_by_label("Link set B").selected(), Some(false));
    })
    .unwrap();
    press(cx, handle, "down");
    assert_eq!(focused(cx, handle, "Link set A"), Some(true));
    press(cx, handle, "up");
    press(cx, handle, "up");
    assert_eq!(focused(cx, handle, "Link set D"), Some(true));
    press(cx, handle, "escape");
    assert_eq!(count(cx, handle, "Not linked"), 0, "Esc left the menu open");
    assert_eq!(focused(cx, handle, &chip), Some(true));
    // Enter on the chip opens it again, with the keyboard in it.
    press(cx, handle, "enter");
    assert_eq!(focused(cx, handle, "Not linked"), Some(true));
    press(cx, handle, "escape");
    assert_eq!(count(cx, handle, "Not linked"), 0);
    assert_eq!(
        link_of(cx, &shell, hn),
        Some('A'),
        "Esc changed the Link set"
    );
    // A click outside it closes it.
    cx.update_window(handle, |_, window, cx| window.click_label(&chip, cx))
        .unwrap();
    assert_eq!(count(cx, handle, "Not linked"), 1);
    let away = cx.update(|cx| shell.read(cx).pane(hn).unwrap().read(cx).bounds().center());
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(away, cx);
        window.pointer_down(away, cx);
        window.pointer_up(away, cx);
    })
    .unwrap();
    assert_eq!(
        count(cx, handle, "Not linked"),
        0,
        "a click away left it open"
    );
    // A second click on the chip closes it.
    cx.update_window(handle, |_, window, cx| window.click_label(&chip, cx))
        .unwrap();
    assert_eq!(count(cx, handle, "Not linked"), 1);
    cx.update_window(handle, |_, window, cx| window.click_label(&chip, cx))
        .unwrap();
    assert_eq!(
        count(cx, handle, "Not linked"),
        0,
        "the chip did not close it"
    );
    // ⋯ too: its first item (Find…, a reading Tab's, #381) takes the keyboard.
    let more = format!("More for {name}");
    cx.update_window(handle, |_, window, cx| window.click_label(&more, cx))
        .unwrap();
    frame(cx, handle);
    assert_eq!(focused(cx, handle, "Find…"), Some(true));
    assert_eq!(count(cx, handle, "Close Tab"), 1);
    press(cx, handle, "escape");
    assert_eq!(count(cx, handle, "Close Tab"), 0);
    assert_eq!(focused(cx, handle, &more), Some(true));
    close(cx, handle, shell, lab);
}

/// The egui tab's context menu shows on the tab right-clicked: a right click on a tab the
/// Panel is not showing shows that Tab, with its Link set menu.
#[gpui_kit::test]
fn a_right_click_on_a_background_tab_shows_its_link_set_menu(cx: &mut TestAppContext) {
    let (handle, shell, lab, _, hn) = linked(cx, "link-menu-background");
    let name = title(cx, &shell, hn);
    let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(hn).unwrap());
    run(cx, &shell, "library.open", json!({ "panel": panel.0 }));
    settle(cx, handle, &shell);
    assert_eq!(count(cx, handle, &format!("Link set A for {name}")), 0);
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let tab = window
            .find_all_by_role(gpui_kit::Role::Tab)
            .into_iter()
            .find(|e| e.label() == Some(name.as_str()))
            .expect("HNUM's tab");
        let at = tab.bounds().center();
        window.pointer_move(at, cx);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Right,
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
                button: MouseButton::Right,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    settle(cx, handle, &shell);
    assert_eq!(count(cx, handle, &format!("Link set A for {name}")), 1);
    assert_eq!(count(cx, handle, "Not linked"), 1, "the menu is not shown");
    assert_eq!(focused(cx, handle, "Not linked"), Some(true));
    close(cx, handle, shell, lab);
}

/// Where Tab `tab`'s pane is drawn (it may be easing towards its place), and its place.
fn shown_and_place(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> (f64, f64) {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).unwrap().clone();
        pane.update(cx, |p, _| {
            let view = p.view_mut();
            (view.shown_position(), view.position().0)
        })
    })
}

fn gliding(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> bool {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).unwrap().clone();
        pane.read(cx).view().is_gliding()
    })
}

/// A frame 1/60 s after the last, on the wall clock (the glide's) and the executor's (the
/// flash's).
fn sixtieth(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    let tick = std::time::Duration::from_secs_f64(1.0 / 60.0);
    std::thread::sleep(tick);
    cx.executor().advance_clock(tick);
    frame(cx, handle);
}

/// Port of motion_tests `with_motion_a_link_set_jump_eases_into_place_and_flashes_the_target_verse`:
/// with motion, a jump in TB is at its new place at once and drawn easing there, every frame
/// closer and none past it, landing where it jumped; the flash on the target verse fades out,
/// and HNUM, following, flashes too. The egui test counts the glide's frames on its simulated
/// clock; the glide here runs on the wall clock, so its length is
/// `reading.rs`'s `keyboard_scrolling_and_jumps_ease_unless_motion_is_reduced`.
#[gpui_kit::test]
fn with_motion_a_link_set_jump_eases_into_place_and_flashes_the_target_verse(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, tb, hn) = linked(cx, "link-motion");
    run(cx, &shell, "view.reduce_motion", json!({ "on": false }));
    settle(cx, handle, &shell);
    let (start, _) = shown_and_place(cx, &shell, tb);
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 30:12" }),
    );
    let (_, to) = shown_and_place(cx, &shell, tb);
    assert!(to > start + 20.0, "a jump down the page: {start} → {to}");
    assert_eq!(location(cx, &shell, tb), ge(30, 12));
    let mut shown = vec![start];
    let mut flashes = Vec::new();
    for _ in 0..200 {
        sixtieth(cx, handle);
        shown.push(shown_and_place(cx, &shell, tb).0);
        flashes.push(flash_alpha(cx, &shell, tb));
        if !gliding(cx, &shell, tb) {
            break;
        }
    }
    assert!(shown.len() > 2, "it eased over frames: {shown:?}");
    assert!(shown.windows(2).all(|w| w[1] >= w[0] - 1e-3), "{shown:?}");
    assert!(shown.iter().all(|y| *y <= to + 1e-3), "{shown:?}");
    assert!(
        (shown.last().unwrap() - to).abs() < 0.5,
        "lands where it jumped: {shown:?}"
    );
    assert!(flashes[0] > 0.0, "no flash drawn: {flashes:?}");
    for _ in 0..10 {
        sixtieth(cx, handle);
        flashes.push(flash_alpha(cx, &shell, tb));
    }
    assert!(flashes.last() < flashes.first(), "it fades: {flashes:?}");
    assert!(
        flashing(cx, &shell, hn).is_some(),
        "the follower flashes too"
    );
    close(cx, handle, shell, lab);
}

/// Port of motion_tests `reduce_motion_makes_every_change_instant`, its jump flash: with Reduce
/// motion the flash holds at full strength, then goes at once, woken by its timer. (The egui
/// test also checks that no frame is asked for meanwhile: GPUI's window asks for frames for
/// its own controls too, so that is not checkable here.)
/// (Its jump and Page Down landing in their frame are `reading.rs`'s
/// `keyboard_scrolling_and_jumps_ease_unless_motion_is_reduced`, its new Panel
/// `keyboard_navigation.rs`'s `with_motion_a_new_panel_settles_in_and_reduce_motion_makes_it_instant`;
/// a wheel step and a menu's scale have no GPUI counterpart: the wheel is not smoothed, and
/// menus do not scale in.)
#[gpui_kit::test]
fn reduce_motion_makes_every_change_instant(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, _hn) = linked(cx, "link-reduced");
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 30:12" }),
    );
    frame(cx, handle);
    assert!(!gliding(cx, &shell, tb));
    let (shown, place) = shown_and_place(cx, &shell, tb);
    assert_eq!(shown, place, "the jump lands at once");
    let full = flash_alpha(cx, &shell, tb);
    assert!(full > 0.0, "the target verse is flashed");
    let step = std::time::Duration::from_secs_f64(obs_reading::reading_tokens::motion::FLASH / 4.0);
    cx.executor().advance_clock(step);
    frame(cx, handle);
    assert_eq!(flash_alpha(cx, &shell, tb), full, "the flash does not fade");
    // Its timer wakes the pane when the flash is over.
    cx.executor().advance_clock(step * 3);
    cx.run_until_parked();
    frame(cx, handle);
    assert_eq!(flash_alpha(cx, &shell, tb), 0.0, "then it goes at once");
    assert_eq!(flashing(cx, &shell, tb), None);
    close(cx, handle, shell, lab);
}
