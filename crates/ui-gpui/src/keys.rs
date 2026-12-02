//! Help → Keyboard shortcuts (#177) on GPUI, the egui app's `shell/keys_tab.rs`: every
//! binding, grouped by menu, with the filter in the Tab's header. Clicking a shortcut records
//! the next key pressed (Esc cancels); Clear leaves the binding without a key and Reset
//! restores its default. A key another binding has is not saved until the user swaps the two
//! keys or cancels. The bindings and their rules are the engine's
//! ([`obs_engine::key_bindings`]); this changes them only through `keys.*`.
//!
//! The same rows are embedded in Settings (#213, [`crate::settings`]).
//!
//! While a binding records, the next key pressed reaches nothing else: it is taken by a
//! keystroke interceptor, which GPUI runs before any key binding (Tab's focus move too) or
//! key listener. Recording stops when the rows are not drawn in a frame of the window it
//! records in (frames of other windows do not count), when the window stops being the active
//! one, or on a press anywhere but the shortcut's button.

use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, KeystrokeEvent, SharedString, Subscription,
    WeakEntity, Window, div, px,
};
use obs_engine::key_bindings::{KeyStyle, canonical_key, key_binding_groups, not_bindable_as};
use obs_engine::{KeyBinding, KeyConflict};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::theme::Look;
use crate::tokens::{rgba, size, space, text};
use crate::workspace::key_label;

/// The Keyboard shortcuts Tab's heading.
pub const TITLE: &str = "Keyboard shortcuts";

/// The line under the heading.
pub const INTRO: &str = "Click a shortcut, then press the new key (Esc cancels). Your keys are \
                         kept in the User database.";

/// What a recording shortcut button shows.
pub const PRESS_A_KEY: &str = "Press a key…";

/// A key another binding has, waiting for Swap keys or Cancel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    id: &'static str,
    key: String,
    /// Reset asked for it (the binding's default), not a recorded key.
    reset: bool,
    conflict: KeyConflict,
}

/// The bindings' state across frames, shared by the Keyboard shortcuts Tab and Settings.
#[derive(Default)]
pub struct KeysUi {
    /// The binding whose new key is being recorded: no other key runs meanwhile.
    recording: Option<&'static str>,
    /// The interceptor that takes the key while one records.
    interceptor: Option<Subscription>,
    /// The window the binding is recorded in: a key typed in another one stops recording
    /// and runs as usual.
    pub(crate) recording_in: Option<gpui_kit::AnyWindowHandle>,
    pending: Option<Pending>,
    /// Why the last key pressed for a binding was refused.
    message: Option<(&'static str, String)>,
    /// The windows the rows were drawn in since each one's last frame began; recording stops
    /// once they are not drawn in the window it records in.
    drawn: std::collections::HashSet<gpui_kit::AnyWindowHandle>,
    /// Each binding's shortcut button, so a recording one keeps the keyboard.
    buttons: std::collections::HashMap<&'static str, FocusHandle>,
}

impl KeysUi {
    /// Window `here`'s frame begins: recording in it stops if its rows went out of sight there.
    /// A frame of another window changes nothing: the main window draws frames of its own
    /// (a caret blinking) while a floating window shows the rows (#388).
    pub(crate) fn begin_frame(&mut self, here: gpui_kit::AnyWindowHandle) {
        let drawn = self.drawn.remove(&here);
        if self.recording_in == Some(here) && !drawn {
            self.stop();
        }
        // Dropped here, never from inside its own call.
        if self.recording.is_none() {
            self.interceptor = None;
        }
    }

    /// Whether a key is being recorded, so the keys typed run nothing else.
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// The binding being recorded.
    pub fn recording(&self) -> Option<&'static str> {
        self.recording
    }

    /// Stop recording (nothing is bound).
    pub(crate) fn stop(&mut self) {
        self.recording = None;
    }

    fn button(&mut self, id: &'static str, cx: &App) -> FocusHandle {
        self.buttons
            .entry(id)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
}

/// How keys are written on this computer.
pub fn key_style() -> KeyStyle {
    if cfg!(target_os = "macos") {
        KeyStyle::Mac
    } else {
        KeyStyle::Pc
    }
}

/// Whether every word of `filter` (lowercase) is in the binding's name, key (as written in
/// the engine or as shown) or group.
pub fn matches(b: &KeyBinding, filter: &str) -> bool {
    let key = b.key.as_deref().unwrap_or_default();
    let shown = if key.is_empty() {
        String::new()
    } else {
        key_label(key)
    };
    let text = format!("{} {key} {shown} {}", b.label, b.group).to_lowercase();
    filter.split_whitespace().all(|w| text.contains(w))
}

/// The accessible name of a binding's shortcut button.
pub fn shortcut_name(label: &str, shown: &str) -> String {
    format!("{label} shortcut: {shown}")
}

/// A key press as the engine writes keys (`Ctrl+Shift+N`); Ctrl is Cmd on macOS. `Err` says
/// why the key cannot be named.
pub fn key_text(keystroke: &gpui_kit::Keystroke, mac: bool) -> Result<String, String> {
    let m = &keystroke.modifiers;
    let mut parts = Vec::new();
    if m.control || (mac && m.platform) {
        parts.push("Ctrl".to_string());
    }
    if m.shift {
        parts.push("Shift".to_string());
    }
    if m.alt {
        parts.push("Alt".to_string());
    }
    let name = match keystroke.key.as_str() {
        "+" => "Plus".to_string(),
        "-" => "Minus".to_string(),
        "=" => "Equals".to_string(),
        "," => "Comma".to_string(),
        "." => "Period".to_string(),
        ";" => "Semicolon".to_string(),
        "/" => "Slash".to_string(),
        "\\" => "Backslash".to_string(),
        "[" => "OpenBracket".to_string(),
        "]" => "CloseBracket".to_string(),
        "`" => "Backtick".to_string(),
        "'" => "Quote".to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        k if k.len() > 1 => {
            let mut c = k.chars();
            c.next().map_or_else(String::new, |f| {
                f.to_uppercase().collect::<String>() + c.as_str()
            })
        }
        k => k.to_uppercase(),
    };
    parts.push(name);
    canonical_key(&parts.join("+"))
}

/// Whether `keystroke` is a modifier pressed alone, never a key of its own.
fn is_modifier(keystroke: &gpui_kit::Keystroke) -> bool {
    matches!(
        keystroke.key.as_str(),
        "shift" | "control" | "alt" | "platform" | "function" | "capslock" | ""
    )
}

impl Shell {
    /// The bindings' state (the Keyboard shortcuts Tab and Settings).
    pub fn keys_ui(&self) -> &KeysUi {
        &self.settings_ui.keys
    }

    /// Start recording binding `id`'s new key: the next key pressed is taken
    /// ([`Shell::record_key`]).
    pub(crate) fn start_recording(
        &mut self,
        id: &'static str,
        window: &Window,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let keys = &mut self.settings_ui.keys;
        keys.recording = Some(id);
        keys.recording_in = Some(window.window_handle());
        keys.pending = None;
        keys.message = None;
        let shell = cx.weak_entity();
        keys.interceptor = Some(cx.intercept_keystrokes(
            move |ev: &KeystrokeEvent, window: &mut Window, cx: &mut App| {
                let Some(shell) = shell.upgrade() else {
                    return;
                };
                let here = window.window_handle();
                let taken = shell.update(cx, |s, cx| {
                    if s.settings_ui.keys.recording_in != Some(here) {
                        // Typed in another window: that window's keys run as usual.
                        s.settings_ui.keys.stop();
                        cx.notify();
                        return false;
                    }
                    s.record_key(&ev.keystroke, cx)
                });
                if taken {
                    cx.stop_propagation();
                }
            },
        ));
        cx.notify();
    }

    /// While a binding records, the key pressed: Esc cancels; a key that cannot be bound says
    /// why; a key another binding has waits for Swap keys or Cancel; any other key is bound at
    /// once. Returns whether the key was taken.
    fn record_key(
        &mut self,
        keystroke: &gpui_kit::Keystroke,
        cx: &mut gpui_kit::Context<Self>,
    ) -> bool {
        let Some(id) = self.settings_ui.keys.recording else {
            return false;
        };
        if is_modifier(keystroke) {
            return true;
        }
        // The interceptor goes with the next frame.
        self.settings_ui.keys.recording = None;
        cx.notify();
        let m = &keystroke.modifiers;
        if keystroke.key == "escape" && !m.modified() {
            return true;
        }
        let mac = cfg!(target_os = "macos");
        let key = key_text(keystroke, mac)
            .and_then(|k| not_bindable_as(&k, key_style()).map_or(Ok(k), Err));
        match key {
            Err(why) => self.settings_ui.keys.message = Some((id, why)),
            Ok(key) => match self.session.key_conflict(id, &key) {
                Some(conflict) => {
                    self.settings_ui.keys.pending = Some(Pending {
                        id,
                        key,
                        reset: false,
                        conflict,
                    });
                }
                None => {
                    self.run("keys.set", &json!({ "command": id, "key": key }));
                }
            },
        }
        true
    }

    /// Run what a binding's row asked for, forgetting the last refused key.
    pub(crate) fn run_key_action(
        &mut self,
        id: &str,
        params: &Value,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        self.settings_ui.keys.message = None;
        self.run_in(cx, id, params);
    }

    /// Whether any binding's name, key or menu has every word of `filter` (lowercase).
    pub fn any_binding_matches(&self, filter: &str) -> bool {
        (self.session.key_bindings().iter()).any(|b| matches(b, filter))
    }
}

/// Run `f` on the Shell, from a control's handler.
fn on_shell(
    shell: &WeakEntity<Shell>,
    cx: &mut App,
    f: impl FnOnce(&mut Shell, &mut gpui_kit::Context<Shell>),
) {
    if let Some(shell) = shell.upgrade() {
        shell.update(cx, |s, cx| {
            f(s, cx);
            cx.notify();
        });
    }
}

/// What a binding's rows need from the Shell, read before drawing.
pub struct Bindings {
    bindings: Vec<KeyBinding>,
    conflicts: std::collections::BTreeMap<&'static str, KeyConflict>,
    recording: Option<&'static str>,
    pending: Option<Pending>,
    message: Option<(&'static str, String)>,
    /// Each binding's "Swap keys" tooltip and why a swap is refused, for the pending one.
    swap: Option<(String, Option<String>)>,
    buttons: std::collections::HashMap<&'static str, FocusHandle>,
}

impl Bindings {
    /// Read the bindings and mark the rows drawn in `window` this frame (so recording there
    /// goes on).
    pub fn of(shell: &mut Shell, window: &Window, cx: &App) -> Self {
        let bindings = shell.session.key_bindings();
        let conflicts = shell.session.key_conflicts();
        let keys = &mut shell.settings_ui.keys;
        keys.drawn.insert(window.window_handle());
        let ids: Vec<&'static str> = bindings.iter().map(|b| b.id).collect();
        for id in ids {
            keys.button(id, cx);
        }
        let pending = keys.pending.clone();
        let swap = pending.as_ref().map(|p| {
            let tip = match shell.session.shortcut(p.id) {
                Some(old) => format!("“{}” gets {}", p.conflict.label, key_label(old)),
                None => format!("“{}” is left without a key", p.conflict.label),
            };
            (tip, shell.session.swap_refused(p.id, p.conflict.id))
        });
        let keys = &shell.settings_ui.keys;
        Self {
            bindings,
            conflicts,
            recording: keys.recording,
            pending,
            message: keys.message.clone(),
            swap,
            buttons: keys.buttons.clone(),
        }
    }

    /// Whether any binding has a key of the user's own.
    pub fn any_custom(&self) -> bool {
        self.bindings.iter().any(KeyBinding::is_custom)
    }

    /// The recording button's focus: it keeps the keyboard while it records.
    pub fn recording_focus(&self) -> Option<FocusHandle> {
        self.buttons.get(self.recording?).cloned()
    }

    /// The bindings `filter` (lowercase) matches, under their menus' headings, as rows, in a
    /// page `width` wide (its last frame's). Returns how many bindings are shown.
    pub fn rows(
        &self,
        filter: &str,
        width: f32,
        shell: &WeakEntity<Shell>,
        look: &Look,
        out: &mut Vec<AnyElement>,
    ) -> usize {
        // The command column narrows in a narrow Panel, then goes above (egui's).
        let room = width - look.pt(size::FIELD_NARROW) - look.pt(size::FIELD);
        let label_w =
            (room >= look.pt(size::LABEL_COLUMN_WIDE)).then(|| room.min(look.pt(size::COLUMN)));
        let mut shown = 0;
        for group in key_binding_groups() {
            let rows: Vec<&KeyBinding> = (self.bindings.iter())
                .filter(|b| b.group == group && matches(b, filter))
                .collect();
            if rows.is_empty() {
                continue;
            }
            out.push(
                components::section_header(group, look)
                    .mt(px(look.pt(space::XL)))
                    .into_any_element(),
            );
            for b in rows {
                shown += 1;
                out.push(self.row(b, label_w, shell, look));
            }
        }
        shown
    }

    /// One binding: its name, its shortcut (click to record), Clear and Reset, and under it
    /// a refused key, a conflict to resolve or another binding with the same key.
    fn row(
        &self,
        b: &KeyBinding,
        label_w: Option<f32>,
        shell: &WeakEntity<Shell>,
        look: &Look,
    ) -> AnyElement {
        let ch = look.chrome;
        let warn = |t: String| {
            let t: SharedString = t.into();
            div()
                .pl(px(look.pt(space::L)))
                .text_color(rgba(ch.warn))
                .child(t.clone())
                .test_text(t)
        };
        let name = div()
            .min_w(px(0.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(div().child(b.label).test_text(b.label));
        let line = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::XS)));
        let line = match label_w {
            // The name beside its buttons, in a column.
            Some(w) => line
                .child(name.w(px(w)).flex_none())
                .children(self.buttons(b, shell, look)),
            None => line.children(self.buttons(b, shell, look)),
        };
        let above = label_w.is_none().then(|| {
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .mt(px(look.pt(space::XS)))
                .child(div().child(b.label).test_text(b.label))
        });
        let mut row = div()
            .id(ElementId::Name(format!("key-row-{}", b.id).into()))
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XXS)))
            // In a Panel too narrow for the column each name is above its buttons.
            .children(above)
            .child(line);
        if let Some((_, why)) = self.message.as_ref().filter(|m| m.0 == b.id) {
            row = row.child(warn(why.clone()));
        }
        if let Some(p) = self.pending.as_ref().filter(|p| p.id == b.id) {
            row = row.child(warn(format!(
                "{} is already the key of “{}”.",
                key_label(&p.key),
                p.conflict.label
            )));
            let (tip, refused) = self.swap.clone().unwrap_or_default();
            if let Some(why) = &refused {
                row = row.child(warn(format!("{why}; pick another key.")));
            }
            let params = if p.reset {
                ("keys.reset", json!({ "command": p.id, "swap": true }))
            } else {
                (
                    "keys.set",
                    json!({ "command": p.id, "key": p.key, "swap": true }),
                )
            };
            let (s1, s2) = (shell.clone(), shell.clone());
            row = row.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(look.pt(space::XS)))
                    .pl(px(look.pt(space::L)))
                    .child(
                        components::button(
                            ElementId::Name(format!("key-swap-{}", b.id).into()),
                            "Swap keys",
                            look,
                        )
                        .disabled(refused.is_some())
                        .with_tip(tip)
                        .on_click(move |_, _, cx| {
                            let (id, params) = params.clone();
                            on_shell(&s1, cx, |s, cx| {
                                s.settings_ui.keys.pending = None;
                                s.run_key_action(id, &params, cx);
                            });
                        }),
                    )
                    .child(
                        components::button(
                            ElementId::Name(format!("key-cancel-{}", b.id).into()),
                            "Cancel",
                            look,
                        )
                        .on_click(move |_, _, cx| {
                            on_shell(&s2, cx, |s, _| s.settings_ui.keys.pending = None);
                        }),
                    ),
            );
        } else if let Some(c) = self.conflicts.get(b.id) {
            row = row.child(warn(format!(
                "{} is also the key of “{}”.",
                key_label(&c.key),
                c.label
            )));
        }
        row.into_any_element()
    }

    /// A binding's shortcut button (click to record), Clear and Reset.
    fn buttons(&self, b: &KeyBinding, shell: &WeakEntity<Shell>, look: &Look) -> [Button; 3] {
        let ch = look.chrome;
        let id = b.id;
        let recording = self.recording == Some(id);
        let shown = if recording {
            PRESS_A_KEY.to_string()
        } else {
            b.key.as_deref().map_or_else(|| "None".into(), key_label)
        };
        let mut record = components::button(
            ElementId::Name(format!("key-{id}").into()),
            shown.clone(),
            look,
        )
        .accessibility_label(shortcut_name(b.label, &shown))
        .w(px(look.pt(size::FIELD_NARROW)))
        .selected(recording)
        .when(recording, |r| r.bg(rgba(ch.selection)))
        .when(b.key.is_none() && !recording, |r| {
            r.text_color(rgba(ch.muted))
        })
        .with_tip("Click, then press the new key");
        if let Some(focus) = self.buttons.get(id) {
            record = record.track_focus(focus);
        }
        // A press anywhere else stops recording, as in egui.
        let s = shell.clone();
        let record = record.when(recording, |r| {
            r.on_mouse_down_out(move |_, _, cx| {
                on_shell(&s, cx, |s, _| s.settings_ui.keys.stop());
            })
        });
        let s = shell.clone();
        let record = record.on_click(move |_, window, cx| {
            on_shell(&s, cx, |s, cx| {
                s.start_recording(id, window, cx);
                if let Some(f) = s.settings_ui.keys.buttons.get(id) {
                    window.focus(f, cx);
                }
            });
        });
        let s = shell.clone();
        let clear = components::button(
            ElementId::Name(format!("key-clear-{id}").into()),
            "Clear",
            look,
        )
        .accessibility_label(format!("Clear the {} shortcut", b.label))
        .disabled(b.key.is_none())
        .with_tip("No key for this command")
        .on_click(move |_, _, cx| {
            on_shell(&s, cx, |s, cx| {
                s.settings_ui.keys.stop();
                s.settings_ui.keys.pending = None;
                s.run_key_action("keys.clear", &json!({ "command": id }), cx);
            });
        });
        let default = b.default.map_or_else(|| "none".into(), key_label);
        let default_key = b.default;
        let s = shell.clone();
        let reset = components::button(
            ElementId::Name(format!("key-reset-{id}").into()),
            "Reset",
            look,
        )
        .accessibility_label(format!("Reset the {} shortcut", b.label))
        .disabled(!b.is_custom())
        .with_tip(format!("Back to the default key ({default})"))
        .on_click(move |_, _, cx| {
            on_shell(&s, cx, |s, cx| {
                s.settings_ui.keys.stop();
                s.settings_ui.keys.pending = None;
                let conflict = default_key.and_then(|d| s.session.key_conflict(id, d));
                match (default_key, conflict) {
                    (Some(key), Some(conflict)) => {
                        s.settings_ui.keys.pending = Some(Pending {
                            id,
                            key: key.to_string(),
                            reset: true,
                            conflict,
                        });
                    }
                    _ => s.run_key_action("keys.reset", &json!({ "command": id }), cx),
                }
            });
        });
        [record, clear, reset]
    }
}

/// The Keyboard shortcuts Tab's page above the rows: its title, what to do, Reset all.
pub fn head(any_custom: bool, shell: &WeakEntity<Shell>, look: &Look) -> Vec<AnyElement> {
    let s = shell.clone();
    vec![
        components::title(TITLE, look)
            .test_support()
            .into_any_element(),
        div()
            .text_color(rgba(look.chrome.muted))
            .text_size(px(look.pt(text::BODY)))
            .child(INTRO)
            .test_text(INTRO)
            .into_any_element(),
        div()
            .flex()
            .child(
                components::button("keys-reset-all", "Reset all", look)
                    .disabled(!any_custom)
                    .with_tip("Every shortcut back to its default")
                    .on_click(move |_, _, cx| {
                        on_shell(&s, cx, |s, cx| {
                            s.run_key_action("keys.reset_all", &json!({}), cx);
                        });
                    }),
            )
            .into_any_element(),
    ]
}
