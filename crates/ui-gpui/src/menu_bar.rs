//! The menu bar (#226): the app's name, the menus (File · Edit · View · Go · Tools · Window ·
//! Help, [`obs_engine::MENUS`]), the toolbar's Launchers when it is at the Top (#141), and on
//! the right Home (#178), Today's reading (#147) and the Command box (#139). The egui app's
//! `Shell::menu_bar`.
//!
//! On macOS the menu bar is the window's title bar (#297): the window's content fills it to the
//! top edge, the system draws only the traffic lights over its start, which is left room for
//! them (none in full screen), and dragging its empty space moves the window, double-clicking it
//! zooms or minimizes it, as the system's setting says. Elsewhere the window keeps the system's
//! own title bar.

use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, Context, FontWeight, KeyDownEvent, MouseButton, Window, WindowControlArea,
    div, px,
};
use obs_engine::{MENUS, PlanDate, TabKind, ToolbarPosition, TourTarget};
use serde_json::json;

use crate::Shell;
use crate::components::WithTip as _;
use crate::icons::Icon;
use crate::menus::{self, Host};
use crate::theme::{self, Look};
use crate::tokens::{self, rgba, size, space, text};
use crate::tour::Spot;

/// Whether the window's menu bar is its title bar: on macOS (#297). The main window is opened
/// so, and the Shell draws so, unless told otherwise ([`Shell::set_unified_title_bar`]).
pub const UNIFIED_TITLE_BAR: bool = cfg!(target_os = "macos");

/// The traffic lights' height, in the system's points.
const LIGHT: f32 = 14.0;

/// Where the system draws the traffic lights (macOS) over a menu bar `bar` points tall: from
/// the left, centred on it.
pub fn traffic_light_position(bar: f32) -> gpui_kit::Point<gpui_kit::Pixels> {
    gpui_kit::point(px(9.0), px((bar - LIGHT) / 2.0))
}

/// The menu bar's height at `look`'s Interface size: the system's title bar's at least.
pub fn menu_bar_height(look: &Look) -> f32 {
    look.pt(tokens::TITLE_BAR_HEIGHT)
        .max(tokens::TITLE_BAR_HEIGHT)
}

/// The app's name at the menu bar's start.
pub const APP_NAME: &str = "Open Bible";

/// A menu's trigger, about as wide as its title: for fitting the toolbar beside the menus.
fn title_width(title: &str) -> f32 {
    title.chars().count() as f32 * 8.0 + 2.0 * space::M
}

/// What the menu bar's Today's reading button shows for the Reading plan it follows: its
/// label, and whether a click opens the Reading (else it opens Reading plans).
pub fn todays_reading_label(plan: &obs_engine::ReadingPlan, today: PlanDate) -> (String, bool) {
    let due = plan.due_on(today);
    let unread: Vec<&str> = due
        .iter()
        .filter(|r| !r.read)
        .map(|r| r.label.as_str())
        .collect();
    if !unread.is_empty() {
        (format!("Today: {}", unread.join("; ")), true)
    } else if !due.is_empty() {
        ("Today's reading".to_string(), false)
    } else if plan.behind_days(today) > 0 {
        let next = plan.todays_reading(today).map_or("", |r| &r.label);
        (format!("Next: {next}"), true)
    } else {
        let next = plan.next_day(today).map(PlanDate::short_label);
        (format!("Next reading: {}", next.unwrap_or_default()), false)
    }
}

impl Shell {
    /// Draw the menu bar as the window's title bar (`on`, as on macOS: room for the traffic
    /// lights, its empty space the window's to drag) or under the system's own (#297). Tests
    /// draw either on any platform; the window itself is made as the platform's
    /// [`UNIFIED_TITLE_BAR`] says.
    pub fn set_unified_title_bar(&mut self, on: bool) {
        self.unified_title_bar = on;
    }

    /// Whether the menu bar is drawn as the window's title bar.
    pub fn unified_title_bar(&self) -> bool {
        self.unified_title_bar
    }

    /// Where the traffic lights were last put, centred on the menu bar (macOS, #297).
    pub fn traffic_lights_at(&self) -> Option<gpui_kit::Point<gpui_kit::Pixels>> {
        self.traffic_lights_at
    }

    /// Whether the menu bar is the title bar now: not in full screen, which has none.
    fn title_bar_now(&self, window: &Window) -> bool {
        self.unified_title_bar && !window.is_fullscreen()
    }

    /// The traffic lights' room at the menu bar's start, in the system's points: none where
    /// the system draws its own title bar, or in full screen.
    pub fn traffic_lights(&self, window: &Window) -> f32 {
        if self.title_bar_now(window) {
            size::TRAFFIC_LIGHTS
        } else {
            0.0
        }
    }

    /// Keep the traffic lights centred on the menu bar, `bar` points tall at the Interface
    /// size: the system draws them where the window was opened asking, at 100 %.
    fn centre_traffic_lights(&mut self, bar: f32, window: &Window) {
        if !self.unified_title_bar {
            return;
        }
        let at = traffic_light_position(bar);
        if self.traffic_lights_at == Some(at) {
            return;
        }
        self.traffic_lights_at = Some(at);
        #[cfg(target_os = "macos")]
        window.set_traffic_light_position(at);
        #[cfg(not(target_os = "macos"))]
        let _ = window;
    }

    /// Today's reading (#147): the first plan with something to read today (or missed), one
    /// click from opening it (Ctrl/Cmd-click: in a new split); "Behind by N days" opens
    /// Reading plans. None without a plan. The egui app's `todays_reading_button`.
    fn todays_reading(&self, look: &Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ch = look.chrome;
        let today = self.session.plan_today();
        let plan = self.session.toolbar_plan()?;
        let id = plan.id;
        let behind = plan.behind_days(today);
        let done = !plan.due_on(today).is_empty() && plan.due_on(today).iter().all(|r| r.read);
        let (label, open) = todays_reading_label(plan, today);
        let tip: gpui_kit::SharedString = if open {
            format!("{} — open in its Bible", plan.name).into()
        } else {
            "Open Reading plans".into()
        };
        let icon = if open {
            Icon::ReadingPlans
        } else {
            Icon::CheckCircle
        };
        let shown: gpui_kit::SharedString = label.clone().into();
        let button = menus::trigger(
            "todays-reading",
            // The check that says today's Readings are done is an image a screen reader skips.
            if done {
                "Today's reading, done".to_string()
            } else {
                label
            },
            look,
        )
        .gap(px(look.pt(space::XS)))
        .with_tip(tip)
        .child(icon.element(look.pt(size::ICON), rgba(ch.verdigris)))
        .child(div().child(shown.clone()).test_text(shown))
        .on_click(cx.listener(move |s, e: &gpui_kit::ClickEvent, _, cx| {
            if open {
                let split = e.modifiers().secondary(cx);
                s.run_in(
                    cx,
                    "reading_plan.open",
                    &json!({ "plan": id, "split": split }),
                );
            } else {
                s.run_in(cx, "tool.reading_plans", &json!({}));
            }
        }));
        let this = cx.weak_entity();
        Some(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .child(button)
                .when(behind > 0, |d| {
                    d.child(crate::home::behind_link(
                        "todays-reading-behind",
                        behind,
                        &this,
                        look,
                    ))
                })
                .into_any_element(),
        )
    }

    /// The menu bar's row.
    pub(crate) fn menu_bar(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let lead = self.traffic_lights(window);
        let bar_height = menu_bar_height(look);
        self.centre_traffic_lights(bar_height, window);
        let title_bar = self.title_bar_now(window);
        let host = Host {
            shell: cx.weak_entity(),
            open: Vec::new(),
        };
        let mut menus_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::XXS)));
        // F6 puts the keyboard on the first menu (#504).
        let first_menu = self.areas.menus(cx);
        for (i, menu) in MENUS.iter().enumerate() {
            let trigger = menus::trigger(
                gpui_kit::ElementId::Name(format!("menu-{}", menu.title).into()),
                menu.title,
                look,
            )
            .when(i == 0, |b| b.track_focus(&first_menu))
            .child(menu.title);
            let name: gpui_kit::SharedString = menu.title.into();
            let menu_look = look.clone();
            let across = cx.weak_entity();
            let opened = cx.weak_entity();
            // ← and → close this menu and open the one beside it.
            let keys: menus::MenuKeys = Box::new(move |e: &KeyDownEvent, _, cx| {
                let k = &e.keystroke;
                if k.modifiers.modified() {
                    return;
                }
                let step = match k.key.as_str() {
                    "right" => 1,
                    "left" => MENUS.len() - 1,
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(shell) = across.upgrade() {
                    shell.update(cx, |s, cx| {
                        s.menu_bar_open = Some((i + step) % MENUS.len());
                        cx.notify();
                    });
                }
            });
            menus_row = menus_row.child(
                menus::popover_keyed(
                    gpui_kit::ElementId::Name(format!("menu-bar-{}", menu.title).into()),
                    trigger,
                    Anchor::TopLeft,
                    host.clone(),
                    Some(keys),
                    // The rows are made while the menu is open (some read the User database).
                    move |host, window, cx| {
                        let entries = menus::host_entries(host, menu.items, cx);
                        menus::menu_column(name, entries, host, &menu_look, window)
                    },
                )
                // Open while the Shell says so, so ← and → can move between the menus.
                .open(self.menu_bar_open == Some(i))
                .on_open_change(move |open, _, cx| {
                    let open = *open;
                    if let Some(shell) = opened.upgrade() {
                        shell.update(cx, |s, cx| {
                            if open {
                                s.menu_bar_open = Some(i);
                            } else if s.menu_bar_open == Some(i) {
                                s.menu_bar_open = None;
                            }
                            cx.notify();
                        });
                    }
                }),
            );
        }
        let home_open = (self.session.workspace.focused())
            .and_then(|t| self.session.workspace.tab(t))
            .is_some_and(|t| t.kind == TabKind::Home);
        let home_tip = menus::with_key(
            &self.session,
            "Today's reading, where you left off, Quick start and your library",
            "home.open",
        );
        let home = menus::trigger("home-button", crate::home::HOME_BUTTON, look)
            .selected(home_open)
            .gap(px(look.pt(space::XS)))
            .with_tip(home_tip)
            .child(Icon::Home.element(look.pt(size::ICON), rgba(ch.muted)))
            .child("Home")
            // The tour's Home Coach mark points at it (#218).
            .children(self.tour_ui.mark(Spot::Target(TourTarget::Home, true)))
            .on_click(cx.listener(|s, _, _, cx| {
                s.run_in(cx, "home.open", &json!({}));
            }));
        let todays_reading = self.todays_reading(look, cx);
        // Its room: about as wide as its label, its icon and the behind link.
        let todays_room = (self.session.toolbar_plan())
            .map(|p| {
                let today = self.session.plan_today();
                let (label, _) = todays_reading_label(p, today);
                let behind = if p.behind_days(today) > 0 { 140.0 } else { 0.0 };
                label.chars().count() as f32 * 8.0 + size::ICON + 2.0 * space::M + behind
            })
            .unwrap_or(0.0);
        let command_box = self.command_box_field(look, window, cx);
        // egui's `menu_bar` gives the Launchers the room its right side (Home, Today's reading,
        // the Command box) leaves, as laid out in the last frame (#480): here the width between
        // the menus and Home, less egui's three item spacings (one after its menus, two in its
        // `reserve`). Before the first layout, an estimate of it.
        let measured = self.launcher_room.get();
        let room = if measured > 0.0 {
            measured - look.pt(3.0 * space::XS)
        } else {
            let width = window.viewport_size().width.as_f32();
            let reserve = lead
                + look.pt(2.0 * tokens::inset::MENU_BAR.0
                    + 120.0
                    + MENUS.iter().map(|m| title_width(m.title)).sum::<f32>()
                    + 90.0
                    + size::FIELD_WIDE
                    + todays_room
                    + 6.0 * space::M);
            width - reserve
        };
        let toolbar = self
            .toolbar_at(ToolbarPosition::Top)
            .then(|| self.toolbar_strip(room.max(0.0), look, window, cx));
        // Empty menu bar space: on macOS the title bar's, dragging the window (not in full
        // screen, where a zoom asked for would be applied on leaving it).
        let empty = div()
            .id("menu-bar-space")
            .flex_1()
            .h_full()
            .when(title_bar, |d| {
                d.window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |e, window, _| {
                        if e.click_count == 2 {
                            window.titlebar_double_click();
                        }
                    })
            });
        div()
            .id("menu-bar")
            .key_context(crate::keyboard::MENU_BAR_CONTEXT)
            .role(gpui_kit::Role::MenuBar)
            .aria_label(gpui_kit::SharedString::from("Menu bar"))
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .h(px(bar_height))
            .pl(px(lead + look.pt(tokens::inset::MENU_BAR.0)))
            .pr(px(look.pt(tokens::inset::MENU_BAR.0)))
            .gap(px(look.pt(space::M)))
            .bg(rgba(ch.surface))
            .border_b_1()
            .border_color(rgba(ch.rule))
            // The tour's toolbar Coach mark rings the menu bar, with the toolbar (#218).
            .children(self.tour_ui.mark(Spot::Target(TourTarget::Toolbar, false)))
            .child(
                div()
                    .font_family(theme::DISPLAY_FAMILY)
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(look.pt(text::TITLE)))
                    .text_color(rgba(ch.ink))
                    .child(APP_NAME)
                    .test_text(APP_NAME),
            )
            .child(div().w(px(look.pt(space::S))))
            .child(menus_row)
            // The Launchers and the empty space, as wide as the bar leaves them (measured for
            // the next frame's Launchers, whatever they take).
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::M)))
                    .child(measure_width(&self.launcher_room))
                    .children(toolbar)
                    .child(empty),
            )
            .child(home)
            .children(todays_reading)
            .child(command_box)
            .test_support()
            .into_any_element()
    }
}

/// A box of no height across the top of its parent that keeps the width its parent was laid
/// out at in `cell` (asking for another frame when it changed).
fn measure_width(cell: &std::rc::Rc<std::cell::Cell<f32>>) -> impl IntoElement {
    let cell = cell.clone();
    gpui_kit::canvas(
        move |bounds, window, _| crate::user_guide::measured_width(&cell, bounds, window),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .w_full()
    .h(px(0.0))
}
