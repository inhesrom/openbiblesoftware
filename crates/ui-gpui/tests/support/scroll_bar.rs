//! A page's scroll bar as egui's `ScrollArea` draws it (#504), checked the same way on every
//! page that has one: what `obs_ui_gpui::scroll_bar::observed` says the last frame drew.

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext, point, px,
};
use obs_ui_gpui::scroll_bar::observed::{self, Bar};

use super::Driver as _;

/// Draw a frame and read the bar whose element id names `name`.
fn bar(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str) -> Bar {
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.frame(cx))
        .unwrap();
    observed::bar(name).unwrap_or_else(|| panic!("no scroll bar {name}"))
}

fn pointer_to(cx: &mut TestAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    cx.update_window(handle, |_, window, cx| window.pointer_move(at, cx))
        .unwrap();
}

/// Press at `from`, move the button held to `to` in steps, and let go there.
fn press_drag(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    from: Point<Pixels>,
    to: Point<Pixels>,
) {
    cx.update_window(handle, |_, window, cx| {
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
        for k in 1..=4 {
            let t = k as f32 / 4.0;
            window.dispatch_event(
                MouseMoveEvent {
                    position: point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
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
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.51
}

fn handle_of(b: &Bar) -> Bounds<Pixels> {
    b.handle.expect("the handle is drawn")
}

/// egui's `ScrollStyle::floating()` on the page whose bar's element id names `name`, its
/// content taller than it, at the default Interface size, motion reduced:
/// - hidden while the pointer is away from the page;
/// - over the page, a 2-point bar at the right edge, the handle at 60 % in ink, the track 40 %;
/// - over the bar's 10-point strip, 10 points wide, the handle opaque, the track 70 %;
/// - the handle dragged follows the pointer, held where it was pressed, and scrolls the page;
/// - a press on the track beside the handle puts the handle's middle there at once;
/// - no frame asked for once the pointer has gone;
/// - with motion, the handle at 60 % at once going from the bar back onto the page, and
///   fading in from nothing going onto the page from a bar the pointer came to from outside.
pub fn behaves_as_eguis(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str) {
    // Only what this window draws from here on.
    observed::clear();
    pointer_to(cx, handle, point(px(1.0), px(1.0)));
    let away = bar(cx, handle, name);
    let strip = away.strip.expect("the content is taller than the page");
    assert!(!away.visible(), "shown with the pointer away: {away:?}");
    let view = away.view;
    assert!(
        close(f32::from(strip.right()), f32::from(view.right()))
            && close(f32::from(strip.size.width), 10.0),
        "the strip is the page's right 10 points: {strip:?} {view:?}"
    );

    // Over the page: thin.
    pointer_to(
        cx,
        handle,
        point(view.center().x - px(40.0), view.center().y),
    );
    let over = bar(cx, handle, name);
    assert!(over.visible(), "{over:?}");
    assert!(close(over.width(), 2.0), "thin: {over:?}");
    let ink: gpui_kit::Hsla = obs_ui_gpui::tokens::rgba(obs_ui_gpui::tokens::LIGHT.ink).into();
    let h = over.handle_color.unwrap();
    assert!(
        (h.a - 0.6).abs() < 0.01 && (h.l - ink.l).abs() < 0.01,
        "the handle in ink at 60 %: {h:?}"
    );
    assert!((over.track_color.unwrap().a - 0.4).abs() < 0.01);
    let first = handle_of(&over);
    assert!(close(f32::from(first.right()), f32::from(view.right())));

    // Over the bar: wide.
    let on_handle = point(strip.center().x, first.center().y);
    pointer_to(cx, handle, on_handle);
    let wide = bar(cx, handle, name);
    assert!(close(wide.width(), 10.0), "wide: {wide:?}");
    assert!((wide.handle_color.unwrap().a - 1.0).abs() < 0.01);
    assert!((wide.track_color.unwrap().a - 0.7).abs() < 0.01);

    // The handle dragged down, held where it was pressed.
    let room = f32::from(view.bottom() - first.bottom());
    let dy = (room / 2.0).min(60.0);
    assert!(dy > 4.0, "room to drag: {room}");
    press_drag(
        cx,
        handle,
        on_handle,
        point(on_handle.x, on_handle.y + px(dy)),
    );
    let dragged = bar(cx, handle, name);
    let moved = handle_of(&dragged);
    assert!(
        close(f32::from(moved.top() - first.top()), dy),
        "the handle followed the pointer: {first:?} -> {moved:?}"
    );

    // A press on the track below the handle puts its middle there.
    let below = (f32::from(moved.bottom()) + f32::from(view.bottom())) / 2.0;
    let target = below.min(f32::from(view.bottom()) - f32::from(moved.size.height) / 2.0);
    let at = point(strip.center().x, px(below));
    press_drag(cx, handle, at, at);
    let jumped = handle_of(&bar(cx, handle, name));
    assert!(
        (f32::from(jumped.center().y) - target).abs() < 1.0,
        "the handle's middle at the press: {jumped:?}, {target}"
    );

    // Back to the top, dragged past it.
    let grab = jumped.center();
    press_drag(
        cx,
        handle,
        point(strip.center().x, grab.y),
        point(strip.center().x, view.top() - px(200.0)),
    );
    let top = handle_of(&bar(cx, handle, name));
    assert!(
        close(f32::from(top.top()), f32::from(view.top())),
        "{top:?} {view:?}"
    );

    // Away again: hidden, and no frame asked for (motion reduced, nothing eases).
    pointer_to(cx, handle, point(px(1.0), px(1.0)));
    assert!(!bar(cx, handle, name).visible());
    let idle = (0..400).any(|_| {
        cx.run_until_parked();
        let asked = cx
            .update_window(handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        cx.run_until_parked();
        asked == 0
    });
    assert!(idle, "the window kept asking for frames");

    page_hover_stays_over_the_bar(cx, handle, name);
}

/// Frames a sixtieth of a second apart, for `seconds`, and the bar the last one drew.
fn eased_frames(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str, seconds: f32) -> Bar {
    let frame = std::time::Duration::from_secs_f32(1.0 / 60.0);
    for _ in 0..(seconds * 60.0).ceil() as usize {
        cx.executor().advance_clock(frame);
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
    }
    bar(cx, handle, name)
}

/// With motion (egui's `is_hovering_outer_rect` is where the pointer is, so the bar's strip is
/// over the page too, and egui does not ease the page's opacity while the bar is hovered): the
/// pointer going from the page onto the bar and back finds the handle at the page's 60 % at
/// once, not fading in again from nothing.
fn page_hover_stays_over_the_bar(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str) {
    use gpui_kit::base::{ReduceMotionPreference, set_reduce_motion_preference};
    cx.update(|cx| {
        cx.set_reduce_motion(false);
        set_reduce_motion_preference(ReduceMotionPreference::System, cx);
    });
    assert!(!cx.update(|cx| cx.reduce_motion()));
    let away = bar(cx, handle, name);
    let (view, strip) = (
        away.view,
        away.strip.expect("the content is taller than the page"),
    );
    let on_page = point(view.center().x - px(40.0), view.center().y);
    pointer_to(cx, handle, on_page);
    let over = eased_frames(cx, handle, name, 0.5);
    let alpha = |b: &Bar| b.handle_color.map_or(0.0, |c| c.a);
    assert!(
        (alpha(&over) - 0.6).abs() < 0.01,
        "eased in over the page: {over:?}"
    );
    pointer_to(cx, handle, point(strip.center().x, view.center().y));
    let wide = eased_frames(cx, handle, name, 0.5);
    assert!(
        close(wide.width(), 10.0) && (alpha(&wide) - 1.0).abs() < 0.01,
        "{wide:?}"
    );
    pointer_to(cx, handle, on_page);
    let back = eased_frames(cx, handle, name, 1.0 / 60.0);
    assert!(
        (alpha(&back) - 0.6).abs() < 0.02,
        "back over the page from the bar, the handle at 60 % at once: {back:?}"
    );
    page_hover_waits_while_over_the_bar(cx, handle, name);
    cx.update(|cx| set_reduce_motion_preference(ReduceMotionPreference::Reduce, cx));
}

/// #508 review, motion on: the pointer coming onto the bar's strip straight from outside the
/// page and then onto the page finds the handle fading in from nothing, one frame on: egui
/// does not ease the page's opacity while the bar is hovered (held, not stepped), and its
/// first step after that moves one frame's time, not the time the bar was hovered.
fn page_hover_waits_while_over_the_bar(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    name: &str,
) {
    let alpha = |b: &Bar| b.handle_color.map_or(0.0, |c| c.a);
    pointer_to(cx, handle, point(px(1.0), px(1.0)));
    let away = eased_frames(cx, handle, name, 0.5);
    assert!(!away.visible(), "faded out away from the page: {away:?}");
    let (view, strip) = (
        away.view,
        away.strip.expect("the content is taller than the page"),
    );
    pointer_to(cx, handle, point(strip.center().x, view.center().y));
    let wide = eased_frames(cx, handle, name, 0.5);
    assert!(
        close(wide.width(), 10.0) && (alpha(&wide) - 1.0).abs() < 0.01,
        "over the bar from outside the page: {wide:?}"
    );
    pointer_to(
        cx,
        handle,
        point(view.center().x - px(40.0), view.center().y),
    );
    // The frame the pointer moved in: one frame (1/60 s of 0.12 s) of the fade in.
    let next = bar(cx, handle, name);
    let a = alpha(&next);
    assert!(
        a > 0.15 && a < 0.3,
        "onto the page from the bar, one frame of the fade in from nothing: {next:?}"
    );
}
