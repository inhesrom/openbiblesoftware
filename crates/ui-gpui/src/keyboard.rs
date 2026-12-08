//! Keyboard shortcuts and keyboard navigation across Panels and Tabs on GPUI (#386), as the
//! egui Shell's `shortcuts` and `keyboard_nav` do (#215):
//!
//! - **Shortcuts:** a key typed in the window runs the command bound to it
//!   (`Session::shortcut`, the user's keys of #177, as Help → Keyboard shortcuts lists them),
//!   on the Tab the keyboard is in. Keys a focused control uses itself (a text field's Ctrl+Z,
//!   Esc) are its own: GPUI hands them to the control's key bindings first. While a text field
//!   has the keyboard, the keys it uses but does not bind ([`TEXT_FIELD_KEYS`], AltGr, macOS
//!   Option with a letter) run nothing either, as in egui (#292).
//! - **The Tab switcher:** Ctrl+Tab and Ctrl+Shift+Tab list the Panel's Tabs, last used first,
//!   while Ctrl is held; letting go shows the Tab picked, Esc leaves things as they were.
//! - **The keyboard sent to a Tab** (Ctrl+1…9, the switcher, F6) lands on its tab in its
//!   Panel's tab bar, where the focus ring shows it.
//! - **F6 and Shift+F6** move the keyboard round the main window's menu bar (its first menu),
//!   its Toolbar (its first Launcher, else », else the pop-out control) while it is drawn, then
//!   the Panels in screen order (#504).
//!
//! The commands themselves are the engine's (`obs_engine::keyboard_navigation`).

use gpui_kit::{
    App, Context, FocusHandle, KeyDownEvent, Keystroke, Modifiers, ModifiersChangedEvent, Window,
};
use obs_engine::{Effect, TabId};
use serde_json::json;

use crate::Shell;

/// The commands whose key opens the Tab switcher.
pub const SWITCHER_COMMANDS: [&str; 2] = ["tab.next_in_panel", "tab.previous_in_panel"];

/// Shortcuts text fields use themselves (undo, redo, leaving the field, moving by word on
/// macOS), the egui Shell's `TEXT_FIELD_KEYS` (#292): while a text field has the keyboard, the
/// commands bound to them do not run. GPUI's text field binds only some of them (Alt+← moves
/// by word on macOS only, redo is Ctrl+Y elsewhere), so the rest would reach the shortcuts.
pub const TEXT_FIELD_KEYS: [&str; 8] = [
    "Ctrl+Z",
    "Ctrl+Shift+Z",
    "Escape",
    "Alt+Left",
    "Alt+Right",
    // Ctrl+Alt is AltGr on Windows, which types ~ \ } with these keys on some layouts (#292).
    "Ctrl+Alt+Plus",
    "Ctrl+Alt+Minus",
    "Ctrl+Alt+0",
];

/// Whether `keystroke`, bound to shortcut `key` (as the engine writes keys), is left to a
/// focused text field: a key of [`TEXT_FIELD_KEYS`], or one that types a character: AltGr
/// (Ctrl+Alt with a character, as Windows reports it) or, on macOS, Option with a character.
pub fn yields_to_text_field(keystroke: &Keystroke, key: &str, mac: bool) -> bool {
    let m = &keystroke.modifiers;
    let types = keystroke
        .key_char
        .as_deref()
        .is_some_and(|c| !c.is_empty() && !c.chars().any(char::is_control));
    let alt_gr = m.control && m.alt;
    let option = mac && m.alt && !m.platform && !m.control;
    TEXT_FIELD_KEYS.contains(&key) || (types && (alt_gr || option))
}

/// Whether a text field has the keyboard: the focused element is in a text input's key
/// context (`gpui-base`'s `InputState` sets `Input`).
pub fn typing(window: &Window) -> bool {
    window.context_stack().iter().any(|c| c.contains("Input"))
}

/// The menu bar's key context: F6 finds the keyboard there.
pub const MENU_BAR_CONTEXT: &str = "MenuBar";
/// The Toolbar's key context: F6 finds the keyboard there (inside the menu bar at the Top).
pub const TOOLBAR_CONTEXT: &str = "Toolbar";

/// Where the keyboard goes in each area F6 visits besides the Panels (the egui Shell's
/// `AreaMarks`): the menu bar's first menu, and the Toolbar's first control while the
/// Toolbar is drawn, as of the last frame.
#[derive(Default)]
pub struct AreaStops {
    menus: Option<FocusHandle>,
    toolbar: Option<FocusHandle>,
    /// The Toolbar was drawn with a control F6 stops on, in the main window's last frame.
    pub(crate) toolbar_drawn: bool,
    /// Alt alone is down, with no key pressed since: let go, it reaches the menu bar.
    alt_alone: bool,
    /// The last key that ran a command was typed in a floating window.
    keys_in_floating: bool,
}

impl AreaStops {
    /// The menu bar's first menu's focus handle.
    pub(crate) fn menus(&mut self, cx: &mut App) -> FocusHandle {
        self.menus.get_or_insert_with(|| cx.focus_handle()).clone()
    }

    /// The Toolbar's first control's focus handle.
    pub(crate) fn toolbar(&mut self, cx: &mut App) -> FocusHandle {
        self.toolbar
            .get_or_insert_with(|| cx.focus_handle())
            .clone()
    }
}

/// One stop of F6.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stop {
    Menus,
    Toolbar,
    Panel(obs_engine::PanelId),
}

/// The Tab switcher's heading, as the egui Shell's.
pub const SWITCHER_TITLE: &str = "Tabs in this Panel, last used first";

/// The Tab switcher (#215): a Panel's Tabs, the focused one first, then the others most
/// recently used first. Up while a modifier of the key that opened it is held, over its Panel
/// in the window it was opened in.
#[derive(Debug, Clone)]
pub struct TabSwitcher {
    /// The window it was opened in (none: the main one).
    pub window: Option<obs_engine::WindowId>,
    pub order: Vec<TabId>,
    /// Which of `order` is picked.
    pub at: usize,
    /// The modifiers of the key that opened it.
    hold: Modifiers,
}

impl TabSwitcher {
    fn held(&self, now: &Modifiers) -> bool {
        (self.hold.control && now.control)
            || (self.hold.platform && now.platform)
            || (self.hold.alt && now.alt)
    }
}

/// Whether a key with `modifiers` can be held: one with Ctrl, Cmd or Alt keeps the switcher
/// up; another (a function key alone) switches at once.
fn can_hold(modifiers: &Modifiers) -> bool {
    modifiers.control || modifiers.platform || modifiers.alt
}

/// The engine's name for the key GPUI calls `key` (`obs_engine::key_bindings::canonical_key`
/// takes letters, digits and punctuation as typed).
fn key_name(key: &str) -> Option<String> {
    let named = match key {
        "left" => "Left",
        "right" => "Right",
        "up" => "Up",
        "down" => "Down",
        "escape" => "Escape",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "enter" => "Enter",
        "insert" => "Insert",
        "delete" => "Delete",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "space" => "Space",
        // `+` separates the engine's key parts, so the Plus key is written `Plus`.
        "+" => "Plus",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_string());
    }
    if let Some(n) = key.strip_prefix('f')
        && n.parse::<u8>().is_ok()
    {
        return Some(format!("F{n}"));
    }
    (key.chars().count() == 1).then(|| key.to_string())
}

/// A keystroke as the engine writes keys (`Ctrl+Shift+Tab`), or `None` for a key no binding
/// can name. Ctrl is Cmd on macOS, where the Control key runs only Ctrl+Tab (Cmd+Tab switches
/// apps), as in the egui app.
pub fn shortcut_of(keystroke: &Keystroke, mac: bool) -> Option<String> {
    let m = &keystroke.modifiers;
    let ctrl = if mac {
        if m.control && !(keystroke.key == "tab" && !m.platform) {
            return None;
        }
        m.platform || m.control
    } else {
        if m.platform {
            return None;
        }
        m.control
    };
    let mut key = String::new();
    if ctrl {
        key.push_str("Ctrl+");
    }
    if m.shift {
        key.push_str("Shift+");
    }
    if m.alt {
        key.push_str("Alt+");
    }
    key.push_str(&key_name(&keystroke.key)?);
    obs_engine::key_bindings::canonical_key(&key).ok()
}

impl Shell {
    /// The command bound to `key` now, if any: its id and parameters.
    fn command_for(&self, key: &str) -> Option<(&'static str, &'static [obs_engine::ParamSpec])> {
        let session = &self.session;
        session
            .commands()
            .iter()
            .find(|spec| {
                session.shortcut(spec.id).is_some_and(|k| {
                    obs_engine::key_bindings::canonical_key(k).is_ok_and(|k| k == key)
                })
            })
            .map(|spec| (spec.id, spec.params))
    }

    /// The command a key pressed as `key` (from `keystroke`) runs, and the key it is bound
    /// as: the key itself, else Ctrl+= (and Ctrl+Shift+=) as Ctrl+Plus when nothing has
    /// Equals (#137, the egui `pressed_as`), else a digit with Shift as the digit alone (digits
    /// need Shift on AZERTY: Ctrl+Shift+2 is Ctrl+2 when nothing has it).
    fn command_pressed(
        &self,
        key: &str,
        keystroke: &Keystroke,
    ) -> Option<(String, (&'static str, &'static [obs_engine::ParamSpec]))> {
        let found = |k: String| self.command_for(&k).map(|c| (k, c));
        let digit = keystroke.key.len() == 1 && keystroke.key.chars().all(|c| c.is_ascii_digit());
        found(key.to_string())
            .or_else(|| {
                let plus = key.strip_suffix("Equals")?;
                let plus = obs_engine::key_bindings::canonical_key(&format!("{plus}Plus")).ok()?;
                found(plus)
            })
            .or_else(|| {
                (digit && keystroke.modifiers.shift)
                    .then(|| found(key.replace("Shift+", "")))
                    .flatten()
            })
    }

    /// The Tab whose view (its header, content or tab) has the keyboard in `window`.
    pub fn keyboard_tab(&self, window: &Window, cx: &App) -> Option<TabId> {
        self.tab_views()
            .find(|(_, v)| v.read(cx).has_keyboard(window, cx))
            .map(|(t, _)| *t)
    }

    /// Esc while the Tab switcher is up (the root's capture listener, before any control's own
    /// key handling): it closes the switcher and leaves things as they were, so the Tab's own
    /// Esc (unpin Word Info, close the Find bar) does not take it first. Otherwise Esc may skip
    /// the First-run tour (#218, [`Shell::tour_escape`]), which egui checks at the frame's
    /// start, before any pane; then a Footnote popover on screen in this window (`in_window`;
    /// none: the main one) takes it (#208). Esc first cancels a drag across the Workspace
    /// (#216), and goes on to any of these.
    pub(crate) fn capture_key_down(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.alt_used();
        if ev.keystroke.key != "escape" {
            return;
        }
        // Esc cancels a drag across the Workspace (#216): nothing drops. The key goes on to do
        // its usual job too, as egui's `workspace_drag` reads it without taking it.
        self.cancel_workspace_drag(window, cx);
        if self
            .switcher
            .as_ref()
            .is_some_and(|s| s.window == in_window)
        {
            self.switcher = None;
            cx.stop_propagation();
            cx.notify();
        } else if self.tour_escape(ev, window, cx) || self.footnote_escape(in_window, window, cx) {
            cx.stop_propagation();
        }
    }

    /// A key typed in the main window: see [`Self::key_down_in`]. F10 alone, unless a command
    /// is bound to it, puts the keyboard on the menu bar's first menu (#504).
    pub(crate) fn key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.keystroke.key == "f10"
            && !ev.keystroke.modifiers.modified()
            && self.command_for("F10").is_none()
        {
            self.keyboard_to_menu_bar(window, cx);
            cx.stop_propagation();
            return;
        }
        // Esc with the keyboard in a Panel or nowhere closes the appearance window in front
        // (egui's `escape_closes_window`); in one of them, that window's own listener took it.
        if ev.keystroke.key == "escape"
            && !ev.keystroke.modifiers.modified()
            && !self.escape_is_for_another(window, cx)
            && let Some(title) = self.front_appearance_window()
        {
            self.close_appearance_window(title, window, cx);
            cx.stop_propagation();
            return;
        }
        self.key_down_in(None, ev, window, cx);
    }

    /// A key typed in window `in_window` (none: the main one; the root's key-down listener,
    /// after the focused control's own bindings): the command bound to the key, run on the Tab
    /// the keyboard is in, else that window's Tab ([`Self::focus_in`], #388), which becomes the
    /// focused one.
    pub(crate) fn key_down_in(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mac = cx.platform_info().is_mac();
        let Some(key) = shortcut_of(&ev.keystroke, mac) else {
            return;
        };
        // The Selection keys (Alt+1…9) act on the selection first (#382).
        if self.selection_key(in_window, &key, &ev.keystroke, window, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let Some((bound, (id, params))) = self.command_pressed(&key, &ev.keystroke) else {
            return;
        };
        // A text field keeps the keys it uses (#292).
        if typing(window) && yields_to_text_field(&ev.keystroke, &bound, mac) {
            return;
        }
        let focused = self
            .keyboard_tab(window, cx)
            .or_else(|| self.focus_in(in_window));
        let needs_tab = params.iter().any(|p| p.name == "tab" && p.required);
        let other_required = params.iter().any(|p| p.required && p.name != "tab");
        if other_required || (needs_tab && focused.is_none()) {
            return;
        }
        // A disabled command leaves its key to whoever else wants it.
        if !self.session.is_enabled(id) {
            return;
        }
        cx.stop_propagation();
        self.areas.keys_in_floating = in_window.is_some();
        if let Some(t) = focused
            && self.session.workspace.focused() != Some(t)
        {
            self.session.workspace.user_focused(t);
        }
        match (SWITCHER_COMMANDS.iter().position(|c| *c == id), focused) {
            (Some(i), Some(tab)) => {
                self.tab_switcher_step(in_window, tab, i == 0, &ev.keystroke.modifiers);
            }
            (Some(_), None) => {}
            (None, _) => {
                let params = match (needs_tab, focused) {
                    (true, Some(t)) => json!({ "tab": t.0 }),
                    _ => json!({}),
                };
                self.run(id, &params);
            }
        }
        cx.notify();
    }

    /// The modifiers changed: the switcher's key let go of shows the Tab picked.
    pub(crate) fn modifiers_changed(&mut self, ev: &ModifiersChangedEvent, cx: &mut Context<Self>) {
        if self
            .switcher
            .as_ref()
            .is_some_and(|sw| !sw.held(&ev.modifiers))
        {
            self.tab_switcher_pick(None);
            cx.notify();
        }
    }

    /// The modifiers changed in the main window ([`Self::modifiers_changed`]). On Windows and
    /// Linux, Alt pressed and let go alone (no key, click or other modifier meanwhile) puts the
    /// keyboard on the menu bar's first menu, as F10 does (#504).
    pub(crate) fn main_modifiers_changed(
        &mut self,
        ev: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.modifiers_changed(ev, cx);
        let m = &ev.modifiers;
        let alt_alone = m.alt && !(m.control || m.platform || m.shift || m.function);
        if alt_alone && !cx.platform_info().is_mac() {
            self.areas.alt_alone = true;
        } else if std::mem::take(&mut self.areas.alt_alone) && !m.modified() {
            self.keyboard_to_menu_bar(window, cx);
        }
    }

    /// A key or a click came while Alt was down: letting go of it is not Alt alone.
    pub(crate) fn alt_used(&mut self) {
        self.areas.alt_alone = false;
    }

    /// Put the keyboard on the menu bar's first menu (F10, Alt alone), where Enter or Space
    /// opens it (← and → then move along the menus).
    fn keyboard_to_menu_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.areas.menus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// A switcher key was pressed in window `window` (none: the main one) on `focused`: open
    /// the switcher there (or move its pick down, or up without `forward`). A key that cannot
    /// be held switches at once.
    fn tab_switcher_step(
        &mut self,
        window: Option<obs_engine::WindowId>,
        focused: TabId,
        forward: bool,
        modifiers: &Modifiers,
    ) {
        let id = SWITCHER_COMMANDS[usize::from(!forward)];
        if !can_hold(modifiers) {
            self.run(id, &json!({ "tab": focused.0 }));
            return;
        }
        if self.switcher.as_ref().is_none_or(|s| s.window != window) {
            let order = self.session.workspace.tab_switcher_order(focused);
            if order.len() < 2 {
                return;
            }
            self.switcher = Some(TabSwitcher {
                window,
                order,
                at: 0,
                hold: *modifiers,
            });
        }
        if let Some(sw) = &mut self.switcher {
            let n = sw.order.len();
            sw.at = if forward {
                (sw.at + 1) % n
            } else {
                (sw.at + n - 1) % n
            };
        }
    }

    /// Show the switcher's pick (or the Tab at `at` in its list) and close it.
    pub(crate) fn tab_switcher_pick(&mut self, at: Option<usize>) {
        let Some(sw) = self.switcher.take() else {
            return;
        };
        let at = at.unwrap_or(sw.at);
        let (Some(&from), Some(&to)) = (sw.order.first(), sw.order.get(at)) else {
            return;
        };
        // The list may have changed under it (a Tab closed): the pick is by Tab, not place.
        let now = self.session.workspace.tab_switcher_order(from);
        if let Some(steps) = now.iter().position(|t| *t == to) {
            self.run(
                SWITCHER_COMMANDS[0],
                &json!({ "tab": from.0, "steps": steps }),
            );
        }
    }

    /// Window `window` (none: the main one) lost the keyboard: the Tab switcher up there closes,
    /// as Ctrl let go of elsewhere never reaches it.
    pub(crate) fn tab_switcher_window_left(
        &mut self,
        window: Option<obs_engine::WindowId>,
        cx: &mut Context<Self>,
    ) {
        if self.switcher.as_ref().is_some_and(|s| s.window == window) {
            self.switcher = None;
            cx.notify();
        }
    }

    /// The Tab switcher, while it is up.
    pub fn tab_switcher(&self) -> Option<&TabSwitcher> {
        self.switcher.as_ref()
    }

    /// Put the keyboard on `tab`'s tab in its Panel's tab bar.
    pub(crate) fn keyboard_to_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut App) {
        // In a floating window, that window does it in its next frame (#388).
        if self.floating_show(tab, true) {
            return;
        }
        if let Some(view) = self.map.views.get(&tab) {
            let button = view.read(cx).tab_button.clone();
            window.focus(&button, cx);
            // From a floating window, the main window comes to the front for the keys (#388).
            if !self.windows.docks.is_empty() {
                window.activate_window();
            }
        }
    }

    /// Move the keyboard to the next area of the window (F6), or the previous one: the main
    /// window's menu bar and Toolbar, then the Panels in screen order (the egui Shell's
    /// `cycle_area`). From the area the keyboard is in, else the Panel of the Tab it is on,
    /// else the focused Tab's. A Panel reached is its Tab's, the focused one.
    pub(crate) fn next_area(&mut self, forward: bool, window: &mut Window, cx: &mut App) {
        let ws = &self.session.workspace;
        let mut stops = vec![Stop::Menus];
        if self.areas.toolbar_drawn {
            stops.push(Stop::Toolbar);
        }
        stops.extend(ws.panels_in_order().into_iter().map(Stop::Panel));
        let n = stops.len();
        // The smallest area round the keyboard: the Toolbar at the Top is inside the menu
        // bar. Only for keys typed in the main window (F6 may come from a floating window).
        let context = if self.areas.keys_in_floating {
            Vec::new()
        } else {
            window.context_stack()
        };
        let inside = |name: &str| context.iter().any(|c| c.contains(name));
        let area = if inside(TOOLBAR_CONTEXT) && self.areas.toolbar_drawn {
            Some(Stop::Toolbar)
        } else if inside(MENU_BAR_CONTEXT) {
            Some(Stop::Menus)
        } else {
            self.keyboard_tab(window, cx)
                .or_else(|| ws.focused())
                .and_then(|t| ws.panel_of(t))
                .map(Stop::Panel)
        };
        let here = area.and_then(|a| stops.iter().position(|s| *s == a));
        let next = match (here, forward) {
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
            (None, true) => 0,
            (None, false) => n - 1,
        };
        match stops[next] {
            Stop::Menus => {
                let focus = self.areas.menus(cx);
                window.focus(&focus, cx);
                if !self.windows.docks.is_empty() {
                    window.activate_window();
                }
            }
            Stop::Toolbar => {
                let focus = self.areas.toolbar(cx);
                window.focus(&focus, cx);
                if !self.windows.docks.is_empty() {
                    window.activate_window();
                }
            }
            Stop::Panel(p) => {
                if let Some(tab) = ws.active_in(p) {
                    self.session.workspace.focus(tab);
                    self.session
                        .workspace
                        .push_effect(Effect::KeyboardToTab(tab));
                }
            }
        }
    }
}
