//! Real-window Library filter and wheel workload for the scale probe.

use std::time::{Duration, Instant};

use gpui_kit::{
    App, Bounds, Entity, InputEvent as _, Keystroke, MouseMoveEvent, Pixels, ScrollDelta,
    ScrollEvent, Window, point, px,
};
use obs_engine::{LibraryFilter, TabId, TabKind};

use crate::Shell;
use crate::library::LibraryPaintProbe;

#[derive(Clone, Copy)]
pub(super) enum ListTarget {
    Library,
    GetResources,
}

impl ListTarget {
    fn label(self) -> &'static str {
        match self {
            Self::Library => "Library",
            Self::GetResources => "Get Resources",
        }
    }
}

const DOWN_STEPS: usize = 120;
const UP_STEPS: usize = DOWN_STEPS / 2;

#[derive(Debug, Clone, Copy)]
pub struct LibraryReport {
    pub filter_max: Duration,
    pub filter_p50: Duration,
    pub wheel_steps: usize,
    pub wheel_elapsed: Duration,
}

struct WheelStep {
    at: Instant,
    rendered_before: Pixels,
    live_before: Pixels,
    live_after: Pixels,
    propagated: bool,
    reached_list: Option<bool>,
    immediate_hit_map: Option<[[bool; 3]; 3]>,
}

pub(super) struct LibraryRun {
    tab: TabId,
    target: ListTarget,
    paint: LibraryPaintProbe,
    query: String,
    counts: Vec<usize>,
    key: usize,
    typed_at: Option<Instant>,
    timings: Vec<Duration>,
    wheel_steps: usize,
    leg_steps: usize,
    going_up: bool,
    last_wheel: Option<WheelStep>,
    wheel_started: Option<Instant>,
    first_row: Option<String>,
}

impl LibraryRun {
    pub(super) fn start(
        shell: &Entity<Shell>,
        query: String,
        target: ListTarget,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self, String> {
        if query.is_empty() || !query.bytes().all(|b| b.is_ascii_lowercase()) {
            return Err("scale Library query must be lowercase ASCII".into());
        }
        let session = shell.read(cx).session();
        let kind = match target {
            ListTarget::Library => TabKind::Library,
            ListTarget::GetResources => TabKind::GetBibles,
        };
        let tab = session
            .workspace
            .tabs()
            .find(|t| t.kind == kind)
            .ok_or_else(|| format!("no scale {} Tab", target.label()))?
            .id;
        let counts = (0..=query.len())
            .map(|i| {
                let prefix = &query[..i];
                match target {
                    ListTarget::Library => {
                        let filter = LibraryFilter {
                            text: prefix.to_owned(),
                            ..Default::default()
                        };
                        session
                            .library
                            .entries()
                            .iter()
                            .filter(|entry| filter.matches(&entry.manifest))
                            .count()
                    }
                    ListTarget::GetResources => session
                        .get_bibles
                        .all_listings(
                            prefix,
                            None,
                            obs_engine::get_bibles::ResourceFilter::All,
                            obs_engine::LicenceFilter::All,
                        )
                        .len(),
                }
            })
            .collect::<Vec<_>>();
        if counts.last() == counts.first() {
            return Err(format!(
                "scale {} query does not narrow this fixture",
                target.label()
            ));
        }
        let paint = LibraryPaintProbe::default();
        observe(shell, tab, target, Some(paint.clone()), cx)?;
        shell.update(cx, |s, cx| {
            s.session_mut().workspace.focus(tab);
            s.apply_effects(window, cx);
            cx.notify();
        });
        Ok(Self {
            tab,
            target,
            paint,
            query,
            counts,
            key: 0,
            typed_at: None,
            timings: Vec::new(),
            wheel_steps: 0,
            leg_steps: 0,
            going_up: false,
            last_wheel: None,
            wheel_started: None,
            first_row: None,
        })
    }

    pub(super) fn step(
        &mut self,
        shell: &Entity<Shell>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Option<LibraryReport>, String> {
        let paint = self.paint.borrow_mut().take();
        let Some(paint) = paint else { return Ok(None) };
        let n = self.query.len();
        let prefix = self.key.min(2 * n - self.key);
        if paint.filter != self.query[..prefix] || paint.matching_rows != self.counts[prefix] {
            return Ok(None);
        }
        if (self.key < 2 * n || self.typed_at.is_some())
            && let Some(results_top) = paint.reveal_results
        {
            if self.key == 0 {
                // Start the catalog workload at All Resources. Featured rows alone
                // cannot show whether the user's filter took effect.
                let to = -results_top.min(paint.max_scroll);
                let delta = to - paint.scroll_offset;
                if delta != px(0.0) {
                    wheel(window, cx, self.target, paint.bounds, f32::from(delta));
                }
            }
            return Ok(None);
        }
        if let Some(typed) = self.typed_at {
            let Some(elapsed) = paint.at.checked_duration_since(typed) else {
                return Ok(None);
            };
            self.timings.push(elapsed);
            self.typed_at = None;
        }
        if self.key < 2 * n {
            if self.key == 0 {
                match self.target {
                    ListTarget::Library => {
                        let view = shell
                            .read(cx)
                            .tab_view(self.tab)
                            .cloned()
                            .ok_or("scale Library header is missing")?;
                        view.update(cx, |view, cx| view.focus_header_box(window, cx));
                    }
                    ListTarget::GetResources => {
                        let view = shell
                            .read(cx)
                            .get_resources()
                            .cloned()
                            .ok_or("scale Get Resources view is missing")?;
                        view.update(cx, |view, cx| view.focus_search(window, cx));
                    }
                }
            }
            let key = if self.key < n {
                let char = self.query[self.key..self.key + 1].to_owned();
                Keystroke {
                    key: char.clone(),
                    key_char: Some(char),
                    ..Default::default()
                }
            } else {
                Keystroke {
                    key: "backspace".into(),
                    ..Default::default()
                }
            };
            self.key += 1;
            self.typed_at = Some(Instant::now());
            window.dispatch_keystroke(key, cx);
            return Ok(None);
        }
        if let Some(step) = &self.last_wheel {
            if paint.at < step.at {
                return Ok(None);
            }
            let moved = if self.going_up {
                paint.rendered_offset > step.rendered_before
            } else {
                paint.rendered_offset < step.rendered_before
            };
            if !moved {
                if step.at.elapsed() < Duration::from_millis(500) {
                    return Ok(None);
                }
                let hit_map = paint.wheel_reached_list.as_ref().map(|reached| {
                    // Check routing at points inside the list without moving it. Run only
                    // after a failed sample; these events are never counted in timings.
                    [0.1, 0.35, 0.6, 0.85].map(|y| {
                        [0.1, 0.5, 0.9].map(|x| {
                            reached.set(false);
                            window.dispatch_event(
                                ScrollEvent {
                                    position: point(
                                        paint.bounds.left() + paint.bounds.size.width * x,
                                        paint.bounds.top() + paint.bounds.size.height * y,
                                    ),
                                    delta: ScrollDelta::Pixels(point(px(0.0), px(0.0))),
                                    touch_phase: gpui_kit::TouchPhase::Moved,
                                    ..Default::default()
                                }
                                .to_platform_input(),
                                cx,
                            );
                            reached.get()
                        })
                    })
                });
                return Err(format!(
                    "scale {} wheel step {} {} did not move: direct {:?} → {:?}, painted {:?} → {:?}, live {:?}, max {:?}, bounds {:?}, propagated={}, reached list={:?}, immediate hit map={:?}, delayed list hit map={hit_map:?}",
                    self.target.label(),
                    self.wheel_steps,
                    if self.going_up { "up" } else { "down" },
                    step.live_before,
                    step.live_after,
                    step.rendered_before,
                    paint.rendered_offset,
                    paint.scroll_offset,
                    paint.max_scroll,
                    paint.bounds,
                    step.propagated,
                    step.reached_list,
                    step.immediate_hit_map,
                ));
            }
        }
        if self.wheel_steps == 0 {
            if paint.max_scroll <= px(0.0) {
                return Err(format!(
                    "scale {} wheel requires overflow: {} rows, list bounds {:?}; use more fixture resources",
                    self.target.label(),
                    paint.matching_rows,
                    paint.bounds
                ));
            }
            self.first_row.clone_from(&paint.first_row);
        }
        // On small smoke fixtures reverse at the edge, instead of sending more
        // downward events than the list can use. The full scale run keeps its step budget.
        let reached_edge = if self.going_up {
            paint.rendered_offset >= px(0.0)
        } else {
            paint.rendered_offset <= -paint.max_scroll
        };
        let budget = if self.going_up { UP_STEPS } else { DOWN_STEPS };
        let leg_done = self.leg_steps > 0 && (reached_edge || self.leg_steps == budget);
        if leg_done && paint.first_row == self.first_row {
            return Err(format!(
                "scale {} wheel {} did not change the visible rows after {} steps: first {:?}, {} matches, offset {:?}, rendered offset {:?}, max {:?}, list bounds {:?}",
                self.target.label(),
                if self.going_up { "up" } else { "down" },
                self.leg_steps,
                paint.first_row,
                paint.matching_rows,
                paint.scroll_offset,
                paint.rendered_offset,
                paint.max_scroll,
                paint.bounds
            ));
        }
        if leg_done && (self.going_up || matches!(self.target, ListTarget::GetResources)) {
            let wheel_elapsed = paint
                .at
                .duration_since(self.wheel_started.ok_or("missing Library wheel start")?);
            self.timings.sort_unstable();
            observe(shell, self.tab, self.target, None, cx)?;
            return Ok(Some(LibraryReport {
                filter_max: *self.timings.last().ok_or("no Library filter samples")?,
                filter_p50: (self.timings[(self.timings.len() - 1) / 2]
                    + self.timings[self.timings.len() / 2])
                    / 2,
                wheel_steps: self.wheel_steps,
                wheel_elapsed,
            }));
        }
        if leg_done {
            self.going_up = true;
            self.leg_steps = 0;
            self.first_row.clone_from(&paint.first_row);
        }
        let wheeled_at = Instant::now();
        self.wheel_started.get_or_insert(wheeled_at);
        let dy = match self.target {
            ListTarget::Library if self.going_up => 60.0,
            ListTarget::Library => -60.0,
            ListTarget::GetResources => -50.0,
        };
        let live_before = paint.scroll.offset().y;
        if let Some(reached) = &paint.wheel_reached_list {
            reached.set(false);
        }
        let propagated = wheel(window, cx, self.target, paint.bounds, dy);
        let live_after = paint.scroll.offset().y;
        let reached_list = paint
            .wheel_reached_list
            .as_ref()
            .map(|reached| reached.get());
        // Capture the same rendered frame on a dropped step, before timers can dismiss
        // overlays. The last column in the middle row is the original wheel target.
        let immediate_hit_map = paint
            .wheel_reached_list
            .as_ref()
            .filter(|_| live_before == live_after)
            .map(|reached| {
                let original = wheel_position(self.target, paint.bounds);
                [
                    paint.bounds.top() + px(8.0),
                    original.y,
                    paint.bounds.bottom() - px(8.0),
                ]
                .map(|y| {
                    [
                        paint.bounds.left() + px(8.0),
                        paint.bounds.center().x,
                        original.x,
                    ]
                    .map(|x| {
                        reached.set(false);
                        window.dispatch_event(
                            ScrollEvent {
                                position: point(x, y),
                                delta: ScrollDelta::Pixels(point(px(0.0), px(0.0))),
                                ..Default::default()
                            }
                            .to_platform_input(),
                            cx,
                        );
                        reached.get()
                    })
                })
            });
        self.last_wheel = Some(WheelStep {
            at: wheeled_at,
            rendered_before: paint.rendered_offset,
            live_before,
            live_after,
            propagated,
            reached_list,
            immediate_hit_map,
        });
        self.leg_steps += 1;
        self.wheel_steps += 1;
        Ok(None)
    }
}

fn observe(
    shell: &Entity<Shell>,
    tab: TabId,
    target: ListTarget,
    paint: Option<LibraryPaintProbe>,
    cx: &mut App,
) -> Result<(), String> {
    match target {
        ListTarget::Library => shell
            .read(cx)
            .library_tab(tab)
            .cloned()
            .ok_or("scale Library view is missing")?
            .update(cx, |list, cx| list.observe_paint(paint, cx)),
        ListTarget::GetResources => shell
            .read(cx)
            .get_resources()
            .cloned()
            .ok_or("scale Get Resources view is missing")?
            .update(cx, |list, cx| list.observe_paint(paint, cx)),
    }
    Ok(())
}

fn wheel_position(target: ListTarget, bounds: Bounds<Pixels>) -> gpui_kit::Point<Pixels> {
    // Target the upper list interior. Transient chrome can cover the lower-right
    // part of these panes without hiding the list's painted viewport.
    let x = match target {
        ListTarget::Library => bounds.center().x,
        ListTarget::GetResources => bounds.left() + bounds.size.width / 4.0,
    };
    point(x, bounds.top() + bounds.size.height / 4.0)
}

fn wheel(
    window: &mut Window,
    cx: &mut App,
    target: ListTarget,
    bounds: Bounds<Pixels>,
    dy: f32,
) -> bool {
    let position = wheel_position(target, bounds);
    // Scroll events carry their own hit-test position. Don't park the pointer on a
    // row and let its tooltip cover the scroll target between synthetic wheel steps.
    let dispatched = window.dispatch_event(
        ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
            touch_phase: gpui_kit::TouchPhase::Moved,
            ..Default::default()
        }
        .to_platform_input(),
        cx,
    );
    window.dispatch_event(
        MouseMoveEvent {
            position: point(px(0.0), px(0.0)),
            ..Default::default()
        }
        .to_platform_input(),
        cx,
    );
    window.refresh();
    dispatched.propagate
}
