//! The Search Tool's Tab on GPUI (#394; the egui `shell/search_tab.rs` and
//! `shell/search_sidebar.rs`, #59, #60, #64, #145, #179, #180; #16 rules 9–14).
//!
//! - The Bible / Library / Notes switch, then the query box (Enter runs it), Search, Recent
//!   (the mode's recent queries), Save… (a Saved search by name) and Word forms (#180).
//! - Inline errors under the field they are about.
//! - Bible mode's Morphology chooser (#145): a menu for each kind of grammar that writes
//!   `@verb aorist imperative` into the query box.
//! - The mode's Search scope: Bible mode's Scope field with its presets and the Bibles picker;
//!   Library mode's Resource picker by type, Collection or Resource; Notes mode's Scope field and
//!   Notebook filter.
//! - The sidebar (#179): the Saved searches (a click runs one, its right-click menu runs it in a
//!   new split or deletes it) and the Search history (a click runs it again; Clear asks first).
//! - The results: a summary band, the results views (Verses, Grid, Chart, Analysis; #146,
//!   [`crate::search_views`]) and the lists ([`crate::search_results`]). ↑/↓ move through the
//!   results and Enter opens one; Ctrl/Cmd-click or Ctrl/Cmd+Enter opens it in a new Tab. A
//!   hit opened moves the Search Tab's Link set (the engine's `search.open`). A Bible hit's
//!   right-click menu offers its Verse ([`crate::context_menu`]).
//!
//! Each Search Tab's [`SearchTool`] lives on the Shell from the Tab's opening to its closing
//! ([`crate::Shell::search_tool`]), made again with the window that draws it when the Tab moves
//! to another window (#388); every command goes through the engine, as in egui.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{Button, TestSupportExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnchoredPositionMode, AnyElement, App, ClickEvent, Context, Div, ElementId, Entity,
    FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    Render, Role, ScrollDelta, ScrollEvent, ScrollHandle, SharedString, Stateful, WeakEntity,
    Window, anchored, deferred, div, point, px,
};
use obs_engine::bible_search::{ErrorField, InlineError, SearchMode, scope_presets};
use obs_engine::library_search::{LIBRARY_TYPES, type_id, type_plural};
use obs_engine::{MorphCategory, MorphCriteria, ResultsView, SavedSearch, SearchTab, TabId};
use obs_model::ResourceType;
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip};
use crate::icons::Icon;
use crate::search_results::{ResultsElement, ResultsList, Shown};
use crate::theme::{self, Look};
use crate::tokens::{inset, radius, rgba, size, space, stroke, text};

/// The query row's toggle for Word forms (#180).
pub const WORD_FORMS: &str = "Word forms";

/// The query box's accessible name.
pub const QUERY_LABEL: &str = "Search for";

/// The Scope field's accessible name, and what it says while empty.
pub const SCOPE_LABEL: &str = "Scope";
pub const SCOPE_HINT: &str = "Whole Bible, or a Passage list: Rom 1-8; Gal";

/// The Save… menu's name field.
pub const SAVE_NAME_LABEL: &str = "Save this search as";

/// The results list's accessible name.
pub const RESULTS_LABEL: &str = "Search results";

/// What the empty query box says.
pub fn query_hint(mode: SearchMode) -> &'static str {
    match mode {
        SearchMode::Bible => {
            "Words, \"a phrase\", OR, -word, lov*, NEAR/5, strong:H1254, lemma:, @verb aorist"
        }
        SearchMode::Library => {
            "Commentaries, Lexicons, Dictionaries: words, \"a phrase\", OR, lov*"
        }
        SearchMode::Notes => "Search your notes",
    }
}

/// What an inline error line says: its message, then the offending part of `text` in curly
/// quotes when the message does not already quote something (#308).
pub fn inline_error_text(e: &InlineError, text: &str) -> String {
    let quoted = e
        .span
        .clone()
        .and_then(|s| text.get(s))
        .filter(|q| !q.trim().is_empty() && !e.message.contains(*q) && !e.message.contains('“'))
        .map(|q| format!(" (“{q}”)"))
        .unwrap_or_default();
    format!("{}{quoted}", e.message)
}

/// `query` with the chooser's `@…` added at the end, so that it describes the word typed last
/// when that is a Strong's number or Lemma.
pub fn with_morphology(query: &str, morph: &str) -> String {
    let typed = query.trim_end();
    if typed.is_empty() {
        morph.to_string()
    } else {
        format!("{typed} {morph}")
    }
}

/// An element findable by its accessible name in headless tests (gpui-base's `test_support`).
pub type Observed = gpui_kit::base::ObservedElement<Stateful<Div>>;

/// The sidebar shows by itself in a Search Tab at least this wide (until toggled).
pub const SIDEBAR_MIN_TAB_WIDTH: f32 = size::SIDEBAR_TAB;

/// A drop-down of the Search Tab, while it is open.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Popup {
    Recent,
    Save,
    ScopePresets,
    AddBible,
    ChooseResources,
    Notebook,
    Morphology(MorphCategory),
    ChartBook,
    /// A Saved search's right-click menu.
    Saved(String),
    /// Notes mode's Export… (#154, #395).
    Export,
}

impl Popup {
    /// The key its opener's focus handle is kept under.
    fn key(&self) -> String {
        format!("{self:?}")
    }
}

/// What a frame of the Search Tab shows, read from the Session once.
struct Seen {
    st: SearchTab,
    recent: Vec<String>,
    word_forms: bool,
    chosen: Vec<(String, String)>,
    others: Vec<(String, String)>,
    notebooks: Vec<(String, String)>,
    context: Option<obs_scripture::Verse>,
    saved: Vec<(String, String, SavedSearch)>,
    history: Vec<(String, SavedSearch)>,
    palette: obs_reading::TonePalette,
    library: LibraryScopeView,
    text: obs_layout::TextSettings,
    own_sizes: obs_engine::resource_text_size::ResourceTextSizes,
    scroll_speed: f32,
}

/// Library mode's Search scope as the picker shows it.
#[derive(Default)]
struct LibraryScopeView {
    /// The chips: (label, command, params, tooltip).
    chips: Vec<(String, &'static str, Value, &'static str)>,
    /// The Collections: name, chosen, tooltip.
    collections: Vec<(String, bool, String)>,
    /// Each Resource type with Resources: its type, all chosen, and its Resources (id, label,
    /// chosen).
    types: Vec<TypeChoices>,
}

/// A Resource type in the picker: its type, whether all of it is chosen, and its Resources
/// (id, label, chosen).
type TypeChoices = (ResourceType, bool, Vec<(String, String, bool)>);

/// The Analysis order kept: for which table (its address) and sort, and the order.
pub(crate) type AnalysisOrder = ((usize, obs_engine::AnalysisSort), Arc<Vec<usize>>);

/// One Search Tab's controls and results list.
pub struct SearchTool {
    shell: WeakEntity<Shell>,
    pub tab: TabId,
    focus: FocusHandle,
    query: Entity<InputState>,
    scope: Entity<InputState>,
    save_name: Entity<InputState>,
    /// What the engine last said the query and Scope were (a search handed over by another
    /// Tool, or a Saved search, Search history entry, Favorite or Visit run here, replaces what
    /// is typed).
    seen: Option<(String, String, u64)>,
    /// The mode whose hint the query box shows.
    hint_mode: Option<SearchMode>,
    /// The Morphology chooser: shown, and what is chosen in it.
    pub morph_open: bool,
    pub morph: MorphCriteria,
    /// The sidebar: `None` until toggled, when it shows if the Tab is wide enough.
    sidebar: Option<bool>,
    /// The sidebar's width, and a drag of its edge: where it started and the width then.
    sidebar_width: f32,
    sidebar_drag: Option<(f32, f32)>,
    /// The sidebar asks whether to clear the Search history.
    pub confirm_clear_history: bool,
    /// The drop-down that is open, its items (the keyboard moves between them), how many it
    /// has, and what opened it (the keyboard goes back there when it closes).
    pub popup: Option<Popup>,
    popup_items: Vec<FocusHandle>,
    pub(crate) popup_len: usize,
    popup_opener: Option<FocusHandle>,
    /// The drop-down whose opener the pointer went down on: that press toggles it.
    pressed_opener: Option<Popup>,
    openers: HashMap<String, FocusHandle>,
    /// The Verse, paragraph or Note list.
    pub list: ResultsList,
    /// The list's keyboard focus: ↑/↓ and Enter act on it.
    pub results_focus: FocusHandle,
    /// The keyboard goes to the list (after Enter in the query box), or to the query box
    /// ("Edit the search"), in the next frame.
    focus_results: bool,
    focus_query: bool,
    /// The results list is drawn in this frame.
    list_drawn: bool,
    /// The Tool holds the keyboard for the list until the list is drawn.
    list_waiting: bool,
    /// The Tab's width last frame (the sidebar shows by itself in a wide one).
    width: f32,
    /// A failed search's Details are shown.
    error_details: bool,
    /// The Analysis rows in view are drawn from this, and the order of its rows, kept while
    /// the table and its sort are the same.
    pub(crate) analysis_view: Option<crate::search_views::AnalysisView>,
    pub(crate) analysis_cache: Option<AnalysisOrder>,
    /// The Text settings Resource text is drawn at this frame.
    text: obs_layout::TextSettings,
    pub(crate) grid_scroll: ScrollHandle,
    pub(crate) chart_scroll: ScrollHandle,
    /// The focus handles of the Grid's books and cells and the Chart's bars (#499).
    pub(crate) view_focus: crate::components::FocusKeeper,
    pub(crate) analysis_scroll: gpui_kit::UniformListScrollHandle,
    pub(crate) analysis_x: ScrollHandle,
    sidebar_scroll: ScrollHandle,
}

impl SearchTool {
    /// The interactive Grid or Chart viewport and its vertical scroll position (#459).
    #[cfg(feature = "bench")]
    pub fn bench_viewport(
        &self,
        chart: bool,
    ) -> (gpui_kit::Bounds<gpui_kit::Pixels>, gpui_kit::Pixels) {
        let scroll = if chart {
            &self.chart_scroll
        } else {
            &self.grid_scroll
        };
        (scroll.bounds(), scroll.offset().y)
    }

    pub fn new(
        shell: WeakEntity<Shell>,
        tab: TabId,
        settings: obs_layout::TextSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx));
        let scope = cx.new(|cx| InputState::new(window, cx).placeholder(SCOPE_HINT));
        let save_name = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&query, window, |this, _, event, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.run_typed(cx);
                // The box gives the keyboard up, as egui's does on Enter: ↑/↓ then move
                // through the results.
                this.focus_results = true;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&scope, window, |this, state, event, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let value = state.read(cx).value().to_string();
                let tab = this.tab;
                this.run(cx, "search.scope", json!({ "tab": tab.0, "value": value }));
            }
        })
        .detach();
        cx.subscribe_in(&save_name, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.save(window, cx);
            }
        })
        .detach();
        Self {
            shell,
            tab,
            focus: cx.focus_handle(),
            query,
            scope,
            save_name,
            seen: None,
            hint_mode: None,
            morph_open: false,
            morph: MorphCriteria::default(),
            sidebar: None,
            sidebar_width: size::SIDE_LIST,
            sidebar_drag: None,
            confirm_clear_history: false,
            popup: None,
            popup_items: Vec::new(),
            popup_len: 0,
            popup_opener: None,
            pressed_opener: None,
            openers: HashMap::new(),
            list: ResultsList::new(settings),
            results_focus: cx.focus_handle().tab_stop(true),
            focus_results: false,
            focus_query: false,
            list_drawn: false,
            list_waiting: false,
            width: 0.0,
            error_details: false,
            analysis_view: None,
            analysis_cache: None,
            text: settings,
            grid_scroll: ScrollHandle::new(),
            chart_scroll: ScrollHandle::new(),
            view_focus: crate::components::FocusKeeper::default(),
            analysis_scroll: gpui_kit::UniformListScrollHandle::new(),
            analysis_x: ScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
        }
    }

    /// Tests: the query box.
    #[cfg(feature = "test-support")]
    pub fn query_field(&self) -> &Entity<InputState> {
        &self.query
    }

    /// The query box's text as typed.
    pub fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    /// The Scope field's text as typed.
    pub fn scope_text(&self, cx: &App) -> String {
        self.scope.read(cx).value().to_string()
    }

    /// Whether the sidebar showed last frame.
    pub fn sidebar_shown(&self) -> bool {
        self.sidebar.unwrap_or(self.width >= SIDEBAR_MIN_TAB_WIDTH)
    }

    /// The Tab's width last frame, for the Chart's bars.
    pub(crate) fn width_for_chart(&self) -> f32 {
        let sidebar = if self.sidebar_shown() {
            self.sidebar_width
        } else {
            0.0
        };
        (self.width - sidebar - 2.0 * inset::BAND.0).max(0.0)
    }

    /// The Tab's width last frame, for the Analysis table's columns.
    pub(crate) fn width_for_table(&self) -> f32 {
        let sidebar = if self.sidebar_shown() {
            self.sidebar_width
        } else {
            0.0
        };
        (self.width - sidebar - size::SCROLLBAR).max(0.0)
    }

    /// The Text settings the Analysis table's Resource text is laid out at.
    pub(crate) fn analysis_settings(&self) -> obs_layout::TextSettings {
        self.text
    }

    /// A handle to run commands from a control's callback.
    pub(crate) fn runner(&self) -> Runner {
        Runner {
            shell: self.shell.clone(),
        }
    }

    /// Ask where to save the Analysis CSV (the system's save dialog, never waited for on the
    /// UI thread), then export it there (`search.export_csv`) and say how many rows went.
    pub(crate) fn export_csv(&self, query: &str, cx: &mut Context<Self>) {
        let name: String = query
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let name = format!(
            "search-{}.csv",
            if name.is_empty() { "analysis" } else { &name }
        );
        let dir = export_folder(cfg!(windows), |k| std::env::var_os(k));
        let chosen = cx.prompt_for_new_path(&dir, Some(&name));
        let tab = self.tab;
        let shell = self.shell.clone();
        cx.spawn(async move |_, cx| {
            let path = match chosen.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                Ok(Err(e)) => {
                    let message = format!("Could not open the save dialog: {e}");
                    let _ = shell.update(cx, |s, cx| s.show_message(message, cx));
                    return;
                }
                Err(_) => {
                    let message = "The save dialog closed unexpectedly".to_string();
                    let _ = shell.update(cx, |s, cx| s.show_message(message, cx));
                    return;
                }
            };
            let _ = shell.update(cx, |s, cx| {
                let out = s.run_in(
                    cx,
                    "search.export_csv",
                    &json!({ "tab": tab.0, "path": path.to_string_lossy() }),
                );
                if let Some(out) = out {
                    s.show_message(
                        format!("Exported {} rows to {}", out["records"], path.display()),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    /// Run command `id` in the Shell, after this event.
    pub(crate) fn run(&self, cx: &mut App, id: &'static str, params: Value) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    s.run_in(cx, id, &params);
                });
            }
        });
    }

    /// Do `f` with the Shell now (from an event handler, where the Shell is not being drawn).
    pub(crate) fn with_shell<R>(
        &self,
        cx: &mut App,
        f: impl FnOnce(&mut Shell, &mut Context<Shell>) -> R,
    ) -> Option<R> {
        let shell = self.shell.upgrade()?;
        Some(shell.update(cx, f))
    }

    /// Search for what is typed in the query box, over what is typed in the Scope field.
    fn run_typed(&self, cx: &mut App) {
        let text = self.query_text(cx);
        let scope = self.scope_text(cx);
        let tab = self.tab;
        self.run(
            cx,
            "search.run",
            json!({ "tab": tab.0, "text": text, "scope": scope }),
        );
    }

    /// Save… : `search.save` for this Tab with the name typed and the query and Scope fields
    /// as typed, run or not.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.save_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let tab = self.tab;
        let text = self.query_text(cx);
        let scope = self.scope_text(cx);
        self.run(
            cx,
            "search.save",
            json!({ "tab": tab.0, "name": name, "text": text, "scope": scope }),
        );
        self.close_popup(window, cx);
    }

    fn opener(&mut self, popup: &Popup, cx: &mut Context<Self>) -> FocusHandle {
        self.openers
            .entry(popup.key())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    fn popup_item(&mut self, i: usize, cx: &mut Context<Self>) -> FocusHandle {
        while self.popup_items.len() <= i {
            self.popup_items.push(cx.focus_handle());
        }
        self.popup_items[i].clone()
    }

    /// Open drop-down `popup` (or close it when it is open), with the keyboard on its first
    /// item.
    pub fn toggle_popup(&mut self, popup: Popup, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.as_ref() == Some(&popup) {
            self.close_popup(window, cx);
            return;
        }
        let opener = self.opener(&popup, cx);
        if popup == Popup::Save {
            let typed = self.query_text(cx).trim().to_string();
            self.save_name.update(cx, |s, cx| {
                s.set_value(typed, window, cx);
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        } else {
            let first = self.popup_item(0, cx);
            window.focus(&first, cx);
        }
        self.popup = Some(popup);
        self.popup_opener = Some(opener);
        self.pressed_opener = None;
        cx.notify();
    }

    /// Close the drop-down; the keyboard goes back to what opened it if it was in it.
    pub fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup = None;
        let opener = self.popup_opener.take();
        let inside = self.popup_items.iter().any(|f| f.is_focused(window))
            || self.save_name.read(cx).focus_handle(cx).is_focused(window);
        if inside && let Some(opener) = opener {
            window.focus(&opener, cx);
        }
        cx.notify();
    }

    /// A key in the open drop-down: Esc closes it, Up and Down move between its items.
    fn popup_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.popup_len.min(self.popup_items.len());
        let at = self.popup_items[..n]
            .iter()
            .position(|f| f.is_focused(window));
        let next = match (ev.keystroke.key.as_str(), at) {
            ("escape", _) => {
                self.close_popup(window, cx);
                cx.stop_propagation();
                return;
            }
            _ if n == 0 => return,
            ("down", Some(i)) => (i + 1) % n,
            ("down", None) => 0,
            ("up", Some(i)) => (i + n - 1) % n,
            ("up", None) => n - 1,
            _ => return,
        };
        let item = self.popup_items[next].clone();
        window.focus(&item, cx);
        cx.stop_propagation();
    }

    /// The pointer went down outside the open drop-down: it closes, unless the press is on its
    /// own opener, which toggles it.
    fn popup_clicked_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.is_some() && self.pressed_opener.take() != self.popup {
            self.close_popup(window, cx);
        }
    }

    /// A drop-down's frame: it takes Esc, Up and Down, and closes on a press outside it.
    fn popup_frame(&self, menu: Stateful<Div>, cx: &mut Context<Self>) -> Observed {
        menu.occlude()
            .on_key_down(cx.listener(Self::popup_key_down))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.popup_clicked_away(window, cx);
            }))
            .test_support()
    }

    /// The control that opens `popup`, with it under the control while it is open.
    pub(crate) fn with_popup(
        &mut self,
        popup: Popup,
        opener: Button,
        menu: impl FnOnce(&mut Self, &Look, &mut Window, &mut Context<Self>) -> Stateful<Div>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let focus = self.opener(&popup, cx);
        let open = self.popup.as_ref() == Some(&popup);
        let p = popup.clone();
        let p2 = popup.clone();
        let opener = opener
            .track_focus(&focus)
            .aria_expanded(open)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.toggle_popup(p2.clone(), window, cx);
            }));
        // Under the control: the drop-down is laid out after it, so it starts at its bottom.
        let below = look.pt(space::XXS);
        let menu = open.then(|| {
            let m = menu(self, look, window, cx);
            let m = self.popup_frame(m, cx);
            deferred(
                anchored()
                    .position_mode(AnchoredPositionMode::Local)
                    .position(point(px(0.0), px(below)))
                    .snap_to_window()
                    .child(m),
            )
            .with_priority(1)
        });
        // A press on the opener of the open drop-down is seen in the capture phase, before
        // the drop-down's own press-outside listener (painted later, so run after this one)
        // closes it: the click then toggles it shut instead of opening it again.
        div()
            .relative()
            .flex_none()
            .capture_any_mouse_down(cx.listener(move |this, ev: &MouseDownEvent, _, _| {
                if ev.button == MouseButton::Left && this.popup.as_ref() == Some(&p) {
                    this.pressed_opener = Some(p.clone());
                }
            }))
            .child(opener)
            .children(menu)
    }

    /// The `i`th item of the open drop-down: a menu item that takes the keyboard.
    pub(crate) fn item(
        &mut self,
        i: usize,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        selected: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Button {
        let focus = self.popup_item(i, cx);
        components::menu_item(id, label, None, look)
            .track_focus(&focus)
            .aria_selected(selected)
            .when(selected, |b| b.bg(rgba(look.chrome.selection)))
    }

    /// The Session's state this frame needs, read once (and the chosen Bibles' outlines read
    /// ahead, as egui does while the Tab shows).
    fn seen(&self, look: &Look, cx: &mut App) -> Option<Seen> {
        let tab = self.tab;
        let shell = self.shell.upgrade()?;
        shell.update(cx, |shell, _| {
            let s = shell.session_mut();
            let st = s.search_tab(tab)?.clone();
            let recent = s.recent_searches(st.mode);
            let word_forms = s.search_word_forms();
            let bibles = st.bibles(&s.library);
            if st.mode == SearchMode::Bible {
                s.warm_bible_outlines(&bibles);
            }
            let abbrev = |id: &str| {
                s.library
                    .get(id)
                    .map_or_else(|| id.to_string(), |e| e.manifest.abbreviation.clone())
            };
            let chosen: Vec<(String, String)> =
                bibles.iter().map(|id| (id.clone(), abbrev(id))).collect();
            let others: Vec<(String, String)> = s
                .library
                .of_type(ResourceType::Bible)
                .filter(|e| !bibles.contains(&e.manifest.resource_id))
                .map(|e| {
                    (
                        e.manifest.resource_id.clone(),
                        format!("{} — {}", e.manifest.abbreviation, e.manifest.title),
                    )
                })
                .collect();
            let notebooks = if st.mode == SearchMode::Notes {
                s.notebooks()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|n| (n.id, n.name))
                    .collect()
            } else {
                Vec::new()
            };
            let saved = (s.saved_searches().iter())
                .map(|n| (n.name.clone(), n.search.summary(), n.search.clone()))
                .collect();
            let history = (s.search_history().iter())
                .map(|e| (e.search.summary(), e.search.clone()))
                .collect();
            let library = if st.mode == SearchMode::Library {
                library_scope_view(s, &st)
            } else {
                LibraryScopeView::default()
            };
            Some(Seen {
                recent,
                word_forms,
                chosen,
                others,
                notebooks,
                context: s.search_context(tab),
                saved,
                history,
                palette: crate::reading::palette_for(s, look),
                library,
                text: s.text,
                own_sizes: s.resource_text_sizes().clone(),
                scroll_speed: s.appearance.scroll_speed,
                st,
            })
        })
    }

    /// The query and Scope fields show what the engine last set (a search run from elsewhere
    /// replaces what is typed), and the query box the mode's hint.
    fn sync_fields(&mut self, st: &SearchTab, window: &mut Window, cx: &mut Context<Self>) {
        let engine_fields = (st.query.clone(), st.scope.clone(), st.restored);
        if self.seen.as_ref() != Some(&engine_fields) {
            self.query
                .update(cx, |s, cx| s.set_value(st.query.clone(), window, cx));
            self.scope
                .update(cx, |s, cx| s.set_value(st.scope.clone(), window, cx));
            self.seen = Some(engine_fields);
        }
        if self.hint_mode != Some(st.mode) {
            self.hint_mode = Some(st.mode);
            let hint = query_hint(st.mode);
            self.query
                .update(cx, |s, cx| s.set_placeholder(hint, window, cx));
        }
    }

    /// A key in the Tab, outside its fields and drop-downs: ↑/↓ move through the results and
    /// Enter (Ctrl/Cmd+Enter: in a new Tab) opens the one chosen; Page Up and Page Down scroll
    /// the list.
    fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.is_some() {
            return;
        }
        let on_list = self.results_focus.is_focused(window) || self.focus.is_focused(window);
        if !on_list {
            return;
        }
        let ks = &ev.keystroke;
        let m = ks.modifiers;
        let command = crate::workspace::command_held(&m);
        let plain = !m.control && !m.alt && !m.platform && !m.shift;
        let tab = self.tab;
        let Some((rows, selected, notes)) = self
            .with_shell(cx, |s, _| {
                let st = s.session().search_tab(tab)?;
                let notes = st.mode == SearchMode::Notes;
                let rows = if notes {
                    st.notes.as_ref().map_or(0, |n| n.hits.len())
                } else {
                    st.row_count()
                };
                Some((rows, st.selected, notes))
            })
            .flatten()
        else {
            return;
        };
        match ks.key.as_str() {
            "pagedown" | "pageup" if plain => {
                let h = f32::from(self.list.bounds.size.height) * crate::reading::PAGE_SHARE;
                self.list
                    .scroll_by(if ks.key == "pagedown" { h } else { -h });
                cx.stop_propagation();
                cx.notify();
            }
            "down" | "up" if plain && rows > 0 => {
                let select = if ks.key == "down" {
                    selected.map_or(0, |s| (s + 1).min(rows - 1))
                } else {
                    selected.map_or(0, |s| s.saturating_sub(1))
                };
                self.with_shell(cx, |s, _| {
                    if let Some(ws) = s.session_mut().workspace.tab_mut(tab) {
                        ws.search.selected = Some(select);
                    }
                });
                self.list.reveal(select);
                cx.stop_propagation();
                cx.notify();
            }
            "enter" if (plain || (command && !m.shift && !m.alt)) && rows > 0 => {
                if let Some(row) = selected {
                    self.open(row, 0, command, notes, cx);
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }

    /// Open result `row`'s hit `hit`: its Verse or paragraph (the Search Tab's Link set goes
    /// there, else a Tab of its Resource), or a Note in the Notes Tool (`split`: its text in a
    /// new Tab).
    pub(crate) fn open(&self, row: usize, hit: usize, split: bool, notes: bool, cx: &mut App) {
        let tab = self.tab;
        self.with_shell(cx, |s, cx| {
            if notes {
                let id = s
                    .session()
                    .search_tab(tab)
                    .and_then(|st| st.notes.as_ref()?.hits.get(row).map(|h| h.id.clone()));
                let Some(id) = id else {
                    return;
                };
                let ws = &mut s.session_mut().workspace;
                ws.user_focused(tab);
                if let Some(st) = ws.tab_mut(tab) {
                    st.search.selected = Some(row);
                }
                if split {
                    s.run_in(cx, "notes.follow", &json!({ "id": id, "split": true }));
                } else {
                    s.run_in(cx, "notes.open", &json!({ "id": id }));
                }
                return;
            }
            // The Resource of the hit clicked is the one the Tab's Text size controls change
            // (#292).
            let resource = s
                .session()
                .search_tab(tab)
                .and_then(|st| hit_resource(st, row, hit));
            let ws = &mut s.session_mut().workspace;
            if let Some(resource) = resource {
                ws.clicked_into(tab, &resource);
            }
            ws.user_focused(tab);
            s.run_in(
                cx,
                "search.open",
                &json!({ "tab": tab.0, "row": row, "hit": hit, "split": split }),
            );
        });
    }

    /// A click in the results list: the hit under the pointer opens (Ctrl/Cmd: in a new Tab).
    fn list_clicked(&mut self, ev: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ClickEvent::Mouse(m) = ev else {
            return;
        };
        window.focus(&self.results_focus, cx);
        if self.list.dragging {
            return;
        }
        let split = crate::workspace::command_held(&m.up.modifiers);
        let notes = self
            .with_shell(cx, |s, _| {
                s.session()
                    .search_tab(self.tab)
                    .is_some_and(|st| st.mode == SearchMode::Notes)
            })
            .unwrap_or(false);
        if let Some((row, hit)) = self.list.hit_at(m.up.position) {
            self.open(row, hit, split, notes, cx);
        }
    }

    /// A right-click in the results list: the menu of the Bible hit under the pointer (else
    /// of its row's first hit), with its Verse (the egui `search_menu`). Library and Notes
    /// rows and the blank space below the rows have none.
    fn list_right_clicked(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.results_focus, cx);
        let Some(at) = self.list.hit_at(ev.position) else {
            return;
        };
        let (tab, focus) = (self.tab, self.results_focus.clone());
        self.with_shell(cx, |s, cx| {
            s.open_search_menu(tab, at, ev.position, focus, cx);
        });
    }

    fn header_row(&mut self, seen: &Seen, look: &Look, cx: &mut Context<Self>) -> Div {
        let st = &seen.st;
        let tab = self.tab;
        let bible = st.mode == SearchMode::Bible;
        let mut modes = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::XS)));
        for m in SearchMode::ALL {
            let on = st.mode == m;
            modes = modes.child(
                selectable(
                    ElementId::Name(format!("search-mode-{}", m.id()).into()),
                    m.label(),
                    on,
                    look,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !on {
                        this.run(cx, "search.mode", json!({ "tab": tab.0, "value": m.id() }));
                    }
                })),
            );
        }
        if bible {
            modes = modes.child(div().w(px(look.pt(space::L)))).child(
                selectable("search-morphology", "Morphology…", self.morph_open, look)
                    .with_tip("Choose grammar in plain English: @verb aorist")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.morph_open = !this.morph_open;
                        cx.notify();
                    })),
            );
        }
        let sidebar = self.sidebar_shown();
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(look.pt(space::S)))
            .child(modes)
            .child(
                selectable("search-sidebar-toggle", "Saved & history", sidebar, look)
                    .with_tip("Saved searches and the Search history")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sidebar = Some(!sidebar);
                        cx.notify();
                    })),
            )
    }

    fn query_row(
        &mut self,
        seen: &Seen,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let st = &seen.st;
        let tab = self.tab;
        let field = components::text_field_filling(
            ("search-query", tab.0),
            &self.query,
            QUERY_LABEL,
            look,
            window,
            cx,
        );
        let recent = seen.recent.clone();
        let recent_menu = self.with_popup(
            Popup::Recent,
            components::button(("search-recent", tab.0), "Recent", look),
            move |this, look, _, cx| {
                let mut m = components::menu("Recent searches", look);
                this.popup_len = recent.len();
                if recent.is_empty() {
                    m = m.child(hint_line("No recent searches", look));
                }
                for (i, q) in recent.iter().enumerate() {
                    let q2 = q.clone();
                    m = m.child(
                        this.item(i, ("search-recent-item", i), q.clone(), false, look, cx)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_popup(window, cx);
                                this.run(cx, "search.run", json!({ "tab": tab.0, "text": q2 }));
                            })),
                    );
                }
                m
            },
            look,
            window,
            cx,
        );
        let typed = !self.query_text(cx).trim().is_empty();
        let save = self.with_popup(
            Popup::Save,
            components::button(("search-save", tab.0), "Save…", look)
                .disabled(!typed)
                .with_tip(if typed {
                    "Keep this search, with its mode and Search scope, by name"
                } else {
                    "Type a search to save it"
                }),
            |this, look, window, cx| {
                this.popup_len = 0;
                let field = components::text_field(
                    ("search-save-name", this.tab.0),
                    &this.save_name,
                    SAVE_NAME_LABEL,
                    look,
                    window,
                    cx,
                );
                let named = !this.save_name.read(cx).value().trim().is_empty();
                components::popover_frame("Save search", look)
                    .child(
                        div()
                            .text_size(px(look.pt(text::SMALL)))
                            .child("Save this search as"),
                    )
                    .child(field)
                    .child(
                        components::button(("search-save-confirm", this.tab.0), "Save", look)
                            .disabled(!named)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    )
            },
            look,
            window,
            cx,
        );
        let word_forms = (st.mode != SearchMode::Notes).then(|| {
            components::toggle(
                ("search-word-forms", tab.0),
                seen.word_forms,
                WORD_FORMS,
                look,
                {
                    let r = self.runner();
                    move |on: bool, _: &ClickEvent, _: &mut Window, cx: &mut App| {
                        r.run(
                            cx,
                            "search.word_forms",
                            json!({ "tab": tab.0, "value": on }),
                        );
                    }
                },
            )
            .tooltip(|_, cx| {
                components::tip_view(
                    "Also find other forms of English words: love finds loved, loving and \
                     loveth. \"Quoted\" words stay exact.",
                    cx,
                )
            })
        });
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(look.pt(size::FIELD_NARROW)))
                    .child(field),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(
                        components::button(("search-run", tab.0), "Search", look)
                            .on_click(cx.listener(|this, _, _, cx| this.run_typed(cx))),
                    )
                    .child(recent_menu)
                    .child(save)
                    .children(word_forms),
            )
    }
}

/// A button that shows whether it is the one chosen (the egui `selectable_label`).
pub fn selectable(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    components::button(id, label, look)
        .selected(on)
        .aria_selected(on)
        .when(on, |b| {
            b.bg(rgba(ch.selection)).border_color(rgba(ch.selection))
        })
        .when(!on, |b| {
            b.bg(rgba(ch.surface)).border_color(rgba(ch.surface))
        })
}

/// A line of chrome text with an accessible name, findable in headless tests.
pub fn labelled(
    id: impl Into<ElementId>,
    role: Role,
    text_: impl Into<SharedString>,
    size_: f32,
    color: Hsla,
    look: &Look,
) -> Observed {
    let t: SharedString = text_.into();
    div()
        .id(id)
        .role(role)
        .aria_label(t.clone())
        .text_size(px(look.pt(size_)))
        .text_color(color)
        .child(t)
        .test_support()
}

/// The folder the Analysis CSV's save dialog starts in: the user's home folder, `USERPROFILE`
/// on Windows (where `HOME` is usually unset), else `HOME`; `var` reads the environment.
pub(crate) fn export_folder(
    windows: bool,
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> std::path::PathBuf {
    let home = if windows {
        var("USERPROFILE").or_else(|| var("HOME"))
    } else {
        var("HOME")
    };
    home.map(std::path::PathBuf::from).unwrap_or_default()
}

/// The Resource (id) of hit `hit` of result row `row`: a Bible row's Bible, a Library row's
/// Resource.
fn hit_resource(st: &SearchTab, row: usize, hit: usize) -> Option<String> {
    match (&st.results, &st.library_results) {
        (Some(r), _) => {
            let h = r.rows.get(row)?.hits.get(hit)?;
            Some(r.bibles.get(h.bible)?.id.clone())
        }
        (None, Some(r)) => Some(r.group_of(row)?.id.clone()),
        (None, None) => None,
    }
}

/// Library mode's Search scope as the picker shows it: a chip for each Resource type,
/// Collection and single Resource searched, and the picker's choices.
fn library_scope_view(s: &obs_engine::Session, st: &SearchTab) -> LibraryScopeView {
    let library = &s.library;
    let scope = &st.library;
    let mut out = LibraryScopeView::default();
    for ty in &scope.types {
        if library.of_type(*ty).next().is_none() {
            continue;
        }
        out.chips.push((
            type_plural(*ty).to_string(),
            "search.resource_type",
            json!({ "value": type_id(*ty) }),
            "Do not search these",
        ));
    }
    for name in &scope.collections {
        out.chips.push((
            format!("Collection: {name}"),
            "search.collection",
            json!({ "name": name }),
            "Do not search this Collection",
        ));
    }
    for id in &scope.resources {
        let Some(e) = library.get(id) else {
            continue;
        };
        out.chips.push((
            e.manifest.abbreviation.clone(),
            "search.resource",
            json!({ "id": id }),
            "Do not search this Resource",
        ));
    }
    for c in library.collections() {
        let tip = if c.rules.is_empty() {
            "Chosen by hand".to_string()
        } else {
            obs_engine::rules_text(&c.rules)
        };
        out.collections
            .push((c.name.clone(), scope.collections.contains(&c.name), tip));
    }
    for ty in LIBRARY_TYPES {
        let entries: Vec<(String, String, bool)> = library
            .of_type(ty)
            .map(|e| {
                let id = e.manifest.resource_id.clone();
                let on = scope.includes(library, &id);
                (
                    id,
                    format!("{} — {}", e.manifest.abbreviation, e.manifest.title),
                    on,
                )
            })
            .collect();
        if entries.is_empty() {
            continue;
        }
        out.types.push((ty, scope.types.contains(&ty), entries));
    }
    out
}

impl SearchTool {
    /// An inline error under its field.
    fn error_line(
        &self,
        error: Option<&InlineError>,
        field: ErrorField,
        typed: &str,
        look: &Look,
    ) -> Option<Observed> {
        let e = error.filter(|e| e.field == field)?;
        let message = inline_error_text(e, typed);
        Some(labelled(
            ("search-error", self.tab.0),
            Role::Alert,
            message,
            text::SMALL,
            rgba(look.chrome.warn).into(),
            look,
        ))
    }

    /// The Morphology chooser (#145): a menu of plain-English values for each kind of grammar,
    /// the query text they make, and buttons to add it to the query (and search).
    fn morphology_chooser(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = self.tab;
        let ch = look.chrome;
        let mut grid = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap_x(px(look.pt(space::S)))
            .gap_y(px(look.pt(space::XS)));
        for category in MorphCategory::ALL {
            let current = self.morph.get(category);
            let shown = current.unwrap_or("Any");
            let opener = components::button(
                ElementId::Name(format!("search-morph-{}-{category:?}", tab.0).into()),
                shown,
                look,
            )
            .accessibility_label(format!("{}: {shown}", category.label()))
            .w(px(look.pt(size::FIELD_NARROW)));
            let menu = self.with_popup(
                Popup::Morphology(category),
                opener,
                move |this, look, _, cx| {
                    let current = this.morph.get(category);
                    let values = category.values();
                    this.popup_len = values.len() + 1;
                    let mut m = components::menu(category.label(), look)
                        .max_h(px(look.pt(size::LIST_TALL)))
                        .overflow_y_scroll();
                    m = m.child(
                        this.item(
                            0,
                            ("search-morph-any", 0usize),
                            "Any",
                            current.is_none(),
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.morph.set(category, None);
                                this.close_popup(window, cx);
                            },
                        )),
                    );
                    for (i, &value) in values.iter().enumerate() {
                        m = m.child(
                            this.item(
                                i + 1,
                                ElementId::Name(format!("search-morph-value-{value}").into()),
                                value,
                                current == Some(value),
                                look,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.morph.set(category, Some(value));
                                    this.close_popup(window, cx);
                                },
                            )),
                        );
                    }
                    m
                },
                look,
                window,
                cx,
            );
            grid = grid.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(
                        div()
                            .min_w(px(look.pt(size::LABEL_COLUMN)))
                            .text_size(px(look.pt(text::SMALL)))
                            .text_color(rgba(ch.muted))
                            .child(category.label()),
                    )
                    .child(menu),
            );
        }
        let query = self.morph.query_text();
        let chosen = !query.is_empty();
        let line = if chosen {
            labelled(
                ("search-morph-text", tab.0),
                Role::Label,
                query,
                text::MONO,
                rgba(ch.ink).into(),
                look,
            )
            .font_family("monospace")
        } else {
            labelled(
                ("search-morph-text", tab.0),
                Role::Label,
                "Choose a part of speech, tense, case …",
                text::BODY,
                rgba(ch.muted).into(),
                look,
            )
        };
        div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::S)))
            .p(px(look.pt(inset::CARD.0)))
            .rounded(px(look.pt(radius::M)))
            .border(px(stroke::HAIR))
            .border_color(rgba(ch.rule))
            .bg(rgba(ch.field))
            .child(
                div()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.muted))
                    .child("Morphology: one word with all of these"),
            )
            .child(grid)
            .child(line)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(look.pt(space::S)))
                    .child(
                        components::button(("search-morph-add", tab.0), "Add to query", look)
                            .disabled(!chosen)
                            .with_tip("Describes the Strong's number or Lemma typed just before it")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_morphology(false, window, cx);
                            })),
                    )
                    .child(
                        components::button(("search-morph-search", tab.0), "Add and search", look)
                            .disabled(!chosen)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_morphology(true, window, cx);
                            })),
                    )
                    .child(
                        components::button(("search-morph-clear", tab.0), "Clear", look)
                            .disabled(!chosen)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.morph = MorphCriteria::default();
                                cx.notify();
                            })),
                    ),
            )
    }

    /// The chooser's `@…` added to the query box (and searched).
    fn add_morphology(&mut self, and_search: bool, window: &mut Window, cx: &mut Context<Self>) {
        let query = with_morphology(&self.query_text(cx), &self.morph.query_text());
        self.query
            .update(cx, |s, cx| s.set_value(query, window, cx));
        if and_search {
            self.run_typed(cx);
        }
        cx.notify();
    }

    /// The Scope field and its presets (Bible and Notes modes).
    fn scope_row(
        &mut self,
        seen: &Seen,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = self.tab;
        let presets = scope_presets(seen.context);
        let field = div()
            .w(px(look.pt(size::SIDE_LIST)))
            .child(components::text_field_filling(
                ("search-scope", tab.0),
                &self.scope,
                SCOPE_LABEL,
                look,
                window,
                cx,
            ));
        let menu = self.with_popup(
            Popup::ScopePresets,
            components::icon_button(
                ("search-scope-presets", tab.0),
                Icon::ChevronDown,
                "Scope presets",
                look,
            ),
            move |this, look, _, cx| {
                let mut m = components::menu("Scope presets", look);
                this.popup_len = presets.len();
                for (i, p) in presets.iter().enumerate() {
                    let value = p.value.clone();
                    m = m.child(
                        this.item(
                            i,
                            ("search-scope-preset", i),
                            p.label.clone(),
                            false,
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.close_popup(window, cx);
                                this.run(
                                    cx,
                                    "search.scope",
                                    json!({ "tab": tab.0, "value": value }),
                                );
                            },
                        )),
                    );
                }
                m
            },
            look,
            window,
            cx,
        );
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(hint_label("Scope", look))
            .child(field)
            .child(menu)
    }

    /// The Bibles searched, each with ×, and + Bible.
    fn bibles_row(
        &mut self,
        seen: &Seen,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = self.tab;
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .child(hint_label("Bibles", look));
        for (id, abbreviation) in &seen.chosen {
            let me = self.runner();
            let id = id.clone();
            row = row.child(components::chip(
                ElementId::Name(format!("search-bible-{id}").into()),
                abbreviation.clone(),
                look,
                Some(Box::new(move |_, _, cx| {
                    me.run(cx, "search.bible", json!({ "tab": tab.0, "id": id }));
                })),
            ));
        }
        let others = seen.others.clone();
        let add = self.with_popup(
            Popup::AddBible,
            components::button(("search-add-bible", tab.0), "+ Bible", look),
            move |this, look, _, cx| {
                let mut m = components::menu("Add a Bible", look);
                this.popup_len = others.len();
                if others.is_empty() {
                    m = m.child(hint_line("Every Bible is searched", look));
                }
                for (i, (id, label)) in others.iter().enumerate() {
                    let id = id.clone();
                    m = m.child(
                        this.item(
                            i,
                            ElementId::Name(format!("search-add-{id}").into()),
                            label.clone(),
                            false,
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.close_popup(window, cx);
                                this.run(cx, "search.bible", json!({ "tab": tab.0, "id": id }));
                            },
                        )),
                    );
                }
                m
            },
            look,
            window,
            cx,
        );
        row.child(add)
    }

    /// Notes mode's Notebook filter.
    fn notebook_row(
        &mut self,
        seen: &Seen,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = self.tab;
        let st = &seen.st;
        let current = st
            .notebook
            .as_ref()
            .and_then(|id| seen.notebooks.iter().find(|(n, _)| n == id))
            .map_or("All Notebooks".to_string(), |(_, name)| name.clone());
        let notebooks = seen.notebooks.clone();
        let chosen = st.notebook.clone();
        let menu = self.with_popup(
            Popup::Notebook,
            components::button(("search-notebook", tab.0), current.clone(), look)
                .accessibility_label(format!("Notebook: {current}")),
            move |this, look, _, cx| {
                let mut m = components::menu("Notebooks", look);
                this.popup_len = notebooks.len() + 1;
                m = m.child(
                    this.item(
                        0,
                        ("search-notebook-all", tab.0),
                        "All Notebooks",
                        chosen.is_none(),
                        look,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_popup(window, cx);
                        this.run(
                            cx,
                            "search.notebook",
                            json!({ "tab": tab.0, "value": "all" }),
                        );
                    })),
                );
                for (i, (id, name)) in notebooks.iter().enumerate() {
                    let on = chosen.as_ref() == Some(id);
                    let id = id.clone();
                    m = m.child(
                        this.item(
                            i + 1,
                            ElementId::Name(format!("search-notebook-{id}").into()),
                            name.clone(),
                            on,
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.close_popup(window, cx);
                                this.run(
                                    cx,
                                    "search.notebook",
                                    json!({ "tab": tab.0, "value": id }),
                                );
                            },
                        )),
                    );
                }
                m
            },
            look,
            window,
            cx,
        );
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(hint_label("Notebook", look))
            .child(menu)
    }

    /// Library mode's Search scope: a chip for each Resource type and single Resource
    /// searched (× leaves it out), and a menu of switches by type and Resource.
    fn resource_picker(
        &mut self,
        seen: &Seen,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = self.tab;
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .child(hint_label("Resources", look));
        for (k, (label, command, params, _tip)) in seen.library.chips.iter().enumerate() {
            let me = self.runner();
            let command = *command;
            let mut params = params.clone();
            params["tab"] = json!(tab.0);
            row = row.child(components::chip(
                ElementId::NamedInteger("search-resource-chip".into(), k as u64),
                label.clone(),
                look,
                Some(Box::new(move |_, _, cx| {
                    me.run(cx, command, params.clone())
                })),
            ));
        }
        let collections = seen.library.collections.clone();
        let types = seen.library.types.clone();
        let picker = self.with_popup(
            Popup::ChooseResources,
            components::button(("search-choose", tab.0), "Choose…", look)
                .with_tip("Choose Resource types, Collections or single Resources to search"),
            move |this, look, _, cx| {
                let mut m = components::menu("Choose Resources", look)
                    .max_h(px(look.pt(size::LIST_TALL)))
                    .overflow_y_scroll();
                let mut i = 0usize;
                let ch = look.chrome;
                // Collections (#153): chosen while every type is searched, one narrows the
                // search to just it.
                if !collections.is_empty() {
                    m = m.child(hint_label("Collections", look));
                    for (name, on, tip) in &collections {
                        let focus = this.popup_item(i, cx);
                        i += 1;
                        let name2 = name.clone();
                        m = m.child(
                            components::toggle(
                                ElementId::Name(format!("search-collection-{name}").into()),
                                *on,
                                name.clone(),
                                look,
                                {
                                    let r = this.runner();
                                    move |_: bool, _: &ClickEvent, _: &mut Window, cx: &mut App| {
                                        r.run(
                                            cx,
                                            "search.collection",
                                            json!({ "tab": tab.0, "name": name2 }),
                                        );
                                    }
                                },
                            )
                            .track_focus(&focus)
                            .tooltip({
                                let tip = SharedString::from(tip.clone());
                                move |_, cx| components::tip_view(tip.clone(), cx)
                            }),
                        );
                    }
                    m = m.child(div().h(px(stroke::HAIR)).bg(rgba(ch.rule)));
                }
                if types.is_empty() {
                    m = m.child(hint_line(
                        "No Commentaries, Lexicons or Dictionaries in the library",
                        look,
                    ));
                }
                for (ty, all, entries) in &types {
                    let focus = this.popup_item(i, cx);
                    i += 1;
                    let value = type_id(*ty);
                    m = m.child(
                        components::toggle(
                            ElementId::Name(format!("search-type-{value}").into()),
                            *all,
                            format!("All {}", type_plural(*ty)),
                            look,
                            {
                                let r = this.runner();
                                move |_: bool, _: &ClickEvent, _: &mut Window, cx: &mut App| {
                                    r.run(
                                        cx,
                                        "search.resource_type",
                                        json!({ "tab": tab.0, "value": value }),
                                    );
                                }
                            },
                        )
                        .track_focus(&focus),
                    );
                    for (id, label, on) in entries {
                        let focus = this.popup_item(i, cx);
                        i += 1;
                        let id2 = id.clone();
                        m = m.child(
                            div().pl(px(look.pt(space::L))).child(
                                components::toggle(
                                    ElementId::Name(format!("search-resource-{id}").into()),
                                    *on,
                                    label.clone(),
                                    look,
                                    {
                                        let r = this.runner();
                                        move |_: bool,
                                              _: &ClickEvent,
                                              _: &mut Window,
                                              cx: &mut App| {
                                            r.run(
                                                cx,
                                                "search.resource",
                                                json!({ "tab": tab.0, "id": id2 }),
                                            );
                                        }
                                    },
                                )
                                .track_focus(&focus),
                            ),
                        );
                    }
                }
                this.popup_len = i;
                m
            },
            look,
            window,
            cx,
        );
        row.child(picker)
    }
}

/// Runs engine commands in the Shell from a control's callback (a chip's ×).
#[derive(Clone)]
pub(crate) struct Runner {
    shell: WeakEntity<Shell>,
}

impl Runner {
    pub(crate) fn run(&self, cx: &mut App, id: &'static str, params: Value) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    s.run_in(cx, id, &params);
                });
            }
        });
    }
}

/// A line of secondary text with an accessible name (an empty list's hint).
pub fn hint_line(text_: &'static str, look: &Look) -> Observed {
    labelled(
        ElementId::Name(format!("search-hint-{text_}").into()),
        Role::Label,
        text_,
        text::SMALL,
        rgba(look.chrome.muted).into(),
        look,
    )
}

/// A small muted label before a row of controls ("Scope", "Bibles").
pub fn hint_label(text_: &'static str, look: &Look) -> Div {
    div()
        .text_size(px(look.pt(text::SMALL)))
        .text_color(rgba(look.chrome.muted))
        .child(text_)
}

impl SearchTool {
    /// A band of the results area (the egui `band_frame`).
    fn band(look: &Look) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XXS)))
            .px(px(look.pt(inset::BAND.0)))
            .py(px(look.pt(inset::BAND.1)))
    }

    /// The results area while there are no results to show (#223): the search failed (a plain
    /// message, Retry, and the error behind Details), is running, or has not been run (what to
    /// search for, and an example). A failure is shown over older results too. `None` when
    /// there are results and no failure.
    fn results_state(
        &mut self,
        st: &SearchTab,
        any: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Option<(Div, bool)> {
        let tab = self.tab;
        let failed = st
            .error
            .as_ref()
            .filter(|e| e.field == ErrorField::Search && !st.running);
        if any && failed.is_none() {
            return None;
        }
        let mut band = Self::band(look).pt(px(look.pt(space::M)));
        if let Some(e) = failed {
            let (text, scope) = (st.query.clone(), st.scope.clone());
            let details = self.error_details;
            band = band
                .child(
                    components::error_state("The search could not be run.", "", look)
                        .test_support(),
                )
                .when(details, |b| {
                    b.child(labelled(
                        ("search-error-details", tab.0),
                        Role::Label,
                        e.message.clone(),
                        text::CAPTION,
                        rgba(look.chrome.muted).into(),
                        look,
                    ))
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(look.pt(space::S)))
                        .child(
                            components::button(
                                ("search-retry", tab.0),
                                crate::workspace::RETRY,
                                look,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.run(
                                        cx,
                                        "search.run",
                                        json!({ "tab": tab.0, "text": text, "scope": scope }),
                                    );
                                },
                            )),
                        )
                        .child(
                            components::button(
                                ("search-details", tab.0),
                                if details {
                                    crate::workspace::HIDE_DETAILS
                                } else {
                                    crate::workspace::DETAILS
                                },
                                look,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.error_details = !this.error_details;
                                cx.notify();
                            })),
                        ),
                );
        } else if st.running {
            band = band.child(components::loading_state("Searching…", None, look).test_support());
        } else {
            let (message, example) = match st.mode {
                SearchMode::Bible => (
                    "Search the Bibles in your library for words, “a phrase”, a Strong's \
                     number (strong:G26) or grammar (@verb aorist), then press Enter.",
                    "love",
                ),
                SearchMode::Library => (
                    "Search your Commentaries, Lexicons and Dictionaries for words or \
                     “a phrase”, then press Enter.",
                    "grace",
                ),
                SearchMode::Notes => ("Search the text of your Notes, then press Enter.", "prayer"),
            };
            band = band.child(components::empty_state(
                message,
                components::button(
                    ("search-example", tab.0),
                    format!("Search for “{example}”"),
                    look,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.run(cx, "search.run", json!({ "tab": tab.0, "text": example }));
                })),
                look,
            ));
        }
        Some((band, !any))
    }

    /// A search that matched nothing: say so, and offer to edit the query (#223).
    fn no_matches(&self, message: String, look: &Look, cx: &mut Context<Self>) -> Div {
        Self::band(look)
            .pt(px(look.pt(space::M)))
            .child(components::empty_state(
                message,
                components::button(("search-edit", self.tab.0), "Edit the search", look).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.focus_query = true;
                        cx.notify();
                    }),
                ),
                look,
            ))
    }

    /// The results list over `shown`, with the keyboard, the wheel, the thumb and clicks.
    fn list_element(
        &mut self,
        shown: Shown,
        seen: &Seen,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Observed {
        self.list_drawn = true;
        let speed = seen.scroll_speed;
        let tool = cx.entity();
        div()
            .id(("search-results", self.tab.0))
            .role(Role::List)
            .aria_label(RESULTS_LABEL)
            .test_support()
            .track_focus(&self.results_focus)
            .flex_1()
            .min_h(px(0.0))
            .overflow_hidden()
            .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                if crate::workspace::command_held(&ev.modifiers) {
                    return;
                }
                let dy = match ev.delta {
                    ScrollDelta::Pixels(d) => -f32::from(d.y),
                    ScrollDelta::Lines(d) => -d.y * crate::reading::LINE_STEP,
                };
                if dy != 0.0 {
                    this.list.scroll_by(dy * speed);
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    window.focus(&this.results_focus, cx);
                    let track = this.list.track();
                    let in_track =
                        f32::from(ev.position.x) >= f32::from(track.origin.x) - space::XS;
                    this.list.dragging = in_track;
                    if in_track {
                        this.list.drag_to(ev.position.y);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(MouseButton::Right, cx.listener(Self::list_right_clicked))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.list.dragging = false;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.list.dragging {
                        this.list.dragging = false;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|_, _: &MouseMoveEvent, _, cx| cx.notify()))
            .on_click(cx.listener(Self::list_clicked))
            .child(ResultsElement {
                tool,
                shell: self.shell.clone(),
                tab: self.tab,
                selected: seen.st.selected,
                shown,
                palette: seen.palette,
                look: look.clone(),
            })
    }

    /// The summary line, notices about Resources not searched, and the results: in Bible mode,
    /// in the chosen results view (#146).
    fn search_results(
        &mut self,
        seen: &Seen,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let st = &seen.st;
        let tab = self.tab;
        let ch = look.chrome;
        let mut out: Vec<AnyElement> = Vec::new();
        let any = st.results.is_some() || st.library_results.is_some();
        if let Some((band, done)) = self.results_state(st, any, look, cx) {
            out.push(band.into_any_element());
            if done {
                return out;
            }
        }
        // The Grid, Chart and Analysis count every result; the Verse list may be filtered.
        let shown = match st.view {
            ResultsView::Verses => st.results.as_ref(),
            _ => st.all_results(),
        };
        let summary = match (shown, &st.library_results) {
            (Some(r), _) => Some((r.summary(), &r.indexing, &r.stale, &r.failed)),
            (None, Some(r)) => Some((r.summary(), &r.indexing, &r.stale, &r.failed)),
            (None, None) => None,
        };
        if let Some((summary, indexing, stale, failed)) = summary {
            let mut band = Self::band(look).child(
                labelled(
                    ("search-summary", tab.0),
                    Role::Status,
                    summary,
                    text::BODY,
                    rgba(ch.ink).into(),
                    look,
                )
                .font_weight(gpui_kit::FontWeight::SEMIBOLD),
            );
            for (k, name) in indexing.iter().enumerate() {
                band = band.child(labelled(
                    ("search-indexing", k),
                    Role::Label,
                    format!("Indexing {name}… searched when ready"),
                    text::SMALL,
                    rgba(ch.muted).into(),
                    look,
                ));
            }
            for (k, name) in stale.iter().enumerate() {
                band = band.child(labelled(
                    ("search-stale", k),
                    Role::Label,
                    format!("{name}: searched through its older index while it is rebuilt"),
                    text::SMALL,
                    rgba(ch.muted).into(),
                    look,
                ));
            }
            // A line of the summary: the plain message, the error itself on hover (#223).
            for (k, (name, why)) in failed.iter().enumerate() {
                let why = SharedString::from(why.clone());
                band = band.child(
                    labelled(
                        ("search-failed", k),
                        Role::Label,
                        format!("{name} could not be searched."),
                        text::SMALL,
                        rgba(ch.warn).into(),
                        look,
                    )
                    .tooltip(move |_, cx| components::tip_view(why.clone(), cx)),
                );
            }
            if st.all_results().is_some() {
                band = band.child(self.results_view_switch(st, look, cx));
            }
            out.push(band.into_any_element());
        }
        if st.all_results().is_some() {
            if st.view != ResultsView::Verses {
                self.list.drain();
            }
            match st.view {
                ResultsView::Verses => {}
                ResultsView::Grid => {
                    out.push(self.results_grid(st, look, cx).into_any_element());
                    return out;
                }
                ResultsView::Chart => {
                    out.extend(self.results_chart(st, look, window, cx));
                    return out;
                }
                ResultsView::Analysis => {
                    out.extend(self.results_analysis(st, seen.palette, look, cx));
                    return out;
                }
            }
        }
        if st.row_count() == 0 {
            // Bibles still being indexed are searched when ready: loading, not empty.
            let indexing = match (&st.results, &st.library_results) {
                (Some(r), _) => r.indexing.clone(),
                (None, Some(r)) => r.indexing.clone(),
                (None, None) => Vec::new(),
            };
            if !indexing.is_empty() {
                let what = format!("Indexing {}…", indexing.join(", "));
                out.push(
                    Self::band(look)
                        .pt(px(look.pt(space::M)))
                        .child(components::loading_state(what, None, look).test_support())
                        .into_any_element(),
                );
                return out;
            }
            let message = match (&st.results, st.query.trim()) {
                (Some(_), q) => format!("No verses match “{q}”."),
                (None, q) => format!("No paragraphs match “{q}”."),
            };
            out.push(self.no_matches(message, look, cx).into_any_element());
            return out;
        }
        let shown = Shown::Search(Arc::new(st.clone()));
        out.push(self.list_element(shown, seen, look, cx).into_any_element());
        out
    }

    /// Notes mode's results (#16 rule 13): newest change first, each row the Note's anchor
    /// reference, its Notebook and a snippet with the hits marked. A click opens the Note in
    /// the Notes Tool; Ctrl/Cmd-click goes to its text in a new Tab.
    fn notes_results(
        &mut self,
        seen: &Seen,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let st = &seen.st;
        let mut out: Vec<AnyElement> = Vec::new();
        if let Some((band, done)) = self.results_state(st, st.notes.is_some(), look, cx) {
            out.push(band.into_any_element());
            if done {
                return out;
            }
        }
        let Some(results) = st.notes.clone() else {
            return out;
        };
        // Export… the Notes found (#154): Markdown, HTML, or Print / Save as PDF.
        let tab = self.tab;
        let any = !results.hits.is_empty();
        let export = self.with_popup(
            Popup::Export,
            components::button(("search-notes-export", tab.0), crate::notes::EXPORT, look)
                .disabled(!any)
                .when(!any, |b| b.opacity(0.4))
                .with_tip(crate::notes::EXPORT_HINT),
            move |this, look, _, cx| {
                let mut m = components::menu(crate::notes::EXPORT, look);
                this.popup_len = crate::notes::EXPORT_ITEMS.len();
                for (i, (format, label)) in crate::notes::EXPORT_ITEMS.into_iter().enumerate() {
                    m = m.child(
                        this.item(i, ("search-notes-export-item", i), label, false, look, cx)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_popup(window, cx);
                                let shell = this.shell.clone();
                                cx.defer(move |cx| {
                                    if let Some(shell) = shell.upgrade() {
                                        shell.update(cx, |s, cx| {
                                            s.export_or_print_later(
                                                json!({ "tab": tab.0 }),
                                                format,
                                                cx,
                                            );
                                        });
                                    }
                                });
                            })),
                    );
                }
                m
            },
            look,
            window,
            cx,
        );
        out.push(
            Self::band(look)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(look.pt(space::S)))
                        .child(
                            labelled(
                                ("search-summary", self.tab.0),
                                Role::Status,
                                results.summary(),
                                text::BODY,
                                rgba(look.chrome.ink).into(),
                                look,
                            )
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                        )
                        .child(div().flex_1())
                        .child(export),
                )
                .into_any_element(),
        );
        if results.hits.is_empty() {
            let message = format!("No Notes match “{}”.", st.query.trim());
            out.push(self.no_matches(message, look, cx).into_any_element());
            return out;
        }
        out.push(
            self.list_element(Shown::Notes(Arc::new(st.clone())), seen, look, cx)
                .into_any_element(),
        );
        out
    }

    /// The sidebar (#179): the Saved searches by name, and the Search history, newest first.
    /// A click runs one in this Tab with its mode and Search scope as kept (Ctrl/Cmd-click: in
    /// a new split); a Saved search's right-click menu runs it in a new split or deletes it,
    /// and Clear (after a confirm) empties the history.
    fn sidebar_panel(
        &mut self,
        seen: &Seen,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let tab = self.tab;
        let ch = look.chrome;
        let shell = self.shell.clone();
        let mut col = div().flex().flex_col().gap(px(look.pt(space::XXS)));
        col = col.child(sidebar_heading("Saved searches", look));
        if seen.saved.is_empty() {
            col = col.child(hint_line(
                "None yet. Save… beside Search keeps a search by name.",
                look,
            ));
        }
        for (k, (name, summary, search)) in seen.saved.iter().enumerate() {
            let name2 = name.clone();
            let tip = scope_tip(
                &shell,
                Some(summary.clone()),
                search.clone(),
                "Run (Ctrl/Cmd-click: in a new split)",
            );
            let row = sidebar_row(("search-saved", k), name.clone(), look)
                .tooltip(move |_, cx| components::tip_view(tip(cx), cx))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    let split = crate::workspace::command_held(&ev.modifiers());
                    this.run(
                        cx,
                        "search.open_saved",
                        json!({ "name": name2, "tab": (!split).then_some(tab.0), "split": split }),
                    );
                }));
            let popup = Popup::Saved(name.clone());
            let open = self.popup.as_ref() == Some(&popup);
            let opener = self.opener(&popup, cx);
            let p = popup.clone();
            let row = row.track_focus(&opener).on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    this.toggle_popup(p.clone(), window, cx);
                }),
            );
            let menu = open.then(|| {
                self.popup_len = 2;
                let (n1, n2) = (name.clone(), name.clone());
                let m = components::menu("Saved search", look)
                    .child(
                        self.item(
                            0,
                            ("search-saved-split", k),
                            "Run in a new split",
                            false,
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.close_popup(window, cx);
                                this.run(
                                    cx,
                                    "search.open_saved",
                                    json!({ "name": n1, "split": true }),
                                );
                            },
                        )),
                    )
                    .child(
                        self.item(
                            1,
                            ("search-saved-delete", k),
                            "Delete Saved search",
                            false,
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.close_popup(window, cx);
                                this.run(cx, "search.delete_saved", json!({ "name": n2 }));
                            },
                        )),
                    );
                let m = self.popup_frame(m, cx);
                deferred(
                    anchored()
                        .position_mode(AnchoredPositionMode::Local)
                        .position(point(
                            px(look.pt(space::L)),
                            px(look.pt(size::CONTROL_COMPACT)),
                        ))
                        .snap_to_window()
                        .child(m),
                )
                .with_priority(1)
            });
            col = col.child(div().relative().child(row).children(menu));
        }
        let confirming = self.confirm_clear_history;
        col = col.child(div().h(px(look.pt(space::L)))).child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(sidebar_heading("History", look))
                .when(!seen.history.is_empty() && !confirming, |d| {
                    d.child(
                        components::button(("search-clear-history", tab.0), "Clear", look)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_clear_history = true;
                                cx.notify();
                            })),
                    )
                }),
        );
        if confirming {
            col = col.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(look.pt(space::XS)))
                    .child(labelled(
                        ("search-clear-ask", tab.0),
                        Role::Label,
                        "Clear the Search history?",
                        text::SMALL,
                        rgba(ch.ink).into(),
                        look,
                    ))
                    .child(
                        components::button(("search-clear-confirm", tab.0), "Clear", look)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_clear_history = false;
                                this.run(cx, "search.clear_history", json!({}));
                            })),
                    )
                    .child(
                        components::button(("search-clear-cancel", tab.0), "Cancel", look)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_clear_history = false;
                                cx.notify();
                            })),
                    ),
            );
        }
        if seen.history.is_empty() {
            col = col.child(hint_line("Searches you run are listed here.", look));
        }
        for (index, (summary, search)) in seen.history.iter().enumerate() {
            let tip = scope_tip(
                &shell,
                None,
                search.clone(),
                "Run again (Ctrl/Cmd-click: in a new split)",
            );
            col = col.child(
                sidebar_row(("search-history", index), summary.clone(), look)
                    .tooltip(move |_, cx| components::tip_view(tip(cx), cx))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        let split = crate::workspace::command_held(&ev.modifiers());
                        this.run(
                            cx,
                            "search.open_history",
                            json!({ "index": index, "tab": (!split).then_some(tab.0), "split": split }),
                        );
                    })),
            );
        }
        let _ = window;
        let width = self.sidebar_width;
        div()
            .id(("search-sidebar", tab.0))
            .role(Role::Complementary)
            .aria_label("Saved searches and history")
            .relative()
            .flex_none()
            .w(px(look.pt(width)))
            .h_full()
            .bg(rgba(ch.field))
            .border_l(px(stroke::HAIR))
            .border_color(rgba(ch.rule))
            .child(
                div()
                    .id(("search-sidebar-scroll", tab.0))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .p(px(look.pt(inset::CARD.0)))
                    .child(col),
            )
            // Its left edge is dragged to resize it, as egui's resizable side panel.
            .child(
                div()
                    .id(("search-sidebar-edge", tab.0))
                    .absolute()
                    .left(px(-3.0))
                    .top_0()
                    .w(px(6.0))
                    .h_full()
                    .cursor_col_resize()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            this.sidebar_drag =
                                Some((f32::from(ev.position.x), this.sidebar_width));
                            cx.stop_propagation();
                        }),
                    ),
            )
    }
}

/// A heading of the sidebar: small capitals, muted (the egui `section_header`).
fn sidebar_heading(title: &str, look: &Look) -> Observed {
    let t = title.to_uppercase();
    labelled(
        ElementId::Name(format!("search-heading-{t}").into()),
        Role::Heading,
        t,
        text::CAPTION,
        rgba(look.chrome.muted).into(),
        look,
    )
    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
    .py(px(look.pt(space::XS)))
}

/// One clickable row of the sidebar: its label, cut short to its width.
fn sidebar_row(id: impl Into<ElementId>, label: String, look: &Look) -> Button {
    let ch = look.chrome;
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(label.clone())
        .w_full()
        .h(px(look.pt(size::CONTROL_COMPACT)))
        .px(px(look.pt(space::XS)))
        .rounded(px(look.pt(radius::S)))
        .text_size(px(look.pt(text::LABEL)))
        .text_color(rgba(ch.ink))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .child(div().w_full().truncate().child(label))
}

/// A sidebar row's tooltip: the search's summary (when the row shows its name), its Search
/// scope's details (made only while it shows) and what a click does.
fn scope_tip(
    shell: &WeakEntity<Shell>,
    summary: Option<String>,
    search: SavedSearch,
    action: &'static str,
) -> impl Fn(&App) -> SharedString + 'static {
    let shell = shell.clone();
    move |cx| {
        let details = shell
            .upgrade()
            .map(|s| s.read(cx).session().search_scope_details(&search))
            .unwrap_or_default();
        let mut lines: Vec<String> = Vec::new();
        lines.extend(summary.clone());
        lines.push(details);
        lines.push(action.to_string());
        SharedString::from(lines.join("\n"))
    }
}

impl Render for SearchTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let Some(seen) = self.seen(&look, cx) else {
            return div().into_any_element();
        };
        self.sync_fields(&seen.st, window, cx);
        self.text = seen.text;
        self.list.set_settings(seen.text);
        self.list.set_own_sizes(&seen.own_sizes);
        let focus_results = std::mem::take(&mut self.focus_results)
            || (std::mem::take(&mut self.list_waiting) && self.focus.is_focused(window));
        self.list_drawn = false;
        self.view_focus.begin();
        if std::mem::take(&mut self.focus_query) {
            self.query.update(cx, |s, cx| s.focus(window, cx));
        }
        let ch = look.chrome;
        let st = seen.st.clone();
        let tab = self.tab;
        let bible = st.mode == SearchMode::Bible;
        let query_typed = self.query_text(cx);
        let scope_typed = self.scope_text(cx);
        let mut controls = div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::S)))
            .p(px(look.pt(inset::CARD.0)))
            .bg(rgba(ch.surface))
            .child(self.header_row(&seen, &look, cx))
            .child(self.query_row(&seen, &look, window, cx))
            .children(self.error_line(st.error.as_ref(), ErrorField::Query, &query_typed, &look));
        if bible && self.morph_open {
            controls = controls.child(self.morphology_chooser(&look, window, cx));
        }
        match st.mode {
            SearchMode::Library => {
                controls = controls
                    .child(self.resource_picker(&seen, &look, window, cx))
                    .children(self.error_line(st.error.as_ref(), ErrorField::Resources, "", &look));
            }
            SearchMode::Notes => {
                controls = controls
                    .child(self.scope_row(&seen, &look, window, cx))
                    .children(self.error_line(
                        st.error.as_ref(),
                        ErrorField::Scope,
                        &scope_typed,
                        &look,
                    ))
                    .child(self.notebook_row(&seen, &look, window, cx));
            }
            SearchMode::Bible => {
                controls = controls
                    .child(self.scope_row(&seen, &look, window, cx))
                    .children(self.error_line(
                        st.error.as_ref(),
                        ErrorField::Scope,
                        &scope_typed,
                        &look,
                    ))
                    .child(self.bibles_row(&seen, &look, window, cx))
                    .children(self.error_line(st.error.as_ref(), ErrorField::Bibles, "", &look));
            }
        }
        let notice = st.notice.as_ref().map(|n| {
            Self::band(&look).child(labelled(
                ("search-notice", tab.0),
                Role::Status,
                n.clone(),
                text::SMALL,
                rgba(ch.warn).into(),
                &look,
            ))
        });
        let results = if st.mode == SearchMode::Notes {
            self.notes_results(&seen, &look, window, cx)
        } else {
            self.search_results(&seen, &look, window, cx)
        };
        // The list takes the keyboard when it is drawn. Until it is (the search still running,
        // a Bible still being indexed, nothing matched, the Grid), the Tool holds it for the
        // list, so Tab and its keys work there: a control not drawn would hold the keyboard
        // where no key reaches (#398).
        if focus_results {
            if self.list_drawn {
                window.focus(&self.results_focus, cx);
            } else {
                window.focus(&self.focus, cx);
                self.list_waiting = true;
            }
        }
        let sidebar = self
            .sidebar_shown()
            .then(|| self.sidebar_panel(&seen, &look, window, cx));
        let me = cx.entity();
        let measure = gpui_kit::canvas(
            move |bounds, _, cx| {
                let w = f32::from(bounds.size.width);
                me.update(cx, |t, cx| {
                    if (t.width - w).abs() > 0.5 {
                        let before = t.sidebar_shown();
                        t.width = w;
                        if t.sidebar_shown() != before {
                            cx.notify();
                        }
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        div()
            .id(("search-tool", tab.0))
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_row()
            .bg(rgba(ch.shell))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some((x0, w0)) = this.sidebar_drag {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.sidebar_drag = None;
                        return;
                    }
                    let w = (w0 + x0 - f32::from(ev.position.x)).clamp(size::FIELD, size::PROSE);
                    this.sidebar_width = w;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.sidebar_drag = None),
            )
            .child(measure)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(controls)
                    .children(notice)
                    .children(results),
            )
            .children(sidebar)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CSV export's save dialog starts in the home folder on every platform: Windows
    /// names it `USERPROFILE` and usually has no `HOME` (#394 review N8).
    #[test]
    fn the_csv_export_starts_in_the_home_folder() {
        let windows = |k: &str| (k == "USERPROFILE").then(|| r"C:\Users\ann".into());
        assert_eq!(
            export_folder(true, windows),
            std::path::PathBuf::from(r"C:\Users\ann")
        );
        let unix = |k: &str| (k == "HOME").then(|| "/home/ann".into());
        assert_eq!(
            export_folder(false, unix),
            std::path::PathBuf::from("/home/ann")
        );
        assert_eq!(export_folder(false, |_| None), std::path::PathBuf::new());
    }
}
