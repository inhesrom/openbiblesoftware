//! The windowed bench's GPUI driver (#384, `obs_ui_gpui::windowed_bench`) on GPUI's test
//! platform: the Shell opens the Bibles side by side in Link set A, the script waits until
//! every Panel shows its text, scrolls the leader and jumps it, and the followers' settling is
//! seen frame by frame, as `openbible --bench-windowed --ui gpui` times them on a display.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{AppContext as _, TestAppContext};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::windowed_bench::{BenchFrame, WindowedBench, start};

/// What the script saw.
#[derive(Default)]
struct Seen {
    frames: usize,
    ready_at: Option<usize>,
    painted_after_start: usize,
    /// The most the panes laid out on the UI thread in one frame, all together.
    most_ui_layout: Duration,
    /// The most glyphs the panes painted in one frame, all together.
    most_glyphs: usize,
    window_size: Option<(f32, f32)>,
    scrolled_from: Option<Option<Verse>>,
    scrolled_to: Option<Option<Verse>>,
    jumped_at: Option<usize>,
    follow_frames: Option<usize>,
    landed: Vec<Option<Verse>>,
    done: bool,
}

#[gpui_kit::test]
fn the_windowed_bench_scrolls_and_jumps_the_leader_and_times_its_followers(
    cx: &mut TestAppContext,
) {
    let (mut session, lab) = support::session("windowed-bench");
    for r in [
        support::numbered_bible("test-bible", "Test Bible", "TB", false),
        support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
    ] {
        support::add_resource(&mut session, &lab, &r);
    }
    session.appearance.reduce_motion = true;
    let seen = Rc::new(RefCell::new(Seen::default()));
    let script = {
        let seen = seen.clone();
        Box::new(move |f: &mut BenchFrame<'_>| {
            let mut s = seen.borrow_mut();
            s.frames += 1;
            let k = s.frames;
            if f.last_painted.is_some_and(|p| p <= f.started) {
                s.painted_after_start += 1;
            }
            s.most_ui_layout = s.most_ui_layout.max(f.last_ui_layout);
            s.most_glyphs = s.most_glyphs.max(f.last_glyphs);
            s.window_size = Some(f.window_size);
            let Some(ready) = s.ready_at else {
                if f.ready() {
                    s.ready_at = Some(k);
                    s.scrolled_from = Some(f.locations()[0]);
                }
                return k < 300;
            };
            match k - ready {
                // Scrolled 10 frames, 40 points a frame.
                0..10 => f.scroll(40.0),
                10 => {
                    s.scrolled_to = Some(f.locations()[0]);
                    assert!(f.jump("Gen 32:10"), "tab.go went nowhere");
                    s.jumped_at = Some(k);
                }
                _ => {
                    let jumped = s.jumped_at.unwrap();
                    if s.follow_frames.is_none() && f.followers_settled() {
                        // Read at a frame's start: what the frame before drew.
                        s.follow_frames = Some(k - 1 - jumped);
                        s.landed = f.locations();
                        s.done = true;
                        return false;
                    }
                }
            }
            k < 300
        })
    };
    let handle = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        start(
            WindowedBench {
                session,
                bibles: vec!["test-bible".into(), "heb-num".into()],
                size: (1400.0, 900.0),
            },
            script,
            cx,
        )
        .unwrap()
    });
    for _ in 0..300 {
        cx.update_window(handle, |_, window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        })
        .unwrap();
        cx.run_until_parked();
        if seen.borrow().done {
            break;
        }
        // A frame's time at 120 Hz for the layout workers.
        std::thread::sleep(Duration::from_millis(8));
    }
    let s = seen.borrow();
    assert!(s.ready_at.is_some(), "the Panels never showed their text");
    assert!(s.painted_after_start > 0, "no frame's paint end was told");
    assert!(
        s.most_ui_layout > Duration::ZERO,
        "no frame's UI-thread layout was told"
    );
    assert!(
        s.most_glyphs > 100,
        "{} glyphs a frame at most",
        s.most_glyphs
    );
    assert_eq!(s.window_size, Some((1400.0, 900.0)));
    assert_ne!(s.scrolled_from, s.scrolled_to, "the leader did not scroll");
    let follow = s.follow_frames.expect("the followers never settled");
    assert!(follow <= 3, "the followers took {follow} frames (#19: 3)");
    let ge = |c, v| Some(Verse::new(Book::Genesis, c, v));
    assert_eq!(s.landed, [ge(32, 10), ge(32, 11)]);
    drop(s);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}
