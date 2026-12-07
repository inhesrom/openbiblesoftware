//! Timing for the headless bench's selected feature body. Compiled only for bench builds.

use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};
use obs_engine::TabId;

/// Synchronous work in the selected body, grouped by GPUI lifecycle callback.
/// Does not include the window's layout solver between callbacks.
#[derive(Clone, Copy, Default)]
pub struct BodyTiming {
    pub build: Duration,
    pub request_layout: Duration,
    pub prepaint: Duration,
    pub paint: Duration,
}

impl BodyTiming {
    pub fn total(self) -> Duration {
        self.build + self.request_layout + self.prepaint + self.paint
    }
}

#[derive(Clone, Copy)]
struct Sample {
    tab: TabId,
    slowdown: Duration,
    elapsed: BodyTiming,
    painted: bool,
}

thread_local! {
    static SAMPLE: Cell<Option<Sample>> = const { Cell::new(None) };
}

/// Select the Tab timed in the next frame, and optionally seed extra synchronous work.
pub fn begin_frame(tab: TabId, slowdown: Duration) {
    SAMPLE.set(Some(Sample {
        tab,
        slowdown,
        elapsed: BodyTiming::default(),
        painted: false,
    }));
}

/// Return synchronous work for the selected body, or `None` if no paint reached it.
pub fn finish_frame() -> Option<BodyTiming> {
    SAMPLE
        .take()
        .and_then(|sample| sample.painted.then_some(sample.elapsed))
}

pub(crate) fn start_body(tab: TabId) -> Option<Instant> {
    SAMPLE
        .get()
        .filter(|s| s.tab == tab)
        .map(|_| Instant::now())
}

pub(crate) fn wrap_body(tab: TabId, started: Option<Instant>, inner: AnyElement) -> AnyElement {
    let Some(started) = started else { return inner };
    record(tab, |sample| sample.elapsed.build += started.elapsed());
    TimedBody { tab, inner }.into_any()
}

fn record(tab: TabId, f: impl FnOnce(&mut Sample)) {
    if let Some(mut sample) = SAMPLE.get().filter(|sample| sample.tab == tab) {
        f(&mut sample);
        SAMPLE.set(Some(sample));
    }
}

// Transparent wrapper: return the child's layout ID and preserve its element path.
struct TimedBody {
    tab: TabId,
    inner: AnyElement,
}

impl IntoElement for TimedBody {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for TimedBody {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let started = Instant::now();
        if let Some(mut sample) = SAMPLE.get().filter(|sample| sample.tab == self.tab) {
            // A frame may request the same body's layout more than once. Seed only once.
            let slowdown = std::mem::take(&mut sample.slowdown);
            if !slowdown.is_zero() {
                SAMPLE.set(Some(sample));
                std::thread::sleep(slowdown);
            }
        }
        let layout = self.inner.request_layout(window, cx);
        record(self.tab, |sample| {
            sample.elapsed.request_layout += started.elapsed()
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let started = Instant::now();
        let _ = self.inner.prepaint(window, cx);
        record(self.tab, |sample| {
            sample.elapsed.prepaint += started.elapsed()
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let started = Instant::now();
        self.inner.paint(window, cx);
        record(self.tab, |sample| {
            sample.elapsed.paint += started.elapsed();
            sample.painted = true;
        });
    }
}
