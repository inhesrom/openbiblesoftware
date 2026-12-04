//! The Guides' part of the egui `page_tone_tests.rs` (#306, #453): every kind of Guide is drawn
//! on the Page tone, as the Bible beside it is, so its Resource snippets sit on the page.
//! (`settings_shows_the_page_tone_in_effect` is in `settings.rs`; the reading surfaces' parts
//! of `every_reading_surface_follows_the_theme_with_page_tone_auto` beside their surfaces.)
//!
//! What a frame painted is read as the contrast audit reads it (`support::paint`): a headless
//! context with a real text system and a renderer that records each solid fill and glyph.

#![cfg(any(target_os = "linux", target_os = "macos"))]

use crate::support;

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, Bounds, Entity, HeadlessAppContext, Hsla};
use obs_engine::{Guide, TabId, TabKind};
use obs_reading::TonePalette;
use obs_ui_gpui::Shell;
use serde_json::{Value, json};
use support::Driver as _;
use support::paint::PaintedFrame;

pub(crate) struct Open {
    pub(crate) handle: AnyWindowHandle,
    pub(crate) shell: Entity<Shell>,
    _lab: support::Lab,
}

/// The egui `harness`: the Starter subset and the BSB's Genesis 1, with a topical index and
/// Easton's topics for the Topic Guide (the accessibility audit's launch), motion reduced.
pub(crate) fn launch(cx: &mut HeadlessAppContext, name: &str) -> Open {
    launch_with(cx, name, obs_ui_gpui::tokens::WINDOW_WIDTH, &[])
}

/// [`launch`] in a window `width` points wide, with `more` Resources in the library too.
pub(crate) fn launch_with(
    cx: &mut HeadlessAppContext,
    name: &str,
    width: f32,
    more: &[obs_model::Resource],
) -> Open {
    let (mut session, lab) = support::session(name);
    for r in [
        obs_engine::testing::topical_index("nave"),
        obs_engine::testing::easton_topics(),
    ]
    .iter()
    .chain(more)
    {
        support::add_resource(&mut session, &lab, r);
    }
    session.appearance.reduce_motion = true;
    let (handle, shell) = cx.update(|cx| {
        let bounds = Bounds {
            origin: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            size: gpui_kit::size(
                gpui_kit::px(width),
                gpui_kit::px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        options.show = false;
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    // As the egui harness launches: no First-run tour, and no Home over the Tabs.
    cx.update(|cx| {
        shell.update(cx, |s, _| {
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
    let o = Open {
        handle,
        shell,
        _lab: lab,
    };
    settle(cx, &o);
    o
}

pub(crate) fn close(cx: &mut HeadlessAppContext, o: Open) {
    let Open {
        handle,
        shell,
        _lab,
    } = o;
    drop(shell);
    cx.update_window(handle, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
}

pub(crate) fn run(cx: &mut HeadlessAppContext, o: &Open, id: &str, params: Value) -> Option<Value> {
    let out = cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            cx.notify();
            s.run(id, &params)
        })
    });
    settle(cx, o);
    out
}

/// Run the engine's jobs and draw until the window asks for no more frames: the Guide's
/// sections are in and its Resource snippets laid out by the layout workers (the egui
/// `settle`).
pub(crate) fn settle(cx: &mut HeadlessAppContext, o: &Open) {
    for _ in 0..600 {
        let ran = cx.update(|cx| o.shell.read(cx).session().jobs().pump(16));
        cx.update_window(o.handle, |_, w, cx| w.frame(cx)).unwrap();
        cx.run_until_parked();
        let asked = cx
            .update_window(o.handle, |_, w, cx| w.simulate_next_frame(cx))
            .unwrap();
        if asked == 0 && ran == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("never settled");
}

/// What the window painted in a frame drawn now.
pub(crate) fn painted(cx: &mut HeadlessAppContext, o: &Open) -> PaintedFrame {
    cx.update_window(o.handle, |_, w, cx| w.frame(cx)).unwrap();
    cx.capture_screenshot(o.handle)
        .expect("the recording renderer");
    support::paint::last_frame()
}

/// Open `guide` in a Panel of its own, as the accessibility audit opens each kind of Guide
/// (the egui `open_guide`); the Panel's bounds as the dock laid it out.
pub(crate) fn open_guide(cx: &mut HeadlessAppContext, o: &Open, guide: Guide) -> Bounds<f32> {
    let (command, mut params) = match guide {
        Guide::PassageGuide => ("guide.passage_guide", json!({ "passage": "Jn 3:16" })),
        Guide::ExegeticalGuide => ("guide.exegetical_guide", json!({ "passage": "Lk 1:30" })),
        Guide::WordStudy => ("guide.word_study", json!({ "strongs": "G26" })),
        Guide::Factbook => ("guide.factbook", json!({ "name": "John" })),
        Guide::TopicGuide => ("guide.topic_guide", json!({ "topic": "Forgiveness" })),
    };
    params["split"] = json!(true);
    run(cx, o, command, params);
    cx.update(|cx| {
        let s = o.shell.read(cx);
        let tab = s.session().workspace.focused().expect("the Guide's Tab");
        let panel = s.session().workspace.panel_of(tab).expect("its Panel");
        let b = s.panel_motion().drawn(panel).expect("its Panel drawn");
        Bounds::new(
            gpui_kit::point(f32::from(b.origin.x), f32::from(b.origin.y)),
            gpui_kit::size(f32::from(b.size.width), f32::from(b.size.height)),
        )
    })
}

fn hsla(c: obs_engine::Rgb) -> Hsla {
    obs_ui_gpui::tokens::rgba(c).into()
}

/// Whether `inner` is inside `outer` (to a hundredth of a point).
fn inside(outer: &Bounds<f32>, inner: &Bounds<f32>) -> bool {
    const SLACK: f32 = 0.01;
    inner.left() >= outer.left() - SLACK
        && inner.top() >= outer.top() - SLACK
        && inner.right() <= outer.right() + SLACK
        && inner.bottom() <= outer.bottom() + SLACK
}

/// The largest solid fill painted inside `region` (a Tab's page), and its colour (the egui
/// `page_in`).
pub(crate) fn page_in(frame: &PaintedFrame, region: &Bounds<f32>) -> (Bounds<f32>, Hsla) {
    (frame.fills.iter())
        .filter(|f| inside(region, &f.bounds))
        .max_by(|a, b| {
            let area = |f: &Bounds<f32>| f.size.width * f.size.height;
            area(&a.bounds).total_cmp(&area(&b.bounds))
        })
        .map(|f| (f.bounds, f.color))
        .expect("a page is drawn")
}

/// The colours of the solid fills whose middle is in `region` (the egui `fills_in`).
fn fills_in(frame: &PaintedFrame, region: &Bounds<f32>) -> Vec<Hsla> {
    (frame.fills.iter())
        .filter(|f| region.contains(&f.bounds.center()))
        .map(|f| f.color)
        .collect()
}

/// The colours of the glyphs whose middle is in `region` (the egui `inks_in`).
fn inks_in(frame: &PaintedFrame, region: &Bounds<f32>) -> Vec<Hsla> {
    (frame.glyphs.iter())
        .filter(|g| region.contains(&g.bounds.center()))
        .map(|g| g.color)
        .collect()
}

/// Acceptance (#306): every kind of Guide is drawn on the Page tone, as the Bible beside it
/// is, so its Resource snippets (Commentary excerpts, cross-reference previews, the
/// Exegetical Guide's words and lemmas) sit on the page instead of on slabs of the Dark page
/// over the chrome's field. Checked in Light (Paper) and Dark (Dark) with Page tone Auto, and
/// with Sepia chosen in Light.
#[test]
fn every_guide_is_on_the_page_tone_its_snippets_are_on() {
    let mut cx = support::paint::context();
    let o = launch(&mut cx, "page-tone-guides");
    for guide in Guide::ALL {
        for (theme, tone, palette) in [
            ("light", "auto", TonePalette::PAPER),
            ("dark", "auto", TonePalette::DARK),
            ("light", "sepia", TonePalette::SEPIA),
        ] {
            run(&mut cx, &o, "view.theme", json!({ "value": theme }));
            run(&mut cx, &o, "view.page_tone", json!({ "value": tone }));
            run(&mut cx, &o, "layout.reset", json!({}));
            let panel = open_guide(&mut cx, &o, guide);
            let frame = painted(&mut cx, &o);
            let surface = format!("{} ({theme}, {tone})", guide.title());
            let (page, fill) = page_in(&frame, &panel);
            assert_eq!(fill, hsla(palette.page), "{surface}: the Guide's page");
            // The snippets' pages are the Guide's: no other tone's page shows on it. (The
            // light chrome's labels share Paper's ink, so inks are not compared.)
            let fills = fills_in(&frame, &page);
            for other in [TonePalette::PAPER, TonePalette::SEPIA, TonePalette::DARK] {
                assert!(
                    other.tone == palette.tone || !fills.contains(&hsla(other.page)),
                    "{surface}: a {:?} page on the Guide",
                    other.tone
                );
            }
            // The Passage Guide's Commentary excerpt and cross-reference previews, the
            // Exegetical Guide's words and lemmas.
            if matches!(guide, Guide::PassageGuide | Guide::ExegeticalGuide) {
                assert!(
                    inks_in(&frame, &page).contains(&hsla(palette.ink)),
                    "{surface}: ink"
                );
            }
        }
    }
    close(&mut cx, o);
}
