//! The egui app's smoke-check automation on GPUI (#400): the same variables, step language and
//! screenshots as `obs_ui_egui::App::with_automation_from_env` and its `steps.rs`.
//!
//! - `OBS_SCRIPT="frame command {json}; …"` runs commands through the registry at the given
//!   frames (a `"tab"` parameter that is a string means the focused Tab).
//! - `OBS_INPUT` is a JSON array of `[frame, event]` pairs in egui's `Event` JSON
//!   (`{"PointerMoved":{"x":..,"y":..}}`, `PointerButton`, `Text`, `Key`, `MouseWheel`), sent
//!   to the main window before that frame is drawn. Coordinates are the window's logical
//!   points, as egui's.
//! - `OBS_STEPS` is a JSON array of [`Step`]s: each runs once what it waits for is on screen,
//!   found in the frame's record (each element's accessible name and value, and the text the
//!   frame painted), and clicks a button by its name with pointer events queued on the
//!   `OBS_INPUT` queue, and/or saves a screenshot.
//! - `OBS_SHOT=out.ppm` saves a screenshot of the main window at `OBS_SHOT_FRAME` (default 60)
//!   and closes it.
//!
//! A frame here is one drawing of the main window: the automation runs just before the next
//! one is drawn (`Window::on_next_frame`), on the frame just drawn, and asks for frames while
//! anything is left to do, as egui's asks for repaints. Frame 1 is the first drawn after the
//! automation starts ([`start`]); its input is sent when it starts, as egui sends it before its
//! first frame.
//!
//! A step finds elements in the main window's frame record (GPUI's `Window::frame_record`,
//! patched into the vendored `gpui-pre`, #469): turned on for the main window while steps
//! remain, it records each drawn element's accessible role, name, value and bounds and each
//! line of text the frame painted. The screenshot is read back from the platform: the X server
//! (Linux), the window server (macOS) or Graphics Capture (Windows), with the
//! `automation` feature, which `openbible`'s `gpui` feature turns on.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Instant;

use gpui_kit::{
    App, Bounds, Entity, InputEvent as _, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, Role,
    ScrollDelta, ScrollEvent, WeakEntity, Window, point, px,
};
use serde_json::Value;

use crate::Shell;

/// The frame `OBS_SHOT` is taken at without `OBS_SHOT_FRAME` (egui's default).
pub const SHOT_FRAME: u32 = 60;

/// How many frames after `OBS_SHOT_FRAME` the window closes even if no screenshot was saved.
pub const CLOSE_AFTER: u32 = 240;

/// One step of `OBS_STEPS` (a JSON array of them), as egui's. It runs once `when` is shown,
/// `click`'s button is shown, `after_file` exists and `after_secs` have passed since the step
/// before ran, and all of that has held, in the same place, for [`SETTLE_FRAMES`] frames and
/// [`SETTLE_SECS`]; then it saves `shot` of that frame and clicks. It is dropped without
/// running once `skip_if` is shown.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step {
    /// Text that must be on screen: part of an element's name or value, or of drawn text.
    pub when: Option<String>,
    /// The exact name of an enabled button to click (a button, menu item or link).
    pub click: Option<String>,
    /// A file that must exist first: the go-ahead of whatever drives the app.
    pub after_file: Option<PathBuf>,
    /// Seconds to wait after the step before ran (or the first frame).
    pub after_secs: f64,
    /// Save a screenshot (PPM) of the frame the step runs in; the app keeps running.
    pub shot: Option<PathBuf>,
    /// Text that, once shown, means the moment for this step has passed.
    pub skip_if: Option<String>,
}

/// How many frames in a row, and for how long, a step's conditions must hold, its button in
/// the same place, before it runs (egui's): a window is laid out first, may move as it
/// settles, and fades in.
pub const SETTLE_FRAMES: u32 = 3;
pub const SETTLE_SECS: f64 = 0.4;

/// What a step looks for in a frame: the main window's last drawn frame, or a test's.
pub trait Screen {
    /// Where something showing `text` (part of its name or value, or drawn text) is.
    fn text_shown(&self, text: &str) -> Option<Bounds<Pixels>>;
    /// Where the enabled button named exactly `label` is.
    fn button(&self, label: &str) -> Option<Bounds<Pixels>>;
}

/// The steps still to run.
#[derive(Debug, Default)]
pub struct Steps {
    queue: VecDeque<Step>,
    /// When the step before ran.
    since: Option<Instant>,
    /// The last frame of the step before's click; nothing runs before it is done.
    busy_until: u32,
    /// For how many frames in a row the next step's conditions have held, since when, and
    /// where its button was.
    settled: (u32, Option<Instant>, Option<Bounds<Pixels>>),
}

impl Steps {
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        Ok(Self {
            queue: serde_json::from_str(json)?,
            ..Self::default()
        })
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// After frame `frame` was drawn (at `now`): run the next step if it is due. Its click
    /// goes on `input` (pointer moved, pressed, released over the next three frames); its
    /// screenshot path is returned.
    pub fn run_due(
        &mut self,
        screen: &dyn Screen,
        frame: u32,
        now: Instant,
        input: &mut Vec<(u32, InputEvent)>,
    ) -> Option<PathBuf> {
        let since = *self.since.get_or_insert(now);
        let step = self.queue.front()?;
        if step
            .skip_if
            .as_ref()
            .is_some_and(|t| screen.text_shown(t).is_some())
        {
            self.queue.pop_front();
            self.settled = (0, Some(now), None);
            return None;
        }
        let target = step.click.as_ref().map(|label| screen.button(label));
        let ready = frame > self.busy_until
            && seconds(now, since) >= step.after_secs
            && !step.after_file.as_ref().is_some_and(|f| !f.exists())
            && !step
                .when
                .as_ref()
                .is_some_and(|t| screen.text_shown(t).is_none())
            && !matches!(target, Some(None));
        let target = target.flatten();
        let same_place = match (self.settled.2, target) {
            (Some(a), Some(b)) => {
                distance(a.origin, b.origin) < 0.5
                    && distance(a.bottom_right(), b.bottom_right()) < 0.5
            }
            (None, None) => true,
            _ => false,
        };
        self.settled = match (ready, same_place, self.settled.0) {
            (false, _, _) => (0, Some(now), None),
            (true, true, n) if n > 0 => (n + 1, self.settled.1, target),
            (true, _, _) => (1, Some(now), target),
        };
        let held_since = self.settled.1.unwrap_or(now);
        if self.settled.0 < SETTLE_FRAMES || seconds(now, held_since) < SETTLE_SECS {
            return None;
        }
        self.settled = (0, Some(now), None);
        let step = self.queue.pop_front()?;
        self.since = Some(now);
        if let Some(bounds) = target {
            let pos = bounds.center();
            let button = |pressed| InputEvent::PointerButton {
                pos,
                button: MouseButton::Left,
                pressed,
                modifiers: Modifiers::default(),
            };
            input.push((frame + 1, InputEvent::PointerMoved(pos)));
            input.push((frame + 2, button(true)));
            input.push((frame + 3, button(false)));
            self.busy_until = frame + 3;
            log::info!(
                "automation: clicking {:?} at ({:.0}, {:.0})",
                step.click.as_deref().unwrap_or_default(),
                pos.x.as_f32(),
                pos.y.as_f32()
            );
        }
        step.shot
    }
}

fn seconds(now: Instant, since: Instant) -> f64 {
    now.saturating_duration_since(since).as_secs_f64()
}

fn distance(a: Point<Pixels>, b: Point<Pixels>) -> f32 {
    (a.x - b.x).as_f32().hypot((a.y - b.y).as_f32())
}

/// One event of `OBS_INPUT`: the egui `Event`s the automation can send.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    PointerMoved(Point<Pixels>),
    PointerButton {
        pos: Point<Pixels>,
        button: MouseButton,
        pressed: bool,
        modifiers: Modifiers,
    },
    /// Typed text, one keystroke a character.
    Text(String),
    /// A key, by GPUI's name for it (`enter`, `down`, `a`).
    Key {
        key: String,
        pressed: bool,
        modifiers: Modifiers,
    },
    MouseWheel {
        delta: WheelDelta,
        modifiers: Modifiers,
    },
}

/// A wheel's turn: in points, or in lines (egui's `MouseWheelUnit`; a page is 20 lines).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WheelDelta {
    Points(Point<Pixels>),
    Lines(Point<f32>),
}

/// Parse `OBS_INPUT`: `[[frame, event], …]` in egui's `Event` JSON. An event the automation
/// cannot send (egui's `Copy`, `Zoom`, …) is left out with a warning.
pub fn parse_input(json: &str) -> Result<Vec<(u32, InputEvent)>, String> {
    let pairs: Vec<(u32, Value)> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut events = Vec::new();
    for (frame, event) in pairs {
        match input_event(&event) {
            Some(e) => events.push((frame, e)),
            None => log::warn!("OBS_INPUT: cannot send {event} on GPUI; left out"),
        }
    }
    Ok(events)
}

fn input_event(event: &Value) -> Option<InputEvent> {
    if let Some(text) = event.get("Text").and_then(Value::as_str) {
        return Some(InputEvent::Text(text.to_string()));
    }
    if let Some(at) = event.get("PointerMoved") {
        return Some(InputEvent::PointerMoved(pos(at)?));
    }
    if let Some(b) = event.get("PointerButton") {
        let button = match b.get("button").and_then(Value::as_str)? {
            "Primary" => MouseButton::Left,
            "Secondary" => MouseButton::Right,
            "Middle" => MouseButton::Middle,
            _ => return None,
        };
        return Some(InputEvent::PointerButton {
            pos: pos(b.get("pos")?)?,
            button,
            pressed: b.get("pressed")?.as_bool()?,
            modifiers: modifiers(b.get("modifiers")),
        });
    }
    if let Some(k) = event.get("Key") {
        return Some(InputEvent::Key {
            key: key_name(k.get("key")?.as_str()?)?,
            pressed: k.get("pressed")?.as_bool()?,
            modifiers: modifiers(k.get("modifiers")),
        });
    }
    if let Some(w) = event.get("MouseWheel") {
        let d = w.get("delta")?;
        let (x, y) = (d.get("x")?.as_f64()? as f32, d.get("y")?.as_f64()? as f32);
        let delta = match w.get("unit").and_then(Value::as_str).unwrap_or("Point") {
            "Point" => WheelDelta::Points(point(px(x), px(y))),
            "Line" => WheelDelta::Lines(point(x, y)),
            "Page" => WheelDelta::Lines(point(x * 20.0, y * 20.0)),
            _ => return None,
        };
        return Some(InputEvent::MouseWheel {
            delta,
            modifiers: modifiers(w.get("modifiers")),
        });
    }
    None
}

fn pos(v: &Value) -> Option<Point<Pixels>> {
    Some(point(
        px(v.get("x")?.as_f64()? as f32),
        px(v.get("y")?.as_f64()? as f32),
    ))
}

/// egui's `Modifiers`: `command` is Cmd on macOS and Ctrl elsewhere.
fn modifiers(v: Option<&Value>) -> Modifiers {
    let on = |name: &str| {
        v.and_then(|v| v.get(name))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let command = on("command");
    let mac = cfg!(target_os = "macos");
    Modifiers {
        control: on("ctrl") || (command && !mac),
        alt: on("alt"),
        shift: on("shift"),
        platform: on("mac_cmd") || (command && mac),
        function: false,
    }
}

/// GPUI's name for egui's `Key` (`ArrowDown` → `down`, `Num1` → `1`, `A` → `a`).
fn key_name(egui: &str) -> Option<String> {
    let named = match egui {
        "ArrowDown" => "down",
        "ArrowLeft" => "left",
        "ArrowRight" => "right",
        "ArrowUp" => "up",
        "Escape" => "escape",
        "Tab" => "tab",
        "Backspace" => "backspace",
        "Enter" => "enter",
        "Space" => "space",
        "Insert" => "insert",
        "Delete" => "delete",
        "Home" => "home",
        "End" => "end",
        "PageUp" => "pageup",
        "PageDown" => "pagedown",
        "Colon" => ":",
        "Comma" => ",",
        "Backslash" => "\\",
        "Slash" => "/",
        "Pipe" => "|",
        "Questionmark" => "?",
        "OpenBracket" => "[",
        "CloseBracket" => "]",
        "Backtick" => "`",
        "Minus" => "-",
        "Period" => ".",
        "Plus" => "+",
        "Equals" => "=",
        "Semicolon" => ";",
        "Quote" => "'",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_string());
    }
    if let Some(digit) = egui.strip_prefix("Num").filter(|d| d.len() == 1) {
        return Some(digit.to_string());
    }
    if egui.len() == 1 && egui.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(egui.to_ascii_lowercase());
    }
    if egui.starts_with('F') && egui[1..].parse::<u8>().is_ok() {
        return Some(egui.to_ascii_lowercase());
    }
    None
}

/// The automation of one run of the app, from its environment.
#[derive(Debug, Default)]
pub struct Automation {
    /// Frames drawn so far.
    pub frame: u32,
    script: Vec<(u32, String, Value)>,
    input: Vec<(u32, InputEvent)>,
    shot: Option<(u32, PathBuf)>,
    steps: Steps,
    /// The pointer button the input holds down (a drag's moves carry it).
    held: Option<MouseButton>,
    /// The automation for the next frame is asked for.
    pub(crate) tick_pending: bool,
}

impl Automation {
    /// The automation the environment asks for (`OBS_SCRIPT`, `OBS_INPUT`, `OBS_STEPS`,
    /// `OBS_SHOT`, `OBS_SHOT_FRAME`); `None` when it asks for none.
    pub fn from_env() -> Option<Self> {
        let var = |name| std::env::var(name).ok();
        let automation = Self::parse(
            var("OBS_SCRIPT").as_deref(),
            var("OBS_INPUT").as_deref(),
            var("OBS_STEPS").as_deref(),
            var("OBS_SHOT").as_deref(),
            var("OBS_SHOT_FRAME").as_deref(),
        );
        scripted_from_env().then_some(automation)
    }

    /// The automation of these settings; an invalid one is reported and left out, as egui's.
    pub fn parse(
        script: Option<&str>,
        input: Option<&str>,
        steps: Option<&str>,
        shot: Option<&str>,
        shot_frame: Option<&str>,
    ) -> Self {
        let mut automation = Self::default();
        for step in script.unwrap_or_default().split(';') {
            let mut it = step.trim().splitn(3, ' ');
            let (Some(f), Some(cmd)) = (it.next(), it.next()) else {
                continue;
            };
            let params = it
                .next()
                .and_then(|j| serde_json::from_str(j).ok())
                .unwrap_or(serde_json::json!({}));
            if let Ok(f) = f.parse() {
                automation.script.push((f, cmd.to_string(), params));
            }
        }
        if let Some(input) = input {
            match parse_input(input) {
                Ok(events) => automation.input = events,
                Err(e) => eprintln!("openbible: invalid OBS_INPUT: {e}"),
            }
        }
        if let Some(steps) = steps {
            match Steps::parse(steps) {
                Ok(steps) => automation.steps = steps,
                Err(e) => eprintln!("openbible: invalid OBS_STEPS: {e}"),
            }
        }
        if let Some(path) = shot {
            let at = shot_frame
                .and_then(|v| v.parse().ok())
                .unwrap_or(SHOT_FRAME);
            automation.shot = Some((at, PathBuf::from(path)));
        }
        automation
    }

    /// The input events due before frame `frame` is drawn.
    pub fn input_for(&self, frame: u32) -> Vec<InputEvent> {
        (self.input.iter())
            .filter(|(at, _)| *at == frame)
            .map(|(_, e)| e.clone())
            .collect()
    }

    /// Nothing is left to do: no command, input or step to come, no screenshot.
    fn is_done(&self) -> bool {
        self.script.iter().all(|(f, _, _)| *f <= self.frame)
            && self.input.iter().all(|(f, _)| *f <= self.frame)
            && self.shot.is_none()
            && self.steps.is_empty()
    }
}

/// Whether the environment scripts this run (egui's test: any of the four set).
pub fn scripted_from_env() -> bool {
    ["OBS_SCRIPT", "OBS_INPUT", "OBS_STEPS", "OBS_SHOT"]
        .iter()
        .any(|v| std::env::var_os(v).is_some())
}

/// What the automation does once a frame has been drawn, outside the Shell.
#[derive(Default)]
struct Due {
    events: Vec<InputEvent>,
    shots: Vec<PathBuf>,
    close: bool,
}

impl Shell {
    /// Run `automation` in the main window (`run_with`, from the environment): a scripted run
    /// skips the First-run tour unless `OBS_TOUR=1`, as egui's.
    pub fn automate(&mut self, automation: Automation) {
        if std::env::var("OBS_TOUR").as_deref() != Ok("1") {
            self.run("tour.skip", &serde_json::json!({}));
        }
        self.automation = Some(automation);
    }

    /// In the main window's frame: the automation runs just before the next frame is drawn.
    pub(crate) fn ask_automation(&mut self, window: &mut Window, cx: &mut gpui_kit::Context<Self>) {
        let Some(automation) = self.automation.as_mut() else {
            return;
        };
        if automation.tick_pending {
            return;
        }
        automation.tick_pending = true;
        let shell = cx.weak_entity();
        window.on_next_frame(move |window, cx| tick(&shell, window, cx));
    }

    /// The automation of the frame just drawn: its commands run here; its input, screenshots
    /// and closing are returned.
    fn automation_frame(&mut self, window: &Window, cx: &mut gpui_kit::Context<Self>) -> Due {
        let now = cx.background_executor().now();
        let Some(automation) = self.automation.as_mut() else {
            return Due::default();
        };
        automation.tick_pending = false;
        automation.frame += 1;
        let frame = automation.frame;
        let due: Vec<(String, Value)> = (automation.script.iter())
            .filter(|(f, _, _)| *f == frame)
            .map(|(_, c, p)| (c.clone(), p.clone()))
            .collect();
        for (cmd, mut params) in due {
            if params.get("tab").is_some_and(Value::is_string)
                && let Some(t) = self.session.workspace.focused()
            {
                params["tab"] = serde_json::json!(t.0);
            }
            self.run(&cmd, &params);
        }
        let Some(automation) = self.automation.as_mut() else {
            return Due::default();
        };
        let mut due = Due::default();
        let screen = WindowScreen(window);
        if let Some(path) = automation
            .steps
            .run_due(&screen, frame, now, &mut automation.input)
        {
            due.shots.push(path);
        }
        if let Some((at, path)) = &automation.shot {
            if frame == *at {
                due.shots.push(path.clone());
                due.close = true;
            } else if frame > at + CLOSE_AFTER {
                due.close = true;
            }
        }
        if due.close {
            automation.shot = None;
        }
        due.events = automation.input_for(frame + 1);
        if automation.is_done() && !due.close {
            self.automation = None;
        }
        // The next frame, and the automation after it.
        cx.notify();
        due
    }
}

/// Start `automation` in `shell`'s main window `window` (`run_with`, once the window has
/// opened): the input due before frame 1 is sent now, before the frame is drawn, as egui sends
/// it before its first frame; every later frame's goes after the frame before it.
pub fn start(shell: &Entity<Shell>, automation: Automation, window: &mut Window, cx: &mut App) {
    let first = automation.input_for(1);
    record_frames(window, !automation.steps.is_empty());
    shell.update(cx, |s, cx| {
        s.automate(automation);
        // Frame 1, and the automation after it.
        cx.notify();
    });
    send_all(&shell.downgrade(), first, window, cx);
}

/// Run the automation of the frame `shell`'s main window just drew.
fn tick(shell: &WeakEntity<Shell>, window: &mut Window, cx: &mut App) {
    let Ok((due, steps_left)) = shell.update(cx, |s, cx| {
        let due = s.automation_frame(window, cx);
        (
            due,
            s.automation.as_ref().is_some_and(|a| !a.steps.is_empty()),
        )
    }) else {
        return;
    };
    record_frames(window, steps_left);
    for path in &due.shots {
        if let Err(e) = save_screenshot(window, path) {
            eprintln!("openbible: {}: {e}", path.display());
        }
    }
    send_all(shell, due.events, window, cx);
    if due.close {
        window.remove_window();
    }
}

/// Send `events` to `window` in order, keeping the button they hold down.
fn send_all(shell: &WeakEntity<Shell>, events: Vec<InputEvent>, window: &mut Window, cx: &mut App) {
    for event in events {
        let held = shell
            .update(cx, |s, _| s.automation.as_ref().and_then(|a| a.held))
            .ok()
            .flatten();
        let held = send(event, held, window, cx);
        let _ = shell.update(cx, |s, _| {
            if let Some(a) = s.automation.as_mut() {
                a.held = held;
            }
        });
    }
}

/// Send `event` to `window`, as the platform would; returns the button held after it.
fn send(
    event: InputEvent,
    held: Option<MouseButton>,
    window: &mut Window,
    cx: &mut App,
) -> Option<MouseButton> {
    match event {
        InputEvent::PointerMoved(position) => {
            let modifiers = window.modifiers();
            window.dispatch_event(
                MouseMoveEvent {
                    position,
                    pressed_button: held,
                    modifiers,
                }
                .to_platform_input(),
                cx,
            );
            held
        }
        InputEvent::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        } => {
            let input: PlatformInput = if pressed {
                MouseDownEvent {
                    button,
                    position: pos,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }
                .to_platform_input()
            } else {
                MouseUpEvent {
                    button,
                    position: pos,
                    modifiers,
                    click_count: 1,
                }
                .to_platform_input()
            };
            window.dispatch_event(input, cx);
            if pressed {
                Some(button)
            } else {
                held.filter(|b| *b != button)
            }
        }
        InputEvent::Text(text) => {
            for c in text.chars() {
                let s = c.to_string();
                window.dispatch_keystroke(
                    Keystroke {
                        modifiers: Modifiers {
                            shift: c.is_uppercase(),
                            ..Modifiers::default()
                        },
                        key: s.to_lowercase(),
                        key_char: Some(s),
                    },
                    cx,
                );
            }
            held
        }
        InputEvent::Key {
            key,
            pressed,
            modifiers,
        } => {
            let keystroke = Keystroke {
                modifiers,
                key,
                key_char: None,
            };
            let input = if pressed {
                KeyDownEvent {
                    keystroke,
                    is_held: false,
                    prefer_character_input: false,
                }
                .to_platform_input()
            } else {
                KeyUpEvent { keystroke }.to_platform_input()
            };
            window.dispatch_event(input, cx);
            held
        }
        InputEvent::MouseWheel { delta, modifiers } => {
            let position = window.mouse_position();
            window.dispatch_event(
                ScrollEvent {
                    position,
                    delta: match delta {
                        WheelDelta::Points(p) => ScrollDelta::Pixels(p),
                        WheelDelta::Lines(l) => ScrollDelta::Lines(l),
                    },
                    modifiers,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            held
        }
    }
}

/// The main window's last drawn frame, as a step sees it: its frame record (each element's
/// accessible role, name, value and bounds, as GPUI writes them into its AccessKit node, and
/// the lines of text the frame painted). Nothing is found while the window records no frames
/// ([`record_frames`]).
pub struct WindowScreen<'a>(pub &'a Window);

/// Record what each frame `window` draws shows, for [`WindowScreen`], or stop. The automation
/// records the main window's frames only while it has steps to run.
pub fn record_frames(window: &mut Window, on: bool) {
    window.set_frame_record(on);
}

/// The roles a step's `click` treats as buttons: egui exposes its menus' items and its links
/// as buttons; GPUI names them as what they are. The colour buttons (`ColorWell`, as egui's)
/// too, so the smoke run opens the Theme editor's colour picker by the role's name.
const CLICKABLE: [Role; 4] = [Role::Button, Role::MenuItem, Role::Link, Role::ColorWell];

/// Of several elements that match, a step takes the first on screen: top to bottom, then left
/// to right, two on the same line (their middles less than half the lower one apart) by
/// where they start (the menu bar's Tools before the toolbar's).
fn first_on_screen(found: impl Iterator<Item = Bounds<Pixels>>) -> Option<Bounds<Pixels>> {
    found.min_by(|a, b| {
        let line = a.size.height.min(b.size.height) / 2.0;
        let (ay, by) = (a.center().y, b.center().y);
        let key = |bounds: &Bounds<Pixels>, y| {
            if (ay - by).abs() < line {
                (bounds.origin.x, px(0.0))
            } else {
                (y, bounds.origin.x)
            }
        };
        key(a, ay)
            .partial_cmp(&key(b, by))
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

impl Screen for WindowScreen<'_> {
    fn text_shown(&self, text: &str) -> Option<Bounds<Pixels>> {
        let record = self.0.frame_record()?;
        let elements = (record.elements.iter())
            .filter(|e| {
                e.visible
                    && (e.label.as_ref().is_some_and(|l| l.contains(text))
                        || e.value.as_ref().is_some_and(|v| v.contains(text)))
            })
            .map(|e| e.bounds);
        let texts = (record.texts.iter())
            .filter(|t| t.visible && t.text.contains(text))
            .map(|t| t.bounds);
        first_on_screen(elements.chain(texts))
    }

    fn button(&self, label: &str) -> Option<Bounds<Pixels>> {
        let record = self.0.frame_record()?;
        first_on_screen(
            (record.elements.iter())
                .filter(|e| {
                    e.visible
                        && e.role.is_some_and(|r| CLICKABLE.contains(&r))
                        && e.label.as_deref() == Some(label)
                        && !e.disabled
                })
                .map(|e| e.bounds),
        )
    }
}

/// Save `window`'s last drawn frame to `path` as a binary PPM (`P6 W H 255\n`, egui's format),
/// whole or not at all: written beside it, then renamed.
pub fn save_screenshot(window: &Window, path: &Path) -> Result<(), String> {
    let (w, h, rgb) = capture(window)?;
    let mut out = format!("P6 {w} {h} 255\n").into_bytes();
    out.extend_from_slice(&rgb);
    let part = path.with_extension("ppm.part");
    std::fs::write(&part, out)
        .and_then(|()| std::fs::rename(&part, path))
        .map_err(|e| e.to_string())
}

/// The window's last drawn frame, in device pixels: width, height and RGB bytes, read back from
/// the window server (`CGWindowListCreateImage` of the app's own window, which needs no Screen
/// Recording permission), the title bar cut off. GPUI renders offscreen only with its test
/// support (#469).
#[cfg(all(feature = "automation", target_os = "macos"))]
fn capture(window: &Window) -> Result<(u32, u32, Vec<u8>), String> {
    use core_graphics::base::{kCGBitmapByteOrder32Big, kCGImageAlphaNoneSkipLast};
    use core_graphics::context::CGContext;
    use core_graphics::geometry::{CGPoint, CGRect, CGSize};
    use core_graphics::window::{
        create_image, kCGWindowImageBestResolution, kCGWindowImageBoundsIgnoreFraming,
        kCGWindowListOptionIncludingWindow,
    };
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    // GPUI's own `window_handle` (its id) shadows the trait's.
    let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return Err("not an AppKit window".into());
    };
    // GPUI's view is its NSWindow's content view, or one of that view's subviews.
    let view = appkit.ns_view.as_ptr().cast_const();
    let ours = |v: &objc2_app_kit::NSView| std::ptr::eq(std::ptr::from_ref(v).cast(), view);
    let mtm = MainThreadMarker::new().ok_or("screenshots are taken on the main thread")?;
    let number = (NSApplication::sharedApplication(mtm).windows().iter())
        .find(|w| {
            w.contentView().is_some_and(|content| {
                ours(&content) || content.subviews().iter().any(|v| ours(&v))
            })
        })
        .map(|w| w.windowNumber())
        .ok_or("the window's view is in none of the app's windows")?;
    let id = u32::try_from(number).map_err(|e| e.to_string())?;
    // CGRectNull: the window's own bounds.
    let null = CGRect::new(
        &CGPoint::new(f64::INFINITY, f64::INFINITY),
        &CGSize::new(0.0, 0.0),
    );
    let image = create_image(
        null,
        kCGWindowListOptionIncludingWindow,
        id,
        kCGWindowImageBoundsIgnoreFraming | kCGWindowImageBestResolution,
    )
    .ok_or("the window server returned no image")?;
    // The frame is the window's content, below its title bar.
    let viewport = window.viewport_size();
    let (w, ih) = (image.width(), image.height());
    let scale = w as f32 / viewport.width.as_f32();
    let h = ((viewport.height.as_f32() * scale).round() as usize).min(ih);
    if w == 0 || h == 0 {
        return Err("the window has no size to capture".into());
    }
    let mut context = CGContext::create_bitmap_context(
        None,
        w,
        h,
        8,
        w * 4,
        &image.color_space(),
        kCGImageAlphaNoneSkipLast | kCGBitmapByteOrder32Big,
    );
    // Drawn with its top `ih - h` rows (the title bar) above the context.
    context.draw_image(
        CGRect::new(&CGPoint::new(0.0, 0.0), &CGSize::new(w as f64, ih as f64)),
        &image,
    );
    let rgb = (context.data().as_chunks::<4>().0.iter())
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    Ok((
        u32::try_from(w).map_err(|e| e.to_string())?,
        u32::try_from(h).map_err(|e| e.to_string())?,
        rgb,
    ))
}

/// The window's last drawn frame, in device pixels: width, height and RGB bytes: the first
/// frame Windows' Graphics Capture gives of the window (with the DirectComposition content GPUI
/// draws with), its title bar cut off. GPUI renders offscreen only with its test support (#469).
#[cfg(all(feature = "automation", target_os = "windows"))]
fn capture(window: &Window) -> Result<(u32, u32, Vec<u8>), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::sync::mpsc::{Sender, channel};
    use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
    use windows_capture::frame::Frame;
    use windows_capture::graphics_capture_api::InternalCaptureControl;
    use windows_capture::settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    };
    type Shot = Result<(u32, u32, Vec<u8>), String>;
    /// Sends the first frame, then stops the capture.
    struct FirstFrame(Sender<Shot>);
    impl GraphicsCaptureApiHandler for FirstFrame {
        type Flags = Sender<Shot>;
        type Error = String;
        fn new(context: Context<Self::Flags>) -> Result<Self, String> {
            Ok(Self(context.flags))
        }
        fn on_frame_arrived(
            &mut self,
            frame: &mut Frame,
            control: InternalCaptureControl,
        ) -> Result<(), String> {
            let shot = frame
                .buffer_without_title_bar()
                .and_then(|mut buffer| {
                    let (w, h) = (buffer.width(), buffer.height());
                    let rgb = (buffer.as_nopadding_buffer()?.as_chunks::<4>().0.iter())
                        .flat_map(|p| [p[0], p[1], p[2]])
                        .collect();
                    Ok((w, h, rgb))
                })
                .map_err(|e| e.to_string());
            let _ = self.0.send(shot);
            control.stop();
            Ok(())
        }
    }
    // GPUI's own `window_handle` (its id) shadows the trait's.
    let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return Err("not a Win32 window".into());
    };
    let item =
        windows_capture::window::Window::from_raw_hwnd(win32.hwnd.get() as *mut std::ffi::c_void);
    let (send, receive) = channel();
    let settings = Settings::new(
        item,
        CursorCaptureSettings::WithoutCursor,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        send,
    );
    let control = FirstFrame::start_free_threaded(settings).map_err(|e| format!("{e:?}"))?;
    // The capture stops itself after its first frame; one that never comes is stopped.
    let shot = receive.recv_timeout(std::time::Duration::from_secs(5));
    let stopped = match shot {
        Ok(_) => control.wait(),
        Err(_) => control.stop(),
    };
    let shot = shot.map_err(|_| "Graphics Capture gave no frame of the window".to_string())??;
    stopped.map_err(|e| format!("{e:?}"))?;
    Ok(shot)
}

/// The window's last drawn frame, in device pixels: width, height and RGB bytes. GPUI's Linux
/// windows cannot render offscreen, so the window is read back from the X server (Xvfb in CI);
/// a Wayland window cannot be.
#[cfg(all(feature = "automation", target_os = "linux"))]
fn capture(window: &Window) -> Result<(u32, u32, Vec<u8>), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, ImageOrder};
    // GPUI's own `window_handle` (its id) shadows the trait's.
    let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
    let id = match handle.as_raw() {
        RawWindowHandle::Xcb(h) => h.window.get(),
        RawWindowHandle::Xlib(h) => u32::try_from(h.window).map_err(|e| e.to_string())?,
        _ => return Err("screenshots need an X11 window (Wayland: run under Xvfb)".into()),
    };
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let (conn, _) = x11rb::connect(None).map_err(|e| err(&e))?;
    let geometry = conn
        .get_geometry(id)
        .map_err(|e| err(&e))?
        .reply()
        .map_err(|e| err(&e))?;
    let (w, h) = (geometry.width, geometry.height);
    let image = conn
        .get_image(ImageFormat::Z_PIXMAP, id, 0, 0, w, h, !0)
        .map_err(|e| err(&e))?
        .reply()
        .map_err(|e| err(&e))?;
    let pixels = usize::from(w) * usize::from(h);
    if image.data.len() != pixels * 4 {
        return Err(format!(
            "unexpected X image: depth {}, {} bytes for {w}×{h}",
            image.depth,
            image.data.len()
        ));
    }
    let lsb = conn.setup().image_byte_order == ImageOrder::LSB_FIRST;
    let rgb = (image.data.as_chunks::<4>().0.iter())
        .flat_map(|p| {
            if lsb {
                [p[2], p[1], p[0]]
            } else {
                [p[1], p[2], p[3]]
            }
        })
        .collect();
    Ok((u32::from(w), u32::from(h), rgb))
}

#[cfg(not(all(
    feature = "automation",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
)))]
fn capture(_: &Window) -> Result<(u32, u32, Vec<u8>), String> {
    Err("screenshots need the GPUI build's `automation` feature".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The egui `automation_injects_input_before_its_scheduled_ui_frame`: the events due before
    /// each frame are the ones scheduled for it.
    #[test]
    fn automation_injects_input_before_its_scheduled_ui_frame() {
        let json = r#"[[1,{"PointerMoved":{"x":900.0,"y":100.0}}],[2,{"Text":"test"}]]"#;
        let automation = Automation::parse(None, Some(json), None, None, None);
        let events = parse_input(json).unwrap();
        assert_eq!(
            events,
            [
                (1, InputEvent::PointerMoved(point(px(900.0), px(100.0)))),
                (2, InputEvent::Text("test".into())),
            ]
        );
        for frame in 1..=3 {
            let expected: Vec<_> = (events.iter())
                .filter(|(at, _)| *at == frame)
                .map(|(_, e)| e.clone())
                .collect();
            assert_eq!(automation.input_for(frame), expected);
        }
    }

    #[test]
    fn egui_events_translate_to_gpui_input() {
        let json = r#"[
            [3, {"PointerButton":{"pos":{"x":10.0,"y":20.0},"button":"Secondary","pressed":true,
                 "modifiers":{"alt":false,"ctrl":false,"shift":true,"mac_cmd":false,"command":false}}}],
            [4, {"Key":{"key":"ArrowDown","physical_key":null,"pressed":true,"repeat":false,
                 "modifiers":{"alt":false,"ctrl":true,"shift":false,"mac_cmd":false,"command":false}}}],
            [5, {"Key":{"key":"Num7","pressed":false}}],
            [6, {"MouseWheel":{"unit":"Line","delta":{"x":0.0,"y":-3.0},"modifiers":{}}}],
            [7, "Copy"]
        ]"#;
        let events = parse_input(json).unwrap();
        assert_eq!(
            events,
            [
                (
                    3,
                    InputEvent::PointerButton {
                        pos: point(px(10.0), px(20.0)),
                        button: MouseButton::Right,
                        pressed: true,
                        modifiers: Modifiers {
                            shift: true,
                            ..Modifiers::default()
                        },
                    }
                ),
                (
                    4,
                    InputEvent::Key {
                        key: "down".into(),
                        pressed: true,
                        modifiers: Modifiers {
                            control: true,
                            ..Modifiers::default()
                        },
                    }
                ),
                (
                    5,
                    InputEvent::Key {
                        key: "7".into(),
                        pressed: false,
                        modifiers: Modifiers::default(),
                    }
                ),
                (
                    6,
                    InputEvent::MouseWheel {
                        delta: WheelDelta::Lines(point(0.0, -3.0)),
                        modifiers: Modifiers::default(),
                    }
                ),
            ],
            "egui's Copy is left out"
        );
        assert!(parse_input("not json").is_err());
    }

    #[test]
    fn a_script_runs_commands_at_their_frames_and_a_shot_defaults_to_frame_60() {
        let automation = Automation::parse(
            Some(r#"10 help.about; 20 tab.find {"tab":"focused","text":"love"};bad; x y"#),
            None,
            None,
            Some("out.ppm"),
            None,
        );
        assert_eq!(
            automation.script,
            [
                (10, "help.about".to_string(), serde_json::json!({})),
                (
                    20,
                    "tab.find".to_string(),
                    serde_json::json!({"tab": "focused", "text": "love"})
                ),
            ]
        );
        assert_eq!(
            automation.shot,
            Some((SHOT_FRAME, PathBuf::from("out.ppm")))
        );
        let at = Automation::parse(None, None, None, Some("o.ppm"), Some("100"));
        assert_eq!(at.shot, Some((100, PathBuf::from("o.ppm"))));
    }

    #[test]
    fn steps_parse_as_egui_s_and_refuse_unknown_fields() {
        let steps = Steps::parse(
            r#"[{"when":"Ready","shot":"r.ppm"},{"click":"Go","after_secs":2.0,"after_file":"go"}]"#,
        )
        .unwrap();
        assert_eq!(steps.queue.len(), 2);
        assert_eq!(steps.queue[1].after_secs, 2.0);
        assert!(Steps::parse(r#"[{"press":"Go"}]"#).is_err());
    }
}
