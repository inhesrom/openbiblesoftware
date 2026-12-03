//! Dialogs give the keyboard back (#432): a dialog that takes the keyboard when it opens notes
//! where the keyboard was, and in the first frame it is no longer drawn, the keyboard goes back
//! there (else to the window, when that is no longer drawn either), as Customize toolbar…
//! does. It goes back only when it is still in the closed dialog, or the dialog had it as the
//! last frame was drawn and it is now nowhere (on the window itself: the control that had it
//! is gone with the dialog). Sent elsewhere in the closing frame (a button of the dialog
//! opened a Tab), or taken elsewhere before by the user, it stays there.
//!
//! Each window settles its own dialogs as it draws ([`DialogKeyboard::closed`]): a dialog is
//! drawn in the window that shows its Tab.

use std::collections::{HashMap, HashSet};

use gpui_kit::{App, FocusHandle, Window};
use obs_engine::WindowId;

/// A dialog that took the keyboard: the window it is drawn in, its own focus (the keyboard
/// is in it while it holds any of its controls), where the keyboard was when it opened, and
/// whether the keyboard was in it as the last frame was drawn.
struct Took {
    window: Option<WindowId>,
    dialog: FocusHandle,
    came_from: Option<FocusHandle>,
    has_keyboard: bool,
    /// It was drawn in a frame before this one, so the window's focus tree holds it.
    laid_out: bool,
}

/// The open dialogs that took the keyboard, by name, and those drawn in this frame.
#[derive(Default)]
pub struct DialogKeyboard {
    took: HashMap<&'static str, Took>,
    drawn: HashSet<&'static str>,
}

impl DialogKeyboard {
    /// Dialog `id`, drawn in window `in_window` (none: the main one) with its keyboard in
    /// `dialog`, opens and takes the keyboard: note where the keyboard is now (once, while it
    /// stays open). Call it before the dialog puts the keyboard in one of its fields.
    pub fn opened(
        &mut self,
        id: &'static str,
        in_window: Option<WindowId>,
        dialog: &FocusHandle,
        window: &Window,
        cx: &App,
    ) {
        self.took.entry(id).or_insert_with(|| Took {
            window: in_window,
            dialog: dialog.clone(),
            came_from: window.focused(cx),
            has_keyboard: true,
            laid_out: false,
        });
    }

    /// Floating window `id` has closed: its dialogs went with it, so where they took the
    /// keyboard from is forgotten (one drawn again in another window takes it there anew).
    pub fn window_closed(&mut self, id: WindowId) {
        self.took.retain(|_, t| t.window != Some(id));
    }

    /// Tests: the window of each dialog that took the keyboard and has not closed yet (none:
    /// the main one).
    #[cfg(feature = "test-support")]
    pub fn windows(&self) -> Vec<Option<WindowId>> {
        self.took.values().map(|t| t.window).collect()
    }

    /// Dialog `id` is drawn in this frame.
    pub fn drawn(&mut self, id: &'static str) {
        self.drawn.insert(id);
    }

    /// Dialog `id` is drawn in this frame and keeps the keyboard in `dialog`: it takes it
    /// when it does not have it (it has just opened), noting where it was.
    pub fn take(
        &mut self,
        id: &'static str,
        in_window: Option<WindowId>,
        dialog: &FocusHandle,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.drawn(id);
        if !dialog.contains_focused(window, cx) {
            self.opened(id, in_window, dialog, window, cx);
            window.focus(dialog, cx);
        }
    }

    /// After window `in_window`'s dialogs are built for this frame: those that took the
    /// keyboard there and are not drawn now have closed. Where the keyboard goes back to for
    /// each that had it as it closed (none: the window); one the keyboard had left (the user
    /// clicked elsewhere, or the closing frame sent it to a Tab) leaves it where it is.
    /// `root` is the window's own focus, which holds the keyboard when no control has it.
    pub fn closed(
        &mut self,
        in_window: Option<WindowId>,
        root: Option<&FocusHandle>,
        window: &Window,
        cx: &App,
    ) -> Vec<Option<FocusHandle>> {
        let mut back = Vec::new();
        let nowhere = window
            .focused(cx)
            .is_none_or(|f| root.is_some_and(|r| *r == f));
        let drawn = &self.drawn;
        self.took.retain(|id, t| {
            if t.window != in_window {
                return true;
            }
            if drawn.contains(id) {
                if t.laid_out {
                    t.has_keyboard = t.dialog.contains_focused(window, cx);
                }
                t.laid_out = true;
                return true;
            }
            if t.dialog.contains_focused(window, cx) || (t.has_keyboard && nowhere) {
                back.push(t.came_from.clone());
            }
            false
        });
        let took = &self.took;
        self.drawn
            .retain(|id| took.get(id).is_some_and(|t| t.window != in_window));
        back
    }
}
