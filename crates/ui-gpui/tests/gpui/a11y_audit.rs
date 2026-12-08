//! The accessibility audit on GPUI (#398): the egui `a11y_audit_tests.rs` (#182, #224) on the
//! GPUI app, by the same test names.
//!
//! - every Tab kind, toolbar pane, menu and window: no visible control without a name;
//! - each surface by keyboard alone: open, use, close, with a focus ring painted round the
//!   control that has the keyboard;
//! - every text the chrome paints, in each theme × Page tone, against what it is painted on:
//!   WCAG AA (4.5:1, 3:1 for large text), and AAA in the High contrast themes (7:1, 4.5:1 for
//!   large text, #224).
//!
//! The names and keyboard tests run on GPUI's TestPlatform. GPUI's test windows never turn
//! accessibility on, so a node is what the app's elements record for headless tests (gpui-base's
//! `.test_support()`): its role, label, value, focus and bounds. The contrast test draws in a
//! headless context with a real text system and a renderer that records what each frame
//! painted (`support::paint`).
//!
//! Some of the audit's keyboard-only tests live beside the surface they drive (they name the
//! egui test they port), in this folder: `resources.rs`, `guides.rs`, `favorites.rs`,
//! `interlinear.rs`, `search.rs`, `reading_plans.rs` and `notes_keyboard.rs`.
//! Findings and the gaps left are in `docs/dev/accessibility.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::time::Duration;

use gpui_base::test_support::ElementSnapshot;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Entity, Role, TestAppContext, Window};
use obs_engine::{Guide, Launcher, PageTone, Session, TabId, TabKind, Tool};
use obs_ui_gpui::Shell;
use serde_json::{Value, json};
use support::Driver as _;

// ---------------------------------------------------------------------------------------
// The driver, on the TestPlatform and on the headless context alike.

/// What the audit drives a window through: GPUI's `TestAppContext` (names, keyboard) and
/// `HeadlessAppContext` (contrast).
trait Ctx {
    fn app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R;
    fn win<R>(&mut self, h: AnyWindowHandle, f: impl FnOnce(&mut Window, &mut App) -> R) -> R;
    fn park(&mut self);
}

impl Ctx for TestAppContext {
    fn app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        self.update(f)
    }
    fn win<R>(&mut self, h: AnyWindowHandle, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.update_window(h, |_, w, cx| f(w, cx)).unwrap()
    }
    fn park(&mut self) {
        self.run_until_parked();
    }
}

impl Ctx for gpui_kit::HeadlessAppContext {
    fn app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        self.update(f)
    }
    fn win<R>(&mut self, h: AnyWindowHandle, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.update_window(h, |_, w, cx| f(w, cx)).unwrap()
    }
    fn park(&mut self) {
        self.run_until_parked();
    }
}

/// The main window over a Session, the Session's scratch folder, and whether its Library is
/// empty ([`launch`]).
struct A {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
    empty: bool,
}

/// The audit's launch (the egui `audit_harness`): the Starter subset and the BSB's Genesis 1,
/// a topical index and Easton's topics, and the Theographic events (#185), with jobs run
/// inline; `empty`: an empty Library instead (the Guides' get-the-Resource buttons). Motion is
/// reduced, so each frame shows what a fade settles to.
fn launch(cx: &mut impl Ctx, name: &str, empty: bool) -> A {
    let (mut session, lab) = support::session(name);
    if empty {
        // As the egui `missing_resource_tests::setup`: what the empty states offer to fill
        // themselves from (Get Resources' repositories, the Starter library's release).
        let repos =
            std::sync::Arc::new(obs_engine::testing::MockRepos::new(&lab.root.join("repos")));
        let release = lab.root.join("release");
        obs_engine::testing::write_starter_bundle(&release, &support::starter_subset());
        session.set_fetch(repos);
        (session.get_bibles).set_cache_path(lab.root.join("sword-catalog.json"));
        session.get_bibles.set_sword_dir(lab.root.join("sword"));
        (session.starter).set_download_base(&obs_engine::sword_repo::file_url(&release));
        support::only(&mut session, &lab, &[]);
    } else {
        let tipnr = obs_engine::testing::tipnr();
        for r in [
            obs_engine::testing::topical_index("nave"),
            obs_engine::testing::easton_topics(),
            obs_engine::testing::theographic(Some(&tipnr)),
        ] {
            support::add_resource(&mut session, &lab, &r);
        }
    }
    session.appearance.reduce_motion = true;
    open(cx, session, lab, empty)
}

fn open(cx: &mut impl Ctx, session: Session, lab: support::Lab, empty: bool) -> A {
    let (handle, shell) = cx.app(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = gpui_kit::Bounds {
            origin: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            size: gpui_kit::size(
                gpui_kit::px(obs_ui_gpui::tokens::WINDOW_WIDTH),
                gpui_kit::px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        options.show = false;
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let a = A {
        handle,
        shell,
        lab,
        empty,
    };
    // As the egui harness launches: no First-run tour, and no Home over the Tabs.
    cx.app(|cx| {
        a.shell.update(cx, |s, _| {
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
    cx.win(a.handle, |w, _| w.activate_window());
    settle(cx, &a);
    a
}

fn close(cx: &mut impl Ctx, a: A) {
    let A {
        handle, shell, lab, ..
    } = a;
    drop(shell);
    cx.win(handle, |w, _| w.remove_window());
    cx.park();
    drop(lab);
}

/// `n` frames of every window: the main one, then each floating one (as each draws its own
/// frames on the desktop).
fn frames(cx: &mut impl Ctx, a: &A, n: usize) {
    for _ in 0..n {
        cx.win(a.handle, |w, cx| w.frame(cx));
        cx.park();
        for h in floating_handles(cx, a) {
            cx.win(h, |w, cx| w.frame(cx));
            cx.park();
        }
    }
}

/// The floating windows' GPUI windows, oldest first.
fn floating_handles(cx: &mut impl Ctx, a: &A) -> Vec<AnyWindowHandle> {
    cx.app(|cx| {
        let s = a.shell.read(cx);
        (s.floating_windows().into_iter())
            .filter_map(|w| s.floating_window(w))
            .collect()
    })
}

/// Run queued engine jobs and draw until no shown pane has a layout pending (one
/// `Session::poll_imports` a frame, as the app polls).
fn settle(cx: &mut impl Ctx, a: &A) {
    for _ in 0..400 {
        cx.app(|cx| a.shell.update(cx, |s, _| s.session().jobs().pump(16)));
        frames(cx, a, 1);
        let busy = cx.app(|cx| {
            let s = a.shell.read(cx);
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
            frames(cx, a, 2);
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("never settled");
}

/// Run command `id` in the Shell; its result.
fn run(cx: &mut impl Ctx, a: &A, id: &str, params: Value) -> Option<Value> {
    let out = cx.app(|cx| {
        a.shell.update(cx, |s, cx| {
            cx.notify();
            s.run(id, &params)
        })
    });
    settle(cx, a);
    out
}

fn press(cx: &mut impl Ctx, a: &A, key: &str) {
    press_in(cx, a, a.handle, key);
}

fn press_in(cx: &mut impl Ctx, a: &A, handle: AnyWindowHandle, key: &str) {
    cx.win(handle, |w, cx| w.press(key, cx));
    settle(cx, a);
}

fn type_text(cx: &mut impl Ctx, a: &A, text: &str) {
    type_text_in(cx, a, a.handle, text);
}

fn type_text_in(cx: &mut impl Ctx, a: &A, handle: AnyWindowHandle, text: &str) {
    cx.win(handle, |w, cx| w.type_text(text, cx));
    settle(cx, a);
}

fn elements(cx: &mut impl Ctx, a: &A) -> Vec<ElementSnapshot> {
    cx.win(a.handle, |w, _| w.elements())
}

/// Click the visible element labelled `label` (the lowest, if more than one).
fn click(cx: &mut impl Ctx, a: &A, label: &str) {
    let at = (elements(cx, a).into_iter())
        .filter(|e| e.visible() && e.label() == Some(label))
        .max_by(|p, q| {
            p.bounds()
                .origin
                .y
                .partial_cmp(&q.bounds().origin.y)
                .unwrap()
        })
        .unwrap_or_else(|| panic!("{label:?} is not shown"))
        .bounds()
        .center();
    cx.win(a.handle, |w, cx| {
        w.pointer_move(at, cx);
        w.pointer_down(at, cx);
        w.pointer_up(at, cx);
    });
    settle(cx, a);
}

/// Every visible accessible label (for failure messages).
fn labels(cx: &mut impl Ctx, a: &A) -> Vec<String> {
    (elements(cx, a).into_iter())
        .filter(|e| e.visible())
        .filter_map(|e| e.label().map(str::to_string))
        .collect()
}

fn shows_label(cx: &mut impl Ctx, a: &A, label: &str) -> bool {
    (elements(cx, a).iter()).any(|e| e.visible() && e.label() == Some(label))
}

fn focused_kind(cx: &mut impl Ctx, a: &A) -> Option<TabKind> {
    cx.app(|cx| {
        let ws = &a.shell.read(cx).session().workspace;
        ws.tab(ws.focused()?).map(|t| t.kind.clone())
    })
}

fn focused_tab(cx: &mut impl Ctx, a: &A) -> TabId {
    cx.app(|cx| a.shell.read(cx).session().workspace.focused().unwrap())
}

fn focused_resource(cx: &mut impl Ctx, a: &A) -> Option<String> {
    match focused_kind(cx, a)? {
        TabKind::Resource(id) => Some(id),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------
// The surfaces.

/// Every Tab kind, as the audit opens it. The match has no catch-all, so a new Tab kind does
/// not build until the audit covers it.
fn every_tab_kind() -> Vec<TabKind> {
    let mut kinds = Vec::new();
    for kind in [
        TabKind::Library,
        TabKind::Resource("tagnt-grace".into()),
        TabKind::About("kjv-strongs".into()),
        TabKind::ImportReport(String::new()),
        TabKind::GetBibles,
        TabKind::StarterLibrary,
        TabKind::Credits,
        TabKind::Home,
        TabKind::KeyboardShortcuts,
        TabKind::Settings,
        TabKind::Backups,
        TabKind::UserGuide,
        TabKind::Guide(Guide::PassageGuide),
        TabKind::Tool(Tool::Search),
    ] {
        match &kind {
            TabKind::Guide(_) => kinds.extend(Guide::ALL.map(TabKind::Guide)),
            TabKind::Tool(_) => kinds.extend(
                [
                    Tool::Search,
                    Tool::TextComparison,
                    Tool::Notes,
                    Tool::WordInfo,
                    Tool::CrossReferences,
                    Tool::Favorites,
                    Tool::History,
                    Tool::ReadingPlans,
                    Tool::Atlas,
                    Tool::Timeline,
                ]
                .map(TabKind::Tool),
            ),
            TabKind::Library
            | TabKind::Resource(_)
            | TabKind::About(_)
            | TabKind::ImportReport(_)
            | TabKind::GetBibles
            | TabKind::StarterLibrary
            | TabKind::Credits
            | TabKind::Home
            | TabKind::KeyboardShortcuts
            | TabKind::Settings
            | TabKind::Backups
            | TabKind::UserGuide => kinds.push(kind),
        }
    }
    kinds
}

/// Open a Tab of `kind` (with something in it to use) in its own Panel and draw it (the egui
/// audit's `open_tab`).
fn open_tab(cx: &mut impl Ctx, a: &A, kind: &TabKind) {
    let split = json!({ "split": true });
    let (id, params) = match kind {
        TabKind::Library => ("library.open", split),
        TabKind::Resource(id) => {
            let tab = run(cx, a, "resource.open", json!({ "id": id, "split": true }))
                .expect("resource.open")["tab"]
                .as_u64()
                .unwrap();
            run(cx, a, "tab.go", json!({ "tab": tab, "text": "Lk 1:30" }));
            ("tab.interlinear", json!({ "tab": tab, "on": true }))
        }
        TabKind::About(id) => ("resource.about", json!({ "id": id })),
        TabKind::ImportReport(_) => {
            let source = a.lab.root.join("usfm");
            std::fs::create_dir_all(&source).unwrap();
            std::fs::write(
                source.join("GEN.usfm"),
                "\\id GEN\n\\c 1\n\\p\n\\v 1 In the beginning.\n\\ip Dropped.\n",
            )
            .unwrap();
            let path = source.to_string_lossy().to_string();
            ("import.start", json!({ "path": path }))
        }
        TabKind::GetBibles => ("library.get_resources", split),
        TabKind::StarterLibrary => ("library.starter", split),
        TabKind::Credits => ("help.credits", split),
        TabKind::Home => {
            run(
                cx,
                a,
                "reading_plan.create",
                json!({ "template": "nt-90-days" }),
            );
            ("home.open", split)
        }
        TabKind::KeyboardShortcuts => ("help.keyboard_shortcuts", split),
        TabKind::Settings => ("app.settings", split),
        TabKind::Backups => ("data.backups", split),
        TabKind::UserGuide => ("help.user_guide", split),
        TabKind::Guide(Guide::PassageGuide) => (
            "guide.passage_guide",
            json!({ "passage": "Jn 3:16", "split": true }),
        ),
        TabKind::Guide(Guide::WordStudy) => (
            "guide.word_study",
            json!({ "strongs": "G26", "split": true }),
        ),
        TabKind::Guide(Guide::Factbook) => {
            ("guide.factbook", json!({ "name": "John", "split": true }))
        }
        TabKind::Guide(Guide::ExegeticalGuide) => (
            "guide.exegetical_guide",
            json!({ "passage": "Jn 3:16", "split": true }),
        ),
        TabKind::Guide(Guide::TopicGuide) => (
            "guide.topic_guide",
            json!({ "topic": "Forgiveness", "split": true }),
        ),
        TabKind::Tool(Tool::Search) => {
            run(cx, a, "tool.search", split);
            ("search.run", json!({ "text": "God" }))
        }
        TabKind::Tool(Tool::TextComparison) => (
            "tool.text_comparison",
            json!({ "passage": "Gen 1:1", "split": true }),
        ),
        TabKind::Tool(Tool::Notes) => {
            run(
                cx,
                a,
                "annotation.note",
                json!({ "resource": "kjv-strongs", "passage": "Gen 1:1", "body": "A note" }),
            );
            ("tool.notes", split)
        }
        TabKind::Tool(Tool::WordInfo) => ("tool.word_info", split),
        TabKind::Tool(Tool::CrossReferences) => (
            "tool.cross_references",
            json!({ "passage": "Jn 3:16", "split": true }),
        ),
        TabKind::Tool(Tool::Favorites) => {
            run(cx, a, "favorite.add", json!({}));
            ("tool.favorites", split)
        }
        TabKind::Tool(Tool::History) => ("tool.history", split),
        TabKind::Tool(Tool::ReadingPlans) => {
            run(
                cx,
                a,
                "reading_plan.create",
                json!({ "template": "nt-90-days" }),
            );
            ("tool.reading_plans", split)
        }
        TabKind::Tool(Tool::Atlas) => {
            ("tool.atlas", json!({ "passage": "Acts 13", "split": true }))
        }
        TabKind::Tool(Tool::Timeline) => (
            "tool.timeline",
            json!({ "passage": "1 Kings 6", "split": true }),
        ),
    };
    run(cx, a, id, params);
    settle(cx, a);
}

/// The Guides and Tools that open with no Key when none is given: the Passage, Exegetical and
/// Topic Guides, the Factbook (its hint page), the Atlas and the Timeline (the whole map and
/// the whole Timeline; in an empty Library, their empty states) and the Cross-references Tool
/// (its hint page, #468).
const UNKEYED: [&str; 7] = [
    "guide.passage_guide",
    "guide.exegetical_guide",
    "guide.topic_guide",
    "guide.factbook",
    "tool.atlas",
    "tool.timeline",
    "tool.cross_references",
];

/// Open command `id`'s Tab with no Key in its own Panel over the default layout, and check it
/// has none.
fn open_unkeyed(cx: &mut impl Ctx, a: &A, id: &str) {
    run(cx, a, "layout.reset", json!({}));
    let out = run(cx, a, id, json!({ "split": true })).expect(id);
    let tab = TabId(out["tab"].as_u64().unwrap());
    let keyless = cx.app(|cx| {
        let t = a.shell.read(cx).session().workspace.tab(tab).unwrap();
        t.history.current().is_none() && t.entry_history.current().is_none()
    });
    assert!(keyless, "{id} opened at a Key");
    frames(cx, a, 2);
}

/// Open each of `kinds` over the default layout and hand each state of it to `visit`, named:
/// the Tab as it opens, a Resource Tab also with its Contents pane open (#176), and the Search
/// Tab also in its Grid, Chart and Analysis views and in Library mode (the Resource and
/// Collection choosers, #153) and Notes mode (the egui audit's `each_tab_state`).
fn each_tab_state<C: Ctx>(
    cx: &mut C,
    a: &A,
    kinds: &[TabKind],
    mut visit: impl FnMut(&mut C, &A, String),
) {
    for kind in kinds {
        run(cx, a, "layout.reset", json!({}));
        open_tab(cx, a, kind);
        frames(cx, a, 2);
        let opened = focused_kind(cx, a);
        assert!(
            opened.as_ref() == Some(kind)
                || matches!(kind, TabKind::ImportReport(_))
                    && matches!(opened, Some(TabKind::ImportReport(_))),
            "{kind:?} did not open: {opened:?}"
        );
        visit(cx, a, format!("{kind:?}"));
        if matches!(kind, TabKind::Resource(_)) {
            let tab = focused_tab(cx, a);
            run(cx, a, "tab.contents", json!({ "tab": tab.0, "on": true }));
            let contents = cx.app(|cx| {
                (a.shell.read(cx).session().workspace.tab(tab)).is_some_and(|t| t.contents)
            });
            assert!(contents, "the Contents pane did not open");
            visit(cx, a, format!("{kind:?} with its Contents pane"));
        }
        // Text Comparison's + Bible menu, which the Starter subset's Bibles fill (an empty
        // Library has none to add).
        if *kind == TabKind::Tool(Tool::TextComparison) && !a.empty {
            assert!(
                shows_label(cx, a, "+ Bible"),
                "Text Comparison shows no + Bible"
            );
            click(cx, a, "+ Bible");
            assert!(shows_label(cx, a, "Add a Bible"), "+ Bible opened no menu");
            visit(cx, a, format!("{kind:?} with its + Bible menu"));
            press(cx, a, "escape");
        }
        if *kind != TabKind::Tool(Tool::Search) {
            continue;
        }
        let tab = focused_tab(cx, a);
        for view in ["grid", "chart", "analysis"] {
            run(cx, a, "search.view", json!({ "tab": tab.0, "value": view }));
            visit(cx, a, format!("{kind:?} in the {view} view"));
        }
        for mode in ["library", "notes"] {
            run(cx, a, "search.mode", json!({ "tab": tab.0, "value": mode }));
            run(cx, a, "search.run", json!({ "tab": tab.0, "text": "love" }));
            let now = cx.app(|cx| {
                (a.shell.read(cx).session().search_tab(tab)).map(|st| st.mode.id().to_string())
            });
            assert_eq!(now.as_deref(), Some(mode));
            visit(cx, a, format!("{kind:?} in {mode} mode"));
        }
    }
}

/// The toolbar panes, the Command box, the menus and the windows, each opened over the default
/// layout: what opens it, and what shows it is open (the egui audit's `every_overlay`).
type Overlay<C> = (&'static str, fn(&mut C, &A), fn(&mut C, &A) -> bool);

fn pane_open(cx: &mut impl Ctx, a: &A, which: Launcher) -> bool {
    cx.app(|cx| a.shell.read(cx).toolbar().open == Some(which))
}

/// Open the menu bar's `title` menu with a click on its trigger (the egui harness's
/// `open_menu`).
fn open_menu(cx: &mut impl Ctx, a: &A, title: &str) {
    let trigger = (elements(cx, a).into_iter())
        .find(|e| {
            e.label() == Some(title) && format!("{:?}", e.path()).contains(&format!("menu-{title}"))
        })
        .unwrap_or_else(|| panic!("no {title} menu"));
    let at = trigger.bounds().center();
    cx.win(a.handle, |w, cx| {
        w.pointer_move(at, cx);
        w.pointer_down(at, cx);
        w.pointer_up(at, cx);
    });
    settle(cx, a);
}

fn every_overlay<C: Ctx>() -> Vec<Overlay<C>> {
    vec![
        (
            "Library pane",
            |cx, a| press(cx, a, "alt-l"),
            |cx, a| pane_open(cx, a, Launcher::Library),
        ),
        (
            "Library pane, searching",
            |cx, a| {
                press(cx, a, "alt-l");
                type_text(cx, a, "kjv");
            },
            |cx, a| pane_open(cx, a, Launcher::Library),
        ),
        (
            "Guides pane",
            |cx, a| press(cx, a, "alt-g"),
            |cx, a| pane_open(cx, a, Launcher::Guides),
        ),
        (
            "Tools pane",
            |cx, a| press(cx, a, "alt-t"),
            |cx, a| pane_open(cx, a, Launcher::Tools),
        ),
        (
            "Layouts pane",
            |cx, a| press(cx, a, "alt-y"),
            |cx, a| pane_open(cx, a, Launcher::Layouts),
        ),
        (
            "Command box",
            |cx, a| {
                press(cx, a, "secondary-l");
                type_text(cx, a, "gen 1");
            },
            |cx, a| shows_label(cx, a, obs_ui_gpui::command_box::DROPDOWN_LABEL),
        ),
        (
            "View menu",
            |cx, a| open_menu(cx, a, "View"),
            |cx, a| shows_label(cx, a, "Toolbar position"),
        ),
        (
            "Help menu",
            |cx, a| open_menu(cx, a, "Help"),
            |cx, a| shows_label(cx, a, "Credits"),
        ),
        (
            "First-run tour",
            |cx, a| {
                run(cx, a, "help.tour", json!({}));
            },
            |cx, a| cx.app(|cx| a.shell.read(cx).session().tour().is_running()),
        ),
        (
            "Customize toolbar",
            |cx, a| {
                run(cx, a, "view.toolbar_customize", json!({}));
            },
            |cx, a| cx.app(|cx| a.shell.read(cx).toolbar().customizing.is_some()),
        ),
        (
            "Fonts",
            |cx, a| {
                run(cx, a, "view.fonts", json!({}));
            },
            |cx, a| cx.app(|cx| a.shell.read(cx).fonts_window().is_some()),
        ),
        (
            "Highlight styles",
            |cx, a| {
                run(cx, a, "view.highlight_styles", json!({}));
            },
            |cx, a| cx.app(|cx| a.shell.read(cx).styles_window().is_some()),
        ),
        (
            "Theme editor",
            |cx, a| {
                run(cx, a, "view.theme_editor", json!({}));
            },
            |cx, a| cx.app(|cx| a.shell.read(cx).theme_editor().is_some()),
        ),
        (
            "Copy verses",
            |cx, a| {
                run(
                    cx,
                    a,
                    "tool.copy_verses",
                    json!({ "passages": "Gen 1:1-3" }),
                );
            },
            |cx, a| cx.app(|cx| a.shell.read(cx).copy_window().is_some()),
        ),
        (
            "New Collection",
            |cx, a| {
                // The default layout's Library Tab is behind Word Info here.
                run(cx, a, "library.open", json!({}));
                tab_to(cx, a, obs_ui_gpui::library::NEW_COLLECTION);
                press(cx, a, "enter");
            },
            |cx, a| cx.app(|cx| a.shell.read(cx).library_ui().editor.is_some()),
        ),
        (
            "Right-click menu",
            |cx, a| {
                focus_text(cx, a, "kjv-strongs");
                press(cx, a, "shift-f10");
            },
            |cx, a| cx.app(|cx| a.shell.read(cx).context_menu().is_some()),
        ),
        // Last: its Esc closes the picker (#504), leaving the Theme editor open.
        (
            "Theme editor's colour picker",
            |cx, a| {
                run(cx, a, "view.theme_editor", json!({}));
                click(cx, a, "Text colour");
            },
            |cx, a| shows_label(cx, a, "R value"),
        ),
    ]
}

/// Click in the reading pane of the Tab showing Resource `id`, so the keyboard is in its text
/// (the egui harness's pointer over the text).
fn focus_text(cx: &mut impl Ctx, a: &A, id: &str) {
    let tab = tab_of(cx, a, id);
    let at = cx.app(|cx| {
        a.shell
            .read(cx)
            .pane(tab)
            .unwrap()
            .read(cx)
            .bounds()
            .center()
    });
    cx.win(a.handle, |w, cx| {
        w.pointer_move(at, cx);
        w.pointer_down(at, cx);
        w.pointer_up(at, cx);
    });
    settle(cx, a);
}

// ---------------------------------------------------------------------------------------
// Names and roles.

/// The roles a screen reader announces as something to act on: what AccessKit can click in the
/// egui audit's `unnamed` (what it can focus: [`is_interactive`]).
const INTERACTIVE: [Role; 20] = [
    Role::Button,
    Role::Link,
    Role::CheckBox,
    Role::Switch,
    Role::RadioButton,
    Role::TextInput,
    Role::MultilineTextInput,
    Role::SearchInput,
    Role::ComboBox,
    Role::MenuItem,
    Role::MenuItemCheckBox,
    Role::MenuItemRadio,
    Role::ListItem,
    Role::ListBoxOption,
    Role::Tab,
    Role::Cell,
    Role::Slider,
    Role::SpinButton,
    Role::TreeItem,
    Role::Splitter,
];

/// Whether a screen reader can act on node `e` (the egui audit's `unnamed`: AccessKit can
/// click or focus it): its role is one of [`INTERACTIVE`], or it has a role and takes the
/// keyboard (a focus binding was seen on it; GPUI then offers AccessKit's Focus). A node with
/// no role is no AccessKit node, and ARIA asks no name of a window or a scroll bar.
fn is_interactive(e: &ElementSnapshot) -> bool {
    match e.role() {
        None | Some(Role::Window | Role::ScrollBar) => false,
        Some(r) => INTERACTIVE.contains(&r) || e.focused().is_some(),
    }
}

/// A node's accessible name: its label, else (a Label's) its value.
fn name_of(e: &ElementSnapshot) -> String {
    match e.label().filter(|l| !l.trim().is_empty()) {
        Some(l) => l.to_string(),
        None if e.role() == Some(Role::Label) => e.value().unwrap_or_default().to_string(),
        None => String::new(),
    }
}

/// The visible interactive nodes of the last frame with no accessible name, described by role,
/// bounds and path (the egui audit's `unnamed`).
fn unnamed(cx: &mut impl Ctx, a: &A) -> Vec<String> {
    frames(cx, a, 1);
    unnamed_in(&elements(cx, a))
}

fn unnamed_in(elements: &[ElementSnapshot]) -> Vec<String> {
    let mut out: Vec<String> = (elements.iter())
        .filter(|e| e.visible() && is_interactive(e))
        .filter(|e| name_of(e).trim().is_empty())
        .map(|e| {
            let b = e.bounds();
            format!(
                "{:?} at ({:.0}, {:.0})–({:.0}, {:.0}) {:?}{}",
                e.role(),
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.right()),
                f32::from(b.bottom()),
                e.path().last(),
                e.value()
                    .map(|v| format!(" value {v:?}"))
                    .unwrap_or_default()
            )
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// What [`unnamed`] finds in each state of each of `kinds`.
fn audit_tabs(cx: &mut TestAppContext, a: &A, kinds: &[TabKind]) -> (Vec<String>, usize) {
    let mut failures = Vec::new();
    let mut checked = 0;
    each_tab_state(cx, a, kinds, |cx, a, what| {
        checked += interactive(&elements(cx, a));
        let bad = unnamed(cx, a);
        if !bad.is_empty() {
            failures.push(format!("{what}: {bad:#?}"));
        }
    });
    (failures, checked)
}

/// How many visible interactive nodes there are.
fn interactive(elements: &[ElementSnapshot]) -> usize {
    (elements.iter())
        .filter(|e| e.visible() && is_interactive(e))
        .count()
}

/// Acceptance (#182, #398): every Tab kind, with the Starter library's Resources and with an
/// empty Library (the Guides' get-the-Resource buttons), has no unnamed interactive node.
#[gpui_kit::test]
fn every_tab_kind_names_its_interactive_nodes(cx: &mut TestAppContext) {
    let a = launch(cx, "a11y-tabs", false);
    let (mut failures, mut checked) = audit_tabs(cx, &a, &every_tab_kind());
    close(cx, a);
    let a = launch(cx, "a11y-tabs-empty", true);
    // The Guides and Tools a Key is typed into, opened with none (their hint pages): first,
    // before any has had a Key in this Session.
    for id in UNKEYED {
        open_unkeyed(cx, &a, id);
        checked += interactive(&elements(cx, &a));
        let bad = unnamed(cx, &a);
        if !bad.is_empty() {
            failures.push(format!("{id} with no Key: {bad:#?}"));
        }
    }
    let without_resources: Vec<TabKind> = (every_tab_kind().into_iter())
        .filter(|k| !matches!(k, TabKind::Resource(_) | TabKind::About(_)))
        .collect();
    let (empty, n) = audit_tabs(cx, &a, &without_resources);
    failures.extend(empty);
    checked += n;
    let mut offered = false;
    // The empty pass reached the get-the-Resource buttons.
    for kind in [
        TabKind::Guide(Guide::PassageGuide),
        TabKind::Guide(Guide::WordStudy),
    ] {
        run(cx, &a, "layout.reset", json!({}));
        open_tab(cx, &a, &kind);
        offered |= shows_label(cx, &a, obs_ui_gpui::library::ADD_STARTER);
    }
    assert!(offered, "the empty pass reached no get-the-Resource button");
    close(cx, a);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    eprintln!("every_tab_kind_names_its_interactive_nodes: {checked} interactive nodes checked");
    assert!(checked > 2_000, "only {checked} interactive nodes checked");
}

/// Acceptance (#182, #398): every toolbar pane, the Command box's suggestions, the menus, the
/// windows, the right-click menu and the Theme editor's colour picker (#504) have no unnamed
/// interactive node, and Esc closes each.
#[gpui_kit::test]
fn every_pane_menu_and_window_names_its_interactive_nodes(cx: &mut TestAppContext) {
    let a = launch(cx, "a11y-overlays", false);
    let mut failures = Vec::new();
    for (name, open, is_open) in every_overlay::<TestAppContext>() {
        run(cx, &a, "layout.reset", json!({}));
        open(cx, &a);
        frames(cx, &a, 3);
        assert!(is_open(cx, &a), "{name} did not open: {:?}", labels(cx, &a));
        let bad = unnamed(cx, &a);
        if !bad.is_empty() {
            failures.push(format!("{name}: {bad:#?}"));
        }
        press(cx, &a, "escape");
        if is_open(cx, &a) {
            // A field in it had the keyboard: the first Esc left the field.
            press(cx, &a, "escape");
        }
        assert!(!is_open(cx, &a), "Esc leaves {name} open");
    }
    close(cx, a);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ---------------------------------------------------------------------------------------
// The keyboard alone: open, use, close.

/// The node that has the keyboard, its name (empty: it has none) and its bounds: the innermost
/// node whose focus scope holds the keyboard (the egui audit's AccessKit `tree.focus`; the
/// focused control itself when it records its focus, as every control the audit reaches does).
fn focused(cx: &mut impl Ctx, a: &A) -> Option<(String, gpui_kit::Bounds<gpui_kit::Pixels>)> {
    focused_in(cx, a, a.handle)
}

/// [`focused`] in window `handle`.
fn focused_in(
    cx: &mut impl Ctx,
    a: &A,
    handle: AnyWindowHandle,
) -> Option<(String, gpui_kit::Bounds<gpui_kit::Pixels>)> {
    focused_node_in(cx, a, handle).map(|e| (name_of(&e), e.bounds()))
}

/// The node [`focused_in`] reports.
fn focused_node_in(cx: &mut impl Ctx, a: &A, handle: AnyWindowHandle) -> Option<ElementSnapshot> {
    frames(cx, a, 1);
    (cx.win(handle, |w, _| w.elements()).into_iter())
        .filter(|e| e.focused() == Some(true))
        .max_by_key(|e| e.path().len())
}

/// How much bigger than the focused node its focus ring may be, in points: the egui audit's 8,
/// and 12 round a text field, whose node is its editing area inside the 10-pt padding of the
/// frame the ring goes round (egui's node is the whole frame).
fn ring_slack(role: Option<Role>) -> f32 {
    match role {
        Some(Role::TextInput | Role::SearchInput | Role::MultilineTextInput) => 12.0,
        _ => 8.0,
    }
}

/// A border in the focus colour (lapis; a primary button's inner ring in its label's colour)
/// is painted round the focused node (the egui audit's `assert_focus_ring`).
fn assert_focus_ring(cx: &mut impl Ctx, a: &A) {
    assert_focus_ring_in(cx, a, a.handle);
}

/// [`assert_focus_ring`] in window `handle`.
fn assert_focus_ring_in(cx: &mut impl Ctx, a: &A, handle: AnyWindowHandle) {
    let node = focused_node_in(cx, a, handle).expect("something has the keyboard");
    let (name, bounds, slack) = (name_of(&node), node.bounds(), ring_slack(node.role()));
    let (quads, scale, look) = cx.win(handle, |w, cx| {
        (
            w.painted_quads(),
            w.scale_factor(),
            obs_ui_gpui::theme::look(cx),
        )
    });
    let lapis = obs_ui_gpui::tokens::rgba(look.chrome.lapis);
    let inner = obs_ui_gpui::tokens::rgba(obs_ui_gpui::components::on_lapis(&look));
    let same = |a: gpui_kit::Hsla, b: gpui_kit::Rgba| {
        let a = gpui_kit::Rgba::from(a);
        (a.r - b.r).abs() < 0.01
            && (a.g - b.g).abs() < 0.01
            && (a.b - b.b).abs() < 0.01
            && a.a > 0.99
    };
    let px = |v: gpui_kit::ScaledPixels| v.0 / scale;
    let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (x1, y1) = (f32::from(bounds.right()), f32::from(bounds.bottom()));
    let found = quads.iter().any(|q| {
        let ring = same(q.border_color, lapis)
            || (same(q.border_color, inner)
                && q.background.as_solid().is_some_and(|b| same(b, lapis)));
        let width = q.border_widths.top.0.max(q.border_widths.left.0) / scale;
        let (qx0, qy0) = (px(q.bounds.origin.x), px(q.bounds.origin.y));
        let (qx1, qy1) = (
            qx0 + px(q.bounds.size.width),
            qy0 + px(q.bounds.size.height),
        );
        ring && width >= 1.0
            // The ring round the node: it holds the node (4 points to spare) and is no more
            // than `slack` bigger.
            && qx0 <= x0 + 4.0
            && qy0 <= y0 + 4.0
            && qx1 >= x1 - 4.0
            && qy1 >= y1 - 4.0
            && qx0 >= x0 - slack
            && qy0 >= y0 - slack
            && qx1 <= x1 + slack
            && qy1 <= y1 + slack
    });
    assert!(found, "no focus ring round {name:?} at {bounds:?}");
}

/// Press Tab until the node named `name` has the keyboard, and check it shows it (the egui
/// audit's `tab_to`).
fn tab_to(cx: &mut impl Ctx, a: &A, name: &str) {
    tab_to_in(cx, a, a.handle, name);
}

/// [`tab_to`] in window `handle`.
fn tab_to_in(cx: &mut impl Ctx, a: &A, handle: AnyWindowHandle, name: &str) {
    let mut seen = Vec::new();
    for _ in 0..200 {
        if let Some((n, _)) = focused_in(cx, a, handle) {
            if n == name {
                assert_focus_ring_in(cx, a, handle);
                return;
            }
            seen.push(n);
        }
        press_in(cx, a, handle, "tab");
    }
    panic!("Tab never reached {name:?}; it went through {seen:?}");
}

/// Ctrl+L (Cmd+L), `text`, Enter: the Command box runs its best suggestion.
fn command(cx: &mut impl Ctx, a: &A, text: &str) {
    press(cx, a, "secondary-l");
    type_text(cx, a, text);
    press(cx, a, "enter");
}

fn count_of(cx: &mut impl Ctx, a: &A, kind: &TabKind) -> usize {
    cx.app(|cx| {
        (a.shell.read(cx).session().workspace.tabs())
            .filter(|t| t.kind == *kind)
            .count()
    })
}

/// Ctrl+W (Cmd+W) closes the focused Tab, of `kind`.
fn close_tab(cx: &mut impl Ctx, a: &A, kind: &TabKind) {
    assert_eq!(focused_kind(cx, a).as_ref(), Some(kind));
    let before = count_of(cx, a, kind);
    press(cx, a, "secondary-w");
    assert_eq!(
        count_of(cx, a, kind),
        before - 1,
        "Ctrl+W left {kind:?} open"
    );
}

/// The Tab showing Resource `id`.
fn tab_of(cx: &mut impl Ctx, a: &A, id: &str) -> TabId {
    cx.app(|cx| {
        (a.shell.read(cx).session().workspace.tabs())
            .find(|t| t.kind == TabKind::Resource(id.into()))
            .map(|t| t.id)
            .unwrap_or_else(|| panic!("no {id} Tab"))
    })
}

/// Where Tab `tab` is (its history's current Verse).
fn location(cx: &mut impl Ctx, a: &A, tab: TabId) -> Option<obs_scripture::Verse> {
    cx.app(|cx| {
        let ws = &a.shell.read(cx).session().workspace;
        ws.tab(tab).and_then(|t| t.history.current())
    })
}

/// The audit's launch with the keyboard in the KJV's text (the egui `keyboard_harness`).
fn keyboard_harness(cx: &mut TestAppContext, name: &str) -> A {
    let a = launch(cx, name, false);
    focus_text(cx, &a, "kjv-strongs");
    a
}

/// A list or menu drawn over a window (a font list, a drop-down): its options are shown.
fn list_open(cx: &mut impl Ctx, a: &A) -> bool {
    frames(cx, a, 1);
    (elements(cx, a).iter()).any(|e| {
        e.visible()
            && matches!(
                e.role(),
                Some(Role::ListBoxOption | Role::MenuItem | Role::MenuItemRadio)
            )
    })
}

/// Fonts (#138): open the window, open a font list, close both with Esc.
#[gpui_kit::test]
fn keyboard_only_fonts(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-fonts");
    command(cx, &a, "fonts");
    assert!(cx.app(|cx| a.shell.read(cx).fonts_window().is_some()));
    tab_to(cx, &a, "Latin text font");
    press(cx, &a, "space");
    assert!(list_open(cx, &a), "the font list did not open");
    press(cx, &a, "escape");
    assert!(!list_open(cx, &a), "Esc left the font list open");
    assert!(
        cx.app(|cx| a.shell.read(cx).fonts_window().is_some()),
        "one Esc closes the list only"
    );
    press(cx, &a, "escape");
    assert!(cx.app(|cx| a.shell.read(cx).fonts_window().is_none()));
    close(cx, a);
}

/// A Note card's grip (#216) is a Tab stop named "Drag to move this Note" with a focus ring,
/// as egui's grip (`Sense::drag`, focusable) is; Enter and Space do nothing there, as in egui,
/// where a widget that senses no click takes neither.
#[gpui_kit::test]
fn keyboard_only_note_card_grip(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-note-grip");
    let id = run(
        cx,
        &a,
        "annotation.note",
        json!({ "passage": "Gen 1:1", "body": "light" }),
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    command(cx, &a, "notes");
    assert_eq!(focused_kind(cx, &a), Some(TabKind::Tool(Tool::Notes)));
    let grip = obs_ui_gpui::notes::NOTE_GRIP;
    tab_to(cx, &a, grip);
    let note = |cx: &mut TestAppContext| {
        cx.app(|cx| {
            let a = a.shell.read(cx).session().annotation(&id).unwrap();
            (a.body().to_string(), format!("{:?}", a.anchor))
        })
    };
    let before = note(cx);
    for key in ["enter", "space"] {
        press(cx, &a, key);
        assert_eq!(focused(cx, &a).map(|f| f.0).as_deref(), Some(grip), "{key}");
        assert_eq!(
            focused_kind(cx, &a),
            Some(TabKind::Tool(Tool::Notes)),
            "{key}"
        );
        let (edit, reanchor) = cx.app(|cx| {
            let s = a.shell.read(cx);
            (s.card_edit().is_some(), s.reanchor().is_some())
        });
        assert!(!edit && !reanchor, "{key}: no editor, no Move Note box");
        assert_eq!(note(cx), before, "{key}");
    }
    close(cx, a);
}

/// The Command box (#139): Ctrl+L, a reference, Enter; Esc leaves it.
#[gpui_kit::test]
fn keyboard_only_command_box(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-command-box");
    press(cx, &a, "secondary-l");
    assert_eq!(
        focused(cx, &a).map(|f| f.0).as_deref(),
        Some(obs_ui_gpui::command_box::BOX_LABEL)
    );
    assert_focus_ring(cx, &a);
    type_text(cx, &a, "gen 1:3");
    assert!(shows_label(
        cx,
        &a,
        obs_ui_gpui::command_box::DROPDOWN_LABEL
    ));
    press(cx, &a, "enter");
    let kjv = tab_of(cx, &a, "kjv-strongs");
    assert_eq!(
        location(cx, &a, kjv),
        Some(obs_scripture::Verse::new(
            obs_scripture::Book::Genesis,
            1,
            3
        ))
    );
    press(cx, &a, "secondary-l");
    press(cx, &a, "escape");
    assert_ne!(
        focused(cx, &a).map(|f| f.0).as_deref(),
        Some(obs_ui_gpui::command_box::BOX_LABEL)
    );
    close(cx, a);
}

/// Customize toolbar… (#141): open it, pick Labels only, close it with Esc.
#[gpui_kit::test]
fn keyboard_only_customize_toolbar(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-customize");
    command(cx, &a, "customize toolbar");
    assert!(cx.app(|cx| a.shell.read(cx).toolbar().customizing.is_some()));
    tab_to(cx, &a, "Labels only");
    press(cx, &a, "space");
    assert_eq!(
        cx.app(|cx| a.shell.read(cx).session().toolbar.labels),
        obs_engine::LauncherLabels::LabelsOnly
    );
    press(cx, &a, "escape");
    assert!(cx.app(|cx| a.shell.read(cx).toolbar().customizing.is_none()));
    close(cx, a);
}

/// The right-click menu (#142) from the keyboard alone: Shift+F10 in a Bible acts on the
/// Verse at the top of the view; Passage Guide opens it.
#[gpui_kit::test]
fn keyboard_only_right_click_menu(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-menu");
    assert_eq!(focused_resource(cx, &a).as_deref(), Some("kjv-strongs"));
    let menu =
        |cx: &mut TestAppContext, a: &A| cx.app(|cx| a.shell.read(cx).context_menu().is_some());
    press(cx, &a, "shift-f10");
    assert!(menu(cx, &a), "Shift+F10 opened no menu");
    press(cx, &a, "escape");
    assert!(!menu(cx, &a), "Esc left the menu open");
    press(cx, &a, "shift-f10");
    tab_to(cx, &a, "Verse: Gen 1:1");
    tab_to(cx, &a, "Passage Guide");
    press(cx, &a, "enter");
    assert_eq!(
        focused_kind(cx, &a),
        Some(TabKind::Guide(Guide::PassageGuide))
    );
    close_tab(cx, &a, &TabKind::Guide(Guide::PassageGuide));
    close(cx, a);
}

/// Home (#178): Alt+H opens it; a card moves down and Open Home at launch turns on from the
/// keyboard; a Quick start opens its Guide.
#[gpui_kit::test]
fn keyboard_only_home(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-home");
    press(cx, &a, "alt-h");
    assert_eq!(focused_kind(cx, &a), Some(TabKind::Home));
    tab_to(cx, &a, "Open Home at launch");
    press(cx, &a, "space");
    assert!(cx.app(|cx| a.shell.read(cx).session().home_opens_at_launch()));
    tab_to(cx, &a, "Move Today's reading down");
    press(cx, &a, "enter");
    assert_eq!(
        cx.app(|cx| a.shell.read(cx).session().home_settings().cards[1].card),
        obs_engine::HomeCard::TodaysReading
    );
    tab_to(cx, &a, "Word Study");
    press(cx, &a, "enter");
    assert_eq!(focused_kind(cx, &a), Some(TabKind::Guide(Guide::WordStudy)));
    close(cx, a);
}

/// The Factbook (#149): from the Guides pane, a name, Enter; then the Summary's link to his
/// father opens the father's Factbook in the same Tab.
#[gpui_kit::test]
fn keyboard_only_factbook(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-factbook");
    press(cx, &a, "alt-g");
    assert!(
        pane_open(cx, &a, Launcher::Guides),
        "Alt+G opened no Guides pane"
    );
    tab_to(cx, &a, "Factbook: A person or place, e.g. Abraham");
    type_text(cx, &a, "Abraham");
    press(cx, &a, "enter");
    assert_eq!(focused_kind(cx, &a), Some(TabKind::Guide(Guide::Factbook)));
    // The Factbook's own Tab: the Summary's link moves it, it doesn't open another (#392).
    let factbook = focused_tab(cx, &a);
    let entry = |cx: &mut TestAppContext, a: &A| {
        let tab = factbook;
        cx.app(|cx| {
            (a.shell.read(cx).session().workspace.tab(tab)).and_then(|t| t.entry_history.current())
        })
    };
    assert_eq!(
        entry(cx, &a),
        Some(obs_model::Key::Headword("Abraham@Gen.11.26-1Pe".into()))
    );
    tab_to(cx, &a, "Terah");
    press(cx, &a, "enter");
    assert_eq!(focused_tab(cx, &a), factbook, "Terah opened in another Tab");
    assert_eq!(
        entry(cx, &a),
        Some(obs_model::Key::Headword("Terah@Gen.11.24-Luk".into())),
        "the link went nowhere"
    );
    close_tab(cx, &a, &TabKind::Guide(Guide::Factbook));
    close(cx, a);
}

/// Parallel resources (#151): Ctrl+] shows the next Bible in the same Tab; its Previous
/// button goes back.
#[gpui_kit::test]
fn keyboard_only_parallel_resources(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-parallel");
    assert_eq!(focused_resource(cx, &a).as_deref(), Some("kjv-strongs"));
    press(cx, &a, "secondary-]");
    let next = focused_resource(cx, &a).unwrap();
    assert_ne!(next, "kjv-strongs");
    tab_to(cx, &a, "Previous of your Bibles");
    press(cx, &a, "enter");
    assert_eq!(focused_resource(cx, &a).as_deref(), Some("kjv-strongs"));
    close(cx, a);
}

/// Keyboard shortcuts (#177): filter to Larger text, record Ctrl+Up (Cmd+Up) for it, Reset,
/// close.
#[gpui_kit::test]
fn keyboard_only_keyboard_shortcuts(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-keys");
    command(cx, &a, "keyboard shortcuts");
    assert_eq!(focused_kind(cx, &a), Some(TabKind::KeyboardShortcuts));
    // GPUI names a header's Filter box for its Tab, where egui's is "Filter".
    let filter =
        obs_ui_gpui::workspace::box_label(obs_engine::HeaderBox::Filter, "Keyboard shortcuts");
    tab_to(cx, &a, &filter);
    type_text(cx, &a, "larger");
    let shown = obs_ui_gpui::workspace::key_label("Ctrl+Plus");
    tab_to(
        cx,
        &a,
        &obs_ui_gpui::keys::shortcut_name("Larger text", &shown),
    );
    press(cx, &a, "enter");
    assert!(cx.app(|cx| a.shell.read(cx).keys_ui().is_recording()));
    press(cx, &a, "secondary-up");
    let shortcut = |cx: &mut TestAppContext, a: &A| {
        cx.app(|cx| {
            (a.shell.read(cx).session())
                .shortcut("view.text_larger")
                .map(str::to_string)
        })
    };
    assert_eq!(shortcut(cx, &a).as_deref(), Some("Ctrl+Up"));
    tab_to(cx, &a, "Reset the Larger text shortcut");
    press(cx, &a, "enter");
    assert_eq!(shortcut(cx, &a).as_deref(), Some("Ctrl+Plus"));
    close_tab(cx, &a, &TabKind::KeyboardShortcuts);
    close(cx, a);
}

/// Settings (#213): Ctrl+, opens it with the search box ready; pick a Page tone, Reset it,
/// turn a toggle on and off, close.
#[gpui_kit::test]
fn keyboard_only_settings(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-settings");
    press(cx, &a, "secondary-,");
    assert_eq!(focused_kind(cx, &a), Some(TabKind::Settings));
    // The search box has the keyboard already.
    assert_eq!(
        focused(cx, &a).map(|f| f.0).as_deref(),
        Some("Search settings")
    );
    type_text(cx, &a, "page tone");
    tab_to(cx, &a, "Page tone: Sepia");
    press(cx, &a, "space");
    let tone = |cx: &mut TestAppContext, a: &A| {
        cx.app(|cx| a.shell.read(cx).session().appearance.page_tone)
    };
    assert_eq!(tone(cx, &a), PageTone::Sepia);
    tab_to(cx, &a, "Reset Page tone");
    press(cx, &a, "enter");
    assert_eq!(tone(cx, &a), PageTone::Auto);
    tab_to(cx, &a, "Search settings");
    press(cx, &a, "secondary-a");
    type_text(cx, &a, "red letter");
    tab_to(cx, &a, "Red letter");
    press(cx, &a, "space");
    let red =
        |cx: &mut TestAppContext, a: &A| cx.app(|cx| a.shell.read(cx).session().text.red_letter);
    assert!(!red(cx, &a));
    tab_to(cx, &a, "Reset Red letter");
    press(cx, &a, "enter");
    assert!(red(cx, &a));
    close_tab(cx, &a, &TabKind::Settings);
    close(cx, a);
}

/// The Command box's rows lie the same in High contrast, where the highlighted one is framed:
/// the frame is drawn inside the row, as egui's `components::selected_row` strokes it (#398
/// review N6).
#[gpui_kit::test]
fn the_command_boxs_rows_do_not_grow_in_high_contrast(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-command-box-rows");
    press(cx, &a, "secondary-l");
    type_text(cx, &a, "gen");
    // Each row's size (the box itself sits where High contrast's toolbar puts it).
    let rows = |cx: &mut TestAppContext, a: &A| -> Vec<gpui_kit::Size<gpui_kit::Pixels>> {
        frames(cx, a, 1);
        (elements(cx, a).into_iter())
            .filter(|e| e.visible() && e.role() == Some(Role::ListBoxOption))
            .map(|e| e.bounds().size)
            .collect()
    };
    let light = rows(cx, &a);
    assert!(
        light.len() > 1,
        "the Command box shows {} rows",
        light.len()
    );
    run(
        cx,
        &a,
        "view.theme",
        json!({ "value": "high_contrast_light" }),
    );
    assert!(cx.app(|cx| obs_ui_gpui::theme::look(cx).chrome.high_contrast));
    assert!(shows_label(
        cx,
        &a,
        obs_ui_gpui::command_box::DROPDOWN_LABEL
    ));
    assert_eq!(rows(cx, &a), light);
    close(cx, a);
}

/// A separator between Panels (#182): Tab reaches it and the arrow keys move it.
#[gpui_kit::test]
fn keyboard_only_panel_separator(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-separator");
    // The KJV fills the left Panel: its pane widens as the Panel does.
    let kjv = tab_of(cx, &a, "kjv-strongs");
    let left = |cx: &mut TestAppContext, a: &A| -> f32 {
        cx.app(|cx| {
            f32::from(
                a.shell
                    .read(cx)
                    .pane(kjv)
                    .unwrap()
                    .read(cx)
                    .bounds()
                    .size
                    .width,
            )
        })
    };
    let before = left(cx, &a);
    tab_to(cx, &a, SEPARATOR);
    press(cx, &a, "right");
    press(cx, &a, "right");
    let after = left(cx, &a);
    assert!((after - before - 48.0).abs() < 2.0, "{before} -> {after}");
    assert_eq!(
        focused(cx, &a).map(|f| f.0).as_deref(),
        Some(SEPARATOR),
        "the arrow keys moved the focus away"
    );
    close(cx, a);
}

/// A key down and up in window `handle` as the platform sends them, with no frame forced: the
/// window draws only what asked for one (GPUI's test mode draws a window left dirty when the
/// update ends).
fn key_unforced(w: &mut Window, key: &str, cx: &mut App) {
    use gpui_kit::InputEvent as _;
    let keystroke = gpui_kit::Keystroke::parse_with_os(key, cx.platform_info().os).unwrap();
    let down = gpui_kit::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    };
    w.dispatch_event(down.to_platform_input(), cx);
    w.dispatch_event(gpui_kit::KeyUpEvent { keystroke }.to_platform_input(), cx);
}

/// The focused separator where the last frame drew it, with no frame forced.
fn separator_drawn(cx: &mut TestAppContext, a: &A) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    (elements(cx, a).into_iter())
        .find(|e| e.focused() == Some(true) && e.label() == Some(SEPARATOR))
        .expect("the separator has the keyboard")
        .bounds()
}

/// The focused separator moves on from where the last arrow key left it, and is drawn there,
/// with no frame forced between the keys (#398 review B1); `width`: the left Panel's width.
fn separator_moves_unforced(
    cx: &mut TestAppContext,
    a: &A,
    width: impl Fn(&mut TestAppContext, &A) -> f32,
) {
    tab_to(cx, a, SEPARATOR);
    let before = width(cx, a);
    let at = separator_drawn(cx, a).origin.x;
    // Two keys in one update, then two with only the frames they ask for between them.
    cx.win(a.handle, |w, cx| {
        key_unforced(w, "right", cx);
        key_unforced(w, "right", cx);
    });
    cx.park();
    for _ in 0..2 {
        cx.win(a.handle, |w, cx| key_unforced(w, "right", cx));
        cx.park();
    }
    let after = width(cx, a);
    assert!((after - before - 96.0).abs() < 2.0, "{before} -> {after}");
    let moved = f32::from(separator_drawn(cx, a).origin.x - at);
    assert!(
        (moved - 96.0).abs() < 2.0,
        "the separator is drawn {moved} pt on"
    );
}

/// [`separator_moves_unforced`] between a Bible and the Panel beside it, and between two Panels
/// whose width starts no layout (History | Favorites): Reduce motion is on (the audit's launch)
/// and no job runs, so nothing but the separators asks for a frame.
#[gpui_kit::test]
fn a_separator_moves_on_from_the_last_arrow_key_without_a_frame_between(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-separator-unforced");
    assert!(cx.app(|cx| a.shell.read(cx).session().appearance.reduce_motion));
    let kjv = tab_of(cx, &a, "kjv-strongs");
    separator_moves_unforced(cx, &a, |cx, a| {
        cx.app(|cx| {
            let pane = a.shell.read(cx).pane(kjv).unwrap();
            f32::from(pane.read(cx).bounds().size.width)
        })
    });

    let tabs: Vec<TabId> = cx.app(|cx| {
        (a.shell.read(cx).session().workspace.tabs())
            .map(|t| t.id)
            .collect()
    });
    for tab in tabs {
        run(cx, &a, "tab.close", json!({ "tab": tab.0 }));
    }
    run(cx, &a, "tool.history", json!({}));
    run(cx, &a, "tool.favorites", json!({ "split": true }));
    // The separator itself: where the dock laid the Panels out when it was drawn.
    separator_moves_unforced(cx, &a, |cx, a| f32::from(separator_drawn(cx, a).origin.x));
    close(cx, a);
}

/// The first arrow key after a layout no key made (the default layout, a Panel opened beside
/// another) moves the separator exactly [`STEP`](obs_ui_gpui::separators::STEP) points, as egui's
/// does, and so does the next (#398 review NB1: the dock's divider used to add half a point).
#[gpui_kit::test]
fn a_separators_first_arrow_key_moves_it_exactly_one_step(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-separator-step");
    let step = obs_ui_gpui::separators::STEP;
    let mut steps = Vec::new();
    for layout in ["default", "History | Favorites"] {
        if layout != "default" {
            let tabs: Vec<TabId> = cx.app(|cx| {
                (a.shell.read(cx).session().workspace.tabs())
                    .map(|t| t.id)
                    .collect()
            });
            for tab in tabs {
                run(cx, &a, "tab.close", json!({ "tab": tab.0 }));
            }
            run(cx, &a, "tool.history", json!({}));
            run(cx, &a, "tool.favorites", json!({ "split": true }));
        }
        tab_to(cx, &a, SEPARATOR);
        for key in ["right", "right", "left"] {
            let at = f32::from(separator_drawn(cx, &a).origin.x);
            press(cx, &a, key);
            let moved = f32::from(separator_drawn(cx, &a).origin.x) - at;
            steps.push((layout, key, moved));
        }
    }
    let off: Vec<_> = (steps.iter())
        .filter(|(_, key, moved)| {
            let want = if *key == "left" { -step } else { step };
            (moved - want).abs() > 0.01
        })
        .collect();
    assert!(off.is_empty(), "steps not {step} pt: {off:?} of {steps:?}");
    close(cx, a);
}

/// The Timeline (#185): Tab reaches every entry on the axis. Enter on Fit shows the whole
/// Timeline, on an Era fits the view to it (the keyboard stays on it), on an Event moves the
/// Link set's Bible to its Passage, on a Lifespan opens the person's Factbook.
#[gpui_kit::test]
fn keyboard_only_timeline(cx: &mut TestAppContext) {
    use obs_scripture::{Book, Verse};
    let a = keyboard_harness(cx, "kb-timeline");
    let kjv = tab_of(cx, &a, "kjv-strongs");
    command(cx, &a, "timeline");
    assert_eq!(focused_kind(cx, &a), Some(TabKind::Tool(Tool::Timeline)));
    assert_eq!(location(cx, &a, kjv), Some(Verse::new(Book::Genesis, 1, 1)));
    let timeline = focused_tab(cx, &a);
    // The axis's width (its node is named "Timeline from …").
    let axis = |cx: &mut TestAppContext, a: &A| {
        (elements(cx, a).into_iter())
            .find(|e| {
                e.visible()
                    && e.role() == Some(Role::Image)
                    && e.label().is_some_and(|l| l.starts_with("Timeline from"))
            })
            .expect("the Timeline's axis")
            .bounds()
            .size
            .width
    };
    // The Bible is at Genesis 1:1, so the axis shows the Creation; Fit shows it all.
    tab_to(cx, &a, "Fit");
    press(cx, &a, "enter");
    let patriarchs = "Era: Patriarchs, 1996–1635 BC";
    tab_to(cx, &a, patriarchs);
    press(cx, &a, "enter");
    let (name, band) = focused(cx, &a).unwrap();
    assert_eq!(name, patriarchs, "Enter moved the keyboard off the Era");
    let width = axis(cx, &a);
    assert!(
        band.size.width >= width - gpui_kit::px(60.0),
        "the view did not fit the Era: {band:?} on an axis {width:?} wide"
    );
    tab_to(cx, &a, "Event: Birth of Abraham, 1996 BC");
    press(cx, &a, "enter");
    // The Link set moved there: the Timeline with it, and the Bible to the nearest Verse it
    // has (the test KJV ends at Genesis 1:3).
    assert_eq!(
        location(cx, &a, timeline),
        Some(Verse::new(Book::Genesis, 11, 26)),
        "the Event's Passage did not open"
    );
    assert_eq!(
        location(cx, &a, kjv),
        Some(Verse::new(Book::Genesis, 1, 3)),
        "the Bible did not follow from Genesis 1:1"
    );
    tab_to(cx, &a, "Lifespan: Abraham, 1996–1821 BC");
    press(cx, &a, "enter");
    assert_eq!(focused_kind(cx, &a), Some(TabKind::Guide(Guide::Factbook)));
    let factbook = focused_tab(cx, &a);
    let entry = cx.app(|cx| {
        (a.shell.read(cx).session().workspace.tab(factbook)).and_then(|t| t.entry_history.current())
    });
    assert_eq!(
        entry,
        Some(obs_model::Key::Headword("Abraham@Gen.11.26-1Pe".into()))
    );
    close_tab(cx, &a, &TabKind::Guide(Guide::Factbook));
    close(cx, a);
}

/// A floating window that is an OS window of its own (#152, #388) is as usable by keyboard
/// and screen reader as the main window (#182): no unnamed control, the focus ring on the
/// control Tab reaches (the Search Tab's own view buttons), and a named separator between its
/// Panels that the arrow keys move.
#[gpui_kit::test]
fn keyboard_only_floating_window(cx: &mut TestAppContext) {
    let a = keyboard_harness(cx, "kb-floating");
    press(cx, &a, "secondary-shift-f");
    assert_eq!(focused_kind(cx, &a), Some(TabKind::Tool(Tool::Search)));
    let search = focused_tab(cx, &a);
    run(cx, &a, "tab.float", json!({ "tab": search.0 }));
    let w = cx.app(|cx| a.shell.read(cx).floating_windows()[0]);
    let fh = floating_handles(cx, &a)[0];
    // A Bible in a Panel beside the Search Tab, in the same window.
    run(
        cx,
        &a,
        "resource.open",
        json!({ "id": "kjv-strongs", "split": true }),
    );
    let tabs = cx.app(|cx| a.shell.read(cx).session().workspace.window_tabs(w).len());
    assert_eq!(tabs, 2, "the Bible opened in the floating window");
    frames(cx, &a, 2);
    let bad = unnamed_in(&cx.win(fh, |w, _| w.elements()));
    assert!(bad.is_empty(), "unnamed in the floating window: {bad:#?}");

    tab_to_in(cx, &a, fh, "Search for");
    type_text_in(cx, &a, fh, "God");
    press_in(cx, &a, fh, "enter");
    tab_to_in(cx, &a, fh, "Grid");
    press_in(cx, &a, fh, "enter");
    let view = cx.app(|cx| {
        a.shell
            .read(cx)
            .session()
            .search_tab(search)
            .map(|t| t.view)
    });
    assert_eq!(view, Some(obs_engine::ResultsView::Grid));

    // The Bible fills the right Panel: its pane narrows as the left Panel widens.
    let kjv = cx.app(|cx| {
        let ws = &a.shell.read(cx).session().workspace;
        (ws.window_tabs(w).into_iter())
            .find(|t| {
                ws.tab(*t)
                    .is_some_and(|t| t.kind == TabKind::Resource("kjv-strongs".into()))
            })
            .unwrap()
    });
    let width = |cx: &mut TestAppContext, a: &A| -> f32 {
        cx.app(|cx| {
            f32::from(
                a.shell
                    .read(cx)
                    .pane(kjv)
                    .unwrap()
                    .read(cx)
                    .bounds()
                    .size
                    .width,
            )
        })
    };
    let before = width(cx, &a);
    tab_to_in(cx, &a, fh, SEPARATOR);
    press_in(cx, &a, fh, "right");
    press_in(cx, &a, fh, "right");
    let after = width(cx, &a);
    assert!((before - after - 48.0).abs() < 2.0, "{before} -> {after}");
    assert_eq!(
        focused_in(cx, &a, fh).map(|f| f.0).as_deref(),
        Some(SEPARATOR),
        "the arrow keys moved the focus away"
    );
    close(cx, a);
}

/// A separator between Panels' accessible name (the egui `tile_handles::SEPARATOR`).
const SEPARATOR: &str = "Resize Panels";

// ---------------------------------------------------------------------------------------
// Contrast: every theme × Page tone.

/// What the window painted in its last frame.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn painted(cx: &mut gpui_kit::HeadlessAppContext, a: &A) -> support::paint::PaintedFrame {
    frames(cx, a, 1);
    cx.capture_screenshot(a.handle)
        .expect("the recording renderer");
    support::paint::last_frame()
}

/// The bounds of the controls that are disabled (WCAG asks no contrast of an inactive
/// control's text) and of pictures of another theme (the Theme editor's preview, #224: a
/// sample of colours the user is choosing, part of an image; the editor lists the pairs that
/// do not read).
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn exempt(elements: &[ElementSnapshot]) -> Vec<gpui_kit::Bounds<f32>> {
    (elements.iter())
        .filter(|e| e.visible())
        .filter(|e| {
            e.disabled() == Some(true)
                || (e.role() == Some(Role::Image)
                    && e.label().is_some_and(|l| l.starts_with("Preview of")))
        })
        .map(|e| {
            let b = e.bounds();
            gpui_kit::Bounds::new(
                gpui_kit::point(f32::from(b.origin.x), f32::from(b.origin.y)),
                gpui_kit::size(f32::from(b.size.width), f32::from(b.size.height)),
            )
        })
        .collect()
}

/// The text runs of the last frame and those below AA (AAA in High contrast), described (the
/// egui audit's `contrast_failures`). Unlike egui's, text laid out by the layout workers
/// (Resource text, a Note's, the User guide's) is checked too, against what it is painted on.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn contrast_failures(cx: &mut gpui_kit::HeadlessAppContext, a: &A) -> (usize, Vec<String>) {
    let frame = painted(cx, a);
    let look = cx.app(|cx| obs_ui_gpui::theme::look(cx));
    let base = support::paint::Srgb::of(look.chrome.shell);
    let viewport = gpui_kit::Bounds::new(
        gpui_kit::point(0.0, 0.0),
        gpui_kit::size(
            obs_ui_gpui::tokens::WINDOW_WIDTH,
            obs_ui_gpui::tokens::WINDOW_HEIGHT,
        ),
    );
    let exempt = exempt(&elements(cx, a));
    let texts: Vec<_> = (frame.texts(base, viewport).into_iter())
        .filter(|t| !exempt.iter().any(|d| d.contains(&t.bounds.center())))
        .collect();
    let mut out: Vec<String> = (texts.iter())
        .filter_map(|t| {
            let ratio = obs_reading::contrast(t.color.rgb(), t.background.rgb());
            let needs = t.required(look.chrome.high_contrast);
            (ratio < needs).then(|| {
                format!(
                    "{}{:?} {} on {}: {ratio:.2}:1 (needs {needs}:1)",
                    if t.laid { "laid " } else { "" },
                    t.text,
                    t.color,
                    t.background
                )
            })
        })
        .collect();
    out.sort();
    out.dedup();
    (texts.len(), out)
}

/// Every theme × Page tone, applied and drawn (the egui audit's `each_theme_and_tone`).
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn each_theme_and_tone(
    cx: &mut gpui_kit::HeadlessAppContext,
    a: &A,
    mut check: impl FnMut(&mut gpui_kit::HeadlessAppContext, &str, &str),
) {
    for theme in ["light", "dark", "high_contrast_light", "high_contrast_dark"] {
        for (_, tone, _) in PageTone::ALL {
            run(cx, a, "view.theme", json!({ "value": theme }));
            run(cx, a, "view.page_tone", json!({ "value": tone }));
            let high_contrast = cx.app(|cx| obs_ui_gpui::theme::look(cx).chrome.high_contrast);
            assert_eq!(
                high_contrast,
                theme.starts_with("high_contrast"),
                "{theme} is drawn"
            );
            check(cx, theme, tone);
        }
    }
}

/// Ports high_contrast_tests
/// `the_high_contrast_themes_draw_aaa_chrome_heavy_focus_rings_and_underlined_links`, its links
/// (#504): in Light a link is not underlined at rest; in High contrast light and dark every
/// link is, as egui's `components::link` draws it: Home's Open the Library, a Guide's Passage
/// link (the Cross-references Tool's) and the missing-resource state's Import a file…. (The
/// Themes' colours and the heavy focus ring are `every_surface_meets_wcag_aa_contrast_…`'s and
/// `tests/gpui/components.rs`'.)
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn the_high_contrast_themes_draw_aaa_chrome_heavy_focus_rings_and_underlined_links() {
    let mut cx = support::paint::context();
    let underlined = |cx: &mut gpui_kit::HeadlessAppContext, a: &A, label: &str| {
        let link = (elements(cx, a).into_iter())
            .filter(|e| e.visible() && e.label() == Some(label))
            .map(|e| e.bounds())
            .next()
            .unwrap_or_else(|| panic!("no {label}"));
        let (x0, x1) = (f32::from(link.left()), f32::from(link.right()));
        let (y0, y1) = (f32::from(link.top()), f32::from(link.bottom()));
        let frame = painted(cx, a);
        frame.underlines.iter().any(|u| {
            let b = u.bounds;
            b.origin.x < x1
                && b.origin.x + b.size.width > x0
                && b.origin.y >= y0
                && b.origin.y <= y1
        })
    };
    let a = launch(&mut cx, "hc-links", false);
    run(&mut cx, &a, "home.open", json!({}));
    frames(&mut cx, &a, 3);
    assert!(
        !underlined(&mut cx, &a, "Open the Library"),
        "Light underlines links only when hovered"
    );
    for id in ["high_contrast_light", "high_contrast_dark"] {
        run(&mut cx, &a, "view.theme", json!({ "value": id }));
        frames(&mut cx, &a, 2);
        assert!(
            underlined(&mut cx, &a, "Open the Library"),
            "{id}: Open the Library is not underlined"
        );
    }
    run(&mut cx, &a, "view.theme", json!({ "value": "light" }));
    run(&mut cx, &a, "layout.reset", json!({}));
    run(
        &mut cx,
        &a,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16" }),
    );
    frames(&mut cx, &a, 3);
    let target = (elements(&mut cx, &a).into_iter())
        .find(|e| {
            e.visible()
                && e.role() == Some(gpui_kit::Role::Link)
                && format!("{:?}", e.path()).contains("xref-")
        })
        .and_then(|e| e.label().map(str::to_string))
        .expect("a Cross-reference's link");
    let target = target.as_str();
    assert!(!underlined(&mut cx, &a, target), "Light: {target} at rest");
    run(
        &mut cx,
        &a,
        "view.theme",
        json!({ "value": "high_contrast_dark" }),
    );
    frames(&mut cx, &a, 2);
    assert!(underlined(&mut cx, &a, target), "High contrast: {target}");
    close(&mut cx, a);
    // An empty Library's Cross-references: the missing-resource state's Import a file….
    let a = launch(&mut cx, "hc-links-empty", true);
    run(
        &mut cx,
        &a,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16" }),
    );
    frames(&mut cx, &a, 3);
    let import = obs_ui_gpui::missing::IMPORT_FILE;
    assert!(!underlined(&mut cx, &a, import), "Light: {import} at rest");
    run(
        &mut cx,
        &a,
        "view.theme",
        json!({ "value": "high_contrast_light" }),
    );
    frames(&mut cx, &a, 2);
    assert!(underlined(&mut cx, &a, import), "High contrast: {import}");
    close(&mut cx, a);
}

/// A Settings Reset link (`settings::link`, also the Text size popover's and the Theme
/// editor's Reset) is underlined while the pointer is on it, as egui's `Link` is, with nothing
/// filled behind it (the #506 review's P2 6).
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_settings_reset_link_underlines_while_hovered_as_egui_s_link() {
    let mut cx = support::paint::context();
    let a = launch(&mut cx, "reset-link-hover", false);
    run(&mut cx, &a, "view.text_larger", json!({}));
    run(&mut cx, &a, "app.settings", json!({}));
    frames(&mut cx, &a, 3);
    let label = "Reset Text size";
    let link = (elements(&mut cx, &a).into_iter())
        .find(|e| e.visible() && e.label() == Some(label))
        .unwrap_or_else(|| panic!("no {label}: {:?}", labels(&mut cx, &a)))
        .bounds();
    let (x0, x1) = (f32::from(link.left()), f32::from(link.right()));
    let (y0, y1) = (f32::from(link.top()), f32::from(link.bottom()));
    let underlined = |frame: &support::paint::PaintedFrame| {
        frame.underlines.iter().any(|u| {
            let b = u.bounds;
            b.origin.x < x1
                && b.origin.x + b.size.width > x0
                && b.origin.y >= y0
                && b.origin.y <= y1
        })
    };
    let (cx0, cy0) = (f32::from(link.center().x), f32::from(link.center().y));
    let fills = |frame: &support::paint::PaintedFrame| {
        (frame.fills.iter())
            .filter(|f| {
                let b = f.bounds;
                b.origin.x <= cx0
                    && cx0 <= b.origin.x + b.size.width
                    && b.origin.y <= cy0
                    && cy0 <= b.origin.y + b.size.height
            })
            .count()
    };
    let rest = painted(&mut cx, &a);
    assert!(!underlined(&rest), "{label} is underlined at rest in Light");
    cx.win(a.handle, |w, cx| w.pointer_move(link.center(), cx));
    frames(&mut cx, &a, 2);
    let hovered = painted(&mut cx, &a);
    assert!(
        underlined(&hovered),
        "{label} is not underlined while hovered"
    );
    assert_eq!(
        fills(&hovered),
        fills(&rest),
        "{label} fills behind it while hovered"
    );
    close(&mut cx, a);
}

/// Acceptance (#182, #398): no text on any Tab kind, toolbar pane, menu or window is below
/// WCAG AA in Light or Dark with any Page tone; nor below AAA in High contrast light or dark
/// (#224).
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn every_surface_meets_wcag_aa_contrast_in_every_theme_and_page_tone() {
    let mut cx = support::paint::context();
    let a = launch(&mut cx, "a11y-contrast", false);
    let scale = cx.win(a.handle, |w, _| w.scale_factor());
    assert_eq!(
        scale,
        support::paint::SCALE,
        "the recording renderer's scale"
    );
    let mut failures = std::collections::BTreeMap::<String, Vec<String>>::new();
    let mut checked = 0;
    let mut silent = Vec::new();
    let mut record =
        |cx: &mut gpui_kit::HeadlessAppContext, a: &A, surface: &str, theme: &str, tone: &str| {
            let (n, bad) = contrast_failures(cx, a);
            checked += n;
            if n == 0 {
                silent.push(format!("{surface} ({theme}, {tone})"));
            }
            for f in bad {
                failures
                    .entry(f)
                    .or_default()
                    .push(format!("{surface} ({theme}, {tone})"));
            }
        };
    each_tab_state(&mut cx, &a, &every_tab_kind(), |cx, a, what| {
        each_theme_and_tone(cx, a, |cx, theme, tone| record(cx, a, &what, theme, tone));
        run(cx, a, "view.theme", json!({ "value": "light" }));
        run(cx, a, "view.page_tone", json!({ "value": "auto" }));
    });
    for (name, open, is_open) in every_overlay::<gpui_kit::HeadlessAppContext>() {
        run(&mut cx, &a, "layout.reset", json!({}));
        open(&mut cx, &a);
        frames(&mut cx, &a, 3);
        assert!(is_open(&mut cx, &a), "{name} did not open");
        each_theme_and_tone(&mut cx, &a, |cx, theme, tone| {
            record(cx, &a, name, theme, tone);
        });
        press(&mut cx, &a, "escape");
        if is_open(&mut cx, &a) {
            press(&mut cx, &a, "escape");
        }
    }
    close(&mut cx, a);
    // The hint pages of the Guides and Tools opened with no Key, which only an empty Library
    // leaves keyless (a Bible's place gives the Passage Guide its Key); egui's audit opens none.
    let a = launch(&mut cx, "a11y-contrast-unkeyed", true);
    for id in UNKEYED {
        open_unkeyed(&mut cx, &a, id);
        let what = format!("{id} with no Key");
        each_theme_and_tone(&mut cx, &a, |cx, theme, tone| {
            record(cx, &a, &what, theme, tone);
        });
        run(&mut cx, &a, "view.theme", json!({ "value": "light" }));
        run(&mut cx, &a, "view.page_tone", json!({ "value": "auto" }));
    }
    close(&mut cx, a);
    eprintln!("contrast: {checked} text runs checked");
    // Every surface in every Look drew text the recorder read, and the pass read about as much
    // as it does (the egui audit asks only more than 10,000 in all).
    assert!(silent.is_empty(), "no text read in {silent:#?}");
    assert!(checked > 300_000, "only {checked} text runs checked");
    let report: Vec<String> = (failures.iter())
        .map(|(f, at)| format!("{f}\n    in {} (and {} more)", at[0], at.len() - 1))
        .collect();
    assert!(
        report.is_empty(),
        "{} failures:\n{}",
        report.len(),
        report.join("\n")
    );
}

/// The chrome's colours themselves, for states the rendered check does not catch (hover, a
/// selected row): every text colour on every background it can sit on meets AA in Light and
/// Dark and AAA in High contrast (#224), the star and the focus ring 3:1, and in High
/// contrast the borders 3:1: the check the Theme editor warns with
/// (`theme_editor::contrast_shorts`, the egui `theme::contrast_shorts`). And the Grid view's
/// heat cells, at every heat, their text. GPUI's Link set chip is a plain button with the
/// set's colour as a mark, not a filled chip with text, so it has no chip text to check; the
/// rendered check reads its letter. The heat cells are held to AA in every Theme (egui checks
/// Light's): a mid heat between white and black text reaches no more in High contrast either.
#[test]
fn chrome_text_colours_meet_wcag_aa_on_every_chrome_background() {
    use obs_ui_gpui::tokens::{DARK, HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, LIGHT};
    for (name, ch) in [
        ("Light", LIGHT),
        ("Dark", DARK),
        ("High contrast light", HIGH_CONTRAST_LIGHT),
        ("High contrast dark", HIGH_CONTRAST_DARK),
    ] {
        let shorts = obs_ui_gpui::theme_editor::contrast_shorts(&ch);
        assert!(
            shorts.is_empty(),
            "{name} theme:\n{}",
            (shorts.iter().map(ToString::to_string))
                .collect::<Vec<_>>()
                .join("\n")
        );
        let look = obs_ui_gpui::theme::Look {
            chrome: ch,
            ..Default::default()
        };
        let needed = obs_reading::palette::TEXT_CONTRAST;
        for heat in 0..=20 {
            let fill = obs_ui_gpui::search_views::heat_fill(heat as f32 / 20.0, &look);
            let c = obs_reading::contrast(obs_ui_gpui::theme::text_on(fill, &look), fill);
            assert!(c >= needed, "{name}: heat {heat}/20: {c:.2}:1");
        }
    }
}
