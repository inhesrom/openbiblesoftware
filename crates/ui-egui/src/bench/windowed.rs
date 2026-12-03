//! The windowed bench's egui side (#384): the Shell in a real window, driven frame by frame by
//! a script the app gives (`openbible --bench-windowed --ui egui`, `cargo xtask bench
//! --windowed`), as the GPUI side does (`obs_ui_gpui::windowed_bench`).
//!
//! The Shell opens the given Bibles side by side, each in a Panel of its own, all in Link set
//! A, the first leading. Each frame starts as eframe hands it its input: the script reads the
//! time, when the last frame's UI pass ended and whether the Panels have settled, then
//! scrolls the leader (trackpad wheel events over its pane, applied in full the frame they
//! arrive) or jumps it (`tab.go`); the followers follow as they do for a user. A repaint is
//! asked for every frame, until the script says it is done.
//!
//! Also the windowed library: four synthetic Bibles of the egui bench's
//! ([`write_library`]).

use std::path::Path;
use std::time::{Duration, Instant};

use obs_engine::{Session, TabId};
use obs_scripture::Book;
use serde_json::json;

use crate::Shell;

/// What the windowed bench opens.
pub struct WindowedBench {
    /// Over a library of the Bibles; its appearance as the bench wants it (Light, motion
    /// reduced).
    pub session: Session,
    /// The Bibles' Resource ids, the leader first.
    pub bibles: Vec<String>,
    /// The window's size, in points.
    pub size: (f32, f32),
}

/// One frame, as the script sees it at its start, before the Shell's UI pass.
pub struct BenchFrame<'a> {
    /// When this frame began.
    pub started: Instant,
    /// When the last frame's UI pass ended.
    pub last_painted: Option<Instant>,
    /// When the first frame's UI pass ended.
    pub first_painted: Option<Instant>,
    /// eframe's CPU time of the last frame: the UI pass, tessellation and the GL calls, not
    /// the buffer swap.
    pub last_frame_cpu: Option<Duration>,
    /// What the reading panes laid out on the UI thread in the last frame, all together (each
    /// pane within its own budget, as in the app).
    pub last_ui_layout: Option<Duration>,
    /// The window's drawn size, in points, as of the last frame (a tiling desktop may not give
    /// the size asked).
    pub window_size: Option<(f32, f32)>,
    shell: &'a mut Shell,
    tabs: &'a [TabId],
    input: &'a mut egui::RawInput,
    wheel_active: &'a mut bool,
    scrolled: bool,
}

impl BenchFrame<'_> {
    fn view(&self, tab: TabId) -> Option<&crate::view::ReadingView> {
        self.shell.reading_view(tab)
    }

    /// Every Bible's Tab is open and was drawn showing text, none of it a placeholder, none
    /// still following.
    pub fn ready(&mut self) -> bool {
        self.tabs.len() > 1 && self.panes_settled(true)
    }

    /// Every follower (each Tab but the leader's) shows its place: not waiting for a layout to
    /// follow to, no placeholder drawn.
    pub fn followers_settled(&mut self) -> bool {
        self.panes_settled(false)
    }

    fn panes_settled(&self, leader_too: bool) -> bool {
        let skip = usize::from(!leader_too);
        self.tabs.iter().skip(skip).all(|tab| {
            self.view(*tab)
                .is_some_and(|v| v.drew_all_text() && !v.is_following())
        })
    }

    /// Scroll the leader `dy` points down (up when negative), as trackpad wheel events over
    /// its pane.
    pub fn scroll(&mut self, dy: f32) {
        let Some([l, t, r, b]) = self
            .tabs
            .first()
            .and_then(|tab| self.view(*tab))
            .map(|v| v.pane_rect)
        else {
            return;
        };
        if !*self.wheel_active {
            let at = egui::pos2((l + r) / 2.0, (t + b) / 2.0);
            self.input.events.push(egui::Event::PointerMoved(at));
            self.input.events.push(wheel(0.0, egui::TouchPhase::Start));
            *self.wheel_active = true;
        }
        self.input.events.push(wheel(dy, egui::TouchPhase::Move));
        self.scrolled = true;
    }

    /// Go to `reference` in the leader (`tab.go`); its Link set follows. Whether it went.
    pub fn jump(&mut self, reference: &str) -> bool {
        let Some(&leader) = self.tabs.first() else {
            return false;
        };
        self.shell
            .run("tab.go", &json!({ "tab": leader.0, "text": reference }))
            .is_some()
    }
}

fn wheel(dy: f32, phase: egui::TouchPhase) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -dy),
        phase,
        source: egui::MouseWheelSource::Trackpad,
        modifiers: egui::Modifiers::default(),
    }
}

/// The script: called at the start of every frame; returns whether to go on.
pub type Script = Box<dyn FnMut(&mut BenchFrame<'_>) -> bool>;

struct BenchApp {
    app: crate::App,
    tabs: Vec<TabId>,
    script: Script,
    wheel_active: bool,
    last_painted: Option<Instant>,
    first_painted: Option<Instant>,
    last_frame_cpu: Option<Duration>,
    last_ui_layout: Option<Duration>,
    window_size: Option<(f32, f32)>,
    done: bool,
}

impl eframe::App for BenchApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let started = Instant::now();
        if !self.done {
            let last_frame_cpu = self.last_frame_cpu;
            let mut frame = BenchFrame {
                started,
                last_painted: self.last_painted,
                first_painted: self.first_painted,
                last_frame_cpu,
                last_ui_layout: self.last_ui_layout,
                window_size: self.window_size,
                shell: &mut self.app.shell,
                tabs: &self.tabs,
                input,
                wheel_active: &mut self.wheel_active,
                scrolled: false,
            };
            let go_on = (self.script)(&mut frame);
            let scrolled = frame.scrolled;
            if !scrolled && self.wheel_active {
                input.events.push(wheel(0.0, egui::TouchPhase::End));
                self.wheel_active = false;
            }
            if !go_on {
                self.done = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        eframe::App::raw_input_hook(&mut self.app, ctx, input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // eframe tells the last frame's CPU time in this one.
        self.last_frame_cpu = frame
            .info()
            .cpu_usage
            .map(|secs| Duration::from_secs_f32(secs.max(0.0)));
        eframe::App::ui(&mut self.app, ui, frame);
        let end = Instant::now();
        // Every pane draws each frame (all four are in view), so their last frames are this
        // one's.
        let shell = &self.app.shell;
        self.last_ui_layout = Some(
            (self.tabs.iter())
                .filter_map(|tab| shell.reading_view(*tab)?.drawn_stats())
                .map(|s| s.sync_layout)
                .sum(),
        );
        let drawn = ui.ctx().viewport_rect().size();
        self.window_size = Some((drawn.x, drawn.y));
        self.first_painted.get_or_insert(end);
        self.last_painted = Some(end);
        if !self.done {
            ui.ctx().request_repaint();
        }
    }
}

/// Open the window and run `script` frame by frame until it says it is done; then the window
/// closes. Returns an error when a Bible's Tab could not be opened or eframe failed.
pub fn run(bench: WindowedBench, script: Script) -> Result<(), String> {
    let mut shell = Shell::new(bench.session);
    shell.run("tour.skip", &json!({}));
    let mut tabs = Vec::new();
    for (k, id) in bench.bibles.iter().enumerate() {
        let tab = shell
            .run("resource.open", &json!({ "id": id, "split": k > 0 }))
            .and_then(|v| v["tab"].as_u64())
            .map(TabId)
            .ok_or_else(|| format!("{id} did not open"))?;
        shell.run("tab.link", &json!({ "tab": tab.0, "set": "A" }));
        tabs.push(tab);
    }
    if let Some(&first) = tabs.first() {
        shell.session_mut().workspace.focus(first);
        shell.apply_effects();
    }
    let app = crate::App {
        shell,
        styled: false,
        frame: 0,
        script: Vec::new(),
        input_script: Vec::new(),
        shot: None,
        steps: crate::steps::Steps::default(),
        offer_starter: false,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(crate::APP_TITLE)
            .with_inner_size([bench.size.0, bench.size.1]),
        ..Default::default()
    };
    let mut app = Some(BenchApp {
        app,
        tabs,
        script,
        wheel_active: false,
        last_painted: None,
        first_painted: None,
        last_frame_cpu: None,
        last_ui_layout: None,
        window_size: None,
        done: false,
    });
    eframe::run_native(
        crate::APP_TITLE,
        options,
        Box::new(move |_cc| {
            let app = app.take().ok_or("the bench app was made twice")?;
            Ok(Box::new(app) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| e.to_string())
}

/// The windowed library's Bibles, the leader first: two whole English Bibles of verses of
/// 15–35 words (the first with Strong's numbers, as the KJV with Strong's), a Hebrew Torah of
/// TAHOT's size and a third English Bible, shorter verses.
pub const BIBLES: [&str; 4] = ["bench-kjv", "bench-web", "bench-hot", "bench-asv"];

/// Write the windowed library's four Bibles ([`BIBLES`]) to `dir`.
pub fn write_library(dir: &Path) -> Result<(), String> {
    let books: Vec<Book> = Book::ALL.to_vec();
    let made = [
        super::library::english_bible("bench-kjv", "BKJV", &books, 15..35, true, 0x6b6a76),
        super::library::english_bible("bench-web", "BWEB", &books, 15..35, false, 0x776562),
        super::library::hebrew_bible(),
        super::library::english_bible("bench-asv", "BASV", &books, 10..30, false, 0x617376),
    ];
    let resources: Vec<obs_model::Resource> = made
        .into_iter()
        .map(|r| r.ok_or_else(|| "a windowed bench Bible is invalid".to_string()))
        .collect::<Result<_, _>>()?;
    super::library::write_library(dir, &resources)
}
