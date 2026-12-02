//! The Favorites and History Tools (#155), and the star in each Tab header that adds the Tab's
//! Current location to Favorites (the egui app's `shell/favorites_tab.rs`). Opening a
//! Favorite or a Visit runs `favorite.open` or `history.open`: the most recent Tab of that
//! kind moves there, else a new one opens. Everything they show is the Session's, kept in
//! memory (`Session::favorites`, `Session::history`): a frame reads no file or database.

use std::collections::HashMap;
use std::ops::Range;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnchoredPositionMode, AnyElement, AnyWindowHandle, App, ClickEvent, Context, Div, ElementId,
    Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseUpEvent, Render, Role,
    ScrollHandle, SharedString, Stateful, UniformListScrollHandle, WeakEntity, Window, anchored,
    deferred, div, point, px,
};
use obs_engine::{Session, TabId};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::menu_state::MenuState;
use crate::theme::{self, Look};
use crate::tokens::{radius, rgba, size, space, text};
use crate::workspace::{HeaderMenu, TabView, command_held};

/// The empty Favorites' and History's button (#223).
pub const OPEN_LIBRARY: &str = "Open the Library";
/// The button when nothing matches the filter.
pub const CLEAR_FILTER: &str = "Clear the filter";
/// The Favorites rows' and the History rows' tooltips.
pub const FAVORITE_HINT: &str = "Open (Ctrl/Cmd-click: in a new split)";
pub const VISIT_HINT: &str = "Go back there (Ctrl/Cmd-click: in a new split)";
/// The right-click menu's items.
pub const OPEN_IN_SPLIT: &str = "Open in a new split";
pub const MOVE_TO_FOLDER: &str = "Move to folder";
pub const NO_FOLDER: &str = "No folder";
pub const REMOVE: &str = "Remove from Favorites";
/// The New folder field's name (the right-click menu's and the Tab menu's).
pub const NEW_FOLDER: &str = "New folder";
/// The Tab menu's item.
pub const ADD_TO_FOLDER: &str = "Add to Favorites folder";
pub const CLEAR_HISTORY: &str = "Clear History…";
pub const CLEAR_HISTORY_ASK: &str = "Clear all of History? This cannot be undone.";

/// What the header's star shows for Tab `tab`: nothing for a Tab without a Current location
/// (or with no User database), else the Favorite of its location, if it has one.
pub fn star_of(session: &Session, tab: TabId) -> Option<Option<i64>> {
    session.user.as_ref()?;
    session.location_of(tab)?;
    Some(session.favorite_of(tab).map(|f| f.id))
}

/// The star's accessible name for Tab `title`: what a click does.
pub fn star_label(favorite: Option<i64>, title: &str) -> String {
    match favorite {
        Some(_) => format!("Remove {title} from Favorites"),
        None => format!("Add {title} to Favorites"),
    }
}

/// The header's star (#155): ★ in gilt when the Tab's Current location is a Favorite (a
/// click removes it), else ☆ (a click adds it). Its tooltip says what it does, with
/// `favorite.add`'s key.
pub fn star_button(
    tab: TabId,
    favorite: Option<i64>,
    title: &str,
    session: &Session,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let tip = match favorite {
        Some(_) => REMOVE.to_string(),
        None => crate::menus::with_key(session, "Add to Favorites", "favorite.add"),
    };
    let (icon, color) = match favorite {
        Some(_) => (Icon::StarFilled, ch.gilt),
        None => (Icon::Star, ch.muted),
    };
    let ring = rgba(ch.lapis);
    Button::new(("favorite-star", tab.0))
        .accessibility_label(star_label(favorite, title))
        .size(px(look.pt(size::CONTROL_COMPACT)))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(look.pt(radius::S)))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .child(icon.element(look.pt(size::ICON), rgba(color)))
        .with_tip(tip)
}

/// The command a click on Tab `tab`'s star runs.
pub fn star_command(tab: TabId, favorite: Option<i64>) -> (&'static str, Value) {
    match favorite {
        Some(id) => ("favorite.remove", json!({ "id": id })),
        None => ("favorite.add", json!({ "tab": tab.0 })),
    }
}

/// Run command `id` in the Shell after this event.
fn run_later(shell: &WeakEntity<Shell>, cx: &mut App, id: &'static str, params: Value) {
    let shell = shell.clone();
    cx.defer(move |cx| {
        if let Some(shell) = shell.upgrade() {
            shell.update(cx, |s, cx| {
                s.run_in(cx, id, &params);
            });
        }
    });
}

/// A text field made in the window that draws it, made again in another window (#388).
pub(crate) fn field_in(
    slot: &mut Option<(AnyWindowHandle, Entity<InputState>)>,
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> (Entity<InputState>, bool) {
    let here = window.window_handle();
    if let Some((w, state)) = slot
        && *w == here
    {
        return (state.clone(), false);
    }
    let value = slot
        .as_ref()
        .map(|(_, s)| s.read(cx).value().to_string())
        .unwrap_or_default();
    let state = cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(placeholder);
        s.set_value(value, window, cx);
        s
    });
    *slot = Some((here, state.clone()));
    (state, true)
}

/// Which right-click menu of the Favorites list is open.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RowMenu {
    /// A Favorite's: Open in a new split, Move to folder, Remove from Favorites.
    Row(i64),
    /// Its Move to folder submenu, beside it.
    Folders(i64),
}

/// One line of the History list.
#[derive(Debug, Clone)]
enum HistoryLine {
    Day(String),
    Visit {
        id: i64,
        time: String,
        label: String,
    },
}

/// A Favorites or History Tab's page (one per Tab).
pub struct PlacesView {
    shell: WeakEntity<Shell>,
    tab: TabId,
    history: bool,
    /// Clear History… asks first.
    confirm_clear: bool,
    menu: MenuState<RowMenu>,
    /// Each Favorite's row: the keyboard on it opens its menu with Shift+F10, and goes back
    /// to it when the menu closes.
    rows: HashMap<i64, FocusHandle>,
    /// The Move to folder submenu's New folder field.
    new_folder: Option<(AnyWindowHandle, Entity<InputState>)>,
    scroll: ScrollHandle,
    list: UniformListScrollHandle,
    /// The History lines listed (the list draws only those in view), and what they were made
    /// from: History as the Session holds it (where, how long, its newest Visit) and the
    /// filter. They are made again only when that changes, not in every frame (History keeps
    /// up to `HISTORY_LIMIT` Visits).
    lines: Vec<HistoryLine>,
    lines_of: Option<(usize, usize, Option<i64>, String)>,
}

impl PlacesView {
    pub fn new(shell: WeakEntity<Shell>, tab: TabId, history: bool, _: &mut Context<Self>) -> Self {
        Self {
            shell,
            tab,
            history,
            confirm_clear: false,
            menu: MenuState::default(),
            rows: HashMap::new(),
            new_folder: None,
            scroll: ScrollHandle::new(),
            list: UniformListScrollHandle::new(),
            lines: Vec::new(),
            lines_of: None,
        }
    }

    fn row_focus(&mut self, id: i64, cx: &mut App) -> FocusHandle {
        self.rows
            .entry(id)
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    fn clear_filter(&self, cx: &mut App) {
        let shell = self.shell.clone();
        let tab = self.tab;
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    s.set_tab_filter(tab, "");
                    cx.notify();
                });
            }
        });
    }

    /// The muted line said when the User database is not open.
    fn no_user(&self, look: &Look) -> AnyElement {
        let what = if self.history { "History" } else { "Favorites" };
        muted(
            format!("{what} are kept in the User database, which is not open."),
            look,
        )
        .into_any_element()
    }

    fn empty(
        &self,
        id: &'static str,
        message: String,
        action: &'static str,
        tip: Option<&'static str>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shell = self.shell.clone();
        let mut b = components::button(id, action, look);
        if let Some(tip) = tip {
            b = b.with_tip(tip);
        }
        let b = if action == OPEN_LIBRARY {
            b.on_click(move |_, _, cx| run_later(&shell, cx, "library.open", Value::Null))
        } else {
            b.on_click(cx.listener(|this, _, _, cx| this.clear_filter(cx)))
        };
        components::empty_state(message, b, look).into_any_element()
    }

    fn favorites_page(
        &mut self,
        filter: &str,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (empty, shown, folders, star) = {
            let s = shell.read(cx).session();
            let shown: Vec<(i64, String, String)> = (s.favorites_matching(filter).into_iter())
                .map(|f| (f.id, f.folder.clone(), f.label.clone()))
                .collect();
            let star = crate::menus::with_key(
                s,
                "No Favorites yet. Click the star in a Tab's header",
                "favorite.add",
            );
            (s.favorites().is_empty(), shown, s.favorite_folders(), star)
        };
        if empty {
            return self.empty(
                "favorites-open-library",
                format!("{star} to add the place it shows."),
                OPEN_LIBRARY,
                Some("Open a Resource from the Library, then star its Tab"),
                look,
                cx,
            );
        }
        if shown.is_empty() {
            return self.empty(
                "favorites-clear-filter",
                "No Favorites match the filter.".into(),
                CLEAR_FILTER,
                None,
                look,
                cx,
            );
        }
        self.rows
            .retain(|id, _| shown.iter().any(|(k, ..)| k == id));
        let mut list = div()
            .id(("favorites", self.tab.0))
            .role(Role::List)
            .aria_label("Favorites")
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            // Shift+F10 opens the menu of the row with the keyboard (before the row's button
            // sees the key).
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.key == "f10" && k.modifiers.shift {
                    let row = (this.rows.iter())
                        .find(|(_, f)| f.is_focused(window))
                        .map(|(id, _)| *id);
                    if let Some(id) = row {
                        this.toggle_row_menu(id, window, cx);
                        cx.stop_propagation();
                    }
                }
            }));
        let mut folder: Option<&str> = None;
        for (id, f, label) in &shown {
            if folder != Some(f.as_str()) {
                folder = Some(f.as_str());
                if !f.is_empty() {
                    list = list.child(
                        div()
                            .pt(px(look.pt(space::M)))
                            .child(components::section_header(f.clone(), look).test_support()),
                    );
                }
            }
            list = list.child(self.favorite_row(*id, f, label, &folders, look, window, cx));
        }
        list.into_any_element()
    }

    /// A Favorite's row: a click opens it (Ctrl/Cmd: in a new split); a right click, or
    /// Shift+F10 on it, opens its menu.
    #[allow(clippy::too_many_arguments)]
    fn favorite_row(
        &mut self,
        id: i64,
        folder: &str,
        label: &str,
        folders: &[String],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let shell = self.shell.clone();
        let focus = self.row_focus(id, cx);
        let menu_open =
            self.menu.is_open(&RowMenu::Row(id)) || self.menu.is_open(&RowMenu::Folders(id));
        let row = place_button(("favorite", id as u64), label, look)
            .w_full()
            .track_focus(&focus)
            .aria_expanded(menu_open)
            .with_tip(FAVORITE_HINT)
            .on_click(move |e: &ClickEvent, _, cx| {
                let split = command_held(&e.modifiers());
                run_later(
                    &shell,
                    cx,
                    "favorite.open",
                    json!({ "id": id, "split": split }),
                );
            })
            // On the release, as the button takes the keyboard on the press.
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, _: &MouseUpEvent, window, cx| {
                    this.toggle_row_menu(id, window, cx);
                }),
            );
        let menu = menu_open.then(|| self.row_menu(id, folder, folders, look, window, cx));
        div().relative().w_full().child(row).children(menu)
    }

    fn toggle_row_menu(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let opener = self.row_focus(id, cx);
        if self.menu.is_open(&RowMenu::Folders(id)) {
            self.menu.close(window, cx);
        } else {
            self.menu.toggle(RowMenu::Row(id), opener, window, cx);
        }
        cx.notify();
    }

    /// The right-click menu of Favorite `id` (in `folder`), and its Move to folder submenu
    /// beside it while that is open.
    fn row_menu(
        &mut self,
        id: i64,
        folder: &str,
        folders: &[String],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folders_open = self.menu.is_open(&RowMenu::Folders(id));
        let mut main = components::menu("Favorite", look);
        let items: [(&'static str, Option<(&'static str, Value)>); 3] = [
            (
                OPEN_IN_SPLIT,
                Some(("favorite.open", json!({ "id": id, "split": true }))),
            ),
            (MOVE_TO_FOLDER, None),
            (REMOVE, Some(("favorite.remove", json!({ "id": id })))),
        ];
        if !folders_open {
            self.menu.set_len(items.len());
        }
        for (i, (label, run)) in items.into_iter().enumerate() {
            let mut item = components::menu_item(
                ElementId::Name(format!("favorite-menu-{id}-{i}").into()),
                label,
                None,
                look,
            );
            if !folders_open {
                item = item.track_focus(&self.menu.item(i, cx));
            }
            let item = match run {
                Some((command, params)) => {
                    item.on_click(cx.listener(move |this, _, window, cx| {
                        this.menu.close(window, cx);
                        run_later(&this.shell, cx, command, params.clone());
                        cx.notify();
                    }))
                }
                None => item
                    .aria_expanded(folders_open)
                    .when(folders_open, |b| b.bg(rgba(look.chrome.selection)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_folders(id, window, cx);
                    })),
            };
            main = main.child(item);
        }
        let main = self.menu_keys(main, cx);
        let side = folders_open.then(|| self.folders_menu(id, folder, folders, look, window, cx));
        // A press outside both menus closes them; one on either stays in them.
        let menus = div()
            .id(("favorite-menus", id as u64))
            .track_focus(&self.menu.container(cx))
            .occlude()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(look.pt(space::XXS)))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if this.menu.clicked_away(window, cx) {
                    cx.notify();
                }
            }))
            .child(main)
            .children(side);
        deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Local)
                .position(point(px(look.pt(space::L)), px(look.pt(size::ROW_COMPACT))))
                .snap_to_window()
                .child(menus),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// Move to folder: its submenu opens beside the menu, the keyboard on its first item (the
    /// New folder field when it has none).
    fn open_folders(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let opener = self.row_focus(id, cx);
        self.menu.close(window, cx);
        self.menu.toggle(RowMenu::Folders(id), opener, window, cx);
        let targets = (self.shell.upgrade()).map_or(0, |s| {
            let s = s.read(cx).session();
            let folder = (s.favorites().iter().find(|f| f.id == id)).map(|f| f.folder.clone());
            let others = (s.favorite_folders().iter())
                .filter(|f| Some(f.as_str()) != folder.as_deref())
                .count();
            others + usize::from(folder.is_some_and(|f| !f.is_empty()))
        });
        if targets == 0 {
            let field = self.new_folder_field(window, cx);
            field.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    /// The Move to folder submenu: No folder (when in one), the other folders, and a New
    /// folder field with its Add button.
    fn folders_menu(
        &mut self,
        id: i64,
        folder: &str,
        folders: &[String],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut targets: Vec<(String, String)> = Vec::new();
        if !folder.is_empty() {
            targets.push((NO_FOLDER.to_string(), String::new()));
        }
        targets.extend(
            folders
                .iter()
                .filter(|o| o.as_str() != folder)
                .map(|o| (o.clone(), o.clone())),
        );
        self.menu.set_len(targets.len());
        let mut m = components::menu(MOVE_TO_FOLDER, look);
        for (i, (label, to)) in targets.into_iter().enumerate() {
            let focus = self.menu.item(i, cx);
            m = m.child(
                components::menu_item(
                    ElementId::Name(format!("favorite-move-{id}-{i}").into()),
                    label,
                    None,
                    look,
                )
                .track_focus(&focus)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.menu.close(window, cx);
                    run_later(
                        &this.shell,
                        cx,
                        "favorite.move",
                        json!({ "id": id, "folder": to }),
                    );
                    cx.notify();
                })),
            );
        }
        let field = self.new_folder_field(window, cx);
        let name = field.read(cx).value().trim().to_string();
        m = m.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .pt(px(look.pt(space::XS)))
                .child(components::text_field(
                    ("favorite-new-folder", id as u64),
                    &field,
                    NEW_FOLDER,
                    look,
                    window,
                    cx,
                ))
                .child(
                    components::button(("favorite-new-folder-add", id as u64), "Add", look)
                        .disabled(name.is_empty())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.move_to_new_folder(window, cx);
                        })),
                ),
        );
        self.menu_keys(m, cx)
    }

    fn new_folder_field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let (field, made) = field_in(&mut self.new_folder, NEW_FOLDER, window, cx);
        if made {
            cx.subscribe_in(&field, window, move |this, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.move_to_new_folder(window, cx);
                }
            })
            .detach();
        }
        field
    }

    /// The New folder field's name given (Enter or Add): the Favorite whose submenu is open
    /// moves into it.
    fn move_to_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(RowMenu::Folders(id)) = self.menu.open_menu().cloned() else {
            return;
        };
        let Some((_, field)) = &self.new_folder else {
            return;
        };
        let field = field.clone();
        let name = field.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        field.update(cx, |s, cx| s.set_value("", window, cx));
        self.menu.close(window, cx);
        let focus = self.row_focus(id, cx);
        window.focus(&focus, cx);
        run_later(
            &self.shell,
            cx,
            "favorite.move",
            json!({ "id": id, "folder": name }),
        );
        cx.notify();
    }

    /// A menu's keys: Esc closes it, Up and Down move between its items.
    fn menu_keys(&self, menu: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        menu.on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            if this.menu.key_down(ev, window, cx) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
    }

    fn history_page(&mut self, filter: &str, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (empty, days) = {
            let s = shell.read(cx).session();
            let h = s.history();
            let of = (
                h.as_ptr() as usize,
                h.len(),
                h.first().map(|v| v.id),
                filter.to_string(),
            );
            let days = (self.lines_of.as_ref() != Some(&of)).then(|| {
                self.lines_of = Some(of);
                s.history_days(filter)
            });
            (h.is_empty(), days)
        };
        if empty {
            return self.empty(
                "history-open-library",
                "History is empty. The places you go in any Tab are listed here, newest first."
                    .into(),
                OPEN_LIBRARY,
                Some("Open a Resource from the Library"),
                look,
                cx,
            );
        }
        let tab = self.tab;
        let bar = if self.confirm_clear {
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(look.pt(space::S)))
                .child(div().child(CLEAR_HISTORY_ASK).test_text(CLEAR_HISTORY_ASK))
                .child(
                    components::button(("history-clear", tab.0), "Clear", look).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.confirm_clear = false;
                            run_later(&this.shell, cx, "history.clear", Value::Null);
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    components::button(("history-clear-cancel", tab.0), "Cancel", look).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.confirm_clear = false;
                            cx.notify();
                        }),
                    ),
                )
        } else {
            div().flex().flex_row().child(
                components::button(("history-clear-ask", tab.0), CLEAR_HISTORY, look).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.confirm_clear = true;
                        cx.notify();
                    }),
                ),
            )
        };
        if let Some(days) = days {
            self.lines.clear();
            for day in days {
                self.lines.push(HistoryLine::Day(day.heading));
                for v in day.visits {
                    self.lines.push(HistoryLine::Visit {
                        id: v.id,
                        time: v.time,
                        label: v.label,
                    });
                }
            }
        }
        if self.lines.is_empty() {
            return div()
                .flex()
                .flex_col()
                .gap(px(look.pt(space::XS)))
                .child(bar)
                .child(self.empty(
                    "history-clear-filter",
                    "Nothing in History matches the filter.".into(),
                    CLEAR_FILTER,
                    None,
                    look,
                    cx,
                ))
                .into_any_element();
        }
        // Only the rows in view are made (the egui list's `show_rows`).
        let rows = gpui_kit::uniform_list(
            ("history-rows", tab.0),
            self.lines.len(),
            cx.processor(|this, range: Range<usize>, _window, cx| this.history_rows(range, cx)),
        )
        .track_scroll(&self.list)
        .flex_1()
        .min_h(px(0.0));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)))
            .child(bar)
            .child(
                div()
                    .id(("history", tab.0))
                    .role(Role::List)
                    .aria_label("History")
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .child(rows),
            )
            .into_any_element()
    }

    fn history_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = theme::look(cx);
        let ch = look.chrome;
        let row_h = px(look.pt(size::ROW_COMPACT));
        let mut out = Vec::new();
        for line in self.lines.get(range).unwrap_or_default() {
            let row = match line {
                HistoryLine::Day(d) => div()
                    .h(row_h)
                    .flex()
                    .items_end()
                    .pl(px(look.pt(space::S)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(ch.ink))
                    .child(div().child(d.clone()).test_text(d.clone()))
                    .into_any_element(),
                HistoryLine::Visit { id, time, label } => {
                    let shell = self.shell.clone();
                    let id = *id;
                    div()
                        .h(row_h)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(look.pt(space::S)))
                        .child(
                            div()
                                .text_size(px(look.pt(text::SMALL)))
                                .text_color(rgba(ch.muted))
                                .child(time.clone())
                                .test_text(time.clone()),
                        )
                        .child(
                            place_button(("visit", id as u64), label, &look)
                                .with_tip(VISIT_HINT)
                                .on_click(move |e: &ClickEvent, _, cx| {
                                    let split = command_held(&e.modifiers());
                                    run_later(
                                        &shell,
                                        cx,
                                        "history.open",
                                        json!({ "id": id, "split": split }),
                                    );
                                }),
                        )
                        .into_any_element()
                }
            };
            out.push(row);
        }
        out
    }
}

impl Render for PlacesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (user, filter) = {
            let s = shell.read(cx);
            (
                s.session().user.is_some(),
                s.tab_filter(self.tab).to_string(),
            )
        };
        let body = if !user {
            self.no_user(&look)
        } else if self.history {
            self.history_page(&filter, &look, cx)
        } else {
            self.favorites_page(&filter, &look, window, cx)
        };
        components::page(&look)
            .id(("places", self.tab.0))
            .size_full()
            .child(body)
            .into_any_element()
    }
}

/// A row's flat button: a place's label, starting at the row's start.
fn place_button(id: impl Into<ElementId>, label: &str, look: &Look) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.to_string().into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(label.clone())
        .justify_start()
        .min_h(px(look.pt(size::ROW_COMPACT)))
        .px(px(look.pt(space::XS)))
        .rounded(px(look.pt(radius::S)))
        .text_color(rgba(ch.ink))
        .text_size(px(look.pt(text::BODY)))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .child(div().child(label.clone()).test_text(label))
}

fn muted(t: impl Into<SharedString>, look: &Look) -> impl IntoElement {
    let t: SharedString = t.into();
    div()
        .text_color(rgba(look.chrome.muted))
        .child(t.clone())
        .test_text(t)
}

impl TabView {
    /// The Tab menu's Add to Favorites folder (#155): each folder, and a New folder field with
    /// its Add button. The Tab's Current location goes into the folder chosen.
    pub(crate) fn favorite_folder_menu(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let tab = self.tab;
        let folders = (self.shell.upgrade())
            .map(|s| s.read(cx).session().favorite_folders())
            .unwrap_or_default();
        self.menu_len = folders.len();
        let mut m = components::menu(ADD_TO_FOLDER, look);
        for (i, f) in folders.into_iter().enumerate() {
            let focus = self.menu_item(i, cx);
            m = m.child(
                components::menu_item(
                    ElementId::Name(format!("favorite-folder-{}-{i}", tab.0).into()),
                    f.clone(),
                    None,
                    look,
                )
                .track_focus(&focus)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_menu(window, cx);
                    this.run(
                        cx,
                        "favorite.add",
                        json!({ "tab": tab.0, "folder": f.clone() }),
                    );
                })),
            );
        }
        let field = self.new_folder_field(window, cx);
        let name = field.read(cx).value().trim().to_string();
        m.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .pt(px(look.pt(space::XS)))
                .child(components::text_field(
                    ("tab-new-folder", tab.0),
                    &field,
                    NEW_FOLDER,
                    look,
                    window,
                    cx,
                ))
                .child(
                    components::button(("tab-new-folder-add", tab.0), "Add", look)
                        .disabled(name.is_empty())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.add_to_new_folder(window, cx);
                        })),
                ),
        )
    }

    fn new_folder_field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let (field, made) = field_in(&mut self.new_folder, NEW_FOLDER, window, cx);
        if made {
            cx.subscribe_in(&field, window, |this, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_to_new_folder(window, cx);
                }
            })
            .detach();
        }
        field
    }

    /// The Tab menu's Add to Favorites folder, opened from ⋯: the keyboard on its first folder,
    /// or in the New folder field when there is none.
    pub(crate) fn open_favorite_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opener = self.more_button.clone();
        self.close_menu(window, cx);
        self.open_menu_from(HeaderMenu::FavoriteFolder, opener, window, cx);
        let none = (self.shell.upgrade())
            .is_none_or(|s| s.read(cx).session().favorite_folders().is_empty());
        if none {
            let field = self.new_folder_field(window, cx);
            field.update(cx, |s, cx| s.focus(window, cx));
        }
    }

    /// The Tab menu's New folder given (Enter or Add): the Tab's location goes into it.
    fn add_to_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_menu() != Some(HeaderMenu::FavoriteFolder) {
            return;
        }
        let Some((_, field)) = &self.new_folder else {
            return;
        };
        let field = field.clone();
        let name = field.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        field.update(cx, |s, cx| s.set_value("", window, cx));
        self.close_menu(window, cx);
        let opener = self.more_button.clone();
        window.focus(&opener, cx);
        let tab = self.tab;
        self.run(cx, "favorite.add", json!({ "tab": tab.0, "folder": name }));
    }
}
