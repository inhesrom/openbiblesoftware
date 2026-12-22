//! The desktop UI on GPUI (ADR 0025), built beside `obs-ui-egui` until the cutover (#401).
//!
//! It opens the app window over the Session the egui app opens
//! ([`obs_engine::launch::open_session`]) and draws the menu bar, the toolbar and the
//! Workspace (#377, #385, #387). The other surfaces arrive with the map's tickets (#371). Build
//! and run it with `cargo run -p openbible --features gpui` (docs/dev/ui-gpui.md).

use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::dock::DockArea;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Context, Entity, EntityId, Render, TitlebarOptions, Window,
    WindowBounds, WindowOptions, canvas, div, px, size,
};
use obs_engine::Session;
use obs_engine::launch::Launch;
use serde_json::Value;

pub mod about;
pub mod annotate;
pub mod app_menu;
pub mod atlas;
pub mod automation;
pub mod backups;
pub mod catalogue;
pub mod colour_picker;
pub mod command_box;
pub mod comparison;
pub mod components;
pub mod contents;
pub mod context_menu;
pub mod copy_verses;
pub mod cross_references;
pub mod dialogs;
pub mod drafts;
pub mod drag_drop;
pub mod exegetical_guide;
pub mod export;
pub mod factbook;
pub mod favorites;
#[cfg(feature = "bench")]
pub mod feature_bench;
pub mod filters;
pub mod find;
pub mod floating;
pub mod fonts;
pub mod footnotes;
pub mod guide;
pub mod highlight_styles;
pub mod home;
pub mod icons;
pub mod import;
pub mod interlinear;
pub mod keyboard;
pub mod keys;
pub mod launcher_panes;
pub mod library;
pub mod map;
pub mod marks;
pub mod menu_bar;
pub mod menu_state;
pub mod menus;
pub mod missing;
pub mod note_editor;
pub mod note_format;
pub mod note_margin;
pub mod note_popup;
pub mod notes;
pub mod notices;
pub mod page_tone;
pub mod passage_guide;
pub mod popups;
pub mod reading;
pub mod reading_plans;
pub mod references;
pub mod report_problem;
pub mod resources;
pub mod scroll_bar;
pub mod search;
pub mod search_results;
pub mod search_views;
pub mod separators;
pub mod settings;
pub mod text_jumps;
pub mod text_size;
pub mod theme;
pub mod theme_editor;
pub mod timeline;
pub mod tokens;
pub mod tool_queries;
pub mod tool_views;
pub mod toolbar;
pub mod topic_guide;
pub mod tour;
pub mod user_guide;
pub mod visual_filters;
#[cfg(feature = "bench")]
pub mod windowed_bench;
pub mod word_info;
pub mod word_info_tab;
pub mod word_study;
pub mod workspace;

/// Window title until the product is named (the egui app's `APP_TITLE`).
pub const APP_TITLE: &str = "Open Bible Software";

/// How long a smoke run ([`Options::smoke`]) waits for the first frame before it fails.
pub const SMOKE_TIMEOUT: Duration = Duration::from_secs(60);

/// How the app runs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Open the window, wait until a frame has been drawn, and quit (the CI smoke run).
    pub smoke: bool,
}

/// What the desktop app hands the GPUI app from the computer ([`run_with`]), as it hands the
/// egui `App` its `with_system_fonts` and `with_rich_clipboard`.
#[derive(Default)]
pub struct SystemServices {
    /// Where the Fonts window finds installed fonts (#138); without it only the bundled fonts
    /// can be chosen, and the chosen ones are handed to GPUI by name.
    pub fonts: Option<std::sync::Arc<dyn fonts::SystemFonts>>,
    /// The system clipboard Rich text is copied to as HTML (#154); without it Rich text is
    /// copied as plain text.
    pub rich_clipboard: Option<std::sync::Arc<dyn copy_verses::RichClipboard>>,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The user closed the window or quit.
    Closed,
    /// A smoke run drew a frame and quit.
    SmokePassed {
        /// From [`run`] being called to the end of the first frame's paint.
        first_frame: Duration,
    },
    /// The window did not open (no Vulkan driver on Linux, a DirectX 11 failure on Windows):
    /// the windowing or graphics library's error. The app logs it, writes a Crash report and
    /// says why (`apps/openbible`).
    WindowNotOpened(String),
    /// A smoke run opened its window but drew no frame in time.
    SmokeFailed(String),
}

/// The fonts the app draws with, registered with GPUI's text system: the bundled faces of
/// `obs-fonts` (Gentium Plus and Ezra SIL), so text looks the same on every computer.
pub fn bundled_fonts() -> Vec<Cow<'static, [u8]>> {
    obs_fonts::FaceId::ALL
        .iter()
        .filter_map(|face| face.bundled_bytes())
        .map(Cow::Borrowed)
        // The default Interface font (#138): egui's own proportional face, so both UIs draw
        // the chrome alike.
        .chain([Cow::Borrowed(epaint_default_fonts::UBUNTU_LIGHT)])
        // The report text's monospace face (#219), egui's own.
        .chain([Cow::Borrowed(epaint_default_fonts::HACK_REGULAR)])
        .collect()
}

/// Set up GPUI for the app (or a test context), once, before any window opens: GPUI Kit's
/// layers, macOS's application menu ([`app_menu`]) and the bundled fonts. The icon set's
/// assets are the application's ([`icons::Assets`]).
pub fn install(cx: &mut App) {
    gpui_kit::init(cx);
    app_menu::install(cx);
    if let Err(e) = cx.text_system().add_fonts(bundled_fonts()) {
        log::warn!("bundled fonts: {e}");
    }
    reading::install(cx);
}

/// The main window's view: the Session and, for now, an empty Workspace.
pub struct Shell {
    /// The study state the UI draws. Only its appearance is drawn until the Workspace is built
    /// (#385); held so it lives, with its background jobs, as long as the window.
    session: Session,
    /// The component catalogue (#378), drawn instead of the Workspace when asked for.
    catalogue: Option<Entity<catalogue::Catalogue>>,
    /// The Look the Session last asked for, so a change of appearance is made current once.
    look_asked: Option<theme::Look>,
    /// Quit was asked for (macOS's Cmd+Q, [`app_menu`]) and the app quits (the test platform's
    /// quit does nothing).
    pub(crate) quit_requested: bool,
    /// The width the menu bar left its Launchers and empty space in the last frame (#480).
    pub(crate) launcher_room: Rc<Cell<f32>>,
    /// Set when a frame has finished painting (a smoke run waits for it).
    painted: Rc<Cell<Option<Instant>>>,
    /// The windowed bench (#384): when the last frame finished painting.
    #[cfg(feature = "bench")]
    last_painted: Rc<Cell<Option<Instant>>>,
    /// Tests: colours drawn instead of the theme's (the gallery's seeded change, #379).
    #[cfg(feature = "test-support")]
    chrome_override: Option<tokens::Chrome>,
    /// Each Resource Tab's pane (#380), from its opening to its closing.
    /// In Tab order, so each frame asks them in the same order.
    pub(crate) panes: std::collections::BTreeMap<obs_engine::TabId, workspace::ResourcePane>,
    /// Where each Resource Tab was scrolled in the places it switched away from to a parallel
    /// Resource (#151), oldest first: Back or Forward to one scrolls there again.
    parked: std::collections::BTreeMap<obs_engine::TabId, Vec<text_jumps::ParkedScroll>>,
    /// The Workspace's dock (#385), made with the first frame (it needs the window).
    dock: Option<Entity<DockArea>>,
    /// Which dock group is which engine Panel, and which dock panel which engine Tab.
    map: workspace::DockMap,
    /// The Panels the engine was last told the dock shows.
    shown: Vec<(obs_engine::PanelId, Vec<obs_engine::TabId>)>,
    /// The latest message for the user (a toast), until the next one.
    toast: Option<String>,
    /// The window's own keyboard focus, held when no control has it, so its shortcuts still
    /// run and Tab and Shift+Tab (bound in `gpui-base`'s root) always reach the first and last
    /// controls.
    root_focus: Option<gpui_kit::FocusHandle>,
    /// What had the keyboard and was drawn in the frame before the last (see
    /// [`Self::drop_stale_focus`]).
    focus_drawn: Option<gpui_kit::FocusHandle>,
    /// The Panel separators from the keyboard (#398).
    pub(crate) separators: separators::Separators,
    /// The Tab switcher, while Ctrl+Tab's Ctrl is held (#215).
    switcher: Option<keyboard::TabSwitcher>,
    /// Panels settling into a new arrangement (#225).
    pub(crate) panel_motion: workspace::PanelMotion,
    /// The menu bar is the window's title bar (#297): macOS's.
    pub(crate) unified_title_bar: bool,
    /// Where the traffic lights were last put (macOS, #297).
    pub(crate) traffic_lights_at: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    /// The menu bar's menu that is open (an index into `obs_engine::MENUS`).
    pub(crate) menu_bar_open: Option<usize>,
    /// Where F6 stops in the main window besides its Panels: the menu bar and the Toolbar.
    pub(crate) areas: keyboard::AreaStops,
    /// The Layout-name prompt, while it is open.
    layout_prompt: Option<workspace::LayoutPrompt>,
    /// The Command box on the menu bar (#139) and its dropdown.
    pub(crate) command_box: command_box::CommandBox,
    /// The toolbar's open Launcher and the Customize toolbar window (#140, #141).
    pub(crate) toolbar: toolbar::Toolbar,
    /// The Customize toolbar window's focus, made with its first showing.
    pub(crate) customize_handle: Option<gpui_kit::FocusHandle>,
    /// The Update notice and the toasts (#276).
    pub(crate) notices: notices::Notices,
    /// The hint offering Page tone Auto when the theme turns dark over a light tone (#240).
    page_tone_hint: page_tone::PageToneHint,
    /// When the Shell first drew, on the executor's clock: the Search preview's clock.
    pub(crate) started: Option<Instant>,
    /// Write the Last session as the Workspace changes, at most once a second, and at quit
    /// (the egui Shell's `save_session`). On from [`Self::restore_at_launch`]: the window's
    /// first frame is drawn before the Workspace is restored, and a save then would write an
    /// empty Workspace over the Last session it is about to restore.
    pub(crate) save_session: bool,
    /// When the Last session was last written by [`Self::save_last_session_soon`], on the
    /// executor's clock.
    session_saved_at: Option<Instant>,
    /// A save of the Last session waits for its second to be up.
    session_save_queued: bool,
    /// The Tagged word the pointer rests on, for Word Info's dwell (#381).
    dwell: Option<word_info::Dwell>,
    /// The right-click menu, while it is open (#381).
    context_menu: Option<context_menu::ContextMenu>,
    /// The preview of the Scripture reference under the pointer (#381).
    reference_preview: Option<references::ReferencePreview>,
    /// The previews' text, laid out by the layout workers (ADR 0004: never on the UI thread
    /// outside a frame's budget).
    snippets: obs_reading::SnippetCache,
    /// Where the keyboard goes back to in the main window's next frame: the pane a closed
    /// menu was opened on (a floating window's goes back through its dock's changes,
    /// `Shell::focus_after_in`).
    focus_after: Option<gpui_kit::FocusHandle>,
    /// The First-run tour's Coach marks (#218): where their targets were laid out.
    pub(crate) tour_ui: tour::TourUi,
    /// A frame is asked for in [`BACKGROUND_SLOW`]: a Search index is being built (#394).
    slow_frame_pending: bool,
    /// Each Search Tab's controls and results list (#394), and the Tab's view it was made for
    /// ([`Self::sync_search_tools`]).
    searches: std::collections::BTreeMap<obs_engine::TabId, (EntityId, Entity<search::SearchTool>)>,
    /// The floating windows (#152, #388), the displays and each window's last focused Tab.
    pub(crate) windows: floating::Windows,
    /// The main window, through which the Shell's changes are made outside its frames while
    /// floating windows are open (#388).
    main_window: Option<AnyWindowHandle>,
    /// When the engine's job events were last applied in a frame or outside one, on the
    /// executor's clock ([`Self::poll_jobs_now`]).
    jobs_polled_at: Option<Instant>,
    /// Each Tab's Footnote popover (#208).
    footnotes: footnotes::Footnotes,
    /// Each Resource Tab's Contents pane, and the Contents they share (#176).
    contents: contents::ContentsPanes,
    /// The Word Info and Guide Tabs' pages (#390): what each Tab's page keeps between frames.
    pub(crate) tab_pages: std::collections::BTreeMap<obs_engine::TabId, guide::TabPage>,
    /// The Library Tabs' lists and the Library's dialogs (#389).
    pub(crate) library: library::LibraryUi,
    /// The Highlights and Notes shown in text, and the Highlight styles (#382).
    pub(crate) marks: annotate::MarkCache,
    /// The Lexicons interlinear lines are looked up in (#143).
    pub(crate) interlinear: interlinear::InterlinearDocs,
    /// Settings, Keyboard shortcuts, Text size and the appearance windows (#396).
    pub(crate) settings_ui: settings::SettingsUi,
    /// Each Tab header's Filter box: what it filters its Tab by (#389, #396).
    pub(crate) tab_filters: std::collections::HashMap<obs_engine::TabId, workspace::TabFilter>,
    /// The views of Favorites, History, Reading plans, the User guide and Back up & restore,
    /// Back up & restore's dialogs and Report a problem's state (#397).
    pub(crate) tool_views: tool_views::ToolViews,
    /// The Guides' one-line Passage previews, read on a worker (#391).
    pub(crate) passage_previews: references::PassagePreviews,
    /// Each Text Comparison Tab's pane, and the Bibles they read (#393).
    pub(crate) comparisons: comparison::Comparisons,
    /// The Notes Tool's card being edited, the Move Note box (#395).
    pub(crate) notes: notes::NotesUi,
    /// The popup Note editor (#395).
    pub(crate) note_editor: Option<note_popup::PopupNote>,
    /// Edit → Copy verses… (#154, #395).
    pub(crate) copy_ui: copy_verses::CopyUi,
    /// The dialogs that took the keyboard, to give it back when they close (#432).
    pub(crate) dialog_keyboard: dialogs::DialogKeyboard,
    /// A reference, the selection, a Library Tab's Resource or a Note card dragged across the
    /// Workspace (#216).
    pub(crate) drag_drop: drag_drop::DragDropUi,
    /// Notes export and print pages (#154, #395).
    pub(crate) export_ui: export::ExportUi,
    /// The Atlas's places and the Timeline, read on a worker (#392).
    pub(crate) tool_queries: tool_queries::ToolQueries,
    /// The Atlas and Timeline Tabs' views between frames (#392): where each looks, its search.
    pub(crate) maps: std::collections::BTreeMap<obs_engine::TabId, atlas::AtlasUi>,
    pub(crate) timelines: std::collections::BTreeMap<obs_engine::TabId, timeline::TimelineUi>,
    /// `OBS_SCRIPT`, `OBS_INPUT`, `OBS_STEPS` and `OBS_SHOT` in the main window (#400).
    pub(crate) automation: Option<automation::Automation>,
}

/// How often the window is drawn while a slow background job (a Search index build, an
/// update check) runs, so its result shows: the egui Shell's `background_repaint`.
pub const BACKGROUND_SLOW: Duration = Duration::from_millis(250);

impl Shell {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            catalogue: None,
            panes: std::collections::BTreeMap::new(),
            parked: std::collections::BTreeMap::new(),
            look_asked: None,
            quit_requested: false,
            launcher_room: Rc::new(Cell::new(0.0)),
            painted: Rc::new(Cell::new(None)),
            #[cfg(feature = "bench")]
            last_painted: Rc::new(Cell::new(None)),
            #[cfg(feature = "test-support")]
            chrome_override: None,
            dock: None,
            map: workspace::DockMap::default(),
            shown: Vec::new(),
            toast: None,
            root_focus: None,
            focus_drawn: None,
            separators: separators::Separators::default(),
            switcher: None,
            panel_motion: workspace::PanelMotion::default(),
            unified_title_bar: menu_bar::UNIFIED_TITLE_BAR,
            traffic_lights_at: None,
            menu_bar_open: None,
            areas: keyboard::AreaStops::default(),
            layout_prompt: None,
            command_box: command_box::CommandBox::default(),
            toolbar: toolbar::Toolbar::default(),
            customize_handle: None,
            notices: notices::Notices::default(),
            page_tone_hint: page_tone::PageToneHint::default(),
            started: None,
            save_session: false,
            session_saved_at: None,
            session_save_queued: false,
            dwell: None,
            context_menu: None,
            reference_preview: None,
            snippets: Default::default(),
            focus_after: None,
            tour_ui: tour::TourUi::default(),
            slow_frame_pending: false,
            searches: std::collections::BTreeMap::new(),
            windows: floating::Windows::default(),
            main_window: None,
            jobs_polled_at: None,
            footnotes: Default::default(),
            contents: Default::default(),
            tab_pages: std::collections::BTreeMap::new(),
            library: library::LibraryUi::default(),
            marks: annotate::MarkCache::default(),
            interlinear: interlinear::InterlinearDocs::default(),
            settings_ui: settings::SettingsUi::default(),
            tab_filters: std::collections::HashMap::new(),
            tool_views: tool_views::ToolViews::default(),
            passage_previews: Default::default(),
            comparisons: comparison::Comparisons::default(),
            notes: notes::NotesUi::default(),
            note_editor: None,
            copy_ui: copy_verses::CopyUi::default(),
            dialog_keyboard: dialogs::DialogKeyboard::default(),
            drag_drop: drag_drop::DragDropUi::default(),
            export_ui: export::ExportUi::default(),
            tool_queries: Default::default(),
            maps: std::collections::BTreeMap::new(),
            timelines: std::collections::BTreeMap::new(),
            automation: None,
        }
    }

    /// The Command box's text, suggestions and highlighted row (#139).
    pub fn command_box(&self) -> &command_box::CommandBox {
        &self.command_box
    }

    /// The toolbar's open Launcher and Customize window (#140, #141).
    pub fn toolbar(&self) -> &toolbar::Toolbar {
        &self.toolbar
    }

    /// Whether the Workspace writes the Last session as it changes (see the field).
    pub fn set_save_session(&mut self, on: bool) {
        self.save_session = on;
    }

    /// The latest message shown to the user (a toast).
    pub fn toast(&self) -> Option<&str> {
        self.toast.as_deref()
    }

    /// The Workspace's dock, once the first frame has made it.
    pub fn dock(&self) -> Option<&Entity<DockArea>> {
        self.dock.as_ref()
    }

    /// Which dock group is which engine Panel and which dock panel which engine Tab.
    pub fn dock_map(&self) -> &workspace::DockMap {
        &self.map
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// Run a command, as the egui Shell's `run` does: its result, or `None` when it failed
    /// (logged; the toast comes with the Workspace's chrome, #385).
    ///
    /// Every way a command runs comes here, so a restore or its undo (#217) always saves the
    /// Notes being written first, and forgets what the Notes Tab was in the middle of after
    /// (#395, the egui `run`): a Note that cannot be saved holds the restore back, its card
    /// shown.
    pub fn run(&mut self, id: &str, params: &Value) -> Option<Value> {
        let pinned = (id == "command_box.run")
            .then(|| self.command_box_replacing_user_data(params))
            .flatten();
        let params = pinned.as_ref().unwrap_or(params);
        let replaces = notes::replaces_user_data(id) || pinned.is_some();
        if replaces && !self.settle_note_editors() {
            self.notes_toast(
                "Nothing was restored: a Note you are writing could not be saved. Save it or \
                 discard its changes, then restore."
                    .into(),
            );
            return None;
        }
        let out = match self.session.run(id, params) {
            Ok(out) => Some(out),
            Err(e) => {
                log::warn!("{id}: {e}");
                None
            }
        };
        if replaces && out.is_some() {
            self.forget_notes_drafts();
        }
        out
    }

    /// Tests: the window of each open dialog that took the keyboard (none: the main one), as
    /// [`dialogs::DialogKeyboard`] keeps them.
    #[cfg(feature = "test-support")]
    pub fn dialogs_holding_keyboard(&self) -> Vec<Option<obs_engine::WindowId>> {
        self.dialog_keyboard.windows()
    }

    /// Tests: whether the keyboard is in something the window drew in its last frame, or in
    /// the window itself, not in a control no longer drawn (a closed pane's).
    #[cfg(feature = "test-support")]
    pub fn keyboard_is_drawn(&self, window: &Window, cx: &App) -> bool {
        self.root_focus
            .as_ref()
            .is_some_and(|root| root.contains_focused(window, cx))
    }

    /// The keyboard in a control the last frame no longer drew, though the frame before drew
    /// it (the pane of a Tab another Tab replaced in its Panel: Alt+H's Home over the Bible),
    /// goes to the window: there no key reached the app's shortcuts and Tab moved nowhere. egui
    /// takes the keyboard from a widget it no longer shows (#398). A control given the
    /// keyboard before it is first drawn (a Search's results, waiting for the search) keeps it.
    fn drop_stale_focus(&self, root: &gpui_kit::FocusHandle, window: &mut Window, cx: &mut App) {
        if let Some(f) = window.focused(cx)
            && self.focus_drawn.as_ref() == Some(&f)
            && !root.contains_focused(window, cx)
        {
            window.blur(cx);
        }
    }

    /// Apply the engine's job events, once a frame, never waiting (the egui Shell's
    /// `poll_imports` in `ui`): Bible, Library and Notes searches and their snippet pages
    /// (#394), Search-index builds, Guides, Imports and the rest. Then ask for the frames that
    /// pick up their results ([`Self::ask_job_frames`]). A floating window's poll queued for
    /// this tick is not needed now ([`Self::poll_soon`], #388).
    pub(crate) fn poll_jobs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.windows.poll_queued = false;
        let _other_jobs = self.poll_jobs_now(cx);
        // A Starter library Tab restored with the session needs the released list too (#389);
        // here, not at restore, so it comes through the app's transport.
        self.session.load_starter_manifest_for_open_tab();
        self.ask_job_frames(window, cx);
    }

    /// [`Self::poll_session_jobs`], noting when (on the executor's clock); the Guides'
    /// one-line previews then begin their frame, after the poll, so a library changed by a job
    /// it finished (an Import, the Starter library) is seen in this frame.
    pub(crate) fn poll_jobs_now(&mut self, cx: &App) -> Vec<obs_engine::JobEvent> {
        self.jobs_polled_at = Some(cx.background_executor().now());
        let events = self.poll_session_jobs();
        if self.passage_previews.begin_frame(&self.session.library) {
            self.reference_preview = None;
        }
        self.tool_queries.begin_frame(&self.session.library);
        events
    }

    /// While jobs run on the Session's worker threads, ask `window` (in its frame) for the
    /// frames that pick up their results: every frame for searches and the like
    /// ([`Self::jobs_busy`]), every [`BACKGROUND_SLOW`] while a Search index is built
    /// ([`Self::jobs_slow`]; the egui Shell's `background_repaint`). Inline jobs (the tests')
    /// run only when pumped, so they ask for none.
    pub(crate) fn ask_job_frames(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.session.jobs().is_threaded() {
            return;
        }
        if self.jobs_busy() {
            window.request_animation_frame();
        } else if self.jobs_slow() && !self.slow_frame_pending {
            self.slow_frame_pending = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(BACKGROUND_SLOW).await;
                let _ = this.update(cx, |s, cx| {
                    s.slow_frame_pending = false;
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Jobs run whose results each frame picks up: searches and their snippet pages, Guides,
    /// Imports, downloads, Get Resources' catalog refresh (#389).
    pub(crate) fn jobs_busy(&self) -> bool {
        let s = &self.session;
        s.imports.is_running()
            || s.starter.download().is_some()
            || s.starter.is_checking()
            || s.get_bibles.is_refreshing()
            || s.guides.is_busy()
            || s.bible_search_running()
            || s.search_preview_running()
            || s.word_study.is_busy()
            || s.reanchoring.is_busy()
            || s.factbooks.is_busy()
            || s.topic_guides.is_busy()
            || s.updates().is_downloading()
    }

    /// Slow jobs run, picked up every [`BACKGROUND_SLOW`]: a Search index build, an update
    /// check.
    pub(crate) fn jobs_slow(&self) -> bool {
        let s = &self.session;
        s.search.is_building() || s.updates().is_busy()
    }

    /// Apply the engine's job events now (`Session::poll_imports`). The engine cancels a
    /// pending Guide or Word Study job no Tab has asked for since the last poll, so this runs
    /// once a frame before the Tabs draw (`poll_jobs`); a second poll in the same frame, before
    /// the Tabs ask again, would cancel them all.
    pub(crate) fn poll_session_jobs(&mut self) -> Vec<obs_engine::JobEvent> {
        #[cfg(feature = "test-support")]
        JOB_POLLS.with(|c| c.set(c.get() + 1));
        self.session.poll_imports()
    }

    /// Show `message` to the user as a toast, and draw it.
    pub fn show_message(&mut self, message: String, cx: &mut Context<Self>) {
        self.show_toast(message, cx);
        cx.notify();
    }

    /// The Search Tab `tab`'s controls and results (#394), made by the window that draws it.
    pub fn search_tool(&self, tab: obs_engine::TabId) -> Option<&Entity<search::SearchTool>> {
        self.searches.get(&tab).map(|(_, tool)| tool)
    }

    /// Make a [`search::SearchTool`] for each Search Tab window `in_window` (none: the main
    /// one) shows, with `window` (that window), and drop those of closed Tabs. A Tool is made
    /// for the Tab's view in the window that draws it, as its text fields' focus, blur and
    /// activation listeners belong to the window that made them: a Tab floated, docked or
    /// rebuilt gets a new view in its window ([`floating`]), so its Tool is made again there,
    /// its fields filled in from the engine's state (#388).
    pub(crate) fn sync_search_tools(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The other Tools' views (#397) are made for every window alike.
        self.sync_tool_views(cx);
        let tabs: Vec<obs_engine::TabId> = self
            .session
            .workspace
            .tabs()
            .filter(|t| t.kind == obs_engine::TabKind::Tool(obs_engine::Tool::Search))
            .map(|t| t.id)
            .collect();
        self.searches.retain(|t, _| tabs.contains(t));
        let views = match in_window {
            None => &self.map.views,
            Some(w) => match self.windows.docks.iter().find(|d| d.id == w) {
                Some(d) => &d.map.views,
                None => return,
            },
        };
        let here: Vec<(obs_engine::TabId, EntityId)> = tabs
            .iter()
            .filter_map(|t| views.get(t).map(|v| (*t, v.entity_id())))
            .collect();
        let settings = self.session.text;
        for (tab, view) in here {
            if self.searches.get(&tab).is_some_and(|(v, _)| *v == view) {
                continue;
            }
            let shell = cx.weak_entity();
            let tool = cx.new(|cx| search::SearchTool::new(shell, tab, settings, window, cx));
            self.searches.insert(tab, (view, tool));
        }
    }

    /// The app is quitting, or the Shell is released with the main window: the Last session
    /// is written, when the Workspace is saved as it changes ([`Self::set_save_session`]).
    fn save_at_quit(&mut self) {
        if self.save_session
            && let Err(e) = self.session.save_last_session()
        {
            log::warn!("could not save the session at quit: {e}");
        }
    }

    /// Whether Quit has been asked for ([`app_menu`]).
    pub fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    /// Tests: draw with `chrome` instead of the theme's colours (`None`: the theme's again).
    #[cfg(feature = "test-support")]
    pub fn override_chrome(&mut self, chrome: Option<tokens::Chrome>) {
        self.chrome_override = chrome;
    }

    /// The Look this frame draws in. The catalogue draws in the Look it switches to; otherwise
    /// the Session's appearance decides it (Follow system takes the window's appearance), and
    /// when that changes it is made current ([`theme::set_look`]) for every view.
    fn look(&mut self, window: &Window, cx: &mut App) -> theme::Look {
        if self.catalogue.is_none() {
            self.follow_session(window, cx);
        }
        let look = theme::look(cx);
        #[cfg(feature = "test-support")]
        let look = match self.chrome_override {
            Some(chrome) => theme::Look { chrome, ..look },
            None => look,
        };
        look
    }

    fn follow_session(&mut self, window: &Window, cx: &mut App) {
        let mut asked = theme::session_look(&self.session, theme::is_dark(window.appearance()));
        // An interface font not installed here, or without outlines, is not drawn (#138); one
        // loaded is drawn from its own face (#515).
        if !self.interface_font_usable() {
            asked.interface_family = theme::DEFAULT_INTERFACE_FAMILY.into();
            asked.interface_weight = theme::DEFAULT_INTERFACE_WEIGHT;
        } else if let Some(family) =
            (self.settings_ui.fonts).painted_family(obs_engine::FontSlot::Interface)
        {
            asked.interface_family = family.to_string();
        }
        if self.look_asked.as_ref() == Some(&asked) {
            return;
        }
        self.look_asked = Some(asked.clone());
        theme::set_look(asked, cx);
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let painted = self.painted.clone();
        #[cfg(feature = "bench")]
        let last_painted = self.last_painted.clone();
        // With nothing else focused, the window itself has the keyboard, so its shortcuts
        // still run (as in egui, where keys reach the app wherever focus is).
        let root_focus = self
            .root_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        self.drop_stale_focus(&root_focus, window, cx);
        if window.focused(cx).is_none() {
            root_focus.focus(window, cx);
        }
        self.focus_drawn = window
            .focused(cx)
            .filter(|_| root_focus.contains_focused(window, cx));
        let look = self.look(window, cx);
        let ch = look.chrome;
        if self.catalogue.is_none() {
            self.follow_page_tone_hint(ch.dark);
        }
        if let Some(focus) = self.focus_after.take() {
            window.focus(&focus, cx);
        }
        // The tour's targets note where they are laid out again (#218).
        let touring = self.catalogue.is_none() && self.session.tour().is_running();
        self.tour_ui.begin_frame(touring);
        if self.catalogue.is_none() {
            // Search results and other jobs' events arrive before the Effects they push are
            // applied.
            self.poll_jobs(window, cx);
            self.ensure_dock(window, cx);
            self.floating_main_frame(window, cx);
            self.apply_effects(window, cx);
        }
        self.forget_closed_panes();
        if self.catalogue.is_none() {
            self.settings_frame(window, cx);
        }
        #[cfg(feature = "test-support")]
        {
            reading::observed::begin_frame();
            comparison::observed::clear();
            workspace::observed::begin_frame();
        }
        if self.catalogue.is_none() {
            self.library_frame(None, &look, window, cx);
        }
        // What the pointer did in the panes (the reference preview, the right-click menu) is
        // taken before the overlays are built, so they show it in this frame.
        self.sync_panes(&look, cx);
        self.footnotes_frame(None, window, cx);
        self.contents_frame(None, window, cx);
        // A Note card's reference under the pointer previews it (#395).
        self.notes_frame(None, cx);
        // The Link sets the panes moved follow in this same frame (#19).
        self.apply_effects(window, cx);
        // The Text Comparisons compare where their Tabs now are (#393).
        if self.catalogue.is_none() {
            self.sync_comparisons(&look, cx);
        }
        // After the Effects: a Search Tab opened, floated, docked or rebuilt in this frame gets
        // its Tool before its view draws.
        if self.catalogue.is_none() {
            self.sync_search_tools(None, window, cx);
            self.sync_settings_pages(None, window, cx);
            // A card being edited saves a moment after typing stops, or at once when its Tab
            // is covered (#395).
            self.notes_after_frame(cx);
            self.release_hidden_card_editor(window, cx);
            // Each frame, as the egui Shell's `ui` ends with `save_session`: where the Tabs
            // are scrolled and History's Visits are written within a second, and History's day
            // headings and Reading plans' today move on after midnight.
            self.save_last_session_soon(cx);
        }
        // F6's Toolbar stop is drawn again this frame (not at all while Auto-hidden).
        self.areas.toolbar_drawn = false;
        let menu_bar = self.menu_bar(&look, window, cx);
        let size = window.viewport_size();
        let side_room = size.height.as_f32() - look.pt(tokens::TITLE_BAR_HEIGHT);
        let docked = |s: &mut Self, edge, room, window: &mut Window, cx: &mut Context<Self>| {
            if s.catalogue.is_some() {
                None
            } else {
                s.docked_toolbar(edge, room, &look, window, cx)
            }
        };
        let left = docked(
            self,
            obs_engine::ToolbarPosition::Left,
            side_room,
            window,
            cx,
        );
        let right = docked(
            self,
            obs_engine::ToolbarPosition::Right,
            side_room,
            window,
            cx,
        );
        let bottom = docked(
            self,
            obs_engine::ToolbarPosition::Bottom,
            size.width.as_f32(),
            window,
            cx,
        );
        // After the dock, so its prepaint sees where this frame lays every Panel out.
        let motion = self
            .catalogue
            .is_none()
            .then(|| self.panel_motion_layer(&look));
        // The Panel separators from the keyboard (#398), in the Tab order after the Panels; a
        // floating window gone takes what they kept for it.
        let open: Vec<obs_engine::WindowId> = self.windows.docks.iter().map(|d| d.id).collect();
        self.separators.keep_windows(&open);
        let separators = match (&self.catalogue, self.dock.clone()) {
            (None, Some(dock)) => self.separators.elements(None, &dock, &look, cx),
            _ => Vec::new(),
        };
        let mut overlays: Vec<gpui_kit::AnyElement> = Vec::new();
        if self.catalogue.is_none() {
            overlays.extend(self.auto_hidden_toolbar(&look, window, cx));
        }
        // Where a Resource dragged out of the Library pane would land (#478), and where what is
        // dragged across the Workspace would (#216).
        overlays.extend(self.library_drop_mark(&look, cx));
        overlays.extend(self.workspace_drop_mark(None, &look, cx));
        overlays.extend(self.overlays(&look, window, cx));
        overlays.extend(self.library_overlays(&look, window, cx));
        // The selection toolbar and the Note preview (#382).
        overlays.extend(self.annotation_overlays(None, &look, cx));
        // The popup Note editor, the Move Note box and Copy verses (#395).
        overlays.extend(self.note_overlays(None, &look, window, cx));
        overlays.extend(self.command_box_dropdown(&look, window, cx));
        overlays.extend(self.customize_window(&look, window, cx));
        overlays.extend(self.appearance_windows(&look));
        overlays.extend(self.save_dragged_color_when_let_go(cx));
        overlays.extend(self.notices_overlay(&look, window, cx));
        overlays.extend(self.report_problem_window(&look, window, cx));
        // A dialog that closed gives the keyboard back (#432).
        let closed = (self.dialog_keyboard).closed(None, Some(&root_focus), window, cx);
        for back in closed {
            self.give_keyboard_back(back, window, cx);
        }
        // Last: laid out after every part of the window it can point at.
        if touring {
            overlays.extend(self.coach_mark(&look, window, cx));
        }
        // `OBS_SCRIPT` and the rest run on the frame just drawn, before the next (#400).
        self.ask_automation(window, cx);
        div()
            .track_focus(&root_focus)
            .relative()
            .size_full()
            // The Tab switcher's Esc, the tour's (#218) and a Footnote popover's (#208), before
            // any control's own keys; then shortcuts and keyboard navigation (#215, #386), after
            // the focused control's own key bindings.
            .capture_key_down(
                cx.listener(|s, ev, window, cx| s.capture_key_down(None, ev, window, cx)),
            )
            .on_key_down(cx.listener(|s, ev, window, cx| s.key_down(ev, window, cx)))
            .on_modifiers_changed(cx.listener(|s, ev, _, cx| s.modifiers_changed(ev, cx)))
            // A Resource file dropped on the window from the system joins the library (#389).
            .on_drop(cx.listener(|s, paths: &gpui_kit::ExternalPaths, _, cx| {
                s.files_dropped(paths.paths(), cx);
            }))
            .flex()
            .flex_col()
            .bg(tokens::rgba(ch.shell))
            .font_family(look.interface_family.clone())
            .font_weight(look.interface_weight)
            .text_size(px(look.pt(tokens::text::BODY)))
            .text_color(tokens::rgba(ch.ink))
            .child(menu_bar)
            .map(|this| match &self.catalogue {
                Some(catalogue) => {
                    this.child(div().flex_1().min_h(px(0.0)).child(catalogue.clone()))
                }
                // The Workspace (#385): the engine's Panels and Tabs in the dock, between the
                // toolbar's side columns (#141).
                None => this.child(
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .flex()
                        .flex_row()
                        .children(left)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .h_full()
                                .p(px(look.pt(tokens::space::XS)))
                                .children(self.dock.clone()),
                        )
                        .children(right),
                ),
            })
            .children(bottom)
            .children(motion)
            .children(separators)
            .children(overlays)
            // A Tab dragged out of the window floats (#388).
            .child(Self::drag_out_watcher(cx.weak_entity(), None))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, _, _| {
                        if painted.get().is_none() {
                            painted.set(Some(Instant::now()));
                        }
                        #[cfg(feature = "bench")]
                        last_painted.set(Some(Instant::now()));
                    },
                )
                .absolute()
                .size(px(0.0)),
            )
    }
}

/// The main window's options: `bounds` (the app's default size, centred, when `None`) and
/// the app's title.
pub fn main_window_options(bounds: Option<Bounds<gpui_kit::Pixels>>, cx: &App) -> WindowOptions {
    let bounds = bounds.unwrap_or_else(|| {
        Bounds::centered(
            None,
            size(px(tokens::WINDOW_WIDTH), px(tokens::WINDOW_HEIGHT)),
            cx,
        )
    });
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // macOS (#297): the menu bar is the title bar; the window keeps its title (for the
        // Window menu, Mission Control, the Dock and VoiceOver) without showing it.
        titlebar: Some(TitlebarOptions {
            title: Some(APP_TITLE.into()),
            appears_transparent: menu_bar::UNIFIED_TITLE_BAR,
            traffic_light_position: menu_bar::UNIFIED_TITLE_BAR
                .then(|| menu_bar::traffic_light_position(tokens::TITLE_BAR_HEIGHT)),
        }),
        // Not slowed while a floating window has the keyboard (#388): a Link set led there
        // follows here at the display's rate.
        inactive_frame_interval: None,
        ..Default::default()
    }
}

/// Open the main window over `session` with `options` ([`main_window_options`]); [`install`]
/// must have run.
pub fn open_main_window(
    session: Session,
    options: WindowOptions,
    cx: &mut App,
) -> gpui_kit::Result<(AnyWindowHandle, Entity<Shell>)> {
    open_shell(session, options, false, cx)
}

/// Open the main window, with the component catalogue in place of the Workspace when
/// `catalogue` is set.
fn open_shell(
    session: Session,
    options: WindowOptions,
    catalogue: bool,
    cx: &mut App,
) -> gpui_kit::Result<(AnyWindowHandle, Entity<Shell>)> {
    gpui_kit::open_window(options, cx, move |window, cx| {
        let catalogue = catalogue.then(|| cx.new(|cx| catalogue::Catalogue::new(window, cx)));
        cx.new(|cx| {
            // Follow system draws in the window's appearance: redraw when it changes.
            cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                .detach();
            // The Tab switcher closes when the window loses the keyboard: Ctrl let go of
            // elsewhere never reaches it (#215).
            // Back in front (a click, Alt-Tab), its Tab is the focused one again (#388).
            // Quitting writes the Last session (as egui saves it on close): a floating window
            // moved just before is saved where it is (#388). macOS's Quit (Cmd+Q, `app_menu`)
            // quits with the main window open; closing the main window (the usual quit) releases the Shell first, before
            // the quit's shutdown, so its release writes it too.
            // A Note being written is saved first (#395); quitting cannot wait for one the
            // database refuses.
            cx.on_app_quit(|s: &mut Shell, _| {
                s.settle_note_editors();
                s.save_at_quit();
                async {}
            })
            .detach();
            cx.on_release(|s: &mut Shell, _| {
                s.settle_note_editors();
                s.save_at_quit();
            })
            .detach();
            // Closing the main window saves a Note being written, as if the keyboard had left
            // it; one that cannot be saved keeps the window open, its card shown (#395).
            let weak = cx.weak_entity();
            // macOS's Quit (Cmd+Q) asks the same of it, then quits.
            app_menu::quit_with(weak.clone(), cx);
            window.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |s, cx| s.may_close(cx)).unwrap_or(true)
            });
            cx.observe_window_activation(window, |s: &mut Shell, window, cx| {
                if !window.is_window_active() {
                    s.tab_switcher_window_left(None, cx);
                }
                if window.is_window_active() {
                    s.window_gained_keyboard(None, window, cx);
                }
            })
            .detach();
            Shell {
                catalogue,
                main_window: Some(window.window_handle()),
                ..Shell::new(session)
            }
        })
    })
}

/// `OBS_GPUI_CATALOGUE`: open the component catalogue instead of the Workspace; its value
/// (`Light`, `Dark`, `Sepia`, `High contrast`, `High contrast dark`) chooses the Look it opens
/// in, and `OBS_GPUI_ZOOM` its Interface size.
fn catalogue_look() -> Option<theme::Look> {
    let name = std::env::var("OBS_GPUI_CATALOGUE").ok()?;
    let zoom = std::env::var("OBS_GPUI_ZOOM")
        .ok()
        .and_then(|z| z.parse().ok())
        .unwrap_or(1.0);
    catalogue::look_named(&name, zoom).or_else(|| catalogue::look_named("Light", zoom))
}

/// `OBS_GPUI_READ=<resource id>[@<reference>]`: open that Resource in a Resource Tab at launch
/// (#380), at the reference when given (`kjv@Gen 1:1`); that run does not save the Last
/// session ([`Shell::read_at_launch`]).
fn reading_asked() -> Option<(String, Option<String>)> {
    let asked = std::env::var("OBS_GPUI_READ").ok()?;
    let (resource, reference) = match asked.split_once('@') {
        Some((r, at)) => (r.trim().to_string(), Some(at.trim().to_string())),
        None => (asked.trim().to_string(), None),
    };
    (!resource.is_empty()).then_some((resource, reference))
}

/// Open the app window over `launch`'s Session and run until it closes (or, for a smoke run,
/// until a frame has been drawn). `started` is when the process started, for the smoke run's
/// first-frame time. No installed fonts can be chosen, and Rich text is copied as plain text
/// ([`run_with`]).
pub fn run(launch: Launch, options: Options, started: Instant) -> Outcome {
    run_with(launch, options, SystemServices::default(), started)
}

/// [`run`], with what the desktop app supplies from the computer: its installed fonts and
/// its rich clipboard ([`SystemServices`]).
pub fn run_with(
    launch: Launch,
    options: Options,
    system: SystemServices,
    started: Instant,
) -> Outcome {
    run_observing(launch, options, system, started, |_, _, _| {})
}

/// [`run_with`], handing `opened` the Shell once its window is open, and whether the Last
/// session was restored (GPUI's scale run, `windowed_bench::scale_startup`, #459).
fn run_observing(
    launch: Launch,
    options: Options,
    system: SystemServices,
    started: Instant,
    opened: impl FnOnce(&Entity<Shell>, bool, &mut App) + 'static,
) -> Outcome {
    let mut opened = Some(opened);
    let outcome: Rc<Cell<Option<Outcome>>> = Rc::new(Cell::new(None));
    let result = outcome.clone();
    let Launch {
        session,
        problems,
        offer_starter,
        startup_resource,
    } = launch;
    let mut session = Some(session);
    let SystemServices {
        fonts: mut system_fonts,
        mut rich_clipboard,
    } = system;
    gpui_kit::application()
        .with_assets(icons::Assets)
        .run(move |cx: &mut App| {
            install(cx);
            if let Some(source) = system_fonts.take() {
                fonts::install_system_fonts(cx, source);
            }
            let Some(session) = session.take() else {
                return;
            };
            let catalogue_look = catalogue_look();
            let catalogue = catalogue_look.is_some();
            if let Some(look) = catalogue_look {
                theme::set_look(look, cx);
            }
            let window_options = main_window_options(None, cx);
            let (handle, shell) = match open_shell(session, window_options, catalogue, cx) {
                Ok(opened) => opened,
                Err(e) => {
                    result.set(Some(Outcome::WindowNotOpened(format!("{e:#}"))));
                    cx.quit();
                    return;
                }
            };
            if let Some(clipboard) = rich_clipboard.take() {
                shell.update(cx, |s, _| s.set_rich_clipboard(clipboard));
            }
            // The Workspace comes back as it was: the Last session, else the default one,
            // with what the launch shows over it (`Shell::show_launch`).
            let restored = !catalogue
                && shell.update(cx, |s, _| {
                    s.show_launch(&problems, offer_starter, startup_resource.as_deref())
                });
            // Smoke checks and screenshots (#400), as the egui app's.
            if !catalogue && let Some(automation) = automation::Automation::from_env() {
                let _ = cx.update_window(handle, |_, window, cx| {
                    automation::start(&shell, automation, window, cx)
                });
            }
            if let Some((resource, reference)) = reading_asked() {
                let opened = cx.update_window(handle, |_, window, cx| {
                    shell.update(cx, |s, cx| {
                        s.read_at_launch(&resource, reference.as_deref(), window, cx)
                    })
                });
                if let Ok(Err(e)) | Err(e) = opened.map_err(|e| e.to_string()) {
                    log::warn!("OBS_GPUI_READ: {e}");
                }
            }
            let painted = shell.read(cx).painted.clone();
            // Closing the main window (or the last window) quits the app: its floating
            // windows go with it (#388).
            let main = handle.window_id();
            cx.on_window_closed(move |cx, closed| {
                if closed == main || cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            if let Some(opened) = opened.take() {
                opened(&shell, restored, cx);
            }
            if options.smoke {
                let result = result.clone();
                cx.spawn(async move |cx| {
                    let opened_at = Instant::now();
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(100))
                            .await;
                        if let Some(at) = painted.get() {
                            result.set(Some(Outcome::SmokePassed {
                                first_frame: at.duration_since(started),
                            }));
                            break;
                        }
                        if opened_at.elapsed() > SMOKE_TIMEOUT {
                            result.set(Some(Outcome::SmokeFailed(format!(
                                "no frame was drawn within {} s",
                                SMOKE_TIMEOUT.as_secs()
                            ))));
                            break;
                        }
                    }
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
        });
    outcome.take().unwrap_or(Outcome::Closed)
}

#[cfg(feature = "test-support")]
thread_local! {
    static JOB_POLLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Tests: how many times this thread has applied the engine's job events
/// ([`Shell::poll_session_jobs`]).
#[cfg(feature = "test-support")]
pub fn job_polls() -> usize {
    JOB_POLLS.with(|c| c.get())
}
