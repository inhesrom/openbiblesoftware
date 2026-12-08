//! Drag and drop across the Workspace (#216) on GPUI: the egui Shell's `shell/drag_drop.rs`,
//! besides docking Tabs (the dock's own drag, #432) and Resources dragged out of the Library
//! launcher's pane (`launcher_panes::LibraryDrag`, #478).
//!
//! - **From text:** a drag that starts on a Scripture reference in a reading pane carries its
//!   Passage, and the reference as written for a Search Tab; one that starts inside the
//!   selection carries the selected text (a word, or a reference written plainly). The pane
//!   tells the drag apart from selecting as its press goes down (`ReadingPane::press`).
//! - **A Library Tab row** carries its Resource: it opens in the Panel it is dropped on, or in a
//!   new Panel beside it (`toolbar.open_resource`, as from the Library launcher).
//! - **A Note card** is dragged by its Note icon (the grip) onto a Resource's text: on
//!   confirmation (the Move Note box) it is re-anchored there (`annotation.reattach`, one undo
//!   step), on the selection when it was dropped inside it, else on the Verse (in a Bible) or
//!   word under the pointer. Only text takes it, wherever it is (the Panel's right quarter
//!   too): not the pane's margins, the Tab's header or Contents.
//! - **Drop targets** (CONTEXT.md), marked while dragging: a Tab's text (it goes there:
//!   `workspace.drop` with `tab`), a Panel's tab bar (a new Tab in it), a Panel's right quarter
//!   (a new Panel beside it). Dropped back on the Tab it came from, nothing happens; Esc
//!   cancels. A Note drops only on a Resource's text.
//!
//! What is carried is GPUI's drag value, [`WorkspaceDrag`]; each Panel's frame
//! (`workspace::TabStrip`) hears it move and lands it, in the window it was started in, as
//! #478's `LibraryDrag` does. A reading pane offers a drag on every press: one that carries
//! nothing (a press that selects, or on the scroll bar) is stopped as it starts.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::TestTextExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, Pixels, Point, SharedString, Window, div, px,
};
use obs_engine::{PanelId, TabId, TabKind, Tool, WindowId};
use obs_model::SpanKind;
use obs_reading::{Granularity, ReadingDoc, Selection};
use obs_scripture::{Passage, RefStyle, Standard, format_passage};
use serde_json::json;

use crate::Shell;
use crate::reading::has_text;
use crate::theme::{self, Look};
use crate::tokens::{alpha, radius, rgba, size, space, stroke, text, with_alpha};

/// The part of a Panel's width at its right where a drop opens a new Panel beside it (egui's
/// `DROP_EDGE`).
pub const DROP_EDGE: f32 = 0.25;

/// The most characters of what is carried the ghost shows, on one line (egui's `one_line`).
const GHOST_CHARS: usize = 40;

/// What is being carried across the Workspace (egui's `Dragged`).
#[derive(Debug, Clone, PartialEq)]
pub enum Dragged {
    /// A Scripture reference in a Resource's text: its first Passage in the Standard
    /// versification (none: it has no Standard equivalent), the reference as written, the Tab
    /// it came from and, from a Bible, that Bible.
    Reference {
        passage: Option<Passage>,
        label: String,
        from: TabId,
        bible: Option<String>,
    },
    /// Selected text, from Tab `from` (a Bible's, in its numbering).
    Text {
        text: String,
        from: TabId,
        bible: Option<String>,
    },
    /// A Note card, by the Note's id, with the reference it is anchored at.
    Note { id: String, reference: String },
    /// A Resource, by its id, dragged out of Library Tab `from`.
    Resource {
        id: String,
        abbreviation: String,
        from: TabId,
    },
}

impl Dragged {
    /// What the ghost following the pointer reads.
    pub fn label(&self) -> String {
        match self {
            Dragged::Reference { label, .. } => label.clone(),
            Dragged::Text { text, .. } => text.clone(),
            Dragged::Note { reference, .. } => format!("Note: {reference}"),
            Dragged::Resource { abbreviation, .. } => abbreviation.clone(),
        }
    }

    /// The Tab it came from: it never drops back on it.
    fn from(&self) -> Option<TabId> {
        match self {
            Dragged::Reference { from, .. }
            | Dragged::Text { from, .. }
            | Dragged::Resource { from, .. } => Some(*from),
            Dragged::Note { .. } => None,
        }
    }
}

/// GPUI's drag value for a drag across the Workspace: what it carries, filled in when the drag
/// starts. A reading pane's drag that carries nothing is empty, and is stopped.
#[derive(Clone, Default)]
pub struct WorkspaceDrag(Rc<RefCell<Option<Dragged>>>);

impl WorkspaceDrag {
    /// A drag carrying `what`.
    pub fn new(what: Dragged) -> Self {
        Self(Rc::new(RefCell::new(Some(what))))
    }

    /// What it carries.
    pub fn what(&self) -> Option<Dragged> {
        self.0.borrow().clone()
    }

    pub(crate) fn fill(&self, what: Option<Dragged>) {
        *self.0.borrow_mut() = what;
    }
}

/// Where a drop lands (egui's `DropTarget`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropTarget {
    /// The Tab's text.
    Tab(TabId),
    /// The Panel's tab bar: a new Tab in it.
    Panel(PanelId),
    /// The Panel's right quarter: a new Panel beside it.
    Beside(PanelId),
}

impl DropTarget {
    fn params(self) -> serde_json::Value {
        match self {
            DropTarget::Tab(t) => json!({ "tab": t.0 }),
            DropTarget::Panel(p) => json!({ "panel": p.0 }),
            DropTarget::Beside(p) => json!({ "beside": p.0 }),
        }
    }
}

/// The Drop target under the pointer: the window and Panel it is in, and the part of the Panel
/// marked, in that window's points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Marked {
    window: Option<WindowId>,
    panel: PanelId,
    target: DropTarget,
    area: Bounds<Pixels>,
}

/// The drag in progress (egui's `DragDropUi`).
#[derive(Default)]
pub struct DragDropUi {
    /// The Drop target under the pointer.
    marked: Option<Marked>,
}

/// The drag across the Workspace in progress, from when it starts carrying something
/// ([`started`]): Esc stops it, before any Panel has heard it move too.
struct CarriedDrag(Option<WorkspaceDrag>);

impl gpui_kit::Global for CarriedDrag {}

/// The drag in progress, if it carries something.
fn carried(cx: &App) -> Option<WorkspaceDrag> {
    cx.try_global::<CarriedDrag>().and_then(|c| c.0.clone())
}

/// Forget the drag in progress (it ended).
fn forget_carried(cx: &mut App) {
    if carried(cx).is_some() {
        cx.set_global(CarriedDrag(None));
    }
}

/// The ghost that follows the pointer (egui's `toolbar_look::drag_ghost`): what is carried, in
/// the accent colour on the field, `space::L` right of and `space::M` under the pointer. GPUI
/// draws a drag's view at the pointer less where it was pressed in the dragged element
/// (`offset`), so the ghost moves itself back by that.
pub struct DragGhost {
    pub label: SharedString,
    pub offset: Point<Pixels>,
    pub look: Look,
}

impl gpui_kit::Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let ch = look.chrome;
        if self.label.is_empty() {
            return div();
        }
        div()
            .ml(self.offset.x + px(look.pt(space::L)))
            .mt(self.offset.y + px(look.pt(space::M)))
            .px(px(look.pt(space::M)))
            .py(px(look.pt(space::XS)))
            .rounded(px(look.pt(radius::M)))
            .border(px(stroke::MEDIUM))
            .border_color(rgba(ch.lapis))
            .bg(rgba(ch.field))
            .whitespace_nowrap()
            .text_size(px(look.pt(text::BODY)))
            .text_color(rgba(ch.lapis))
            .child(
                div()
                    .child(self.label.clone())
                    .test_text(self.label.clone()),
            )
    }
}

/// A drag across the Workspace starts, pressed at `offset` in the dragged element: it is the
/// drag in progress when it carries something, and its ghost follows the pointer.
pub fn started(drag: &WorkspaceDrag, offset: Point<Pixels>, cx: &mut App) -> Entity<DragGhost> {
    let what = drag.what();
    cx.set_global(CarriedDrag(what.is_some().then(|| drag.clone())));
    ghost(what.as_ref(), offset, cx)
}

/// The ghost for `what`, pressed at `offset` in the dragged element (for nothing, a drag
/// about to be stopped: none).
fn ghost(what: Option<&Dragged>, offset: Point<Pixels>, cx: &mut App) -> Entity<DragGhost> {
    let label = what
        .map(|w| one_line(&w.label(), GHOST_CHARS))
        .unwrap_or_default()
        .into();
    let look = theme::look(cx);
    cx.new(|_| DragGhost {
        label,
        offset,
        look,
    })
}

/// The mark over the part of a Panel a drop would land in (egui's `toolbar_look::drop_target`):
/// the lapis at `alpha::TINT` inside a thick lapis edge.
pub fn drop_mark(area: Bounds<Pixels>, look: &Look) -> AnyElement {
    let lapis = look.chrome.lapis;
    div()
        .absolute()
        .left(area.origin.x)
        .top(area.origin.y)
        .w(area.size.width)
        .h(area.size.height)
        .rounded(px(look.pt(radius::M)))
        .bg(with_alpha(lapis, alpha::TINT))
        .border(px(stroke::THICK))
        .border_color(rgba(lapis))
        .into_any_element()
}

/// The bottom of the tab bar of a Panel whose frame is laid out at `frame`: under the frame's
/// border, the bar, `size::ROW` tall at the Interface size with its rule (`TabStrip`).
pub fn tab_bar_bottom(frame: Bounds<Pixels>, look: &Look) -> Pixels {
    frame.top() + px(stroke::HAIR + look.pt(size::ROW))
}

/// What a reference's ghost reads: the text it is written as, else its first target (egui's
/// `reference_label`).
pub fn reference_label(doc: &ReadingDoc, unit: usize, span: usize) -> String {
    let Some(u) = doc.units.get(unit) else {
        return String::new();
    };
    let Some(s) = u.spans.get(span) else {
        return String::new();
    };
    let written = u.text.get(s.range()).unwrap_or_default().trim();
    if !written.is_empty() {
        return written.to_string();
    }
    match &s.kind {
        SpanKind::ScriptureRef { targets } | SpanKind::Xref { targets } => targets
            .passages()
            .first()
            .map(|p| format_passage(*p, &Standard, RefStyle::Short))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// At most `n` characters of `text` on one line, with "…" when cut.
pub fn one_line(text: &str, n: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= n {
        return flat;
    }
    let mut cut: String = flat.chars().take(n).collect();
    cut.push('…');
    cut
}

/// Where a drag lets go at `at` over a Panel laid out at `frame` whose shown Tab is `tab`
/// lands, and the part of it marked (egui's `target_at`): its right quarter (a new Panel
/// beside it); below its tab bar, its Tab's text; else its tab bar.
fn target_at(
    panel: PanelId,
    tab: Option<TabId>,
    frame: Bounds<Pixels>,
    at: Point<Pixels>,
    look: &Look,
) -> (DropTarget, Bounds<Pixels>) {
    let edge = frame.right() - frame.size.width * DROP_EDGE;
    let bar = tab_bar_bottom(frame, look);
    let corners = |l: Pixels, t: Pixels, r: Pixels, b: Pixels| {
        Bounds::from_corners(gpui_kit::point(l, t), gpui_kit::point(r, b))
    };
    match tab {
        _ if at.x >= edge => (
            DropTarget::Beside(panel),
            corners(edge, frame.top(), frame.right(), frame.bottom()),
        ),
        Some(tab) if at.y >= bar => (
            DropTarget::Tab(tab),
            corners(frame.left(), bar, edge, frame.bottom()),
        ),
        _ => (
            DropTarget::Panel(panel),
            corners(frame.left(), frame.top(), edge, bar),
        ),
    }
}

impl Shell {
    /// What the drag across the Workspace in progress carries (tests).
    pub fn workspace_dragged(&self, cx: &App) -> Option<Dragged> {
        carried(cx)
            .filter(|_| cx.has_active_drag())
            .and_then(|d| d.what())
    }

    /// A drag across the Workspace moved to `at`, seen by `panel`'s frame laid out at `frame` in
    /// window `in_window`: the Drop target under the pointer is marked while it is in the
    /// Panel.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn workspace_drag_moved(
        &mut self,
        in_window: Option<WindowId>,
        panel: PanelId,
        frame: Bounds<Pixels>,
        at: Point<Pixels>,
        drag: &WorkspaceDrag,
        cx: &mut Context<Self>,
    ) {
        let Some(what) = drag.what() else {
            return;
        };
        let look = theme::look(cx);
        let target = frame
            .contains(&at)
            .then(|| self.target_for(&what, panel, frame, at, &look, cx))
            .flatten()
            .map(|(target, area)| Marked {
                window: in_window,
                panel,
                target,
                area,
            });
        let mine =
            (self.drag_drop.marked).is_some_and(|m| m.window == in_window && m.panel == panel);
        if (target.is_some() || mine) && self.drag_drop.marked != target {
            self.drag_drop.marked = target;
            cx.notify();
        }
    }

    /// Where `what` lands with the pointer at `at` over `panel` (laid out at `frame`), and the
    /// part marked: a Note only on a Resource's text; anything else never back on the Tab it
    /// came from (egui's `takes`).
    fn target_for(
        &self,
        what: &Dragged,
        panel: PanelId,
        frame: Bounds<Pixels>,
        at: Point<Pixels>,
        look: &Look,
        cx: &App,
    ) -> Option<(DropTarget, Bounds<Pixels>)> {
        let tab = self.session.workspace.active_in(panel);
        if let Dragged::Note { .. } = what {
            // Only a Resource's text, wherever it is under the pointer (the right quarter
            // too); the Panel's body is marked (egui's `note_target_at`).
            let tab = tab?;
            let resource = (self.session.workspace.tab(tab))
                .is_some_and(|t| matches!(t.kind, TabKind::Resource(_)));
            if !resource || self.text_under(tab, at, cx).is_none() {
                return None;
            }
            let body = Bounds::from_corners(
                gpui_kit::point(frame.left(), tab_bar_bottom(frame, look)),
                frame.bottom_right(),
            );
            return Some((DropTarget::Tab(tab), body));
        }
        let (target, area) = target_at(panel, tab, frame, at, look);
        match target {
            DropTarget::Tab(t) if what.from() == Some(t) => None,
            _ => Some((target, area)),
        }
    }

    /// The text of Tab `tab`'s reading pane under window point `at`, if the Tab shows a
    /// Resource that was read (egui's `text_under`).
    fn text_under(&self, tab: TabId, at: Point<Pixels>, cx: &App) -> Option<obs_reading::DocPos> {
        let pane = self.pane(tab)?.read(cx);
        pane.view().text_under(f32::from(at.x), f32::from(at.y))
    }

    /// A drag across the Workspace was let go over a Panel's frame in window `in_window`: it
    /// lands on the Drop target marked there.
    pub(crate) fn workspace_drag_landed(
        &mut self,
        drag: &WorkspaceDrag,
        in_window: Option<WindowId>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        forget_carried(cx);
        let marked = self.drag_drop.marked.take();
        let (Some(what), Some(m)) = (drag.what(), marked) else {
            cx.notify();
            return;
        };
        if m.window == in_window {
            self.dropped(what, m.target, at, cx);
        }
        cx.notify();
    }

    /// Esc while a drag across the Workspace is carried: it is stopped and drops nothing.
    pub(crate) fn cancel_workspace_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if carried(cx).is_none() || !cx.has_active_drag() {
            return;
        }
        forget_carried(cx);
        cx.stop_active_drag(window);
        self.drag_drop.marked = None;
        cx.notify();
    }

    /// The mark over the Drop target under the pointer, in window `in_window` (none: the main
    /// one). It goes when the drag ends.
    pub(crate) fn workspace_drop_mark(
        &mut self,
        in_window: Option<WindowId>,
        look: &Look,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if !cx.has_active_drag() {
            self.drag_drop.marked = None;
            forget_carried(cx);
        }
        let area = (self.drag_drop.marked)
            .filter(|m| m.window == in_window)
            .map(|m| m.area);
        #[cfg(feature = "test-support")]
        crate::workspace::observed::drew_workspace_drop_target(in_window, area);
        Some(drop_mark(area?, look))
    }

    /// `what` dropped on `target` with the pointer at `at` (egui's `dropped`).
    fn dropped(
        &mut self,
        what: Dragged,
        target: DropTarget,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        match what {
            Dragged::Reference {
                passage,
                label,
                bible,
                ..
            } => {
                // A Search Tab searches for the reference as written, as typed in its box, even
                // one with no Standard equivalent.
                if let DropTarget::Tab(t) = target
                    && !label.is_empty()
                    && (self.session.workspace.tab(t))
                        .is_some_and(|t| t.kind == TabKind::Tool(Tool::Search))
                {
                    self.run("workspace.drop", &json!({ "tab": t.0, "text": label }));
                    return;
                }
                let Some(passage) = passage else {
                    self.show_toast("This reference has no Standard equivalent".into(), cx);
                    return;
                };
                let mut params = target.params();
                params["passage"] = json!(format_passage(passage, &Standard, RefStyle::Long));
                if let Some(b) = bible {
                    params["bible"] = json!(b);
                }
                self.run("workspace.drop", &params);
            }
            Dragged::Text { text, from, bible } => {
                let mut params = target.params();
                params["text"] = json!(text);
                // A Bible reference selected in a Bible is in its numbering.
                params["from"] = json!(from.0);
                if let Some(b) = bible {
                    params["bible"] = json!(b);
                }
                self.run("workspace.drop", &params);
            }
            Dragged::Note { id, reference } => {
                if let DropTarget::Tab(tab) = target {
                    self.note_dropped(id, reference, tab, at, cx);
                }
            }
            Dragged::Resource { id, .. } => {
                // On a Tab's text it opens in that Tab's Panel, as on its tab bar.
                let params = match target {
                    DropTarget::Tab(t) => match self.session.workspace.panel_of(t) {
                        Some(panel) => json!({ "id": id, "panel": panel.0 }),
                        None => return,
                    },
                    DropTarget::Panel(panel) => json!({ "id": id, "panel": panel.0 }),
                    DropTarget::Beside(panel) => json!({ "id": id, "beside": panel.0 }),
                };
                self.run("toolbar.open_resource", &params);
            }
        }
    }

    /// A Note dropped at `at` on Tab `tab`'s text: where it would go, to confirm in the Move
    /// Note box (egui's `note_dropped`): the selection when it was dropped inside it, else the
    /// Verse (in a Bible) or the word there.
    fn note_dropped(
        &mut self,
        id: String,
        reference: String,
        tab: TabId,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(under) = self.text_under(tab, at, cx) else {
            return;
        };
        let Some(pane) = self.pane(tab) else {
            return;
        };
        let view = pane.read(cx).view();
        let doc = &view.doc;
        let bible = !doc.verses.is_empty();
        let sel = view
            .selection
            .filter(|s| has_text(view, s) && s.contains(doc, under))
            .unwrap_or(Selection {
                anchor: under,
                head: under,
                granularity: if bible {
                    Granularity::Verse
                } else {
                    Granularity::Word
                },
            });
        let Some(params) = crate::annotate::selection_params(doc, &sel) else {
            return;
        };
        let to = if bible {
            obs_reading::copy_text(doc, &sel)
                .lines()
                .last()
                .unwrap_or_default()
                .to_string()
        } else {
            format!(
                "“{}” ({})",
                one_line(&obs_reading::selected_text(doc, &sel), GHOST_CHARS),
                doc.manifest.abbreviation
            )
        };
        self.confirm_reanchor(id, reference, tab, params, to);
    }
}
