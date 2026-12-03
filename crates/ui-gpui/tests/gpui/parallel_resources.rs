//! Parallel resources (#151) on GPUI (#386): the switcher in a Resource Tab's header (◀, the
//! dropdown, ▶) and Ctrl+[ / Ctrl+], each arriving at the same place in the other Resource.
//! Ported from the egui `parallel_resources_tests.rs`, each test naming the one it ports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, ScrollDelta,
    ScrollEvent, TestAppContext, TouchPhase, point, px, size,
};
use obs_engine::testing::bibles::{bsb_psalm_3, tahot_psalms};
use obs_engine::{TabId, TabKind};
use obs_reading::view::TextAnchor;
use obs_scripture::{Book, Verse};
use obs_ui_gpui::Shell;
use obs_ui_gpui::workspace::parallel_labels;
use serde_json::json;
use support::Driver;

fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    open_sized(cx, name, obs_ui_gpui::tokens::WINDOW_WIDTH)
}

/// [`open`], in a window `width` points wide.
fn open_sized(
    cx: &mut TestAppContext,
    name: &str,
    width: f32,
) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    open_with(cx, name, width, &[])
}

/// [`open_sized`], with `extra` in the Library too.
fn open_with(
    cx: &mut TestAppContext,
    name: &str,
    width: f32,
    extra: &[obs_model::Resource],
) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (mut session, lab) = support::session(name);
    // The BSB's Psalm 3 in place of its Genesis 1, and TAHOT's Psalms (Hebrew numbering).
    for r in [bsb_psalm_3(), tahot_psalms()].iter().chain(extra) {
        support::add_resource(&mut session, &lab, r);
    }
    session.appearance.reduce_motion = true;
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(obs_ui_gpui::tokens::WINDOW_HEIGHT)),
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

fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..4 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn ps(chapter: u16, verse: u16) -> Option<Verse> {
    Some(Verse::new(Book::Psalms, chapter, verse))
}

/// The egui tests' `bsb_at_ps_3_1`: the BSB in a Resource Tab at Ps 3:1, the keyboard in its
/// pane.
fn bsb_at_ps_3_1(
    cx: &mut TestAppContext,
    name: &str,
) -> (AnyWindowHandle, Entity<Shell>, support::Lab, TabId) {
    let (handle, shell, lab) = open(cx, name);
    let tab = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            shell.update(cx, |s, cx| {
                s.open_reading("bsb", Some("Ps 3:1"), window, cx).unwrap();
                s.session().workspace.focused().unwrap()
            })
        })
        .unwrap();
    settle(cx, handle);
    (handle, shell, lab, tab)
}

/// What the Tab shows (its Resource and location), and the Verse at the top of its pane.
fn shows(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    tab: TabId,
) -> (String, Option<Verse>, Option<Verse>) {
    cx.update(|cx| {
        let s = shell.read(cx);
        let t = s.session().workspace.tab(tab).unwrap();
        let TabKind::Resource(id) = t.kind.clone() else {
            panic!("not a Resource Tab");
        };
        let current = t.history.current();
        let pane = s.pane(tab).expect("the Tab's pane").clone();
        let top = pane.update(cx, |p, _| {
            assert_eq!(p.resource(), id, "the pane reads the Tab's Resource");
            p.view_mut().current_location()
        });
        (id, current, top)
    })
}

fn bibles(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Vec<String> {
    cx.update(|cx| {
        obs_engine::parallel_resources(shell.read(cx).session(), tab)
            .iter()
            .map(|e| e.manifest.resource_id.clone())
            .collect()
    })
}

fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) {
    cx.update_window(handle, |_, window, cx| window.click_label(label, cx))
        .unwrap();
}

/// Port of parallel_resources_tests
/// `next_button_in_a_bsb_tab_at_ps_3_1_lands_on_tahot_hebrew_ps_3_2_and_back_returns` (the
/// flash on the place it lands comes with #383): ▶ in the BSB at Ps 3:1 shows TAHOT at its
/// Ps 3:2 (Hebrew numbering), in the same Tab and Link set; Back returns to the BSB at Ps 3:1
/// and Forward to TAHOT again.
#[gpui_kit::test]
fn next_button_in_a_bsb_tab_at_ps_3_1_lands_on_tahot_hebrew_ps_3_2_and_back_returns(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, tab) = bsb_at_ps_3_1(cx, "par-next");
    let order = bibles(cx, &shell, tab);
    let at = order.iter().position(|b| b == "bsb").unwrap();
    assert_eq!(
        order.get(at + 1).map(String::as_str),
        Some("tahot"),
        "{order:?}"
    );
    let link = cx.update(|cx| shell.read(cx).session().workspace.tab(tab).unwrap().link);
    let [_, _, next] = parallel_labels("Bibles");
    click(cx, handle, &next);
    settle(cx, handle);
    assert_eq!(shows(cx, &shell, tab), ("tahot".into(), ps(3, 2), ps(3, 2)));
    let (title, link_now) = cx.update(|cx| {
        let t = shell.read(cx).session().workspace.tab(tab).unwrap().clone();
        (t.title.clone(), t.link)
    });
    assert_eq!((title.as_str(), link_now), ("TAHOT", link));
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let field = window.find_by_label("Go to a reference in TAHOT");
        assert_eq!(field.value(), Some("Psalms 3:2"));
        // The dropdown names the new Resource.
        let dropdown = window.find_by_label(&parallel_labels("Bibles")[1]);
        assert!(dropdown.visible());
    })
    .unwrap();
    click(cx, handle, "Back in TAHOT");
    settle(cx, handle);
    assert_eq!(shows(cx, &shell, tab), ("bsb".into(), ps(3, 1), ps(3, 1)));
    let name = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .title
            .clone()
    });
    click(cx, handle, &format!("Forward in {name}"));
    settle(cx, handle);
    assert_eq!(shows(cx, &shell, tab), ("tahot".into(), ps(3, 2), ps(3, 2)));
    close(cx, handle, shell, lab);
}

/// Port of parallel_resources_tests `ctrl_brackets_cycle_through_the_bibles_in_preferred_order`:
/// Ctrl+] and Ctrl+[ go to the next and previous Bible in Preferred order, at the same place;
/// ◀ from the BSB is the Bible before it.
#[gpui_kit::test]
fn ctrl_brackets_cycle_through_the_bibles_in_preferred_order(cx: &mut TestAppContext) {
    let (handle, shell, lab, tab) = bsb_at_ps_3_1(cx, "par-keys");
    let order = bibles(cx, &shell, tab);
    let at = order.iter().position(|b| b == "bsb").unwrap();
    // `secondary-` is the app's Ctrl: Cmd on macOS.
    cx.update_window(handle, |_, window, cx| window.press("secondary-]", cx))
        .unwrap();
    settle(cx, handle);
    assert_eq!(shows(cx, &shell, tab).0, order[at + 1]);
    assert_eq!(shows(cx, &shell, tab).1, ps(3, 2));
    cx.update_window(handle, |_, window, cx| window.press("secondary-[", cx))
        .unwrap();
    settle(cx, handle);
    assert_eq!(shows(cx, &shell, tab), ("bsb".into(), ps(3, 1), ps(3, 1)));
    let [previous, _, _] = parallel_labels("Bibles");
    click(cx, handle, &previous);
    settle(cx, handle);
    assert_eq!(shows(cx, &shell, tab).0, order[at - 1]);
    close(cx, handle, shell, lab);
}

/// Port of parallel_resources_tests
/// `the_dropdown_lists_the_tabs_resource_type_and_switches_to_the_one_chosen`.
#[gpui_kit::test]
fn the_dropdown_lists_the_tabs_resource_type_and_switches_to_the_one_chosen(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, tab) = bsb_at_ps_3_1(cx, "par-dropdown");
    click(cx, handle, &parallel_labels("Bibles")[1]);
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        for row in ["BSB — Berean Standard Bible (test)", "TAHOT — TAHOT (test)"] {
            assert!(window.find_by_label(row).visible(), "{row:?} not listed");
        }
        // Every Bible in the library is listed, and nothing else.
        let rows = window.find_all_by_role(gpui_kit::Role::MenuItem).len();
        assert_eq!(
            rows,
            obs_engine::parallel_resources(shell.read(cx).session(), tab).len()
        );
        window.click_label("TAHOT — TAHOT (test)", cx);
    })
    .unwrap();
    settle(cx, handle);
    assert_eq!(shows(cx, &shell, tab), ("tahot".into(), ps(3, 2), ps(3, 2)));
    close(cx, handle, shell, lab);
}

/// The egui menus (check 5 of the review of #386): the Parallel resources dropdown's menu
/// takes the keyboard on its first Resource, the current one is its selected item, Down moves
/// in it, and Esc closes it with the keyboard back on the dropdown, the Tab unchanged.
#[gpui_kit::test]
fn the_dropdowns_menu_takes_the_keyboard_and_esc_returns_it(cx: &mut TestAppContext) {
    let (handle, shell, lab, tab) = bsb_at_ps_3_1(cx, "par-dropdown-keys");
    let dropdown = parallel_labels("Bibles")[1].clone();
    let at_bsb = bibles(cx, &shell, tab)
        .iter()
        .position(|b| b == "bsb")
        .unwrap();
    // The menu's items, top to bottom: (focused, selected).
    let rows = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.frame(cx);
            let mut rows = window.find_all_by_role(gpui_kit::Role::MenuItem);
            rows.sort_by(|a, b| {
                f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
            });
            (rows.iter())
                .map(|r| (r.focused() == Some(true), r.selected() == Some(true)))
                .collect::<Vec<_>>()
        })
        .unwrap()
    };
    click(cx, handle, &dropdown);
    let open = rows(cx);
    assert!(open.len() > 2);
    assert!(
        open[0].0,
        "the keyboard is not on the first Resource: {open:?}"
    );
    let selected: Vec<_> = (0..open.len()).filter(|&i| open[i].1).collect();
    assert_eq!(selected, [at_bsb], "the BSB is the selected item");
    cx.update_window(handle, |_, window, cx| window.press("down", cx))
        .unwrap();
    assert!(rows(cx)[1].0, "Down did not move to the second Resource");
    cx.update_window(handle, |_, window, cx| window.press("escape", cx))
        .unwrap();
    settle(cx, handle);
    assert!(rows(cx).is_empty(), "Esc left the menu open");
    let on_dropdown = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            window.find_by_label(&dropdown).focused()
        })
        .unwrap();
    assert_eq!(
        on_dropdown,
        Some(true),
        "the keyboard is not back on the dropdown"
    );
    assert_eq!(shows(cx, &shell, tab), ("bsb".into(), ps(3, 1), ps(3, 1)));
    close(cx, handle, shell, lab);
}

/// Port of parallel_resources_tests `a_type_with_one_resource_shows_the_control_disabled`:
/// the only People & places index in the library: ◀, the dropdown and ▶ say there is no
/// other, and do nothing.
#[gpui_kit::test]
fn a_type_with_one_resource_shows_the_control_disabled(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "par-one");
    let tab = cx
        .update(|cx| {
            shell.update(cx, |s, cx| {
                cx.notify();
                s.run("resource.open", &json!({ "id": "tipnr" }))
            })
        })
        .and_then(|v| v["tab"].as_u64())
        .map(TabId)
        .unwrap();
    settle(cx, handle);
    assert_eq!(
        bibles(cx, &shell, tab),
        ["tipnr"],
        "the only one of its type"
    );
    let none = "There are no other People & places indexes in the library";
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let controls: Vec<_> = window
            .elements()
            .into_iter()
            .filter(|e| e.label() == Some(none))
            .collect();
        assert_eq!(controls.len(), 3, "◀, the dropdown and ▶ say so");
        let at = controls[1].bounds().center();
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
        assert!(
            window.find_all_by_role(gpui_kit::Role::MenuItem).is_empty(),
            "no dropdown opened"
        );
    })
    .unwrap();
    settle(cx, handle);
    let kind = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .kind
            .clone()
    });
    assert_eq!(kind, TabKind::Resource("tipnr".into()));
    close(cx, handle, shell, lab);
}

/// Port of parallel_resources_tests
/// `the_reference_box_leaves_room_for_the_parallel_controls_in_a_narrow_panel`: the BSB at
/// Ps 3:1 in a Panel under 430 points wide (TAHOT split off beside it in a narrow window): ◀
/// is beside the reference box, or on the header's second line (#303), never over it, and the
/// Tab menu's ⋯ is in the Panel.
#[gpui_kit::test]
fn the_reference_box_leaves_room_for_the_parallel_controls_in_a_narrow_panel(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open_sized(cx, "par-narrow", 820.0);
    let tab = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            shell.update(cx, |s, cx| {
                s.open_reading("bsb", Some("Ps 3:1"), window, cx).unwrap();
                let tab = s.session().workspace.focused().unwrap();
                s.run("resource.open", &json!({ "id": "tahot", "split": true }))
                    .unwrap();
                tab
            })
        })
        .unwrap();
    settle(cx, handle);
    let (panel, title) = cx.update(|cx| {
        let s = shell.read(cx);
        let title = s.session().workspace.tab(tab).unwrap().title.clone();
        (s.pane(tab).unwrap().read(cx).bounds(), title)
    });
    assert!(panel.size.width < px(430.0), "a narrow Panel: {panel:?}");
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let field = window.find_by_label(&format!("Go to a reference in {title}"));
        assert_eq!(field.value(), Some("Psalms 3:1"));
        let field = field.bounds();
        // The BSB's ◀, not TAHOT's: the one in the BSB's Panel.
        let label = parallel_labels("Bibles")[0].clone();
        let previous = window
            .elements()
            .into_iter()
            .filter(|e| e.label() == Some(label.as_str()))
            .map(|e| e.bounds())
            .find(|b| b.left() >= panel.left() && b.right() <= panel.right() + px(1.0))
            .expect("◀ in the BSB's Panel");
        assert!(
            field.right() <= previous.left() - px(4.0) || previous.top() >= field.bottom(),
            "the box {field:?} overlaps ◀ at {previous:?}"
        );
        let more = window.find_by_label(&format!("More for {title}")).bounds();
        assert!(
            more.left() >= panel.left() && more.right() <= panel.right() + px(1.0),
            "the Tab menu {more:?} is in the Panel {panel:?}"
        );
    })
    .unwrap();
    close(cx, handle, shell, lab);
}

/// Where Tab `tab`'s pane is scrolled (the egui tests' `top_anchor`).
fn top_anchor(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> TextAnchor {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).expect("the Tab's pane").clone();
        pane.update(cx, |p, _| p.view_mut().text_anchor().unwrap())
    })
}

/// The Tab's Resource and location.
fn resource_at(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    tab: TabId,
) -> (String, Option<Verse>) {
    cx.update(|cx| {
        let t = shell.read(cx).session().workspace.tab(tab).unwrap().clone();
        let TabKind::Resource(id) = t.kind else {
            panic!("not a Resource Tab");
        };
        (id, t.history.current())
    })
}

/// The blocks laid out in view in Tab `tab`'s pane, with their tops (the egui tests'
/// `texts_in`: what the pane draws).
fn blocks_in_view(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Vec<(usize, f32)> {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).expect("the Tab's pane").read(cx);
        let height = f32::from(pane.bounds().size.height);
        (pane.view().laid_in_view(height).into_iter())
            .map(|(i, top, _)| (i, top))
            .collect()
    })
}

/// Turn the mouse wheel `dy` points (negative: down the text) over Tab `tab`'s pane, then draw
/// a frame.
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
}

/// Port of parallel_resources_tests
/// `back_across_a_switch_returns_to_the_scroll_position_inside_a_long_commentary_section`
/// (#386 review N3): a Commentary scrolled halfway down a long section switches to another
/// Commentary with ▶, which opens at the section's start; Back returns to the first where it
/// was scrolled, the same text in view, and Forward to the other where it was left.
#[gpui_kit::test]
fn back_across_a_switch_returns_to_the_scroll_position_inside_a_long_commentary_section(
    cx: &mut TestAppContext,
) {
    let long: String = (1..=150)
        .map(|n| format!("Remark {n} on the psalm of flight."))
        .collect::<Vec<_>>()
        .join(" ");
    let commentaries: Vec<obs_model::Resource> = [
        ("tc", "Test Commentary", "TC"),
        ("oc", "Other Commentary", "OC"),
    ]
    .into_iter()
    .map(|(id, title, abbreviation)| {
        obs_engine::testing::commentary(
            id,
            title,
            abbreviation,
            &[
                (
                    obs_scripture::Passage::verse(ps(3, 1).unwrap()),
                    Some("Psalm 3"),
                    &long,
                ),
                (
                    obs_scripture::Passage::verse(ps(4, 1).unwrap()),
                    Some("Psalm 4"),
                    "On the next psalm.",
                ),
            ],
        )
    })
    .collect();
    let (handle, shell, lab) = open_with(
        cx,
        "par-back-scroll",
        obs_ui_gpui::tokens::WINDOW_WIDTH,
        &commentaries,
    );
    settle(cx, handle);
    let tab = cx
        .update(|cx| {
            shell.update(cx, |s, cx| {
                cx.notify();
                s.run("resource.open", &json!({ "id": "tc", "split": true }))
            })
        })
        .and_then(|v| v["tab"].as_u64())
        .map(TabId)
        .unwrap();
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            cx.notify();
            s.run("tab.go", &json!({ "tab": tab.0, "text": "Ps 3:1" }));
        })
    });
    settle(cx, handle);
    let start = top_anchor(cx, &shell, tab);
    // Halfway down the section, with the wheel.
    for _ in 0..6 {
        wheel(cx, handle, &shell, tab, -230.0);
    }
    settle(cx, handle);
    let scrolled = top_anchor(cx, &shell, tab);
    assert_eq!(scrolled.unit, start.unit, "still in the Psalm 3 section");
    assert!(
        scrolled.byte > start.byte + 500,
        "scrolled well into the section: {start:?} → {scrolled:?}"
    );
    assert!(
        scrolled.into > 1.0,
        "part of a line scrolled off: {scrolled:?}"
    );
    assert_eq!(resource_at(cx, &shell, tab), ("tc".into(), ps(3, 1)));
    let seen = blocks_in_view(cx, &shell, tab);

    click(cx, handle, &parallel_labels("Commentaries")[2]);
    settle(cx, handle);
    assert_eq!(resource_at(cx, &shell, tab), ("oc".into(), ps(3, 1)));
    // A switch opens the other Commentary at the section's start.
    assert_eq!(top_anchor(cx, &shell, tab).byte, start.byte);

    click(cx, handle, "Back in OC");
    settle(cx, handle);
    assert_eq!(resource_at(cx, &shell, tab), ("tc".into(), ps(3, 1)));
    let back = top_anchor(cx, &shell, tab);
    assert_eq!((back.unit, back.byte), (scrolled.unit, scrolled.byte));
    assert!(
        (back.into - scrolled.into).abs() < 0.5,
        "{scrolled:?} → {back:?}"
    );
    assert_eq!(
        blocks_in_view(cx, &shell, tab),
        seen,
        "the same text is in view"
    );

    // Forward returns to the other Commentary where it was left.
    click(cx, handle, "Forward in TC");
    settle(cx, handle);
    assert_eq!(resource_at(cx, &shell, tab).0, "oc");
    assert_eq!(top_anchor(cx, &shell, tab).byte, start.byte);
    close(cx, handle, shell, lab);
}

/// Port of panel_fit_tests `a_bible_header_in_a_side_panel_shows_a_whole_reference`
/// (WORKSPACE-MAC-5; egui's case is TAGNT in the side Panel): a Bible in a Panel under 430
/// points wide (TAHOT split off beside the BSB in a narrow window) has a Go-to box that shows
/// a whole reference, with nothing of the header drawn over it and all of the header inside
/// the Panel; its parallel resources and Interlinear go on the header's second line,
/// Interlinear whole.
#[gpui_kit::test]
fn a_bible_header_in_a_narrow_panel_shows_a_whole_reference(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_sized(cx, "par-narrow-header", 820.0);
    let tab = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            shell.update(cx, |s, cx| {
                s.open_reading("bsb", Some("Ps 3:1"), window, cx).unwrap();
                let out = s
                    .run("resource.open", &json!({ "id": "tahot", "split": true }))
                    .unwrap();
                TabId(out["tab"].as_u64().unwrap())
            })
        })
        .unwrap();
    settle(cx, handle);
    let (panel, title) = cx.update(|cx| {
        let s = shell.read(cx);
        let title = s.session().workspace.tab(tab).unwrap().title.clone();
        (s.pane(tab).unwrap().read(cx).bounds(), title)
    });
    assert!(panel.size.width < px(430.0), "a narrow Panel: {panel:?}");
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let field = window.find_by_label(&format!("Go to a reference in {title}"));
        let reference = field.value().unwrap_or_default().to_string();
        assert!(!reference.is_empty(), "the box shows the location");
        let field = field.bounds();
        // The box's text, at the Interface size in the Interface font, fits in it: the box
        // shows it whole (a text field scrolls a longer one).
        let look = obs_ui_gpui::theme::look(cx);
        let font = gpui_kit::font(look.interface_family.clone());
        let run = gpui_kit::TextRun {
            len: reference.len(),
            font,
            color: gpui_kit::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let width = window
            .text_system()
            .shape_line(
                reference.clone().into(),
                px(look.pt(obs_ui_gpui::tokens::text::BODY)),
                &[run],
                None,
            )
            .width;
        assert!(
            width > px(0.0) && width <= field.size.width,
            "the box {field:?} shows {reference:?} whole: {width:?}"
        );
        let header = format!("NamedInteger(\"tab-header\", {})", tab.0);
        let box_path = format!("NamedInteger(\"reference\", {})", tab.0);
        let controls: Vec<_> = window
            .elements()
            .into_iter()
            .filter(|e| e.label().is_some() && e.visible())
            .filter(|e| {
                let path = format!("{:?}", e.path());
                path.contains(&header) && !path.contains(&box_path)
            })
            .collect();
        assert!(controls.len() > 5, "{controls:?}");
        for c in &controls {
            let b = c.bounds();
            assert!(
                !b.intersects(&field),
                "{:?} is drawn over the Go-to box: {b:?} {field:?}",
                c.label()
            );
            assert!(
                b.left() >= panel.left() - px(1.0) && b.right() <= panel.right() + px(1.0),
                "{:?} at {b:?} is inside the Panel {panel:?}",
                c.label()
            );
        }
        let interlinear = controls
            .iter()
            .find(|c| c.label() == Some("Interlinear"))
            .expect("TAHOT's Interlinear")
            .bounds();
        assert!(
            interlinear.top() >= field.bottom(),
            "Interlinear is on the second line: {interlinear:?} {field:?}"
        );
        let parallel = controls
            .iter()
            .find(|c| c.label() == Some(parallel_labels("Bibles")[1].as_str()))
            .expect("TAHOT's parallel resources")
            .bounds();
        assert!(
            parallel.top() >= field.bottom(),
            "the parallel resources are on the second line: {parallel:?} {field:?}"
        );
    })
    .unwrap();
    close(cx, handle, shell, lab);
}
