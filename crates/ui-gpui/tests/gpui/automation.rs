//! The automation's step runner on a window (#400): the egui `tests.rs`'
//! `automation_steps_wait_for_what_they_need_then_click_a_button_by_its_label`, with the
//! element snapshots the GPUI app's `OBS_STEPS` reads and the pointer events it sends.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::TestTextExt as _;
use gpui_kit::{
    AppContext, Bounds, Context, InputEvent as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Point, Render, Styled, TestAppContext, Window,
    WindowBounds, WindowOptions, div, px, size,
};
use obs_ui_gpui::automation::{InputEvent, Steps, WindowScreen};
use obs_ui_gpui::components as c;
use obs_ui_gpui::theme;

/// "Not yet", then from frame 4 "Ready to go" and a Go button that notes the frame it was
/// clicked in (the frame whose input is being sent).
struct Board {
    frame: u32,
    now: Rc<Cell<u32>>,
    clicked: Rc<RefCell<Vec<u32>>>,
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().child("Not yet").test_text("Not yet"));
        if self.frame >= 4 {
            let (clicked, now) = (self.clicked.clone(), self.now.clone());
            root = root
                .child(div().child("Ready to go").test_text("Ready to go"))
                .child(
                    div().w(px(120.0)).child(
                        c::button("go", "Go", &look)
                            .on_click(move |_, _, _| clicked.borrow_mut().push(now.get())),
                    ),
                );
        }
        root
    }
}

#[gpui_kit::test]
fn automation_steps_wait_for_what_they_need_then_click_a_button_by_its_label(
    cx: &mut TestAppContext,
) {
    let go = std::env::temp_dir().join(format!("obs-gpui-steps-go-{}", std::process::id()));
    let _ = std::fs::remove_file(&go);
    let json = serde_json::json!([
        { "when": "Ready", "shot": "ready.ppm" },
        { "when": "Never shown", "shot": "never.ppm", "skip_if": "Ready" },
        { "click": "Go", "after_file": go },
    ])
    .to_string();
    let mut steps = Steps::parse(&json).unwrap();
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let now_frame = Rc::new(Cell::new(0));
    let (handle, board) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(400.), px(300.)),
        };
        let (clicked, now) = (clicked.clone(), now_frame.clone());
        let window = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            move |_, cx| {
                cx.new(|_| Board {
                    frame: 0,
                    now,
                    clicked,
                })
            },
        )
        .unwrap();
        (window.0, window.1)
    });
    let start = Instant::now();
    let mut queue: Vec<(u32, InputEvent)> = Vec::new();
    let mut shots = Vec::new();
    let mut held = None;
    for frame in 1..=20u32 {
        if frame == 8 {
            std::fs::write(&go, b"").unwrap();
        }
        now_frame.set(frame);
        cx.update_window(handle, |_, window, cx| {
            // The input due before this frame, as the app sends it.
            for (_, event) in queue.iter().filter(|(at, _)| *at == frame) {
                let input = match event.clone() {
                    InputEvent::PointerMoved(position) => MouseMoveEvent {
                        position,
                        pressed_button: held,
                        modifiers: Default::default(),
                    }
                    .to_platform_input(),
                    InputEvent::PointerButton {
                        pos,
                        button,
                        pressed: true,
                        modifiers,
                    } => {
                        held = Some(button);
                        MouseDownEvent {
                            button,
                            position: pos,
                            modifiers,
                            click_count: 1,
                            first_mouse: false,
                        }
                        .to_platform_input()
                    }
                    InputEvent::PointerButton {
                        pos,
                        button,
                        modifiers,
                        ..
                    } => {
                        held = None;
                        MouseUpEvent {
                            button,
                            position: pos,
                            modifiers,
                            click_count: 1,
                        }
                        .to_platform_input()
                    }
                    other => panic!("a step queued {other:?}"),
                };
                window.dispatch_event(input, cx);
            }
            board.update(cx, |b, _| b.frame = frame);
            window.refresh();
            window.draw(cx).clear(cx);
            let now = start + Duration::from_millis(250) * frame;
            if let Some(shot) = steps.run_due(&WindowScreen(window), frame, now, &mut queue) {
                shots.push((frame, shot));
            }
        })
        .unwrap();
    }
    let _ = std::fs::remove_file(&go);
    // The shot waits for its text (shown from frame 4, settled for three frames and at least
    // `SETTLE_SECS`); a step whose moment has passed is dropped; the click waits for its
    // go-ahead file (frame 8, settled by 10), then is a real pointer move, press and release
    // at the button.
    assert_eq!(shots, [(6, PathBuf::from("ready.ppm"))]);
    assert_eq!(*clicked.borrow(), [13]);
    assert!(steps.is_empty());
    assert!(matches!(queue[0], (11, InputEvent::PointerMoved(_))));
    assert!(matches!(
        queue[1],
        (
            12,
            InputEvent::PointerButton {
                button: MouseButton::Left,
                pressed: true,
                ..
            }
        )
    ));
}
