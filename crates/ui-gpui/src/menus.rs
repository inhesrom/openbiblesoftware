//! Menus that open and close (#387): the engine's menu items ([`obs_engine::MenuItem`]) as
//! [`Entry`] rows, drawn in a `gpui-base` [`Popover`]. The menu bar's menus, a Launcher's list,
//! the toolbar's own menu and the » overflow menu are all built from these.
//!
//! The popover gives each menu its behaviour: a click, Enter or Space on its trigger opens it,
//! the keyboard goes into it, a press outside or Escape closes it, and the keyboard goes back
//! to the trigger. Inside, ↑ and ↓ (and Tab) move between the items, Enter or Space runs one,
//! and a submenu opens beside its item. Running an item closes its menu and every menu it was
//! opened from.

use gpui_kit::base::actions::{Cancel, Confirm};
use gpui_kit::base::{Button, Popover, PopoverState, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, ElementId, Entity, Focusable as _, KeyDownEvent, Role, SharedString,
    Toggled, WeakEntity, Window, div, px,
};
use obs_engine::key_bindings::{KeyStyle, key_label};
use obs_engine::{MenuItem, Session, TabKind};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::theme::Look;
use crate::tokens::{rgba, size, space, text};

/// One row of a menu, as drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// An item that runs `command` with `params`.
    Item(Item),
    /// A submenu: its title and rows. Disabled with `note` saying why.
    Submenu {
        title: String,
        entries: Vec<Entry>,
        enabled: bool,
        note: Option<String>,
    },
    /// A small heading inside a menu (the Reading layout's "Reading column width").
    Heading(String),
    Separator,
}

/// A menu item that runs a command.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Its element id within the menu.
    pub key: String,
    pub label: String,
    /// Its Keyboard shortcut as the platform writes it.
    pub shortcut: Option<String>,
    pub enabled: bool,
    /// A toggle's state, or a choice's (checked: the current one).
    pub checked: Option<bool>,
    /// Why it is disabled.
    pub note: Option<String>,
    pub command: &'static str,
    pub params: Value,
}

/// How this platform writes keys: `Ctrl+W` on Linux and Windows, `⌘W` on macOS (#262).
pub fn key_style() -> KeyStyle {
    if cfg!(target_os = "macos") {
        KeyStyle::Mac
    } else {
        KeyStyle::Pc
    }
}

/// Command `id`'s Keyboard shortcut as the platform writes it, if it has one.
pub fn shortcut_label(session: &Session, id: &str) -> Option<String> {
    session.shortcut(id).map(|k| key_label(k, key_style()))
}

/// `text` followed by command `id`'s shortcut in parentheses, when it has one (the egui app's
/// `with_key`).
pub fn with_key(session: &Session, text: &str, id: &str) -> String {
    match shortcut_label(session, id) {
        Some(k) => format!("{text} ({k})"),
        None => text.to_string(),
    }
}

/// Why a menu item that is not built yet cannot run, when no ticket names it.
pub const NOT_YET: &str = "Not available yet";

/// Which ticket a not-yet-built menu item arrives with (the egui menu bar's `not_yet`).
fn not_yet(id: &str) -> &'static str {
    match id {
        "library.import" => "Import a local USFM file or folder",
        "layout.save" => "Saved Layouts arrive with #37",
        "word_info.word_study" => "Rest the pointer on a word with a Strong's number first",
        _ => NOT_YET,
    }
}

#[cfg(feature = "test-support")]
thread_local! {
    static USER_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Count one read of the User database for a menu's rows (the Notebooks, the Layouts).
pub(crate) fn count_user_read() {
    #[cfg(feature = "test-support")]
    USER_READS.with(|c| c.set(c.get() + 1));
}

/// Tests: how many times this thread has read the User database for a menu's rows (the
/// Notebooks in text, the Layouts' cards). The rows are made only while their menu is open.
#[cfg(feature = "test-support")]
pub fn user_reads() -> usize {
    USER_READS.with(|c| c.get())
}

/// The rows of `items` for the Session as it is: each command's label, shortcut, whether it can
/// run, a toggle's check (the egui Shell's `menu_item`). Made only while their menu is open:
/// some read the User database.
pub fn entries(session: &Session, items: &[MenuItem]) -> Vec<Entry> {
    let mut out = Vec::new();
    for item in items {
        entry(session, *item, &mut out);
    }
    out
}

/// The rows of `items` for the Session of the Shell `host` runs its commands in.
pub(crate) fn host_entries(host: &Host, items: &[MenuItem], cx: &App) -> Vec<Entry> {
    match host.shell.upgrade() {
        Some(shell) => entries(shell.read(cx).session(), items),
        None => Vec::new(),
    }
}

fn entry(session: &Session, item: MenuItem, out: &mut Vec<Entry>) {
    match item {
        MenuItem::Separator => out.push(Entry::Separator),
        MenuItem::Command(id) => {
            if let Some(e) = command_entry(session, id) {
                out.push(Entry::Item(e));
            }
        }
        MenuItem::Choice { title, command } => {
            let (options, current) = obs_engine::choices(session, command);
            let entries = options
                .into_iter()
                .map(|(value, label)| {
                    Entry::Item(Item {
                        key: format!("{command}-{value}"),
                        label: label.to_string(),
                        shortcut: None,
                        enabled: true,
                        checked: Some(value == current),
                        note: None,
                        command,
                        params: json!({ "value": value }),
                    })
                })
                .collect();
            let enabled = session.is_enabled(command);
            out.push(Entry::Submenu {
                title: title.to_string(),
                entries,
                enabled,
                note: (!enabled).then(|| "Focus a Resource Tab first".to_string()),
            });
        }
        MenuItem::Notebooks => {
            let notebooks = if session.user.is_some() {
                count_user_read();
                session.notebooks().unwrap_or_default()
            } else {
                Vec::new()
            };
            let entries = notebooks
                .into_iter()
                .map(|n| {
                    Entry::Item(Item {
                        key: format!("notebook-{}", n.id),
                        label: n.name.clone(),
                        shortcut: None,
                        enabled: true,
                        checked: Some(n.show_in_text),
                        note: None,
                        command: "notebook.show_in_text",
                        params: json!({ "id": n.id, "show": !n.show_in_text }),
                    })
                })
                .collect();
            let enabled = session.is_enabled("notebook.show_in_text");
            out.push(Entry::Submenu {
                title: "Notebooks in text".into(),
                entries,
                enabled,
                note: (!enabled).then(|| "Notebooks are kept in the User database".to_string()),
            });
        }
        MenuItem::RecentlyClosed => {
            let closed = session.recently_closed_labels();
            let enabled = !closed.is_empty();
            let entries = closed
                .into_iter()
                .map(|(id, label)| {
                    Entry::Item(Item {
                        key: format!("closed-{id}"),
                        label,
                        shortcut: None,
                        enabled: true,
                        checked: None,
                        note: None,
                        command: "tab.reopen_closed",
                        params: json!({ "closed": id }),
                    })
                })
                .collect();
            out.push(Entry::Submenu {
                title: "Recently closed".into(),
                entries,
                enabled,
                note: (!enabled).then(|| "No Tab has been closed yet".to_string()),
            });
        }
        MenuItem::Submenu { title, items } => out.push(Entry::Submenu {
            title: title.to_string(),
            entries: entries(session, items),
            enabled: true,
            note: None,
        }),
        MenuItem::ReadingLayout => out.push(reading_layout(session)),
        MenuItem::Resources => {
            for e in session.library.entries() {
                let m = &e.manifest;
                out.push(Entry::Item(Item {
                    key: format!("resource-{}", m.resource_id),
                    label: format!("{} — {}", m.abbreviation, m.title),
                    shortcut: None,
                    enabled: true,
                    checked: None,
                    note: None,
                    command: "toolbar.open_resource",
                    params: json!({ "id": m.resource_id }),
                }));
            }
        }
        MenuItem::Layouts => {
            // A saved Layout restores; a Built-in one is made for this library (#140).
            count_user_read();
            for card in session.layout_cards() {
                out.push(Entry::Item(Item {
                    key: format!("layout-{}", card.name),
                    label: card.name.clone(),
                    shortcut: None,
                    enabled: card.unavailable.is_none(),
                    checked: None,
                    note: card.unavailable.map(str::to_string),
                    command: if card.builtin {
                        "layout.builtin"
                    } else {
                        "layout.restore"
                    },
                    params: json!({ "name": card.name }),
                }));
            }
        }
        MenuItem::Favorites => {
            for f in session.home_favorites() {
                out.push(Entry::Item(Item {
                    key: format!("favorite-{}", f.id),
                    label: f.label.clone(),
                    shortcut: None,
                    enabled: true,
                    checked: None,
                    note: None,
                    command: "favorite.open",
                    params: json!({ "id": f.id }),
                }));
            }
        }
    }
}

/// A command's row: its label (Get Resources with its count of updates), its shortcut, a
/// toggle's check; a command that needs a Tab runs on the focused one (#226).
pub fn command_entry(session: &Session, id: &'static str) -> Option<Item> {
    let spec = session.commands().get(id).copied()?;
    let checked = match id {
        "view.red_letter" => Some(session.text.red_letter),
        "view.highlights" => Some(session.appearance.show_highlights),
        "view.toolbar_auto_hide" => Some(session.toolbar.auto_hide),
        "view.footnote_markers" => Some(
            session.is_enabled(id)
                && (session.workspace.focused())
                    .and_then(|t| session.workspace.tab(t))
                    .is_some_and(|t| t.footnote_markers),
        ),
        _ => None,
    };
    let label = match id {
        "library.get_resources" => match session.resource_updates().updates.len() {
            0 => spec.label.to_string(),
            1 => format!("{} (1 update)", spec.label),
            n => format!("{} ({n} updates)", spec.label),
        },
        _ => spec.label.to_string(),
    };
    let needs_tab = spec.params.iter().any(|p| p.name == "tab" && p.required);
    let focused = session.workspace.focused();
    let has_tab = !needs_tab || focused.is_some();
    let enabled = session.is_enabled(id) && has_tab;
    let note = if enabled {
        None
    } else if has_tab {
        Some(not_yet(id).to_string())
    } else {
        Some("Open a Tab first".to_string())
    };
    let params = match focused {
        Some(t) if needs_tab => json!({ "tab": t.0 }),
        _ => json!({}),
    };
    Some(Item {
        key: id.to_string(),
        label,
        shortcut: shortcut_label(session, id),
        enabled,
        checked,
        note,
        command: id,
        params,
    })
}

/// View → Reading layout (#209): the focused Resource Tab's own choices, each run as
/// `tab.reading_layout`.
fn reading_layout(session: &Session) -> Entry {
    let ws = &session.workspace;
    let tab = ws
        .focused()
        .filter(|t| matches!(ws.tab(*t).map(|t| &t.kind), Some(TabKind::Resource(_))));
    let Some(tab) = tab else {
        return Entry::Submenu {
            title: "Reading layout".into(),
            entries: Vec::new(),
            enabled: false,
            note: Some("Focus a Resource Tab to choose its Reading layout".into()),
        };
    };
    let shown = session.reading_layout(tab);
    let item = |key: String, label: &str, checked: bool, mut params: Value| {
        params["tab"] = json!(tab.0);
        Entry::Item(Item {
            key,
            label: label.to_string(),
            shortcut: None,
            enabled: true,
            checked: Some(checked),
            note: None,
            command: "tab.reading_layout",
            params,
        })
    };
    let mut entries = Vec::new();
    for (flow, id, label) in obs_engine::TEXT_FLOWS {
        entries.push(item(
            format!("flow-{id}"),
            label,
            shown.flow == flow,
            json!({ "flow": id }),
        ));
    }
    entries.push(Entry::Separator);
    for (param, label, on) in [
        (
            "large_chapter_numbers",
            "Large chapter numbers",
            shown.large_chapter_numbers,
        ),
        (
            "section_headings",
            "Section headings",
            shown.section_headings,
        ),
        ("justified", "Justified text", shown.justified),
    ] {
        entries.push(item(param.to_string(), label, on, json!({ param: !on })));
    }
    entries.push(Entry::Separator);
    entries.push(Entry::Heading("Reading column width".into()));
    for (column, id, label) in obs_engine::COLUMN_WIDTHS {
        entries.push(item(
            format!("column-{id}"),
            label,
            shown.column == column,
            json!({ "column": id }),
        ));
    }
    entries.push(Entry::Separator);
    let own = ws.tab(tab).is_some_and(|t| !t.reading_layout.is_default());
    entries.push(Entry::Item(Item {
        key: "reading-defaults".into(),
        label: "Use defaults".into(),
        shortcut: None,
        enabled: own,
        checked: None,
        note: (!own).then(|| "Follow the Reading layout defaults in Settings".to_string()),
        command: "tab.reading_layout",
        params: json!({ "tab": tab.0, "reset": true }),
    }));
    Entry::Submenu {
        title: "Reading layout".into(),
        entries,
        enabled: true,
        note: None,
    }
}

/// A menu's trigger in the menu bar or the toolbar: a flat button named `name`.
pub fn trigger(id: impl Into<ElementId>, name: impl Into<SharedString>, look: &Look) -> Button {
    let ch = look.chrome;
    let name: SharedString = name.into();
    let ring = rgba(ch.lapis);
    let ring_width = look.focus_width();
    Button::new(id)
        .accessibility_label(name.clone())
        .h(px(look.pt(size::CONTROL)))
        .px(px(look.pt(space::M)))
        .rounded(px(look.pt(crate::tokens::radius::M)))
        .text_size(px(look.pt(text::BODY)))
        .text_color(rgba(ch.ink))
        // The ring's room is kept when unfocused, so focus does not move the label.
        .border(px(ring_width))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .styles(|s| s.selected(move |s| s.bg(rgba(ch.selection))))
}

/// What a menu's rows run their commands in, and the menus to close when one runs (the menu
/// itself and those it was opened from, innermost last).
#[derive(Clone)]
pub struct Host {
    pub shell: WeakEntity<Shell>,
    pub open: Vec<Entity<PopoverState>>,
}

impl Host {
    fn within(&self, state: Entity<PopoverState>) -> Self {
        let mut open = self.open.clone();
        open.push(state);
        Self {
            shell: self.shell.clone(),
            open,
        }
    }

    /// Close every menu, the innermost first, so the keyboard goes back to the first trigger.
    pub fn close(&self, window: &mut Window, cx: &mut App) {
        for state in self.open.iter().rev() {
            state.update(cx, |s, cx| s.dismiss(window, cx));
        }
    }

    /// Close the menus, then run `command` in the Shell.
    pub fn run(&self, command: &'static str, params: &Value, window: &mut Window, cx: &mut App) {
        self.close(window, cx);
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |s, cx| {
                s.run_in(cx, command, params);
            });
        }
    }
}

/// A menu that opens from `trigger`: `name` is what a screen reader calls it, `anchor` where it
/// opens (under the trigger by default; beside it for a submenu or a side toolbar).
pub fn popover(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    trigger: Button,
    entries: Vec<Entry>,
    anchor: Anchor,
    host: Host,
    look: &Look,
) -> Popover {
    let name: SharedString = name.into();
    let look = look.clone();
    popover_with(id, trigger, anchor, host, move |host, window, _| {
        menu_column(name, entries, host, &look, window)
    })
}

/// A popover whose content is any element (a Launcher's pane, Customize toolbar): `content`
/// is given the host that closes it.
pub fn popover_with(
    id: impl Into<ElementId>,
    trigger: Button,
    anchor: Anchor,
    host: Host,
    content: impl FnOnce(&Host, &mut Window, &mut App) -> AnyElement + 'static,
) -> Popover {
    popover_keyed(id, trigger, anchor, host, None, content)
}

/// A Launcher's pane (#478) dropped from `trigger`, `offset` from it: the popover gives the
/// keyboard to `focus` (the pane's field) as it opens, Escape or a press outside closes it and
/// the keyboard goes back. `content` is the pane, made while it is open.
pub fn pane_popover(
    id: impl Into<ElementId>,
    trigger: Button,
    anchor: Anchor,
    offset: gpui_kit::Pixels,
    focus: &gpui_kit::FocusHandle,
    content: Option<AnyElement>,
) -> Popover {
    Popover::new(id)
        .anchor(anchor)
        .offset(offset)
        .trigger(MenuTrigger(trigger))
        .track_focus(focus)
        .content(move |_, _, _| content.unwrap_or_else(|| div().into_any_element()))
}

/// What a menu does with a key its rows leave (the menu bar's ← and →).
pub type MenuKeys = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

/// [`popover_with`], with `keys` given the keys the menu's rows leave.
pub fn popover_keyed(
    id: impl Into<ElementId>,
    trigger: Button,
    anchor: Anchor,
    host: Host,
    keys: Option<MenuKeys>,
    content: impl FnOnce(&Host, &mut Window, &mut App) -> AnyElement + 'static,
) -> Popover {
    let id: ElementId = id.into();
    let key = ElementId::Name(format!("{id:?}-menu-focus").into());
    Popover::new(id)
        .anchor(anchor)
        .trigger(MenuTrigger(trigger))
        .content(move |state, window, cx| {
            let host = host.within(cx.entity());
            let menu = content(&host, window, cx);
            focused_menu(key, state, menu, keys, window, cx)
        })
}

/// The popover's keyboard goes to the menu's own element when it opens, under the popover's
/// surface, so the keys the menu and what holds it handle (↑ ↓, ← →) reach it before an item
/// has the keyboard. Escape still reaches the popover, which closes and gives the keyboard
/// back.
fn focused_menu(
    key: ElementId,
    state: &PopoverState,
    menu: AnyElement,
    keys: Option<MenuKeys>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let handle = window
        .use_keyed_state(key, cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    if state.focus_handle(cx).is_focused(window) {
        handle.focus(window, cx);
    }
    div()
        .track_focus(&handle)
        .on_key_down(move |e, window, cx| {
            arrow_keys(e, window, cx);
            if let Some(keys) = &keys {
                keys(e, window, cx);
            }
        })
        .child(menu)
        .into_any_element()
}

/// ↑ and ↓ move the keyboard through a menu's items, as Tab and Shift+Tab do.
pub fn arrow_keys(e: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let k = &e.keystroke;
    if k.modifiers.modified() {
        return;
    }
    match k.key.as_str() {
        "down" => {
            window.focus_next(cx);
            cx.stop_propagation();
        }
        "up" => {
            window.focus_prev(cx);
            cx.stop_propagation();
        }
        _ => {}
    }
}

/// A menu's frame and rows: as tall as its rows, up to the window's height under the menu
/// bar (egui keeps a menu on screen; its rows are egui's item spacing apart, #479), then it
/// scrolls.
pub fn menu_column(
    name: SharedString,
    entries: Vec<Entry>,
    host: &Host,
    look: &Look,
    window: &Window,
) -> AnyElement {
    let ch = look.chrome;
    let room = window.viewport_size().height.as_f32()
        - crate::menu_bar::menu_bar_height(look)
        - look.pt(space::M);
    let mut menu = components::menu(name.clone(), look)
        .on_key_down(arrow_keys)
        .max_h(px(room.max(look.pt(crate::tokens::size::PROSE))))
        .overflow_y_scroll();
    for (i, e) in entries.into_iter().enumerate() {
        menu = match e {
            Entry::Separator => menu.child(components::menu_separator(look)),
            Entry::Heading(t) => menu.child(
                div()
                    .flex_none()
                    .px(px(look.pt(space::M)))
                    .py(px(look.pt(space::XXS)))
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.muted))
                    .child(t.clone())
                    .test_text(t),
            ),
            Entry::Item(item) => menu.child(item_row(item, host, look)),
            Entry::Submenu {
                title,
                entries,
                enabled,
                note,
            } => {
                // → on the item opens its submenu, as Enter does (egui's `SubMenu`), before the
                // menu bar takes → to the next menu; ← in the submenu closes it, back to its
                // item (#504).
                let trigger = row_button(
                    ElementId::Name(format!("{name}-sub-{i}").into()),
                    &title,
                    None,
                    None,
                    true,
                    look,
                )
                .disabled(!enabled)
                .when_some(note, why_disabled)
                .on_key_down(|e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "right" && !e.keystroke.modifiers.modified() {
                        cx.stop_propagation();
                        window.dispatch_action(Box::new(Confirm { secondary: false }), cx);
                    }
                });
                let back: MenuKeys = Box::new(|e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "left" && !e.keystroke.modifiers.modified() {
                        cx.stop_propagation();
                        window.dispatch_action(Box::new(Cancel), cx);
                    }
                });
                let sub_name = SharedString::from(title);
                let sub_look = look.clone();
                menu.child(popover_keyed(
                    ElementId::Name(format!("{name}-submenu-{i}").into()),
                    trigger,
                    Anchor::LeftCenter,
                    host.clone(),
                    Some(back),
                    move |host, window, _| menu_column(sub_name, entries, host, &sub_look, window),
                ))
            }
        };
    }
    menu.into_any_element()
}

/// One item: the check (or its room), the label, then the shortcut.
fn item_row(item: Item, host: &Host, look: &Look) -> Button {
    let host = host.clone();
    let Item {
        key,
        label,
        shortcut,
        enabled,
        checked,
        note,
        command,
        params,
    } = item;
    let b = row_button_with_icon(
        ElementId::Name(format!("item-{key}").into()),
        &label,
        shortcut.as_deref(),
        checked,
        crate::icons::for_command(command),
        false,
        look,
    )
    .disabled(!enabled)
    .when_some(note, why_disabled);
    b.on_click(move |_, window, cx| host.run(command, &params, window, cx))
}

/// A disabled row (or Word Info's buttons) says why: to a screen reader as its description,
/// and on hover (the egui menu's `on_disabled_hover_text`).
pub(crate) fn why_disabled(b: Button, note: String) -> Button {
    let tip: SharedString = note.into();
    b.aria_description(tip.clone()).with_tip(tip)
}

/// A menu's trigger as its popover holds it: marked selected, and expanded for a screen
/// reader, while its menu is open.
struct MenuTrigger(Button);

impl gpui_kit::base::Selectable for MenuTrigger {
    fn selected(self, selected: bool) -> Self {
        Self(self.0.selected(selected))
    }

    fn is_selected(&self) -> bool {
        self.0.is_selected()
    }

    fn open(self, open: bool) -> Self {
        Self(self.0.selected(open).aria_expanded(open))
    }
}

impl IntoElement for MenuTrigger {
    type Element = <Button as IntoElement>::Element;

    fn into_element(self) -> Self::Element {
        self.0.into_element()
    }
}

/// A menu row's button: `checked` draws a check (or leaves its room), `submenu` egui's ▸.
pub fn row_button(
    id: ElementId,
    label: &str,
    shortcut: Option<&str>,
    checked: Option<bool>,
    submenu: bool,
    look: &Look,
) -> Button {
    row_button_with_icon(id, label, shortcut, checked, None, submenu, look)
}

/// [`row_button`] as egui's menu items (`Shell::menu_item`, #479): a toggle's check, else the
/// command's `icon` (egui's `icons::for_command`), else a blank of its room, in the muted
/// colour at `size::ICON`; the label `space::XS` (egui's `icon_spacing`) after it; the
/// shortcut in the label's size, muted, at the right; a submenu's ▸ in the ink at the right.
pub fn row_button_with_icon(
    id: ElementId,
    label: &str,
    shortcut: Option<&str>,
    checked: Option<bool>,
    icon: Option<Icon>,
    submenu: bool,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let ring = rgba(ch.lapis);
    let ring_width = look.focus_width();
    let label: SharedString = label.to_string().into();
    let ink = rgba(ch.ink);
    let mut b = Button::new(id)
        .role(match checked {
            Some(_) => Role::MenuItemCheckBox,
            None => Role::MenuItem,
        })
        .accessibility_label(label.clone())
        .justify_between()
        // egui's button: its atoms `space::XS` apart, a grow between the label and what is at
        // the right.
        .gap(px(look.pt(space::M)))
        // A control tall, however long the menu (a menu taller than its room scrolls).
        .h(px(look.pt(size::ROW)))
        .flex_none()
        .px(px(components::menu_row_padding(look)))
        .rounded(px(look.pt(crate::tokens::radius::S)))
        .text_size(px(look.pt(text::BODY)))
        .text_color(ink)
        .border(px(ring_width))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.bg(rgba(ch.selection)).border_color(ring))
        .styles(|s| s.disabled(move |s| s.text_color(rgba(ch.muted))));
    if let Some(on) = checked {
        b = b.aria_toggled(if on { Toggled::True } else { Toggled::False });
    }
    if let Some(s) = shortcut {
        b = b.aria_keyshortcuts(s.to_string());
    }
    let icon_room = look.pt(size::ICON);
    let shown = match checked {
        Some(true) => Some(Icon::Check),
        Some(false) => None,
        None => icon,
    };
    b.child(
        div()
            .flex()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .child(
                div()
                    .size(px(icon_room))
                    .flex_none()
                    .children(shown.map(|i| i.element(icon_room, rgba(ch.muted)))),
            )
            .child(div().child(label.clone()).test_text(label)),
    )
    .children(shortcut.map(|s| {
        let s: SharedString = s.to_string().into();
        div()
            .text_color(rgba(ch.muted))
            .child(s.clone())
            .test_text(s)
    }))
    .when(submenu, |b| {
        b.child(components::submenu_arrow(ch.ink, look))
    })
}
