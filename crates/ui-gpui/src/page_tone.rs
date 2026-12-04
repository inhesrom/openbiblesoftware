//! Page tone and the theme (#240), as the egui Shell's `page_tone.rs`: a light Page tone the
//! user chose (Paper or Sepia) is kept in a dark theme, so the first time the theme turns dark
//! with one, a hint offers Auto, once per User database (`Session::page_tone_hint_due`
//! remembers it there). Settings' line on the tone in effect is [`crate::settings::page_tone_text`].

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use obs_engine::PageTone;
use serde_json::json;

use crate::Shell;
use crate::components;
use crate::theme::Look;
use crate::tokens::{self, size, space};

/// The Page tone hint, while it is open: the light tone the user chose.
#[derive(Debug, Default)]
pub struct PageToneHint {
    open: Option<PageTone>,
    /// Whether the chrome was dark last frame (`None` before the first frame).
    was_dark: Option<bool>,
}

/// The hint's question.
pub fn hint_text(tone: PageTone) -> String {
    format!(
        "Page tone is set to {}. Use Auto to follow the theme?",
        tone.label()
    )
}

impl Shell {
    /// After this frame's theme is known (`dark`: the chrome is dark): open the hint when the
    /// chrome has just turned dark over a light Page tone the user chose (the Session says
    /// whether it is still due), and close it once the Page tone is no longer that tone.
    pub(crate) fn follow_page_tone_hint(&mut self, dark: bool) {
        let tone = self.session.appearance.page_tone;
        let hint = &mut self.page_tone_hint;
        let turned_dark = hint.was_dark == Some(false) && dark;
        hint.was_dark = Some(dark);
        if turned_dark && self.session.page_tone_hint_due() {
            self.page_tone_hint.open = Some(tone);
        }
        if self.page_tone_hint.open.is_some_and(|t| t != tone) {
            self.page_tone_hint.open = None;
        }
    }

    /// The Page tone the open hint is about.
    pub fn page_tone_hint(&self) -> Option<PageTone> {
        self.page_tone_hint.open
    }

    /// The open hint, over the bottom of the window in its middle until answered, two toast
    /// rises above its edge (above a toast): Use Auto runs View → Page tone → Auto; Keep
    /// closes it. In the main window only, as egui's.
    pub(crate) fn page_tone_hint_overlay(
        &mut self,
        look: &Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tone = self.page_tone_hint.open?;
        let question = hint_text(tone);
        let widest = window.viewport_size().width * tokens::share::DIALOG;
        let use_auto = components::button("page-tone-use-auto", "Use Auto", look).on_click(
            cx.listener(|s, _, _, cx| {
                s.page_tone_hint.open = None;
                s.run_in(cx, "view.page_tone", &json!({ "value": "auto" }));
                cx.notify();
            }),
        );
        let keep = components::button("page-tone-keep", format!("Keep {}", tone.label()), look)
            .on_click(cx.listener(|s, _, _, cx| {
                s.page_tone_hint.open = None;
                cx.notify();
            }));
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(look.pt(2.0 * size::TOAST_RISE)))
                .flex()
                .justify_center()
                .child(
                    components::popover_frame(question.clone(), look)
                        .max_w(widest)
                        .flex_row()
                        .items_center()
                        .gap(px(look.pt(space::M)))
                        .child(question)
                        .child(use_auto)
                        .child(keep)
                        .occlude()
                        .test_support(),
                )
                .into_any_element(),
        )
    }
}
