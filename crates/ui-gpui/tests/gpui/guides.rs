//! The Passage, Exegetical and Topic Guides (#53, #54, #144, #148, #212, #391) on GPUI's
//! TestPlatform: the egui `guide_tests.rs` tests under the same names (sections fill in as their
//! jobs finish, the Guide arrangement is shared and persisted, empty-state hints, the navigation
//! rules of their links), the Guide ones of `missing_resource_tests.rs`, the Guides'
//! keyboard-only tests of `a11y_audit_tests.rs` (their unnamed-node audit, keyed, unkeyed
//! and in an empty Library, and `keyboard_only_factbook` are in `a11y_audit.rs`), and a Passage
//! Guide floated into a window of its own (#388).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext, point, px, size,
};
use obs_engine::{
    Guide, GuideSection, JobContext, JobMode, Library, LibrarySections, SectionData, SectionSource,
    TabId, TabKind,
};
use obs_model::Key;
use obs_scripture::{Book, Passage, Verse};
use obs_ui_gpui::Shell;
use serde_json::json;
use support::Driver as _;

fn john(c: u16, v: u16) -> Verse {
    Verse::new(Book::John, c, v)
}

struct Open {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
}

/// A window over `session` (whose Library is in `lab`), with an empty Workspace.
fn open_session(
    cx: &mut TestAppContext,
    mut session: obs_engine::Session,
    lab: support::Lab,
) -> Open {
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
    let o = Open { handle, shell, lab };
    frames(cx, &o, 2);
    o
}

/// A window over a Library of only `resources` (jobs as `mode` says).
fn setup_with(
    cx: &mut TestAppContext,
    name: &str,
    resources: &[obs_model::Resource],
    mode: JobMode,
) -> Open {
    let (mut session, lab) = support::session_with(name, mode);
    only(&mut session, &lab, resources);
    open_session(cx, session, lab)
}

/// `session` with only `resources` in its Library, in the order a Library adds them (the egui
/// `add_file`s, which leave the Preferred order as it is).
fn only(session: &mut obs_engine::Session, lab: &support::Lab, resources: &[obs_model::Resource]) {
    let dir = lab.root.join("only");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    session.library = Library::new();
    session.library.set_directory(dir.clone());
    for r in resources {
        let path = dir.join(format!("{}.obr", r.manifest.resource_id));
        obs_store::write_obr(r, &path).unwrap();
        session.library.add_file(&path).unwrap();
    }
}

/// The OpenBible.info excerpt, with low-voted targets inside the sample Bible (John 3:17-20)
/// so clicks land on text it has (the egui `setup`'s).
fn references() -> obs_model::Resource {
    let options = obs_formats::DatasetOptions {
        resource_id: "openbible".into(),
        title: "OpenBible.info".into(),
        ..Default::default()
    };
    let (mut references, _) = obs_formats::import_openbible_cross_references(
        include_str!("../../../formats/tests/assets/openbible/cross-references-excerpt.txt"),
        &options,
    )
    .unwrap();
    for n in 17..21 {
        references.cross_references.push(obs_model::CrossReference {
            from: Passage::verse(john(3, 16)),
            to: Passage::verse(john(3, n)),
            votes: 21 - i32::from(n),
        });
    }
    references.cross_references.sort();
    references.manifest.content_hash = references.content_hash();
    references
}

/// Two synthetic Commentaries on John 3: Alpha on 3:1-21 with a heading, Beta on 3:16.
fn commentaries() -> Vec<obs_model::Resource> {
    let chapter = Passage::new(john(3, 1), john(3, 21)).unwrap();
    vec![
        obs_engine::testing::commentary(
            "alpha",
            "Alpha Commentary",
            "ALPHA",
            &[(
                chapter,
                Some("The Night Visit"),
                "A teacher comes by night with questions about new birth and the kingdom.",
            )],
        ),
        obs_engine::testing::commentary(
            "beta",
            "Beta Notes",
            "BETA",
            &[(
                Passage::verse(john(3, 16)),
                None,
                "16. Love, gift, belief and life together in one verse.",
            )],
        ),
    ]
}

/// The egui `setup`: the KJV sample Bible, the OpenBible.info excerpt and (when
/// `with_commentaries`) two Commentaries on John 3; the default layout, its Bible at Jn 3:16 in
/// Link set A. Returns the Bible.
fn setup(
    cx: &mut TestAppContext,
    name: &str,
    with_commentaries: bool,
    mode: JobMode,
) -> (Open, TabId) {
    let mut set = vec![obs_store::sample_resource(), references()];
    if with_commentaries {
        set.extend(commentaries());
    }
    let o = setup_with(cx, name, &set, mode);
    let bible = bible_in_layout(cx, &o, "kjv-sample", "Jn 3:16");
    (o, bible)
}

/// The default layout (the egui `reset_layout`), and its Tab of Resource `id` at `reference`.
fn bible_in_layout(cx: &mut TestAppContext, o: &Open, id: &str, reference: &str) -> TabId {
    run(cx, o, "layout.reset", json!({}));
    let bible = tab_of(cx, o, &TabKind::Resource(id.into())).expect("the Bible in the layout");
    run(
        cx,
        o,
        "tab.go",
        json!({ "tab": bible.0, "text": reference }),
    );
    bible
}

fn close(cx: &mut TestAppContext, o: Open) {
    let Open { handle, shell, lab } = o;
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

fn frames(cx: &mut TestAppContext, o: &Open, k: usize) {
    for _ in 0..k {
        cx.run_until_parked();
        cx.update_window(o.handle, |_, window, cx| window.frame(cx))
            .unwrap();
    }
}

fn run(
    cx: &mut TestAppContext,
    o: &Open,
    id: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    let out = o.shell.update(cx, |s, cx| {
        let out = s.run(id, &params);
        cx.notify();
        out
    });
    frames(cx, o, 2);
    out.unwrap_or_else(|| panic!("{id} {params}"))
}

/// A Passage Guide opened beside the focused Tab (the egui `open_guide`).
fn open_guide(cx: &mut TestAppContext, o: &Open) -> TabId {
    let out = run(cx, o, "guide.passage_guide", json!({ "split": true }));
    TabId(out["tab"].as_u64().unwrap())
}

/// One step of the jobs (inline unless threaded) and a frame, with time for the workers.
fn step(cx: &mut TestAppContext, o: &Open) {
    o.shell.read_with(cx, |s, _| s.session().jobs().pump(16));
    cx.executor().advance_clock(Duration::from_millis(16));
    frames(cx, o, 1);
    std::thread::sleep(Duration::from_millis(2));
}

/// Steps until `done` (the egui `until`).
fn until(cx: &mut TestAppContext, o: &Open, what: &str, done: impl Fn(&[Shown]) -> bool) {
    for _ in 0..600 {
        if done(&shown(cx, o)) {
            return;
        }
        step(cx, o);
    }
    panic!("never saw {what}: {:?}", texts(&shown(cx, o)));
}

/// Steps until the jobs and the layout workers have nothing left, so nothing moves under a
/// click (the egui `settle`).
fn settle(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..120 {
        step(cx, o);
    }
    still(cx, o);
}

/// Draws the frames the window asks for until it asks for none: the layout workers' snippets
/// and the one-line previews read a frame at a time are in, so nothing moves between where a
/// click is measured and the click. A Guide's rows can fill in under a click otherwise (a
/// Commentaries header measured above Cross-references still unread landed on a row once they
/// were read).
fn still(cx: &mut TestAppContext, o: &Open) {
    assert!(
        scheduled_frames(cx, o).is_some(),
        "the window kept asking for frames: {:?}",
        texts(&shown(cx, o))
    );
}

/// A text the last frame showed in view, and where.
#[derive(Debug, Clone)]
struct Shown {
    text: String,
    bounds: Bounds<Pixels>,
    /// The ids of the elements it is in, as debug text.
    path: String,
}

impl Shown {
    /// Whether it is in Tab `tab`'s view.
    fn in_tab(&self, tab: TabId) -> bool {
        self.path.contains(&format!("\"tab-view\", {})", tab.0))
    }
}

fn shown(cx: &mut TestAppContext, o: &Open) -> Vec<Shown> {
    cx.run_until_parked();
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        gpui_base::test_support::texts(window)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| Shown {
                text: t.text().to_string(),
                bounds: t.bounds(),
                path: format!("{:?}", t.path()),
            })
            .collect()
    })
    .unwrap()
}

fn texts(shown: &[Shown]) -> Vec<&str> {
    shown.iter().map(|s| s.text.as_str()).collect()
}

fn find(shown: &[Shown], text: &str) -> Option<Bounds<Pixels>> {
    shown.iter().find(|s| s.text == text).map(|s| s.bounds)
}

fn has_prefix(shown: &[Shown], prefix: &str) -> bool {
    shown.iter().any(|s| s.text.starts_with(prefix))
}

/// Where `text` shows inside Tab `tab`'s view.
fn find_in(cx: &mut TestAppContext, o: &Open, tab: TabId, text: &str) -> Option<Bounds<Pixels>> {
    shown(cx, o)
        .into_iter()
        .find(|s| s.text == text && s.in_tab(tab))
        .map(|s| s.bounds)
}

fn has_prefix_in(cx: &mut TestAppContext, o: &Open, tab: TabId, prefix: &str) -> bool {
    shown(cx, o)
        .iter()
        .any(|s| s.text.starts_with(prefix) && s.in_tab(tab))
}

fn labels(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .iter()
            .filter_map(|e| e.label().map(str::to_string))
            .collect()
    })
    .unwrap()
}

/// The accessible names of the elements in Tab `tab`'s view.
fn labels_in(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Vec<String> {
    let mine = format!("\"tab-view\", {})", tab.0);
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .iter()
            .filter(|e| format!("{:?}", e.path()).contains(&mine))
            .filter_map(|e| e.label().map(str::to_string))
            .collect()
    })
    .unwrap()
}

fn has_label(cx: &mut TestAppContext, o: &Open, label: &str) -> bool {
    labels(cx, o).iter().any(|l| l == label)
}

fn tab_of(cx: &mut TestAppContext, o: &Open, kind: &TabKind) -> Option<TabId> {
    o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs())
            .filter(|t| &t.kind == kind)
            .map(|t| t.id)
            .max()
    })
}

fn count_of(cx: &mut TestAppContext, o: &Open, kind: &TabKind) -> usize {
    o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs())
            .filter(|t| &t.kind == kind)
            .count()
    })
}

fn tabs(cx: &mut TestAppContext, o: &Open) -> usize {
    o.shell
        .read_with(cx, |s, _| s.session().workspace.tabs().count())
}

fn focused(cx: &mut TestAppContext, o: &Open) -> Option<TabId> {
    o.shell
        .read_with(cx, |s, _| s.session().workspace.focused())
}

fn focus(cx: &mut TestAppContext, o: &Open, tab: TabId) {
    o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.focus(tab);
        cx.notify();
    });
    frames(cx, o, 2);
}

fn kind_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<TabKind> {
    o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(tab).map(|t| t.kind.clone())
    })
}

fn verse_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<Verse> {
    o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .tab(tab)
            .and_then(|t| t.history.current())
    })
}

fn key_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<Key> {
    o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .tab(tab)
            .and_then(|t| t.entry_history.current())
    })
}

fn link_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<char> {
    o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(tab).and_then(|t| t.link)
    })
}

fn click_at(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>, modifiers: Modifiers) {
    cx.update_window(o.handle, |_, window, cx| {
        for e in [
            MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers,
            }
            .to_platform_input(),
            MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
        ] {
            window.dispatch_event(e, cx);
            window.frame(cx);
        }
    })
    .unwrap();
    frames(cx, o, 2);
}

fn click_label(cx: &mut TestAppContext, o: &Open, label: &str) {
    cx.update_window(o.handle, |_, window, cx| window.click_label(label, cx))
        .unwrap();
    frames(cx, o, 2);
}

/// Click the element labelled `label` whose path has `scope` in it (the first, top to bottom),
/// once the window is [`still`].
fn click_in(cx: &mut TestAppContext, o: &Open, scope: &str, label: &str) {
    still(cx, o);
    let at = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .filter(|e| e.label() == Some(label) && format!("{:?}", e.path()).contains(scope))
                .min_by(|a, b| a.bounds().top().partial_cmp(&b.bounds().top()).unwrap())
                .unwrap_or_else(|| panic!("no {label:?} in {scope}"))
                .bounds()
                .center()
        })
        .unwrap();
    click_at(cx, o, at, Modifiers::default());
}

fn press(cx: &mut TestAppContext, o: &Open, key: &str) {
    cx.update_window(o.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    frames(cx, o, 3);
}

/// A wheel step of `dy` points (positive: down the page) at `at`.
fn wheel(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>, dy: f32) {
    cx.update_window(o.handle, |_, window, cx| {
        window.dispatch_event(
            gpui_kit::ScrollEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(-dy))),
                modifiers: Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: Default::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    frames(cx, o, 2);
}

/// Wheel Tab `tab`'s page down from `at` until `text` shows in it.
fn wheel_to(cx: &mut TestAppContext, o: &Open, tab: TabId, at: Point<Pixels>, text: &str) {
    for _ in 0..60 {
        if find_in(cx, o, tab, text).is_some() {
            return;
        }
        wheel(cx, o, at, 60.0);
    }
    panic!("never wheeled to {text}: {:?}", texts(&shown(cx, o)));
}

/// Guide `tab`'s section headers, top to bottom, by title.
fn headers(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Vec<String> {
    let mine = format!("section-{}-", tab.0);
    let mut found = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .filter(|e| format!("{:?}", e.path()).contains(&mine))
                .filter_map(|e| {
                    let l = e.label()?;
                    let title = l
                        .strip_suffix(" section, expanded")
                        .or_else(|| l.strip_suffix(" section, collapsed"))?;
                    Some((e.bounds().top(), title.to_string()))
                })
                .collect::<Vec<_>>()
        })
        .unwrap();
    found.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    found.dedup_by(|a, b| a.1 == b.1);
    found.into_iter().map(|(_, t)| t).collect()
}

/// Drag the element at `from` to `to`, in steps, the button held.
fn drag(cx: &mut TestAppContext, o: &Open, from: Point<Pixels>, to: Point<Pixels>) {
    cx.update_window(o.handle, |_, window, cx| {
        window.pointer_move(from, cx);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: from,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            let p = point(from.x, from.y + (to.y - from.y) * t);
            window.dispatch_event(
                MouseMoveEvent {
                    position: p,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        }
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
    frames(cx, o, 2);
}

/// Holds Commentaries until released; Cross-references come from the library.
#[derive(Debug)]
struct HeldCommentaries {
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
    inner: LibrarySections,
}

impl SectionSource for HeldCommentaries {
    fn compute(
        &self,
        library: &Library,
        key: &Key,
        section: GuideSection,
        ctx: &JobContext,
    ) -> Result<SectionData, String> {
        if section == GuideSection::Commentaries {
            self.entered.lock().unwrap().send(()).unwrap();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(20))
                .unwrap();
        }
        self.inner.compute(library, key, section, ctx)
    }
}

/// A frame drawn now, its jobs' results applied by its one poll, on the executor's clock.
fn paced_frame(cx: &mut TestAppContext, o: &Open) {
    cx.executor().advance_clock(Duration::from_millis(16));
    cx.run_until_parked();
    cx.update_window(o.handle, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(5));
}

/// Ports `guide_tests.rs::sections_appear_as_they_finish_without_blocking_frames`: with the
/// Commentaries job held on a worker thread, frames keep coming at interactive speed, the
/// Cross-references fill in on their own while Commentaries say Loading, and the Commentaries
/// rows come once the job is let go.
#[gpui_kit::test]
fn sections_appear_as_they_finish_without_blocking_frames(cx: &mut TestAppContext) {
    let (o, _bible) = setup(cx, "pg-held", true, JobMode::Threads(2));
    let (entered, held) = mpsc::channel();
    let (release, rx) = mpsc::channel();
    o.shell.update(cx, |s, _| {
        s.session_mut()
            .guides
            .set_source(std::sync::Arc::new(HeldCommentaries {
                entered: Mutex::new(entered),
                release: Mutex::new(rx),
                inner: LibrarySections::default(),
            }));
    });
    let guide = open_guide(cx, &o);
    assert_eq!(link_of(cx, &o, guide), Some('A'));
    assert!(find_in(cx, &o, guide, "John 3:16").is_some());
    held.recv_timeout(Duration::from_secs(20)).unwrap();

    let mut saw_references = false;
    for _ in 0..600 {
        let t = Instant::now();
        paced_frame(cx, &o);
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "a frame blocked on a Guide section"
        );
        if find_in(cx, &o, guide, "John 11:25-26").is_some() {
            saw_references = true;
            break;
        }
    }
    assert!(saw_references, "{:?}", texts(&shown(cx, &o)));
    assert!(find_in(cx, &o, guide, "Loading Commentaries…").is_some());
    assert!(find_in(cx, &o, guide, "Alpha Commentary").is_none());
    assert_eq!(
        headers(cx, &o, guide)[..2],
        ["Commentaries", "Cross-references"]
    );
    // Menus still answer while the section is held (the File menu: a Launcher may be in »
    // beside egui's menu bar at this width, #480).
    click_label(cx, &o, "File");
    assert!(has_label(cx, &o, "Import…"), "{:?}", labels(cx, &o));
    press(cx, &o, "escape");

    release.send(()).unwrap();
    let mut rows = false;
    for _ in 0..600 {
        paced_frame(cx, &o);
        if find_in(cx, &o, guide, "Alpha Commentary").is_some()
            && find_in(cx, &o, guide, "Beta Notes").is_some()
        {
            rows = true;
            break;
        }
    }
    assert!(rows, "{:?}", texts(&shown(cx, &o)));
    assert!(find_in(cx, &o, guide, "Loading Commentaries…").is_none());
    // One row per Commentary, in Preferred order, with its section reference.
    let alpha = find_in(cx, &o, guide, "Alpha Commentary").unwrap();
    let beta = find_in(cx, &o, guide, "Beta Notes").unwrap();
    assert!(alpha.top() < beta.top());
    assert!(find_in(cx, &o, guide, "John 3:1-21").is_some());
    close(cx, o);
}

/// Ports `guide_tests.rs::with_no_commentaries_in_the_library_the_section_shows_its_hint`.
#[gpui_kit::test]
fn with_no_commentaries_in_the_library_the_section_shows_its_hint(cx: &mut TestAppContext) {
    let (o, _bible) = setup(cx, "pg-hint", false, JobMode::Inline);
    let guide = open_guide(cx, &o);
    until(cx, &o, "the Commentaries hint", |s| {
        has_prefix(s, "None in your library. Add a Commentary")
    });
    assert!(has_prefix_in(
        cx,
        &o,
        guide,
        "None in your library. Add a Commentary"
    ));
    // Cross-references, which the library has, still fill in beside it.
    until(cx, &o, "Cross-references", |s| {
        find(s, "John 11:25-26").is_some()
    });
    assert!(find_in(cx, &o, guide, "John 11:25-26").is_some());
    close(cx, o);
}

const PASSAGE_GUIDE: [&str; 5] = [
    "Commentaries",
    "Cross-references",
    "Parallel passages",
    "Key words",
    "People & places",
];

const MOVED: [&str; 5] = [
    "Cross-references",
    "Commentaries",
    "Parallel passages",
    "Key words",
    "People & places",
];

/// Ports `guide_tests.rs::arrangement_changes_apply_to_every_passage_guide_and_persist_across_restarts`
/// (#390's Word Study test on Passage Guides): dragging a header moves its section in both
/// Guides; a click collapses it in both; a relaunch keeps the arrangement; its × hides it,
/// Show brings it back, and the ⋯ menu's Reset arrangement puts the default order back.
#[gpui_kit::test]
fn arrangement_changes_apply_to_every_passage_guide_and_persist_across_restarts(
    cx: &mut TestAppContext,
) {
    // The fixtures' Library without its Commentary, so Commentaries shows its hint.
    let (mut session, lab) = support::session("pg-arrangement");
    std::fs::remove_file(lab.root.join("library").join("mhc.obr")).unwrap();
    session.library = support::reopen(&lab).library;
    let o = open_session(cx, session, lab);
    let first = open_guide(cx, &o);
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": first.0, "text": "Jn 3:16" }),
    );
    let second = open_guide(cx, &o);
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": second.0, "text": "Jn 3:16" }),
    );
    assert_eq!(headers(cx, &o, first), PASSAGE_GUIDE);
    assert_eq!(headers(cx, &o, second), PASSAGE_GUIDE);

    // Drag the Cross-references header above Commentaries in the first Guide.
    let mine = |tab: TabId| format!("section-{}-", tab.0);
    let at = |cx: &mut TestAppContext, tab: TabId, label: &str| {
        let scope = mine(tab);
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some(label) && format!("{:?}", e.path()).contains(&scope))
                .unwrap_or_else(|| panic!("no {label}"))
                .bounds()
                .center()
        })
        .unwrap()
    };
    let from = at(cx, first, "Cross-references section, expanded");
    let to = at(cx, first, "Commentaries section, expanded") - point(px(0.0), px(10.0));
    drag(cx, &o, from, to);
    assert_eq!(headers(cx, &o, first), MOVED);
    assert_eq!(
        headers(cx, &o, second),
        MOVED,
        "the arrangement is per kind of Guide, not per Tab"
    );

    // Collapse Commentaries from the second Guide: its hint goes from both.
    let hint = "None in your library. Add a Commentary";
    let hint_in =
        |s: &[Shown], tab: TabId| s.iter().any(|x| x.text.starts_with(hint) && x.in_tab(tab));
    until(cx, &o, "the hint in both", |s| {
        hint_in(s, first) && hint_in(s, second)
    });
    click_in(cx, &o, &mine(second), "Commentaries section, expanded");
    let s = shown(cx, &o);
    assert!(!hint_in(&s, first), "{:?}", texts(&s));
    assert!(!hint_in(&s, second), "{:?}", texts(&s));
    assert_eq!(headers(cx, &o, first), MOVED);
    let collapsed = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .filter(|e| e.label() == Some("Commentaries section, collapsed"))
                .map(|e| format!("{:?}", e.path()))
                .collect::<Vec<_>>()
        })
        .unwrap();
    for tab in [first, second] {
        assert!(
            collapsed.iter().any(|p| p.contains(&mine(tab))),
            "Commentaries collapsed in Tab {}: {collapsed:?}",
            tab.0
        );
    }

    // Quit and relaunch: the Guides come back with the same arrangement.
    o.shell
        .update(cx, |s, _| s.session_mut().save_last_session().unwrap());
    let Open { handle, shell, lab } = o;
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let session = support::reopen(&lab);
    let o = open_session(cx, session, lab);
    o.shell.update(cx, |s, _| s.restore_at_launch());
    // The relaunch is the fixtures' first: its tour is not this test's.
    run(cx, &o, "tour.skip", json!({}));
    let guides: Vec<TabId> = o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs())
            .filter(|t| t.kind == TabKind::Guide(Guide::PassageGuide))
            .map(|t| t.id)
            .collect()
    });
    assert_eq!(guides.len(), 2);
    for g in &guides {
        assert_eq!(headers(cx, &o, *g), MOVED);
    }
    assert!(!has_prefix(&shown(cx, &o), hint));

    // Hide from a header's ×, show again from the footer, then Reset arrangement from the
    // ⋯ menu.
    click_in(
        cx,
        &o,
        &format!("-{}-", guides[0].0),
        "Hide Cross-references",
    );
    let hidden = [
        "Commentaries",
        "Parallel passages",
        "Key words",
        "People & places",
    ];
    assert_eq!(headers(cx, &o, guides[1]), hidden);
    click_in(
        cx,
        &o,
        &format!("-{}-", guides[1].0),
        "Show Cross-references",
    );
    assert_eq!(headers(cx, &o, guides[1]), MOVED);
    click_in(cx, &o, "", "More for Passage Guide");
    click_label(cx, &o, obs_ui_gpui::guide::RESET_ARRANGEMENT);
    for g in &guides {
        assert_eq!(headers(cx, &o, *g), PASSAGE_GUIDE);
    }
    until(cx, &o, "the hint or Loading again", |s| {
        has_prefix(s, hint) || has_prefix(s, "Loading ")
    });
    close(cx, o);
}

/// The tooltips and popovers shown where the pointer rests at `at`: every text drawn in a
/// Tooltip or a Dialog (a hover popover).
fn hover_texts(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>) -> Vec<String> {
    cx.update_window(o.handle, |_, window, cx| window.pointer_move(at, cx))
        .unwrap();
    cx.executor().advance_clock(Duration::from_secs(2));
    frames(cx, o, 3);
    texts(&shown(cx, o))
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Ports `guide_tests.rs::clicks_follow_the_navigation_rules`: a Cross-reference click moves
/// the Guide's Link set (the Bible follows); hovering a Commentary row shows its popup; a click
/// opens that Commentary at the section in the Guide's Link set without moving the Guide or the
/// Bible; a plain click again reuses that Tab, Ctrl/Cmd-click opens another.
#[gpui_kit::test]
fn clicks_follow_the_navigation_rules(cx: &mut TestAppContext) {
    let (o, bible) = setup(cx, "pg-navigate", true, JobMode::Inline);
    let guide = open_guide(cx, &o);
    // Cross-references first, so the low-voted 3:17 row is on screen.
    run(
        cx,
        &o,
        "guide.move_section",
        json!({ "guide": "passage_guide", "section": "cross_references", "to": 0 }),
    );
    until(cx, &o, "rows", |s| {
        find(s, "Alpha Commentary").is_some() && find(s, "John 3:17").is_some()
    });
    settle(cx, &o);

    // A Cross-reference click navigates the Guide's Link set: the Bible follows.
    let target = find_in(cx, &o, guide, "John 3:17").unwrap().center();
    click_at(cx, &o, target, Modifiers::default());
    frames(cx, &o, 2);
    assert_eq!(verse_of(cx, &o, bible), Some(john(3, 17)));
    assert_eq!(verse_of(cx, &o, guide), Some(john(3, 17)));
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": bible.0, "text": "Jn 3:16" }),
    );
    until(cx, &o, "rows again", |s| {
        find(s, "Alpha Commentary").is_some()
    });
    settle(cx, &o);

    // Hovering a Commentary row shows its popup; clicking opens that Commentary at the
    // section in the Guide's Link set, without moving the Guide or the Bible.
    let row = find_in(cx, &o, guide, "Alpha Commentary").unwrap().center();
    let popup = hover_texts(cx, &o, row);
    assert!(
        popup
            .iter()
            .any(|t| t == obs_ui_gpui::passage_guide::COMMENTARY_HINT),
        "{popup:?}"
    );
    let before = tabs(cx, &o);
    click_at(cx, &o, row, Modifiers::default());
    assert_eq!(tabs(cx, &o), before + 1);
    let alpha = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, alpha),
        Some(TabKind::Resource("alpha".into()))
    );
    assert_eq!(link_of(cx, &o, alpha), Some('A'));
    assert_eq!(verse_of(cx, &o, alpha), Some(john(3, 1)));
    assert_eq!(verse_of(cx, &o, guide), Some(john(3, 16)));
    assert_eq!(verse_of(cx, &o, bible), Some(john(3, 16)));

    // A plain click again reuses that Tab; Ctrl/Cmd-click opens another.
    focus(cx, &o, guide);
    let row = find_in(cx, &o, guide, "Alpha Commentary").unwrap().center();
    click_at(cx, &o, row, Modifiers::default());
    assert_eq!(tabs(cx, &o), before + 1);
    assert_eq!(focused(cx, &o), Some(alpha));
    focus(cx, &o, guide);
    let row = find_in(cx, &o, guide, "Alpha Commentary").unwrap().center();
    click_at(cx, &o, row, cx.update(|cx| Modifiers::secondary_key(cx)));
    assert_eq!(tabs(cx, &o), before + 2);
    assert_ne!(focused(cx, &o), Some(alpha));
    close(cx, o);
}

/// Type into Tab `tab`'s header box and press Enter.
fn type_in_box(cx: &mut TestAppContext, o: &Open, label: &str, text: &str) {
    click_label(cx, o, label);
    cx.update_window(o.handle, |_, window, cx| {
        window.press("secondary-a", cx);
        window.type_text(text, cx);
        window.press("enter", cx);
    })
    .unwrap();
    frames(cx, o, 3);
}

/// Ports `guide_tests.rs::the_guide_box_takes_a_passage_range`: a range typed into the
/// Guide's own box becomes its Passage, and the Commentaries of the range show.
#[gpui_kit::test]
fn the_guide_box_takes_a_passage_range(cx: &mut TestAppContext) {
    let (o, _bible) = setup(cx, "pg-range", true, JobMode::Inline);
    let guide = open_guide(cx, &o);
    type_in_box(cx, &o, "Go to a reference in Passage Guide", "Jn 3:16-17");
    let range = Passage::new(john(3, 16), john(3, 17)).unwrap();
    until(cx, &o, "the range as the Guide's Passage", |s| {
        find(s, "John 3:16-17").is_some()
    });
    let passage = o
        .shell
        .read_with(cx, |s, _| s.session().workspace.tab(guide).unwrap().passage);
    assert_eq!(passage, Some(range));
    // The range's Commentaries: Beta's 3:16 note and Alpha's 3:1-21 section both overlap.
    until(cx, &o, "Commentary rows for the range", |s| {
        find(s, "Alpha Commentary").is_some() && find(s, "Beta Notes").is_some()
    });
    close(cx, o);
}

/// The egui `setup_words`: a Library of `resources`; the first Bible goes to `reference` in
/// Link set A and a Passage Guide opens beside it with `section` moved to the top. Returns the
/// Bible and the Guide.
fn setup_words(
    cx: &mut TestAppContext,
    name: &str,
    resources: &[obs_model::Resource],
    reference: &str,
    section: GuideSection,
) -> (Open, TabId, TabId) {
    let o = setup_with(cx, name, resources, JobMode::Inline);
    let id = resources[0].manifest.resource_id.clone();
    let bible = bible_in_layout(cx, &o, &id, reference);
    run(
        cx,
        &o,
        "guide.move_section",
        json!({ "guide": "passage_guide", "section": section.id(), "to": 0 }),
    );
    let guide = open_guide(cx, &o);
    (o, bible, guide)
}

/// The middle of the Guide's page, where the wheel scrolls it.
fn page_middle(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Point<Pixels> {
    let scope = format!("\"guide-scroll\", {})", tab.0);
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        let _ = &scope;
        window
            .elements()
            .into_iter()
            .find(|e| {
                e.path()
                    .last()
                    .is_some_and(|id| format!("{id:?}").contains(&scope))
            })
            .map(|e| e.bounds().center())
            .unwrap_or_else(|| panic!("no {scope}"))
    })
    .unwrap()
}

/// Ports `guide_tests.rs::key_words_lead_with_rare_words_and_a_click_opens_a_word_study`.
#[gpui_kit::test]
fn key_words_lead_with_rare_words_and_a_click_opens_a_word_study(cx: &mut TestAppContext) {
    use obs_engine::testing::{greek_lexicon, kjv_john, tagnt_john_3_16};
    let (o, _bible, guide) = setup_words(
        cx,
        "pg-key-words",
        &[kjv_john(), tagnt_john_3_16(), greek_lexicon()],
        "Jn 3:16",
        GuideSection::KeyWords,
    );
    // This test checks full gloss text, not narrow-panel elision. Keep the Guide's
    // quarter-width slot wide enough to draw the words without shortening them.
    gpui_kit::VisualTestContext::from_window(o.handle, cx).simulate_resize(gpui_kit::size(
        px(1720.0),
        px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
    ));
    until(cx, &o, "the Key words rows", |s| {
        find(s, "agapao").is_some() && find(s, "kosmos").is_some()
    });
    settle(cx, &o);
    // Rarest first (κόσμος, four times in this Bible, after the words found once); the
    // 13th and most common, θεός, waits behind Show all; function words are left out.
    let love = find_in(cx, &o, guide, "agapao").unwrap();
    let world = find_in(cx, &o, guide, "kosmos").unwrap();
    assert!(love.top() < world.top());
    assert!(find_in(cx, &o, guide, "1× · 4 in KJV").is_some());
    assert!(find_in(cx, &o, guide, "theos").is_none());
    // Scroll the Guide so Show all is in view, show the rest, and scroll back.
    let middle = page_middle(cx, &o, guide);
    wheel_to(cx, &o, guide, middle, "Show all 13");
    still(cx, &o);
    let all = find_in(cx, &o, guide, "Show all 13").unwrap().center();
    click_at(cx, &o, all, Modifiers::default());
    assert!(has_label(cx, &o, "Show fewer"), "{:?}", labels(cx, &o));
    let world = find_in(cx, &o, guide, "kosmos").unwrap();
    let god = find_in(cx, &o, guide, "theos").unwrap();
    assert!(world.top() < god.top());
    assert!(find_in(cx, &o, guide, "1× · 5 in KJV").is_some());
    wheel(cx, &o, middle, -2000.0);
    assert!(find_in(cx, &o, guide, "to love").is_some());
    assert!(
        find_in(cx, &o, guide, "gar").is_none(),
        "γάρ is a conjunction"
    );
    wheel_to(cx, &o, guide, middle, "Show fewer");
    assert!(has_prefix_in(cx, &o, guide, "7 function words left out"));
    wheel(cx, &o, middle, -2000.0);
    assert_eq!(
        headers(cx, &o, guide).first().map(String::as_str),
        Some("Key words")
    );

    // A click opens a Word Study at the word's Strong's number; the Guide stays put.
    let before = tabs(cx, &o);
    still(cx, &o);
    let love = find_in(cx, &o, guide, "agapao").unwrap().center();
    click_at(cx, &o, love, Modifiers::default());
    assert_eq!(tabs(cx, &o), before + 1);
    let study = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, study),
        Some(TabKind::Guide(Guide::WordStudy))
    );
    assert_eq!(
        key_of(cx, &o, study),
        Some(Key::StrongsNumber("G25".parse().unwrap()))
    );
    assert_eq!(verse_of(cx, &o, guide), Some(john(3, 16)));

    // Another word reuses that Word Study; Ctrl/Cmd-click opens a new one.
    focus(cx, &o, guide);
    still(cx, &o);
    let only = find_in(cx, &o, guide, "monogenes").unwrap().center();
    click_at(cx, &o, only, Modifiers::default());
    assert_eq!(tabs(cx, &o), before + 1);
    assert_eq!(
        key_of(cx, &o, study),
        Some(Key::StrongsNumber("G3439".parse().unwrap()))
    );
    focus(cx, &o, guide);
    still(cx, &o);
    let world = find_in(cx, &o, guide, "kosmos").unwrap().center();
    click_at(cx, &o, world, cx.update(|cx| Modifiers::secondary_key(cx)));
    assert_eq!(tabs(cx, &o), before + 2);
    close(cx, o);
}

/// Ports `guide_tests.rs::gen_12_1_lists_abram_and_its_link_opens_eastons_abraham`.
#[gpui_kit::test]
fn gen_12_1_lists_abram_and_its_link_opens_eastons_abraham(cx: &mut TestAppContext) {
    use obs_engine::testing::{dictionary, kjv_genesis_12, tipnr};
    let (o, bible, guide) = setup_words(
        cx,
        "pg-people",
        &[
            kjv_genesis_12(),
            tipnr(),
            dictionary("easton"),
            dictionary("smith"),
        ],
        "Gen 12:1",
        GuideSection::PeopleAndPlaces,
    );
    until(cx, &o, "Abram's row", |s| {
        find(s, "Abram").is_some() && find(s, "Easton: Abraham").is_some()
    });
    settle(cx, &o);
    assert!(find_in(cx, &o, guide, "(Abraham)").is_some());
    assert!(has_prefix_in(cx, &o, guide, "Man · "));
    assert!(find_in(cx, &o, guide, "Father").is_some());
    assert!(find_in(cx, &o, guide, "Smith: Abraham").is_some());
    // A screen reader reads Abram's name as a link to his Factbook.
    assert!(has_label(cx, &o, "Factbook: Abraham"));

    // The link opens Easton at its Abraham article, leaving the Guide and the Bible.
    let before = tabs(cx, &o);
    let link = find_in(cx, &o, guide, "Easton: Abraham").unwrap().center();
    click_at(cx, &o, link, Modifiers::default());
    assert_eq!(tabs(cx, &o), before + 1);
    let easton = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, easton),
        Some(TabKind::Resource("easton".into()))
    );
    assert_eq!(
        key_of(cx, &o, easton),
        Some(Key::Headword("Abraham".into()))
    );
    let gen_12_1 = Verse::new(Book::Genesis, 12, 1);
    assert_eq!(verse_of(cx, &o, guide), Some(gen_12_1));
    assert_eq!(verse_of(cx, &o, bible), Some(gen_12_1));
    close(cx, o);
}

/// Ports `guide_tests.rs::abram_opens_his_factbook_and_the_john_chooser_lists_the_johns` (#149):
/// clicking Abram in People & places opens Abraham's Factbook (family, name meaning, the Map
/// under the Summary, Key Passages, Easton's article further down); a name typed into its box
/// lists the distinct Johns, each told apart by his facts, and choosing one shows it.
#[gpui_kit::test]
fn abram_opens_his_factbook_and_the_john_chooser_lists_the_johns(cx: &mut TestAppContext) {
    use obs_engine::testing::{APOSTLE, dictionary, hitchcock, johns, kjv_genesis_12, tipnr};
    let (o, _bible, guide) = setup_words(
        cx,
        "pg-factbook",
        &[
            kjv_genesis_12(),
            tipnr(),
            dictionary("easton"),
            dictionary("smith"),
            hitchcock(),
            johns(),
        ],
        "Gen 12:1",
        GuideSection::PeopleAndPlaces,
    );
    until(cx, &o, "Abram's row", |s| {
        find(s, "Abram").is_some() && find(s, "Easton: Abraham").is_some()
    });
    settle(cx, &o);
    let abram = find_in(cx, &o, guide, "Abram").unwrap().center();
    click_at(cx, &o, abram, Modifiers::default());
    let factbook = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, factbook),
        Some(TabKind::Guide(Guide::Factbook))
    );
    assert_eq!(
        key_of(cx, &o, factbook),
        Some(Key::Headword("Abraham@Gen.11.26-1Pe".into()))
    );
    let mine = |s: &[Shown], t: &str| s.iter().any(|x| x.text == t && x.in_tab(factbook));
    until(cx, &o, "Abraham's Factbook", |s| {
        mine(s, "son of Terah")
            && mine(s, "Terah")
            && mine(s, "“father of a great multitude”")
            && s.iter()
                .any(|x| x.text.starts_with("Genesis · ") && x.in_tab(factbook))
    });
    for text in ["Abraham", "Father", "Partners", "Abram"] {
        assert!(
            find_in(cx, &o, factbook, text).is_some(),
            "{text}: {:?}",
            texts(&shown(cx, &o))
        );
    }
    // The header box shows the name, not the entity's id.
    let shown_in_box = o.shell.read_with(cx, |s, _| {
        obs_ui_gpui::workspace::location_text(s, factbook)
    });
    assert_eq!(shown_in_box, "Abraham");
    let titles = headers(cx, &o, factbook);
    // Map (#150) sits under the Summary.
    assert_eq!(
        titles[..3],
        ["Summary", "Map", "Key Passages"],
        "{titles:?}"
    );
    // The Dictionary articles are further down (the Map sits above them): wheel down to them.
    let middle = page_middle(cx, &o, factbook);
    wheel_to(cx, &o, factbook, middle, "Easton: Abraham");
    // A name several people share: the chooser lists each John, told apart by his facts.
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": factbook.0, "text": "John" }),
    );
    until(cx, &o, "the John chooser", |s| {
        mine(s, "John (son of Zebedee)")
    });
    for title in [
        "John (son of Zechariah)",
        "John (son of Zebedee)",
        "John (father of Peter)",
        "John (Tribe of Levi)",
        "Mark (son of Mary)",
    ] {
        assert!(
            find_in(cx, &o, factbook, title).is_some(),
            "{title}: {:?}",
            texts(&shown(cx, &o))
        );
    }
    assert!(find_in(cx, &o, factbook, "also called John").is_some());
    let in_box = o.shell.read_with(cx, |s, _| {
        obs_ui_gpui::workspace::location_text(s, factbook)
    });
    assert_eq!(in_box, "John", "the box shows the name typed");
    let apostle = find_in(cx, &o, factbook, "John (son of Zebedee)")
        .unwrap()
        .center();
    click_at(cx, &o, apostle, Modifiers::default());
    assert_eq!(
        key_of(cx, &o, factbook),
        Some(Key::Headword(APOSTLE.into()))
    );
    until(cx, &o, "the apostle's Factbook", |s| {
        mine(s, "son of Zebedee")
    });
    close(cx, o);
}

/// egui's Factbook keeps "Show all" (its `guide_expanded`) from one person or place to the
/// next; only the Passage-keyed Guides and the Topic Guide clear it. Show all on Abraham's Key
/// Passages, go to Terah and back: Abraham's Key Passages are all still shown.
#[gpui_kit::test]
fn the_factbook_keeps_show_all_from_one_person_to_the_next(cx: &mut TestAppContext) {
    use obs_engine::testing::{kjv_genesis_12, tipnr};
    let (o, _bible, guide) = setup_words(
        cx,
        "pg-factbook-show-all",
        &[kjv_genesis_12(), tipnr()],
        "Gen 12:1",
        GuideSection::PeopleAndPlaces,
    );
    until(cx, &o, "Abram's row", |s| find(s, "Abram").is_some());
    settle(cx, &o);
    let abram = find_in(cx, &o, guide, "Abram").unwrap().center();
    click_at(cx, &o, abram, Modifiers::default());
    let factbook = focused(cx, &o).unwrap();
    let abraham = Some(Key::Headword("Abraham@Gen.11.26-1Pe".into()));
    assert_eq!(key_of(cx, &o, factbook), abraham);
    until(cx, &o, "Abraham's Key Passages", |s| {
        s.iter()
            .any(|x| x.text.starts_with("Genesis · ") && x.in_tab(factbook))
    });
    // Down to the Key Passages' Show all, and show them all (the pointer first rests on it,
    // so no Passage preview from a link it passed is over it).
    let middle = page_middle(cx, &o, factbook);
    wheel_to(cx, &o, factbook, middle, "Show all 183");
    let all = find_in(cx, &o, factbook, "Show all 183").unwrap().center();
    cx.update_window(o.handle, |_, window, cx| window.pointer_move(all, cx))
        .unwrap();
    settle(cx, &o);
    click_at(cx, &o, all, Modifiers::default());
    assert!(
        labels_in(cx, &o, factbook)
            .iter()
            .any(|l| l == "Show fewer"),
        "Show all did not show them all"
    );
    // To his father, and back.
    for (text, key) in [
        ("Terah", Key::Headword("Terah@Gen.11.24-Luk".into())),
        ("Abraham", Key::Headword("Abraham@Gen.11.26-1Pe".into())),
    ] {
        run(cx, &o, "tab.go", json!({ "tab": factbook.0, "text": text }));
        until(cx, &o, text, |_| true);
        assert_eq!(key_of(cx, &o, factbook), Some(key));
    }
    until(cx, &o, "Abraham's Key Passages again", |s| {
        s.iter()
            .any(|x| x.text.starts_with("Genesis · ") && x.in_tab(factbook))
    });
    let labels = labels_in(cx, &o, factbook);
    assert!(
        labels.iter().any(|l| l == "Show fewer") && !labels.iter().any(|l| l == "Show all 183"),
        "the Factbook forgot Show all on the way: {labels:?}"
    );
    close(cx, o);
}

/// Ports `guide_tests.rs::a_cold_factbook_chooser_loads_the_directory_by_itself` (#149): a
/// Factbook chooser opened first thing (no Guide open, so no Guide job to step) loads the
/// People & places directory by itself: the tick's one poll applies its job, and frames keep
/// coming while it loads, and stop once it has. The one worker is held until the test has seen
/// the loading frames: a tiny directory loads within a frame, and GPUI's test flush draws a
/// dirtied window again, so the poll of the next draw could otherwise apply it first.
#[gpui_kit::test]
fn a_cold_factbook_chooser_loads_the_directory_by_itself(cx: &mut TestAppContext) {
    use obs_engine::testing::johns;
    let o = setup_with(cx, "cold-chooser", &[johns()], JobMode::Threads(1));
    run(cx, &o, "layout.reset", json!({}));
    let (release, held) = mpsc::channel::<()>();
    o.shell.read_with(cx, |s, _| {
        s.session().jobs().submit_fn("held worker", move |_| {
            let _ = held.recv_timeout(Duration::from_secs(20));
            Ok(())
        })
    });
    // Not notified: no frame draws the chooser yet.
    let tab = o.shell.update(cx, |s, _| {
        TabId(
            s.run("guide.factbook", &json!({ "name": "John" })).unwrap()["tab"]
                .as_u64()
                .unwrap(),
        )
    });
    let busy = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            let s = s.session();
            (
                s.guides.is_busy(),
                s.word_study.is_busy(),
                s.factbooks.is_busy(),
            )
        })
    };
    let (guides, words, factbooks) = busy(cx);
    assert!(!guides, "no Guide job to piggyback on");
    assert!(!words);
    assert!(
        !factbooks,
        "the directory was asked for before the chooser drew"
    );
    // The chooser's first frame asks for the directory (after its one poll, so that poll cannot
    // apply it); while it loads, frames keep coming. The frame is read before the update ends,
    // where GPUI's test flush draws the window again if the frame dirtied it (the Tab's first
    // does).
    let (polls, asked, next) = cx
        .update_window(o.handle, |_, window, cx| {
            let before = obs_ui_gpui::job_polls();
            window.frame(cx);
            let polls = obs_ui_gpui::job_polls() - before;
            let asked = o.shell.read(cx).session().factbooks.is_busy();
            (polls, asked, window.simulate_next_frame(cx))
        })
        .unwrap();
    assert_eq!(polls, 1, "one poll a frame");
    assert!(asked, "the chooser's frame did not ask for the directory");
    assert!(next > 0, "a loading directory asks for no frame");
    for _ in 0..3 {
        cx.run_until_parked();
        let next = cx
            .update_window(o.handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        assert!(next > 0, "a loading directory stopped asking for frames");
        assert!(busy(cx).2);
    }
    drop(release);
    until(cx, &o, "the cold John chooser", |s| {
        find(s, "John (son of Zebedee)").is_some()
    });
    assert!(find_in(cx, &o, tab, "John (son of Zechariah)").is_some());
    assert!(!busy(cx).2);
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the loaded chooser kept asking for frames"
    );
    close(cx, o);
}

/// The Factbook's chooser goes back to the person or place shown before with Cancel, and with
/// Esc (the egui `factbook_chooser_page`'s), the box showing the name typed meanwhile.
#[gpui_kit::test]
fn the_factbook_chooser_goes_back_with_cancel_or_esc(cx: &mut TestAppContext) {
    use obs_engine::testing::{johns, tipnr};
    let o = setup_with(cx, "factbook-cancel", &[tipnr(), johns()], JobMode::Inline);
    run(cx, &o, "layout.reset", json!({}));
    let out = run(
        cx,
        &o,
        "guide.factbook",
        json!({ "entity": "Abraham@Gen.11.26-1Pe", "split": true }),
    );
    let factbook = TabId(out["tab"].as_u64().unwrap());
    let choosing = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.session().factbooks.choosing(factbook).is_some()
        })
    };
    let abraham = Some(Key::Headword("Abraham@Gen.11.26-1Pe".into()));
    for leave in ["Cancel", "escape"] {
        type_in_box(cx, &o, "Look up a name in Factbook", "John");
        until(cx, &o, "the chooser", |s| {
            find(s, "John (son of Zebedee)").is_some()
        });
        assert!(choosing(cx));
        if leave == "Cancel" {
            click_label(cx, &o, "Cancel");
        } else {
            press(cx, &o, "escape");
        }
        assert!(!choosing(cx), "{leave} goes back");
        assert_eq!(key_of(cx, &o, factbook), abraham);
    }
    close(cx, o);
}

/// The egui `setup_exegetical`: an Exegetical Guide beside the first of `resources` (a Bible at
/// `reference`, in Link set A). Returns the Bible and the Guide.
fn setup_exegetical(
    cx: &mut TestAppContext,
    name: &str,
    resources: &[obs_model::Resource],
    reference: &str,
) -> (Open, TabId, TabId) {
    let o = setup_with(cx, name, resources, JobMode::Inline);
    let id = resources[0].manifest.resource_id.clone();
    let bible = bible_in_layout(cx, &o, &id, reference);
    let out = run(cx, &o, "guide.exegetical_guide", json!({ "split": true }));
    let guide = TabId(out["tab"].as_u64().unwrap());
    (o, bible, guide)
}

/// Ports `guide_tests.rs::the_exegetical_guide_lists_john_3_16_word_by_word_and_a_word_opens_its_word_study`.
#[gpui_kit::test]
fn the_exegetical_guide_lists_john_3_16_word_by_word_and_a_word_opens_its_word_study(
    cx: &mut TestAppContext,
) {
    use obs_engine::testing::{greek_lexicon, kjv_john, tagnt_john_3_16};
    let (o, bible, guide) = setup_exegetical(
        cx,
        "eg-john",
        &[kjv_john(), tagnt_john_3_16(), greek_lexicon()],
        "Jn 3:16",
    );
    // It opened at the Bible's Passage and follows the Bible's Link set.
    assert_eq!(verse_of(cx, &o, guide), Some(john(3, 16)));
    assert_eq!(link_of(cx, &o, guide), link_of(cx, &o, bible));
    until(cx, &o, "the Word by word rows", |s| {
        find(s, "egapesen").is_some() && find(s, "John 3:16 (TAGNT)").is_some()
    });
    settle(cx, &o);
    // Word by word comes first; the other sections are below the 25 words.
    assert_eq!(
        headers(cx, &o, guide).first().map(String::as_str),
        Some("Word by word")
    );
    // Each word in order: transliteration and Gloss, then Strong's number and Morphology.
    let thus = find_in(cx, &o, guide, "Thus").unwrap();
    let loved = find_in(cx, &o, guide, "loved").unwrap();
    let god = find_in(cx, &o, guide, "God").unwrap();
    assert!(thus.top() < loved.top() && loved.top() < god.top());
    assert!(has_prefix_in(
        cx,
        &o,
        guide,
        "G25 · Verb, aorist active indicative"
    ));

    // A word opens a Word Study at its Strong's number; the Guide stays put.
    let before = tabs(cx, &o);
    let word = find_in(cx, &o, guide, "egapesen").unwrap().center();
    click_at(cx, &o, word, Modifiers::default());
    assert_eq!(tabs(cx, &o), before + 1);
    let study = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, study),
        Some(TabKind::Guide(Guide::WordStudy))
    );
    assert_eq!(
        key_of(cx, &o, study),
        Some(Key::StrongsNumber("G25".parse().unwrap()))
    );
    assert_eq!(verse_of(cx, &o, guide), Some(john(3, 16)));

    // The Bible moves: the Guide follows its Link set.
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": bible.0, "text": "Jn 3:17" }),
    );
    assert_eq!(verse_of(cx, &o, guide), Some(john(3, 17)));
    close(cx, o);
}

/// Ports `guide_tests.rs::the_exegetical_guide_at_english_ps_3_1_shows_tahots_ps_3_2`.
#[gpui_kit::test]
fn the_exegetical_guide_at_english_ps_3_1_shows_tahots_ps_3_2(cx: &mut TestAppContext) {
    use obs_engine::testing::bibles::{bsb_psalm_3, tahot_psalms};
    let (o, _bible, guide) =
        setup_exegetical(cx, "eg-psalm", &[bsb_psalm_3(), tahot_psalms()], "Ps 3:1");
    until(cx, &o, "the Hebrew verse", |s| {
        find(s, "Psalms 3:2 (TAHOT)").is_some() && find(s, "O Yahweh").is_some()
    });
    assert!(find_in(cx, &o, guide, "Ps 3:1 in English Bibles").is_some());
    // The Grammatical notes explain the Qal.
    let middle = page_middle(cx, &o, guide);
    for _ in 0..60 {
        if find_in(cx, &o, guide, "Qal").is_some() {
            break;
        }
        wheel(cx, &o, middle, 80.0);
        step(cx, &o);
    }
    assert!(
        find_in(cx, &o, guide, "Qal").is_some(),
        "{:?}",
        texts(&shown(cx, &o))
    );
    close(cx, o);
}

/// Ports `guide_tests.rs::a_chapter_or_range_command_shows_its_later_verses` (`eg Ps 3:1-2`
/// and `eg Ps 3`): the Guide shows the whole range or chapter, not only its first Verse.
#[gpui_kit::test]
fn a_chapter_or_range_command_shows_its_later_verses(cx: &mut TestAppContext) {
    use obs_engine::testing::bibles::{bsb_psalm_3, tahot_psalms};
    let (o, _bible, guide) = setup_exegetical(
        cx,
        "eg-psalm-range",
        &[bsb_psalm_3(), tahot_psalms()],
        "Ps 3:1",
    );
    until(cx, &o, "the first verse", |s| {
        find(s, "Psalms 3:2 (TAHOT)").is_some()
    });
    assert!(find_in(cx, &o, guide, "Psalms 3:3 (TAHOT)").is_none());
    let out = o.shell.update(cx, |s, cx| {
        let session = s.session_mut();
        let top = session
            .command_box_suggestions("eg Ps 3:1-2")
            .into_iter()
            .next()
            .unwrap();
        let out = session.run_command_box_action(&top.action, false).unwrap();
        cx.notify();
        out
    });
    assert_eq!(TabId(out["tab"].as_u64().unwrap()), guide);
    let middle = page_middle(cx, &o, guide);
    for _ in 0..200 {
        let s = shown(cx, &o);
        if find(&s, "Psalms 3:1-2").is_some() && find(&s, "Psalms 3:3 (TAHOT)").is_some() {
            break;
        }
        if find(&s, "Psalms 3:1-2").is_some() {
            wheel(cx, &o, middle, 80.0);
        }
        step(cx, &o);
    }
    assert!(find_in(cx, &o, guide, "Psalms 3:3 (TAHOT)").is_some());
    run(
        cx,
        &o,
        "guide.exegetical_guide",
        json!({ "passage": "Ps 3" }),
    );
    wheel(cx, &o, middle, -4000.0);
    until(cx, &o, "the chapter", |s| find(s, "Psalms 3").is_some());
    // All four of the excerpt's verses (6 + 7 + 8 + 6 words, to TAHOT's Ps 3:9) are counted;
    // the first ones fill the page.
    until(cx, &o, "the chapter's words", |s| {
        find(s, "Psalms 3:1 (TAHOT)").is_some() && find(s, "27").is_some()
    });
    close(cx, o);
}

/// Ports `guide_tests.rs::topic_guide_on_forgiveness_shows_naves_subtopics_and_a_passage_moves_the_link_set`
/// (#148): Nave's subtopics, Easton's article and the Key Passages; clicking a Passage moves
/// the Link set; ▸ shows a subtopic's Passages inline; typed text shows the chooser.
#[gpui_kit::test]
fn topic_guide_on_forgiveness_shows_naves_subtopics_and_a_passage_moves_the_link_set(
    cx: &mut TestAppContext,
) {
    use obs_engine::testing::bibles::{bible, v};
    use obs_engine::testing::{easton_topics, topical_index};
    let kjv = bible(
        "kjv",
        "KJV",
        &[
            (
                v(Book::Genesis, 33, 4),
                "And Esau ran to meet him, and embraced him, and fell on his neck, and kissed \
                 him: and they wept.",
            ),
            (
                v(Book::Luke, 23, 34),
                "Then said Jesus, Father, forgive them; for they know not what they do.",
            ),
            (
                v(Book::Ephesians, 4, 32),
                "And be ye kind one to another, tenderhearted, forgiving one another, even as \
                 God for Christ's sake hath forgiven you.",
            ),
        ],
        None,
        &[],
    );
    let set = [
        kjv,
        topical_index("nave"),
        topical_index("torrey"),
        easton_topics(),
    ];
    let o = setup_with(cx, "topic-forgiveness", &set, JobMode::Inline);
    let bible_tab = bible_in_layout(cx, &o, "kjv", "Gen 33:4");
    let out = run(
        cx,
        &o,
        "guide.topic_guide",
        json!({ "topic": "Forgiveness", "split": true }),
    );
    let topic = TabId(out["tab"].as_u64().unwrap());
    let link = link_of(cx, &o, bible_tab);
    assert!(link.is_some());
    assert_eq!(link_of(cx, &o, topic), link, "joins the Bible's Link set");
    until(cx, &o, "Nave's subtopics", |s| {
        let shows = |text: &str| s.iter().any(|x| x.text == text && x.in_tab(topic));
        shows("OF ENEMIES")
            && shows("INSTANCES OF")
            && shows("Esau forgives Jacob")
            && shows("Nave: FORGIVENESS")
    });
    assert!(find_in(cx, &o, topic, "Torrey: FORGIVENESS OF INJURIES").is_some());
    assert!(find_in(cx, &o, topic, "(from Sin, Forgiveness of)").is_some());
    // The other sections, below: collapse the entries to bring them into view.
    run(
        cx,
        &o,
        "guide.collapse_section",
        json!({ "guide": "topic_guide", "section": "topical_entries", "collapsed": true }),
    );
    until(cx, &o, "the article and Key Passages", |s| {
        find(s, "Easton: Forgiveness of sin").is_some() && find(s, "cited 3×").is_some()
    });
    run(
        cx,
        &o,
        "guide.collapse_section",
        json!({ "guide": "topic_guide", "section": "topic_passages", "collapsed": true }),
    );
    until(cx, &o, "the Search button", |s| {
        find(s, "Search your library for “Forgiveness”").is_some()
    });
    assert_eq!(
        headers(cx, &o, topic),
        [
            "Topical Bible entries",
            "Dictionary articles",
            "Key Passages",
            "Search"
        ]
    );
    run(
        cx,
        &o,
        "guide.collapse_section",
        json!({ "guide": "topic_guide", "section": "topic_passages", "collapsed": false }),
    );
    until(cx, &o, "Key Passages again", |s| {
        find(s, "cited 3×").is_some()
    });
    settle(cx, &o);

    // The first Key Passage (most cited): Eph 4:32. Clicking it moves the Link set.
    let key_row = find_in(cx, &o, topic, "cited 3×").unwrap();
    let eph = shown(cx, &o)
        .into_iter()
        .find(|s| {
            s.text == "Eph 4:32" && (s.bounds.center().y - key_row.center().y).abs() < px(6.0)
        })
        .map(|s| s.bounds)
        .unwrap_or_else(|| panic!("Eph 4:32 beside “cited 3×”: {:?}", texts(&shown(cx, &o))));
    click_at(cx, &o, eph.center(), Modifiers::default());
    assert_eq!(
        verse_of(cx, &o, bible_tab),
        Some(v(Book::Ephesians, 4, 32)),
        "the Bible in the Topic Guide's Link set went to Eph 4:32"
    );

    // ▸ shows a subtopic's Passages inline: Esau's row reads Gen 33:4 from the Bible.
    run(
        cx,
        &o,
        "guide.collapse_section",
        json!({ "guide": "topic_guide", "section": "topical_entries", "collapsed": false }),
    );
    until(cx, &o, "the entries again", |s| {
        find(s, "Esau forgives Jacob").is_some()
    });
    let toggle_beside = |cx: &mut TestAppContext, row: &str| -> Option<(Point<Pixels>, String)> {
        let at = find_in(cx, &o, topic, row)?;
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .find(|e| {
                    e.label().is_some_and(|l| {
                        l == obs_ui_gpui::topic_guide::SHOW_PASSAGES
                            || l == obs_ui_gpui::topic_guide::HIDE_PASSAGES
                    }) && (e.bounds().center().y - at.center().y).abs() < px(6.0)
                })
                .map(|e| (e.bounds().center(), e.label().unwrap().to_string()))
        })
        .unwrap()
    };
    still(cx, &o);
    let (toggle, _) = toggle_beside(cx, "Esau forgives Jacob").unwrap();
    click_at(cx, &o, toggle, Modifiers::default());
    until(cx, &o, "Esau's Passage inline", |_| true);
    for _ in 0..200 {
        if labels(cx, &o)
            .iter()
            .any(|l| l.starts_with("And Esau ran to meet him"))
        {
            break;
        }
        step(cx, &o);
    }
    assert!(
        labels(cx, &o)
            .iter()
            .any(|l| l.starts_with("And Esau ran to meet him")),
        "{:?}",
        labels(cx, &o)
    );

    // Torrey has two entries on Forgiveness; showing the first subtopic of one leaves the
    // other's first subtopic closed.
    let middle = page_middle(cx, &o, topic);
    for _ in 0..60 {
        if toggle_beside(cx, "Christ set an example of").is_some()
            && toggle_beside(cx, "Promised through Christ").is_some()
        {
            break;
        }
        wheel(cx, &o, middle, 60.0);
    }
    still(cx, &o);
    let (injuries, _) = toggle_beside(cx, "Christ set an example of").unwrap();
    click_at(cx, &o, injuries, Modifiers::default());
    assert_eq!(
        toggle_beside(cx, "Christ set an example of").map(|(_, l)| l),
        Some(obs_ui_gpui::topic_guide::HIDE_PASSAGES.to_string())
    );
    for _ in 0..20 {
        if toggle_beside(cx, "Promised through Christ").is_some() {
            break;
        }
        wheel(cx, &o, middle, 60.0);
    }
    assert_eq!(
        toggle_beside(cx, "Promised through Christ").map(|(_, l)| l),
        Some(obs_ui_gpui::topic_guide::SHOW_PASSAGES.to_string()),
        "the other Torrey entry's first subtopic stays closed"
    );

    // The chooser: the topic, longer headwords and the topical index's synonyms.
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": topic.0, "text": "forgiveness" }),
    );
    until(cx, &o, "the topic chooser", |s| {
        find(s, "Pardon").is_some() && find(s, "see Sin, Forgiveness of").is_some()
    });
    assert!(find_in(cx, &o, topic, "Forgiveness of Injuries").is_some());
    // The box shows what is being chosen from.
    assert_eq!(
        o.shell
            .read_with(cx, |s, _| obs_ui_gpui::workspace::location_text(s, topic)),
        "forgiveness"
    );
    still(cx, &o);
    let injuries = find_in(cx, &o, topic, "Forgiveness of Injuries").unwrap();
    click_at(cx, &o, injuries.center(), Modifiers::default());
    assert_eq!(
        key_of(cx, &o, topic),
        Some(Key::Headword("Forgiveness of Injuries".into()))
    );
    until(cx, &o, "Torrey's entry", |s| {
        find(s, "Christ set an example of").is_some()
    });
    close(cx, o);
}

/// Ports `guide_tests.rs::parallel_passages_list_the_baptism_and_a_click_compares_it` (#212):
/// a Passage Guide at Mark 1:9-11 lists Matthew 3:13-17 and Luke 3:21-22 (with John 1:29-34),
/// each with its heading; clicking Matthew opens Text Comparison on Matthew 3:13-17, and the
/// Guide and the Bible it follows stay at Mark, and the Text Comparison's page shows Matthew
/// 3:13 under its range chip.
#[gpui_kit::test]
fn parallel_passages_list_the_baptism_and_a_click_compares_it(cx: &mut TestAppContext) {
    use obs_engine::testing::{bsb_parallels, bsb_parallels_bible};
    let o = setup_with(
        cx,
        "pg-parallels",
        &[bsb_parallels_bible(), bsb_parallels()],
        JobMode::Inline,
    );
    let bible = bible_in_layout(cx, &o, "bsb", "Mk 1:9");
    let guide = open_guide(cx, &o);
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": guide.0, "text": "Mk 1:9-11" }),
    );
    // Cross-references and Commentaries are empty here; collapse them out of the way.
    for section in ["commentaries", "cross_references"] {
        run(
            cx,
            &o,
            "guide.collapse_section",
            json!({ "guide": "passage_guide", "section": section, "collapsed": true }),
        );
    }
    until(cx, &o, "the parallel passages", |s| {
        find(s, "Matt 3:13-17").is_some() && find(s, "Luke 3:21-22").is_some()
    });
    assert!(headers(cx, &o, guide).contains(&"Parallel passages".to_string()));
    assert!(find_in(cx, &o, guide, "John 1:29-34").is_some());
    assert!(find_in(cx, &o, guide, "The Baptism of Jesus").is_some());
    settle(cx, &o);

    let before = tabs(cx, &o);
    let link = find_in(cx, &o, guide, "Matt 3:13-17").unwrap().center();
    click_at(cx, &o, link, Modifiers::default());
    assert_eq!(tabs(cx, &o), before + 1);
    let compare = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, compare),
        Some(TabKind::Tool(obs_engine::Tool::TextComparison))
    );
    let matthew = Passage::new(
        Verse::new(Book::Matthew, 3, 13),
        Verse::new(Book::Matthew, 3, 17),
    )
    .unwrap();
    let (link, range) = o.shell.read_with(cx, |s, _| {
        let t = s.session().workspace.tab(compare).unwrap();
        (t.link, t.comparison.range)
    });
    assert_eq!(link, None);
    assert_eq!(range, Some(matthew));
    assert_eq!(
        verse_of(cx, &o, compare),
        Some(Verse::new(Book::Matthew, 3, 13))
    );
    let mark = Passage::new(Verse::new(Book::Mark, 1, 9), Verse::new(Book::Mark, 1, 11)).unwrap();
    let shown_passage = o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(guide).unwrap().shown_passage()
    });
    assert_eq!(shown_passage, Some(mark));
    assert_eq!(verse_of(cx, &o, bible), Some(Verse::new(Book::Mark, 1, 9)));
    // The Text Comparison shows Matthew's Verses, its range chip naming the parallel.
    until(cx, &o, "Matthew 3:13 compared", |s| {
        let shows = |text: &str| s.iter().any(|s| s.text == text && s.in_tab(compare));
        shows("Matt 3:13-17") && shows("Matthew 3:13")
    });
    close(cx, o);
}

/// A Parallel passage pressed from the keyboard takes the keyboard to the Text Comparison it
/// opens (the keyboard-follow difference), whose page shows the parallel (#393).
#[gpui_kit::test]
fn a_parallel_passage_pressed_from_the_keyboard_takes_it_to_its_text_comparison(
    cx: &mut TestAppContext,
) {
    use obs_engine::testing::{bsb_parallels, bsb_parallels_bible};
    let o = setup_with(
        cx,
        "pg-parallels-keyboard",
        &[bsb_parallels_bible(), bsb_parallels()],
        JobMode::Inline,
    );
    bible_in_layout(cx, &o, "bsb", "Mk 1:9");
    let guide = open_guide(cx, &o);
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": guide.0, "text": "Mk 1:9-11" }),
    );
    until(cx, &o, "the parallel passages", |s| {
        find(s, "Matt 3:13-17").is_some()
    });
    settle(cx, &o);
    tab_to(cx, &o, "Matt 3:13-17");
    press(cx, &o, "enter");
    settle(cx, &o);
    let compare = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, compare),
        Some(TabKind::Tool(obs_engine::Tool::TextComparison))
    );
    let keyboard = cx
        .update_window(o.handle, |_, window, cx| {
            o.shell.read(cx).keyboard_tab(window, cx)
        })
        .unwrap();
    assert_eq!(keyboard, Some(compare), "the keyboard stayed in the Guide");
    until(cx, &o, "Matthew 3:13 compared", |s| {
        s.iter()
            .any(|s| s.text == "Matthew 3:13" && s.in_tab(compare))
    });
    close(cx, o);
}

/// Ports `guide_tests.rs::the_reference_box_shows_a_guides_whole_range_and_enter_keeps_it`
/// (#261 GUIDES-3).
#[gpui_kit::test]
fn the_reference_box_shows_a_guides_whole_range_and_enter_keeps_it(cx: &mut TestAppContext) {
    let (o, _bible) = setup(cx, "pg-range-box", false, JobMode::Inline);
    let out = run(
        cx,
        &o,
        "guide.passage_guide",
        json!({ "passage": "Mark 1:9-11", "split": true }),
    );
    let tab = TabId(out["tab"].as_u64().unwrap());
    let location = |cx: &mut TestAppContext| {
        o.shell
            .read_with(cx, |s, _| obs_ui_gpui::workspace::location_text(s, tab))
    };
    let text = location(cx);
    assert_eq!(text, "Mark 1:9-11");
    // The box shows it, and Enter in it keeps it.
    type_in_box(cx, &o, "Go to a reference in Passage Guide", &text);
    let shown_passage = o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .tab(tab)
            .unwrap()
            .shown_passage()
            .map(|p| p.to_string())
    });
    assert_eq!(shown_passage.as_deref(), Some("Mark 1:9-11"));
    assert_eq!(location(cx), "Mark 1:9-11");
    // A chapter reads as the chapter, not its title slot or first Verse.
    run(cx, &o, "tab.go", json!({ "tab": tab.0, "text": "Acts 13" }));
    assert_eq!(location(cx), "Acts 13");
    run(cx, &o, "tab.go", json!({ "tab": tab.0, "text": "Ps 119" }));
    assert_eq!(location(cx), "Psalms 119");
    close(cx, o);
}

/// Ports `guide_tests.rs::an_unlinked_guides_reference_moves_the_most_recent_bible_tab`
/// (#261 GUIDES-12), through the Guide's Cross-reference links: a reference clicked in an
/// unlinked Guide moves the most recent Bible Tab, click after click; Ctrl/Cmd still opens a
/// new one.
#[gpui_kit::test]
fn an_unlinked_guides_reference_moves_the_most_recent_bible_tab(cx: &mut TestAppContext) {
    let (o, bible) = setup(cx, "pg-unlinked-ref", false, JobMode::Inline);
    let guide = open_guide(cx, &o);
    run(cx, &o, "tab.link", json!({ "tab": guide.0, "set": "" }));
    assert_eq!(link_of(cx, &o, guide), None);
    run(
        cx,
        &o,
        "guide.move_section",
        json!({ "guide": "passage_guide", "section": "cross_references", "to": 0 }),
    );
    until(cx, &o, "the Cross-references", |s| {
        find(s, "John 3:17").is_some()
    });
    settle(cx, &o);
    let bibles =
        |cx: &mut TestAppContext| count_of(cx, &o, &TabKind::Resource("kjv-sample".into()));
    // The sample Bible has John 3:16-17 (and the Guide stays at 3:16): the Bible goes back to
    // 3:16 and the click takes it to 3:17, again and again.
    for _ in 0..3 {
        run(
            cx,
            &o,
            "tab.go",
            json!({ "tab": bible.0, "text": "Jn 3:16" }),
        );
        focus(cx, &o, guide);
        let at = find_in(cx, &o, guide, "John 3:17").unwrap().center();
        click_at(cx, &o, at, Modifiers::default());
        assert_eq!(verse_of(cx, &o, bible), Some(john(3, 17)));
        assert_eq!(bibles(cx), 1, "a click opened another Bible Tab");
    }
    let at = find_in(cx, &o, guide, "John 3:17").unwrap().center();
    click_at(cx, &o, at, cx.update(|cx| Modifiers::secondary_key(cx)));
    settle(cx, &o);
    assert_eq!(bibles(cx), 2, "Ctrl/Cmd-click opens a new Bible Tab");
    close(cx, o);
}

// ---------------------------------------------------------------------------------------
// Empty states that say how to get the missing Resource (#135): the egui
// `missing_resource_tests.rs` tests of the Guides.

const ADD_STARTER: &str = obs_ui_gpui::library::ADD_STARTER;
const IMPORT: &str = obs_ui_gpui::missing::IMPORT_FILE;
const TBESG: &str = "Brief lexicon of Extended Strongs for Greek";
/// The mock CrossWire Lexicon with G26 (`StrongsGreek`).
const STRONGS_GREEK: &str = "Strong's Greek Bible Dictionary";

/// The egui `missing_resource_tests::setup`: an empty Library folder with `resources` in it,
/// mock SWORD repositories for Get Resources, and a released Starter library (no bundle) at a
/// `file://` URL.
fn setup_missing(cx: &mut TestAppContext, name: &str, resources: &[obs_model::Resource]) -> Open {
    let (mut session, lab) = support::session(name);
    let repos = std::sync::Arc::new(obs_engine::testing::MockRepos::new(&lab.root.join("repos")));
    let release = lab.root.join("release");
    obs_engine::testing::write_starter_bundle(&release, &support::starter_subset());
    session.set_fetch(repos);
    session
        .get_bibles
        .set_cache_path(lab.root.join("sword-catalog.json"));
    session.get_bibles.set_sword_dir(lab.root.join("sword"));
    session
        .starter
        .set_download_base(&obs_engine::sword_repo::file_url(&release));
    let dir = lab.root.join("library");
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    session.library = Library::new();
    session.library.set_directory(dir.clone());
    for r in resources {
        let path = dir.join(format!("{}.obr", r.manifest.resource_id));
        obs_store::write_obr(r, &path).unwrap();
        session.library.add_file(&path).unwrap();
    }
    let o = open_session(cx, session, lab);
    run(cx, &o, "layout.reset", json!({}));
    o
}

/// Where the element labelled `label` is under `section`'s header in Guide `tab` (above the
/// next section's).
fn in_section(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
    section: GuideSection,
    label: &str,
) -> Option<Point<Pixels>> {
    let mine = format!("-{}-", tab.0);
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        let elements = window.elements();
        let headers: Vec<(String, Bounds<Pixels>)> = elements
            .iter()
            .filter(|e| format!("{:?}", e.path()).contains(&format!("section{mine}")))
            .filter_map(|e| {
                let l = e.label()?;
                let t = l
                    .strip_suffix(" section, expanded")
                    .or_else(|| l.strip_suffix(" section, collapsed"))?;
                Some((t.to_string(), e.bounds()))
            })
            .collect();
        let (_, header) = headers.iter().find(|(t, _)| t == section.title())?;
        let next = headers
            .iter()
            .map(|(_, b)| b.top())
            .filter(|top| *top > header.bottom())
            .fold(px(f32::MAX), |a, b| if b < a { b } else { a });
        // Ids name their Tab as `name-<tab>-…` or `("name", <tab>)`.
        let named = format!(", {})", tab.0);
        elements
            .iter()
            .find(|e| {
                let path = format!("{:?}", e.path());
                e.label() == Some(label)
                    && (path.contains(&mine) || path.contains(&named))
                    && e.bounds().center().y > header.bottom()
                    && e.bounds().center().y < next
            })
            .map(|e| e.bounds().center())
    })
    .unwrap()
}

/// Click `label` under `section` of Guide `guide` (the egui `click_action`), once the window
/// is [`still`].
fn click_action(
    cx: &mut TestAppContext,
    o: &Open,
    guide: TabId,
    section: GuideSection,
    label: &str,
) {
    still(cx, o);
    let at = in_section(cx, o, guide, section, label)
        .unwrap_or_else(|| panic!("no {label:?} under {section:?}: {:?}", labels(cx, o)));
    click_at(cx, o, at, Modifiers::default());
    settle(cx, o);
}

fn expect_get_resources(
    cx: &mut TestAppContext,
    o: &Open,
    filter: obs_engine::get_bibles::ResourceFilter,
) {
    let tab = tab_of(cx, o, &TabKind::GetBibles).expect("no Get Resources Tab");
    let shown_filter = o
        .shell
        .read_with(cx, |s, _| s.session().get_bibles.filter());
    assert_eq!(shown_filter, filter);
    run(cx, o, "tab.close", json!({ "tab": tab.0 }));
}

fn expect_starter_library(cx: &mut TestAppContext, o: &Open) {
    let tab = tab_of(cx, o, &TabKind::StarterLibrary).expect("no Starter library Tab");
    run(cx, o, "tab.close", json!({ "tab": tab.0 }));
}

/// Import a file… asked for a file (the Import… window, the engine's `PickImport`); Cancel
/// closes that window.
fn expect_import(cx: &mut TestAppContext, o: &Open) {
    let asked = |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.library_ui().pick_import);
    assert!(asked(cx), "Import a file… did not ask for a file");
    click_label(cx, o, "Cancel");
    assert!(!asked(cx), "the Import… window stayed open");
}

/// Ports `missing_resource_tests.rs::every_passage_guide_section_empty_state_has_a_working_action`:
/// with an empty Library, each Passage Guide section offers what would fill it, each button does
/// what it says, and the Starter library arriving fills the open Guide in.
#[gpui_kit::test]
fn every_passage_guide_section_empty_state_has_a_working_action(cx: &mut TestAppContext) {
    use GuideSection::*;
    use obs_engine::get_bibles::ResourceFilter;
    use obs_model::ResourceType;
    let o = setup_missing(cx, "missing-passage-guide", &[]);
    let out = run(
        cx,
        &o,
        "guide.passage_guide",
        json!({ "passage": "Jn 3:16", "split": true }),
    );
    let guide = TabId(out["tab"].as_u64().unwrap());
    let hints = [
        "None in your library. Add a Commentary",
        "None in your library. Add a Cross-reference set",
        "None in your library. Add a set of parallel passages",
        "None in your library. Add a Bible with Strong's numbers",
        "None in your library. Add a People & places index",
    ];
    until(cx, &o, "every section's hint", |s| {
        hints.iter().all(|h| has_prefix(s, h))
    });
    // Get Resources lists Commentaries and Bibles; Cross-reference sets and People & places
    // indexes come with the Starter library (SWORD repositories offer none).
    assert!(in_section(cx, &o, guide, CrossReferences, "Get Cross-reference sets…").is_none());
    click_action(cx, &o, guide, Commentaries, "Get Commentaries…");
    expect_get_resources(cx, &o, ResourceFilter::Type(ResourceType::Commentary));
    click_action(cx, &o, guide, KeyWords, "Get Bibles…");
    expect_get_resources(cx, &o, ResourceFilter::Type(ResourceType::Bible));
    let middle = page_middle(cx, &o, guide);
    for section in [
        Commentaries,
        CrossReferences,
        ParallelPassages,
        KeyWords,
        PeopleAndPlaces,
    ] {
        // Bring the section's buttons into view.
        wheel(cx, &o, middle, -4000.0);
        for _ in 0..40 {
            if in_section(cx, &o, guide, section, IMPORT).is_some_and(|p| {
                find_in(cx, &o, guide, "John 3:16")
                    .is_none_or(|_| p.y < px(obs_ui_gpui::tokens::WINDOW_HEIGHT - 40.0))
            }) {
                break;
            }
            wheel(cx, &o, middle, 60.0);
        }
        click_action(cx, &o, guide, section, ADD_STARTER);
        expect_starter_library(cx, &o);
        click_action(cx, &o, guide, section, IMPORT);
        expect_import(cx, &o);
    }
    // The Starter library arrives: the open Guide fills in without being reopened.
    run(cx, &o, "starter.add", json!({}));
    settle(cx, &o);
    wheel(cx, &o, middle, -4000.0);
    until(cx, &o, "the Commentary row and the Cross-references", |s| {
        find(s, "Matthew Henry (test)").is_some() && find(s, "John 11:25-26").is_some()
    });
    assert!(
        !has_prefix_in(cx, &o, guide, "None in your library. Add a"),
        "{:?}",
        texts(&shown(cx, &o))
    );
    close(cx, o);
}

/// Ports `missing_resource_tests.rs::untagged_bibles_still_offer_the_starter_library_for_key_words_and_forms`:
/// a Library with only untagged Bibles, English and Greek: Key words and Forms stay empty, so
/// they still offer the Starter library.
#[gpui_kit::test]
fn untagged_bibles_still_offer_the_starter_library_for_key_words_and_forms(
    cx: &mut TestAppContext,
) {
    let john_3_16 = john(3, 16);
    let english = obs_engine::testing::tagged_bible(
        "plain",
        "Plain",
        "PLN",
        "en",
        &[(john_3_16, "For God so loved the world")],
    );
    let greek = obs_engine::testing::tagged_bible(
        "plain-grc",
        "Plain Greek",
        "PLG",
        "grc",
        &[(john_3_16, "Οὕτως γὰρ ἠγάπησεν ὁ θεὸς τὸν κόσμον")],
    );
    let o = setup_missing(cx, "missing-untagged", &[english, greek]);
    let out = run(
        cx,
        &o,
        "guide.passage_guide",
        json!({ "passage": "Jn 3:16", "split": true }),
    );
    let guide = TabId(out["tab"].as_u64().unwrap());
    run(
        cx,
        &o,
        "guide.move_section",
        json!({ "guide": "passage_guide", "section": "key_words", "to": 0 }),
    );
    let key_words = GuideSection::KeyWords;
    until(cx, &o, "Key words' state", |s| {
        find(
            s,
            "None in your library: no Bible with Strong's numbers has this Passage.",
        )
        .is_some()
    });
    assert!(in_section(cx, &o, guide, key_words, ADD_STARTER).is_some());
    assert!(in_section(cx, &o, guide, key_words, "Get Bibles…").is_some());
    click_action(cx, &o, guide, key_words, ADD_STARTER);
    expect_starter_library(cx, &o);

    let out = run(
        cx,
        &o,
        "guide.word_study",
        json!({ "strongs": "G26", "split": true }),
    );
    let study = TabId(out["tab"].as_u64().unwrap());
    for section in ["lexicon_entries", "translated_as", "occurrences"] {
        run(
            cx,
            &o,
            "guide.collapse_section",
            json!({ "guide": "word_study", "section": section, "collapsed": true }),
        );
    }
    run(
        cx,
        &o,
        "guide.collapse_section",
        json!({ "guide": "word_study", "section": "forms", "collapsed": false }),
    );
    let forms = GuideSection::Forms;
    for _ in 0..200 {
        if in_section(cx, &o, study, forms, "Get Hebrew & Greek texts…").is_some()
            && in_section(cx, &o, study, forms, ADD_STARTER).is_some()
        {
            break;
        }
        step(cx, &o);
    }
    click_action(cx, &o, study, forms, ADD_STARTER);
    expect_starter_library(cx, &o);
    close(cx, o);
}

/// Ports `missing_resource_tests.rs::a_strongs_only_greek_bible_still_offers_the_starter_library_for_forms`:
/// a Greek Bible with Strong's numbers but no Morphology has G26, yet its Forms stay empty:
/// Forms still offers the Starter library, and once it is added the same Word Study shows
/// G26's forms from TAGNT.
#[gpui_kit::test]
fn a_strongs_only_greek_bible_still_offers_the_starter_library_for_forms(cx: &mut TestAppContext) {
    let greek = obs_engine::testing::tagged_bible(
        "strongs-grc",
        "Greek with Strong's",
        "GRS",
        "grc",
        &[(
            Verse::new(Book::John, 15, 13),
            "μείζονα{G3187} ταύτης{G3778} ἀγάπης{G26} οὐδεὶς{G3762} ἔχει{G2192}",
        )],
    );
    let o = setup_missing(cx, "missing-strongs-only", &[greek]);
    let out = run(
        cx,
        &o,
        "guide.word_study",
        json!({ "strongs": "G26", "split": true }),
    );
    let study = TabId(out["tab"].as_u64().unwrap());
    // Collapse the sections above Forms so its rows are in view.
    for section in ["lexicon_entries", "translated_as", "occurrences"] {
        run(
            cx,
            &o,
            "guide.collapse_section",
            json!({ "guide": "word_study", "section": section, "collapsed": true }),
        );
    }
    run(
        cx,
        &o,
        "guide.collapse_section",
        json!({ "guide": "word_study", "section": "forms", "collapsed": false }),
    );
    let forms = GuideSection::Forms;
    until(cx, &o, "Forms' state", |s| {
        find(
            s,
            "None in your library: no Hebrew or Greek Bible with Morphology has this word.",
        )
        .is_some()
    });
    assert!(in_section(cx, &o, study, forms, "Get Hebrew & Greek texts…").is_some());
    click_action(cx, &o, study, forms, ADD_STARTER);
    expect_starter_library(cx, &o);
    run(cx, &o, "starter.add", json!({}));
    settle(cx, &o);
    let genitive = format!("{} ×1", obs_engine::word_sections::form_of("N-GSF").0);
    let intro = "In the TAGNT. Click a form to list only its occurrences.";
    for _ in 0..300 {
        if in_section(cx, &o, study, forms, intro).is_some()
            && in_section(cx, &o, study, forms, &genitive).is_some()
            && in_section(cx, &o, study, forms, ADD_STARTER).is_none()
        {
            break;
        }
        step(cx, &o);
    }
    assert!(
        in_section(cx, &o, study, forms, intro).is_some(),
        "{:?}",
        labels(cx, &o)
    );
    assert!(in_section(cx, &o, study, forms, &genitive).is_some());
    assert!(in_section(cx, &o, study, forms, ADD_STARTER).is_none());
    assert!(kind_of(cx, &o, study).is_some());
    close(cx, o);
}

const LEXICON_HINT: &str = "None in your library. Add a Lexicon to read its entry for this word.";

/// Ports `missing_resource_tests.rs::word_study_g26_with_an_empty_library_gets_a_lexicon_in_one_more_click_and_refreshes`:
/// an empty Library's Word Study on G26 offers Get Lexicons…; one more click downloads a
/// Lexicon, and the open Word Study shows its entry without being reopened.
#[gpui_kit::test]
fn word_study_g26_with_an_empty_library_gets_a_lexicon_in_one_more_click_and_refreshes(
    cx: &mut TestAppContext,
) {
    use obs_engine::get_bibles::ResourceFilter;
    let o = setup_missing(cx, "missing-get-lexicons", &[]);
    let out = run(
        cx,
        &o,
        "guide.word_study",
        json!({ "strongs": "G26", "split": true }),
    );
    let study = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "the Lexicon entries hint", |s| {
        find(s, LEXICON_HINT).is_some()
    });
    let lexicons = GuideSection::LexiconEntries;
    for label in ["Get Lexicons…", ADD_STARTER, IMPORT] {
        assert!(
            in_section(cx, &o, study, lexicons, label).is_some(),
            "no {label:?} under Lexicon entries"
        );
    }
    click_action(cx, &o, study, lexicons, "Get Lexicons…");
    assert!(tab_of(cx, &o, &TabKind::GetBibles).is_some());
    let filter = o
        .shell
        .read_with(cx, |s, _| s.session().get_bibles.filter());
    assert_eq!(
        filter,
        ResourceFilter::Type(obs_model::ResourceType::Lexicon)
    );
    // One more click: Download.
    until(cx, &o, "the Lexicon's row", |s| {
        find(s, STRONGS_GREEK).is_some()
    });
    click_in(
        cx,
        &o,
        "get-resources",
        &format!("Download {STRONGS_GREEK}"),
    );
    settle(cx, &o);
    let lexicons_in = o.shell.read_with(cx, |s, _| {
        s.session()
            .library
            .of_type(obs_model::ResourceType::Lexicon)
            .count()
    });
    assert_eq!(lexicons_in, 1);
    // The same Word Study Tab, never reopened, now shows the entry.
    for kind in [
        TabKind::GetBibles,
        TabKind::ImportReport("strongsgreek-1".into()),
    ] {
        if let Some(t) = tab_of(cx, &o, &kind) {
            run(cx, &o, "tab.close", json!({ "tab": t.0 }));
        }
    }
    focus(cx, &o, study);
    until(cx, &o, "the downloaded Lexicon's G26 entry", |s| {
        find(s, LEXICON_HINT).is_none() && find(s, STRONGS_GREEK).is_some()
    });
    assert!(in_section(cx, &o, study, lexicons, "Get Lexicons…").is_none());
    close(cx, o);
}

/// Ports `missing_resource_tests.rs::word_study_g26_adds_the_starter_library_in_one_more_click_and_refreshes`:
/// the same Word Study offers the Starter library; one more click downloads it, and the Guide
/// shows TBESG's G26 entry.
#[gpui_kit::test]
fn word_study_g26_adds_the_starter_library_in_one_more_click_and_refreshes(
    cx: &mut TestAppContext,
) {
    let o = setup_missing(cx, "missing-add-starter", &[]);
    let out = run(
        cx,
        &o,
        "guide.word_study",
        json!({ "strongs": "G26", "split": true }),
    );
    let study = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "the Lexicon entries hint", |s| {
        find(s, LEXICON_HINT).is_some()
    });
    click_action(cx, &o, study, GuideSection::LexiconEntries, ADD_STARTER);
    assert!(tab_of(cx, &o, &TabKind::StarterLibrary).is_some());
    // No bundle: the Tab fetched the released list and offers it in one click.
    let wanted = o
        .shell
        .read_with(cx, |s, _| s.session().starter_wanted_bytes());
    assert!(wanted > 0);
    let label = format!(
        "Download Starter library (≈{} MB)",
        wanted.div_ceil(1_000_000)
    );
    click_label(cx, &o, &label);
    settle(cx, &o);
    assert!(
        o.shell
            .read_with(cx, |s, _| s.session().library.get("tbesg").is_some())
    );
    let starter = tab_of(cx, &o, &TabKind::StarterLibrary).unwrap();
    run(cx, &o, "tab.close", json!({ "tab": starter.0 }));
    focus(cx, &o, study);
    until(cx, &o, "TBESG's G26 entry", |s| find(s, TBESG).is_some());
    assert!(find_in(cx, &o, study, LEXICON_HINT).is_none());
    // The Starter library is in: only Get Lexicons is left for numbers no Lexicon has.
    run(cx, &o, "tab.go", json!({ "tab": study.0, "text": "G9999" }));
    until(cx, &o, "the no-entry state", |s| {
        find(
            s,
            "None in your library: no Lexicon has an entry for this Strong's number.",
        )
        .is_some()
    });
    let lexicons = GuideSection::LexiconEntries;
    assert!(in_section(cx, &o, study, lexicons, "Get Lexicons…").is_some());
    assert!(in_section(cx, &o, study, lexicons, ADD_STARTER).is_none());
    close(cx, o);
}

/// Wheel Guide `tab`'s page until `label` under `section` shows inside the window; where.
fn bring_into_view(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
    section: GuideSection,
    label: &str,
) {
    let middle = page_middle(cx, o, tab);
    wheel(cx, o, middle, -4000.0);
    for _ in 0..60 {
        if in_section(cx, o, tab, section, label)
            .is_some_and(|p| p.y < px(obs_ui_gpui::tokens::WINDOW_HEIGHT - 40.0))
        {
            return;
        }
        wheel(cx, o, middle, 60.0);
    }
}

/// Ports `missing_resource_tests.rs::every_factbook_section_and_its_chooser_have_a_working_action`
/// (#149): the Factbook with an empty Library: its chooser and every section offer the way to
/// get TIPNR (the Starter library; SWORD repositories offer no People & places index), and
/// Dictionary articles Get Dictionaries….
#[gpui_kit::test]
fn every_factbook_section_and_its_chooser_have_a_working_action(cx: &mut TestAppContext) {
    use GuideSection::*;
    use obs_engine::get_bibles::ResourceFilter;
    use obs_model::ResourceType;
    let o = setup_missing(cx, "missing-factbook", &[]);
    let out = run(
        cx,
        &o,
        "guide.factbook",
        json!({ "name": "John", "split": true }),
    );
    let chooser = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "the chooser's buttons", |s| {
        find(
            s,
            "No People & places index in your library. Add one (TIPNR) to look up people and \
             places.",
        )
        .is_some()
    });
    assert!(has_label(cx, &o, ADD_STARTER));
    assert!(!has_label(cx, &o, "Get People & places indexes…"));
    click_in(cx, &o, &format!("missing-{}-", chooser.0), ADD_STARTER);
    settle(cx, &o);
    expect_starter_library(cx, &o);
    run(cx, &o, "tab.close", json!({ "tab": chooser.0 }));
    let out = run(
        cx,
        &o,
        "guide.factbook",
        json!({ "entity": "Abraham@Gen.11.26-1Pe", "split": true }),
    );
    let factbook = TabId(out["tab"].as_u64().unwrap());
    settle(cx, &o);
    for section in [Summary, KeyPassages, Related] {
        bring_into_view(cx, &o, factbook, section, ADD_STARTER);
        assert!(
            in_section(cx, &o, factbook, section, ADD_STARTER).is_some(),
            "{section:?}: {:?}",
            labels(cx, &o)
        );
    }
    bring_into_view(cx, &o, factbook, DictionaryArticles, "Get Dictionaries…");
    click_action(cx, &o, factbook, DictionaryArticles, "Get Dictionaries…");
    expect_get_resources(cx, &o, ResourceFilter::Type(ResourceType::Dictionary));
    for section in [Summary, KeyPassages, Related] {
        bring_into_view(cx, &o, factbook, section, ADD_STARTER);
        click_action(cx, &o, factbook, section, ADD_STARTER);
        expect_starter_library(cx, &o);
    }
    for section in [Summary, KeyPassages, DictionaryArticles, Related] {
        bring_into_view(cx, &o, factbook, section, IMPORT);
        click_action(cx, &o, factbook, section, IMPORT);
        expect_import(cx, &o);
    }
    close(cx, o);
}

/// Ports `missing_resource_tests.rs::factbook_dictionary_articles_without_tipnr_offer_tipnr_and_refresh`:
/// a Factbook with Easton's but no People & places index: Dictionary articles ask for TIPNR
/// (the Starter library), not for more Dictionaries, and the same Tab fills once it is added.
#[gpui_kit::test]
fn factbook_dictionary_articles_without_tipnr_offer_tipnr_and_refresh(cx: &mut TestAppContext) {
    let easton = obs_engine::testing::dictionary("easton");
    let o = setup_missing(cx, "missing-factbook-no-index", &[easton]);
    let out = run(
        cx,
        &o,
        "guide.factbook",
        json!({ "entity": "Abraham@Gen.11.26-1Pe", "split": true }),
    );
    let factbook = TabId(out["tab"].as_u64().unwrap());
    let articles = GuideSection::DictionaryArticles;
    until(cx, &o, "the Dictionary articles hint", |s| {
        find(
            s,
            "None in your library. Add a People & places index (TIPNR) to find the Dictionary \
             articles on them.",
        )
        .is_some()
    });
    bring_into_view(cx, &o, factbook, articles, ADD_STARTER);
    assert!(in_section(cx, &o, factbook, articles, ADD_STARTER).is_some());
    assert!(in_section(cx, &o, factbook, articles, "Get Dictionaries…").is_none());
    click_action(cx, &o, factbook, articles, ADD_STARTER);
    expect_starter_library(cx, &o);
    run(cx, &o, "starter.add", json!({}));
    settle(cx, &o);
    assert!(
        o.shell
            .read_with(cx, |s, _| s.session().library.get("tipnr").is_some())
    );
    for _ in 0..60 {
        bring_into_view(cx, &o, factbook, articles, "Easton: Abraham");
        if in_section(cx, &o, factbook, articles, "Easton: Abraham").is_some() {
            break;
        }
        step(cx, &o);
    }
    assert!(in_section(cx, &o, factbook, articles, "Easton: Abraham").is_some());
    assert!(in_section(cx, &o, factbook, articles, ADD_STARTER).is_none());
    assert!(kind_of(cx, &o, factbook).is_some());
    close(cx, o);
}

/// Ports `missing_resource_tests.rs::the_atlas_without_a_people_and_places_index_offers_the_starter_library`
/// (#261 GUIDES-14): an Atlas with no People & places index says where places come from and
/// offers the Starter library, like the Timeline, instead of claiming the Passage names no
/// place; it shows the map once an index arrives.
#[gpui_kit::test]
fn the_atlas_without_a_people_and_places_index_offers_the_starter_library(cx: &mut TestAppContext) {
    let o = setup_missing(cx, "missing-atlas", &[]);
    let out = run(
        cx,
        &o,
        "tool.atlas",
        json!({ "passage": "Acts 13", "split": true }),
    );
    let atlas = TabId(out["tab"].as_u64().unwrap());
    let hint = obs_engine::atlas::ATLAS_NO_INDEX;
    until(cx, &o, "the Atlas's hint", |s| find(s, hint).is_some());
    assert!(has_label(cx, &o, ADD_STARTER));
    assert!(has_label(cx, &o, IMPORT));
    assert!(
        !texts(&shown(cx, &o))
            .iter()
            .any(|t| t.contains("No place is listed")),
        "{:?}",
        texts(&shown(cx, &o))
    );
    click_in(cx, &o, &format!("missing-{}-", atlas.0), ADD_STARTER);
    settle(cx, &o);
    expect_starter_library(cx, &o);
    // TIPNR joins the Library (as the Starter library would add it): the map comes back.
    let tipnr = obs_engine::testing::tipnr_acts_13();
    let path = o.lab.root.join("library").join("tipnr.obr");
    obs_store::write_obr(&tipnr, &path).unwrap();
    o.shell.update(cx, |s, cx| {
        s.session_mut().library.add_file(&path).unwrap();
        cx.notify();
    });
    until(cx, &o, "the Atlas's places", |s| {
        find(s, hint).is_none() && s.iter().any(|t| t.text.contains("Perga"))
    });
    close(cx, o);
}

/// Ports `missing_resource_tests.rs::the_cross_references_tool_offers_the_starter_library_and_refreshes`
/// (#468): the Cross-references Tool with no Cross-reference set offers the Starter library's
/// (and Import a file…), then fills in on its own once one joins the Library.
#[gpui_kit::test]
fn the_cross_references_tool_offers_the_starter_library_and_refreshes(cx: &mut TestAppContext) {
    let o = setup_missing(cx, "missing-xrefs-tool", &[]);
    let out = run(
        cx,
        &o,
        "tool.cross_references",
        json!({ "passage": "Jn 3:16", "split": true }),
    );
    let tool = TabId(out["tab"].as_u64().unwrap());
    let hint = "None in your library. Add a Cross-reference set to see related Passages.";
    until(cx, &o, "the Tool's hint", |s| {
        s.iter().any(|t| t.text == hint && t.in_tab(tool))
    });
    assert!(
        labels_in(cx, &o, tool).iter().any(|l| l == IMPORT),
        "{:?}",
        labels_in(cx, &o, tool)
    );
    click_in(cx, &o, &format!("missing-{}-", tool.0), ADD_STARTER);
    settle(cx, &o);
    expect_starter_library(cx, &o);
    // A Cross-reference set joins the Library (as the Starter library would add it).
    let path = o.lab.root.join("library").join("openbible.obr");
    obs_store::write_obr(&references(), &path).unwrap();
    o.shell.update(cx, |s, cx| {
        s.session_mut().library.add_file(&path).unwrap();
        cx.notify();
    });
    until(cx, &o, "the Cross-references", |s| {
        !s.iter().any(|t| t.text == hint && t.in_tab(tool))
            && s.iter()
                .any(|t| t.text == "John 11:25-26" && t.in_tab(tool))
    });
    close(cx, o);
}

// ---------------------------------------------------------------------------------------
// From the keyboard alone (the egui `a11y_audit_tests.rs` tests of the Guides).

/// Ctrl+L (Cmd+L), `text`, Enter: the Command box runs its best suggestion.
fn command(cx: &mut TestAppContext, o: &Open, text: &str) {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window.press("secondary-l", cx);
        window.type_text(text, cx);
        window.press("enter", cx);
    })
    .unwrap();
    settle(cx, o);
}

/// Press Tab until the element labelled `label` has the keyboard.
fn tab_to(cx: &mut TestAppContext, o: &Open, label: &str) {
    let mut seen = Vec::new();
    for _ in 0..300 {
        let focused: Vec<String> = cx
            .update_window(o.handle, |_, window, cx| {
                window.frame(cx);
                window
                    .elements()
                    .into_iter()
                    .filter(|e| e.focused() == Some(true))
                    .filter_map(|e| e.label().map(str::to_string))
                    .collect()
            })
            .unwrap();
        if focused.iter().any(|f| f == label) {
            return;
        }
        seen.push(focused.join(" > "));
        cx.update_window(o.handle, |_, window, cx| window.press("tab", cx))
            .unwrap();
        cx.run_until_parked();
    }
    panic!("Tab never reached {label:?}; it went through {seen:?}");
}

fn focused_kind(cx: &mut TestAppContext, o: &Open) -> Option<TabKind> {
    let tab = focused(cx, o)?;
    kind_of(cx, o, tab)
}

/// Ctrl+W (Cmd+W) closes the focused Tab, of `kind`.
fn close_tab(cx: &mut TestAppContext, o: &Open, kind: &TabKind) {
    assert_eq!(focused_kind(cx, o).as_ref(), Some(kind));
    let before = count_of(cx, o, kind);
    press(cx, o, "secondary-w");
    settle(cx, o);
    assert_eq!(
        count_of(cx, o, kind),
        before - 1,
        "Ctrl+W left {kind:?} open"
    );
}

/// The audit's window: the fixtures' Starter subset and the BSB's Genesis 1, the default
/// layout.
fn keyboard_window(cx: &mut TestAppContext, name: &str) -> Open {
    let (session, lab) = support::session(name);
    let o = open_session(cx, session, lab);
    run(cx, &o, "layout.reset", json!({}));
    o
}

/// Ports `a11y_audit_tests.rs::keyboard_only_exegetical_guide` (#144): open it at a Passage,
/// follow a word to its Word Study.
#[gpui_kit::test]
fn keyboard_only_exegetical_guide(cx: &mut TestAppContext) {
    let o = keyboard_window(cx, "kb-exegetical");
    command(cx, &o, "eg Lk 1:30");
    assert_eq!(
        focused_kind(cx, &o),
        Some(TabKind::Guide(Guide::ExegeticalGuide))
    );
    until(cx, &o, "the words", |s| find(s, "charin").is_some());
    tab_to(cx, &o, "Word Study on G5485 (χάριν)");
    press(cx, &o, "enter");
    settle(cx, &o);
    assert_eq!(focused_kind(cx, &o), Some(TabKind::Guide(Guide::WordStudy)));
    close_tab(cx, &o, &TabKind::Guide(Guide::WordStudy));
    command(cx, &o, "exegetical guide");
    close_tab(cx, &o, &TabKind::Guide(Guide::ExegeticalGuide));
    close(cx, o);
}

/// A word pressed from the keyboard takes the keyboard to its Word Study even when that Word
/// Study was already the focused Tab (Tab moved the keyboard into the Exegetical Guide without
/// focusing it), so Ctrl+W closes the Word Study, as egui's acts on the focused Tab. The #391
/// review's B5.
#[gpui_kit::test]
fn a_word_pressed_from_the_keyboard_takes_it_to_the_word_study_already_focused(
    cx: &mut TestAppContext,
) {
    let o = keyboard_window(cx, "kb-exegetical-refocus");
    command(cx, &o, "eg Lk 1:30");
    let guide = focused(cx, &o).unwrap();
    until(cx, &o, "the words", |s| find(s, "charin").is_some());
    // A Word Study on the word in another Panel, focused (as a click into it does).
    let out = run(
        cx,
        &o,
        "guide.word_study",
        json!({ "split": true, "strongs": "G5485" }),
    );
    let study = TabId(out["tab"].as_u64().unwrap());
    settle(cx, &o);
    let panels = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        (ws.panel_of(guide), ws.panel_of(study))
    });
    assert_ne!(panels.0, panels.1, "the Word Study is beside the Guide");
    focus(cx, &o, study);
    // Tab to the word: the keyboard is in the Guide, the Word Study still focused.
    tab_to(cx, &o, "Word Study on G5485 (χάριν)");
    assert_eq!(focused(cx, &o), Some(study));
    press(cx, &o, "enter");
    settle(cx, &o);
    let keyboard = cx
        .update_window(o.handle, |_, window, cx| {
            o.shell.read(cx).keyboard_tab(window, cx)
        })
        .unwrap();
    assert_eq!(keyboard, Some(study), "the keyboard stayed in the Guide");
    close_tab(cx, &o, &TabKind::Guide(Guide::WordStudy));
    assert_eq!(
        kind_of(cx, &o, guide),
        Some(TabKind::Guide(Guide::ExegeticalGuide))
    );
    close(cx, o);
}

/// Ports `a11y_audit_tests.rs::keyboard_only_topic_guide` (#148): Ctrl+L `topic forgiveness`
/// lists the topics; Enter on one opens it; its Search button hands the topic to the Search
/// Tool.
#[gpui_kit::test]
fn keyboard_only_topic_guide(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("kb-topic-guide");
    for r in [
        obs_engine::testing::topical_index("nave"),
        obs_engine::testing::easton_topics(),
    ] {
        support::add_resource(&mut session, &lab, &r);
    }
    let o = open_session(cx, session, lab);
    run(cx, &o, "layout.reset", json!({}));
    command(cx, &o, "topic forgiveness");
    assert_eq!(
        focused_kind(cx, &o),
        Some(TabKind::Guide(Guide::TopicGuide))
    );
    until(cx, &o, "the chooser", |s| find(s, "Forgiveness").is_some());
    tab_to(cx, &o, "Topic Guide: Forgiveness");
    press(cx, &o, "enter");
    settle(cx, &o);
    let topic = focused(cx, &o).unwrap();
    assert_eq!(
        key_of(cx, &o, topic),
        Some(Key::Headword("Forgiveness".into()))
    );
    tab_to(cx, &o, "Search your library for “Forgiveness”");
    press(cx, &o, "enter");
    settle(cx, &o);
    assert_eq!(
        focused_kind(cx, &o),
        Some(TabKind::Tool(obs_engine::Tool::Search))
    );
    let tab = focused(cx, &o).unwrap();
    let query = o.shell.read_with(cx, |s, _| {
        s.session().search_tab(tab).unwrap().query.clone()
    });
    assert_eq!(
        query, "Forgiveness",
        "the Search button searched for something else"
    );
    command(cx, &o, "topic guide");
    close_tab(cx, &o, &TabKind::Guide(Guide::TopicGuide));
    close(cx, o);
}

/// #499: a subtopic's Passage links (lighter than a Button since #499) are Links named for
/// their Passage, Tab stops in the row's order after its ▸, and Enter or Space on one moves the
/// Link set there, as a click does.
#[gpui_kit::test]
fn a_subtopics_passage_link_is_a_tab_stop_that_enter_and_space_follow(cx: &mut TestAppContext) {
    use obs_engine::testing::bibles::{bible, v};
    use obs_engine::testing::topical_index;
    let kjv = bible(
        "kjv",
        "KJV",
        &[
            (v(Book::Genesis, 33, 4), "And Esau ran to meet him."),
            (
                v(Book::Luke, 23, 34),
                "Then said Jesus, Father, forgive them.",
            ),
        ],
        None,
        &[],
    );
    let o = setup_with(
        cx,
        "topic-link-keys",
        &[kjv, topical_index("nave")],
        JobMode::Inline,
    );
    let bible_tab = bible_in_layout(cx, &o, "kjv", "Luke 23:34");
    let out = run(
        cx,
        &o,
        "guide.topic_guide",
        json!({ "topic": "Forgiveness", "split": true }),
    );
    let topic = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "Esau's subtopic", |s| {
        find(s, "Esau forgives Jacob").is_some()
    });
    settle(cx, &o);
    // The focused control named `label` (its Tab and Panel report the focus inside them too).
    let link = |cx: &mut TestAppContext, label: &str| {
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            (window.elements().into_iter())
                .find(|e| e.focused() == Some(true) && e.label() == Some(label))
        })
        .unwrap()
    };
    for key in ["enter", "space"] {
        run(
            cx,
            &o,
            "tab.go",
            json!({ "tab": bible_tab.0, "text": "Luke 23:34" }),
        );
        settle(cx, &o);
        tab_to(cx, &o, "Gen 33:4");
        let focused = link(cx, "Gen 33:4").unwrap();
        assert_eq!(focused.role(), Some(gpui_kit::Role::Link));
        let mine = format!("\"tab-view\", {})", topic.0);
        assert!(format!("{:?}", focused.path()).contains(&mine));
        assert!(format!("{:?}", focused.path()).contains("subtopic-passage"));
        // Shift+Tab goes back to the control before it, its row's ▸, and Tab comes back to it.
        let id_in = |e: &gpui_base::test_support::ElementSnapshot, kind: &str| {
            let path = format!("{:?}", e.path());
            let at = path
                .find(kind)
                .unwrap_or_else(|| panic!("no {kind} in {path}"));
            let rest = &path[at + kind.len()..];
            rest[..rest.find('"').unwrap()].to_string()
        };
        // The passage's id is its row's and its place in the row.
        let passage = id_in(&focused, "subtopic-passage-");
        let row = passage.rsplit_once('-').unwrap().0.to_string();
        press(cx, &o, "shift-tab");
        assert!(link(cx, "Gen 33:4").is_none());
        let toggle = link(cx, obs_ui_gpui::topic_guide::SHOW_PASSAGES)
            .expect("Shift+Tab from the link reached no ▸");
        assert_eq!(id_in(&toggle, "subtopic-toggle-"), row);
        press(cx, &o, "tab");
        assert!(link(cx, "Gen 33:4").is_some());
        press(cx, &o, key);
        settle(cx, &o);
        assert_eq!(
            verse_of(cx, &o, bible_tab),
            Some(v(Book::Genesis, 33, 4)),
            "{key} on Gen 33:4 left the Topic Guide's Link set where it was"
        );
    }
    close(cx, o);
}

/// Ports `a11y_audit_tests.rs::keyboard_only_missing_resource_buttons` (#135): an empty
/// Library's Word Study offers Get Lexicons…, reached and pressed from the keyboard.
#[gpui_kit::test]
fn keyboard_only_missing_resource_buttons(cx: &mut TestAppContext) {
    let o = setup_missing(cx, "kb-missing", &[]);
    command(cx, &o, "G26");
    assert_eq!(focused_kind(cx, &o), Some(TabKind::Guide(Guide::WordStudy)));
    until(cx, &o, "the hint", |s| find(s, LEXICON_HINT).is_some());
    tab_to(cx, &o, "Get Lexicons…");
    press(cx, &o, "enter");
    settle(cx, &o);
    assert_eq!(focused_kind(cx, &o), Some(TabKind::GetBibles));
    close_tab(cx, &o, &TabKind::GetBibles);
    close(cx, o);
}

/// The topic chooser's Cancel and Esc go back to the topic shown before (the egui
/// `topic_chooser_page`), and its box shows the typed text meanwhile.
#[gpui_kit::test]
fn the_topic_chooser_goes_back_with_cancel_or_esc(cx: &mut TestAppContext) {
    let set = [
        obs_engine::testing::topical_index("nave"),
        obs_engine::testing::topical_index("torrey"),
        obs_engine::testing::easton_topics(),
    ];
    let o = setup_with(cx, "topic-cancel", &set, JobMode::Inline);
    let out = run(
        cx,
        &o,
        "guide.topic_guide",
        json!({ "topic": "Forgiveness", "split": true }),
    );
    let topic = TabId(out["tab"].as_u64().unwrap());
    let choosing = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.session().topic_guides.choosing(topic).is_some()
        })
    };
    type_in_box(cx, &o, "Look up a topic in Topic Guide", "forgiveness");
    until(cx, &o, "the chooser", |s| find(s, "Pardon").is_some());
    assert!(choosing(cx));
    click_label(cx, &o, "Cancel");
    assert!(!choosing(cx));
    assert_eq!(
        key_of(cx, &o, topic),
        Some(Key::Headword("Forgiveness".into()))
    );
    type_in_box(cx, &o, "Look up a topic in Topic Guide", "forgiveness");
    until(cx, &o, "the chooser", |s| find(s, "Pardon").is_some());
    press(cx, &o, "escape");
    assert!(!choosing(cx), "Esc goes back");
    assert_eq!(
        key_of(cx, &o, topic),
        Some(Key::Headword("Forgiveness".into()))
    );
    close(cx, o);
}

/// The Guide half of `collections_tests.rs::a_rows_collections_submenu_adds_by_hand_and_the_guide_filters_commentaries`
/// (#153; the Library half is in `library.rs`): the Passage Guide's Commentaries show both
/// Commentaries, then, filtered to a Collection from the chooser over them (from the
/// keyboard), only the Collection's; a Collection with none on the Passage says so, and Show
/// every Resource takes the filter off.
#[gpui_kit::test]
fn a_rows_collections_submenu_adds_by_hand_and_the_guide_filters_commentaries(
    cx: &mut TestAppContext,
) {
    let (o, _bible) = setup(cx, "pg-collection", true, JobMode::Inline);
    run(
        cx,
        &o,
        "collection.save",
        json!({ "name": "Night reading", "resources": "beta" }),
    );
    // The default layout shows the Library, whose rows and Collection chips have the names
    // this test looks for: it goes.
    let library = tab_of(cx, &o, &TabKind::Library).expect("the Library in the layout");
    run(cx, &o, "tab.close", json!({ "tab": library.0 }));
    let guide = open_guide(cx, &o);
    until(cx, &o, "both Commentaries", |s| {
        find(s, "Alpha Commentary").is_some() && find(s, "Beta Notes").is_some()
    });
    let every = obs_ui_gpui::guide::EVERY_RESOURCE;
    assert!(has_label(cx, &o, every), "the Collection chooser");
    // The chooser opens with the keyboard on its first item; Down, Enter picks the next.
    click_label(cx, &o, every);
    assert!(has_label(cx, &o, "Night reading"), "{:?}", labels(cx, &o));
    press(cx, &o, "down");
    press(cx, &o, "enter");
    settle(cx, &o);
    let filter = o.shell.read_with(cx, |s, _| {
        s.session()
            .guide_filter(Guide::PassageGuide, GuideSection::Commentaries)
    });
    assert_eq!(filter.as_deref(), Some("Night reading"));
    assert!(find_in(cx, &o, guide, "Beta Notes").is_some());
    assert!(find_in(cx, &o, guide, "Alpha Commentary").is_none());
    // Esc closes it, the filter as it was.
    click_label(cx, &o, "Night reading");
    assert!(has_label(cx, &o, every));
    press(cx, &o, "escape");
    assert!(!has_label(cx, &o, every), "{:?}", labels(cx, &o));
    // A Collection with no Commentary on the Passage says so.
    run(
        cx,
        &o,
        "collection.toggle",
        json!({ "name": "Night reading", "id": "beta" }),
    );
    until(cx, &o, "the Collection's empty state", |s| {
        has_prefix(s, "Nothing in the Collection “Night reading”")
    });
    click_label(cx, &o, obs_ui_gpui::guide::SHOW_EVERY_RESOURCE);
    settle(cx, &o);
    until(cx, &o, "both Commentaries again", |s| {
        find(s, "Alpha Commentary").is_some() && find(s, "Beta Notes").is_some()
    });
    close(cx, o);
}

/// What window `handle` showed in view in a frame drawn now.
fn shown_in(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        gpui_base::test_support::texts(window)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| t.text().to_string())
            .collect()
    })
    .unwrap()
}

/// A frame of window `handle`, drawn whether or not anything changed.
fn draw(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// #391 on the floating windows (#388): a Passage Guide floated into a window of its own draws
/// its page there; its header box, made with that window, takes a Passage typed into it; and
/// its sections arrive there, the job events applied once a tick.
#[gpui_kit::test]
fn a_floated_passage_guide_takes_its_box_and_gets_its_sections_in_its_window(
    cx: &mut TestAppContext,
) {
    let (o, _bible) = setup(cx, "pg-floated", true, JobMode::Inline);
    let guide = open_guide(cx, &o);
    run(cx, &o, "tab.float", json!({ "tab": guide.0 }));
    let f = o.shell.read_with(cx, |s, _| {
        let w = s.floating_windows()[0];
        s.floating_window(w).expect("its window is open")
    });
    shown_in(cx, f);
    // Type a range into the box in the Guide's own window.
    cx.update_window(f, |_, window, cx| {
        window.frame(cx);
        window.click_label("Go to a reference in Passage Guide", cx);
        window.press("secondary-a", cx);
        window.type_text("Jn 3:16-17", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    shown_in(cx, f);
    let passage = o
        .shell
        .read_with(cx, |s, _| s.session().workspace.tab(guide).unwrap().passage);
    assert_eq!(
        passage,
        Some(Passage::new(john(3, 16), john(3, 17)).unwrap())
    );
    for tick in 0..5 {
        let before = obs_ui_gpui::job_polls();
        cx.executor().advance_clock(Duration::from_millis(16));
        draw(cx, o.handle);
        draw(cx, f);
        assert_eq!(
            obs_ui_gpui::job_polls() - before,
            1,
            "tick {tick} applied the job events more than once"
        );
    }
    let mut s = Vec::new();
    for _ in 0..600 {
        o.shell.read_with(cx, |s, _| s.session().jobs().pump(16));
        cx.executor().advance_clock(Duration::from_millis(200));
        s = shown_in(cx, f);
        if s.iter().any(|t| t == "Alpha Commentary")
            && s.iter().any(|t| t == "Beta Notes")
            && s.iter().any(|t| t == "John 3:16-17")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(s.iter().any(|t| t == "John 3:16-17"), "{s:?}");
    assert!(s.iter().any(|t| t == "Alpha Commentary"), "{s:?}");
    assert!(s.iter().any(|t| t == "Beta Notes"), "{s:?}");
    let _ = cx.update_window(f, |_, window, _| window.remove_window());
    close(cx, o);
}

/// Psalm 119:1-60, twenty Tagged words a Verse (H1 to H1200).
fn long_hebrew() -> obs_model::Resource {
    let texts: Vec<(Verse, String)> = (1..=60u16)
        .map(|v| {
            let words: Vec<String> = (1..=20u16)
                .map(|w| format!("דבר{{H{}}}", (v - 1) * 20 + w))
                .collect();
            (Verse::new(Book::Psalms, 119, v), words.join(" "))
        })
        .collect();
    let verses: Vec<(Verse, &str)> = texts.iter().map(|(v, t)| (*v, t.as_str())).collect();
    obs_engine::testing::tagged_bible("long-heb", "Long Hebrew", "LHB", "hbo", &verses)
}

/// The #391 review's N1: the frame a chapter's Word by word first shows in, before any Verse
/// has been laid out, draws a few rows, not every Verse's first rows (1,200 here).
#[gpui_kit::test]
fn a_long_word_by_words_first_frame_draws_a_few_rows(cx: &mut TestAppContext) {
    let o = setup_with(cx, "eg-long-first", &[long_hebrew()], JobMode::Inline);
    run(
        cx,
        &o,
        "guide.exegetical_guide",
        json!({ "passage": "Ps 119:1-60", "split": true }),
    );
    let mut most = 0;
    let mut drawn_in = 0;
    for _ in 0..600 {
        o.shell.read_with(cx, |s, _| s.session().jobs().pump(16));
        cx.run_until_parked();
        let rows = cx
            .update_window(o.handle, |_, window, cx| {
                window.frame(cx);
                (window.elements().iter())
                    .filter(|e| e.label().is_some_and(|l| l.starts_with("Word Study on H")))
                    .count()
            })
            .unwrap();
        most = most.max(rows);
        drawn_in += usize::from(rows > 0);
        if drawn_in > 5 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(drawn_in > 5, "Word by word never showed");
    assert!(most <= 60, "a frame drew {most} of 1200 rows");
    close(cx, o);
}

/// egui #183 on GPUI: a chapter's Word by word (Psalm 119:1-60, twenty words a Verse) draws
/// only the rows near the viewport, each keeping its place; scrolling to the end draws the
/// last Verse's words.
#[gpui_kit::test]
fn a_long_word_by_word_draws_only_the_rows_near_the_viewport(cx: &mut TestAppContext) {
    let o = setup_with(cx, "eg-long", &[long_hebrew()], JobMode::Inline);
    let out = run(
        cx,
        &o,
        "guide.exegetical_guide",
        json!({ "passage": "Ps 119:1-60", "split": true }),
    );
    let guide = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "the first Verse", |s| {
        find(s, "Psalms 119:1 (LHB)").is_some()
    });
    settle(cx, &o);
    let rows = |cx: &mut TestAppContext| {
        labels(cx, &o)
            .iter()
            .filter(|l| l.starts_with("Word Study on H"))
            .cloned()
            .collect::<Vec<_>>()
    };
    let drawn = rows(cx);
    assert!(
        !drawn.is_empty() && drawn.len() < 400,
        "{} of 1200 rows drawn",
        drawn.len()
    );
    assert!(drawn.iter().any(|l| l.starts_with("Word Study on H1 ")));
    assert!(!drawn.iter().any(|l| l.starts_with("Word Study on H1200 ")));
    // The page keeps the whole chapter's height: wheeled to its end, it shows the last
    // Verse's words.
    let middle = page_middle(cx, &o, guide);
    for _ in 0..10 {
        wheel(cx, &o, middle, 20_000.0);
    }
    settle(cx, &o);
    let drawn = rows(cx);
    assert!(
        drawn.iter().any(|l| l.starts_with("Word Study on H1200 ")),
        "{drawn:?}"
    );
    assert!(!drawn.iter().any(|l| l.starts_with("Word Study on H1 ")));
    close(cx, o);
}

/// #499's review (P2): the Word by word rows out of view between two drawn are one box as
/// tall as those rows: wheeled down a step at a time, every row in view moves by the wheel's
/// step and no more, so the rows above that leave the view (and join the box) keep its place.
#[gpui_kit::test]
fn a_long_word_by_words_rows_keep_their_place_as_the_rows_above_leave_the_view(
    cx: &mut TestAppContext,
) {
    let o = setup_with(cx, "eg-long-place", &[long_hebrew()], JobMode::Inline);
    let out = run(
        cx,
        &o,
        "guide.exegetical_guide",
        json!({ "passage": "Ps 119:1-60", "split": true }),
    );
    let guide = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "the first Verse", |s| {
        find(s, "Psalms 119:1 (LHB)").is_some()
    });
    settle(cx, &o);
    // Where each word row in view is, by its Strong's number.
    let rows = |cx: &mut TestAppContext| -> std::collections::BTreeMap<String, f32> {
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .filter(|e| e.visible())
                .filter_map(|e| {
                    let n = e
                        .label()?
                        .strip_prefix("Word Study on ")?
                        .split(' ')
                        .next()?;
                    Some((n.to_string(), f32::from(e.bounds().top())))
                })
                .collect()
        })
        .unwrap()
    };
    let middle = page_middle(cx, &o, guide);
    let step = 150.0;
    let first = rows(cx);
    let mut last = first.clone();
    let mut compared = 0;
    for _ in 0..40 {
        wheel(cx, &o, middle, step);
        still(cx, &o);
        let now = rows(cx);
        for (n, top) in &now {
            if let Some(was) = last.get(n) {
                assert!(
                    (was - step - top).abs() < 0.5,
                    "{n} moved from {was} to {top}, not by {step}"
                );
                compared += 1;
            }
        }
        last = now;
    }
    assert!(compared > 100, "{compared} rows compared");
    assert!(
        last.keys().all(|n| !first.contains_key(n)),
        "{first:?} then {last:?}"
    );
    close(cx, o);
}

/// #499's review (P2-2): Word by word wheeled to the end of a page whose Lexicon summaries
/// below it are taller than the view, then those collapsed: GPUI clamps the offset into the
/// shorter page as it lays it out, bringing Word by word's last rows (chosen by the deeper
/// offset as out of view) into the view; the frame they ask for builds them.
#[gpui_kit::test]
fn collapsing_the_sections_under_a_long_word_by_word_builds_the_rows_it_brings_into_view(
    cx: &mut TestAppContext,
) {
    let numbers: Vec<String> = (1..=20).map(|n| format!("H{n}")).collect();
    let entries: Vec<(&str, &str, &str)> = numbers
        .iter()
        .map(|n| (n.as_str(), "דבר", "word, saying, matter"))
        .collect();
    let lexicon = obs_engine::testing::lexicon("long-lex", "LLX", &entries);
    let o = setup_with(
        cx,
        "eg-long-clamp",
        &[long_hebrew(), lexicon],
        JobMode::Inline,
    );
    let out = run(
        cx,
        &o,
        "guide.exegetical_guide",
        json!({ "passage": "Ps 119:1-60", "split": true }),
    );
    let guide = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "the first Verse", |s| {
        find(s, "Psalms 119:1 (LHB)").is_some()
    });
    settle(cx, &o);
    let middle = page_middle(cx, &o, guide);
    for _ in 0..10 {
        wheel(cx, &o, middle, 20_000.0);
    }
    settle(cx, &o);
    assert!(
        find(&shown(cx, &o), "LLX").is_some(),
        "the Lexicon summaries were not at the page's end"
    );
    let words = |cx: &mut TestAppContext, draw: bool| -> Vec<String> {
        cx.update_window(o.handle, |_, window, cx| {
            if draw {
                window.frame(cx);
            }
            let mut words: Vec<String> = (window.elements().into_iter())
                .filter(|e| e.visible())
                .filter_map(|e| {
                    e.label()?
                        .strip_prefix("Word Study on ")
                        .map(str::to_string)
                })
                .collect();
            words.sort();
            words
        })
        .unwrap()
    };
    assert!(
        !words(cx, true).iter().any(|w| w.starts_with("H1200 ")),
        "Word by word's end was in view before the collapse"
    );
    // The collapse, with no frame drawn after it but those the window asks for.
    obs_ui_gpui::guide::observed::take_rechosen();
    o.shell.update(cx, |s, cx| {
        s.run(
            "guide.collapse_section",
            &json!({ "guide": "exegetical_guide", "section": "lexicon_summaries", "collapsed": true }),
        )
        .unwrap();
        cx.notify();
    });
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the Exegetical Guide kept asking for frames"
    );
    assert!(
        obs_ui_gpui::guide::observed::take_rechosen() > 0,
        "no frame asked for the rows chosen by the deeper offset"
    );
    let shown = words(cx, false);
    let fresh = words(cx, true);
    assert!(fresh.iter().any(|w| w.starts_with("H1200 ")), "{fresh:?}");
    assert_eq!(shown, fresh);
    close(cx, o);
}

/// A Topic Guide on [`support::long_topical_index`]'s PRAYER with Show all clicked, its page
/// where the click left it, and the middle of its page.
fn long_topic_in_full(cx: &mut TestAppContext, name: &str) -> (Open, TabId, Point<Pixels>) {
    let o = setup_with(cx, name, &[support::long_topical_index()], JobMode::Inline);
    let out = run(
        cx,
        &o,
        "guide.topic_guide",
        json!({ "topic": "Prayer", "split": true }),
    );
    let topic = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "the subtopics", |s| {
        find(s, "Show all 60 subtopics").is_some() || find(s, "Subtopic 0").is_some()
    });
    settle(cx, &o);
    let middle = page_middle(cx, &o, topic);
    wheel_to(cx, &o, topic, middle, "Show all 60 subtopics");
    still(cx, &o);
    click_label(cx, &o, "Show all 60 subtopics");
    settle(cx, &o);
    (o, topic, middle)
}

/// The Topic Guide's Key Passages collapsed.
fn collapse_key_passages(cx: &mut TestAppContext, o: &Open) {
    run(
        cx,
        o,
        "guide.collapse_section",
        json!({ "guide": "topic_guide", "section": "topic_passages", "collapsed": true }),
    );
    settle(cx, o);
}

/// The subtopic rows ("Subtopic N") the last frame built, in view or out (a text's record is
/// kept whether or not it is in view), or (`in_view`) only those showing in the window. `draw`:
/// a frame first; else the window's last frame as it was.
fn subtopic_rows(cx: &mut TestAppContext, o: &Open, draw: bool, in_view: bool) -> Vec<u16> {
    cx.run_until_parked();
    let mut rows: Vec<u16> = cx
        .update_window(o.handle, |_, window, cx| {
            if draw {
                window.frame(cx);
            }
            gpui_base::test_support::texts(window)
                .iter()
                .filter(|t| !in_view || t.visible())
                .filter_map(|t| t.text().strip_prefix("Subtopic ")?.parse().ok())
                .collect()
        })
        .unwrap();
    rows.sort_unstable();
    rows.dedup();
    rows
}

/// #499 (egui #183's `topic_rows` on GPUI): a long topic shown in full draws only the subtopic
/// rows near the viewport, the others keeping their height; wheeled to the end, it shows the
/// last subtopic, and once each row is measured it asks for no more frames.
#[gpui_kit::test]
fn a_long_topic_shown_in_full_draws_only_the_subtopic_rows_near_the_viewport(
    cx: &mut TestAppContext,
) {
    let (o, topic, middle) = long_topic_in_full(cx, "topic-long");
    let rows = subtopic_rows(cx, &o, true, false);
    assert!(
        !rows.is_empty() && rows.len() < 30,
        "{} of 60 subtopic rows built: {rows:?}",
        rows.len()
    );
    assert!(!rows.contains(&59), "{rows:?}");
    // The page keeps the whole list's height: wheeled to its end, it shows the last subtopic.
    for _ in 0..10 {
        wheel(cx, &o, middle, 20_000.0);
    }
    settle(cx, &o);
    // The sections below the list may fill the end of the page: back up to its last row.
    for _ in 0..60 {
        if find_in(cx, &o, topic, "Subtopic 59").is_some() {
            break;
        }
        wheel(cx, &o, middle, -60.0);
    }
    assert!(find_in(cx, &o, topic, "Subtopic 59").is_some());
    let rows = subtopic_rows(cx, &o, true, false);
    assert!(rows.contains(&59) && !rows.contains(&0), "{rows:?}");
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the Topic Guide kept asking for frames"
    );
    close(cx, o);
}

/// #499's review (B1): Show all, to the end, Show fewer. The frame after the click chooses its
/// rows by the page's deep offset, which GPUI pulls back within the shorter content only while
/// laying it out: the rows that brings into view, the last subtopic shown among them, are built
/// in the frames the window asks for itself, not left as boxes of their height.
#[gpui_kit::test]
fn show_fewer_at_a_long_topics_end_builds_the_subtopic_rows_it_brings_into_view(
    cx: &mut TestAppContext,
) {
    let (o, topic, middle) = long_topic_in_full(cx, "topic-fewer");
    // Key Passages' one-line previews ask for a frame of their own when the view changes.
    collapse_key_passages(cx, &o);
    for _ in 0..10 {
        wheel(cx, &o, middle, 20_000.0);
    }
    settle(cx, &o);
    for _ in 0..60 {
        if find_in(cx, &o, topic, "Show fewer").is_some() {
            break;
        }
        wheel(cx, &o, middle, -60.0);
    }
    still(cx, &o);
    let at = find_in(cx, &o, topic, "Show fewer").unwrap().center();
    // The click, with no frame drawn after it but the one it asks for.
    cx.update_window(o.handle, |_, window, cx| {
        for e in [
            MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
        ] {
            window.dispatch_event(e, cx);
        }
    })
    .unwrap();
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the Topic Guide kept asking for frames"
    );
    let shown = subtopic_rows(cx, &o, false, true);
    let fresh = subtopic_rows(cx, &o, true, true);
    assert!(fresh.contains(&11), "{fresh:?}");
    assert_eq!(shown, fresh);
    close(cx, o);
}

/// #499's review (B1): a window made taller, its width kept, brings more of a long topic's
/// subtopic rows into the Topic Guide's view; the frames the window asks for build them.
#[gpui_kit::test]
fn a_taller_window_builds_the_subtopic_rows_it_brings_into_view(cx: &mut TestAppContext) {
    let (o, _, middle) = long_topic_in_full(cx, "topic-taller");
    // Key Passages' one-line previews ask for a frame of their own when the view changes.
    collapse_key_passages(cx, &o);
    for _ in 0..20 {
        wheel(cx, &o, middle, -20_000.0);
    }
    settle(cx, &o);
    let before = subtopic_rows(cx, &o, true, true);
    obs_ui_gpui::guide::observed::take_rechosen();
    gpui_kit::VisualTestContext::from_window(o.handle, cx).simulate_resize(size(
        px(obs_ui_gpui::tokens::WINDOW_WIDTH),
        px(obs_ui_gpui::tokens::WINDOW_HEIGHT * 1.5),
    ));
    // The TestPlatform draws the resized window twice, the second frame choosing its rows by
    // the taller viewport, so the rows shown alone would not tell: the rows chosen by the
    // shorter one ask for the frame that chooses them again.
    assert!(
        obs_ui_gpui::guide::observed::take_rechosen() > 0,
        "no frame asked for the rows chosen by the shorter viewport"
    );
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the Topic Guide kept asking for frames"
    );
    let shown = subtopic_rows(cx, &o, false, true);
    let fresh = subtopic_rows(cx, &o, true, true);
    assert!(fresh.len() > before.len(), "{before:?} then {fresh:?}");
    assert_eq!(shown, fresh);
    close(cx, o);
}

/// #499's review (P2): a High contrast theme's focus ring is heavier, and a subtopic's Passage
/// links' boxes with it, so its rows can wrap otherwise: the rows measured in the last theme are
/// forgotten, and the first frame in the new one builds each row, in view or out, to measure it
/// (as an Interface font or size does, egui's `forget_topic_row_heights`).
#[gpui_kit::test]
fn a_high_contrast_theme_remeasures_topic_rows_out_of_view(cx: &mut TestAppContext) {
    let (o, _, _) = long_topic_in_full(cx, "topic-contrast");
    let rows = subtopic_rows(cx, &o, true, false);
    assert!(rows.len() < 60, "{rows:?}");
    // The Look in High contrast, and the one frame it asks for. (`view.theme` makes that Look
    // current while drawing, a frame more before the test could see the first.)
    cx.update(|cx| {
        let look = obs_ui_gpui::theme::look(cx);
        obs_ui_gpui::theme::set_look(
            obs_ui_gpui::theme::Look {
                chrome: obs_ui_gpui::tokens::HIGH_CONTRAST_LIGHT,
                ..look
            },
            cx,
        );
    });
    assert_eq!(
        subtopic_rows(cx, &o, false, false),
        (0..60).collect::<Vec<_>>()
    );
    settle(cx, &o);
    assert!(subtopic_rows(cx, &o, true, false).len() < 60);
    close(cx, o);
}

/// #499's review (P2): a Passage link's popup shows while the pointer is on it. Wheeled out of
/// view, its row is not built, so it never hears that the pointer left; back in view, its popup
/// does not come back where the pointer no longer is.
#[gpui_kit::test]
fn a_subtopic_links_popup_does_not_come_back_with_its_row(cx: &mut TestAppContext) {
    let (o, topic, middle) = long_topic_in_full(cx, "topic-hover");
    for _ in 0..10 {
        wheel(cx, &o, middle, -20_000.0);
    }
    settle(cx, &o);
    let id = format!("\"subtopic-passage-{}-0-0-0\"", topic.0);
    let link = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .find(|e| e.visible() && format!("{:?}", e.path().last()).contains(&id))
                .map(|e| e.bounds().center())
        })
        .unwrap()
        .expect("Subtopic 0's first Passage link in view");
    cx.update_window(o.handle, |_, window, cx| window.pointer_move(link, cx))
        .unwrap();
    frames(cx, &o, 3);
    assert!(has_label(cx, &o, "Reference preview"));
    // The wheel at the page's right edge, off the link and its popup.
    let page = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            let scope = format!("\"guide-scroll\", {})", topic.0);
            window
                .elements()
                .into_iter()
                .find(|e| {
                    e.path()
                        .last()
                        .is_some_and(|i| format!("{i:?}").contains(&scope))
                })
                .map(|e| e.bounds())
                .unwrap()
        })
        .unwrap();
    let edge = point(page.right() - px(8.0), middle.y);
    for _ in 0..3 {
        wheel(cx, &o, edge, 20_000.0);
    }
    settle(cx, &o);
    assert!(!subtopic_rows(cx, &o, true, false).contains(&0));
    for _ in 0..3 {
        wheel(cx, &o, edge, -20_000.0);
    }
    settle(cx, &o);
    assert!(subtopic_rows(cx, &o, true, true).contains(&0));
    assert!(!has_label(cx, &o, "Reference preview"));
    close(cx, o);
}

/// Only the frames GPUI itself schedules (no forced redraw): those the window asked for with
/// `request_animation_frame`, one at a time, until it asks for none. Returns how many there
/// were, or `None` if it kept asking.
fn scheduled_frames(cx: &mut TestAppContext, o: &Open) -> Option<usize> {
    for n in 0..600 {
        cx.run_until_parked();
        let asked = cx
            .update_window(o.handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        if asked == 0 {
            return Some(n);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    None
}

/// The #391 review's B2: a chapter's Passage Guide with more one-line previews than the cache
/// keeps (John 3, eight Cross-references from each of its 36 Verses: 288 rows) reads only the
/// rows near the viewport, as egui's, and once they are read stops reading and asking for
/// frames, here and wheeled to the end.
#[gpui_kit::test]
fn a_chapter_passage_guide_with_many_previews_settles(cx: &mut TestAppContext) {
    let mut many = references();
    many.cross_references = (1..=36u16)
        .flat_map(|v| {
            (1..=8u16).map(move |k| obs_model::CrossReference {
                from: Passage::verse(john(3, v)),
                to: Passage::verse(Verse::new(Book::Genesis, v, k)),
                votes: 10 - i32::from(k),
            })
        })
        .collect();
    many.cross_references.sort();
    many.manifest.content_hash = many.content_hash();
    let o = setup_with(
        cx,
        "guide-many-previews",
        &[obs_store::sample_resource(), many],
        JobMode::Inline,
    );
    bible_in_layout(cx, &o, "kjv-sample", "Jn 3:16");
    let out = run(
        cx,
        &o,
        "guide.passage_guide",
        json!({ "passage": "Jn 3:1-36", "split": true }),
    );
    let guide = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "the Cross-references", |s| {
        find(s, "Gen 1:1").is_some()
    });
    settle(cx, &o);
    let reads =
        |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.passage_previews().reads());
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the Guide kept asking for frames after {} reads",
        reads(cx)
    );
    let read = reads(cx);
    assert!(read > 0 && read < 200, "{read} of 288 rows read");
    frames(cx, &o, 5);
    assert_eq!(reads(cx), read, "rows read again");
    // Wheeled to the end, the rows there are read, then it settles again.
    let middle = page_middle(cx, &o, guide);
    for _ in 0..20 {
        wheel(cx, &o, middle, 20_000.0);
    }
    settle(cx, &o);
    assert!(find_in(cx, &o, guide, "Gen 36:8").is_some());
    assert!(
        reads(cx) > read,
        "no row scrolled into view was read ({read} reads)"
    );
    // The last row's preview is its result (the sample Bible has no Genesis 36), not the bar.
    assert!(
        find_in(cx, &o, guide, "Gen 36:8: — not in this Bible —").is_some(),
        "the last row's preview was not read"
    );
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the Guide kept asking for frames after {} reads",
        reads(cx)
    );
    let read = reads(cx);
    frames(cx, &o, 5);
    assert_eq!(reads(cx), read, "rows read again");
    close(cx, o);
}

/// A window this tall leaves a chooser's rows less room than they take.
const CHOOSER_HEIGHT: f32 = 300.0;

/// #507 review: the Factbook's chooser lists the Johns under egui's scroll bar (its
/// `ScrollArea`) in a short window.
#[gpui_kit::test]
fn the_factbook_chooser_has_eguis_scroll_bar(cx: &mut TestAppContext) {
    use obs_engine::testing::{johns, tipnr};
    let o = setup_with(
        cx,
        "factbook-chooser-bar",
        &[tipnr(), johns()],
        JobMode::Inline,
    );
    run(cx, &o, "layout.reset", json!({}));
    let out = run(
        cx,
        &o,
        "guide.factbook",
        json!({ "entity": "Abraham@Gen.11.26-1Pe", "split": true }),
    );
    let factbook = TabId(out["tab"].as_u64().unwrap());
    type_in_box(cx, &o, "Look up a name in Factbook", "John");
    until(cx, &o, "the chooser", |s| {
        find(s, "John (son of Zebedee)").is_some()
    });
    gpui_kit::VisualTestContext::from_window(o.handle, cx).simulate_resize(size(
        px(obs_ui_gpui::tokens::WINDOW_WIDTH),
        px(CHOOSER_HEIGHT),
    ));
    settle(cx, &o);
    support::scroll_bar::behaves_as_eguis(
        cx,
        o.handle,
        &format!("\"factbook-chooser-bar\", {}", factbook.0),
    );
    close(cx, o);
}

/// #507 review: the Topic Guide's chooser lists the topics "forgiveness" names under egui's
/// scroll bar (its `ScrollArea`) in a short window.
#[gpui_kit::test]
fn the_topic_chooser_has_eguis_scroll_bar(cx: &mut TestAppContext) {
    let set = [
        obs_engine::testing::topical_index("nave"),
        obs_engine::testing::topical_index("torrey"),
        obs_engine::testing::easton_topics(),
    ];
    let o = setup_with(cx, "topic-chooser-bar", &set, JobMode::Inline);
    let out = run(
        cx,
        &o,
        "guide.topic_guide",
        json!({ "topic": "Forgiveness", "split": true }),
    );
    let topic = TabId(out["tab"].as_u64().unwrap());
    type_in_box(cx, &o, "Look up a topic in Topic Guide", "forgiveness");
    until(cx, &o, "the chooser", |s| find(s, "Pardon").is_some());
    gpui_kit::VisualTestContext::from_window(o.handle, cx).simulate_resize(size(
        px(obs_ui_gpui::tokens::WINDOW_WIDTH),
        px(CHOOSER_HEIGHT),
    ));
    settle(cx, &o);
    support::scroll_bar::behaves_as_eguis(
        cx,
        o.handle,
        &format!("\"topic-chooser-bar\", {}", topic.0),
    );
    close(cx, o);
}

/// #504: a Guide's page has egui's scroll bar (the page's `ScrollArea`,
/// `ScrollStyle::floating()`): hidden until the pointer is over the page, thin over it, wide over
/// the bar, its handle dragged or the track pressed scrolling the Passage Guide's sections.
#[gpui_kit::test]
fn a_guides_page_has_eguis_scroll_bar(cx: &mut TestAppContext) {
    use obs_engine::testing::{greek_lexicon, kjv_john, tagnt_john_3_16};
    let (o, _bible, guide) = setup_words(
        cx,
        "pg-scroll-bar",
        &[kjv_john(), tagnt_john_3_16(), greek_lexicon()],
        "Jn 3:16",
        GuideSection::KeyWords,
    );
    until(cx, &o, "the Key words rows", |s| {
        find(s, "agapao").is_some()
    });
    settle(cx, &o);
    support::scroll_bar::behaves_as_eguis(cx, o.handle, &format!("\"guide-bar\", {}", guide.0));
    close(cx, o);
}

/// Resource text on the Guides' pages at the Default and then the Larger Interface size, once
/// everything has settled: the snippet whose text starts with `starts`, or with none the
/// shortest (a line).
fn snippet_at_both_sizes(cx: &mut TestAppContext, o: &Open, starts: Option<&str>) -> (f32, f32) {
    use obs_ui_gpui::reading::observed;
    let height = |cx: &mut TestAppContext| {
        settle(cx, o);
        match starts {
            None => support::shortest_snippet(),
            Some(starts) => (observed::snippets().iter())
                .zip(observed::snippet_bounds())
                .find(|(t, _)| t.starts_with(starts))
                .map(|(_, b)| f32::from(b.size.height))
                .unwrap_or_else(|| panic!("no snippet {starts:?}: {:?}", observed::snippets())),
        }
    };
    let before = height(cx);
    assert!(before > 0.5, "Resource text drawn: {before}");
    run(cx, o, "view.interface_size", json!({ "value": "larger" }));
    (before, height(cx))
}

/// New (#137: egui's `zoom_factor` draws the whole window's points larger, a Guide's Resource
/// text with them; `text_size_tests::interface_size_scales_the_chrome_survives_a_restart_and_text_keys_never_change_it`
/// checks the zoom): at Larger a Passage Guide's Commentary rows and the Cross-references'
/// one-line previews are laid out at the Text size times the zoom.
#[gpui_kit::test]
fn the_interface_size_scales_a_passage_guides_resource_text(cx: &mut TestAppContext) {
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let (o, _bible) = setup(cx, "pg-interface-size", true, JobMode::Inline);
    let guide = open_guide(cx, &o);
    until(cx, &o, "the Commentaries and Cross-references", |s| {
        find(s, "Alpha Commentary").is_some() && find(s, "John 11:25-26").is_some()
    });
    let (before, after) = snippet_at_both_sizes(cx, &o, None);
    support::near_scaled(after, before * zoom, "a line of the Guide's text");
    assert!(find_in(cx, &o, guide, "Alpha Commentary").is_some());
    close(cx, o);
}

/// New (#137, as above): at Larger the Exegetical Guide's Word by word draws each word and its
/// Lemma at the Text size times the zoom.
#[gpui_kit::test]
fn the_interface_size_scales_word_by_word(cx: &mut TestAppContext) {
    use obs_engine::testing::{greek_lexicon, kjv_john, tagnt_john_3_16};
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let (o, _bible, guide) = setup_exegetical(
        cx,
        "eg-interface-size",
        &[kjv_john(), tagnt_john_3_16(), greek_lexicon()],
        "Jn 3:16",
    );
    until(cx, &o, "the Word by word rows", |s| {
        find(s, "egapesen").is_some()
    });
    let (before, after) = snippet_at_both_sizes(cx, &o, None);
    support::near_scaled(after, before * zoom, "a word of Word by word");
    assert!(find_in(cx, &o, guide, "egapesen").is_some());
    close(cx, o);
}

/// New (#137, as above): at Larger the Topic Guide's Dictionary articles are laid out at the
/// Text size times the zoom (in their whole lines: as tall again times the zoom).
#[gpui_kit::test]
fn the_interface_size_scales_the_topic_guides_resource_text(cx: &mut TestAppContext) {
    use obs_engine::testing::bibles::{bible, v};
    use obs_engine::testing::{easton_topics, topical_index};
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let kjv = bible(
        "kjv",
        "KJV",
        &[(
            v(Book::Genesis, 33, 4),
            "And Esau ran to meet him, and embraced him, and fell on his neck, and kissed him: \
             and they wept.",
        )],
        None,
        &[],
    );
    let set = [kjv, topical_index("nave"), easton_topics()];
    let o = setup_with(cx, "topic-interface-size", &set, JobMode::Inline);
    bible_in_layout(cx, &o, "kjv", "Gen 33:4");
    let out = run(
        cx,
        &o,
        "guide.topic_guide",
        json!({ "topic": "Forgiveness", "split": true }),
    );
    let topic = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "Nave's subtopics", |s| {
        find(s, "Esau forgives Jacob").is_some()
    });
    let (before, after) = snippet_at_both_sizes(cx, &o, Some("One of the constituent parts"));
    support::near_scaled(after, before * zoom, "a Dictionary article's lines");
    assert!(find_in(cx, &o, topic, "Esau forgives Jacob").is_some());
    close(cx, o);
}

/// New (#137, as above): at Larger the Factbook's Dictionary articles are laid out at the Text
/// size times the zoom (in their whole lines: as tall again times the zoom).
#[gpui_kit::test]
fn the_interface_size_scales_the_factbooks_resource_text(cx: &mut TestAppContext) {
    use obs_engine::testing::{dictionary, kjv_genesis_12, tipnr};
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let set = [kjv_genesis_12(), tipnr(), dictionary("easton")];
    let o = setup_with(cx, "factbook-interface-size", &set, JobMode::Inline);
    let out = run(
        cx,
        &o,
        "guide.factbook",
        json!({ "entity": "Abraham@Gen.11.26-1Pe", "split": true }),
    );
    let factbook = TabId(out["tab"].as_u64().unwrap());
    until(cx, &o, "the Dictionary articles", |s| {
        find(s, "Easton: Abraham").is_some()
    });
    let (before, after) = snippet_at_both_sizes(cx, &o, Some("Father of a multitude"));
    support::near_scaled(after, before * zoom, "a Dictionary article's lines");
    assert_eq!(
        kind_of(cx, &o, factbook),
        Some(TabKind::Guide(Guide::Factbook))
    );
    close(cx, o);
}

/// #137 with #499: a larger Interface size makes every subtopic row taller (its Passage links
/// and their previews are drawn at the zoom), so the rows measured at the last size are
/// forgotten, and the first frame at the new one builds each row, in view or out, to measure
/// it, as a High contrast theme does.
#[gpui_kit::test]
fn a_larger_interface_size_remeasures_topic_rows_out_of_view(cx: &mut TestAppContext) {
    let (o, _, _) = long_topic_in_full(cx, "topic-interface-size");
    let rows = subtopic_rows(cx, &o, true, false);
    assert!(rows.len() < 60, "{rows:?}");
    cx.update(|cx| {
        let look = obs_ui_gpui::theme::look(cx);
        obs_ui_gpui::theme::set_look(
            obs_ui_gpui::theme::Look {
                zoom: obs_engine::InterfaceSize::Larger.zoom(),
                ..look
            },
            cx,
        );
    });
    assert_eq!(
        subtopic_rows(cx, &o, false, false),
        (0..60).collect::<Vec<_>>()
    );
    settle(cx, &o);
    assert!(subtopic_rows(cx, &o, true, false).len() < 60);
    close(cx, o);
}
