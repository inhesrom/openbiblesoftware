//! The Command box (#139) on the menu bar's right, and its dropdown (#295): the engine reads
//! the text and ranks the suggestions ([`obs_engine::Session::command_box_suggestions`]); this
//! draws them under their headings, with the Search preview under the Search row, and runs the
//! one picked through `command_box.run` (the egui app's `shell/command_box.rs`).
//!
//! Keyboard first: Ctrl+L (`command_box.focus`) puts the keyboard in the box with its text
//! selected; ↑/↓, Page Up/Down and Home/End move the highlight through the rows that can be
//! picked; Enter runs it, Alt+Enter in a new Tab; Escape leaves the box and the keyboard goes
//! back where it was. An empty box lists the recent entries; `>` lists every command it can
//! run (Help → All commands, #226). A click on a row runs it. When its rows do not all fit, a
//! scroll bar shows and the bottom edge fades with "N more"; a label cut with "…" shows whole
//! in its tooltip.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::input::{InputEvent, InputState, MoveEnd, MoveHome};
use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, ElementId, Entity, FocusHandle, Focusable as _, KeyDownEvent, Role,
    ScrollHandle, SharedString, Window, canvas, div, point, px,
};
use obs_engine::key_bindings::{KeyStyle, key_label};
use obs_engine::{CommandBoxAction, PreviewHit, SearchPreview, Suggestion};
use obs_layout::{ColorRole, TextSettings};
use obs_reading::TonePalette;
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::menus::{key_style, with_key};
use crate::reading::SnippetElement;
use crate::theme::Look;
use crate::tokens::{rgba, scale, size, space, stroke, text};

/// The box's accessible name.
pub const BOX_LABEL: &str = "Command box";

/// Placeholder shown in the empty box, followed by the box's key (#177).
pub const HINT: &str = "Go to, study, open or search";

/// The row that offers Get Bibles when the library has no Bible to preview a search in.
pub const ADD_A_BIBLE: &str = "Add a Bible to search as you type";

/// The dropdown's accessible name.
pub const DROPDOWN_LABEL: &str = "Command box suggestions";

/// One row of the dropdown.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// A heading over the rows that follow, with how many there are.
    Heading { title: String, count: usize },
    /// Suggestion `i` of [`CommandBox::suggestions`].
    Suggestion(usize),
    /// A Search preview Verse, as shown: the Verse it opens stays the one shown when the
    /// preview's next Verses replace it before the pick runs.
    Hit(PreviewHit),
    /// Show all the Search preview's results in the Search Tool: the box's Search suggestion,
    /// `i`, with how many Verses match.
    ShowAll { search: usize, total: usize },
    /// Get Bibles: the library has no Bible to search.
    AddBible,
    /// A line that cannot be picked: the ★ Bible being indexed, or no Verse matching.
    Note(String),
}

impl Row {
    /// Whether the highlight can rest on it and Enter run it.
    pub fn is_pickable(&self) -> bool {
        !matches!(self, Row::Heading { .. } | Row::Note(_))
    }

    /// The row's element id, `n` in the list: a Search preview Verse's from the Verse it
    /// opens rather than where it sits, so a press on a Verse that the preview's next Verses
    /// replace before the release clicks nothing, not the Verse put in its place (GPUI gives
    /// a release to the element id pressed; the egui app's `widget_id`).
    fn element_id(&self, n: usize) -> ElementId {
        match self {
            Row::Hit(hit) => {
                ElementId::Name(format!("command-box-hit-{}", hit.open_params(false)).into())
            }
            _ => ("command-box-row", n).into(),
        }
    }
}

/// The dropdown's rows: the suggestions under their headings, and under the Search row the
/// Search preview (the egui app's `rows`).
pub fn rows(suggestions: &[Suggestion], preview: &SearchPreview) -> Vec<Row> {
    let mut out = Vec::new();
    for g in obs_engine::suggestion_groups(suggestions) {
        out.push(Row::Heading {
            title: g.heading.to_string(),
            count: g.suggestions.len(),
        });
        out.extend(g.suggestions.iter().map(|&i| Row::Suggestion(i)));
        let search = (g.suggestions.iter())
            .find(|&&i| matches!(suggestions[i].action, CommandBoxAction::Search(_)));
        if let Some(&search) = search {
            preview_rows(search, preview, &mut out);
        }
    }
    out
}

fn preview_rows(search: usize, preview: &SearchPreview, out: &mut Vec<Row>) {
    match preview {
        SearchPreview::Off => {}
        SearchPreview::NoBible => out.push(Row::AddBible),
        SearchPreview::Indexing(abbreviation) => out.push(Row::Note(format!(
            "Indexing {abbreviation}… results will appear here"
        ))),
        SearchPreview::Hits(h) if h.hits.is_empty() => {
            out.push(Row::Note(format!("No verses in {} match", h.bible)));
        }
        SearchPreview::Hits(h) => {
            out.push(Row::Heading {
                title: format!("Verses in {}", h.bible),
                count: h.total,
            });
            out.extend(h.hits.iter().cloned().map(Row::Hit));
            out.push(Row::ShowAll {
                search,
                total: h.total,
            });
        }
    }
}

/// [`CommandBox::overflow`] of the list scrolled by `scroll` showing `rows`.
fn overflow(scroll: &ScrollHandle, rows: &[Row]) -> Option<usize> {
    if scroll.max_offset().y <= px(0.0) {
        return None;
    }
    let bottom = scroll.bounds().bottom();
    let down = scroll.offset().y;
    let below = (rows.iter().enumerate())
        .filter(|(_, r)| r.is_pickable())
        .filter_map(|(n, _)| scroll.bounds_for_item(n))
        .filter(|b| b.center().y + down > bottom)
        .count();
    Some(below)
}

/// "Show all 12 results in Search".
pub fn show_all_label(total: usize) -> String {
    let results = if total == 1 { "result" } else { "results" };
    format!("Show all {total} {results} in Search")
}

/// The Command box's state between frames.
#[derive(Default)]
pub struct CommandBox {
    /// The box's editing engine, made with the first frame (it needs the window).
    pub input: Option<Entity<InputState>>,
    pub suggestions: Vec<Suggestion>,
    /// The text `suggestions` were made for; `None` makes them again.
    for_text: Option<String>,
    /// The dropdown's rows as last made.
    pub rows: Vec<Row>,
    /// The highlighted row, counting only the rows that can be picked.
    pub selected: usize,
    /// Where the keyboard was before it came into the box, to go back to.
    came_from: Option<FocusHandle>,
    /// The box asked for the keyboard (`command_box.focus`, All commands): `true` puts the
    /// caret after the text instead of selecting it.
    focus: Option<bool>,
    /// A frame is asked for when the Search preview is due.
    preview_timer: bool,
    /// The dropdown's list, scrolled to keep the highlighted row in view.
    scroll: ScrollHandle,
    /// The highlight moved: scroll it into view.
    scroll_to_selected: bool,
    /// The suggestions were made again: the list shows from its first row, the highlighted
    /// one (it may still be scrolled from the last time it showed).
    from_the_top: bool,
    /// Where the box was drawn last frame: the dropdown opens under it.
    drawn_at: std::rc::Rc<std::cell::Cell<Option<gpui_kit::Bounds<gpui_kit::Pixels>>>>,
    /// How many Search preview Verses the last dropdown drew with their text laid out (the
    /// rest were faint bars waiting for the layout workers; tests).
    pub verses_drawn: usize,
    /// Pickable rows below the list's bottom edge in the last dropdown ("N more"); `None` when
    /// every row fitted and there is no scroll bar (the egui `more`).
    more: Option<usize>,
    /// The list's scroll bar between frames.
    bar: std::rc::Rc<std::cell::RefCell<crate::scroll_bar::BarState>>,
}

impl CommandBox {
    /// The text in the box.
    pub fn text(&self, cx: &gpui_kit::App) -> String {
        self.input
            .as_ref()
            .map(|i| i.read(cx).value().to_string())
            .unwrap_or_default()
    }

    /// The rows that can be picked, in order.
    fn picks(&self) -> Vec<&Row> {
        self.rows.iter().filter(|r| r.is_pickable()).collect()
    }

    /// The highlighted row.
    pub fn selected_row(&self) -> Option<&Row> {
        self.picks().get(self.selected).copied()
    }

    /// Show `rows`, the highlight staying on the row it was on (unless that row is gone). Rows
    /// put in or taken out above it move it: it is scrolled to where it went, so it does not
    /// slip out of view.
    fn set_rows(&mut self, rows: Vec<Row>) {
        let held = self.selected_row().cloned();
        let was_at = self.selected_index();
        self.rows = rows;
        let picks = self.picks();
        let last = picks.len().saturating_sub(1);
        let moved = held.and_then(|h| picks.iter().position(|r| **r == h));
        self.selected = moved.unwrap_or(self.selected).min(last);
        if was_at.is_some() && self.selected_index() != was_at {
            self.scroll_to_selected = true;
        }
    }

    /// Where the highlighted row is among all the rows, headings and notes too.
    fn selected_index(&self) -> Option<usize> {
        (self.rows.iter().enumerate())
            .filter(|(_, r)| r.is_pickable())
            .nth(self.selected)
            .map(|(n, _)| n)
    }

    /// The rows that can be picked that fitted in the list last frame: what Page Up and Page
    /// Down move by.
    fn page(&self) -> usize {
        let view = self.scroll.bounds();
        let down = self.scroll.offset().y;
        let fitted = (self.rows.iter().enumerate())
            .filter(|(_, r)| r.is_pickable())
            .filter_map(|(n, _)| self.scroll.bounds_for_item(n))
            .filter(|b| b.top() + down >= view.top() && b.bottom() + down <= view.bottom())
            .count();
        fitted.max(1)
    }

    /// Pickable rows below the list's bottom edge in the last dropdown, `None` when every row
    /// fitted (tests: the egui `more`).
    pub fn more(&self) -> Option<usize> {
        self.more
    }

    /// The list's overflow as laid out in the last frame and scrolled now: `None` when every
    /// row fits, else how many pickable rows have their middle below its bottom edge (the
    /// egui dropdown's `below`).
    fn overflow(&self) -> Option<usize> {
        overflow(&self.scroll, &self.rows)
    }

    /// The text the Search preview previews: the Search suggestion's.
    fn search_text(&self) -> Option<&str> {
        self.suggestions.iter().find_map(|s| match &s.action {
            CommandBoxAction::Search(t) => Some(t.as_str()),
            _ => None,
        })
    }
}

impl Shell {
    /// The box's editing engine, made once, with the Shell redrawn as it is typed in.
    fn command_box_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(i) = &self.command_box.input {
            return i.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&input, |shell, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change | InputEvent::Focus | InputEvent::Blur) {
                if matches!(e, InputEvent::Focus) {
                    // Suggestions are made again for the box as it is now.
                    shell.command_box.for_text = None;
                }
                cx.notify();
            }
        })
        .detach();
        self.command_box.input = Some(input.clone());
        input
    }

    /// Whether the keyboard is in the Command box.
    pub fn command_box_focused(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.command_box
            .input
            .as_ref()
            .is_some_and(|i| i.read(cx).focus_handle(cx).is_focused(window))
    }

    /// `command_box.focus` (Ctrl+L): the keyboard in the box, its text selected.
    pub(crate) fn focus_command_box(&mut self, caret_at_end: bool) {
        self.command_box.focus = Some(caret_at_end);
    }

    /// Help → All commands (Ctrl+Shift+P, #226): the box lists every command it can run; typing
    /// filters them.
    pub(crate) fn list_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.command_box_input(window, cx);
        input.update(cx, |s, cx| {
            s.set_value(obs_engine::COMMANDS_PREFIX, window, cx)
        });
        self.command_box.for_text = None;
        self.focus_command_box(true);
    }

    /// Make the suggestions again when the text changed, and the rows with the Search preview.
    fn refresh_command_box(&mut self, focused: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.command_box.text(cx);
        if focused && self.command_box.for_text.as_deref() != Some(text.as_str()) {
            self.command_box.suggestions = self.session.command_box_suggestions(&text);
            self.command_box.for_text = Some(text);
            self.command_box.selected = 0;
            // New rows: the highlight starts again at the first.
            self.command_box.rows.clear();
            self.command_box.from_the_top = true;
        }
        let shown = focused && !self.command_box.suggestions.is_empty();
        // The Search preview searches the text once the typing stops.
        let now = self.clock(cx);
        let preview_text = shown
            .then(|| self.command_box.search_text().map(str::to_string))
            .flatten();
        // `Shell::poll_jobs` applied this frame's job events before the Tabs draw; a second
        // poll now would cancel the Guides' and Word Studies' jobs (see `poll_session_jobs`).
        // The catalogue skips `poll_jobs`, so there the box polls for its preview itself.
        if self.catalogue.is_some() {
            self.poll_session_jobs();
        }
        self.session
            .update_search_preview(preview_text.as_deref(), now);
        if let Some(due) = self.session.search_preview_due_in(now)
            && !self.command_box.preview_timer
        {
            self.command_box.preview_timer = true;
            let wait = Duration::from_secs_f64(due + 0.001);
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |s, cx| {
                    s.command_box.preview_timer = false;
                    cx.notify();
                });
            })
            .detach();
        }
        if self.session.search_preview_running() {
            window.request_animation_frame();
        }
        if shown {
            let rows = rows(&self.command_box.suggestions, self.session.search_preview());
            self.command_box.set_rows(rows);
        } else {
            self.command_box.rows.clear();
        }
    }

    /// The UI's clock for the Search preview's debounce: seconds since the Shell first drew,
    /// on the executor's clock (simulated in tests).
    fn clock(&mut self, cx: &gpui_kit::App) -> f64 {
        let now = cx.background_executor().now();
        let started = *self.started.get_or_insert(now);
        now.duration_since(started).as_secs_f64()
    }

    /// The box, on the menu bar.
    pub(crate) fn command_box_field(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let input = self.command_box_input(window, cx);
        if let Some(caret_at_end) = self.command_box.focus.take() {
            let came_from = window.focused(cx);
            let handle = input.read(cx).focus_handle(cx);
            if came_from.as_ref() != Some(&handle) {
                self.command_box.came_from = came_from;
            }
            input.update(cx, |s, cx| {
                s.focus(window, cx);
                if !caret_at_end {
                    s.select_all(window, cx);
                }
            });
            self.command_box.for_text = None;
        }
        let placeholder = with_key(&self.session, HINT, "command_box.focus");
        input.update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
        let focused = self.command_box_focused(window, cx);
        self.refresh_command_box(focused, window, cx);
        let drawn_at = self.command_box.drawn_at.clone();
        div()
            .id("command-box")
            .relative()
            .capture_key_down(cx.listener(Self::command_box_keys))
            // The box binds Home and End to its caret; while the dropdown has rows they move
            // the highlight to the first or last row.
            .capture_action(cx.listener(|s, _: &MoveHome, _, cx| s.highlight_end(false, cx)))
            .capture_action(cx.listener(|s, _: &MoveEnd, _, cx| s.highlight_end(true, cx)))
            // egui's box: `size::FIELD_WIDE`, no icon before it (#480).
            .w(px(look.pt(size::FIELD_WIDE)))
            .child(components::text_field_filling(
                "command-box-field",
                &input,
                BOX_LABEL,
                look,
                window,
                cx,
            ))
            .child(
                gpui_kit::canvas(
                    move |bounds, _, _| drawn_at.set(Some(bounds)),
                    |_, _, _, _| (),
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }

    /// The keys the dropdown takes before the box does.
    fn command_box_keys(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let m = &k.modifiers;
        let picks = self.command_box.picks().len();
        let last = picks.saturating_sub(1);
        let page = self.command_box.page();
        let cb = &mut self.command_box;
        let at = cb.selected;
        let to = match k.key.as_str() {
            "down" if picks > 0 => Some((at + 1).min(last)),
            "up" if picks > 0 => Some(at.saturating_sub(1)),
            "pagedown" if picks > 0 => Some((at + page).min(last)),
            "pageup" if picks > 0 => Some(at.saturating_sub(page)),
            "home" if picks > 0 => Some(0),
            "end" if picks > 0 => Some(last),
            _ => None,
        };
        match (to, k.key.as_str()) {
            (Some(to), _) => {
                cb.selected = to;
                cb.scroll_to_selected = true;
            }
            (None, "escape") => self.leave_command_box(window, cx),
            (None, "enter") => {
                if let Some(row) = cb.selected_row().cloned() {
                    self.run_pick(row, m.alt, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Home or End (`last`) with the dropdown's rows showing: the highlight to its first or
    /// last row.
    fn highlight_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let picks = self.command_box.picks().len();
        if picks == 0 {
            return;
        }
        let cb = &mut self.command_box;
        cb.selected = if last { picks - 1 } else { 0 };
        cb.scroll_to_selected = true;
        cx.stop_propagation();
        cx.notify();
    }

    /// Escape: the box lets the keyboard go back where it was.
    fn leave_command_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.command_box.came_from.take() {
            Some(h) => h.focus(window, cx),
            None => window.blur(cx),
        }
        cx.notify();
    }

    /// Run `row`: a suggestion through `command_box.run`, a Search preview Verse, Show all, or
    /// Get Bibles. On success the box empties and the keyboard goes back, unless the command put
    /// it back in the box (All commands) or showed another Tab: then it goes to that Tab's tab,
    /// so the keys act on it as egui's act on the focused Tab (Ctrl+W closes the Guide just
    /// opened, #391). On failure the text stays, to be corrected.
    pub(crate) fn run_pick(
        &mut self,
        row: Row,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.session.workspace.focused();
        let ran = match row {
            Row::Suggestion(i) | Row::ShowAll { search: i, .. } => {
                let Some(s) = self.command_box.suggestions.get(i) else {
                    return;
                };
                let typed = self.command_box.text(cx);
                let mut params = json!({ "text": typed.trim(), "choice": i, "new_tab": new_tab });
                // The command shown runs, not whichever the suggestions found again put there.
                if let CommandBoxAction::Command(id) = s.action {
                    params["command"] = json!(id);
                }
                self.run("command_box.run", &params)
            }
            Row::Hit(hit) => self.run("command_box.open_hit", &hit.open_params(new_tab)),
            Row::AddBible => self.run("library.get_bibles", &json!({})),
            Row::Heading { .. } | Row::Note(_) => None,
        };
        if ran.is_some() {
            // Emptied before the command's Effects are applied, so what the command puts in
            // the box stays (All commands' `>`), and the box keeps the keyboard then.
            self.empty_command_box(window, cx);
            self.apply_effects(window, cx);
            if self.command_box.focus.is_none() {
                match self.session.workspace.focused() {
                    Some(t) if Some(t) != before => {
                        // Out of the box first: a Tab in a floating window takes that window's
                        // keyboard only, and this window's must not stay in the box.
                        self.leave_command_box(window, cx);
                        self.session
                            .workspace
                            .push_effect(obs_engine::Effect::KeyboardToTab(t));
                        self.apply_effects(window, cx);
                    }
                    _ => self.leave_command_box(window, cx),
                }
            }
        }
        cx.notify();
    }

    fn empty_command_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.command_box.input.clone() {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.command_box.suggestions.clear();
        self.command_box.rows.clear();
        self.command_box.for_text = None;
    }

    /// The dropdown under the box, while the keyboard is in it and it has rows.
    pub(crate) fn command_box_dropdown(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.command_box.rows.is_empty() || !self.command_box_focused(window, cx) {
            self.command_box.more = None;
            return None;
        }
        let ch = look.chrome;
        let viewport = window.viewport_size();
        let width = (viewport.width.as_f32() / 2.0).min(look.pt(640.0));
        // Under the box, its right edge under the box's, inside the window (the egui
        // dropdown's `right`, `top`).
        let margin = look.pt(space::XS);
        let (right, top) = match self.command_box.drawn_at.get() {
            Some(b) => (b.right().as_f32(), b.bottom().as_f32() + margin),
            None => (
                viewport.width.as_f32() - look.pt(space::L),
                look.pt(crate::tokens::TITLE_BAR_HEIGHT),
            ),
        };
        let left = (right - width)
            .min(viewport.width.as_f32() - width - margin)
            .max(margin);
        let height = window.viewport_size().height.as_f32() * 0.6;
        let selected = self.command_box.selected;
        let picks = self.command_box.picks().len();
        // Rows that do not fit: a solid scroll bar beside them and "N more" at the bottom edge
        // (as laid out in the last frame; a frame more when this frame's layout differs).
        let more = self.command_box.overflow();
        let bar_room = if more.is_some() {
            look.pt(crate::scroll_bar::SOLID_ROOM)
        } else {
            0.0
        };
        let cb = &mut self.command_box;
        cb.more = more;
        // Made again, it forgets where it was scrolled to.
        if std::mem::take(&mut cb.from_the_top) {
            cb.scroll.set_offset(point(px(0.0), px(0.0)));
        }
        if std::mem::take(&mut cb.scroll_to_selected) {
            // The first row shows its heading too.
            match cb.selected_index() {
                Some(n) if selected > 0 => cb.scroll.scroll_to_item(n),
                _ => cb.scroll.set_offset(point(px(0.0), px(0.0))),
            }
        }
        let mut list = div()
            .id(DROPDOWN_LABEL)
            .track_scroll(&self.command_box.scroll)
            .role(Role::ListBox)
            .aria_label(SharedString::from(DROPDOWN_LABEL))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .max_h(px(height))
            .pr(px(bar_room));
        let mut pick = 0;
        // The Search preview's Verses: Resource text, laid out by the layout workers in the
        // Reading fonts at the chrome's Body size, in a palette that reads on the dropdown
        // (the egui `VerseText`).
        let rtl = matches!(self.session.search_preview(), SearchPreview::Hits(h) if h.rtl);
        let verses = VerseText {
            settings: TextSettings {
                size: look.pt(text::BODY),
                ..self.session.text
            },
            palette: hit_palette(&ch),
            rtl,
            // The row's text room: the dropdown's border, its and the row's insets and the
            // scroll bar's room off its width.
            width: width
                - 2.0 * stroke::HAIR
                - 2.0 * look.pt(space::XS)
                - 2.0 * look.pt(space::M)
                - bar_room,
        };
        let mut verses_drawn = 0;
        for (n, row) in self.command_box.rows.clone().into_iter().enumerate() {
            let element = match &row {
                Row::Heading { title, count } => {
                    let t: SharedString = format!("{title} · {count}").into();
                    div()
                        .px(px(look.pt(space::M)))
                        .pt(px(look.pt(space::S)))
                        .h(px(look.pt(size::ROW_COMPACT)))
                        .text_size(px(look.pt(text::SMALL)))
                        .text_color(rgba(ch.muted))
                        .child(t.clone())
                        .test_text(t)
                        .into_any_element()
                }
                Row::Note(note) => {
                    let t: SharedString = note.clone().into();
                    div()
                        .px(px(look.pt(space::M)))
                        .h(px(look.pt(size::ROW)))
                        .flex()
                        .items_center()
                        .text_color(rgba(ch.muted))
                        .child(t.clone())
                        .test_text(t)
                        .into_any_element()
                }
                Row::Hit(hit) => {
                    let here = pick == selected;
                    pick += 1;
                    let name = format!(
                        "{} · {}, {pick} of {picks}",
                        hit.reference, hit.snippet.text
                    );
                    let (element, drawn) =
                        self.hit_row(n, &row, hit, &name, here, &verses, look, window, cx);
                    verses_drawn += usize::from(drawn);
                    element
                }
                _ => {
                    let here = pick == selected;
                    pick += 1;
                    let (label, detail) = match &row {
                        Row::Suggestion(i) => {
                            let s = &self.command_box.suggestions[*i];
                            (s.label.clone(), Some(shown_detail(&self.session, s)))
                        }
                        Row::ShowAll { total, .. } => (show_all_label(*total), None),
                        Row::AddBible => (ADD_A_BIBLE.to_string(), None),
                        Row::Heading { .. } | Row::Note(_) | Row::Hit(_) => unreachable_row(),
                    };
                    let name = format!("{label}, {pick} of {picks}");
                    // Cut with "…" where it would come within `space::XXL` of its detail
                    // (egui's `paint_line`): its tooltip shows it whole.
                    let detail_width = detail.as_deref().map_or(0.0, |d| {
                        look.pt(crate::library::text_width(window, look, d, text::SMALL))
                            + look.pt(space::XXL)
                    });
                    let room = verses.width - detail_width;
                    let cut = look.pt(crate::library::text_width(window, look, &label, text::BODY))
                        > room;
                    self.dropdown_row(n, row.clone(), &label, &name, detail, here, cut, look, cx)
                }
            };
            list = list.child(element);
        }
        self.command_box.verses_drawn = verses_drawn;
        let list = list.child(crate::scroll_bar::ScrollBar::solid(
            "command-box-scroll-bar",
            &self.command_box.scroll,
            &self.command_box.bar,
            look,
        ));
        // This frame's layout: another frame when it does not overflow as the last one did.
        let check = {
            let (scroll, rows) = (
                self.command_box.scroll.clone(),
                self.command_box.rows.clone(),
            );
            canvas(
                move |_, window, _| {
                    if overflow(&scroll, &rows) != more {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| (),
            )
            .absolute()
            .size(px(0.0))
        };
        let list = div()
            .relative()
            .flex()
            .flex_col()
            .child(list.test_support())
            .children(more.filter(|n| *n > 0).map(|n| more_cue(n, bar_room, look)))
            .child(check);
        Some(
            div()
                .id("command-box-dropdown")
                .absolute()
                .occlude()
                .top(px(top))
                .left(px(left))
                .w(px(width))
                .p(px(look.pt(space::XS)))
                .rounded(px(look.pt(crate::tokens::radius::L)))
                .border_1()
                .border_color(rgba(ch.rule))
                .bg(rgba(ch.surface))
                .shadow(crate::tokens::shadow(
                    crate::tokens::elevation::POPUP,
                    ch.dark,
                ))
                .child(list)
                .into_any_element(),
        )
    }

    /// A Search preview Verse (the egui `paint_hit`): its reference, then the first line of its
    /// text as Resource text, flush with the Bible's direction, its matches tinted under the
    /// glyphs, a cut line ended with "…" and the whole Verse in its tooltip (through the text
    /// pipeline too). A faint bar stands for the text until a worker has laid it out, and the
    /// next frame is asked for. Returns the row and whether its text was drawn.
    #[allow(clippy::too_many_arguments)]
    fn hit_row(
        &mut self,
        n: usize,
        row: &Row,
        hit: &PreviewHit,
        name: &str,
        here: bool,
        verses: &VerseText,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, bool) {
        let ch = look.chrome;
        let ink = verses.palette.ink;
        // Room for the "…" at the line's end: its right in left-to-right text, its left in
        // right-to-left text.
        let ellipsis = look.pt(crate::library::text_width(window, look, "…", text::BODY));
        let room = ellipsis + look.pt(space::XS);
        let text_width = (verses.width - room).max(look.pt(size::TEXT_MIN));
        let laid = self.snippets.get(
            &hit.snippet.text,
            ColorRole::Ink,
            verses.rtl,
            text_width,
            &verses.settings,
        );
        let reference: SharedString = hit.reference.clone().into();
        let line = verses.settings.size * verses.settings.line_spacing;
        let (text_el, cut, drawn) = match &laid {
            None => {
                window.request_animation_frame();
                // Where the text will start: after the room for "…" in right-to-left text.
                let bar = text_placeholder(text_width.min(look.pt(size::POPOVER_TEXT)), line, look);
                (
                    div()
                        .flex()
                        .when(verses.rtl, |d| d.pl(px(room)))
                        .child(bar)
                        .into_any_element(),
                    false,
                    false,
                )
            }
            Some(laid) => match laid.lines.first() {
                None => (div().into_any_element(), false, true),
                Some(first) => {
                    let cut = laid.lines.len() > 1;
                    let (start, end) = (first.items.iter())
                        .fold((f32::MAX, f32::MIN), |(a, b), item| {
                            (a.min(item.x), b.max(item.x + item.width))
                        });
                    let left = if verses.rtl { room } else { 0.0 };
                    let snippet = SnippetElement::from_laid(Arc::clone(laid), verses.palette, cx)
                        .with_hits(&hit.snippet.highlights)
                        .within(first.bottom);
                    let dots: SharedString = "…".into();
                    let at = if verses.rtl {
                        left + start - look.pt(space::XXS) - ellipsis
                    } else {
                        left + end + look.pt(space::XXS)
                    };
                    let el = div()
                        .relative()
                        .h(px(first.bottom))
                        .child(div().absolute().left(px(left)).top_0().child(snippet))
                        .when(cut, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .left(px(at))
                                    .top(px(first.top))
                                    .h(px(first.bottom - first.top))
                                    .flex()
                                    .items_center()
                                    .text_color(rgba(ink))
                                    .child(dots.clone())
                                    .test_text(dots),
                            )
                        })
                        .into_any_element();
                    (el, cut, true)
                }
            },
        };
        let shell = cx.weak_entity();
        let tip = HitTip {
            shell,
            text: hit.snippet.text.clone(),
            highlights: hit.snippet.highlights.clone(),
            verses: verses.clone(),
        };
        let row_for_click = row.clone();
        let element = div()
            .id(row.element_id(n))
            .role(Role::ListBoxOption)
            // Screen readers hear where it is: "Psalms 119:1 · Blessed are…, 3 of 9".
            .aria_label(SharedString::from(name.to_string()))
            .aria_selected(here)
            .flex()
            .flex_col()
            .flex_none()
            .h(px(look.pt(size::ROW + text::LABEL_LINE)))
            .px(px(look.pt(space::M)))
            .pt(px(look.pt(space::XS)))
            .rounded(px(look.pt(crate::tokens::radius::S)))
            .text_color(rgba(ch.ink))
            .overflow_hidden()
            .relative()
            .when(here, |d| {
                d.bg(rgba(ch.selection)).when(ch.high_contrast, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(look.pt(crate::tokens::radius::S)))
                            .border(px(crate::tokens::stroke::MEDIUM))
                            .border_color(rgba(ch.rule)),
                    )
                })
            })
            .hover(move |s| s.bg(rgba(ch.hover)))
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(reference.clone())
                    .test_text(reference),
            )
            .child(text_el)
            // The whole Verse, through the text pipeline too (the egui `paint_whole_hit`).
            .when(cut, |d| {
                d.tooltip(move |_, cx| cx.new(|_| tip.clone()).into())
            })
            .test_support()
            .on_click(cx.listener(move |s, e: &gpui_kit::ClickEvent, window, cx| {
                if s.row_still_shown(&row_for_click) {
                    s.run_pick(row_for_click.clone(), e.modifiers().alt, window, cx);
                }
                cx.notify();
            }))
            .into_any_element();
        (element, drawn)
    }

    #[allow(clippy::too_many_arguments)]
    fn dropdown_row(
        &self,
        n: usize,
        row: Row,
        label: &str,
        name: &str,
        detail: Option<String>,
        here: bool,
        cut: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let label_s: SharedString = label.to_string().into();
        let hit = matches!(row, Row::Hit(_));
        div()
            .id(row.element_id(n))
            .role(Role::ListBoxOption)
            // Screen readers hear where it is: "Close Tab, 3 of 99".
            .aria_label(SharedString::from(name.to_string()))
            .aria_selected(here)
            .when_some(detail.clone(), |d, t| d.aria_description(t))
            .flex()
            .when(hit, |d| d.flex_col().items_start())
            .when(!hit, |d| d.flex_row().items_center().justify_between())
            .gap(px(look.pt(space::XXL)))
            .min_h(px(look.pt(size::ROW)))
            .px(px(look.pt(space::M)))
            .py(px(look.pt(space::XXS)))
            .rounded(px(look.pt(crate::tokens::radius::S)))
            .text_color(rgba(ch.ink))
            // The highlighted row is the selection, framed in High contrast, as egui's
            // `components::selected_row`: on the lapis tint it was, Dark's muted detail read
            // at 4.497:1 (#398). The frame is drawn inside the row, as egui strokes it, so the
            // rows lie the same in every Theme.
            .relative()
            .when(here, |d| {
                d.bg(rgba(ch.selection)).when(ch.high_contrast, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(look.pt(crate::tokens::radius::S)))
                            .border(px(crate::tokens::stroke::MEDIUM))
                            .border_color(rgba(ch.rule)),
                    )
                })
            })
            .hover(move |s| s.bg(rgba(ch.hover)))
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(label_s.clone())
                    .test_text(label_s.clone()),
            )
            .children(detail.map(|t| {
                let t: SharedString = t.into();
                // Whole, as egui's: the label is cut instead.
                div()
                    .flex_none()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.muted))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(t.clone())
                    .test_text(t)
            }))
            // A cut label, whole (the egui `paint_line`'s `on_hover_text`).
            .when(cut, |d| d.with_tip(label_s.clone()))
            .test_support()
            .on_click(cx.listener(move |s, e: &gpui_kit::ClickEvent, window, cx| {
                if s.row_still_shown(&row) {
                    s.run_pick(row.clone(), e.modifiers().alt, window, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }
}

/// The list's bottom edge when `n` pickable rows follow below it (the egui `paint_more`): a
/// band a row tall fading into the dropdown's fill, and over it at the right a "N more" pill
/// with a chevron down; drawn over the rows, taking no pointer. `bar_room`: the scroll bar's,
/// at the list's right.
fn more_cue(n: usize, bar_room: f32, look: &Look) -> impl IntoElement {
    let ch = look.chrome;
    let fill = rgba(ch.surface);
    let clear = gpui_kit::Rgba { a: 0.0, ..fill };
    let label: SharedString = format!("{n} more").into();
    div()
        .absolute()
        .left_0()
        .right(px(bar_room))
        .bottom_0()
        .h(px(look.pt(size::ROW)))
        .bg(gpui_kit::linear_gradient(
            180.0,
            gpui_kit::linear_color_stop(clear, 0.0),
            gpui_kit::linear_color_stop(fill, 1.0),
        ))
        .flex()
        .items_center()
        .justify_end()
        .pr(px(look.pt(space::XS)))
        .child(
            div()
                .h(px(look.pt(size::CHIP)))
                .px(px(look.pt(space::M)))
                .flex()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .rounded(px(look.pt(crate::tokens::radius::PILL)))
                .border(px(stroke::HAIR))
                .border_color(rgba(ch.rule))
                .bg(rgba(ch.field))
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.ink))
                .child(div().child(label.clone()).test_text(label))
                .child(
                    crate::icons::Icon::ChevronDown
                        .element(look.pt(size::ICON_SMALL), rgba(ch.ink)),
                ),
        )
}

impl Shell {
    /// Whether `row` is among the dropdown's rows as they are now: the Search preview's next
    /// Verses may have arrived since the frame the click landed in was drawn, with no frame
    /// between, and a Verse they replace is not opened (egui draws them before the release).
    /// Only a Verse can be replaced so: the other rows are the same row whatever the preview
    /// shows (Show all with a new count is still Show all, as egui's id for it says).
    fn row_still_shown(&mut self, row: &Row) -> bool {
        if !matches!(row, Row::Hit(_)) {
            return true;
        }
        self.poll_session_jobs();
        rows(&self.command_box.suggestions, self.session.search_preview()).contains(row)
    }
}

/// `s`'s detail as shown: a command's key as the platform writes it (`⌘W` on macOS, #262; the
/// egui app's `shown_detail`).
pub fn shown_detail(session: &obs_engine::Session, s: &Suggestion) -> String {
    shown_detail_in(session, s, key_style())
}

/// `s`'s detail with a command's key written in `style`.
pub fn shown_detail_in(session: &obs_engine::Session, s: &Suggestion, style: KeyStyle) -> String {
    if let CommandBoxAction::Command(id) = s.action
        && let Some(key) = session.shortcut(id)
        && let Some(head) = s.detail.strip_suffix(key)
    {
        return format!("{head}{}", key_label(key, style));
    }
    s.detail.clone()
}

/// Headings and notes are drawn above; never reached.
fn unreachable_row() -> (String, Option<String>) {
    (String::new(), None)
}

/// The Page palette the Search preview's Verses are drawn in: as dark (and as High contrast)
/// as the Theme, never the Page tone's own, so its ink and Search hit tint read on the chrome
/// whatever Page tone sits beside it (the egui `hit_palette`).
pub fn hit_palette(ch: &crate::tokens::Chrome) -> TonePalette {
    let tone = if ch.dark {
        obs_engine::PageTone::Dark
    } else {
        obs_engine::PageTone::Paper
    };
    TonePalette::for_theme(tone, ch.high_contrast)
}

/// A line of Resource text `width` wide not laid out yet (the egui `text_placeholder`): a
/// faint bar where its x-height will be, in a box the line's height (`line`).
fn text_placeholder(width: f32, line: f32, look: &Look) -> gpui_kit::Canvas<()> {
    let color = rgba(look.chrome.rule);
    let corner = px(look.pt(crate::tokens::radius::XS));
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let bar = gpui_kit::Bounds {
                origin: point(
                    bounds.origin.x,
                    bounds.origin.y + px(line * scale::PLACEHOLDER_TOP),
                ),
                size: gpui_kit::size(bounds.size.width, px(line * scale::PLACEHOLDER_HEIGHT)),
            };
            window.paint_quad(gpui_kit::fill(bar, color).corner_radii(corner));
            #[cfg(feature = "test-support")]
            observed::record_placeholder(bar);
        },
    )
    .w(px(width))
    .h(px(line))
}

/// What the Search preview's Verses are laid out and drawn with (the egui `VerseText`): the
/// Text settings at the chrome's Body size, [`hit_palette`], the ★ Bible's direction, and the
/// row's text room.
#[derive(Clone)]
struct VerseText {
    settings: TextSettings,
    palette: TonePalette,
    rtl: bool,
    width: f32,
}

/// A cut Verse whole, as its row's tooltip (the egui `paint_whole_hit`): the text pipeline's
/// layout of it, as wide as a popover's text, its matches tinted; a faint bar until a worker
/// has laid it out.
#[derive(Clone)]
struct HitTip {
    shell: gpui_kit::WeakEntity<Shell>,
    text: String,
    highlights: Vec<std::ops::Range<usize>>,
    verses: VerseText,
}

impl Render for HitTip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        let width = look.pt(size::POPOVER_TEXT);
        let v = &self.verses;
        let laid = self.shell.upgrade().and_then(|shell| {
            shell.update(cx, |s, _| {
                s.snippets
                    .get(&self.text, ColorRole::Ink, v.rtl, width, &v.settings)
            })
        });
        let text: SharedString = self.text.clone().into();
        let body = match laid {
            Some(laid) => SnippetElement::from_laid(laid, v.palette, cx)
                .with_hits(&self.highlights)
                .into_any_element(),
            None => {
                window.request_animation_frame();
                text_placeholder(width, v.settings.size * v.settings.line_spacing, &look)
                    .into_any_element()
            }
        };
        components::floating(&look)
            .id("command-box-verse")
            .role(Role::Tooltip)
            .aria_label(text)
            .px(px(look.pt(space::S)))
            .py(px(look.pt(space::XS)))
            .rounded(px(look.pt(crate::tokens::radius::S)))
            .child(body)
            .test_support()
    }
}

/// Tests (#507 review): the placeholder bars the dropdown drew, in window points.
#[cfg(feature = "test-support")]
pub mod observed {
    use std::cell::RefCell;

    use gpui_kit::{Bounds, Pixels};

    thread_local! {
        static PLACEHOLDERS: RefCell<Vec<Bounds<Pixels>>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn record_placeholder(bar: Bounds<Pixels>) {
        PLACEHOLDERS.with(|p| p.borrow_mut().push(bar));
    }

    /// Every placeholder bar drawn since the last call, and forget them.
    pub fn take_placeholders() -> Vec<Bounds<Pixels>> {
        PLACEHOLDERS.with(|p| std::mem::take(&mut *p.borrow_mut()))
    }
}
