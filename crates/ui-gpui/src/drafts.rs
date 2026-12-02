//! Text fields that edit a stored value in the appearance windows (#396), as the egui
//! windows' `draft_field`: the field shows the stored value while the keyboard is not in it
//! (so it follows undo, redo and other changes), and what the user typed is applied when they
//! press Enter or leave the field having changed it. Going in and out without typing applies
//! nothing.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Focusable as _, Window};

/// What a draft applies: the view, the text typed.
pub type Commit<V> = Rc<dyn Fn(&mut V, String, &mut Window, &mut Context<V>)>;

/// A field over a stored value.
pub struct Draft<V> {
    pub state: Entity<InputState>,
    /// What the field held before the user typed: the stored value it last showed, or what
    /// Enter last applied.
    start: Rc<RefCell<Option<String>>>,
    commit: Commit<V>,
}

impl<V: 'static> Draft<V> {
    /// A field whose typed text `commit` applies (Enter, or leaving it changed).
    pub fn new(
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<V>,
        commit: impl Fn(&mut V, String, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let placeholder = placeholder.to_string();
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let start: Rc<RefCell<Option<String>>> = Rc::default();
        let commit: Commit<V> = Rc::new(commit);
        let (started, apply) = (Rc::clone(&start), Rc::clone(&commit));
        cx.subscribe_in(
            &state,
            window,
            move |this, state, ev: &InputEvent, window, cx| {
                let text = state.read(cx).value().to_string();
                let was = match ev {
                    InputEvent::PressEnter { .. } => started.borrow_mut().replace(text.clone()),
                    InputEvent::Blur => started.borrow_mut().take(),
                    InputEvent::Focus | InputEvent::Change => return,
                };
                if was.is_some_and(|w| w != text) {
                    apply(this, text, window, cx);
                }
            },
        )
        .detach();
        Self {
            state,
            start,
            commit,
        }
    }

    /// Show `stored` while the keyboard is not in the field. Returns what to apply when the
    /// keyboard left it changed without its Blur being seen, with the function that applies
    /// it (call it once the draft is no longer borrowed).
    #[allow(clippy::type_complexity)]
    pub fn show(
        &self,
        stored: &str,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> Option<(String, Commit<V>)> {
        let focused = self.state.read(cx).focus_handle(cx).is_focused(window);
        if focused {
            return None;
        }
        let text = self.state.read(cx).value().to_string();
        let left =
            (self.start.borrow().as_ref()).is_some_and(|start| *start != text && text != stored);
        *self.start.borrow_mut() = Some(stored.to_string());
        if text != stored {
            let stored = stored.to_string();
            self.state
                .update(cx, |s, cx| s.set_value(stored, window, cx));
        }
        left.then(|| (text, Rc::clone(&self.commit)))
    }

    /// The text in the field now.
    pub fn text(&self, cx: &gpui_kit::App) -> String {
        self.state.read(cx).value().to_string()
    }
}
