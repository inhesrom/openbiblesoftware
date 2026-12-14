//! The Library Tab on GPUI (#46, #153, #302; the egui `shell/library_tab.rs` and
//! `shell/collections_ui.rs`).
//!
//! - Resources grouped by Resource type; within a type the rows are the Preferred order (★
//!   marks the first). Each row's abbreviation, title, language and licence badge sit in one
//!   column each ([`RowColumns`]); a narrow Panel drops the badge, then the language, before
//!   the title gets narrower than [`size::TITLE_MIN`], and a title that does not fit ends in
//!   "…", from the word the Filter matched when that was cut off ([`filter_match`]).
//! - The header's Filter box, the language chips and the Collection chips narrow the list
//!   together (`obs_engine::LibraryFilter`).
//! - A row's handle drags it to another place in the Preferred order: a line marks the gap it
//!   would drop into ([`drop_slot`]); Esc, or a drop well away from the rows of its type,
//!   cancels. Move up and Move down in the row's right-click menu (Shift+F10 from the
//!   keyboard) do the same from the keyboard.
//! - A click selects a row; a double-click, or Enter, opens it (Ctrl/Cmd: in a new split).
//! - Only the rows in view are drawn (#227); every row still has its place, for dragging.
//! - New Collection… and Edit… open the Collection window; Remove… asks first (the engine's
//!   `ConfirmRemove`). Both are the Shell's dialogs ([`LibraryUi`]).
//!
//! Every change runs an engine command, as in egui.

use std::collections::{BTreeMap, HashMap};

use gpui_kit::base::input::InputState;
use gpui_kit::base::{Button, FocusTrapElement as _, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, DispatchPhase, ElementId, Entity, FocusHandle,
    Focusable, Font, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Render, Role, ScrollHandle, SharedString, TextRun, WeakEntity, Window, anchored,
    canvas, deferred, div, fill, point, px,
};
use obs_engine::{
    Collection, LibraryFilter, LicenceClass, TabId, TabKind, language_name, licence_class,
    parse_rules,
};
use obs_model::{Manifest, ResourceType};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::drag_drop::{Dragged, WorkspaceDrag};
use crate::icons::Icon;
use crate::theme::{self, Look};
use crate::tokens::{radius, rgba, size, space, stroke, text};

/// Height of one Library row.
pub const ROW_H: f32 = size::ROW;
/// Width of the drag handle at the left of a row.
pub const HANDLE_W: f32 = size::HANDLE;
/// A Resource type's heading in the list: its text size, and the space above it.
const HEADER_SIZE: f32 = text::CAPTION;
const HEADER_GAP: f32 = space::S;
/// The space between two lines of the list (egui's item spacing).
const ITEM_GAP: f32 = space::S;
/// The space between a licence badge's edge and its text.
const BADGE_PAD: f32 = space::S;

/// The empty Library's button, and the missing-resource states' (#135).
pub const ADD_STARTER: &str = "Add the Starter library…";

/// What the empty Library says.
pub const EMPTY_LIBRARY: &str = "Your library is empty. Add the Starter library's open Bibles, \
                                 lexicons and reference books, import a file with Library → \
                                 Import…, or drop a .obr file on the window.";

/// What the Library says when the filter hides every row, and its button.
pub const NOTHING_MATCHES: &str = "Nothing matches the filter.";
pub const CLEAR_FILTER: &str = "Clear the filter";

/// The handle's tooltip.
pub const HANDLE_TIP: &str = "Drag to change the Preferred order";

/// The Collection chips' label, and their buttons.
pub const NEW_COLLECTION: &str = "New Collection…";
pub const EDIT_COLLECTION: &str = "Edit…";
pub const DELETE_COLLECTION: &str = "Delete";
pub const ALL_RESOURCES: &str = "All";

/// The row menu's name for a screen reader.
pub const ROW_MENU: &str = "Library row";

/// The rows' list's name for a screen reader.
pub const ROWS_LIST: &str = "Resources in the Library";

/// The Resource types in the order the Library lists them.
pub const RESOURCE_TYPES: [ResourceType; 6] = [
    ResourceType::Bible,
    ResourceType::Commentary,
    ResourceType::Lexicon,
    ResourceType::Dictionary,
    ResourceType::CrossReferenceSet,
    ResourceType::PeopleAndPlaces,
];

/// A Resource type's heading in the Library (the egui Shell's `type_name`).
pub fn type_name(t: ResourceType) -> &'static str {
    match t {
        ResourceType::Bible => "Bibles",
        ResourceType::Commentary => "Commentaries",
        ResourceType::Lexicon => "Lexicons",
        ResourceType::Dictionary => "Dictionaries",
        ResourceType::CrossReferenceSet => "Cross-references",
        ResourceType::PeopleAndPlaces => "People and places",
    }
}

/// A Resource type in the singular (About's subtitle).
pub fn type_singular(t: ResourceType) -> &'static str {
    match t {
        ResourceType::Bible => "Bible",
        ResourceType::Commentary => "Commentary",
        ResourceType::Lexicon => "Lexicon",
        ResourceType::Dictionary => "Dictionary",
        ResourceType::CrossReferenceSet => "Cross-reference set",
        ResourceType::PeopleAndPlaces => "People & places index",
    }
}

/// A short licence badge, from a conf's `DistributionLicense` or an SPDX id (the egui
/// `licence_badge_text`).
pub fn licence_badge_text(licence: Option<&str>) -> &'static str {
    let l = licence.unwrap_or_default().to_ascii_lowercase();
    if l.is_empty() {
        "Licence unknown"
    } else if l.contains("public domain") || l.contains("publicdomain") {
        "Public domain"
    } else if l.contains("cc0") {
        "CC0"
    } else if l.contains("by-nc") || l.contains("by nc") {
        "CC BY-NC"
    } else if l.contains("by-sa") || l.contains("by sa") {
        "CC BY-SA"
    } else if l.contains("by-nd") || l.contains("by nd") {
        "CC BY-ND"
    } else if l.contains("creative commons") || l.contains("cc by") || l.contains("cc-by") {
        "CC BY"
    } else if l.contains("gpl") {
        "GPL"
    } else if l.contains("non-commercial") || l.contains("noncommercial") {
        "Non-commercial"
    } else if l.contains("copyright") {
        "Copyrighted"
    } else {
        "Other licence"
    }
}

/// A short licence badge and its licence class (#134), from a conf's `DistributionLicense` or
/// an SPDX id.
pub fn licence_badge(licence: Option<&str>) -> (&'static str, LicenceClass) {
    let class = licence.map_or(LicenceClass::Unclear, licence_class);
    (licence_badge_text(licence), class)
}

/// A short licence badge and its class from a manifest's SPDX expression: "Public domain" for
/// `LicenseRef-PublicDomain` and SWORD's `LicenseRef-PD`, the raw id at most in a tooltip.
pub fn spdx_badge(spdx: &str) -> (&'static str, LicenceClass) {
    if spdx.contains("PublicDomain") || spdx.split_whitespace().any(|t| t == "LicenseRef-PD") {
        licence_badge(Some("public domain"))
    } else if spdx == obs_model::LICENSE_UNKNOWN {
        licence_badge(None)
    } else {
        licence_badge(Some(spdx).filter(|s| !s.is_empty()))
    }
}

/// A licence class's colour role: Free to share verdigris, Free for personal use the warning
/// colour, unclear muted.
pub fn licence_class_colour(class: LicenceClass, look: &Look) -> obs_engine::Rgb {
    match class {
        LicenceClass::FreeToShare => look.chrome.verdigris,
        LicenceClass::PersonalUse => look.chrome.warn,
        LicenceClass::Unclear => look.chrome.muted,
    }
}

/// A licence in words, for About and Credits (LIBRARY-8): "Public domain" for every spelling
/// of it, a Creative Commons id as its name ("CC BY 4.0"), "Unknown" for none; a SWORD
/// download's `LicenseRef-` id as its Library row badge reads; any other id as it is.
pub fn licence_name(spdx: &str) -> String {
    if spdx.is_empty() || spdx == obs_model::LICENSE_UNKNOWN {
        return "Unknown".to_string();
    }
    if spdx_badge(spdx).0 == "Public domain" {
        return "Public domain".to_string();
    }
    if let Some(rest) = spdx.strip_prefix("CC0") {
        return format!("CC0 {}", rest.trim_start_matches('-'))
            .trim_end()
            .to_string();
    }
    if let Some(rest) = spdx.strip_prefix("CC-") {
        let (terms, version) = match rest.rsplit_once('-') {
            Some((terms, v)) if v.chars().all(|c| c.is_ascii_digit() || c == '.') => (terms, v),
            _ => (rest, ""),
        };
        return format!("CC {terms} {version}").trim_end().to_string();
    }
    if spdx.starts_with("LicenseRef-") {
        return spdx_badge(spdx).0.to_string();
    }
    spdx.to_string()
}

/// A row's language: its name, as the chips say it, never its code (LIBRARY-9); nothing for a
/// Resource whose language is not known (`und`), which its hover, its chip and About name
/// "Unknown language".
pub fn row_language(tag: &str) -> &str {
    if tag.is_empty() || tag == "und" {
        ""
    } else {
        language_name(tag)
    }
}

/// Where the Filter's `needle` (lower case) first matches in `title`, ignoring case: the
/// match's end, in chars, and the title from the start of the word it is in.
pub fn filter_match<'t>(title: &'t str, needle: &str) -> Option<(usize, &'t str)> {
    if needle.is_empty() {
        return None;
    }
    let (chars_before, (at, _)) = title
        .char_indices()
        .enumerate()
        .find(|(_, (i, _))| title[*i..].to_lowercase().starts_with(needle))?;
    let word = title[..at].rfind(char::is_whitespace).map_or(0, |w| {
        w + title[w..].chars().next().map_or(0, char::len_utf8)
    });
    Some((chars_before + needle.chars().count(), &title[word..]))
}

/// An x range from a row's left edge, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub min: f32,
    pub max: f32,
}

impl Span {
    pub fn new(min: f32, max: f32) -> Self {
        Self { min, max }
    }

    pub fn span(&self) -> f32 {
        self.max - self.min
    }
}

/// The widest abbreviation, language and licence badge among some Library rows, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Widest {
    pub abbreviation: f32,
    pub language: f32,
    pub badge: f32,
}

/// Where the parts of the Library rows in view go (#302): one abbreviation, title, language
/// and licence badge column for every row, so they line up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowColumns {
    pub abbreviation: Span,
    pub title: Span,
    pub language: Option<Span>,
    pub badge: Option<Span>,
}

impl RowColumns {
    /// The columns of rows `width` points wide whose widest parts are `widest`.
    pub fn fit(widest: Widest, width: f32) -> Self {
        let left = HANDLE_W + space::XL;
        let right = (width - space::XS).max(left);
        // The abbreviation yields to the title, down to a short abbreviation's width.
        let room = right - left;
        let abbreviation = Span::new(
            left,
            left + widest
                .abbreviation
                .min(size::FIELD_NARROW)
                .min((room - space::M - size::TITLE_MIN).max(size::FIELD_NUMBER)),
        );
        let title_left = abbreviation.max + space::M;
        // A column's width with the gap before it; an empty column takes none.
        let with_gap = |w: f32| if w > 0.0 { w + space::M } else { 0.0 };
        let fits = |taken: f32| right - taken - title_left >= size::TITLE_MIN;
        let language_w = with_gap(widest.language);
        let badge_w = with_gap(widest.badge);
        let (language, badge) = if fits(language_w + badge_w) {
            (language_w > 0.0, badge_w > 0.0)
        } else {
            (language_w > 0.0 && fits(language_w), false)
        };
        let mut end = right;
        let badge = badge.then(|| {
            let r = Span::new(end - widest.badge, end);
            end = r.min - space::M;
            r
        });
        let language = language.then(|| {
            let r = Span::new(end - widest.language, end);
            end = r.min - space::M;
            r
        });
        RowColumns {
            abbreviation,
            title: Span::new(title_left, end.max(title_left)),
            language,
            badge,
        }
    }
}

/// A rectangle in window points (a row as laid out, the list's visible region).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Area {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    fn center_y(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }
}

/// One row as laid out this frame, for working out where a dragged row lands.
#[derive(Clone, Debug, PartialEq)]
pub struct RowSpot {
    pub id: String,
    pub ty: ResourceType,
    /// Position within its type in the full (unfiltered) Preferred order.
    pub position: usize,
    pub rect: Area,
}

/// Where a dragged row would drop.
#[derive(Clone, Debug, PartialEq)]
pub struct DropSlot {
    /// The row's position within its type once moved (the `to` of `library.move`).
    pub to: usize,
    /// Where the drop line is drawn: across the row, in the gap it would drop into.
    pub left: f32,
    pub right: f32,
    pub y: f32,
}

/// The gap a dragged row drops into: after every other row of its type whose centre is above
/// the pointer. `None` outside the Library's visible list (`region`), when that leaves the row
/// where it is, or when the pointer is more than a row away from the rows of its type.
pub fn drop_slot(
    rows: &[RowSpot],
    dragged: &str,
    (x, y): (f32, f32),
    region: Area,
    row_h: f32,
) -> Option<DropSlot> {
    if !region.contains(x, y) {
        return None;
    }
    let me = rows.iter().find(|r| r.id == dragged)?;
    let others: Vec<&RowSpot> = rows
        .iter()
        .filter(|r| r.ty == me.ty && r.id != dragged)
        .collect();
    let (first, last) = (others.first()?, others.last()?);
    let top = first.rect.top.min(me.rect.top);
    let bottom = last.rect.bottom.max(me.rect.bottom);
    if y < top - row_h || y > bottom + row_h {
        return None;
    }
    let slot = others.iter().filter(|r| r.rect.center_y() < y).count();
    let (before, after) = (slot.checked_sub(1).map(|i| others[i]), others.get(slot));
    // A position in the full Preferred order of the type; rows hidden by the filter between
    // `before` and `after` stay above the dropped row.
    let at = after.map_or(last.position + 1, |r| r.position);
    let to = if me.position < at { at - 1 } else { at };
    if to == me.position {
        return None;
    }
    let line = match (before, after) {
        (Some(a), Some(b)) => (a.rect.bottom + b.rect.top) / 2.0,
        (None, Some(b)) => b.rect.top,
        (Some(a), None) => a.rect.bottom,
        (None, None) => return None,
    };
    Some(DropSlot {
        to,
        left: me.rect.left,
        right: me.rect.right,
        y: line,
    })
}

/// `text`'s width on one line in the Interface font at `size` points, in points.
pub(crate) fn text_width(window: &Window, look: &Look, text: &str, size: f32) -> f32 {
    shaped(window, look, text, size).map_or(0.0, |l| f32::from(l.width) / look.zoom)
}

fn shaped(window: &Window, look: &Look, text: &str, size: f32) -> Option<gpui_kit::ShapedLine> {
    if text.is_empty() {
        return None;
    }
    let font = Font {
        weight: look.interface_weight,
        ..gpui_kit::font(SharedString::from(look.interface_family.clone()))
    };
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui_kit::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    Some(window.text_system().shape_line(
        SharedString::from(text.to_string()),
        px(look.pt(size)),
        &[run],
        None,
    ))
}

/// `text` cut to `width` points with "…" at its end when it does not fit (never mid-letter),
/// and whether it was cut: the egui `components::elided`.
pub fn elided(window: &Window, look: &Look, text: &str, size: f32, width: f32) -> (String, bool) {
    let Some(line) = shaped(window, look, text, size) else {
        return (String::new(), false);
    };
    if f32::from(line.width) / look.zoom <= width + 0.01 {
        return (text.to_string(), false);
    }
    let ellipsis = text_width(window, look, "…", size);
    let room = (width - ellipsis).max(0.0);
    let mut cut = line
        .index_for_x(px(room * look.zoom))
        .unwrap_or(text.len())
        .min(text.len());
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    (format!("{}…", &text[..cut]), true)
}

/// One line of the list: a Resource type's heading, or a row.
#[derive(Clone, Copy)]
enum Item {
    Header(ResourceType),
    Row,
}

/// A row in view, as it is drawn.
struct ShownRow {
    id: String,
    abbreviation: String,
    title: String,
    language: String,
    language_tag: String,
    licence: String,
    first: bool,
    top: f32,
}

/// What a row menu item does.
type MenuAction = Box<dyn Fn(&mut LibraryTab, &mut Window, &mut Context<LibraryTab>)>;

/// The Resources of one type in the Collection window: id, label, chosen by hand.
type TypePicks = (ResourceType, Vec<(String, String, bool)>);

/// The right-click menu of a row: its Resource, where it opened, and whether its Collections
/// submenu is open.
#[derive(Clone, Debug, PartialEq)]
pub struct RowMenu {
    pub id: String,
    pub at: Point<Pixels>,
    pub collections: bool,
}

/// The list as painted, not merely the text in the header's Filter box.
#[cfg(feature = "bench")]
pub(crate) struct LibraryPaint {
    pub filter: String,
    pub first_row: Option<String>,
    pub matching_rows: usize,
    /// Content offset of the results when the filtered section is out of view.
    pub reveal_results: Option<Pixels>,
    pub bounds: Bounds<Pixels>,
    pub scroll_offset: Pixels,
    pub rendered_offset: Pixels,
    pub max_scroll: Pixels,
    pub scroll: ScrollHandle,
    pub wheel_reached_list: Option<std::rc::Rc<std::cell::Cell<bool>>>,
    pub at: std::time::Instant,
}

#[cfg(feature = "bench")]
pub(crate) type LibraryPaintProbe = std::rc::Rc<std::cell::RefCell<Option<LibraryPaint>>>;

/// One Library Tab's filter, selection, drag and row menu.
pub struct LibraryTab {
    shell: WeakEntity<Shell>,
    pub tab: TabId,
    focus: FocusHandle,
    /// The language chips that are on.
    pub languages: Vec<String>,
    /// The Collection chip that filters the list (#153).
    pub collection: Option<String>,
    /// The selected row, and the row whose handle is being dragged (resource ids).
    pub selected: Option<String>,
    pub dragging: Option<String>,
    /// Where the pointer is while a row is dragged, in window coordinates.
    pointer: Option<Point<Pixels>>,
    scroll: ScrollHandle,
    /// Every row's place last frame, and the list's visible region, in window points.
    rows: Vec<RowSpot>,
    region: Option<Area>,
    /// The list's width last frame, in points.
    width: f32,
    row_focus: HashMap<String, FocusHandle>,
    pub menu: Option<RowMenu>,
    menu_focus: FocusHandle,
    menu_items: Vec<FocusHandle>,
    menu_len: usize,
    #[cfg(feature = "bench")]
    paint_probe: Option<LibraryPaintProbe>,
}

impl LibraryTab {
    pub fn new(shell: WeakEntity<Shell>, tab: TabId, cx: &mut Context<Self>) -> Self {
        Self {
            shell,
            tab,
            focus: cx.focus_handle(),
            languages: Vec::new(),
            collection: None,
            selected: None,
            dragging: None,
            pointer: None,
            scroll: ScrollHandle::new(),
            rows: Vec::new(),
            region: None,
            width: 0.0,
            row_focus: HashMap::new(),
            menu: None,
            menu_focus: cx.focus_handle(),
            menu_items: Vec::new(),
            menu_len: 0,
            #[cfg(feature = "bench")]
            paint_probe: None,
        }
    }

    #[cfg(feature = "bench")]
    pub(crate) fn observe_paint(
        &mut self,
        probe: Option<LibraryPaintProbe>,
        cx: &mut Context<Self>,
    ) {
        self.paint_probe = probe;
        cx.notify();
    }

    /// The filter the list shows: the header's Filter box ([`Shell::tab_filter`]), the chips.
    pub fn library_filter(&self, cx: &App) -> LibraryFilter {
        let text = (self.shell.upgrade())
            .map_or_else(String::new, |s| s.read(cx).tab_filter(self.tab).to_string());
        LibraryFilter {
            text,
            languages: self.languages.clone(),
            collection: self.collection.clone(),
        }
    }

    /// Every row's place in the last frame, in window points (tests: where to drag).
    pub fn row_spots(&self) -> &[RowSpot] {
        &self.rows
    }

    /// Tests: how many rows have a focus handle kept for them.
    #[cfg(feature = "test-support")]
    pub fn row_focus_count(&self) -> usize {
        self.row_focus.len()
    }

    /// Run command `id` in the Shell, with this Tab focused (the egui `user_focused`).
    fn run(&self, cx: &mut App, id: &'static str, params: Value) {
        let shell = self.shell.clone();
        let tab = self.tab;
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    s.session_mut().workspace.user_focused(tab);
                    s.run_in(cx, id, &params);
                });
            }
        });
    }

    fn open(&self, id: &str, split: bool, cx: &mut App) {
        self.run(cx, "resource.open", json!({ "id": id, "split": split }));
    }

    fn row_focus(&mut self, id: &str, cx: &mut Context<Self>) -> FocusHandle {
        self.row_focus
            .entry(id.to_string())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    fn menu_item_focus(&mut self, i: usize, cx: &mut Context<Self>) -> FocusHandle {
        while self.menu_items.len() <= i {
            self.menu_items.push(cx.focus_handle());
        }
        self.menu_items[i].clone()
    }

    /// Open row `id`'s menu at `at`, with the keyboard on its first item.
    pub fn open_menu(
        &mut self,
        id: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = Some(id.clone());
        self.menu = Some(RowMenu {
            id,
            at,
            collections: false,
        });
        let first = self.menu_item_focus(0, cx);
        window.focus(&first, cx);
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take() {
            let back = self.row_focus(&menu.id, cx);
            window.focus(&back, cx);
        }
        cx.notify();
    }

    /// The row that has the keyboard.
    fn focused_row(&self, window: &Window) -> Option<String> {
        self.row_focus
            .iter()
            .find(|(_, f)| f.is_focused(window))
            .map(|(id, _)| id.clone())
    }

    /// A key in the Tab: Esc cancels a drag; Enter opens the selected row while the Tab itself
    /// has the keyboard (nothing inside it: egui's `focused().is_none()`), Ctrl/Cmd+Enter a
    /// focused row in a new split; Shift+F10 opens the focused row's menu, or the selected
    /// row's while the Tab itself has the keyboard.
    fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.key == "escape" && self.dragging.is_some() {
            self.dragging = None;
            self.pointer = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if k.key == "f10" && k.modifiers.shift {
            let tab_has_keys = self.focus.is_focused(window);
            let row = self
                .focused_row(window)
                .or_else(|| self.selected.clone().filter(|_| tab_has_keys));
            if let Some(id) = row {
                let at = self
                    .rows
                    .iter()
                    .find(|r| r.id == id)
                    .map(|r| point(px(r.rect.left + HANDLE_W), px(r.rect.bottom)))
                    .unwrap_or_default();
                self.open_menu(id, at, window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if k.key == "enter" && self.menu.is_none() {
            let split = crate::workspace::command_held(&k.modifiers);
            // A focused row's Button opens it on a plain Enter, but ignores a held modifier.
            let row = match self.focused_row(window) {
                Some(id) => split.then_some(id),
                None => self
                    .selected
                    .clone()
                    .filter(|_| self.focus.is_focused(window)),
            };
            if let Some(id) = row {
                self.open(&id, split, cx);
                cx.stop_propagation();
            }
        }
    }

    /// A key in the open row menu: Esc closes it (its submenu first), Up and Down move.
    fn menu_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.menu_len.min(self.menu_items.len());
        let at = self.menu_items[..n]
            .iter()
            .position(|f| f.is_focused(window));
        let next = match (ev.keystroke.key.as_str(), at) {
            ("escape", _) => {
                if let Some(m) = self.menu.as_mut().filter(|m| m.collections) {
                    m.collections = false;
                    let item = self.menu_item_focus(2, cx);
                    window.focus(&item, cx);
                    cx.notify();
                } else {
                    self.close_menu(window, cx);
                }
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
        let item = self.menu_items[next].clone();
        window.focus(&item, cx);
        cx.stop_propagation();
    }

    /// The dragged row was let go at `at`: it moves there when that is a drop slot.
    fn drop_at(&mut self, at: Point<Pixels>, zoom: f32, cx: &mut Context<Self>) {
        let Some(id) = self.dragging.take() else {
            return;
        };
        self.pointer = None;
        if let Some(region) = self.region
            && let Some(slot) = drop_slot(
                &self.rows,
                &id,
                (f32::from(at.x), f32::from(at.y)),
                region,
                ROW_H * zoom,
            )
        {
            self.run(cx, "library.move", json!({ "id": id, "to": slot.to }));
        } else {
            let shell = self.shell.clone();
            let tab = self.tab;
            cx.defer(move |cx| {
                if let Some(shell) = shell.upgrade() {
                    shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tab));
                }
            });
        }
        cx.notify();
    }
}

impl Focusable for LibraryTab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What a frame of the Library shows, read from the Session once.
struct Seen {
    empty: bool,
    languages: Vec<String>,
    collections: Vec<String>,
    items: Vec<Item>,
    shown: Vec<ShownRow>,
    total: f32,
    widest: Widest,
    /// Every row's id, type, position and top, in list points.
    spots: Vec<(String, ResourceType, usize, f32)>,
}

impl Render for LibraryTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let zoom = look.zoom;
        let header_h = HEADER_GAP + text::CAPTION_LINE + ITEM_GAP;
        let row_h = ROW_H + ITEM_GAP;
        // The list's viewport last frame, in list points.
        let bounds = self.scroll.bounds();
        let offset = -f32::from(self.scroll.offset().y) / zoom;
        let view_h = if bounds.size.height > px(0.0) {
            f32::from(bounds.size.height) / zoom
        } else {
            f32::from(window.viewport_size().height) / zoom
        };
        let seen = {
            let s = shell.read(cx).session();
            let lib = &s.library;
            let languages: Vec<String> = lib.languages().iter().map(|l| l.to_string()).collect();
            // Removal can retire a chip, or a Collection: never leave a filter on invisibly.
            self.languages.retain(|l| languages.contains(l));
            if self
                .collection
                .as_ref()
                .is_some_and(|c| lib.collection(c).is_none())
            {
                self.collection = None;
            }
            let filter = self.library_filter(cx);
            let mut items = Vec::new();
            let mut top = 0.0;
            let mut shown = Vec::new();
            let mut spots = Vec::new();
            let mut widest = Widest::default();
            let in_view = |top: f32, h: f32| top + h > offset && top < offset + view_h;
            for ty in RESOURCE_TYPES {
                let rows: Vec<(usize, &Manifest)> = lib
                    .of_type(ty)
                    .enumerate()
                    .filter(|(_, e)| filter.matches_in(lib, &e.manifest))
                    .map(|(position, e)| (position, &e.manifest))
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                items.push(Item::Header(ty));
                top += header_h;
                for (position, m) in rows {
                    items.push(Item::Row);
                    spots.push((m.resource_id.clone(), ty, position, top));
                    let dragged = self.dragging.as_deref() == Some(m.resource_id.as_str());
                    if in_view(top, row_h) || dragged {
                        let (badge, _) = spdx_badge(&m.license);
                        widest.abbreviation = widest.abbreviation.max(text_width(
                            window,
                            &look,
                            &m.abbreviation,
                            text::BODY,
                        ));
                        widest.language = widest.language.max(text_width(
                            window,
                            &look,
                            row_language(&m.language),
                            text::SMALL,
                        ));
                        widest.badge = widest
                            .badge
                            .max(text_width(window, &look, badge, text::CAPTION) + 2.0 * BADGE_PAD);
                        shown.push(ShownRow {
                            id: m.resource_id.clone(),
                            abbreviation: m.abbreviation.clone(),
                            title: m.title.clone(),
                            language: row_language(&m.language).to_string(),
                            language_tag: m.language.clone(),
                            licence: m.license.clone(),
                            first: position == 0,
                            top,
                        });
                    }
                    top += row_h;
                }
            }
            Seen {
                empty: lib.entries().is_empty(),
                languages,
                collections: lib.collections().iter().map(|c| c.name.clone()).collect(),
                items,
                shown,
                total: (top - ITEM_GAP).max(0.0),
                widest,
                spots,
            }
        };
        // Focus is kept only for the rows the list has (each row it ever drew would pile up).
        let listed: std::collections::HashSet<&str> =
            seen.spots.iter().map(|(id, ..)| id.as_str()).collect();
        self.row_focus.retain(|id, _| listed.contains(id.as_str()));
        let ch = look.chrome;
        if seen.empty {
            let this = cx.entity().downgrade();
            let starter = components::button("library-add-starter", ADD_STARTER, &look).on_click(
                move |_, _, cx| {
                    if let Some(t) = this.upgrade() {
                        t.update(cx, |t, cx| t.run(cx, "library.starter", json!({})));
                    }
                },
            );
            return components::page(&look)
                .id(("library", self.tab.0))
                .size_full()
                .bg(rgba(ch.field))
                .child(components::empty_state(EMPTY_LIBRARY, starter, &look))
                .into_any_element();
        }
        // Rows in window points, for drags.
        let origin = bounds.origin;
        let list_top = f32::from(origin.y) - offset * zoom;
        let left = f32::from(origin.x);
        let right = left + f32::from(bounds.size.width);
        self.rows = seen
            .spots
            .iter()
            .map(|(id, ty, position, top)| RowSpot {
                id: id.clone(),
                ty: *ty,
                position: *position,
                rect: Area {
                    left,
                    top: list_top + top * zoom,
                    right,
                    bottom: list_top + (top + ROW_H) * zoom,
                },
            })
            .collect();
        self.region = (bounds.size.height > px(0.0)).then(|| Area {
            left,
            top: f32::from(origin.y),
            right,
            bottom: f32::from(origin.y + bounds.size.height),
        });
        let chips = self.language_chips(&seen.languages, &look, cx);
        let bar = self.collections_bar(&seen.collections, &look, cx);
        let list = if seen.items.is_empty() {
            let this = cx.entity().downgrade();
            let clear = components::button("library-clear-filter", CLEAR_FILTER, &look).on_click(
                move |_, _, cx| {
                    if let Some(t) = this.upgrade() {
                        let tab = t.read(cx).tab;
                        if let Some(shell) = t.read(cx).shell.upgrade() {
                            shell.update(cx, |s, cx| {
                                s.set_tab_filter(tab, "");
                                cx.notify();
                            });
                        }
                        t.update(cx, |t, cx| {
                            t.languages.clear();
                            t.collection = None;
                            cx.notify();
                        });
                    }
                },
            );
            components::empty_state(NOTHING_MATCHES, clear, &look).into_any_element()
        } else {
            self.rows_list(&seen, header_h, row_h, offset, view_h, &look, window, cx)
        };
        // The drag: a line marks the gap the row would drop into; the pointer is followed
        // outside the list too, and the drag ends with the button.
        let drag = self.dragging.clone().map(|id| {
            let me = cx.entity();
            let slot = self.pointer.zip(self.region).and_then(|(p, region)| {
                drop_slot(
                    &self.rows,
                    &id,
                    (f32::from(p.x), f32::from(p.y)),
                    region,
                    ROW_H * zoom,
                )
            });
            let lapis = rgba(ch.lapis);
            let thick = stroke::THICK * zoom;
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    if let Some(slot) = &slot {
                        window.paint_quad(fill(
                            Bounds {
                                origin: point(px(slot.left), px(slot.y - thick / 2.0)),
                                size: gpui_kit::size(px(slot.right - slot.left), px(thick)),
                            },
                            lapis,
                        ));
                    }
                    let moved = me.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        moved.update(cx, |t, cx| {
                            if ev.pressed_button == Some(MouseButton::Left) {
                                t.pointer = Some(ev.position);
                            } else {
                                // The button came up where it was not heard.
                                t.dragging = None;
                                t.pointer = None;
                            }
                            cx.notify();
                        });
                    });
                    let up = me.clone();
                    window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                        if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                            return;
                        }
                        up.update(cx, |t, cx| t.drop_at(ev.position, zoom, cx));
                    });
                },
            )
            .absolute()
            .size_full()
        });
        let menu = self.row_menu(&look, cx);
        #[cfg(feature = "bench")]
        let paint_probe = self.paint_probe.as_ref().map(|probe| {
            let probe = probe.clone();
            let filter = shell.read(cx).tab_filter(self.tab).to_string();
            let first_row = seen.shown.first().map(|row| row.id.clone());
            let matching_rows = seen.spots.len();
            let scroll = self.scroll.clone();
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let bounds = bounds.intersect(&window.content_mask().bounds);
                    if bounds.size.width > px(0.0)
                        && bounds.size.height > px(0.0)
                        && (matching_rows == 0 || first_row.is_some())
                    {
                        let list_bounds = scroll.bounds().intersect(&window.content_mask().bounds);
                        probe.replace(Some(LibraryPaint {
                            filter,
                            first_row,
                            matching_rows,
                            reveal_results: None,
                            bounds: if matching_rows > 0 {
                                list_bounds
                            } else {
                                bounds
                            },
                            scroll_offset: scroll.offset().y,
                            rendered_offset: px(-offset * zoom),
                            max_scroll: scroll.max_offset().y,
                            scroll,
                            wheel_reached_list: None,
                            at: std::time::Instant::now(),
                        }));
                    }
                },
            )
            .absolute()
            .inset_0()
        });
        let list = div()
            .mt(px(look.pt(space::XS)))
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(list);
        #[cfg(feature = "bench")]
        let list = if let Some(probe) = paint_probe {
            list.relative().child(probe)
        } else {
            list
        };
        // egui's `library_body`: on the page white (`components::page_frame`, the field), the
        // chips and the Collections row egui's item spacing apart, `space::XS` more before the
        // list (#476).
        components::page(&look)
            .id(("library", self.tab.0))
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(rgba(ch.field))
            .gap(px(look.pt(space::S)))
            .on_key_down(cx.listener(Self::key_down))
            .child(chips)
            .child(bar)
            .child(list)
            .children(drag)
            .children(menu)
            .into_any_element()
    }
}

impl LibraryTab {
    /// The language chips: each turns its language on or off; they add to each other, and
    /// with none on every language shows.
    fn language_chips(
        &self,
        languages: &[String],
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // egui's `horizontal_wrapped`: a control tall, its item spacing (`space::M`) apart.
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .min_h(px(look.pt(size::CONTROL)))
            .gap(px(look.pt(space::M)));
        for lang in languages {
            let on = self.languages.contains(lang);
            let l = lang.clone();
            row = row.child(
                library_chip(
                    SharedString::from(format!("library-language-{lang}")),
                    lang.clone(),
                    on,
                    look,
                )
                .with_tip(format!(
                    "Show {lang} Resources (chips add to each other; with none on, every \
                     language shows)"
                ))
                .on_click(cx.listener(move |t, _, _, cx| {
                    let mut f = LibraryFilter {
                        languages: std::mem::take(&mut t.languages),
                        ..LibraryFilter::default()
                    };
                    f.toggle_language(&l);
                    t.languages = f.languages;
                    t.focus_tab(cx);
                    cx.notify();
                })),
            );
        }
        row.into_any_element()
    }

    /// The Tab becomes the focused one (a chip, a drag).
    fn focus_tab(&self, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        let tab = self.tab;
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tab));
            }
        });
    }

    /// The Collection chips (#153): each filters the list to its Resources (one at a time; All
    /// shows every Resource), then New Collection…, and Edit… and Delete for the chosen one.
    fn collections_bar(
        &self,
        collections: &[String],
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .min_h(px(look.pt(size::CONTROL)))
            .gap(px(look.pt(space::M)))
            .child(components::hint("Collections", look).test_text("Collections"));
        if !collections.is_empty() {
            row = row.child(
                library_chip(
                    "library-collection-all",
                    ALL_RESOURCES,
                    self.collection.is_none(),
                    look,
                )
                .with_tip("Show every Resource")
                .on_click(cx.listener(|t, _, _, cx| {
                    t.collection = None;
                    t.focus_tab(cx);
                    cx.notify();
                })),
            );
        }
        for name in collections {
            let on = self.collection.as_deref() == Some(name.as_str());
            let n = name.clone();
            row = row.child(
                library_chip(
                    SharedString::from(format!("library-collection-{name}")),
                    name.clone(),
                    on,
                    look,
                )
                .with_tip(format!("Show only the Resources in {name}"))
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.collection = (!on).then(|| n.clone());
                    t.focus_tab(cx);
                    cx.notify();
                })),
            );
        }
        let shell = self.shell.clone();
        let tab = self.tab;
        row = row.child(
            small_button("library-new-collection", NEW_COLLECTION, look)
                .with_tip(
                    "Save a set of Resources, chosen by hand or by rule, to search, to filter the \
                     Passage Guide's Commentaries, or to filter the Library",
                )
                .on_click(move |_, window, cx| {
                    let shell = shell.clone();
                    with_shell(&shell, tab, window, cx, |s, window, cx| {
                        s.open_collection_editor(None, window, cx);
                    });
                }),
        );
        if let Some(name) = self.collection.clone() {
            let shell = self.shell.clone();
            let edit = name.clone();
            row = row.child(
                small_button("library-edit-collection", EDIT_COLLECTION, look).on_click(
                    move |_, window, cx| {
                        let edit = edit.clone();
                        with_shell(&shell, tab, window, cx, move |s, window, cx| {
                            s.open_collection_editor(Some(&edit), window, cx);
                        });
                    },
                ),
            );
            let shell = self.shell.clone();
            row = row.child(
                small_button("library-delete-collection", DELETE_COLLECTION, look)
                    .with_tip("Delete this Collection (its Resources stay in the Library)")
                    .on_click(move |_, window, cx| {
                        let name = name.clone();
                        with_shell(&shell, tab, window, cx, move |s, _, cx| {
                            if s.run_in(cx, "collection.delete", &json!({ "name": name }))
                                .is_some()
                            {
                                s.show_toast(format!("Deleted the Collection “{name}”"), cx);
                            }
                        });
                    }),
            );
        }
        row.into_any_element()
    }

    /// The list: a heading for each Resource type and its rows, only those in view drawn.
    #[allow(clippy::too_many_arguments)]
    fn rows_list(
        &mut self,
        seen: &Seen,
        header_h: f32,
        row_h: f32,
        offset: f32,
        view_h: f32,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = look.zoom;
        let ch = look.chrome;
        let width = if self.width > 0.0 {
            self.width
        } else {
            f32::from(window.viewport_size().width) / zoom / 2.0
        };
        let columns = RowColumns::fit(seen.widest, width);
        let needle = (self.shell.upgrade()).map_or_else(String::new, |s| {
            s.read(cx).tab_filter(self.tab).trim().to_lowercase()
        });
        let mut content = div().relative().w_full().h(px(seen.total * zoom));
        // The headings in view.
        let mut top = 0.0;
        for item in &seen.items {
            let h = match item {
                Item::Header(_) => header_h,
                Item::Row => row_h,
            };
            if let Item::Header(ty) = item
                && top + h > offset
                && top < offset + view_h
            {
                let name = type_name(*ty).to_uppercase();
                content = content.child(
                    div()
                        .id(SharedString::from(format!("library-heading-{name}")))
                        .absolute()
                        .left_0()
                        .top(px((top + HEADER_GAP) * zoom))
                        .role(Role::Heading)
                        .aria_label(SharedString::from(name.clone()))
                        .text_size(px(look.pt(HEADER_SIZE)))
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .text_color(rgba(ch.muted))
                        .child(name.clone())
                        .test_text(name),
                );
            }
            top += h;
        }
        for row in &seen.shown {
            let el = self.row(row, &columns, &needle, look, window, cx);
            content = content.child(el);
        }
        // The list's width, for the columns.
        let me = cx.entity();
        let measure = canvas(
            move |bounds, _, cx| {
                let w = f32::from(bounds.size.width) / zoom;
                me.update(cx, |t, cx| {
                    if (t.width - w).abs() > 0.5 {
                        t.width = w;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        div()
            .id(("library-list", self.tab.0))
            .role(Role::List)
            .aria_label(ROWS_LIST)
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(measure)
            .child(content)
            .test_support()
            .into_any_element()
    }

    /// One row: [handle] [★] abbreviation, title, language, licence badge, in `columns`.
    fn row(
        &mut self,
        r: &ShownRow,
        columns: &RowColumns,
        needle: &str,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let zoom = look.zoom;
        let id = r.id.clone();
        let selected = self.selected.as_deref() == Some(id.as_str())
            || self.dragging.as_deref() == Some(id.as_str());
        let focus = self.row_focus(&id, cx);
        let at = |x: f32| px(x * zoom);
        let part = |column: Span, shown: String, size: f32, color| {
            div()
                .absolute()
                .left(at(column.min))
                .top_0()
                .h_full()
                .flex()
                .items_center()
                .whitespace_nowrap()
                .text_size(px(look.pt(size)))
                .text_color(rgba(color))
                .child(shown.clone())
                .test_text(shown)
        };
        let (abbreviation, _) = elided(
            window,
            look,
            &r.abbreviation,
            text::BODY,
            columns.abbreviation.span(),
        );
        let (mut title, cut) = elided(window, look, &r.title, text::LABEL, columns.title.span());
        // A title cut before the part the Filter matched shows from that word on.
        if cut
            && let Some((end, from_word)) = filter_match(&r.title, needle)
            && end + 1 > title.chars().count()
        {
            title = elided(
                window,
                look,
                &format!("…{from_word}"),
                text::LABEL,
                columns.title.span(),
            )
            .0;
        }
        let (badge, _) = spdx_badge(&r.licence);
        let tip = format!(
            "{} · {} · {badge} ({}) — double-click or Enter to open, or drag it onto a Panel; \
             right-click for more",
            r.title,
            language_name(&r.language_tag),
            r.licence
        );
        let ring = rgba(ch.lapis);
        let handle_id = id.clone();
        let menu_id = id.clone();
        let click_id = id.clone();
        let handle = div()
            .id(SharedString::from(format!("library-handle-{id}")))
            .absolute()
            .left_0()
            .top_0()
            .w(at(HANDLE_W))
            .h_full()
            .flex()
            .items_center()
            .pl(at(space::L - size::ICON_SMALL / 2.0))
            .cursor_grab()
            .tooltip(|_, cx| components::tip_view(HANDLE_TIP, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |t, ev: &MouseDownEvent, window, cx| {
                    t.selected = Some(handle_id.clone());
                    t.dragging = Some(handle_id.clone());
                    t.pointer = Some(ev.position);
                    window.focus(&t.focus, cx);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(Icon::Grip.element(look.pt(size::ICON_SMALL), rgba(ch.muted)));
        let mut row = Button::new(SharedString::from(format!("library-row-{id}")))
            .role(Role::ListItem)
            .accessibility_label(format!("{} {}", r.abbreviation, r.title))
            .selected(selected)
            .aria_selected(selected)
            .track_focus(&focus)
            .absolute()
            .left_0()
            .top(px(r.top * zoom))
            .w_full()
            .h(at(ROW_H))
            .rounded(at(radius::S))
            .border(px(look.focus_width()))
            .border_color(gpui_kit::transparent_black())
            .when(selected, |b| {
                b.bg(rgba(ch.selection))
                    .when(ch.high_contrast, |b| b.border_color(rgba(ch.rule)))
            })
            .when(!selected, |b| b.hover(move |s| s.bg(rgba(ch.hover))))
            .focus_visible(move |s| s.border_color(ring))
            .with_tip(tip)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |t, ev: &MouseDownEvent, window, cx| {
                    t.open_menu(menu_id.clone(), ev.position, window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_click(cx.listener(move |t, ev: &ClickEvent, _, cx| {
                let split = crate::workspace::command_held(&ev.modifiers());
                let open = match ev {
                    ClickEvent::Mouse(m) => m.up.click_count >= 2,
                    _ => true,
                };
                t.selected = Some(click_id.clone());
                if open {
                    t.open(&click_id, split, cx);
                } else {
                    t.focus_tab(cx);
                }
                cx.notify();
            }))
            // The row (not its handle, which orders it) dragged onto a Panel opens its Resource
            // there (#216), in the window this Library Tab is drawn in.
            .on_drag(
                WorkspaceDrag::new(Dragged::Resource {
                    id: id.clone(),
                    abbreviation: r.abbreviation.clone(),
                    from: self.tab,
                }),
                |drag: &WorkspaceDrag, offset, _, cx| crate::drag_drop::started(drag, offset, cx),
            )
            .child(handle);
        if r.first {
            row = row.child(
                div()
                    .absolute()
                    .left(at(HANDLE_W + space::S - size::ICON_SMALL / 2.0))
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(Icon::StarFilled.element(look.pt(size::ICON_SMALL), rgba(ch.gilt)))
                    .test_text("★"),
            );
        }
        row = row
            .child(part(columns.abbreviation, abbreviation, text::BODY, ch.ink))
            .child(part(columns.title, title, text::LABEL, ch.ink));
        if let Some(column) = columns.language
            && !r.language.is_empty()
        {
            let (language, _) = elided(window, look, &r.language, text::SMALL, column.span());
            row = row.child(part(column, language, text::SMALL, ch.muted));
        }
        if let Some(column) = columns.badge {
            let b = SharedString::from(badge);
            row = row.child(
                div()
                    .absolute()
                    .left(at(column.min))
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .h(at(size::BADGE))
                            .px(at(BADGE_PAD - stroke::HAIR))
                            .flex()
                            .items_center()
                            .rounded(at(size::BADGE / 2.0))
                            .border(px(stroke::HAIR))
                            .border_color(rgba(ch.rule))
                            .whitespace_nowrap()
                            .text_size(px(look.pt(text::CAPTION)))
                            .text_color(rgba(ch.muted))
                            .child(b.clone())
                            .test_text(b),
                    ),
            );
        }
        row.into_any_element()
    }

    /// The open row menu: Open, About, Collections ▸, Move up, Move down, Remove….
    fn row_menu(&mut self, look: &Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.clone()?;
        let shell = self.shell.upgrade()?;
        // Each Collection: its name, whether the Resource is in it, whether by its rules.
        let collections: Vec<(String, bool, bool)> = {
            let lib = &shell.read(cx).session().library;
            lib.collections()
                .iter()
                .map(|c| {
                    let by_hand = c.resources.contains(&menu.id);
                    let on = lib.in_collection(&c.name, &menu.id);
                    (c.name.clone(), on, on && !by_hand)
                })
                .collect()
        };
        let id = menu.id.clone();
        let mut items: Vec<AnyElement> = Vec::new();
        let mut n = 0;
        let mut item = |t: &mut Self,
                        label: &str,
                        submenu: bool,
                        cx: &mut Context<Self>,
                        on: MenuAction|
         -> AnyElement {
            let focus = t.menu_item_focus(n, cx);
            n += 1;
            crate::menus::row_button(
                ElementId::Name(format!("library-menu-{label}").into()),
                label,
                None,
                None,
                submenu,
                look,
            )
            .track_focus(&focus)
            .when(submenu, |b| b.aria_expanded(menu.collections))
            .on_click(cx.listener(move |t, _, window, cx| on(t, window, cx)))
            .into_any_element()
        };
        let rule = || components::menu_separator(look).into_any_element();
        let i2 = id.clone();
        items.push(item(
            self,
            "Open",
            false,
            cx,
            Box::new(move |t, window, cx| {
                t.close_menu(window, cx);
                t.open(&i2, false, cx);
            }),
        ));
        let i2 = id.clone();
        items.push(item(
            self,
            "About",
            false,
            cx,
            Box::new(move |t, window, cx| {
                t.close_menu(window, cx);
                t.run(cx, "resource.about", json!({ "id": i2 }));
            }),
        ));
        // With no Collection, the submenu has nothing to take the keyboard: it stays here.
        let has_collections = !collections.is_empty();
        items.push(item(
            self,
            "Collections",
            true,
            cx,
            Box::new(move |t, window, cx| {
                if let Some(m) = t.menu.as_mut() {
                    m.collections = !m.collections;
                    if m.collections && has_collections {
                        let first = t.menu_item_focus(6, cx);
                        window.focus(&first, cx);
                    }
                }
                cx.notify();
            }),
        ));
        items.push(rule());
        for (label, up) in [("Move up", true), ("Move down", false)] {
            let i2 = id.clone();
            items.push(item(
                self,
                label,
                false,
                cx,
                Box::new(move |t, window, cx| {
                    t.close_menu(window, cx);
                    let cmd = if up {
                        "library.move_up"
                    } else {
                        "library.move_down"
                    };
                    t.run(cx, cmd, json!({ "id": i2 }));
                }),
            ));
        }
        items.push(rule());
        let i2 = id.clone();
        items.push(item(
            self,
            "Remove…",
            false,
            cx,
            Box::new(move |t, window, cx| {
                t.close_menu(window, cx);
                t.run(cx, "library.remove", json!({ "id": i2 }));
            }),
        ));
        // The Collections submenu: a check for each Collection adds the Resource by hand or
        // takes it out; one its rules take in is ticked and cannot be taken out here.
        let sub = menu.collections.then(|| {
            let mut sub = components::menu("Collections", look);
            if collections.is_empty() {
                sub = sub.child(
                    components::hint("No Collections yet: make one with New Collection…", look)
                        .px(px(look.pt(space::S))),
                );
            }
            for (name, on, by_rule) in &collections {
                let focus = self.menu_item_focus(n, cx);
                n += 1;
                let toggle = name.clone();
                let i2 = id.clone();
                let b = crate::menus::row_button(
                    ElementId::Name(format!("library-collect-{name}").into()),
                    name,
                    None,
                    Some(*on),
                    false,
                    look,
                )
                .track_focus(&focus)
                .disabled(*by_rule)
                .when(*by_rule, |b| b.with_tip("In this Collection by its rules"))
                .on_click(cx.listener(move |t, _, window, cx| {
                    t.close_menu(window, cx);
                    t.run(cx, "collection.toggle", json!({ "name": toggle, "id": i2 }));
                }));
                sub = sub.child(b);
            }
            sub
        });
        self.menu_len = n;
        let frame = components::menu(ROW_MENU, look)
            .test_support()
            .track_focus(&self.menu_focus)
            .occlude()
            .children(items);
        Some(
            deferred(
                anchored().position(menu.at).snap_to_window().child(
                    div()
                        .id("library-row-menu")
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(look.pt(space::XXS)))
                        .on_key_down(cx.listener(Self::menu_key_down))
                        .on_mouse_down_out(cx.listener(|t, _, window, cx| t.close_menu(window, cx)))
                        .child(frame)
                        .children(sub.map(|s| s.occlude().test_support())),
                ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// Run `f` on the Shell later, with Library Tab `tab` focused.
fn with_shell(
    shell: &WeakEntity<Shell>,
    tab: TabId,
    window: &mut Window,
    cx: &mut App,
    f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) {
    let shell = shell.clone();
    window.defer(cx, move |window, cx| {
        if let Some(shell) = shell.upgrade() {
            shell.update(cx, |s, cx| {
                s.session_mut().workspace.user_focused(tab);
                f(s, window, cx);
            });
        }
    });
}

/// A chip that is on or off (a language, a Collection): the egui `Button::selectable` in a
/// pill.
pub fn selectable_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(label.clone())
        .selected(on)
        .aria_selected(on)
        .h(px(look.pt(size::CHIP)))
        .px(px(look.pt(space::S)))
        .flex()
        .items_center()
        .rounded(px(look.pt(radius::PILL)))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .text_size(px(look.pt(text::BODY)))
        .text_color(rgba(ch.ink))
        .when(on, |b| b.bg(rgba(ch.selection)))
        .when(!on, |b| b.hover(move |s| s.bg(rgba(ch.hover))))
        .focus_visible(move |s| s.border_color(ring))
        .child(div().child(label.clone()).test_text(label))
}

/// A Library chip (a language, a Collection): egui's `Button::selectable` there is a control
/// tall (egui's `interact_size.y`) with egui's button padding (#476).
fn library_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    look: &Look,
) -> Button {
    selectable_chip(id, label, on, look)
        .h(px(look.pt(size::CONTROL)))
        .px(px(look.pt(space::M)))
}

/// A small button (the egui `small_button`): a compact control.
pub fn small_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    look: &Look,
) -> Button {
    let label: SharedString = label.into();
    components::button(id, label, look)
        .h(px(look.pt(size::CONTROL_COMPACT)))
        .px(px(look.pt(space::S)))
        .text_size(px(look.pt(text::SMALL)))
}

/// The New Collection… / Edit… window's fields.
pub struct CollectionEditor {
    /// The Collection being edited (none: a new one).
    pub previous: Option<String>,
    pub name: Entity<InputState>,
    pub rules: Entity<InputState>,
    /// Resource ids chosen by hand.
    pub resources: Vec<String>,
    focus: FocusHandle,
}

/// The Library's state on the Shell: each Library Tab's [`LibraryTab`], the Collection window
/// and the Remove… confirmation.
#[derive(Default)]
pub struct LibraryUi {
    pub tabs: BTreeMap<TabId, Entity<LibraryTab>>,
    pub editor: Option<CollectionEditor>,
    /// The Remove… confirmation: resource id, window title and message.
    pub confirm: Option<(String, String, String)>,
    confirm_focus: Option<FocusHandle>,
    /// Get Resources' search and list (`crate::resources`), kept when its Tab closes.
    pub get_resources: Option<Entity<crate::resources::GetResources>>,
    /// The Starter library's error shows its Details.
    pub starter_details: bool,
    /// The Import… window is open (the engine's `PickImport`), and its focus.
    pub pick_import: bool,
    pub(crate) chooser_focus: Option<FocusHandle>,
    /// A failed Import's report shows the error itself.
    pub import_details: bool,
    /// The Import reports' parts that are open ("<resource id>:dropped", …).
    pub import_open: std::collections::HashSet<String>,
    /// Each About Tab (`crate::about`).
    pub about: BTreeMap<TabId, Entity<crate::about::AboutView>>,
    /// The change records' addresses Credits links, read when Credits opens.
    pub record_urls: BTreeMap<String, Option<String>>,
    /// Credits' parts that are open (a licence text, the crates).
    pub credits_open: std::collections::HashSet<String>,
    /// Help → About's text window (the engine's `Show`): title and text; and its focus.
    pub window: Option<(String, String)>,
    pub(crate) window_focus: Option<FocusHandle>,
}

/// The Collection window's title, new and editing.
pub const NEW_COLLECTION_TITLE: &str = "New Collection";
pub const EDIT_COLLECTION_TITLE: &str = "Edit Collection";

impl Shell {
    /// Library Tab `tab`'s list state, from its opening to its closing.
    pub fn library_tab(&self, tab: TabId) -> Option<&Entity<LibraryTab>> {
        self.library.tabs.get(&tab)
    }

    /// The Library's dialogs and Tabs (tests).
    pub fn library_ui(&self) -> &LibraryUi {
        &self.library
    }

    /// Files dropped on the window from the system (the egui app's `files_dropped`): each
    /// Resource file joins the library and opens; one that is not says why in a toast.
    pub fn files_dropped(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        for path in paths.iter().filter(|p| !p.as_os_str().is_empty()) {
            let added =
                (self.session_mut().library.add_file(path)).map(|e| e.manifest.resource_id.clone());
            match added {
                Ok(id) => {
                    let s = self.session_mut();
                    s.refresh_search_index(&id);
                    s.remember_resource_names();
                    // A new revision of a Resource with Annotations re-anchors them (#65).
                    s.reanchor_resource(&id);
                    self.run_in(cx, "resource.open", &json!({ "id": id }));
                }
                Err(e) => self.show_toast(format!("{}: {e}", path.display()), cx),
            }
        }
        cx.notify();
    }

    /// Make a [`LibraryTab`] for each Library Tab the Workspace has, and drop those of closed
    /// Tabs.
    pub(crate) fn sync_library_tabs(&mut self, cx: &mut Context<Self>) {
        let tabs: Vec<TabId> = self
            .session()
            .workspace
            .tabs()
            .filter(|t| t.kind == TabKind::Library)
            .map(|t| t.id)
            .collect();
        self.library.tabs.retain(|t, _| tabs.contains(t));
        for tab in tabs {
            if let std::collections::btree_map::Entry::Vacant(e) = self.library.tabs.entry(tab) {
                let shell = cx.weak_entity();
                e.insert(cx.new(|cx| LibraryTab::new(shell, tab, cx)));
            }
        }
    }

    /// What the Library's surfaces need in window `in_window`'s frame (none: the main one),
    /// before its Tabs draw: each Library Tab's list, and the Get Resources and About Tabs
    /// that window shows, their text fields made with `window` (that window, #388).
    pub(crate) fn library_frame(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_library_tabs(cx);
        self.sync_get_resources(in_window, window, cx);
        self.sync_about_tabs(in_window, window, cx);
        self.sync_about_panes(look, cx);
    }

    /// Open the Collection window: for Collection `name`, or a new one. It is drawn in the
    /// main window (as the Library's other dialogs, and egui's), so its fields are made with
    /// it: asked for from a floating window's Library Tab, it opens through the main window's
    /// handle, after this event (#388).
    pub fn open_collection_editor(
        &mut self,
        name: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(main) = self.main_window
            && main != window.window_handle()
        {
            let name = name.map(str::to_string);
            let shell = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = main.update(cx, |_, window, cx| {
                    let _ = shell.update(cx, |s, cx| {
                        s.open_collection_editor(name.as_deref(), window, cx);
                    });
                });
            });
            return;
        }
        let found: Option<Collection> =
            name.and_then(|n| self.session().library.collection(n).cloned());
        if name.is_some() && found.is_none() {
            return;
        }
        let name_field = cx.new(|cx| InputState::new(window, cx).placeholder("Older commentaries"));
        let rules =
            cx.new(|cx| InputState::new(window, cx).placeholder("type:commentary language:en"));
        let (previous, resources) = match &found {
            Some(c) => {
                let (n, r) = (c.name.clone(), obs_engine::rules_text(&c.rules));
                name_field.update(cx, |s, cx| s.set_value(n, window, cx));
                rules.update(cx, |s, cx| s.set_value(r, window, cx));
                (Some(c.name.clone()), c.resources.clone())
            }
            None => (None, Vec::new()),
        };
        let focus = match &self.library.editor {
            Some(ed) => ed.focus.clone(),
            None => cx.focus_handle(),
        };
        (self.dialog_keyboard).opened("collection-window", None, &focus, window, cx);
        name_field.update(cx, |s, cx| s.focus(window, cx));
        self.library.editor = Some(CollectionEditor {
            previous,
            name: name_field,
            rules,
            resources,
            focus,
        });
        cx.notify();
    }

    /// Save the Collection window (`collection.save`); it stays open when that fails.
    fn save_collection(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = &self.library.editor else {
            return;
        };
        let name = ed.name.read(cx).value().trim().to_string();
        let rules = ed.rules.read(cx).value().to_string();
        if name.is_empty() || parse_rules(&rules).is_err() {
            return;
        }
        let params = json!({
            "name": name,
            "rules": rules,
            "resources": ed.resources.join(","),
            "previous": ed.previous.clone().unwrap_or_default(),
        });
        if self.run_in(cx, "collection.save", &params).is_some() {
            self.library.editor = None;
        }
    }

    /// The Library's dialogs: the Collection window and the Remove… confirmation.
    pub(crate) fn library_overlays(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        out.extend(self.collection_window(look, window, cx));
        out.extend(self.remove_prompt(look, window, cx));
        out.extend(self.import_chooser(look, window, cx));
        out.extend(self.text_window(look, window, cx));
        out
    }

    /// The New Collection… / Edit… window: Name, Rules (what they match now, or why they do
    /// not parse), the Resources chosen by hand, Save and Cancel.
    fn collection_window(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ed = self.library.editor.as_ref()?;
        let ch = look.chrome;
        let lib = &self.session().library;
        let rules_typed = ed.rules.read(cx).value().to_string();
        let parsed = parse_rules(&rules_typed);
        let preview = parsed.as_ref().ok().map(|rules| {
            let c = Collection {
                name: String::new(),
                rules: rules.clone(),
                resources: ed.resources.clone(),
            };
            lib.entries()
                .iter()
                .filter(|e| c.includes(&e.manifest, lib.tags_of(&e.manifest.resource_id)))
                .count()
        });
        let ready = parsed.is_ok() && !ed.name.read(cx).value().trim().is_empty();
        let title = if ed.previous.is_some() {
            EDIT_COLLECTION_TITLE
        } else {
            NEW_COLLECTION_TITLE
        };
        // Chosen by hand before they left the library: kept unless unticked.
        let absent: Vec<String> = ed
            .resources
            .iter()
            .filter(|id| lib.get(id).is_none())
            .cloned()
            .collect();
        let mut groups: Vec<TypePicks> = Vec::new();
        for ty in RESOURCE_TYPES {
            let entries: Vec<(String, String, bool)> = lib
                .of_type(ty)
                .map(|e| {
                    let id = e.manifest.resource_id.clone();
                    let on = ed.resources.contains(&id);
                    (
                        id,
                        format!("{} — {}", e.manifest.abbreviation, e.manifest.title),
                        on,
                    )
                })
                .collect();
            if !entries.is_empty() {
                groups.push((ty, entries));
            }
        }
        let name_field =
            components::text_field("collection-name", &ed.name, "Name", look, window, cx);
        let rules_field =
            components::text_field("collection-rules", &ed.rules, "Rules", look, window, cx);
        let focus = ed.focus.clone();
        self.dialog_keyboard.drawn("collection-window");
        let label = |t: &str| {
            div()
                .w(px(look.pt(size::LABEL_COLUMN)))
                .child(t.to_string())
                .test_text(t.to_string())
        };
        let mut list = div()
            .id("collection-chosen")
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XXS)))
            .max_h(px(look.pt(size::LIST_MAX)))
            .overflow_y_scroll();
        let me = cx.weak_entity();
        let toggle_row = |id: String, label: String, on: bool, _: &mut Context<Self>| {
            let me = me.clone();
            components::toggle(
                ElementId::Name(format!("collection-pick-{id}").into()),
                on,
                label,
                look,
                move |on, _, _, cx| {
                    let _ = me.update(cx, |s, cx| {
                        if let Some(ed) = s.library.editor.as_mut() {
                            if on {
                                if !ed.resources.contains(&id) {
                                    ed.resources.push(id.clone());
                                }
                            } else {
                                ed.resources.retain(|r| *r != id);
                            }
                        }
                        cx.notify();
                    });
                },
            )
        };
        if !absent.is_empty() {
            list = list.child(strong("Not in the Library now", look));
            for id in absent {
                list = list.child(toggle_row(id.clone(), id, true, cx));
            }
        }
        for (ty, entries) in groups {
            list = list.child(strong(type_name(ty), look));
            for (id, label, on) in entries {
                list = list.child(toggle_row(id, label, on, cx));
            }
        }
        let status = match (&parsed, preview) {
            (Err(e), _) => Some(
                div()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.warn))
                    .child(e.clone())
                    .test_text(e.clone()),
            ),
            (Ok(_), Some(n)) => {
                let t = format!(
                    "{n} Resource{} in the Library now",
                    if n == 1 { "" } else { "s" }
                );
                Some(components::hint(t.clone(), look).test_text(t))
            }
            (Ok(_), None) => None,
        };
        // egui's window has Close in its title band (`Window::open`).
        let close =
            components::window_close_button("collection-close", format!("Close {title}"), look)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.library.editor = None;
                    cx.notify();
                }));
        let dialog = components::dialog_with_close(title, close, look)
            .track_focus(&focus)
            .occlude()
            .on_key_down(cx.listener(|s, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    s.library.editor = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::L)))
                    .child(label("Name"))
                    .child(name_field),
            )
            .child(
                div()
                    .id("collection-rules-row")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::L)))
                    .child(label("Rules"))
                    .child(rules_field)
                    .tooltip(|_, cx| {
                        components::tip_view(
                            "type: (bible, commentary, lexicon, dictionary), language:, tag:, \
                             licence:, title: — each kind must match; several of one kind match \
                             any. A rule-based Collection takes in Resources added later.",
                            cx,
                        )
                    }),
            )
            .children(status)
            .child(components::hint("Chosen by hand", look).test_text("Chosen by hand"))
            .child(list)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(look.pt(space::S)))
                    .child(
                        components::primary_button("collection-save", "Save", look)
                            .disabled(!ready)
                            .when(!ready, |b| b.opacity(0.4))
                            .on_click(cx.listener(|s, _, _, cx| s.save_collection(cx))),
                    )
                    .child(
                        components::button("collection-cancel", "Cancel", look).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.library.editor = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .test_support()
            .focus_trap("collection-trap", &focus);
        Some(modal("collection-window", dialog.into_any_element()))
    }

    /// The Remove… confirmation, stating how many Annotations refer to the Resource.
    fn remove_prompt(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (_, title, message) = self.library.confirm.clone()?;
        let focus = self
            .library
            .confirm_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        self.dialog_keyboard
            .take("remove-prompt", None, &focus, window, cx);
        let dialog = components::dialog(title, look)
            .track_focus(&focus)
            .occlude()
            .on_key_down(cx.listener(|s, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    s.library.confirm = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .max_w(px(look.pt(size::PROSE)))
                    .child(message.clone())
                    .test_text(message),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(look.pt(space::S)))
                    .child(
                        components::button("remove-confirm", "Remove", look).on_click(cx.listener(
                            |s, _, _, cx| {
                                if let Some((id, _, _)) = s.library.confirm.take() {
                                    s.run_in(
                                        cx,
                                        "library.remove",
                                        &json!({ "id": id, "confirm": true }),
                                    );
                                }
                            },
                        )),
                    )
                    .child(
                        components::button("remove-cancel", "Cancel", look).on_click(cx.listener(
                            |s, _, _, cx| {
                                s.library.confirm = None;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .test_support()
            .focus_trap("remove-trap", &focus);
        Some(modal("remove-prompt", dialog.into_any_element()))
    }
}

/// A modal dialog over the whole window: nothing under it takes the pointer.
fn modal(id: &'static str, dialog: AnyElement) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .size_full()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .child(dialog)
        .into_any_element()
}

/// A bold line of text (a group's name in a list).
fn strong(t: &str, look: &Look) -> AnyElement {
    div()
        .pt(px(look.pt(space::XS)))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .text_color(rgba(look.chrome.ink))
        .child(t.to_string())
        .test_text(t.to_string())
        .into_any_element()
}

/// The manifest fields shown at the top of the About Tab.
pub fn about_fields(m: &Manifest) -> Vec<(&'static str, String)> {
    let mut out = vec![("Licence", m.license.clone())];
    if let Some(p) = &m.publisher {
        out.push(("Publisher", p.clone()));
    }
    if let Some(e) = &m.edition {
        out.push(("Edition", e.clone()));
    }
    out.push(("Revision", m.revision.to_string()));
    if let Some(u) = &m.source_url {
        out.push(("Source", u.clone()));
    }
    out.push((
        "Origin",
        match m.origin {
            obs_model::Origin::Starter => "Starter library".to_string(),
            obs_model::Origin::Imported => "Imported".to_string(),
        },
    ));
    out.push(("Resource id", m.resource_id.clone()));
    out
}
