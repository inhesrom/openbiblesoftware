//! Settings (#213, Ctrl+,) on GPUI, the egui app's `shell/settings_tab.rs`: every preference
//! in one place, under its section, with the search box in the Tab's header. Each Setting is
//! drawn from [`obs_engine::SETTINGS`] and changed only by running the command the View menu,
//! the toolbar, Home or Search already run for it, so a change applies at once everywhere; its
//! Reset link runs `settings.reset`. Help → Keyboard shortcuts is embedded in its section (the
//! same rows, filtered by the same search: [`crate::keys`]).
//!
//! A [`SettingsPage`] draws a Settings Tab, or a Keyboard shortcuts Tab (#177), one per Tab,
//! kept on the Shell while the Tab is open and made again with the window showing the Tab
//! when it is floated or docked (#388). The search is the Tab header's Filter box
//! ([`Shell::tab_filter`]). [`SettingsUi`] holds what the windows that change how the app looks
//! share across frames (#396): the Setting asking Clear or Cancel, the bindings being
//! recorded, and the Text size sliders.
//!
//! The Notebooks' Show in text is read from the User database when the page is made, when its
//! Tab is focused again and when the engine's annotation revision moves (a toggle, its Reset,
//! undo, the Notes Tool), never every frame.

use std::collections::{BTreeMap, HashMap};

use gpui_kit::base::slider::{SliderEvent, SliderScale, SliderState};
use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, DispatchPhase, ElementId, Entity, EntityId, FocusHandle,
    HitboxBehavior, Pixels, Render, ScrollDelta, ScrollEvent, ScrollHandle, SharedString,
    WeakEntity, Window, canvas, div, point, px,
};
use obs_engine::appearance::{SCROLL_SPEED_MAX, SCROLL_SPEED_MIN, scroll_speed_label};
use obs_engine::{FontSlot, SETTINGS, Session, Setting, SettingKind, SettingsSection, TabId};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::keys::{self, Bindings};
use crate::menus::with_key;
use crate::theme::Look;
use crate::tokens::{rgba, size, space, text};

/// The Settings Tab's heading.
pub const TITLE: &str = "Settings";

/// The line under the heading.
pub const INTRO: &str = "Every preference in one place. Changes apply at once and are kept in \
                         the User database; Reset puts one back to its default.";

/// "No setting matches “…”."
pub fn no_match(query: &str) -> String {
    format!("No setting matches “{query}”.")
}

/// "No shortcut matches “…”."
pub fn no_shortcut_match(query: &str) -> String {
    format!("No shortcut matches “{query}”.")
}

/// What the windows that change how the app looks share across frames (#396).
#[derive(Default)]
pub struct SettingsUi {
    /// Each Settings and Keyboard shortcuts Tab's page, and the Tab's view it was made for
    /// ([`Shell::sync_settings_pages`]).
    pub(crate) pages: BTreeMap<TabId, (EntityId, Entity<SettingsPage>)>,
    /// The Privacy and data action waiting for Clear or Cancel.
    pub(crate) confirming: Option<&'static str>,
    /// The bindings being recorded and their conflicts (#177).
    pub(crate) keys: keys::KeysUi,
    /// Each Tab's Text size slider (#292), for its ⋯ menu and Aa popover.
    pub(crate) text_sliders: HashMap<TabId, Entity<SliderState>>,
    /// The Highlight styles window (#181), while it is open.
    pub(crate) styles: Option<Entity<crate::highlight_styles::StylesWindow>>,
    /// The Visual filters window (#211), while it is open.
    pub(crate) filters: Option<Entity<crate::visual_filters::FiltersWindow>>,
    /// The fonts loaded for the current choices, and the Fonts window (#138).
    pub(crate) fonts: crate::fonts::FontsUi,
    /// The Theme editor (#224), while it is open.
    pub(crate) theme_editor: Option<Entity<crate::theme_editor::ThemeEditor>>,
    /// The role whose colour a Theme editor picker is being dragged in: shown at once, saved
    /// when the pointer is let go, even after the picker or the Theme editor has closed
    /// (egui's `dragging`, kept on the app's state).
    pub(crate) theme_dragging: Option<obs_engine::ThemeRole>,
}

impl Shell {
    /// The Settings Tab's state across frames.
    pub fn settings_ui(&self) -> &SettingsUi {
        &self.settings_ui
    }

    /// A main window frame begins: the chosen fonts are applied, the closed Tabs' pages,
    /// filters and sliders dropped, and recording a key stops if it records in this window and
    /// its rows were not drawn in its last frame, or if its window is gone (a floating window
    /// closed: [`Self::keys_frame`] no longer runs there).
    pub(crate) fn settings_frame(&mut self, window: &Window, cx: &mut Context<Self>) {
        let main = window.window_handle();
        let gone = self.settings_ui.keys.recording_in.is_some_and(|w| {
            w != main
                && !(self.floating_windows().into_iter())
                    .any(|f| self.floating_window(f) == Some(w))
        });
        if gone {
            self.settings_ui.keys.stop();
        }
        self.keys_frame(window);
        self.apply_fonts(cx);
        let ws = &self.session.workspace;
        let ui = &mut self.settings_ui;
        ui.pages.retain(|t, _| {
            ws.tab(*t).is_some_and(|t| {
                matches!(
                    t.kind,
                    obs_engine::TabKind::Settings | obs_engine::TabKind::KeyboardShortcuts
                )
            })
        });
        ui.text_sliders.retain(|t, _| ws.tab(*t).is_some());
        self.tab_filters.retain(|t, _| ws.tab(*t).is_some());
    }

    /// Window `window`'s frame begins (the main one's or a floating one's): recording a key in
    /// it stops if its rows were not drawn in its last frame.
    pub(crate) fn keys_frame(&mut self, window: &Window) {
        self.settings_ui.keys.begin_frame(window.window_handle());
    }

    /// A page for each Settings and Keyboard shortcuts Tab window `in_window` (none: the main
    /// one) shows, made with that window, as [`Self::sync_search_tools`] makes a Search Tab's
    /// Tool (#388): a Tab floated or docked gets one made with its new window.
    pub(crate) fn sync_settings_pages(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let views = match in_window {
            None => &self.map.views,
            Some(w) => match self.windows.docks.iter().find(|d| d.id == w) {
                Some(d) => &d.map.views,
                None => return,
            },
        };
        let here: Vec<(TabId, bool, EntityId)> = (self.session.workspace.tabs())
            .filter_map(|t| {
                let keys_only = match t.kind {
                    obs_engine::TabKind::Settings => false,
                    obs_engine::TabKind::KeyboardShortcuts => true,
                    _ => return None,
                };
                views.get(&t.id).map(|v| (t.id, keys_only, v.entity_id()))
            })
            .collect();
        for (tab, keys_only, view) in here {
            if (self.settings_ui.pages.get(&tab)).is_some_and(|(v, _)| *v == view) {
                continue;
            }
            let shell = cx.weak_entity();
            let page = cx.new(|cx| SettingsPage::new(shell, tab, keys_only, window, cx));
            self.settings_ui.pages.insert(tab, (view, page));
        }
    }

    /// The page of Settings or Keyboard shortcuts Tab `tab`.
    pub fn settings_page(&self, tab: TabId) -> Option<&Entity<SettingsPage>> {
        self.settings_ui.pages.get(&tab).map(|(_, page)| page)
    }

    /// The appearance windows that are open (#396), over the Workspace without blocking it:
    /// each at the top of the window, the Fonts window in its middle (as egui's).
    pub(crate) fn appearance_windows(&mut self, look: &Look) -> Vec<AnyElement> {
        // Each one open is drawn: one closed gives the keyboard back (#432).
        for (open, title) in self.appearance_windows_open() {
            if open {
                self.dialog_keyboard.drawn(title);
            }
        }
        let mut out = Vec::new();
        let ui = &self.settings_ui;
        if let Some(w) = &ui.fonts.window {
            out.push((w.clone().into_any_element(), true));
        }
        if let Some(w) = &ui.styles {
            out.push((w.clone().into_any_element(), false));
        }
        if let Some(w) = &ui.filters {
            out.push((w.clone().into_any_element(), false));
        }
        if let Some(w) = &ui.theme_editor {
            out.push((w.clone().into_any_element(), false));
        }
        out.into_iter()
            .map(|(w, centred)| {
                let place = div().absolute().left(px(0.0)).right(px(0.0)).flex();
                if centred {
                    place.top(px(0.0)).bottom(px(0.0)).items_center()
                } else {
                    place.top(px(look.pt(size::DIALOG_TOP)))
                }
                .justify_center()
                .child(w)
                .into_any_element()
            })
            .collect()
    }

    /// The title of the open appearance window in front (the last drawn), if any.
    pub(crate) fn front_appearance_window(&self) -> Option<&'static str> {
        (self.appearance_windows_open().into_iter()).find_map(|(open, title)| open.then_some(title))
    }

    /// Whether each appearance window is open, front first.
    fn appearance_windows_open(&self) -> [(bool, &'static str); 5] {
        let ui = &self.settings_ui;
        [
            (ui.theme_editor.is_some(), crate::theme_editor::TITLE),
            (ui.filters.is_some(), crate::visual_filters::TITLE),
            (ui.styles.is_some(), crate::highlight_styles::TITLE),
            (ui.fonts.window.is_some(), crate::fonts::TITLE),
            // Copy verses is drawn before them (#154, #395).
            (self.copy_ui.window.is_some(), crate::copy_verses::TITLE),
        ]
    }

    /// Close the appearance window named `title`; the keyboard goes back where it was when
    /// the window opened ([`crate::dialogs`]).
    pub(crate) fn close_appearance_window(
        &mut self,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ui = &mut self.settings_ui;
        let closed = match title {
            crate::highlight_styles::TITLE => ui.styles.take().map(|w| w.read(cx).focus.clone()),
            crate::visual_filters::TITLE => ui.filters.take().map(|w| w.read(cx).focus.clone()),
            crate::fonts::TITLE => ui.fonts.window.take().map(|w| w.read(cx).focus.clone()),
            crate::theme_editor::TITLE => ui.theme_editor.take().map(|w| w.read(cx).focus.clone()),
            crate::copy_verses::TITLE => {
                (self.copy_ui.window.take()).map(|w| w.read(cx).focus.clone())
            }
            _ => None,
        };
        // Copy verses never took the keyboard (as egui's): one left in it goes to the window.
        // The others give it back where it was when they opened (`crate::dialogs`).
        if title == crate::copy_verses::TITLE
            && closed.is_some_and(|f| f.contains_focused(window, cx))
        {
            window.blur(cx);
        }
        cx.notify();
    }

    /// The appearance windows' Effects (#396): open a window.
    pub(crate) fn show_appearance_window(
        &mut self,
        effect: &obs_engine::Effect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match effect {
            obs_engine::Effect::ShowHighlightStyles => {
                crate::highlight_styles::open(self, window, cx);
            }
            obs_engine::Effect::ShowVisualFilters => {
                crate::visual_filters::open(self, window, cx);
            }
            obs_engine::Effect::ShowFonts => {
                crate::fonts::open(self, window, cx);
            }
            obs_engine::Effect::ShowThemeEditor => {
                crate::theme_editor::open(self, window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// The Theme editor, while it is open.
    pub fn theme_editor(&self) -> Option<&Entity<crate::theme_editor::ThemeEditor>> {
        self.settings_ui.theme_editor.as_ref()
    }

    /// The Visual filters window, while it is open.
    pub fn filters_window(&self) -> Option<&Entity<crate::visual_filters::FiltersWindow>> {
        self.settings_ui.filters.as_ref()
    }

    /// The Highlight styles window, while it is open.
    pub fn styles_window(&self) -> Option<&Entity<crate::highlight_styles::StylesWindow>> {
        self.settings_ui.styles.as_ref()
    }

    /// A Setting that asks first was run from the Command box (Clear History, #226): Settings
    /// Tab `tab` shows only it, asking Clear or Cancel.
    pub(crate) fn confirm_setting(&mut self, tab: TabId, setting: &'static str) {
        let Some(found) = obs_engine::setting_by_id(setting) else {
            return;
        };
        self.set_tab_filter(tab, found.label);
        self.settings_ui.confirming = Some(found.id);
    }
}

/// A command a row asks for.
type Run = (&'static str, Value);

/// Run `run` from a page's control, with the Shell.
fn run_on(shell: &WeakEntity<Shell>, (id, params): Run, cx: &mut App) {
    if let Some(shell) = shell.upgrade() {
        shell.update(cx, |s, cx| {
            if id.starts_with("keys.") {
                s.run_key_action(id, &params, cx);
            } else {
                s.run_in(cx, id, &params);
            }
        });
    }
}

/// `{ param: on }`, or nothing for a command that toggles.
fn toggle_params(param: Option<&'static str>, on: bool) -> Value {
    match param {
        Some(name) => {
            let mut m = serde_json::Map::new();
            m.insert(name.to_string(), Value::Bool(on));
            Value::Object(m)
        }
        None => json!({}),
    }
}

/// The font a slot draws with now: the chosen one, or the bundled one.
pub fn font_name(session: &Session, slot: FontSlot) -> String {
    match session.fonts.get(slot) {
        Some(c) if c.style == "Regular" => c.family.clone(),
        Some(c) => format!("{} {}", c.family, c.style),
        None => match slot {
            FontSlot::Interface => "Bundled".to_string(),
            _ => format!("{} (bundled)", slot.bundled_family()),
        },
    }
}

/// Whether the Setting's row is shown for `query`: it matches, or for Keyboard shortcuts any
/// binding does (the section then lists those).
fn shown(shell: &Shell, setting: &Setting, query: &str) -> bool {
    obs_engine::setting_matches(shell.session(), setting, query)
        || (matches!(setting.kind, SettingKind::KeyboardShortcuts)
            && !query.is_empty()
            && shell.any_binding_matches(query))
}

/// One Setting's row, read from the Session before drawing.
struct Row {
    setting: &'static Setting,
    /// Whether it has its default (`None`: no Reset, or unknown).
    is_default: Option<bool>,
    value: Shown,
}

/// What a row's control shows.
enum Shown {
    Toggle(bool),
    Choice(
        Vec<(&'static str, &'static str)>,
        &'static str,
        Option<String>,
    ),
    TextSize(f32, [String; 2]),
    ScrollSpeed(f32),
    ResourceSizes(Vec<(String, String, f32)>),
    Font(String),
    Notebooks(Result<Vec<obs_engine::Notebook>, String>),
    Text(String, Option<Run>, &'static str),
    Shortcuts(String),
    Folder(String),
    Action {
        label: String,
        enabled: bool,
        asking: bool,
    },
}

/// The page of a Settings Tab, or of a Keyboard shortcuts Tab.
pub struct SettingsPage {
    shell: WeakEntity<Shell>,
    tab: TabId,
    /// A Keyboard shortcuts Tab: only the bindings.
    keys_only: bool,
    scroll: ScrollHandle,
    /// Each row's focus (its controls are inside it), by the scroll list's child index: the
    /// row the keyboard goes into is scrolled into view.
    rows: HashMap<usize, FocusHandle>,
    /// The child the keyboard was in, last scrolled to.
    kept_in_view: Option<usize>,
    /// The Tab was the focused one in the last frame.
    was_focused: bool,
    /// Each section heading's child index in the scroll list, from the last frame.
    headings: HashMap<&'static str, usize>,
    /// The Notebooks (Show in text), read again when the engine's annotation revision moves
    /// (a Notebook's Show in text, its Reset, undo, the Notes Tool), as `StylesWindow` does.
    notebooks: Option<(u64, Result<Vec<obs_engine::Notebook>, String>)>,
    /// The Scroll speed slider (#293).
    speed: Entity<SliderState>,
    speed_focus: FocusHandle,
    /// The pane's bounds where the wheel scrolls it, from its last paint.
    bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
}

impl SettingsPage {
    pub fn new(
        shell: WeakEntity<Shell>,
        tab: TabId,
        keys_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let speed = cx.new(|_| {
            SliderState::new()
                .min(SCROLL_SPEED_MIN)
                .max(SCROLL_SPEED_MAX)
                .step(0.05)
                .scale(SliderScale::Logarithmic)
                .default_value(1.0)
        });
        let weak = shell.clone();
        cx.subscribe(&speed, move |_, _, ev: &SliderEvent, cx| {
            let SliderEvent::Change(v) = ev else {
                return;
            };
            let value = (v.end() * 100.0).round() / 100.0;
            let Some(shell) = weak.upgrade() else {
                return;
            };
            if shell.read(cx).session().appearance.scroll_speed != value {
                run_on(
                    &weak,
                    ("view.scroll_speed", json!({ "value": f64::from(value) })),
                    cx,
                );
            }
        })
        .detach();
        // Recording a key stops when the window is no longer the one the user is in.
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active()
                && let Some(shell) = this.shell.upgrade()
            {
                shell.update(cx, |s, cx| {
                    s.settings_ui.keys.stop();
                    cx.notify();
                });
            }
        })
        .detach();
        Self {
            shell,
            tab,
            keys_only,
            scroll: ScrollHandle::new(),
            rows: HashMap::new(),
            kept_in_view: None,
            was_focused: false,
            headings: HashMap::new(),
            notebooks: None,
            speed,
            speed_focus: cx.focus_handle().tab_stop(true),
            bounds: Default::default(),
        }
    }

    /// The page's scroll position (tests).
    pub fn scroll_offset(&self) -> f32 {
        -f32::from(self.scroll.offset().y)
    }

    /// Scroll so the section heading `title` is at the top (its last frame's place).
    pub fn scroll_to_heading(&mut self, title: &str) {
        if let Some(i) = self.headings.get(title) {
            self.scroll.scroll_to_top_of_item(*i);
        }
    }

    /// Where the page was last painted.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds.get()
    }

    /// The width the rows have: the page's last frame's, inside its margins (wide before the
    /// first frame).
    fn width(&self, look: &Look) -> f32 {
        let w = f32::from(self.bounds.get().size.width);
        if w > 0.0 {
            w - 2.0 * look.pt(crate::tokens::inset::PAGE.0)
        } else {
            f32::MAX / 4.0
        }
    }

    fn row_focus(&mut self, i: usize, cx: &App) -> FocusHandle {
        self.rows
            .entry(i)
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// Read what the rows show (the Session's values need it mutable: a Toggle's value).
    fn read_rows(&mut self, shell: &mut Shell, query: &str, dark: bool) -> Vec<Row> {
        let rows: Vec<&'static Setting> = (SETTINGS.iter())
            .filter(|s| shown(shell, s, query))
            .collect();
        let confirming = shell.settings_ui.confirming;
        let mut out = Vec::new();
        for setting in rows {
            let s = &mut shell.session;
            let is_default = match setting.kind {
                SettingKind::NotebooksInText => self
                    .notebooks
                    .as_ref()
                    .and_then(|(_, n)| n.as_ref().ok())
                    .map(|n| n.iter().all(|n| n.show_in_text)),
                _ => s.setting_is_default(setting.id),
            };
            let value = match setting.kind {
                SettingKind::Toggle { get, .. } => Shown::Toggle(get(s)),
                SettingKind::Choice { command, .. } => {
                    let (choices, current) = obs_engine::choices(s, command);
                    // The tone the pages are in now, which Auto leaves to the theme (#240).
                    let note = (command == "view.page_tone")
                        .then(|| page_tone_text(s.appearance.page_tone, dark));
                    Shown::Choice(choices, current, note)
                }
                SettingKind::TextSize => Shown::TextSize(
                    s.text.size,
                    [
                        with_key(s, "Smaller text", "view.text_smaller"),
                        with_key(s, "Larger text", "view.text_larger"),
                    ],
                ),
                SettingKind::ScrollSpeed => Shown::ScrollSpeed(s.appearance.scroll_speed),
                SettingKind::ResourceTextSizes => Shown::ResourceSizes(
                    (s.resource_text_sizes().iter())
                        .map(|(id, size)| (id.to_string(), s.text_size_name(id), size))
                        .collect(),
                ),
                SettingKind::Font(slot) => Shown::Font(font_name(s, slot)),
                SettingKind::NotebooksInText => Shown::Notebooks(
                    (self.notebooks.as_ref())
                        .map_or_else(|| Err("not read".into()), |(_, n)| n.clone()),
                ),
                SettingKind::HomeCards => {
                    let hidden: Vec<&str> = s.home_settings().hidden().map(|c| c.title()).collect();
                    let text = if hidden.is_empty() {
                        "Every card is shown".to_string()
                    } else {
                        format!("Hidden: {}", hidden.join(", "))
                    };
                    Shown::Text(text, Some(("home.open", json!({}))), "Open Home")
                }
                SettingKind::GuideSections => {
                    let arranged: Vec<&str> = (obs_engine::Guide::ALL.into_iter())
                        .filter(|g| {
                            s.guides.arrangement(*g)
                                != obs_engine::GuideArrangement::default_for(*g)
                        })
                        .map(obs_engine::Guide::title)
                        .collect();
                    let text = if arranged.is_empty() {
                        "Every Guide has its sections in their usual order".to_string()
                    } else {
                        format!("Arranged: {}", arranged.join(", "))
                    };
                    Shown::Text(text, None, "")
                }
                SettingKind::ToolbarLaunchers => {
                    let shown: Vec<&str> = (s.toolbar.shown().into_iter())
                        .map(obs_engine::Launcher::title)
                        .collect();
                    let text = if shown.is_empty() {
                        "None shown".to_string()
                    } else {
                        shown.join(", ")
                    };
                    Shown::Text(
                        text,
                        Some(("view.toolbar_customize", json!({}))),
                        "Customize toolbar…",
                    )
                }
                SettingKind::KeyboardShortcuts => {
                    // The whole list when the search is about shortcuts; else the bindings
                    // it names.
                    let filter = if obs_engine::setting_matches(s, setting, query) {
                        ""
                    } else {
                        query
                    };
                    Shown::Shortcuts(filter.to_string())
                }
                SettingKind::LibraryFolder => Shown::Folder(s.library.directory().map_or_else(
                    || "No library folder".to_string(),
                    |d| d.display().to_string(),
                )),
                SettingKind::Action { command, confirm } => {
                    let label = if confirm {
                        format!("{}…", setting.label)
                    } else {
                        (s.commands().get(command))
                            .map_or(setting.label, |c| c.label)
                            .to_string()
                    };
                    Shown::Action {
                        label,
                        enabled: s.is_enabled(command),
                        asking: confirm && confirming == Some(setting.id),
                    }
                }
            };
            out.push(Row {
                setting,
                is_default,
                value,
            });
        }
        out
    }
}

/// Settings' line under the Page tone choices: the tone the pages are in now (the egui
/// `page_tone::effective_text`).
pub fn page_tone_text(tone: obs_engine::PageTone, dark: bool) -> String {
    if tone == obs_engine::PageTone::Auto {
        format!(
            "Showing {} pages now: Auto follows the theme.",
            tone.resolve(dark).label()
        )
    } else {
        format!(
            "Showing {} pages in every theme. Choose Auto to follow the theme.",
            tone.label()
        )
    }
}

/// A flat, link-like button (a Setting's Reset, the Text size's and the appearance windows'
/// Resets), underlined at rest in High contrast so it shows as a link without its colour, and
/// while the pointer is on it, with nothing filled behind (the egui `components::link_enabled`
/// and its `Link`, #224, #504).
pub(crate) fn link(id: impl Into<ElementId>, label: &str, enabled: bool, look: &Look) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.to_string().into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(label.clone())
        .disabled(!enabled)
        .min_h(px(look.pt(size::CONTROL_COMPACT)))
        .px(px(look.pt(space::XS)))
        .rounded(px(look.pt(crate::tokens::radius::S)))
        .text_color(rgba(if enabled { ch.lapis } else { ch.muted }))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .when(enabled, |b| b.hover(|s| s.underline()))
        .focus_visible(move |s| s.border_color(ring))
        .child(
            crate::components::link_underline(div(), look)
                .child(label.clone())
                .test_text(label),
        )
}

/// Text in a colour, findable by tests.
fn text_in(t: impl Into<SharedString>, color: obs_engine::Rgb) -> gpui_kit::Div {
    let t: SharedString = t.into();
    div()
        .text_color(rgba(color))
        .child(div().child(t.clone()).test_text(t))
}

fn muted(t: impl Into<SharedString>, look: &Look) -> gpui_kit::Div {
    text_in(t, look.chrome.muted)
}

fn ink(t: impl Into<SharedString>, look: &Look) -> gpui_kit::Div {
    text_in(t, look.chrome.ink)
}

impl SettingsPage {
    /// One Setting: its name (a switch for an on/off one) and Reset link, the line saying what
    /// it does, and its control.
    fn row(
        &mut self,
        row: Row,
        bindings: Option<&Bindings>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Row {
            setting,
            is_default,
            value,
        } = row;
        let shell = self.shell.clone();
        let id = setting.id;
        let mut head = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)));
        match (&setting.kind, &value) {
            (SettingKind::Toggle { command, param, .. }, Shown::Toggle(on)) => {
                let (command, param) = (*command, *param);
                let shell = shell.clone();
                head = head.child(
                    components::toggle(
                        ElementId::Name(format!("setting-{id}").into()),
                        *on,
                        setting.label,
                        look,
                        move |on, _, _, cx| run_on(&shell, (command, toggle_params(param, on)), cx),
                    )
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                );
            }
            (SettingKind::Action { .. }, _) => {}
            _ => {
                head = head
                    .child(ink(setting.label, look).font_weight(gpui_kit::FontWeight::SEMIBOLD));
            }
        }
        if let Some(is_default) = is_default {
            // A list of Resources' own sizes, each with its Reset: this resets them all.
            let reset = match setting.kind {
                SettingKind::ResourceTextSizes => "Reset all",
                _ => "Reset",
            };
            let shell = shell.clone();
            head = head.child(
                link(
                    ElementId::Name(format!("setting-reset-{id}").into()),
                    reset,
                    !is_default,
                    look,
                )
                .accessibility_label(format!("{reset} {}", setting.label))
                .with_tip(if is_default {
                    "Already the default"
                } else {
                    "Back to the default"
                })
                .on_click(move |_, _, cx| {
                    run_on(&shell, ("settings.reset", json!({ "setting": id })), cx);
                }),
            );
        }
        let mut out = vec![head.into_any_element()];
        if !matches!(setting.kind, SettingKind::Action { .. }) {
            out.push(
                text_in(setting.help, look.chrome.muted)
                    .text_size(px(look.pt(text::SMALL)))
                    .into_any_element(),
            );
        }
        out.extend(self.control(setting, value, bindings, look, window, cx));
        out
    }

    /// The control that changes a Setting, through its command.
    #[allow(clippy::too_many_lines)]
    fn control(
        &mut self,
        setting: &'static Setting,
        value: Shown,
        bindings: Option<&Bindings>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let shell = self.shell.clone();
        let id = setting.id;
        let wrap = || {
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(look.pt(space::S)))
        };
        let mut out: Vec<AnyElement> = Vec::new();
        match value {
            Shown::Choice(choices, current, note) => {
                let SettingKind::Choice { command, .. } = setting.kind else {
                    return out;
                };
                let mut line = wrap();
                for (choice, label) in choices {
                    let shell = shell.clone();
                    line = line.child(
                        components::radio(
                            ElementId::Name(format!("setting-{id}-{choice}").into()),
                            choice == current,
                            label,
                            look,
                            move |_, _, _, cx| {
                                if choice != current {
                                    run_on(&shell, (command, json!({ "value": choice })), cx);
                                }
                            },
                        )
                        .accessibility_label(format!("{}: {label}", setting.label)),
                    );
                }
                out.push(line.into_any_element());
                if let Some(note) = note {
                    out.push(muted(note, look).into_any_element());
                }
            }
            Shown::TextSize(size, [smaller, larger]) => {
                let (s1, s2) = (shell.clone(), shell.clone());
                out.push(
                    wrap()
                        .child(
                            components::icon_button_with_tip(
                                "setting-text-smaller",
                                Icon::Remove,
                                "Smaller text",
                                smaller,
                                look,
                            )
                            .on_click(move |_, _, cx| {
                                run_on(&s1, ("view.text_smaller", json!({})), cx);
                            }),
                        )
                        .child(ink(format!("{size:.0} pt"), look))
                        .child(
                            components::icon_button_with_tip(
                                "setting-text-larger",
                                Icon::Add,
                                "Larger text",
                                larger,
                                look,
                            )
                            .on_click(move |_, _, cx| {
                                run_on(&s2, ("view.text_larger", json!({})), cx);
                            }),
                        )
                        .into_any_element(),
                );
            }
            Shown::ScrollSpeed(speed) => {
                // Logarithmic, so 1× sits in the middle of 0.25× and 4×. Scrolling this Tab
                // uses a new speed from the next frame: its own live preview.
                let shown = self.speed.read(cx).value().end();
                if (shown - speed).abs() > 0.005 {
                    // Set from the Session (a Reset, a restart) while not being dragged.
                    self.speed
                        .update(cx, |s, cx| s.set_value(speed, window, cx));
                }
                out.push(
                    wrap()
                        .child(crate::text_size::slider(
                            "setting-scroll-speed",
                            &self.speed,
                            setting.label,
                            &self.speed_focus,
                            size::FIELD,
                            look,
                            window,
                            cx,
                        ))
                        .child(ink(scroll_speed_label(f64::from(speed)), look))
                        .into_any_element(),
                );
            }
            Shown::ResourceSizes(own) => {
                // None: the help line says the others follow the Text size.
                for (resource, name, size) in own {
                    let shell = shell.clone();
                    out.push(
                        wrap()
                            .child(ink(format!("{name} — {size:.0} pt"), look))
                            .child(
                                link(
                                    ElementId::Name(
                                        format!("setting-size-reset-{resource}").into(),
                                    ),
                                    "Reset",
                                    true,
                                    look,
                                )
                                .accessibility_label(format!("Reset the Text size of {name}"))
                                .with_tip(format!("{name} follows the Text size again"))
                                .on_click(move |_, _, cx| {
                                    let params = json!({ "setting": id, "resource": resource });
                                    run_on(&shell, ("settings.reset", params), cx);
                                }),
                            )
                            .into_any_element(),
                    );
                }
            }
            Shown::Font(name) => {
                out.push(
                    wrap()
                        .child(ink(name, look))
                        .child(
                            components::button(
                                ElementId::Name(format!("setting-choose-{id}").into()),
                                "Choose…",
                                look,
                            )
                            .accessibility_label(format!("Choose the {}", setting.label))
                            .with_tip("Opens the Fonts window")
                            .on_click(move |_, _, cx| {
                                run_on(&shell, ("view.fonts", json!({})), cx);
                            }),
                        )
                        .into_any_element(),
                );
            }
            Shown::Notebooks(notebooks) => match notebooks {
                Ok(notebooks) => {
                    for n in notebooks {
                        let shell = shell.clone();
                        let nid = n.id.clone();
                        out.push(
                            components::toggle(
                                ElementId::Name(format!("setting-notebook-{}", n.id).into()),
                                n.show_in_text,
                                n.name.clone(),
                                look,
                                move |on, _, _, cx| {
                                    let params = json!({ "id": nid, "show": on });
                                    run_on(&shell, ("notebook.show_in_text", params), cx);
                                },
                            )
                            .tooltip({
                                let tip = format!("Draw “{}” in Resource text", n.name);
                                move |_, cx| components::tip_view(tip.clone(), cx)
                            })
                            .into_any_element(),
                        );
                    }
                }
                Err(_)
                    if self
                        .shell
                        .upgrade()
                        .is_some_and(|s| s.read(cx).session().user.is_none()) =>
                {
                    out.push(
                        muted(
                            "Notebooks are kept in the User database, which is not open.",
                            look,
                        )
                        .into_any_element(),
                    );
                }
                // The plain message; the error itself on hover (#223).
                Err(e) => out.push(
                    muted("The Notebooks could not be read.", look)
                        .id("setting-notebooks-error")
                        .tooltip(move |_, cx| components::tip_view(e.clone(), cx))
                        .into_any_element(),
                ),
            },
            Shown::Text(text, run, button) => {
                let mut line = wrap().child(muted(text, look));
                if let Some(run) = run {
                    line = line.child(
                        components::button(
                            ElementId::Name(format!("setting-open-{id}").into()),
                            button,
                            look,
                        )
                        .on_click(move |_, _, cx| run_on(&shell, run.clone(), cx)),
                    );
                }
                out.push(line.into_any_element());
            }
            Shown::Shortcuts(filter) => {
                if let Some(b) = bindings {
                    b.rows(&filter, self.width(look), &self.shell, look, &mut out);
                }
            }
            Shown::Folder(dir) => {
                out.push(
                    ink(dir, look)
                        .font_family("Monospace")
                        .text_size(px(look.pt(text::MONO)))
                        .into_any_element(),
                );
                out.push(
                    muted(
                        "Set with the OBS_LIBRARY environment variable before launch.",
                        look,
                    )
                    .into_any_element(),
                );
            }
            Shown::Action {
                label,
                enabled,
                asking,
            } => out.push(self.action(setting, label, enabled, asking, look)),
            Shown::Toggle(_) => {}
        }
        out
    }

    /// A Setting that is something to do: its button (Privacy and data asks first) and what
    /// it does.
    fn action(
        &self,
        setting: &'static Setting,
        label: String,
        enabled: bool,
        asking: bool,
        look: &Look,
    ) -> AnyElement {
        let SettingKind::Action { command, confirm } = setting.kind else {
            return div().into_any_element();
        };
        let shell = self.shell.clone();
        let id = setting.id;
        if asking {
            let s2 = shell.clone();
            return div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(look.pt(space::S)))
                .child(
                    ink(format!("{}? This cannot be undone.", setting.label), look)
                        .text_color(rgba(look.chrome.warn)),
                )
                .child(
                    components::button(
                        ElementId::Name(format!("setting-confirm-{id}").into()),
                        "Clear",
                        look,
                    )
                    .accessibility_label(format!("Confirm {}", setting.label))
                    .on_click(move |_, _, cx| {
                        if let Some(shell) = shell.upgrade() {
                            shell.update(cx, |s, cx| {
                                s.settings_ui.confirming = None;
                                s.run_in(cx, command, &json!({}));
                            });
                        }
                    }),
                )
                .child(
                    components::button(
                        ElementId::Name(format!("setting-cancel-{id}").into()),
                        "Cancel",
                        look,
                    )
                    .on_click(move |_, _, cx| {
                        if let Some(shell) = s2.upgrade() {
                            shell.update(cx, |s, cx| {
                                s.settings_ui.confirming = None;
                                cx.notify();
                            });
                        }
                    }),
                )
                .into_any_element();
        }
        // What it does wraps beside its button, within the Tab (#303).
        div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(look.pt(space::S)))
            .child(
                components::button(
                    ElementId::Name(format!("setting-action-{id}").into()),
                    label,
                    look,
                )
                .flex_none()
                .disabled(!enabled)
                .when(!enabled, |b| b.opacity(0.4).with_tip("Nothing to do now"))
                .on_click(move |_, _, cx| {
                    if let Some(shell) = shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            if confirm {
                                s.settings_ui.confirming = Some(id);
                                cx.notify();
                            } else {
                                s.run_in(cx, command, &json!({}));
                            }
                        });
                    }
                }),
            )
            .child(muted(setting.help, look).flex_1().min_w(px(0.0)))
            .into_any_element()
    }

    /// The children of the page's scroll list: the heading, then each section's rows.
    fn children(
        &mut self,
        query: &str,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(shell) = self.shell.upgrade() else {
            return Vec::new();
        };
        let mut out: Vec<AnyElement> = Vec::new();
        if self.keys_only {
            let bindings = shell.update(cx, |s, cx| Bindings::of(s, window, cx));
            out.extend(keys::head(bindings.any_custom(), &self.shell, look));
            let shown = bindings.rows(query, self.width(look), &self.shell, look, &mut out);
            if shown == 0 {
                out.push(
                    muted(no_shortcut_match(query), look)
                        .mt(px(look.pt(space::XL)))
                        .into_any_element(),
                );
            }
            return out;
        }
        let dark = look.chrome.dark;
        let rows = shell.update(cx, |s, _| self.read_rows(s, query, dark));
        self.headings.clear();
        let bindings = (rows.iter())
            .any(|r| matches!(r.setting.kind, SettingKind::KeyboardShortcuts))
            .then(|| shell.update(cx, |s, cx| Bindings::of(s, window, cx)));
        out.push(
            components::title(TITLE, look)
                .test_support()
                .into_any_element(),
        );
        out.push(muted(INTRO, look).into_any_element());
        let empty = rows.is_empty();
        let mut rows = rows.into_iter().peekable();
        for section in SettingsSection::ALL {
            let mut first = true;
            while rows.peek().is_some_and(|r| r.setting.section == section) {
                let Some(row) = rows.next() else { break };
                if first {
                    self.headings.insert(section.title(), out.len());
                    out.push(
                        components::section_header(section.title(), look)
                            .mt(px(look.pt(space::XL)))
                            .test_support()
                            .into_any_element(),
                    );
                    first = false;
                }
                let i = out.len();
                let focus = self.row_focus(i, cx);
                let parts = self.row(row, bindings.as_ref(), look, window, cx);
                out.push(
                    div()
                        .track_focus(&focus)
                        .flex()
                        .flex_col()
                        .gap(px(look.pt(space::XS)))
                        .mt(px(look.pt(space::M)))
                        .children(parts)
                        .into_any_element(),
                );
            }
        }
        if empty {
            out.push(
                muted(no_match(query), look)
                    .mt(px(look.pt(space::XL)))
                    .into_any_element(),
            );
        }
        out
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let tab = self.tab;
        let (focused, query, speed) = {
            let s = shell.read(cx);
            (
                s.session().workspace.focused() == Some(tab),
                s.tab_filter(tab).trim().to_lowercase(),
                s.session().appearance.scroll_speed,
            )
        };
        // Ctrl+, opens Settings ready to type: Settings' search box (not Keyboard shortcuts',
        // as egui's) takes the keyboard when the Tab becomes the focused one. The Notebooks are
        // read again then.
        if focused && !self.was_focused {
            self.notebooks = None;
            // The Tab's view in whichever window shows it (#388).
            let view = (!self.keys_only)
                .then(|| shell.read(cx).tab_view(tab).cloned())
                .flatten();
            if let Some(view) = view {
                view.update(cx, |v, cx| v.focus_header_box(window, cx));
            }
        }
        self.was_focused = focused;
        if !self.keys_only {
            let s = shell.read(cx).session();
            let revision = s.annotations_revision();
            if self.notebooks.as_ref().map(|(r, _)| *r) != Some(revision) {
                self.notebooks = Some((revision, s.notebooks()));
            }
        }
        let children = self.children(&query, &look, window, cx);
        // The keyboard on a recording shortcut stays there.
        // The row the keyboard went into is scrolled into view.
        let into = self
            .rows
            .iter()
            .find(|(_, f)| f.contains_focused(window, cx))
            .map(|(i, _)| *i);
        if into != self.kept_in_view {
            if let Some(i) = into {
                self.scroll.scroll_to_item(i);
            }
            self.kept_in_view = into;
        }
        let scroll = self.scroll.clone();
        let bounds = self.bounds.clone();
        let line = crate::reading::LINE_STEP;
        div()
            .id(("settings-page", tab.0))
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(rgba(look.chrome.surface))
            .child(
                div()
                    .id(("settings-scroll", tab.0))
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .flex_col()
                    .px(px(look.pt(crate::tokens::inset::PAGE.0)))
                    .py(px(look.pt(crate::tokens::inset::PAGE.1)))
                    .text_color(rgba(look.chrome.ink))
                    .text_size(px(look.pt(text::BODY)))
                    .children(children),
            )
            // The wheel scrolls the page at the Scroll speed (#293), before the list's own
            // scrolling (which would move it at 1×).
            .child(
                canvas(
                    move |b, window, _| {
                        bounds.set(b);
                        window.insert_hitbox(b, HitboxBehavior::Normal)
                    },
                    move |_, hitbox, window, _| {
                        window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture || !hitbox.is_hovered(window) {
                                return;
                            }
                            let dy = match ev.delta {
                                ScrollDelta::Pixels(d) => f32::from(d.y),
                                ScrollDelta::Lines(d) => d.y * line,
                            };
                            let max = f32::from(scroll.max_offset().y);
                            let at = f32::from(scroll.offset().y);
                            let to = (at + dy * speed).clamp(-max, 0.0);
                            scroll.set_offset(point(px(0.0), px(to)));
                            cx.stop_propagation();
                            window.refresh();
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }
}
