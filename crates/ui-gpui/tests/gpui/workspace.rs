//! The Workspace on GPUI (#385): the engine's Panels and Tabs in `gpui-base`'s dock, driven
//! headlessly (#379). Each test is a port of an egui test's behaviour, named in its doc line.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::base::dock::{DockPlacement, InsertTarget, PaneRef, PanelId as DockPanelId};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Axis, Bounds, Entity, InputEvent as _, Modifiers,
    MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, TestAppContext, point, px,
    size,
};
use obs_engine::persist::LayoutNode;
use obs_engine::{TabId, TabKind};
use obs_ui_gpui::Shell;
use obs_ui_gpui::workspace::groups_below;
use serde_json::json;
use support::Driver;

fn open_with(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
) -> (AnyWindowHandle, Entity<Shell>) {
    cx.update(|cx| {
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
    })
}

fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (session, lab) = support::session(name);
    let (handle, shell) = open_with(cx, session);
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

/// Draw frames until the dock and the engine have settled.
fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..3 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn run(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    id: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let out = s.run(id, &params);
            cx.notify();
            out
        })
    })
    .unwrap_or_else(|| panic!("{id} failed"))
}

/// The dock's tab groups, each as its engine Tabs, in order.
fn dock_groups(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<Vec<TabId>> {
    cx.update(|cx| {
        let s = shell.read(cx);
        let dock = s
            .dock()
            .expect("the dock is made with the first frame")
            .read(cx);
        let tree = dock.layout(DockPlacement::Center).unwrap();
        groups_below(tree.root())
            .into_iter()
            .map(|(_, panels, _)| {
                panels
                    .iter()
                    .filter_map(|p| s.dock_map().tabs.get(p).copied())
                    .collect::<Vec<_>>()
            })
            .filter(|g| !g.is_empty())
            .collect()
    })
}

/// The engine's Panels, each as its Tabs, in the dock's order.
fn engine_groups(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<Vec<TabId>> {
    let mut groups: Vec<Vec<TabId>> = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .panels()
            .map(|(_, t)| t.to_vec())
            .collect()
    });
    groups.sort();
    groups
}

fn sorted(mut v: Vec<Vec<TabId>>) -> Vec<Vec<TabId>> {
    v.sort();
    v
}

fn tab_of(cx: &mut TestAppContext, shell: &Entity<Shell>, kind: TabKind) -> TabId {
    cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind == kind)
            .map(|t| t.id)
            .unwrap_or_else(|| panic!("no {kind:?} Tab"))
    })
}

/// Port of shell_tests `default_layout_has_bible_and_library_panels`: the default arrangement
/// is the ★ Bible in one Panel, in Link set A, and the Library and Word Info in a Panel to its
/// right, with Home on top on the first run (no Last session, #178); the dock shows what the
/// engine has.
#[gpui_kit::test]
fn the_default_layout_puts_the_bible_beside_the_library_and_word_info(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-default");
    cx.update(|cx| shell.update(cx, |s, _| s.restore_at_launch()));
    settle(cx, handle);
    let groups = dock_groups(cx, &shell);
    assert_eq!(sorted(groups.clone()), engine_groups(cx, &shell));
    assert!(groups.len() >= 2, "two Panels at least: {groups:?}");
    let (bible, link, focused) = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        let bible = ws.tabs().find(|t| t.kind.is_reading()).unwrap();
        (bible.id, bible.link, ws.focused())
    });
    assert_eq!(link, Some('A'));
    let home = tab_of(cx, &shell, TabKind::Home);
    assert_eq!(focused, Some(home), "Home opens on top at the first launch");
    assert!(
        groups[0].contains(&bible),
        "the Bible's Panel is first: {groups:?}"
    );
    let library = tab_of(cx, &shell, TabKind::Library);
    assert!(groups[1..].iter().any(|g| g.contains(&library)));
    close(cx, handle, shell, lab);
}

/// Port of shell_tests `default_layout_has_a_bible_and_a_tools_panel`: Reset Layout (the egui
/// `reset_layout`) puts the Bible alone in the left Panel and the Library and Word Info in the
/// right one, the Library showing (egui's #50) and the Bible focused (#399).
#[gpui_kit::test]
fn reset_layout_shows_the_library_beside_the_bible_and_focuses_the_bible(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-reset");
    run(cx, &shell, "layout.reset", json!({}));
    settle(cx, handle);
    let groups = dock_groups(cx, &shell);
    assert_eq!(sorted(groups.clone()), engine_groups(cx, &shell));
    let kinds: Vec<Vec<TabKind>> = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        groups
            .iter()
            .map(|g| g.iter().map(|t| ws.tab(*t).unwrap().kind.clone()).collect())
            .collect()
    });
    assert_eq!(kinds.len(), 2, "{kinds:?}");
    assert!(
        kinds[0].len() == 1 && kinds[0][0].is_reading(),
        "the Bible alone on the left: {kinds:?}"
    );
    assert_eq!(
        kinds[1],
        [TabKind::Library, TabKind::Tool(obs_engine::Tool::WordInfo)]
    );
    let bible = groups[0][0];
    let library = groups[1][0];
    let (focused, active, link) = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        let right = ws.panel_of(library).unwrap();
        (
            ws.focused(),
            ws.active_in(right),
            ws.tab(bible).unwrap().link,
        )
    });
    assert_eq!(focused, Some(bible), "the Bible keeps the keyboard");
    assert_eq!(link, Some('A'));
    assert_eq!(active, Some(library), "the engine shows the Library");
    // The dock shows it too: the right group's active Tab is the Library.
    let shown = cx.update(|cx| {
        let s = shell.read(cx);
        let dock = s.dock().unwrap().read(cx);
        let tree = dock.layout(DockPlacement::Center).unwrap();
        groups_below(tree.root())
            .into_iter()
            .filter_map(|(_, panels, active_ix)| {
                panels
                    .get(active_ix)
                    .and_then(|p| s.dock_map().tabs.get(p).copied())
            })
            .collect::<Vec<_>>()
    });
    assert!(shown.contains(&library), "the dock shows {shown:?}");
    assert!(!shown.contains(&groups[1][1]), "Word Info is behind");
    close(cx, handle, shell, lab);
}

/// Port of resource_tabs_tests `split_opens_beside_the_focused_panel`: `split` opens a new
/// Panel to the right of the focused one; a plain open goes into the Panel it is remembered in.
#[gpui_kit::test]
fn opening_with_split_makes_a_new_panel_to_the_right(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-split");
    let kjv = run(cx, &shell, "resource.open", json!({ "id": "kjv-strongs" }))["tab"]
        .as_u64()
        .unwrap();
    settle(cx, handle);
    let bsb = run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "bsb", "split": true }),
    )["tab"]
        .as_u64()
        .unwrap();
    settle(cx, handle);
    let groups = dock_groups(cx, &shell);
    assert_eq!(groups, vec![vec![TabId(kjv)], vec![TabId(bsb)]]);
    assert_eq!(sorted(groups), engine_groups(cx, &shell));
    // The arrangement saved in Layouts: a row of the two Panels.
    let arrangement = cx.update(|cx| shell.read(cx).session().workspace.arrangement.clone());
    assert!(
        matches!(&arrangement, Some(LayoutNode::Row { children }) if children.len() == 2),
        "{arrangement:?}"
    );
    close(cx, handle, shell, lab);
}

/// The left edge of each reading pane in `tabs`, and the dock's width.
fn pane_lefts(cx: &mut TestAppContext, shell: &Entity<Shell>, tabs: &[TabId]) -> (Vec<f32>, f32) {
    cx.update(|cx| {
        let s = shell.read(cx);
        let lefts = tabs
            .iter()
            .map(|t| f32::from(s.pane(*t).unwrap().read(cx).bounds().origin.x))
            .collect();
        (
            lefts,
            f32::from(s.dock().unwrap().read(cx).bounds().size.width),
        )
    })
}

/// #455, the egui Shell's `attach_beside`: a Tab opened beside a Panel in a row joins that
/// row as a Panel of its own, and the row is shared as egui_tiles shares it (the new Panel
/// gets a weight of 1.0, the others keep theirs), rather than halving the Panel it was
/// opened beside. Two equal Panels and a third beside the second: three thirds.
/// Resizing a divider preserves the total, so resizing and then adding can give 4:2:3.
#[gpui_kit::test]
fn a_tab_opened_beside_a_panel_in_a_row_gets_a_share_of_the_row(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-beside-row");
    let tab = |v: serde_json::Value| TabId(v["tab"].as_u64().unwrap());
    let kjv = tab(run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "kjv-strongs" }),
    ));
    settle(cx, handle);
    let split = |cx: &mut TestAppContext, id: &str| {
        let t = tab(run(
            cx,
            &shell,
            "resource.open",
            json!({ "id": id, "split": true }),
        ));
        settle(cx, handle);
        t
    };
    let bsb = split(cx, "bsb");
    let grace = split(cx, "tagnt-grace");
    assert_eq!(
        dock_groups(cx, &shell),
        vec![vec![kjv], vec![bsb], vec![grace]]
    );
    assert_eq!(sorted(dock_groups(cx, &shell)), engine_groups(cx, &shell));
    let arrangement = cx.update(|cx| shell.read(cx).session().workspace.arrangement.clone());
    assert!(
        matches!(&arrangement, Some(LayoutNode::Row { children }) if children.len() == 3),
        "one row of three: {arrangement:?}"
    );
    let (x, width) = pane_lefts(cx, &shell, &[kjv, bsb, grace]);
    let third = width / 3.0;
    assert!(
        (x[1] - x[0] - third).abs() < 2.0 && (x[2] - x[1] - third).abs() < 2.0,
        "thirds of {width}: {x:?}"
    );

    // A row of two thirds and one third, then a Tab beside the third.
    let row = cx.update(|cx| {
        let s = shell.read(cx);
        let tree = s
            .dock()
            .unwrap()
            .read(cx)
            .layout(DockPlacement::Center)
            .unwrap();
        let (group, ..) = groups_below(tree.root())[0];
        obs_ui_gpui::workspace::parent_of(tree.root(), group).unwrap()
    });
    run(cx, &shell, "tab.close", json!({ "tab": grace.0 }));
    settle(cx, handle);
    assert_eq!(dock_groups(cx, &shell), vec![vec![kjv], vec![bsb]]);
    let dock = cx.update(|cx| shell.read(cx).dock().unwrap().clone());
    cx.update_window(handle, |_, window, cx| {
        dock.update(cx, |d, cx| {
            d.set_split_sizes(
                row,
                vec![px(width * 2.0 / 3.0), px(width / 3.0)],
                window,
                cx,
            )
        })
    })
    .unwrap();
    settle(cx, handle);
    let (x, _) = pane_lefts(cx, &shell, &[kjv, bsb]);
    assert!(
        (x[1] - x[0] - width * 2.0 / 3.0).abs() < 2.0,
        "two thirds and a third: {x:?}"
    );
    cx.update(|cx| {
        shell.update(cx, |s, _| s.session_mut().workspace.user_focused(bsb));
    });
    let love = split(cx, "tagnt-love");
    assert_eq!(
        dock_groups(cx, &shell),
        vec![vec![kjv], vec![bsb], vec![love]]
    );
    let (x, _) = pane_lefts(cx, &shell, &[kjv, bsb, love]);
    assert!(
        (x[1] - x[0] - width * 4.0 / 9.0).abs() < 2.0
            && (x[2] - x[1] - width * 2.0 / 9.0).abs() < 2.0,
        "4/9, 2/9 and 1/3 of {width}: {x:?}"
    );
    close(cx, handle, shell, lab);
}

/// These two saved rows draw alike before insertion. Their raw totals are different,
/// so placing another Tab beside the same Panel produces different widths and saved shares.
#[gpui_kit::test]
fn equal_looking_saved_rows_keep_their_distinct_weights_when_splitting(cx: &mut TestAppContext) {
    for (name, a, b) in [("reset", 2.0, 1.0), ("normalized", 4.0 / 3.0, 2.0 / 3.0)] {
        let (mut session, lab) = support::session(name);
        let mut open_tab = |id, split| {
            TabId(
                session
                    .run("resource.open", &json!({"id": id, "split": split}))
                    .unwrap()["tab"]
                    .as_u64()
                    .unwrap(),
            )
        };
        let kjv = open_tab("kjv-strongs", false);
        let bsb = open_tab("bsb", true);
        let panel = |tab: TabId| LayoutNode::Panel {
            panel: session.workspace.panel_of(tab).unwrap().0,
            tabs: vec![tab.0],
            active: Some(tab.0),
        };
        session.workspace.arrangement = Some(LayoutNode::Row {
            children: vec![(panel(kjv), a), (panel(bsb), b)],
        });
        session.run("layout.save", &json!({"name": name})).unwrap();
        let (handle, shell) = open_with(cx, session);
        settle(cx, handle);
        run(cx, &shell, "layout.restore", json!({"name": name}));
        settle(cx, handle);
        let (before, width) = pane_lefts(cx, &shell, &[kjv, bsb]);
        assert!(
            (before[1] - before[0] - width * 2.0 / 3.0).abs() < 3.0,
            "{name}: {before:?}"
        );
        cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(bsb)));
        let c = TabId(
            run(
                cx,
                &shell,
                "resource.open",
                json!({"id": "tagnt-grace", "split": true}),
            )["tab"]
                .as_u64()
                .unwrap(),
        );
        settle(cx, handle);
        let (after, _) = pane_lefts(cx, &shell, &[kjv, bsb, c]);
        let total = a + b + 1.0;
        assert!(
            (after[1] - after[0] - width * a / total).abs() < 3.0,
            "{name}: {after:?}"
        );
        assert!(
            (after[2] - after[1] - width * b / total).abs() < 3.0,
            "{name}: {after:?}"
        );
        let weights = cx.update(|cx| match &shell.read(cx).session().workspace.arrangement {
            Some(LayoutNode::Row { children }) => {
                children.iter().map(|(_, s)| *s).collect::<Vec<_>>()
            }
            other => panic!("expected a row: {other:?}"),
        });
        assert_eq!(weights.len(), 3);
        assert!(
            weights
                .iter()
                .zip([a, b, 1.0])
                .all(|(actual, want)| (actual - want).abs() < 0.02),
            "{name}: {weights:?}"
        );
        close(cx, handle, shell, lab);
    }
}

/// The egui Shell's `attach_beside` with no Panel to go beside (no focused Tab) wraps the
/// whole tree in a new 1:1 split, and egui_tiles' simplify merges a root that runs the same
/// way into it: the old row's weights are scaled to sum 1 and the new Panel gets 1, so a
/// saved 2:1 row becomes [2/3, 1/3, 1], drawn 1/3 : 1/6 : 1/2 (review of #493). The dock
/// keeps a split at its root even with one child: under a one-child Column the row is
/// still egui's root.
#[gpui_kit::test]
fn a_tab_opened_beside_the_whole_dock_shares_it_as_egui_wraps_its_root(cx: &mut TestAppContext) {
    for one_child in [false, true] {
        let name = if one_child {
            "beside-one-child-root"
        } else {
            "beside-root"
        };
        let (mut session, lab) = support::session(name);
        let mut open_tab = |id, split| {
            TabId(
                session
                    .run("resource.open", &json!({"id": id, "split": split}))
                    .unwrap()["tab"]
                    .as_u64()
                    .unwrap(),
            )
        };
        let kjv = open_tab("kjv-strongs", false);
        let bsb = open_tab("bsb", true);
        let below = open_tab("tagnt-grace", true);
        let panel = |tab: TabId| LayoutNode::Panel {
            panel: session.workspace.panel_of(tab).unwrap().0,
            tabs: vec![tab.0],
            active: Some(tab.0),
        };
        let row = LayoutNode::Row {
            children: vec![(panel(kjv), 2.0), (panel(bsb), 1.0)],
        };
        // Closing the Panel below the row leaves the dock's Column root with one child.
        session.workspace.arrangement = Some(LayoutNode::Column {
            children: vec![(row, 1.0), (panel(below), 1.0)],
        });
        session.run("layout.save", &json!({"name": name})).unwrap();
        let (handle, shell) = open_with(cx, session);
        settle(cx, handle);
        run(cx, &shell, "layout.restore", json!({"name": name}));
        settle(cx, handle);
        // No focused Tab: `placement_for` puts a split beside nothing, the whole dock.
        cx.update(|cx| {
            shell.update(cx, |s, _| {
                let ws = &mut s.session_mut().workspace;
                let mut snap = ws.snapshot();
                snap.focused = None;
                ws.restore(snap);
            })
        });
        settle(cx, handle);
        run(cx, &shell, "tab.close", json!({"tab": below.0}));
        settle(cx, handle);
        if !one_child {
            // Rebuilt from the saved arrangement, the row is the dock's root itself.
            let rebuilt = cx.update(|cx| shell.read(cx).session().workspace.snapshot());
            cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.restore(rebuilt)));
            settle(cx, handle);
        }
        cx.update(|cx| {
            let dock = shell.read(cx).dock().unwrap().read(cx);
            let root = dock.layout(DockPlacement::Center).unwrap().root();
            let PaneRef::Split { axis, children, .. } = root.kind() else {
                panic!("{name}: the dock's root is a split");
            };
            let want = if one_child {
                (Axis::Vertical, 1)
            } else {
                (Axis::Horizontal, 2)
            };
            assert_eq!((axis, children.len()), want, "{name}");
        });
        assert_eq!(
            cx.update(|cx| shell.read(cx).session().workspace.focused()),
            None
        );
        let c = TabId(
            run(
                cx,
                &shell,
                "resource.open",
                json!({"id": "tagnt-love", "split": true}),
            )["tab"]
                .as_u64()
                .unwrap(),
        );
        settle(cx, handle);
        let (after, width) = pane_lefts(cx, &shell, &[kjv, bsb, c]);
        assert!(
            (after[1] - after[0] - width / 3.0).abs() < 3.0,
            "{name}: {after:?} of {width}"
        );
        assert!(
            (after[2] - after[1] - width / 6.0).abs() < 3.0,
            "{name}: {after:?} of {width}"
        );
        let weights = cx.update(|cx| match &shell.read(cx).session().workspace.arrangement {
            Some(LayoutNode::Row { children }) => {
                children.iter().map(|(_, s)| *s).collect::<Vec<_>>()
            }
            other => panic!("{name}: expected a row: {other:?}"),
        });
        assert_eq!(weights.len(), 3, "{name}");
        assert!(
            weights
                .iter()
                .zip([2.0 / 3.0, 1.0 / 3.0, 1.0])
                .all(|(actual, want)| (actual - want).abs() < 0.02),
            "{name}: {weights:?}"
        );
        close(cx, handle, shell, lab);
    }
}

/// Each split of the dock, outermost first: its axis and its children's sizes in points.
fn split_sizes(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<(Axis, Vec<f32>)> {
    fn walk(n: &gpui_kit::base::dock::PaneNode, out: &mut Vec<(Axis, Vec<f32>)>) {
        if let PaneRef::Split {
            axis,
            children,
            sizes,
        } = n.kind()
        {
            out.push((
                axis,
                sizes.iter().map(|s| s.map_or(0.0, f32::from)).collect(),
            ));
            for c in children {
                walk(c, out);
            }
        }
    }
    cx.update(|cx| {
        let dock = shell.read(cx).dock().unwrap().read(cx);
        let mut out = Vec::new();
        walk(dock.layout(DockPlacement::Center).unwrap().root(), &mut out);
        out
    })
}

/// The #494 review's P2 4, the egui Shell's `attach_beside` one level out: Reopen closed Tab
/// brings a Panel back on the right of the row its neighbour `b` is now in, Column[Row[a, b],
/// c]. The walk stops at that row, which runs the new Panel's way: egui wraps the row with the
/// Panel 1:1 in the row's slot of the column (`replace_child`, so the slot weighs egui_tiles'
/// default 1.0 and `c` keeps its 1.0), and simplify merges the row into the wrapper, a 2:1 row
/// becoming [2/3, 1/3, 1]. A 3:1 column is then 1:1 (`Reshare::Merge` with a row holding the
/// wrapper, `sizes_with_wrapper`), rather than keeping the row's three quarters.
#[gpui_kit::test]
fn a_tab_reopened_beside_a_row_a_level_out_shares_it_as_egui_wraps_and_merges(
    cx: &mut TestAppContext,
) {
    let name = "reopen-beside-row";
    let (mut session, lab) = support::session(name);
    let mut open_tab = |id, split| {
        TabId(
            session
                .run("resource.open", &json!({"id": id, "split": split}))
                .unwrap()["tab"]
                .as_u64()
                .unwrap(),
        )
    };
    let a = open_tab("kjv-strongs", false);
    let b = open_tab("bsb", true);
    let c = open_tab("tagnt-grace", true);
    let x = open_tab("tagnt-love", true);
    let panel = |ws: &obs_engine::Workspace, tab: TabId| LayoutNode::Panel {
        panel: ws.panel_of(tab).unwrap().0,
        tabs: vec![tab.0],
        active: Some(tab.0),
    };
    // `x` on the right of a column ending in `b`: Recently closed remembers it beside `b`, a
    // level out.
    let ws = &session.workspace;
    let arrangement = LayoutNode::Row {
        children: vec![
            (
                LayoutNode::Column {
                    children: vec![
                        (
                            LayoutNode::Row {
                                children: vec![(panel(ws, a), 1.0), (panel(ws, c), 1.0)],
                            },
                            1.0,
                        ),
                        (panel(ws, b), 1.0),
                    ],
                },
                1.0,
            ),
            (panel(ws, x), 1.0),
        ],
    };
    session.workspace.arrangement = Some(arrangement);
    session.run("layout.save", &json!({"name": name})).unwrap();
    let (handle, shell) = open_with(cx, session);
    settle(cx, handle);
    run(cx, &shell, "layout.restore", json!({"name": name}));
    settle(cx, handle);
    run(cx, &shell, "tab.close", json!({"tab": x.0}));
    settle(cx, handle);
    // Then `b` is beside `a` in a 2:1 row, over `c` in a 3:1 column.
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            let ws = &mut s.session_mut().workspace;
            let mut snap = ws.snapshot();
            snap.layout = Some(LayoutNode::Column {
                children: vec![
                    (
                        LayoutNode::Row {
                            children: vec![(panel(ws, a), 2.0), (panel(ws, b), 1.0)],
                        },
                        3.0,
                    ),
                    (panel(ws, c), 1.0),
                ],
            });
            ws.restore(snap);
        })
    });
    settle(cx, handle);
    let near = |sizes: &[f32], want: &[f32]| {
        let total: f32 = sizes.iter().sum();
        sizes.len() == want.len()
            && (sizes.iter().zip(want)).all(|(s, w)| (s / total - w).abs() < 0.01)
    };
    let splits = split_sizes(cx, &shell);
    assert!(
        matches!(&splits[..], [(Axis::Vertical, column), (Axis::Horizontal, _)]
            if near(column, &[0.75, 0.25])),
        "the column is 3:1 first: {splits:?}"
    );
    run(cx, &shell, "tab.reopen_closed", json!({}));
    settle(cx, handle);
    let x = cx.update(|cx| shell.read(cx).session().workspace.focused().unwrap());
    let (lefts, width) = pane_lefts(cx, &shell, &[a, b, x]);
    assert!(
        (lefts[1] - lefts[0] - width / 3.0).abs() < 3.0,
        "{lefts:?} of {width}"
    );
    assert!(
        (lefts[2] - lefts[1] - width / 6.0).abs() < 3.0,
        "{lefts:?} of {width}"
    );
    // The row merged into the wrapper, [2/3, 1/3, 1]; the wrapper's slot of the column 1.0,
    // as `c`'s.
    let splits = split_sizes(cx, &shell);
    assert!(
        matches!(&splits[..], [(Axis::Vertical, column), (Axis::Horizontal, row)]
            if near(column, &[0.5, 0.5]) && near(row, &[1.0 / 3.0, 1.0 / 6.0, 0.5])),
        "{splits:?}"
    );
    let (row, column) = cx.update(|cx| match &shell.read(cx).session().workspace.arrangement {
        Some(LayoutNode::Column { children }) => match children.as_slice() {
            [
                (LayoutNode::Row { children: row }, r),
                (LayoutNode::Panel { .. }, c),
            ] => (row.iter().map(|(_, s)| *s).collect::<Vec<_>>(), (*r, *c)),
            other => panic!("expected Column[Row, c]: {other:?}"),
        },
        other => panic!("expected a column: {other:?}"),
    });
    assert!(
        row.iter()
            .zip([2.0 / 3.0, 1.0 / 3.0, 1.0])
            .all(|(actual, want)| (actual - want).abs() < 0.02)
            && row.len() == 3,
        "{row:?}"
    );
    assert!((column.0 / column.1 - 1.0).abs() < 0.02, "{column:?}");
    close(cx, handle, shell, lab);
}

/// A dock wrapper is not a weighted split. A nested split replaced by its only child,
/// on the other hand, keeps its slot in the outer row and must keep that slot's weight.
#[gpui_kit::test]
fn closing_a_split_keeps_only_the_surviving_layout_weights(cx: &mut TestAppContext) {
    for nested in [false, true] {
        let name = if nested { "nested-close" } else { "root-close" };
        let (mut session, lab) = support::session(name);
        let mut open_tab = |id| {
            TabId(
                session
                    .run("resource.open", &json!({"id": id, "split": true}))
                    .unwrap()["tab"]
                    .as_u64()
                    .unwrap(),
            )
        };
        let a = open_tab("kjv-strongs");
        let b = open_tab("bsb");
        let c = nested.then(|| open_tab("tagnt-grace"));
        let panel = |tab: TabId| LayoutNode::Panel {
            panel: session.workspace.panel_of(tab).unwrap().0,
            tabs: vec![tab.0],
            active: Some(tab.0),
        };
        let children = if let Some(c) = c {
            vec![
                (
                    LayoutNode::Column {
                        children: vec![(panel(a), 1.0), (panel(b), 1.0)],
                    },
                    2.0,
                ),
                (panel(c), 1.0),
            ]
        } else {
            vec![(panel(a), 2.0), (panel(b), 1.0)]
        };
        session.workspace.arrangement = Some(LayoutNode::Row { children });
        session.run("layout.save", &json!({"name": name})).unwrap();
        let (handle, shell) = open_with(cx, session);
        settle(cx, handle);
        run(cx, &shell, "layout.restore", json!({"name": name}));
        settle(cx, handle);
        run(cx, &shell, "tab.close", json!({"tab": b.0}));
        settle(cx, handle);
        let weights = |cx: &mut TestAppContext| {
            cx.update(|cx| match &shell.read(cx).session().workspace.arrangement {
                Some(LayoutNode::Row { children }) => {
                    children.iter().map(|(_, share)| *share).collect::<Vec<_>>()
                }
                Some(LayoutNode::Panel { .. }) => Vec::new(),
                other => panic!("unexpected arrangement: {other:?}"),
            })
        };
        let check = |actual: Vec<f32>, want: &[f32]| {
            assert_eq!(actual.len(), want.len(), "{name}: {actual:?}");
            assert!(
                actual.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.02),
                "{name}: {actual:?}, expected {want:?}"
            );
        };
        check(weights(cx), if nested { &[2.0, 1.0] } else { &[] });
        cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(a)));
        run(
            cx,
            &shell,
            "resource.open",
            json!({"id": "tagnt-love", "split": true}),
        );
        settle(cx, handle);
        check(
            weights(cx),
            if nested {
                &[2.0, 1.0, 1.0]
            } else {
                &[1.0, 1.0]
            },
        );
        close(cx, handle, shell, lab);
    }
}

/// After two closes the dock splices an inner row into its outer wrapper. The inner
/// weights, not the wrapper's discarded slot or normalized weights, control new tabs.
#[gpui_kit::test]
fn promoting_a_row_after_two_closes_keeps_its_weights(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("promoted-row");
    let mut add = |id| {
        TabId(
            session
                .run("resource.open", &json!({"id": id, "split": true}))
                .unwrap()["tab"]
                .as_u64()
                .unwrap(),
        )
    };
    let (a, b, c, d) = (
        add("kjv-strongs"),
        add("bsb"),
        add("tagnt-grace"),
        add("tagnt-love"),
    );
    let panel = |tab: TabId| LayoutNode::Panel {
        panel: session.workspace.panel_of(tab).unwrap().0,
        tabs: vec![tab.0],
        active: Some(tab.0),
    };
    let inner = LayoutNode::Row {
        children: vec![(panel(a), 3.0), (panel(b), 1.0)],
    };
    let column = LayoutNode::Column {
        children: vec![(inner, 2.0), (panel(c), 1.0)],
    };
    session.workspace.arrangement = Some(LayoutNode::Row {
        children: vec![(column, 2.0), (panel(d), 1.0)],
    });
    session
        .run("layout.save", &json!({"name": "Promote"}))
        .unwrap();
    let (handle, shell) = open_with(cx, session);
    settle(cx, handle);
    run(cx, &shell, "layout.restore", json!({"name": "Promote"}));
    settle(cx, handle);
    for tab in [d, c] {
        run(cx, &shell, "tab.close", json!({"tab": tab.0}));
        settle(cx, handle);
    }
    let weights = |cx: &mut TestAppContext| {
        cx.update(|cx| match &shell.read(cx).session().workspace.arrangement {
            Some(LayoutNode::Row { children }) => children
                .iter()
                .map(|(_, weight)| *weight)
                .collect::<Vec<_>>(),
            other => panic!("expected promoted row: {other:?}"),
        })
    };
    let check = |actual: Vec<f32>, want: &[f32]| {
        assert_eq!(actual.len(), want.len());
        assert!(
            actual.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.02),
            "{actual:?}, expected {want:?}"
        );
    };
    check(weights(cx), &[3.0, 1.0]);
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(b)));
    let next = TabId(
        run(
            cx,
            &shell,
            "resource.open",
            json!({"id": "tagnt-love", "split": true}),
        )["tab"]
            .as_u64()
            .unwrap(),
    );
    settle(cx, handle);
    check(weights(cx), &[3.0, 1.0, 1.0]);
    let (left, width) = pane_lefts(cx, &shell, &[a, b, next]);
    assert!(
        (left[2] - left[0] - width * 0.8).abs() < 3.0,
        "{left:?} of {width}"
    );
    close(cx, handle, shell, lab);
}

/// egui's `attach_beside` wraps a Panel whose row runs the other way in a new column, which
/// takes the Panel's place in the row with egui_tiles' default weight of 1.0: the Panel's
/// own weight is not carried over. Reopen closed Tab puts a Tab closed from a column back
/// below its neighbour, so a row of 2:1 becomes 1:1.
#[gpui_kit::test]
fn a_tab_opened_below_a_panel_in_a_row_wraps_it_in_a_column_of_weight_one(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("wrap-below");
    let mut add = |id| {
        TabId(
            session
                .run("resource.open", &json!({"id": id, "split": true}))
                .unwrap()["tab"]
                .as_u64()
                .unwrap(),
        )
    };
    let (a, x, b) = (add("kjv-strongs"), add("bsb"), add("tagnt-grace"));
    let panel = |tab: TabId| LayoutNode::Panel {
        panel: session.workspace.panel_of(tab).unwrap().0,
        tabs: vec![tab.0],
        active: Some(tab.0),
    };
    let column = LayoutNode::Column {
        children: vec![(panel(a), 1.0), (panel(x), 1.0)],
    };
    session.workspace.arrangement = Some(LayoutNode::Row {
        children: vec![(column, 2.0), (panel(b), 1.0)],
    });
    session
        .run("layout.save", &json!({"name": "Wrap"}))
        .unwrap();
    let (handle, shell) = open_with(cx, session);
    settle(cx, handle);
    run(cx, &shell, "layout.restore", json!({"name": "Wrap"}));
    settle(cx, handle);
    run(cx, &shell, "tab.close", json!({"tab": x.0}));
    settle(cx, handle);
    let arrangement = |cx: &mut TestAppContext| {
        cx.update(|cx| shell.read(cx).session().workspace.arrangement.clone())
    };
    let weights = |node: &LayoutNode| match node {
        LayoutNode::Row { children } | LayoutNode::Column { children } => {
            children.iter().map(|(_, w)| *w).collect::<Vec<_>>()
        }
        LayoutNode::Panel { .. } => Vec::new(),
    };
    let check = |actual: Vec<f32>, want: &[f32]| {
        assert_eq!(actual.len(), want.len(), "{actual:?}");
        assert!(
            actual.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.02),
            "{actual:?}, expected {want:?}"
        );
    };
    check(weights(&arrangement(cx).unwrap()), &[2.0, 1.0]);
    run(cx, &shell, "tab.reopen_closed", json!({}));
    settle(cx, handle);
    let x = tab_of(cx, &shell, TabKind::Resource("bsb".into()));
    let row = arrangement(cx).unwrap();
    let LayoutNode::Row { children } = &row else {
        panic!("expected a row: {row:?}");
    };
    check(weights(&row), &[1.0, 1.0]);
    assert!(
        matches!(&children[0].0, LayoutNode::Column { .. }),
        "{children:?}"
    );
    check(weights(&children[0].0), &[1.0, 1.0]);
    let (left, width) = pane_lefts(cx, &shell, &[a, x, b]);
    assert!(
        (left[1] - left[0]).abs() < 1.0,
        "{left:?}: one above the other"
    );
    assert!(
        (left[2] - left[0] - width / 2.0).abs() < 3.0,
        "{left:?} of {width}: half the row"
    );
    close(cx, handle, shell, lab);
}

/// Port of recently_closed_tests `close_then_reopen_restores_tab_in_its_panel`: the Tab's ×
/// closes it (the engine is told, and Recently closed has it); Reopen closed Tab brings it
/// back into the dock.
#[gpui_kit::test]
fn the_close_button_closes_a_tab_and_reopen_brings_it_back(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-close");
    run(cx, &shell, "resource.open", json!({ "id": "kjv-strongs" }));
    let bsb = run(cx, &shell, "resource.open", json!({ "id": "bsb" }))["tab"]
        .as_u64()
        .unwrap();
    settle(cx, handle);
    let title = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(TabId(bsb))
            .unwrap()
            .title
            .clone()
    });
    cx.update_window(handle, |_, window, cx| {
        window.click_label(&format!("Close {title}"), cx);
    })
    .unwrap();
    settle(cx, handle);
    let gone = cx.update(|cx| shell.read(cx).session().workspace.tab(TabId(bsb)).is_none());
    assert!(gone, "the × closed the Tab in the engine");
    assert!(
        dock_groups(cx, &shell)
            .iter()
            .all(|g| !g.contains(&TabId(bsb)))
    );
    run(cx, &shell, "tab.reopen_closed", json!({}));
    settle(cx, handle);
    let bsb_again = tab_of(cx, &shell, TabKind::Resource("bsb".into()));
    assert!(
        dock_groups(cx, &shell)
            .iter()
            .any(|g| g.contains(&bsb_again))
    );
    assert_eq!(sorted(dock_groups(cx, &shell)), engine_groups(cx, &shell));
    close(cx, handle, shell, lab);
}

/// Port of drag_drop_tests `dragging_a_tab_onto_another_panel_moves_it`: a Tab dropped on
/// another Panel moves there (the dock's own drop, as a drag ends), and the engine follows.
#[gpui_kit::test]
fn a_tab_dropped_on_another_panel_moves_there(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-drag");
    let kjv = TabId(
        run(cx, &shell, "resource.open", json!({ "id": "kjv-strongs" }))["tab"]
            .as_u64()
            .unwrap(),
    );
    let bsb = TabId(
        run(
            cx,
            &shell,
            "resource.open",
            json!({ "id": "bsb", "split": true }),
        )["tab"]
            .as_u64()
            .unwrap(),
    );
    settle(cx, handle);
    cx.update_window(handle, |_, window, cx| {
        let (dock, id, node) = {
            let s = shell.read(cx);
            let dock = s.dock().unwrap().clone();
            let id = DockPanelId::from(s.dock_map().views[&bsb].entity_id());
            let kjv_id = DockPanelId::from(s.dock_map().views[&kjv].entity_id());
            let node = dock
                .read(cx)
                .layout(DockPlacement::Center)
                .unwrap()
                .find_panel_node(kjv_id)
                .unwrap();
            (dock, id, node)
        };
        dock.update(cx, |d, cx| {
            d.move_panel(
                id,
                InsertTarget::Tabs {
                    node,
                    ix: None,
                    activate: true,
                },
                window,
                cx,
            );
        });
    })
    .unwrap();
    settle(cx, handle);
    assert_eq!(dock_groups(cx, &shell), vec![vec![kjv, bsb]]);
    assert_eq!(engine_groups(cx, &shell), vec![vec![kjv, bsb]]);
    close(cx, handle, shell, lab);
}

/// #432: a Tab dragged with the pointer (press on its tab, move with the button held, let go)
/// to the bottom edge of another Panel splits that Panel: the Tab gets a new Panel under it, as
/// egui_tiles drops a tile at a tile's edge. While it is dragged over the edge, the drop
/// preview shows the half of the Panel it would take, lapis-washed (egui_tiles' default).
#[gpui_kit::test]
fn a_tab_dragged_by_the_pointer_to_another_panels_edge_splits_it(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-pointer-drag");
    let tab = |v: serde_json::Value| TabId(v["tab"].as_u64().unwrap());
    let kjv = tab(run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "kjv-strongs" }),
    ));
    let bsb = tab(run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "bsb", "split": true }),
    ));
    let beside = cx.update(|cx| shell.read(cx).session().workspace.panel_of(bsb).unwrap());
    let grace = tab(run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "tagnt-grace", "panel": beside.0 }),
    ));
    settle(cx, handle);
    assert_eq!(
        sorted(dock_groups(cx, &shell)),
        sorted(vec![vec![kjv], vec![bsb, grace]])
    );
    let title = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tab(grace).unwrap().title.clone()
    });
    let from = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            (window.find_all_by_role(Role::Tab).into_iter())
                .find(|e| e.label() == Some(title.as_str()))
                .unwrap()
                .bounds()
                .center()
        })
        .unwrap();
    // Low in the KJV's Panel: its bottom edge.
    let kjv_pane = cx.update(|cx| shell.read(cx).pane(kjv).unwrap().read(cx).bounds());
    let to = point(
        kjv_pane.center().x,
        kjv_pane.origin.y + kjv_pane.size.height * 0.9,
    );
    drag_to(cx, handle, from, to);
    let (preview, placement) = obs_ui_gpui::workspace::observed::drop_preview()
        .expect("the KJV's Panel shows where the Tab would go");
    assert_eq!(placement, Some(gpui_kit::base::Placement::Bottom));
    // The lower half of the Panel, its full width.
    assert!(
        preview.origin.y > kjv_pane.origin.y + kjv_pane.size.height * 0.3
            && preview.bottom() >= kjv_pane.bottom() - px(1.0),
        "{preview:?} in {kjv_pane:?}"
    );
    assert!(
        preview.size.width >= kjv_pane.size.width - px(1.0),
        "{preview:?}"
    );
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: to,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    settle(cx, handle);
    assert!(
        obs_ui_gpui::workspace::observed::drop_preview().is_none(),
        "the preview goes with the drop"
    );
    // A Panel of its own, under the KJV's, in the dock and in the engine.
    assert_eq!(
        sorted(dock_groups(cx, &shell)),
        sorted(vec![vec![kjv], vec![bsb], vec![grace]])
    );
    assert_eq!(sorted(dock_groups(cx, &shell)), engine_groups(cx, &shell));
    let (k, g) = cx.update(|cx| {
        let s = shell.read(cx);
        (
            s.pane(kjv).unwrap().read(cx).bounds(),
            s.pane(grace).unwrap().read(cx).bounds(),
        )
    });
    assert!(g.origin.y >= k.bottom(), "{g:?} is under {k:?}");
    assert!(
        (g.center().x - k.center().x).abs() < px(2.0),
        "{g:?} in {k:?}'s column"
    );
    close(cx, handle, shell, lab);
}

/// Press the primary button at `from` and move, held, to `to` in steps (a drag begins).
fn drag_to(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    from: Point<Pixels>,
    to: Point<Pixels>,
) {
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(from, cx);
        window.pointer_down(from, cx);
        for i in 1..=20 {
            let t = i as f32 / 20.0;
            let at = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            window.dispatch_event(
                MouseMoveEvent {
                    position: at,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
}

/// Port of resource_tabs_tests `typing_a_reference_in_the_header_box_goes_there`: the header
/// box takes a reference and Enter goes to it (`tab.go`).
#[gpui_kit::test]
fn the_header_box_goes_to_a_typed_reference(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-go");
    let bsb = TabId(
        run(cx, &shell, "resource.open", json!({ "id": "bsb" }))["tab"]
            .as_u64()
            .unwrap(),
    );
    settle(cx, handle);
    let title = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(bsb)
            .unwrap()
            .title
            .clone()
    });
    let label = format!("Go to a reference in {title}");
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let field = window.find_by_label(&label);
        assert_eq!(field.role(), Some(Role::TextInput));
        window.click_label(&label, cx);
        // Select all: Cmd-A on macOS, Ctrl-A elsewhere.
        window.press("secondary-a", cx);
        window.type_text("Gen 1:3", cx);
        window.press("enter", cx);
    })
    .unwrap();
    settle(cx, handle);
    let at = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(bsb)
            .unwrap()
            .history
            .current()
    });
    assert_eq!(at.map(|v| (v.chapter, v.verse)), Some((1, 3)));
    close(cx, handle, shell, lab);
}

/// Port of shell_tests `layout_save_asks_for_a_name`: saving a Layout without a name asks for
/// one; the name typed is saved; restoring it rebuilds the dock; renaming and deleting work.
#[gpui_kit::test]
fn layouts_save_restore_rename_and_delete(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-layouts");
    let kjv = TabId(
        run(cx, &shell, "resource.open", json!({ "id": "kjv-strongs" }))["tab"]
            .as_u64()
            .unwrap(),
    );
    run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "bsb", "split": true }),
    );
    settle(cx, handle);
    // No name: the prompt.
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run("layout.save", &json!({}));
            cx.notify();
        })
    });
    settle(cx, handle);
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Layout name", cx);
        window.type_text("Study", cx);
        window.click_label("Save", cx);
    })
    .unwrap();
    settle(cx, handle);
    let names = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            shell
                .read(cx)
                .session()
                .user
                .as_ref()
                .unwrap()
                .layouts()
                .unwrap()
        })
    };
    assert!(names(cx).contains(&"Study".to_string()), "{:?}", names(cx));
    // Another arrangement, then the Layout back.
    run(cx, &shell, "tab.close", json!({ "tab": kjv.0 }));
    settle(cx, handle);
    assert_eq!(dock_groups(cx, &shell).len(), 1);
    run(cx, &shell, "layout.restore", json!({ "name": "Study" }));
    settle(cx, handle);
    let groups = dock_groups(cx, &shell);
    assert_eq!(groups.len(), 2, "{groups:?}");
    assert_eq!(sorted(groups), engine_groups(cx, &shell));
    run(
        cx,
        &shell,
        "layout.rename",
        json!({ "name": "Study", "to": "Reading" }),
    );
    assert!(names(cx).contains(&"Reading".to_string()));
    run(cx, &shell, "layout.delete", json!({ "name": "Reading" }));
    assert!(!names(cx).contains(&"Reading".to_string()));
    close(cx, handle, shell, lab);
}

/// Layout compatibility: a Layout written by the engine as the egui Shell writes it (its
/// `record_layout` sets the arrangement from egui_tiles: a row of Panels with egui's shares,
/// Panel ids its own) restores in GPUI with the same Panels and Tabs.
#[gpui_kit::test]
fn a_layout_saved_by_the_egui_shell_restores_in_gpui(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("ws-egui-layout");
    let a = session
        .run("resource.open", &json!({ "id": "kjv-strongs" }))
        .unwrap()["tab"]
        .as_u64()
        .unwrap();
    let b = session
        .run("resource.open", &json!({ "id": "bsb", "split": true }))
        .unwrap()["tab"]
        .as_u64()
        .unwrap();
    let c = session.run("library.open", &json!({})).unwrap()["tab"]
        .as_u64()
        .unwrap();
    // What egui's `dock_node` writes: Panel ids from its tiles, shares 2:1, a column inside.
    let panel_of = |t: u64| session.workspace.panel_of(TabId(t)).unwrap().0;
    session.workspace.arrangement = Some(LayoutNode::Row {
        children: vec![
            (
                LayoutNode::Panel {
                    panel: panel_of(a),
                    tabs: vec![a],
                    active: Some(a),
                },
                2.0,
            ),
            (
                LayoutNode::Column {
                    children: vec![
                        (
                            LayoutNode::Panel {
                                panel: panel_of(b),
                                tabs: vec![b],
                                active: Some(b),
                            },
                            1.0,
                        ),
                        (
                            LayoutNode::Panel {
                                panel: panel_of(c),
                                tabs: vec![c],
                                active: Some(c),
                            },
                            1.0,
                        ),
                    ],
                },
                1.0,
            ),
        ],
    });
    session
        .run("layout.save", &json!({ "name": "From egui" }))
        .unwrap();
    let (handle, shell) = open_with(cx, session);
    settle(cx, handle);
    run(cx, &shell, "layout.restore", json!({ "name": "From egui" }));
    settle(cx, handle);
    let groups = dock_groups(cx, &shell);
    assert_eq!(groups.len(), 3, "{groups:?}");
    assert_eq!(sorted(groups), engine_groups(cx, &shell));
    let arrangement = cx.update(|cx| shell.read(cx).session().workspace.arrangement.clone());
    assert!(
        matches!(&arrangement, Some(LayoutNode::Row { children })
            if children.len() == 2 && matches!(children[1].0, LayoutNode::Column { .. })),
        "{arrangement:?}"
    );
    // The proportions come back too: 2:1 on screen, and 2:1 in the arrangement saved again.
    let Some(LayoutNode::Row { children }) = &arrangement else {
        unreachable!()
    };
    let ratio = children[0].1 / children[1].1;
    assert!((ratio - 2.0).abs() < 0.1, "shares {children:?}");
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        // Where B's reading pane starts: its Panel's left edge (its header's first controls
        // are the link chip and, since #383, the Contents button).
        let pane = shell.read(cx).pane(TabId(b)).expect("B's pane").clone();
        let x = f32::from(pane.read(cx).bounds().origin.x);
        let width = obs_ui_gpui::tokens::WINDOW_WIDTH;
        assert!(
            (x / width - 2.0 / 3.0).abs() < 0.05,
            "the second Panel starts at {x} of {width}"
        );
    })
    .unwrap();
    close(cx, handle, shell, lab);
}

/// `with_every_tab`: a Tab the arrangement leaves out goes into its Panel's node, or a new
/// Panel at the right, so the dock shows every Tab the engine has.
#[test]
fn an_arrangement_missing_a_tab_gets_it_back() {
    use obs_engine::PanelId;
    use obs_ui_gpui::workspace::with_every_tab;
    let arrangement = Some(LayoutNode::Panel {
        panel: 1,
        tabs: vec![10],
        active: Some(10),
    });
    let panels = vec![
        (PanelId(1), vec![TabId(10), TabId(11)], Some(TabId(10))),
        (PanelId(2), vec![TabId(12)], Some(TabId(12))),
    ];
    let node = with_every_tab(arrangement, &panels).unwrap();
    assert_eq!(
        node.panels(),
        vec![(1, vec![10, 11], Some(10)), (2, vec![12], Some(12))]
    );
    assert!(matches!(node, LayoutNode::Row { .. }));
}

/// The Panel's Tab strip: each Tab's tab is a Tab (AccessKit) named by its title, and the
/// keyboard reaches it (its focus ring shows then, `focus_visible`).
#[gpui_kit::test]
fn the_tab_strip_has_named_tabs_the_keyboard_reaches(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-strip");
    let bsb = TabId(
        run(cx, &shell, "resource.open", json!({ "id": "bsb" }))["tab"]
            .as_u64()
            .unwrap(),
    );
    settle(cx, handle);
    let title = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tab(bsb).unwrap().title.clone()
    });
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let tabs = window.find_all_by_role(Role::Tab);
        assert!(
            tabs.iter().any(|t| t.label() == Some(title.as_str())),
            "a Tab named {title}"
        );
        let focused = |window: &mut gpui_kit::Window| {
            window
                .find_all_by_role(Role::Tab)
                .into_iter()
                .find(|t| t.label() == Some(title.as_str()))
                .and_then(|t| t.focused())
        };
        window.click_label(&format!("Back in {title}"), cx);
        assert_eq!(focused(window), Some(false));
        // Back along the keyboard order, from the header to the strip's tab.
        let mut reached = false;
        for _ in 0..6 {
            window.press("shift-tab", cx);
            window.frame(cx);
            if focused(window) == Some(true) {
                reached = true;
                break;
            }
        }
        assert!(reached, "Shift-Tab moves the keyboard to the strip's tab");
    })
    .unwrap();
    close(cx, handle, shell, lab);
}

/// The Last session is written as the Workspace changes once the launch has restored it
/// (`Shell::restore_at_launch`), as egui writes it from its first frame, and a new Shell
/// restores it. Never before: the window's first frame is drawn before the restore, and a save
/// then would write an empty Workspace over the Last session about to be restored.
#[gpui_kit::test]
fn the_last_session_is_written_once_the_launch_has_restored_it(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "ws-session");
    settle(cx, handle);
    let saved = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            shell
                .read(cx)
                .session()
                .user
                .as_ref()
                .unwrap()
                .last_session()
                .unwrap()
        })
    };
    assert_eq!(saved(cx), None, "not before the launch's Workspace");
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.restore_at_launch();
            cx.notify();
        })
    });
    settle(cx, handle);
    run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "kjv-strongs", "split": true }),
    );
    settle(cx, handle);
    let json = saved(cx).expect("written as the Workspace changes");
    assert!(json.contains("kjv-strongs"), "{json}");
    let mut again = support::reopen(&lab);
    assert!(again.restore_last_session());
    assert!(
        (again.workspace.tabs()).any(|t| t.kind == TabKind::Resource("kjv-strongs".into())),
        "a new Shell restores it"
    );
    drop(again);
    close(cx, handle, shell, lab);
}

/// Ports the per-frame half of `report_problem_tests.rs::the_last_session_is_saved_within_a_second_of_a_change_so_a_crash_keeps_it`
/// (the egui Shell saves at the end of every frame, at most once a second): a Tab that moved
/// with nothing else done (no Panel or Tab changed) is in the Last session within a second, so
/// a crash keeps where it was.
#[gpui_kit::test]
fn a_tab_moved_with_nothing_else_done_is_saved_within_a_second(cx: &mut TestAppContext) {
    use obs_scripture::{Book, Verse};
    let (handle, shell, lab) = open(cx, "ws-moved-save");
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.restore_at_launch();
            s.run("tour.skip", &json!({}));
            cx.notify();
        })
    });
    settle(cx, handle);
    let pane = cx
        .update_window(handle, |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.open_reading("bsb", Some("Gen 1:1"), window, cx).unwrap()
            })
        })
        .unwrap();
    settle(cx, handle);
    let tab = tab_of(cx, &shell, TabKind::Resource("bsb".into()));
    let to = Verse::new(Book::Genesis, 1, 3);
    cx.update(|cx| pane.update(cx, |p, _| assert!(p.jump_to_now(to))));
    settle(cx, handle);
    let here = cx.update(|cx| {
        (shell.read(cx).session().workspace.tab(tab)).and_then(|t| t.history.current())
    });
    assert_eq!(here, Some(to), "the Tab is where its pane moved");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    // The app stops without quitting (a crash): what is saved is what was written as it ran.
    let mut saved = support::reopen(&lab);
    assert!(saved.restore_last_session());
    let at = (saved.workspace.tabs())
        .find(|t| t.kind == TabKind::Resource("bsb".into()))
        .and_then(|t| t.history.current());
    assert_eq!(at, Some(to));
    drop(saved);
    drop(pane);
    cx.update(|cx| shell.update(cx, |s, _| s.set_save_session(false)));
    close(cx, handle, shell, lab);
}

/// ADR 0025 (frames only while the app is busy): once the save a change queued is made, the
/// idle app asks for nothing more: its timer neither notifies the Shell nor asks for a frame,
/// so the save does not wake the next one, and no timer is left armed. New (#527 review); the
/// egui test's "nothing left to save" (`repaint_delay` back to `MAX`) is
/// `report_problem_tests.rs::the_last_session_is_saved_within_a_second_of_a_change_so_a_crash_keeps_it`.
#[gpui_kit::test]
fn once_the_last_session_is_saved_the_idle_app_draws_no_frames_and_arms_no_timers(
    cx: &mut TestAppContext,
) {
    use obs_scripture::{Book, Verse};
    // Reduce motion: the jump's flash fades on the executor's clock, which stands still here
    // between the seconds the test moves it on; reduced, it holds, then its timer ends it.
    let (mut session, lab) = support::session("ws-idle-save");
    session.appearance.reduce_motion = true;
    let (handle, shell) = open_with(cx, session);
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.restore_at_launch();
            s.run("tour.skip", &json!({}));
            cx.notify();
        })
    });
    settle(cx, handle);
    let pane = cx
        .update_window(handle, |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.open_reading("bsb", Some("Gen 1:1"), window, cx).unwrap()
            })
        })
        .unwrap();
    settle(cx, handle);
    let to = Verse::new(Book::Genesis, 1, 3);
    cx.update(|cx| pane.update(cx, |p, _| assert!(p.jump_to_now(to))));
    settle(cx, handle);
    // The save the move queued is made when its second is up; what else the move started
    // (the frames GPUI's controls ask for, the jump's flash) is let finish.
    for _ in 0..3 {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        scheduled_frames(cx, handle);
    }
    let mut saved = support::reopen(&lab);
    assert!(saved.restore_last_session());
    let at = (saved.workspace.tabs())
        .find(|t| t.kind == TabKind::Resource("bsb".into()))
        .and_then(|t| t.history.current());
    assert_eq!(at, Some(to), "the move is saved");
    drop(saved);
    // From here the app idles: no notify (which draws a frame), no frame asked for, and no
    // timer armed, however long it waits.
    let notified = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counter = notified.clone();
    let _watch = cx.update(|cx| cx.observe(&shell, move |_, _| counter.set(counter.get() + 1)));
    for _ in 0..5 {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        let asked = cx
            .update_window(handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        assert_eq!(asked, 0, "a frame was asked for while idle");
    }
    assert_eq!(notified.get(), 0, "the Shell was notified while idle");
    let dispatcher = cx.executor().dispatcher().clone();
    let test = dispatcher.as_test().expect("the test dispatcher");
    assert!(
        !test.advance_clock_to_next_timer(),
        "a timer is left armed while idle"
    );
    drop(pane);
    cx.update(|cx| shell.update(cx, |s, _| s.set_save_session(false)));
    close(cx, handle, shell, lab);
}

/// Only the frames GPUI itself schedules (no forced redraw, unlike [`settle`]): those the
/// window asked for, one at a time, until it asks for none. Animations that run on the wall
/// clock get time to end between frames.
fn scheduled_frames(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..400 {
        cx.run_until_parked();
        let asked = cx
            .update_window(handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        cx.run_until_parked();
        if asked == 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the window kept asking for frames");
}

/// A Workspace's arrangement with each Panel as its Tabs' kinds: the same in both UIs, whose
/// Panel and Tab ids are their own.
#[derive(Debug, PartialEq)]
enum Shape {
    Panel(Vec<TabKind>),
    Row(Vec<Shape>),
    Column(Vec<Shape>),
}

fn shape_of(ws: &obs_engine::Workspace) -> Shape {
    fn node(n: &LayoutNode, ws: &obs_engine::Workspace) -> Shape {
        let kids =
            |children: &Vec<(LayoutNode, f32)>| children.iter().map(|(c, _)| node(c, ws)).collect();
        match n {
            LayoutNode::Panel { tabs, .. } => Shape::Panel(
                tabs.iter()
                    .map(|t| {
                        ws.tab(TabId(*t))
                            .expect("a Tab of the Workspace")
                            .kind
                            .clone()
                    })
                    .collect(),
            ),
            LayoutNode::Row { children } => Shape::Row(kids(children)),
            LayoutNode::Column { children } => Shape::Column(kids(children)),
        }
    }
    node(ws.arrangement.as_ref().expect("an arrangement"), ws)
}

/// The shares of the arrangement's top row (or column), as fractions of its whole.
fn top_shares(ws: &obs_engine::Workspace) -> Vec<f32> {
    match ws.arrangement.as_ref() {
        Some(LayoutNode::Row { children } | LayoutNode::Column { children }) => {
            let total: f32 = children.iter().map(|(_, w)| w).sum();
            children.iter().map(|(_, w)| w / total).collect()
        }
        _ => vec![1.0],
    }
}

/// `n` frames of the egui Shell in a 1400 × 900 window, as the egui app draws them.
fn egui_frames(shell: &mut obs_ui_egui::Shell, ctx: &egui::Context, n: usize) {
    for i in 0..n {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, 900.0),
            )),
            time: Some(i as f64 / 60.0),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| shell.ui(ui));
        out.textures_delta.clear();
    }
}

fn egui_context() -> egui::Context {
    let ctx = egui::Context::default();
    obs_ui_egui::theme::install(&ctx);
    ctx
}

fn close_shares(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.02)
}

/// New (#401 RC trial: falling back to egui reads what GPUI wrote): the Last session and a
/// Layout the GPUI app writes restore in the egui Shell with the same Panels, the same Tabs in
/// each, the same rows and columns and their shares, and egui keeps them as it draws them.
#[gpui_kit::test]
fn a_last_session_and_a_layout_written_by_gpui_restore_in_the_egui_shell(cx: &mut TestAppContext) {
    let (session, lab) = support::session("ws-gpui-to-egui");
    let (handle, shell) = open_with(cx, session);
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.restore_at_launch();
            s.run("tour.skip", &json!({}));
            cx.notify();
        })
    });
    settle(cx, handle);
    run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "kjv-strongs", "split": true }),
    );
    settle(cx, handle);
    run(cx, &shell, "layout.save", json!({ "name": "From GPUI" }));
    settle(cx, handle);
    let (gpui_shape, gpui_shares) = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        (shape_of(ws), top_shares(ws))
    });
    assert!(
        matches!(&gpui_shape, Shape::Row(c) if c.len() == 3),
        "{gpui_shape:?}"
    );
    // Quitting writes it.
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();

    let mut egui_shell = obs_ui_egui::Shell::new(support::reopen(&lab));
    assert!(
        egui_shell.restore_or_default(),
        "egui restores the Last session"
    );
    let ctx = egui_context();
    egui_frames(&mut egui_shell, &ctx, 4);
    let ws = &egui_shell.session().workspace;
    assert_eq!(shape_of(ws), gpui_shape, "the Last session in egui");
    assert!(
        close_shares(&top_shares(ws), &gpui_shares),
        "{:?} in egui, {gpui_shares:?} in GPUI",
        top_shares(ws)
    );
    // The Layout too, after egui has changed the Workspace.
    egui_shell.run("layout.reset", &json!({}));
    egui_frames(&mut egui_shell, &ctx, 2);
    assert_ne!(shape_of(&egui_shell.session().workspace), gpui_shape);
    egui_shell
        .run("layout.restore", &json!({ "name": "From GPUI" }))
        .expect("the Layout GPUI saved");
    egui_frames(&mut egui_shell, &ctx, 4);
    let ws = &egui_shell.session().workspace;
    assert_eq!(shape_of(ws), gpui_shape, "the Layout in egui");
    assert!(close_shares(&top_shares(ws), &gpui_shares));
    drop(egui_shell);
    drop(lab);
}

/// New, the other way (`a_layout_saved_by_the_egui_shell_restores_in_gpui` builds egui's
/// arrangement by hand): the Last session the egui Shell writes, from its own tiles, restores in
/// GPUI with the same Panels, Tabs, rows and shares.
#[gpui_kit::test]
fn a_last_session_written_by_the_egui_shell_restores_in_gpui(cx: &mut TestAppContext) {
    let (session, lab) = support::session("ws-egui-to-gpui");
    let mut egui_shell = obs_ui_egui::Shell::new(session);
    egui_shell.restore_at_launch();
    egui_shell.run("tour.skip", &json!({}));
    let ctx = egui_context();
    egui_frames(&mut egui_shell, &ctx, 3);
    egui_shell.run(
        "resource.open",
        &json!({ "id": "kjv-strongs", "split": true }),
    );
    egui_frames(&mut egui_shell, &ctx, 4);
    egui_shell.save_session(true);
    let (egui_shape, egui_shares) = {
        let ws = &egui_shell.session().workspace;
        (shape_of(ws), top_shares(ws))
    };
    assert!(
        matches!(&egui_shape, Shape::Row(c) if c.len() == 3),
        "{egui_shape:?}"
    );
    drop(egui_shell);

    let (handle, shell) = open_with(cx, support::reopen(&lab));
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.restore_at_launch();
            cx.notify();
        })
    });
    settle(cx, handle);
    let (shape, shares) = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        (shape_of(ws), top_shares(ws))
    });
    assert_eq!(shape, egui_shape);
    assert!(
        close_shares(&shares, &egui_shares),
        "{shares:?} versus {egui_shares:?}"
    );
    assert_eq!(sorted(dock_groups(cx, &shell)), engine_groups(cx, &shell));
    close(cx, handle, shell, lab);
}

/// Port of narrow_panels_tests `header_fits_a_narrow_panel`: in a narrow window the header's
/// controls stay reachable (each still exposed with its accessible name).
#[gpui_kit::test]
fn a_narrow_panel_keeps_its_header_controls(cx: &mut TestAppContext) {
    let (session, lab) = support::session("ws-narrow");
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(420.), px(600.)),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let bsb = TabId(
        run(cx, &shell, "resource.open", json!({ "id": "bsb" }))["tab"]
            .as_u64()
            .unwrap(),
    );
    run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "kjv-strongs", "split": true }),
    );
    settle(cx, handle);
    let title = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(bsb)
            .unwrap()
            .title
            .clone()
    });
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        for label in [
            format!("Back in {title}"),
            format!("Go to a reference in {title}"),
            format!("More for {title}"),
            format!("Close {title}"),
        ] {
            let e = window.find_by_label(&label);
            assert!(e.visible(), "{label} is drawn");
        }
    })
    .unwrap();
    close(cx, handle, shell, lab);
}
