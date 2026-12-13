//! Rich text on the system clipboard for Copy verses (#154), through `arboard` (the
//! clipboard eframe itself uses), for both UIs (#396). One clipboard is kept for the app's life,
//! made on first use: on Linux the app serves what it copied for as long as it holds the
//! clipboard.

use std::sync::Mutex;

#[derive(Default)]
pub struct SystemClipboard {
    clipboard: Mutex<Option<arboard::Clipboard>>,
}

impl SystemClipboard {
    /// Put `html` on the clipboard as rich text, with `plain` for pastes that take text only.
    fn copy_html(&self, html: &str, plain: &str) -> Result<(), String> {
        let mut held = self
            .clipboard
            .lock()
            .map_err(|_| "the clipboard is unavailable".to_string())?;
        let clipboard = match held.as_mut() {
            Some(c) => c,
            None => held.insert(arboard::Clipboard::new().map_err(|e| e.to_string())?),
        };
        clipboard
            .set_html(html, Some(plain))
            .map_err(|e| e.to_string())
    }
}

#[cfg(feature = "egui")]
impl obs_ui_egui::RichClipboard for SystemClipboard {
    fn copy_html(&self, html: &str, plain: &str) -> Result<(), String> {
        SystemClipboard::copy_html(self, html, plain)
    }
}

#[cfg(feature = "gpui")]
impl obs_ui_gpui::copy_verses::RichClipboard for SystemClipboard {
    fn copy_html(&self, html: &str, plain: &str) -> Result<(), String> {
        SystemClipboard::copy_html(self, html, plain)
    }
}
