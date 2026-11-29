//! Parallel resources (#151) on GPUI (#386): the switcher in a Resource Tab's header (◀, the
//! dropdown, ▶) and Ctrl+[ / Ctrl+], each arriving at the same place in the other Resource.
//! Ported from the egui `parallel_resources_tests.rs`, each test naming the one it ports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use gpui_kit::{AnyWindowHandle, AppContext as _, Bounds, Entity, TestAppContext, point, px, size};
use obs_engine::testing::bibles::{bsb_psalm_3, tahot_psalms};
use obs_engine::{TabId, TabKind};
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
    let (mut session, lab) = support::session(name);
    // The BSB's Psalm 3 in place of its Genesis 1, and TAHOT's Psalms (Hebrew numbering).
    for r in [bsb_psalm_3(), tahot_psalms()] {
        support::add_resource(&mut session, &lab, &r);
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
