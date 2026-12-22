//! Every menu, popover, dialog and toast of the GPUI app opens, closes, closes with Escape and
//! gives the keyboard back (#432), on the TestPlatform driver (#379).

use std::time::Duration;

use gpui_base::test_support::ElementSnapshot;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Point, Role, TestAppContext, px,
};
use obs_engine::{TabId, TabKind};
use obs_ui_gpui::Shell;
use serde_json::{Value, json};

use crate::support::{self, Driver as _};

/// The main window over the fixtures' Session, launched as the app launches without the
/// First-run tour or Home over the Tabs; motion is reduced.
struct O {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
}

/// The window: wide enough for the Library and Guides Launchers beside egui's menu bar
/// (#480) and narrow enough to put a Launcher into » ("More launchers"): 1280 points with the
/// bundled fonts (as Linux's test platform lays text out); macOS's test platform lays text out
/// wider, so there it is the egui gallery's 1400.
#[cfg(target_os = "macos")]
const WINDOW_WIDTH: f32 = 1400.0;
#[cfg(not(target_os = "macos"))]
const WINDOW_WIDTH: f32 = obs_ui_gpui::tokens::WINDOW_WIDTH;

fn launch(cx: &mut TestAppContext, name: &str) -> O {
    let (mut session, lab) = support::session(name);
    session.appearance.reduce_motion = true;
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = gpui_kit::Bounds {
            origin: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            size: gpui_kit::size(
                gpui_kit::px(WINDOW_WIDTH),
                gpui_kit::px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let o = O { handle, shell, lab };
    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            s.restore_at_launch();
            if s.session().tour().is_running() {
                s.run("tour.skip", &json!({}));
            }
            let homes: Vec<TabId> = (s.session().workspace.tabs())
                .filter(|tab| tab.kind == TabKind::Home)
                .map(|tab| tab.id)
                .collect();
            for home in homes {
                s.run("tab.close", &json!({ "tab": home.0 }));
            }
        })
    });
    settle(cx, &o);
    o
}

fn close(cx: &mut TestAppContext, o: O) {
    let O { handle, shell, lab } = o;
    drop(shell);
    cx.update_window(handle, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

/// Run queued jobs and draw until no shown pane has a layout pending.
fn settle(cx: &mut TestAppContext, o: &O) {
    for _ in 0..400 {
        cx.update(|cx| o.shell.update(cx, |s, _| s.session().jobs().pump(16)));
        frame(cx, o);
        let busy = cx.update(|cx| {
            let s = o.shell.read(cx);
            let ws = &s.session().workspace;
            ws.tabs().any(|tab| {
                let shown = ws.panel_of(tab.id).and_then(|p| ws.active_in(p)) == Some(tab.id);
                shown
                    && s.pane(tab.id).is_some_and(|p| {
                        p.read(cx).view().has_pending() || p.read(cx).view().is_following()
                    })
            })
        });
        if !busy {
            frame(cx, o);
            frame(cx, o);
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("never settled");
}

fn frame(cx: &mut TestAppContext, o: &O) {
    cx.update_window(o.handle, |_, w, cx| w.frame(cx)).unwrap();
    cx.run_until_parked();
}

fn run(cx: &mut TestAppContext, o: &O, id: &str, params: Value) -> Option<Value> {
    let out = cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            cx.notify();
            s.run(id, &params)
        })
    });
    settle(cx, o);
    out
}

fn elements(cx: &mut TestAppContext, o: &O) -> Vec<ElementSnapshot> {
    cx.update_window(o.handle, |_, w, cx| {
        w.frame(cx);
        w.elements()
    })
    .unwrap()
}

fn labels(cx: &mut TestAppContext, o: &O) -> Vec<String> {
    (elements(cx, o).into_iter())
        .filter(|e| e.visible())
        .map(|e| format!("{:?} {:?}", e.role(), e.label()))
        .collect()
}

fn press(cx: &mut TestAppContext, o: &O, key: &str) {
    cx.update_window(o.handle, |_, w, cx| w.press(key, cx))
        .unwrap();
    settle(cx, o);
}

fn type_text(cx: &mut TestAppContext, o: &O, text: &str) {
    cx.update_window(o.handle, |_, w, cx| w.type_text(text, cx))
        .unwrap();
    settle(cx, o);
}

/// Where the visible element labelled `label` (with `role`, when given) is: the first, top to
/// bottom and left to right.
fn spot(cx: &mut TestAppContext, o: &O, label: &str, role: Option<Role>) -> Point<Pixels> {
    (elements(cx, o).into_iter())
        .find(|e| {
            e.visible() && e.label() == Some(label) && role.is_none_or(|r| e.role() == Some(r))
        })
        .unwrap_or_else(|| panic!("{label:?} is not shown: {:#?}", labels(cx, o)))
        .bounds()
        .center()
}

/// A press of `button` and its release at `at`.
fn click_at(cx: &mut TestAppContext, o: &O, at: Point<Pixels>, button: MouseButton) {
    cx.update_window(o.handle, |_, w, cx| {
        w.pointer_move(at, cx);
        w.dispatch_event(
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
        w.dispatch_event(
            MouseUpEvent {
                button,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        w.frame(cx);
    })
    .unwrap();
    settle(cx, o);
}

fn click(cx: &mut TestAppContext, o: &O, label: &str) {
    let at = spot(cx, o, label, None);
    click_at(cx, o, at, MouseButton::Left);
}

/// A click on the menu bar's menu `title` (not a Launcher of the same name: Tools).
fn click_menu(cx: &mut TestAppContext, o: &O, title: &str) {
    let at = (elements(cx, o).into_iter())
        .find(|e| {
            e.visible()
                && e.label() == Some(title)
                && format!("{:?}", e.path()).contains(&format!("menu-{title}"))
        })
        .unwrap_or_else(|| panic!("no {title} menu"))
        .bounds()
        .center();
    click_at(cx, o, at, MouseButton::Left);
}

fn click_role(cx: &mut TestAppContext, o: &O, label: &str, role: Role) {
    let at = spot(cx, o, label, Some(role));
    click_at(cx, o, at, MouseButton::Left);
}

/// The KJV Tab's reading pane.
fn kjv(cx: &mut TestAppContext, o: &O) -> TabId {
    cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        (ws.tabs())
            .find(|t| t.kind == TabKind::Resource("kjv-strongs".into()))
            .map(|t| t.id)
            .unwrap()
    })
}

/// A click in the KJV's text: the keyboard is in its pane.
fn into_kjv_text(cx: &mut TestAppContext, o: &O) {
    let tab = kjv(cx, o);
    let at = cx.update(|cx| {
        o.shell
            .read(cx)
            .pane(tab)
            .unwrap()
            .read(cx)
            .bounds()
            .center()
    });
    click_at(cx, o, at, MouseButton::Left);
}

/// What has the keyboard: the innermost focused node's role and name.
fn keyboard(cx: &mut TestAppContext, o: &O) -> Option<(Option<Role>, String)> {
    (elements(cx, o).into_iter())
        .filter(|e| e.focused() == Some(true))
        .max_by_key(|e| e.path().len())
        .map(|e| (e.role(), e.label().unwrap_or_default().to_string()))
}

/// Whether a visible element is labelled `name`.
fn shows(cx: &mut TestAppContext, o: &O, name: &str) -> bool {
    (elements(cx, o).into_iter()).any(|e| e.visible() && e.label() == Some(name))
}

/// Whether a menu is open: a menu item is shown.
fn a_menu(cx: &mut TestAppContext, o: &O) -> bool {
    (elements(cx, o).into_iter()).any(|e| {
        e.visible()
            && matches!(
                e.role(),
                Some(Role::MenuItem | Role::MenuItemCheckBox | Role::MenuItemRadio)
            )
    })
}

/// Where the keyboard goes when an overlay closes.
#[derive(Clone, Copy)]
enum Back {
    /// To the control named so (the overlay's opener).
    To(&'static str),
    /// Where it was before the overlay opened (in the KJV's text).
    Before,
}

/// One overlay: its name, how the user opens it, whether it is shown, and where the keyboard
/// goes back to when it closes.
struct Overlay {
    name: &'static str,
    open: fn(&mut TestAppContext, &O),
    shown: fn(&mut TestAppContext, &O) -> bool,
    back: Back,
}

impl Overlay {
    /// A menu or pop-up, which a press outside closes, as egui's popups; a dialog or window
    /// stays (an egui `Window` stays open on a click elsewhere).
    fn is_menu(&self) -> bool {
        !DIALOGS.contains(&self.name)
    }
}

/// The overlays of [`every_overlay`] that are dialogs and windows.
const DIALOGS: [&str; 15] = [
    "Save layout as",
    "Rename layout",
    "Visual filters",
    "Move Note",
    "Edit Collection",
    "About",
    "Remove a Resource",
    "Import a Resource",
    "Customize toolbar",
    "Fonts",
    "Highlight styles",
    "Theme editor",
    "Copy verses",
    "New Collection",
    "Report a problem",
];

/// Every menu, popover and dialog the main window opens over the default Workspace (KJV, the
/// Library and Word Info).
fn every_overlay() -> Vec<Overlay> {
    vec![
        Overlay {
            name: "File menu",
            open: |cx, o| click_menu(cx, o, "File"),
            shown: |cx, o| shows(cx, o, "Save Layout as…"),
            back: Back::To("File"),
        },
        Overlay {
            name: "Edit menu",
            open: |cx, o| click_menu(cx, o, "Edit"),
            shown: a_menu,
            back: Back::To("Edit"),
        },
        Overlay {
            name: "View menu",
            open: |cx, o| click_menu(cx, o, "View"),
            shown: a_menu,
            back: Back::To("View"),
        },
        Overlay {
            name: "Go menu",
            open: |cx, o| click_menu(cx, o, "Go"),
            shown: a_menu,
            back: Back::To("Go"),
        },
        Overlay {
            name: "Tools menu",
            open: |cx, o| click_menu(cx, o, "Tools"),
            shown: a_menu,
            back: Back::To("Tools"),
        },
        Overlay {
            name: "Window menu",
            open: |cx, o| click_menu(cx, o, "Window"),
            shown: a_menu,
            back: Back::To("Window"),
        },
        Overlay {
            name: "Help menu",
            open: |cx, o| click_menu(cx, o, "Help"),
            shown: |cx, o| shows(cx, o, "Credits"),
            back: Back::To("Help"),
        },
        Overlay {
            name: "Toolbar menu",
            open: |cx, o| {
                let at = spot(cx, o, "Move the toolbar", None);
                click_at(cx, o, at, MouseButton::Right);
            },
            shown: a_menu,
            // The press gave the grip the keyboard, as a press does any control's.
            back: Back::To("Move the toolbar"),
        },
        Overlay {
            name: "More launchers",
            open: |cx, o| click(cx, o, "More launchers"),
            shown: a_menu,
            back: Back::To("More launchers"),
        },
        Overlay {
            name: "Library pane",
            open: |cx, o| click_role(cx, o, "Library", Role::Button),
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).toolbar().open.is_some()),
            back: Back::To("Library"),
        },
        Overlay {
            name: "Guides pane",
            open: |cx, o| click_role(cx, o, "Guides", Role::Button),
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).toolbar().open.is_some()),
            back: Back::To("Guides"),
        },
        Overlay {
            name: "Library pane, searching (its key)",
            open: |cx, o| {
                press(cx, o, "alt-l");
                type_text(cx, o, "kjv");
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).toolbar().open.is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Guides pane, a Guide's box picked (its key)",
            open: |cx, o| {
                press(cx, o, "alt-g");
                press(cx, o, "down");
                type_text(cx, o, "Ps 23");
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).toolbar().open.is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Tools pane (its key)",
            open: |cx, o| press(cx, o, "alt-t"),
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).toolbar().open.is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Layouts pane (its key)",
            open: |cx, o| press(cx, o, "alt-y"),
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).toolbar().open.is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Command box",
            open: |cx, o| {
                press(cx, o, "secondary-l");
                type_text(cx, o, "gen 1");
            },
            shown: |cx, o| {
                (elements(cx, o).iter()).any(|e| {
                    e.visible() && e.label() == Some(obs_ui_gpui::command_box::DROPDOWN_LABEL)
                })
            },
            back: Back::Before,
        },
        Overlay {
            name: "+ menu",
            open: |cx, o| click(cx, o, PLUS),
            shown: a_menu,
            back: Back::To(PLUS),
        },
        Overlay {
            name: "Link set menu",
            open: |cx, o| click(cx, o, "Link set A for KJV"),
            shown: |cx, o| shows(cx, o, "Link set B"),
            back: Back::To("Link set A for KJV"),
        },
        Overlay {
            name: "Parallel resources chooser",
            open: |cx, o| click(cx, o, "Show another of your Bibles here"),
            shown: |cx, o| a_menu(cx, o),
            back: Back::To("Show another of your Bibles here"),
        },
        Overlay {
            name: "Filters menu",
            open: |cx, o| click(cx, o, obs_ui_gpui::filters::FILTERS_IN_TAB),
            shown: |cx, o| a_menu(cx, o),
            back: Back::To(obs_ui_gpui::filters::FILTERS_IN_TAB),
        },
        Overlay {
            name: "Text size popover (Aa)",
            open: |cx, o| click(cx, o, "Text size for KJV"),
            shown: |cx, o| shows(cx, o, "Smaller text for KJV"),
            back: Back::To("Text size for KJV"),
        },
        Overlay {
            name: "Tab menu (⋯)",
            open: |cx, o| click(cx, o, "More for KJV"),
            shown: |cx, o| shows(cx, o, "Close Tab"),
            back: Back::To("More for KJV"),
        },
        Overlay {
            name: "Tab menu, Add to Favorites folder",
            open: |cx, o| {
                click(cx, o, "More for KJV");
                click(cx, o, obs_ui_gpui::favorites::ADD_TO_FOLDER);
            },
            shown: |cx, o| shows(cx, o, obs_ui_gpui::favorites::NEW_FOLDER),
            back: Back::To("More for KJV"),
        },
        Overlay {
            name: "Tab right-click menu",
            open: |cx, o| {
                let at = spot(cx, o, "KJV", Some(Role::Tab));
                click_at(cx, o, at, MouseButton::Right);
            },
            shown: |cx, o| shows(cx, o, "Link set B"),
            back: Back::To("KJV"),
        },
        Overlay {
            name: "Right-click menu",
            open: |cx, o| {
                let tab = kjv(cx, o);
                let at = cx.update(|cx| {
                    o.shell
                        .read(cx)
                        .pane(tab)
                        .unwrap()
                        .read(cx)
                        .bounds()
                        .center()
                });
                click_at(cx, o, at, MouseButton::Right);
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).context_menu().is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Save layout as",
            open: |cx, o| {
                run(cx, o, "layout.save", json!({}));
            },
            shown: |cx, o| shows(cx, o, "Layout name"),
            back: Back::Before,
        },
        Overlay {
            name: "Rename layout",
            open: |cx, o| {
                run(cx, o, "layout.rename", json!({ "name": "Study" }));
            },
            shown: |cx, o| shows(cx, o, "Layout name"),
            back: Back::Before,
        },
        Overlay {
            name: "About",
            open: |cx, o| {
                run(cx, o, "help.about", json!({}));
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).library_ui().window.is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Remove a Resource",
            open: |cx, o| {
                run(cx, o, "library.remove", json!({ "id": "mhc" }));
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).library_ui().confirm.is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Import a Resource",
            open: |cx, o| {
                run(cx, o, "library.import", json!({}));
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).library_ui().pick_import),
            back: Back::Before,
        },
        Overlay {
            name: "Customize toolbar",
            open: |cx, o| {
                run(cx, o, "view.toolbar_customize", json!({}));
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).toolbar().customizing.is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Fonts",
            open: |cx, o| {
                run(cx, o, "view.fonts", json!({}));
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).fonts_window().is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Highlight styles",
            open: |cx, o| {
                run(cx, o, "view.highlight_styles", json!({}));
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).styles_window().is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Visual filters",
            open: |cx, o| {
                run(cx, o, "view.visual_filters", json!({}));
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).filters_window().is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Move Note",
            open: |cx, o| {
                let tab = kjv(cx, o);
                cx.update(|cx| {
                    o.shell.update(cx, |s, cx| {
                        s.confirm_reanchor(
                            "n".into(),
                            "Genesis 1:1".into(),
                            tab,
                            json!({}),
                            "Genesis 1:3 (KJV)".into(),
                        );
                        cx.notify();
                    })
                });
                settle(cx, o);
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).reanchor().is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Theme editor",
            open: |cx, o| {
                run(cx, o, "view.theme_editor", json!({}));
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).theme_editor().is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "Copy verses",
            open: |cx, o| {
                run(
                    cx,
                    o,
                    "tool.copy_verses",
                    json!({ "passages": "Gen 1:1-3" }),
                );
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).copy_window().is_some()),
            back: Back::Before,
        },
        Overlay {
            name: "New Collection",
            open: |cx, o| {
                click_role(cx, o, "Library", Role::Tab);
                click(cx, o, obs_ui_gpui::library::NEW_COLLECTION);
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).library_ui().editor.is_some()),
            back: Back::To(obs_ui_gpui::library::NEW_COLLECTION),
        },
        Overlay {
            name: "Text Comparison, add a Bible",
            open: |cx, o| {
                run(
                    cx,
                    o,
                    "tool.text_comparison",
                    json!({ "passage": "Gen 1:1" }),
                );
                click(cx, o, obs_ui_gpui::comparison::ADD_BIBLE);
            },
            shown: |cx, o| shows(cx, o, obs_ui_gpui::comparison::ADD_BIBLE_MENU) || a_menu(cx, o),
            back: Back::To(obs_ui_gpui::comparison::ADD_BIBLE),
        },
        Overlay {
            name: "Library row menu (right-click)",
            open: |cx, o| {
                click_role(cx, o, "Library", Role::Tab);
                let at = spot(cx, o, KJV_ROW, Some(Role::ListItem));
                click_at(cx, o, at, MouseButton::Right);
            },
            shown: |cx, o| row_menu(cx, o).is_some(),
            back: Back::To(KJV_ROW),
        },
        Overlay {
            name: "Library row menu (Shift+F10)",
            open: |cx, o| {
                click_role(cx, o, "Library", Role::Tab);
                let at = spot(cx, o, KJV_ROW, Some(Role::ListItem));
                click_at(cx, o, at, MouseButton::Left);
                press(cx, o, "shift-f10");
            },
            shown: |cx, o| row_menu(cx, o).is_some(),
            back: Back::To(KJV_ROW),
        },
        Overlay {
            name: "Library row menu, Collections",
            open: |cx, o| {
                click_role(cx, o, "Library", Role::Tab);
                let at = spot(cx, o, KJV_ROW, Some(Role::ListItem));
                click_at(cx, o, at, MouseButton::Right);
                click_role(cx, o, "Collections", Role::MenuItem);
            },
            shown: |cx, o| row_menu(cx, o).is_some_and(|m| m.collections),
            back: Back::To("Collections"),
        },
        Overlay {
            name: "Report a problem",
            open: |cx, o| {
                run(cx, o, "help.report_problem", json!({}));
            },
            shown: |cx, o| cx.update(|cx| o.shell.read(cx).report_window().is_some()),
            back: Back::Before,
        },
        // Last: its Collection stays chosen in the Library Tab, which then lists only it.
        Overlay {
            name: "Edit Collection",
            open: |cx, o| {
                let made = cx.update(|cx| {
                    (o.shell.read(cx).session().library)
                        .collection(COLLECTION)
                        .is_some()
                });
                if !made {
                    run(cx, o, "collection.save", json!({ "name": COLLECTION }));
                }
                click_role(cx, o, "Library", Role::Tab);
                click(cx, o, COLLECTION);
                click(cx, o, obs_ui_gpui::library::EDIT_COLLECTION);
            },
            shown: |cx, o| {
                cx.update(|cx| {
                    (o.shell.read(cx).library_ui().editor.as_ref())
                        .is_some_and(|e| e.previous.as_deref() == Some(COLLECTION))
                })
            },
            back: Back::To(obs_ui_gpui::library::EDIT_COLLECTION),
        },
    ]
}

/// The Collection Edit Collection edits.
const COLLECTION: &str = "Night reading";

/// The KJV's row in the Library Tab.
const KJV_ROW: &str = "KJV KJV (test)";

/// The Library Tab's row menu, while it is open.
fn row_menu(cx: &mut TestAppContext, o: &O) -> Option<obs_ui_gpui::library::RowMenu> {
    cx.update(|cx| {
        let s = o.shell.read(cx);
        let tab = (s.session().workspace.tabs())
            .find(|t| t.kind == TabKind::Library)
            .map(|t| t.id)?;
        s.library_tab(tab)?.read(cx).menu.clone()
    })
}

/// The Panel's + (#385).
const PLUS: &str = obs_ui_gpui::workspace::PLUS_NAME;

/// #432: every menu, popover and dialog opens, Escape closes it, and the keyboard goes back to
/// its opener (or, for one opened by a command, where it was).
#[gpui_kit::test]
fn every_overlay_opens_closes_on_escape_and_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let o = launch(cx, "overlays-escape");
    let mut failures = Vec::new();
    for ov in every_overlay() {
        into_kjv_text(cx, &o);
        let before = keyboard(cx, &o);
        (ov.open)(cx, &o);
        if !(ov.shown)(cx, &o) {
            failures.push(format!("{}: did not open", ov.name));
            continue;
        }
        // One Escape closes each, a field in it having the keyboard included (egui's
        // `layout_prompt` closes on the Escape typed in its box; the Command box's dropdown
        // goes with the first too).
        press(cx, &o, "escape");
        if (ov.shown)(cx, &o) {
            failures.push(format!("{}: Escape left it open", ov.name));
            press(cx, &o, "escape");
            continue;
        }
        let now = keyboard(cx, &o);
        let ok = match ov.back {
            Back::To(name) => now.as_ref().is_some_and(|(_, n)| n == name),
            Back::Before => now == before,
        };
        if !ok {
            failures.push(format!(
                "{}: the keyboard is on {now:?}, not back on {}",
                ov.name,
                match ov.back {
                    Back::To(n) => n.to_string(),
                    Back::Before => format!("{before:?}"),
                }
            ));
        }
    }
    close(cx, o);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #432 (`crate::dialogs`): a dialog that closes in the same frame as the keyboard is sent
/// to a Tab (a button of it that opens one) leaves the keyboard with that Tab: Escape closes
/// Help → About's window, and in the same frame Ctrl+2's Effect sends the keyboard to the
/// second Panel's Tab.
#[gpui_kit::test]
fn a_dialog_closing_as_the_keyboard_goes_to_a_tab_leaves_it_there(cx: &mut TestAppContext) {
    let o = launch(cx, "overlays-dialog-to-tab");
    into_kjv_text(cx, &o);
    let before = keyboard(cx, &o);
    run(cx, &o, "help.about", json!({}));
    let about =
        |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).library_ui().window.is_some());
    assert!(about(cx));
    assert_eq!(
        keyboard(cx, &o).and_then(|(role, _)| role),
        Some(Role::Dialog),
        "About took the keyboard"
    );
    // Escape's key down closes it; Ctrl+2's command runs before the next frame, which applies
    // its Effect (a key event draws a frame waiting first, so the key up comes after).
    let shell = o.shell.clone();
    cx.update_window(o.handle, |_, w, cx| {
        let escape = gpui_kit::Keystroke::parse("escape").unwrap();
        w.dispatch_event(
            gpui_kit::KeyDownEvent {
                keystroke: escape.clone(),
                is_held: false,
                prefer_character_input: false,
            }
            .to_platform_input(),
            cx,
        );
        shell.update(cx, |s, _| s.run("panel.focus_2", &json!({})));
        w.frame(cx);
        w.dispatch_event(
            gpui_kit::KeyUpEvent { keystroke: escape }.to_platform_input(),
            cx,
        );
    })
    .unwrap();
    settle(cx, &o);
    assert!(!about(cx));
    let to = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.tab(ws.focused().unwrap()).unwrap().title.clone()
    });
    let now = keyboard(cx, &o);
    assert_ne!(now, before, "the keyboard was pulled back into the KJV");
    assert_eq!(now, Some((Some(Role::Tab), to)));
    close(cx, o);
}

/// #432 with #398's rule that the keyboard leaves a control no longer drawn
/// (`Shell::drop_stale_focus`): a dialog gives the keyboard back only to a control still
/// drawn. Help → About opened from the KJV's text stays open while Home (`home.open`) takes
/// the KJV's place in its Panel; Escape closes it and the window takes the keyboard, not the
/// KJV's pane, no longer drawn (the stale rule would leave it there: that pane never had the
/// keyboard in a drawn frame since), and Tab reaches a control.
#[gpui_kit::test]
fn a_dialog_whose_opener_is_no_longer_drawn_gives_the_keyboard_to_the_window(
    cx: &mut TestAppContext,
) {
    let o = launch(cx, "overlays-dialog-opener-gone");
    into_kjv_text(cx, &o);
    let before = keyboard(cx, &o);
    run(cx, &o, "help.about", json!({}));
    let about =
        |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).library_ui().window.is_some());
    assert!(about(cx));
    run(cx, &o, "home.open", json!({}));
    let tab = kjv(cx, &o);
    let kjv_shown = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.panel_of(tab).and_then(|p| ws.active_in(p)) == Some(tab)
    });
    assert!(!kjv_shown, "Home took the KJV's place");
    assert!(about(cx), "About stays open over Home");
    press(cx, &o, "escape");
    assert!(!about(cx));
    let drawn = cx
        .update_window(o.handle, |_, w, cx| {
            o.shell.read(cx).keyboard_is_drawn(w, cx)
        })
        .unwrap();
    assert!(
        drawn,
        "the keyboard went back into the KJV's pane, no longer drawn"
    );
    assert_ne!(keyboard(cx, &o), before);
    press(cx, &o, "tab");
    assert!(keyboard(cx, &o).is_some(), "Tab reaches no control");
    close(cx, o);
}

/// #432 and egui's `layout_prompt`, whose box asks for the keyboard every frame: Save with no
/// name keeps the prompt open and the keyboard goes back to its box, so the name can be typed
/// at once and Enter saves it.
#[gpui_kit::test]
fn an_empty_save_keeps_the_layout_prompt_open_with_the_keyboard_in_its_box(
    cx: &mut TestAppContext,
) {
    let o = launch(cx, "overlays-layout-empty");
    run(cx, &o, "layout.save", json!({}));
    assert!(shows(cx, &o, "Layout name"));
    click_role(cx, &o, "Save", Role::Button);
    assert!(shows(cx, &o, "Layout name"), "an empty name keeps it open");
    assert_eq!(
        keyboard(cx, &o).map(|(_, name)| name),
        Some("Layout name".to_string()),
        "the keyboard is back in the box"
    );
    type_text(cx, &o, "Study");
    press(cx, &o, "enter");
    assert!(!shows(cx, &o, "Layout name"));
    let names = cx.update(|cx| {
        (o.shell.read(cx).session().user.as_ref())
            .unwrap()
            .layouts()
            .unwrap()
    });
    assert!(names.contains(&"Study".to_string()), "{names:?}");
    close(cx, o);
}

/// #432: a dialog opened from a menu bar menu gives the keyboard back to that menu's button
/// when it closes: the menu gives it back to its button as it runs the item, and the dialog
/// notes it there as it opens (egui's leaves it nowhere; see `docs/dev/ui-gpui.md`).
#[gpui_kit::test]
fn a_dialog_opened_from_the_menu_bar_gives_the_keyboard_back_to_its_menu(cx: &mut TestAppContext) {
    let o = launch(cx, "overlays-menu-bar-dialog");
    into_kjv_text(cx, &o);
    click(cx, &o, "File");
    click(cx, &o, "Save Layout as…");
    assert!(shows(cx, &o, "Layout name"));
    assert_eq!(
        keyboard(cx, &o).map(|(_, name)| name),
        Some("Layout name".to_string())
    );
    press(cx, &o, "escape");
    assert!(!shows(cx, &o, "Layout name"));
    assert_eq!(
        keyboard(cx, &o).map(|(_, name)| name),
        Some("File".to_string())
    );
    close(cx, o);
}

/// #432: a press outside a menu or pop-up closes it, as egui's popups close on a click
/// elsewhere (here a click in the KJV's pane, near its bottom left corner: clear of the
/// menus, which are as tall as egui's since #479, so the View and Go menus reach down past the
/// pane's middle).
#[gpui_kit::test]
fn every_menu_closes_on_a_press_outside(cx: &mut TestAppContext) {
    let o = launch(cx, "overlays-outside");
    let mut failures = Vec::new();
    for ov in every_overlay().into_iter().filter(Overlay::is_menu) {
        into_kjv_text(cx, &o);
        (ov.open)(cx, &o);
        if !(ov.shown)(cx, &o) {
            failures.push(format!("{}: did not open", ov.name));
            continue;
        }
        let tab = kjv(cx, &o);
        let pane = cx.update(|cx| o.shell.read(cx).pane(tab).unwrap().read(cx).bounds());
        let corner = gpui_kit::point(
            pane.left() + gpui_kit::px(40.0),
            pane.bottom() - gpui_kit::px(40.0),
        );
        click_at(cx, &o, corner, MouseButton::Left);
        if (ov.shown)(cx, &o) {
            failures.push(format!("{}: a press outside left it open", ov.name));
            press(cx, &o, "escape");
            press(cx, &o, "escape");
        }
    }
    close(cx, o);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #432 and the egui Shell's toast: an engine Message shows at the bottom of the window, in
/// its middle, risen `size::TOAST_RISE` above its edge; it takes no keyboard and Escape leaves
/// it (egui's toast is no window Esc closes); it goes after its time.
#[gpui_kit::test]
fn a_toast_shows_at_the_bottom_middle_takes_no_keyboard_and_goes(cx: &mut TestAppContext) {
    let o = launch(cx, "overlays-toast");
    into_kjv_text(cx, &o);
    let before = keyboard(cx, &o);
    cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            s.session_mut()
                .workspace
                .push_effect(obs_engine::Effect::Message("Saved".into()));
            cx.notify();
        })
    });
    settle(cx, &o);
    let toast = (elements(cx, &o).into_iter())
        .find(|e| e.role() == Some(Role::Status) && e.label() == Some("Saved"))
        .expect("the toast is shown");
    let b = toast.bounds();
    let (w, h) = (WINDOW_WIDTH, obs_ui_gpui::tokens::WINDOW_HEIGHT);
    assert!((b.center().x.as_f32() - w / 2.0).abs() < 1.0, "{b:?}");
    let rise = obs_ui_gpui::tokens::size::TOAST_RISE;
    assert!((h - b.bottom().as_f32() - rise).abs() < 1.0, "{b:?}");
    assert_eq!(keyboard(cx, &o), before, "the toast took the keyboard");
    press(cx, &o, "escape");
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).toast().map(str::to_string)),
        Some("Saved".into()),
        "Escape closed the toast"
    );
    cx.executor().advance_clock(Duration::from_secs_f64(
        obs_ui_gpui::notices::TOAST_SECS + 0.1,
    ));
    settle(cx, &o);
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).toast().map(str::to_string)),
        None
    );
    close(cx, o);
}

/// #432 and the + of egui's tab bars (shell_tests
/// `menu_items_are_dispatched_through_the_command_registry`: "The + on a tab bar runs the same
/// commands"): the + menu opens under the + of the Panel it was opened from, not at the
/// window's corner; Cross-references from the KJV Panel's + lands in that Panel; a Resource
/// Ctrl/Cmd-clicked there opens in a new split beside it.
#[gpui_kit::test]
fn the_plus_menu_opens_under_its_panels_plus_and_runs_there(cx: &mut TestAppContext) {
    let o = launch(cx, "overlays-plus");
    let kjv_tab = kjv(cx, &o);
    let panel_of = |cx: &mut TestAppContext, tab: TabId| {
        cx.update(|cx| o.shell.read(cx).session().workspace.panel_of(tab))
    };
    let kjv_panel = panel_of(cx, kjv_tab).unwrap();
    // A third column beside the KJV's, so its + is far from the window's right edge (where the
    // menu used to be pinned).
    cx.update(|cx| {
        o.shell
            .update(cx, |s, _| s.session_mut().workspace.user_focused(kjv_tab))
    });
    run(cx, &o, "tool.notes", json!({ "split": true }));
    // The KJV's Panel is the left one: its + is the first.
    let plus = (elements(cx, &o).into_iter())
        .find(|e| e.visible() && e.label() == Some(PLUS))
        .unwrap()
        .bounds();
    click_at(cx, &o, plus.center(), MouseButton::Left);
    let first = (elements(cx, &o).into_iter())
        .find(|e| e.visible() && e.role() == Some(Role::MenuItem))
        .expect("the menu is open")
        .bounds();
    assert!(
        first.origin.y >= plus.bottom() && first.origin.y < plus.bottom() + px(40.0),
        "the menu opens under its +: {first:?}, the + at {plus:?}"
    );
    assert!(
        first.origin.x >= plus.origin.x && first.origin.x < plus.origin.x + px(40.0),
        "the menu opens at its +: {first:?}, the + at {plus:?}"
    );
    assert!(shows(cx, &o, "KJV — KJV (test)"), "{:#?}", labels(cx, &o));
    // The menu is taller than the window: its rows keep egui's height and it scrolls (#479).
    for _ in 0..20 {
        if shows(cx, &o, "Cross-references") {
            break;
        }
        cx.update_window(o.handle, |_, w, cx| {
            let at = first.center();
            w.pointer_move(at, cx);
            w.dispatch_event(
                gpui_kit::ScrollEvent {
                    position: at,
                    delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(-120.0))),
                    modifiers: Modifiers::default(),
                    touch_phase: gpui_kit::TouchPhase::Moved,
                    source: Default::default(),
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
        settle(cx, &o);
    }
    click(cx, &o, "Cross-references");
    let opened = cx.update(|cx| o.shell.read(cx).session().workspace.focused().unwrap());
    assert_eq!(
        cx.update(|cx| (o.shell.read(cx).session().workspace.tab(opened)).map(|t| t.kind.clone())),
        Some(TabKind::Tool(obs_engine::Tool::CrossReferences))
    );
    assert_eq!(
        panel_of(cx, opened),
        Some(kjv_panel),
        "in the + menu's Panel"
    );
    assert!(!a_menu(cx, &o), "running a row closes the menu");

    // Ctrl/Cmd-click: a new split beside it.
    let panels = cx.update(|cx| o.shell.read(cx).session().workspace.panels().count());
    let frames_before = panel_frames(cx, &o);
    let plus = spot(cx, &o, PLUS, None);
    click_at(cx, &o, plus, MouseButton::Left);
    let bsb = spot(cx, &o, "BSB — Berean Standard Bible (test)", None);
    cx.update_window(o.handle, |_, w, cx| {
        w.pointer_move(bsb, cx);
        let secondary = Modifiers::secondary_key(cx);
        w.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: bsb,
                modifiers: secondary,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: bsb,
                modifiers: secondary,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        w.frame(cx);
    })
    .unwrap();
    settle(cx, &o);
    let opened = cx.update(|cx| o.shell.read(cx).session().workspace.focused().unwrap());
    assert_eq!(
        cx.update(|cx| (o.shell.read(cx).session().workspace.tab(opened)).map(|t| t.kind.clone())),
        Some(TabKind::Resource("bsb".into()))
    );
    assert_ne!(panel_of(cx, opened), Some(kjv_panel), "a new split");
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).session().workspace.panels().count()),
        panels + 1
    );
    // The row started with reset's weights 2:1, then got one new Panel. Adding
    // beside KJV inserts weight 1.0 into 2:1:1, not half of KJV's slot (#455).
    let old: Vec<f32> = frames_before
        .iter()
        .map(|f| f32::from(f.size.width))
        .collect();
    let mut want: Vec<f32> = old.iter().map(|w| w * 4.0 / 5.0).collect();
    want.insert(1, old.iter().sum::<f32>() / 5.0);
    let now: Vec<f32> = (panel_frames(cx, &o).iter())
        .map(|f| f32::from(f.size.width))
        .collect();
    assert!(
        now.len() == want.len()
            && now
                .iter()
                .zip(&want)
                .all(|(w, want)| (w - want).abs() < 3.0),
        "{now:?}, not {want:?}"
    );
    close(cx, o);
}

/// Each Panel's frame, left to right.
fn panel_frames(cx: &mut TestAppContext, o: &O) -> Vec<gpui_kit::Bounds<Pixels>> {
    let mut frames: Vec<_> = (elements(cx, o).into_iter())
        .filter(|e| format!("{:?}", e.path().last()).contains("NamedInteger(\"panel\""))
        .map(|e| e.bounds())
        .collect();
    frames.sort_by(|a, b| a.left().partial_cmp(&b.left()).unwrap());
    frames
}
