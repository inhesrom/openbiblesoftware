//! A drop-down or right-click menu's keyboard state, as the Tab header's menus and the Search
//! Tool's drop-downs keep it: which menu is open, what opened it (the keyboard goes back
//! there when it closes), its items' focus (the first takes the keyboard when it opens; Up and
//! Down move between them; Esc closes it) and the press on its own opener that toggles it.

use gpui_kit::{App, FocusHandle, KeyDownEvent, Window};

/// The open menu `K` of a view, and its items' focus.
pub struct MenuState<K> {
    open: Option<K>,
    opener: Option<FocusHandle>,
    items: Vec<FocusHandle>,
    /// The open menu's element (and a submenu's beside it): the keyboard may be in a field or
    /// button of it that is not an item.
    container: Option<FocusHandle>,
    len: usize,
    /// The menu whose opener the pointer went down on: that press toggles it, so its
    /// click-away does not close it first.
    pressed: Option<K>,
}

impl<K> Default for MenuState<K> {
    fn default() -> Self {
        Self {
            open: None,
            opener: None,
            items: Vec::new(),
            container: None,
            len: 0,
            pressed: None,
        }
    }
}

impl<K: Clone + PartialEq> MenuState<K> {
    /// The menu that is open.
    pub fn open_menu(&self) -> Option<&K> {
        self.open.as_ref()
    }

    pub fn is_open(&self, menu: &K) -> bool {
        self.open.as_ref() == Some(menu)
    }

    /// The focus handle of the open menu's item `i`.
    pub fn item(&mut self, i: usize, cx: &mut App) -> FocusHandle {
        while self.items.len() <= i {
            self.items.push(cx.focus_handle());
        }
        self.items[i].clone()
    }

    /// The focus handle the open menu's element tracks (`track_focus`).
    pub fn container(&mut self, cx: &mut App) -> FocusHandle {
        self.container
            .get_or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// How many items the open menu has (Up and Down wrap round them).
    pub fn set_len(&mut self, len: usize) {
        self.len = len;
    }

    /// Open `menu` from `opener` with the keyboard on its first item, or close it when it is
    /// open.
    pub fn toggle(&mut self, menu: K, opener: FocusHandle, window: &mut Window, cx: &mut App) {
        if self.is_open(&menu) {
            self.close(window, cx);
        } else {
            self.open = Some(menu);
            self.opener = Some(opener);
            self.pressed = None;
            let first = self.item(0, cx);
            window.focus(&first, cx);
        }
    }

    /// Close the open menu. If the keyboard was in it (an item, or a field or button of it),
    /// it goes back to what opened it.
    pub fn close(&mut self, window: &mut Window, cx: &mut App) {
        self.open = None;
        let opener = self.opener.take();
        let inside = self.items.iter().any(|f| f.is_focused(window))
            || (self.container.as_ref()).is_some_and(|c| c.contains_focused(window, cx));
        if inside && let Some(opener) = opener {
            window.focus(&opener, cx);
        }
    }

    /// The pointer went down on `menu`'s opener (seen before the menu's press-outside).
    pub fn pressed_opener(&mut self, menu: K) {
        if self.is_open(&menu) {
            self.pressed = Some(menu);
        }
    }

    /// The pointer went down outside the open menu: it closes, unless the press is on its own
    /// opener, which toggles it. Whether it closed.
    pub fn clicked_away(&mut self, window: &mut Window, cx: &mut App) -> bool {
        if self.open.is_some() && self.pressed.take() != self.open {
            self.close(window, cx);
            return true;
        }
        false
    }

    /// A key in the open menu: Esc closes it, Up and Down move between its items. Whether it
    /// took the key.
    pub fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
        let n = self.len.min(self.items.len());
        let at = self.items[..n].iter().position(|f| f.is_focused(window));
        let next = match (ev.keystroke.key.as_str(), at) {
            ("escape", _) => {
                self.close(window, cx);
                return true;
            }
            _ if n == 0 => return false,
            ("down", Some(i)) => (i + 1) % n,
            ("down", None) => 0,
            ("up", Some(i)) => (i + n - 1) % n,
            ("up", None) => n - 1,
            _ => return false,
        };
        let item = self.items[next].clone();
        window.focus(&item, cx);
        true
    }
}
