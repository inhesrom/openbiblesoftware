//! The Workspace on GPUI (#385): the engine's Panels and Tabs drawn by `gpui-base`'s dock
//! (`DockArea`), as `obs-ui-egui` draws them with `egui_tiles`.
//!
//! The engine's [`obs_engine::Workspace`] decides what opens where ([`Placement`]) and keeps
//! the Tabs; the dock is what the user drags. The two are kept in step the way the egui Shell
//! does it:
//!
//! - the engine's Effects ([`Effect::Opened`], `Focus`, `Activate`, `Closed`, `Rebuild`,
//!   `ResetLayout`) are applied to the dock ([`crate::Shell::apply_effects`]);
//! - after every change of the dock (a drag, a split, a ×), the Panels it shows are told to
//!   the engine (`Workspace::sync_panels`, which closes Tabs no Panel shows: Recently closed,
//!   #214) and its arrangement is recorded (`Workspace::arrangement`, saved in Layouts and the
//!   Last session) ([`crate::Shell::record_layout`]).
//!
//! Each engine Tab is one dock panel ([`TabView`]): the Tab header strip (link chip, ‹ ›,
//! the reference or Key box, title, Aa, ⋯) over the Tab's content ([`tab_content`], the hook
//! the reading pane, #380, and the Tools plug into). Each dock tab group is one engine Panel;
//! [`DockMap`] remembers which.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::dock::{
    DockArea, DockAreaRenderer, DockLayout, DockPlacement, InsertTarget, NodeId, PaneNode, PaneRef,
    Panel, PanelEvent, PanelId as DockPanelId, PanelView, TabGroupContext, TabGroupRenderer,
};
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{Button, Placement as DockSide, TestSupportExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Axis, Bounds, Context, Div, Entity, EntityId, EventEmitter, FocusHandle,
    Focusable, KeyDownEvent, Pixels, Render, Role, SharedString, Stateful, WeakEntity, Window, div,
    px,
};
use obs_engine::persist::LayoutNode;
use obs_engine::{HeaderBox, PanelId, Placement, Side, TabId, TabKind, TourTarget, WindowId};
use obs_model::{Key, ResourceType};
use obs_reading::ReadingDoc;
use obs_scripture::{Passage, RefStyle, Standard, format_passage};
use serde_json::json;

use crate::Shell;
use crate::components;
use crate::components::WithTip;
use crate::drag_drop::WorkspaceDrag;
use crate::find::FindHost;
use crate::icons::Icon;
use crate::reading::{self, ReadingPane};
use crate::theme::{self, Look};
use crate::tokens::{self, rgba, size, space, stroke, text};
use crate::tour::Spot;

/// The Last session is written at most this often while the app runs (the egui Shell's
/// `save_session`).
const SESSION_SAVED_EVERY: Duration = Duration::from_secs(1);

/// The dock id written into its own state (not used for persistence: the engine's
/// [`LayoutNode`] is what Layouts and the Last session keep).
pub const DOCK_ID: &str = "workspace";

/// Which engine Panel each dock tab group is, and which engine Tab each dock panel is.
#[derive(Default)]
pub struct DockMap {
    /// Dock tab group → engine Panel.
    pub groups: BTreeMap<NodeId, PanelId>,
    /// Engine Tab → its view.
    pub views: HashMap<TabId, Entity<TabView>>,
    /// Dock panel → engine Tab.
    pub tabs: HashMap<DockPanelId, TabId>,
    /// Raw Layout shares, by split and its direct child. A split's point sizes only preserve
    /// ratios: `[2, 1]` and `[4/3, 2/3]` draw alike but a new slot weighs `1.0` in both.
    shares: HashMap<NodeId, HashMap<NodeId, f32>>,
    /// Previous ancestry for detecting child slots the dock unwrapped after a close.
    parents: HashMap<NodeId, NodeId>,
}

impl DockMap {
    pub fn clear(&mut self) {
        self.groups.clear();
        self.views.clear();
        self.tabs.clear();
        self.shares.clear();
        self.parents.clear();
    }

    /// The dock tab group that is engine Panel `panel`.
    pub fn group_of(&self, panel: PanelId) -> Option<NodeId> {
        self.groups
            .iter()
            .find(|(_, p)| **p == panel)
            .map(|(n, _)| *n)
    }

    pub fn dock_panel(&self, tab: TabId) -> Option<DockPanelId> {
        self.views
            .get(&tab)
            .map(|v| DockPanelId::from(v.entity_id()))
    }
}

/// The dock side for the engine's [`Side`].
pub fn dock_side(side: Side) -> DockSide {
    match side {
        Side::Right => DockSide::Right,
        Side::Left => DockSide::Left,
        Side::Below => DockSide::Bottom,
        Side::Above => DockSide::Top,
    }
}

/// The node holding `id` directly, below `root`.
pub fn parent_of(root: &PaneNode, id: NodeId) -> Option<NodeId> {
    if let PaneRef::Split { children, .. } = root.kind() {
        for c in children {
            if c.id() == id {
                return Some(root.id());
            }
            if let Some(p) = parent_of(c, id) {
                return Some(p);
            }
        }
    }
    None
}

/// Every tab group below `node`, in order, with its panels and active index.
pub fn groups_below(node: &PaneNode) -> Vec<(NodeId, Vec<DockPanelId>, usize)> {
    let mut out = Vec::new();
    node.walk(&mut |n| {
        if let PaneRef::Tabs { panels, active_ix } = n.kind() {
            out.push((n.id(), panels.to_vec(), active_ix));
        }
    });
    out
}

/// The dock below `node` as a saved arrangement ([`LayoutNode`]); Tabs the map does not know
/// are left out, and so are groups and splits left empty.
pub fn layout_node(node: &PaneNode, map: &DockMap) -> Option<LayoutNode> {
    match node.kind() {
        PaneRef::Tabs { panels, active_ix } => {
            let tabs: Vec<u64> = panels
                .iter()
                .filter_map(|p| map.tabs.get(p).map(|t| t.0))
                .collect();
            if tabs.is_empty() {
                return None;
            }
            let active = panels
                .get(active_ix)
                .and_then(|p| map.tabs.get(p))
                .map(|t| t.0);
            let panel = map.groups.get(&node.id()).map_or(0, |p| p.0);
            Some(LayoutNode::Panel {
                panel,
                tabs,
                active,
            })
        }
        PaneRef::Split {
            axis,
            children,
            sizes,
        } => {
            let shares = map.split_shares(node.id(), children, sizes);
            let children: Vec<(LayoutNode, f32)> = children
                .iter()
                .zip(shares)
                .filter_map(|(c, share)| Some((layout_node(c, map)?, share)))
                .collect();
            match children.len() {
                0 => None,
                1 => children.into_iter().next().map(|(n, _)| n),
                _ => Some(match axis {
                    Axis::Horizontal => LayoutNode::Row { children },
                    Axis::Vertical => LayoutNode::Column { children },
                }),
            }
        }
    }
}

impl DockMap {
    /// Use rendered proportions when known (e.g. after resizing), but keep the raw total.
    fn split_shares(
        &self,
        split: NodeId,
        children: &[PaneNode],
        sizes: &[Option<Pixels>],
    ) -> Vec<f32> {
        let known = self.shares.get(&split).or_else(|| {
            // A one-child root can absorb the surviving inner split without
            // changing its own ID. Recover the promoted split by its slots.
            let first = children.first()?;
            let previous = *self.parents.get(&first.id())?;
            (previous != split
                && children
                    .iter()
                    .all(|c| self.parents.get(&c.id()) == Some(&previous)))
            .then(|| self.shares.get(&previous))
            .flatten()
        });
        let previous_slot = |child: NodeId| {
            let known = known?;
            let mut slot = child;
            loop {
                if known.contains_key(&slot) {
                    return Some(slot);
                }
                slot = *self.parents.get(&slot)?;
                if slot == split {
                    return None;
                }
            }
        };
        let slots: Vec<_> = children.iter().map(|c| previous_slot(c.id())).collect();
        let raw: Vec<f32> = slots
            .iter()
            .map(|slot| {
                slot.and_then(|id| known?.get(&id)).map_or(1.0, |weight| {
                    // If normalization spliced several children into this slot, account
                    // for its old weight only once when computing the total.
                    weight / slots.iter().filter(|other| *other == slot).count() as f32
                })
            })
            .collect();
        let total = raw.iter().sum::<f32>();
        let measured = sizes
            .iter()
            .copied()
            .map(|p| p.map(f32::from))
            .collect::<Option<Vec<_>>>();
        if let Some(measured) = measured
            && measured.len() == raw.len()
        {
            let extent = measured.iter().sum::<f32>();
            if extent > 0.0 && total > 0.0 {
                return measured
                    .into_iter()
                    .map(|size| size / extent * total)
                    .collect();
            }
        }
        raw
    }

    /// Drop dead splits/slots and retain last live proportions. The split sum changes only
    /// when a slot is added or removed, not when a divider moves.
    pub(crate) fn remember_split_shares(&mut self, root: &PaneNode) {
        let mut live = HashMap::new();
        let mut parents = HashMap::new();
        root.walk(&mut |n| {
            if let PaneRef::Split {
                children, sizes, ..
            } = n.kind()
            {
                parents.extend(children.iter().map(|c| (c.id(), n.id())));
                if children.len() > 1 {
                    let shares = self.split_shares(n.id(), children, sizes);
                    live.insert(
                        n.id(),
                        children.iter().map(PaneNode::id).zip(shares).collect(),
                    );
                }
            }
        });
        self.shares = live;
        self.parents = parents;
    }

    pub(crate) fn restore_split_shares(&mut self, root: &PaneNode, shape: &ShareShape) {
        let PaneRef::Split { axis, children, .. } = root.kind() else {
            return;
        };
        let ShareShape::Split(wanted_axis, shares) = shape else {
            return;
        };
        if children.len() == 1 {
            self.parents.insert(children[0].id(), root.id());
            self.restore_split_shares(&children[0], shape);
        } else if axis == *wanted_axis && children.len() == shares.len() {
            self.parents
                .extend(children.iter().map(|c| (c.id(), root.id())));
            self.shares.insert(
                root.id(),
                children
                    .iter()
                    .map(PaneNode::id)
                    .zip(shares.iter().map(|(_, w)| *w))
                    .collect(),
            );
            for (node, (child, _)) in children.iter().zip(shares) {
                self.restore_split_shares(node, child);
            }
        }
    }
}

/// Weight tree beside a new DockLayout. Prunes missing tabs with the same build, and folds
/// same-axis splits the way the dock does, so its slots can be bound to the new dock IDs.
pub(crate) enum ShareShape {
    Tabs,
    Split(Axis, Vec<(Self, f32)>),
}

impl ShareShape {
    fn append(self, axis: Axis, weight: f32, out: &mut Vec<(Self, f32)>) {
        match self {
            Self::Split(inner_axis, inner) if inner_axis == axis => {
                let total = inner.iter().map(|(_, w)| w).sum::<f32>();
                if total > 0.0 {
                    out.extend(
                        inner
                            .into_iter()
                            .map(|(shape, w)| (shape, w / total * weight)),
                    );
                } else {
                    out.extend(inner);
                }
            }
            other => out.push((other, weight)),
        }
    }
}

/// A saved arrangement as a dock layout, with the views of `tab_view`; Tabs it has no view
/// for are left out. `extent` is the width and height the arrangement fills. Return its
/// weight tree as well, because the dock stores sizes in points, not saved shares.
pub(crate) fn dock_layout(
    node: &LayoutNode,
    tab_view: &mut dyn FnMut(TabId) -> Option<Arc<dyn PanelView>>,
    extent: (f32, f32),
    cx: &App,
) -> Option<(DockLayout, ShareShape)> {
    match node {
        LayoutNode::Panel { tabs, active, .. } => {
            let mut layout = DockLayout::tabs();
            let mut shown = Vec::new();
            for t in tabs {
                if let Some(view) = tab_view(TabId(*t)) {
                    layout = layout.panel_view(view, cx);
                    shown.push(*t);
                }
            }
            if shown.is_empty() {
                return None;
            }
            if let Some(i) = active.and_then(|a| shown.iter().position(|t| *t == a)) {
                layout = layout.active_index(i);
            }
            Some((layout, ShareShape::Tabs))
        }
        LayoutNode::Row { children } | LayoutNode::Column { children } => {
            let row = matches!(node, LayoutNode::Row { .. });
            let along = if row { extent.0 } else { extent.1 };
            let total: f32 = children.iter().map(|(_, s)| s.max(0.0)).sum();
            let built: Vec<_> = children
                .iter()
                .filter_map(|(c, share)| {
                    let part = if total > 0.0 {
                        along * share.max(0.0) / total
                    } else {
                        along / children.len() as f32
                    };
                    let sub = if row {
                        (part, extent.1)
                    } else {
                        (extent.0, part)
                    };
                    let (layout, shape) = dock_layout(c, tab_view, sub, cx)?;
                    Some((
                        layout,
                        shape,
                        part,
                        if total > 0.0 { share.max(0.0) } else { 1.0 },
                    ))
                })
                .collect();
            if built.len() <= 1 {
                return built.into_iter().next().map(|(b, shape, _, _)| (b, shape));
            }
            let (axis, mut layout) = if row {
                (Axis::Horizontal, DockLayout::h_split())
            } else {
                (Axis::Vertical, DockLayout::v_split())
            };
            let mut shares = Vec::new();
            for (b, shape, part, weight) in built {
                layout = layout.child(b, (part > 0.0).then(|| px(part)));
                shape.append(axis, weight, &mut shares);
            }
            Some((layout, ShareShape::Split(axis, shares)))
        }
    }
}

/// `arrangement` with every Tab of the engine's Panels in it: a Tab it leaves out goes into
/// its Panel's node, or a new node at the right for a Panel it does not have. A Tab the dock
/// does not show would be closed by the next `sync_panels`.
pub fn with_every_tab(
    arrangement: Option<LayoutNode>,
    panels: &[(PanelId, Vec<TabId>, Option<TabId>)],
) -> Option<LayoutNode> {
    let mut node = arrangement;
    for (panel, tabs, active) in panels {
        let placed: Vec<u64> = node
            .as_ref()
            .map(|n| n.panels().into_iter().flat_map(|(_, t, _)| t).collect())
            .unwrap_or_default();
        let missing: Vec<u64> = tabs
            .iter()
            .map(|t| t.0)
            .filter(|t| !placed.contains(t))
            .collect();
        if missing.is_empty() {
            continue;
        }
        let added = node
            .as_mut()
            .is_some_and(|n| add_to_panel(n, panel.0, &missing));
        if !added {
            let new = LayoutNode::Panel {
                panel: panel.0,
                tabs: missing,
                active: active.map(|t| t.0),
            };
            node = Some(match node {
                None => new,
                Some(LayoutNode::Row { mut children }) => {
                    children.push((new, 1.0));
                    LayoutNode::Row { children }
                }
                Some(other) => LayoutNode::Row {
                    children: vec![(other, 2.0), (new, 1.0)],
                },
            });
        }
    }
    node
}

fn add_to_panel(node: &mut LayoutNode, id: u64, tabs: &[u64]) -> bool {
    match node {
        LayoutNode::Panel { panel, tabs: t, .. } if *panel == id => {
            t.extend_from_slice(tabs);
            true
        }
        LayoutNode::Panel { .. } => false,
        LayoutNode::Row { children } | LayoutNode::Column { children } => {
            children.iter_mut().any(|(c, _)| add_to_panel(c, id, tabs))
        }
    }
}

/// The text the Tab header's box shows: the Tab's location in its own numbering (a Verse or
/// a Passage), or its entry Key, as the egui Shell's `location_text`; a Word Study's, Topic
/// Guide's or Factbook's chooser shows its words, and a Factbook its entity's name.
pub fn location_text(shell: &Shell, tab: TabId) -> String {
    let Some(t) = shell.session().workspace.tab(tab) else {
        return String::new();
    };
    // A Factbook's chooser shows the name typed, else the entity's name, not its id (#392):
    // from the directory when it is loaded (`current` never reads a file).
    if t.header_box() == HeaderBox::Name {
        if let Some(name) = shell.session().factbooks.choosing(tab) {
            return name.to_string();
        }
        let Some(obs_model::Key::Headword(id)) = t.entry_history.current() else {
            return String::new();
        };
        let s = shell.session();
        return (s.guides.directory().current(&s.library))
            .and_then(|d| d.card(&id))
            .map_or_else(|| obs_engine::people_places::display_name(&id), |c| c.name);
    }
    // The words a Word Study's chooser is showing (#390).
    if t.header_box() == HeaderBox::Word
        && let Some(words) = shell.session().word_study.choosing(tab)
    {
        return words.to_string();
    }
    // The text a Topic Guide's chooser is showing (#391).
    if t.header_box() == HeaderBox::Topic
        && let Some(text) = shell.session().topic_guides.choosing(tab)
    {
        return text.to_string();
    }
    if matches!(
        t.header_box(),
        HeaderBox::Lexicon | HeaderBox::Headword | HeaderBox::Word | HeaderBox::Topic
    ) {
        return t
            .entry_history
            .current()
            .map(|k| k.to_string())
            .unwrap_or_default();
    }
    let Some(v) = t.history.current() else {
        return String::new();
    };
    if let Some(p) = t.shown_passage().filter(|p| !p.is_single_verse()) {
        return format_passage(p, &Standard, RefStyle::Long);
    }
    let p = Passage::verse(v);
    match &t.versification {
        Some(own) => format_passage(p, own.as_ref(), RefStyle::Long),
        None => format_passage(p, &Standard, RefStyle::Long),
    }
}

/// The accessible name of a Tab's header box, by what it takes.
pub fn box_label(kind: HeaderBox, title: &str) -> String {
    match kind {
        HeaderBox::Reference => format!("Go to a reference in {title}"),
        HeaderBox::Lexicon | HeaderBox::Headword => format!("Go to an entry in {title}"),
        HeaderBox::Word => format!("Study a word in {title}"),
        HeaderBox::Name => format!("Look up a name in {title}"),
        HeaderBox::Topic => format!("Look up a topic in {title}"),
        _ => format!("Filter {title}"),
    }
}

/// A Filter box's hint, by its Tab's kind, as egui's (`shell.rs`, `HeaderBox::Filter`):
/// "Search settings", "Search the guide", else "Filter".
pub fn filter_hint(kind: Option<&TabKind>) -> &'static str {
    match kind {
        Some(TabKind::Settings) => "Search settings",
        Some(TabKind::UserGuide) => "Search the guide",
        _ => "Filter",
    }
}

/// The accessible name of the header box of a Tab of `kind` titled `title`: Settings' and the
/// User guide's searches are named by their hints, as egui names them; every other box by what
/// it takes ([`box_label`]; egui names those Filter boxes plain "Filter").
pub fn header_box_label(header_box: HeaderBox, kind: &TabKind, title: &str) -> String {
    match (header_box, kind) {
        (HeaderBox::Filter, TabKind::Settings | TabKind::UserGuide) => {
            filter_hint(Some(kind)).to_string()
        }
        _ => box_label(header_box, title),
    }
}

/// A Tab header's Filter box (the Library, Settings, Keyboard shortcuts…: [`HeaderBox::Filter`]),
/// kept on the Shell as the egui Shell keeps each Tab's `filter`: what the Tab's content is
/// filtered by, read by every window's box for the Tab ([`sync_filter_box`], #389, #396).
#[derive(Debug, Default)]
pub struct TabFilter {
    text: String,
    /// The text was set from outside the box ("Clear the filter", a Setting asking Clear or
    /// Cancel): the box is given it.
    push: bool,
    /// The box last kept in step (its field's entity): a new one (the Tab's view made again in
    /// another window, #388) is given the filter as typed.
    field: Option<EntityId>,
}

impl Shell {
    /// What Tab `tab`'s header Filter box filters by.
    pub fn tab_filter(&self, tab: TabId) -> &str {
        self.tab_filters.get(&tab).map_or("", |f| f.text.as_str())
    }

    /// Set what Tab `tab`'s header Filter box filters by: the box shows it.
    pub fn set_tab_filter(&mut self, tab: TabId, text: &str) {
        let f = self.tab_filters.entry(tab).or_default();
        f.text = text.to_string();
        f.push = true;
    }
}

/// The Tab header's Filter box `field` and Tab `tab`'s filter, kept in step: what is typed
/// filters the Tab, and a filter set from outside the box goes into it. The box's hint is
/// egui's: "Search settings", "Search the guide", else "Filter".
pub fn sync_filter_box(
    shell: &Entity<Shell>,
    tab: TabId,
    field: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) {
    let id = field.entity_id();
    let (new_field, push, kept) = {
        let s = shell.read(cx);
        let f = s.tab_filters.get(&tab);
        (
            f.and_then(|f| f.field) != Some(id),
            f.is_some_and(|f| f.push),
            s.tab_filter(tab).to_string(),
        )
    };
    if new_field {
        let hint = filter_hint(shell.read(cx).session().workspace.tab(tab).map(|t| &t.kind));
        field.update(cx, |s, cx| s.set_placeholder(hint, window, cx));
    }
    if (new_field || push) && field.read(cx).value().as_ref() != kept {
        field.update(cx, |s, cx| s.set_value(kept.clone(), window, cx));
    }
    let typed = field.read(cx).value().to_string();
    if new_field || push || typed != kept {
        shell.update(cx, |s, cx| {
            let f = s.tab_filters.entry(tab).or_default();
            f.field = Some(id);
            f.push = false;
            if f.text != typed {
                f.text = typed;
                cx.notify();
            }
        });
    }
}

/// A Resource Tab's pane (#380), kept across frames from its opening to its closing.
pub enum ResourcePane {
    /// The Resource read in a reading pane.
    Reading(Entity<ReadingPane>),
    /// The Resource could not be read: the error, shown only once Details is pressed (#223).
    Failed { error: String, details: bool },
}

impl ResourcePane {
    fn suspend_margin_layout(&self, cx: &App) {
        if let Self::Reading(pane) = self {
            pane.read(cx).suspend_margin_layout();
        }
    }
}

/// A Scripture reference under the pointer: its Tab, its document, its unit and span indexes,
/// and where the pointer is.
type HoveredReference = (
    TabId,
    Arc<ReadingDoc>,
    (usize, usize),
    gpui_kit::Point<gpui_kit::Pixels>,
);

/// What one pane's pointer did since the last frame, for the Shell to act on.
struct PanePointer {
    tab: TabId,
    pane: Entity<ReadingPane>,
    doc: Arc<ReadingDoc>,
    hovered: Option<reading::WordHit>,
    clicked: Option<(reading::WordHit, bool)>,
    menu: Option<reading::MenuRequest>,
    reference: Option<((usize, usize), gpui_kit::Point<gpui_kit::Pixels>)>,
    /// The reference clicked (unit and span indexes), and whether Ctrl or Cmd was held.
    reference_clicked: Option<((usize, usize), bool)>,
}

/// The content of a Tab under its header strip: the hook the reading pane (#380) and the
/// Tools (#389–#397) plug into, one `match` arm each.
pub fn tab_content(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
    cx: &App,
) -> AnyElement {
    let Some(t) = shell.session().workspace.tab(tab) else {
        return div().into_any_element();
    };
    // The tour's Word Study Coach mark points at a Bible's text, the focused one's first (#218).
    let word_study = match &t.kind {
        TabKind::Resource(id)
            if shell.tour_ui.running()
                && (shell.session().library.get(id))
                    .is_some_and(|e| e.manifest.resource_type == ResourceType::Bible) =>
        {
            let focused = shell.session().workspace.focused() == Some(tab);
            (shell.tour_ui).mark(Spot::Target(TourTarget::WordStudy, focused))
        }
        _ => None,
    };
    // Favorites, History, Reading plans, the User guide, Back up & restore (#397).
    if let Some(view) = shell.tool_view(tab) {
        return div()
            .id(("tab-content", tab.0))
            .flex_1()
            .min_h(px(0.0))
            .child(view.clone())
            .into_any_element();
    }
    let body = match (&t.kind, shell.panes.get(&tab)) {
        (TabKind::Resource(_), Some(ResourcePane::Reading(pane))) => {
            let doc = Arc::clone(&pane.read(cx).view().doc);
            if doc.blocks.is_empty() {
                nothing_to_read(&doc, this, look)
            } else {
                return div()
                    .id(("tab-content", tab.0))
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    // The interlinear lines' hint over the text (#243).
                    .children(crate::interlinear::hint(shell, this, tab, look, cx))
                    .child(div().flex_1().min_h(px(0.0)).child(pane.clone()))
                    .children(word_study)
                    .into_any_element();
            }
        }
        // The Search Tool (#394): its controls and results fill the Tab.
        (TabKind::Tool(obs_engine::Tool::Search), _) => {
            if let Some(tool) = shell.search_tool(tab) {
                return div()
                    .id(("tab-content", tab.0))
                    .flex_1()
                    .min_h(px(0.0))
                    .child(tool.clone())
                    .into_any_element();
            }
            div().into_any_element()
        }
        (TabKind::Resource(id), Some(ResourcePane::Failed { error, details })) => {
            let name = shell
                .session()
                .library
                .get(id)
                .map_or_else(|| id.clone(), |e| e.manifest.abbreviation.clone());
            could_not_open(&name, error, *details, tab, this, look)
        }
        (TabKind::Home, _) => return crate::home::content(shell, this, tab, look),
        // Get Resources and the Starter library (#389).
        (TabKind::GetBibles, _) => {
            if let Some(view) = shell.get_resources() {
                return div()
                    .id(("tab-content", tab.0))
                    .flex_1()
                    .min_h(px(0.0))
                    .child(view.clone())
                    .into_any_element();
            }
            div().into_any_element()
        }
        // About a Resource, and Credits (#389).
        (TabKind::About(_), _) => {
            if let Some(view) = shell.library.about.get(&tab) {
                return div()
                    .id(("tab-content", tab.0))
                    .flex_1()
                    .min_h(px(0.0))
                    .child(view.clone())
                    .into_any_element();
            }
            div().into_any_element()
        }
        (TabKind::Credits, _) => {
            return div()
                .id(("tab-content", tab.0))
                .flex_1()
                .min_h(px(0.0))
                .child(crate::about::credits_content(shell, this, tab, look))
                .into_any_element();
        }
        (TabKind::ImportReport(id), _) => {
            return div()
                .id(("tab-content", tab.0))
                .flex_1()
                .min_h(px(0.0))
                .child(crate::import::report_content(shell, this, tab, id, look))
                .into_any_element();
        }
        (TabKind::StarterLibrary, _) => {
            return div()
                .id(("tab-content", tab.0))
                .flex_1()
                .min_h(px(0.0))
                .child(crate::resources::starter_content(shell, this, tab, look))
                .into_any_element();
        }
        // The Library (#389): its chips and rows fill the Tab.
        (TabKind::Library, _) => {
            if let Some(list) = shell.library_tab(tab) {
                return div()
                    .id(("tab-content", tab.0))
                    .flex_1()
                    .min_h(px(0.0))
                    .child(list.clone())
                    .into_any_element();
            }
            div().into_any_element()
        }
        // Text Comparison (#393): its chips and Verse blocks fill the Tab.
        (TabKind::Tool(obs_engine::Tool::TextComparison), _) => {
            if let Some(pane) = shell.comparison(tab) {
                return div()
                    .id(("tab-content", tab.0))
                    .flex_1()
                    .min_h(px(0.0))
                    .child(pane.clone())
                    .into_any_element();
            }
            div().into_any_element()
        }
        // Settings and Keyboard shortcuts (#396): their page fills the Tab.
        (TabKind::Settings | TabKind::KeyboardShortcuts, _) => {
            if let Some(page) = shell.settings_page(tab) {
                return div()
                    .id(("tab-content", tab.0))
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .child(page.clone())
                    .into_any_element();
            }
            div().into_any_element()
        }
        _ => components::hint(format!("{} comes with its Tool's ticket.", t.title), look)
            .into_any_element(),
    };
    components::page(look)
        .id(("tab-content", tab.0))
        .flex_1()
        .min_h(px(0.0))
        .child(body)
        .children(word_study)
        .into_any_element()
}

/// Run command `id` in the Shell from a control in a Tab's content.
fn run_later(this: &WeakEntity<Shell>, id: &'static str, params: serde_json::Value, cx: &mut App) {
    let this = this.clone();
    cx.defer(move |cx| {
        if let Some(shell) = this.upgrade() {
            shell.update(cx, |s, cx| {
                s.run_in(cx, id, &params);
            });
        }
    });
}

/// A Resource with no text to read (a Cross-reference set, a People & places index): where its
/// data shows, and one Button that goes there (the egui Shell's `nothing_to_read`, #223).
fn nothing_to_read(doc: &ReadingDoc, this: &WeakEntity<Shell>, look: &Look) -> AnyElement {
    let name = &doc.manifest.abbreviation;
    let (message, button, id, params) = match doc.manifest.resource_type {
        ResourceType::CrossReferenceSet => (
            format!(
                "{name} has no text to read: its Cross-references show in the \
                 Cross-references Tool and the Passage Guide."
            ),
            "Show John 3:16",
            "tool.cross_references",
            json!({ "passage": "Jn 3:16" }),
        ),
        ResourceType::PeopleAndPlaces => (
            format!(
                "{name} has no text to read: its people and places show in the Factbook, \
                 the Atlas and the Timeline."
            ),
            "Show Abraham",
            "guide.factbook",
            json!({ "name": "Abraham" }),
        ),
        _ => (
            format!("{name} has no text to read."),
            "Open the Library",
            "library.open",
            json!({}),
        ),
    };
    let this = this.clone();
    let action = components::button("nothing-to-read", button, look)
        .on_click(move |_, _, cx| run_later(&this, id, params.clone(), cx));
    components::empty_state(message, action, look).into_any_element()
}

/// A Resource that could not be read: what failed in plain words, Retry (read it again) and
/// Details (the error itself), as the egui Shell's error state (#223).
fn could_not_open(
    name: &str,
    error: &str,
    details: bool,
    tab: TabId,
    this: &WeakEntity<Shell>,
    look: &Look,
) -> AnyElement {
    let retry = this.clone();
    let toggle = this.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::S)))
        .p(px(look.pt(space::L)))
        .child(
            components::error_state(format!("{name} could not be opened."), "", look)
                .test_support(),
        )
        .when(details, |d| {
            d.child(
                div()
                    .id(("error-details", tab.0))
                    .role(Role::Label)
                    .aria_label(SharedString::from(error.to_string()))
                    .child(components::hint(error.to_string(), look))
                    .test_support(),
            )
        })
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(look.pt(space::S)))
                .child(components::button(("retry", tab.0), RETRY, look).on_click(
                    move |_, _, cx| {
                        if let Some(shell) = retry.upgrade() {
                            shell.update(cx, |s, cx| {
                                s.load_pane(tab, cx);
                                cx.notify();
                            });
                        }
                    },
                ))
                .child(
                    components::button(
                        ("details", tab.0),
                        if details { HIDE_DETAILS } else { DETAILS },
                        look,
                    )
                    .on_click(move |_, _, cx| {
                        if let Some(shell) = toggle.upgrade() {
                            shell.update(cx, |s, cx| {
                                if let Some(ResourcePane::Failed { details, .. }) =
                                    s.panes.get_mut(&tab)
                                {
                                    *details = !*details;
                                }
                                cx.notify();
                            });
                        }
                    }),
                ),
        )
        .into_any_element()
}

/// Close `pane`'s Find bar: where the keyboard goes back to.
fn close_find_of<P: FindHost>(pane: &Entity<P>, cx: &mut App) -> FocusHandle {
    pane.update(cx, |p, cx| {
        p.close_find_bar();
        cx.notify();
    });
    pane.read(cx).find_focus()
}

/// The error state's buttons, named as the egui app's.
pub const RETRY: &str = "Retry";
pub const DETAILS: &str = "Details";
pub const HIDE_DETAILS: &str = "Hide details";

/// What a Tab header strip shows, read from the Session before drawing.
pub struct HeaderState {
    pub title: String,
    /// The title the header shows, as egui's `title`: a Resource Tab's Resource's own title
    /// ("KJV (test)", not the Tab's "KJV"), another Tab's title.
    pub shown_title: String,
    /// The Tab is the focused one: egui draws its header on the field colour, its Link-set
    /// bar wider.
    pub focused: bool,
    pub link: Option<char>,
    pub has_chip: bool,
    pub header_box: HeaderBox,
    /// The header box's accessible name ([`header_box_label`]).
    pub box_label: String,
    pub can_back: bool,
    pub can_forward: bool,
    pub location: String,
    /// A Resource Tab's parallel resources (#151): its Resource, and every Resource of its
    /// type in Preferred order.
    pub parallel: Option<Parallel>,
    /// Word Info is pinned to a word (#390): its header's chip says so.
    pub pinned: bool,
    /// The Tab's Text size Resource's name and size, for its Aa button (#292).
    pub text_size: Option<(String, f32)>,
    /// The header's star (#155): none for a Tab without a Current location, else the
    /// Favorite of its location, if it is one.
    pub star: Option<Option<i64>>,
}

/// The Parallel resources switcher of a Resource Tab's header (#151), as the egui Shell's
/// `parallel_resources`: ◀, a dropdown of the Resources of the Tab's Resource type in
/// Preferred order, ▶.
pub struct Parallel {
    /// The Tab's Resource.
    pub current: String,
    /// Each Resource of its type: id, abbreviation, title.
    pub resources: Vec<(String, String, String)>,
    /// The type's plural, as the controls name it ("Bibles").
    pub what: &'static str,
}

impl Parallel {
    fn of(shell: &Shell, tab: TabId) -> Option<Self> {
        let session = shell.session();
        let TabKind::Resource(current) = &session.workspace.tab(tab)?.kind else {
            return None;
        };
        let resources = obs_engine::parallel_resources(session, tab)
            .iter()
            .map(|e| {
                (
                    e.manifest.resource_id.clone(),
                    e.manifest.abbreviation.clone(),
                    e.manifest.title.clone(),
                )
            })
            .collect();
        let what = session.library.get(current).map_or("Resources", |e| {
            obs_engine::library_search::type_plural(e.manifest.resource_type)
        });
        Some(Self {
            current: current.clone(),
            resources,
            what,
        })
    }

    /// Whether there is another Resource to switch to.
    pub fn others(&self) -> bool {
        self.resources.len() > 1
    }

    /// What the dropdown shows: the Tab's Resource's abbreviation.
    pub fn shown(&self) -> String {
        self.resources
            .iter()
            .find(|(id, ..)| *id == self.current)
            .map_or_else(|| self.current.clone(), |(_, a, _)| a.clone())
    }
}

/// The accessible names of the Parallel resources switcher's controls, for Resources of the
/// plural `what` (the egui Shell's).
pub fn parallel_labels(what: &str) -> [String; 3] {
    [
        format!("Previous of your {what}"),
        format!("Show another of your {what} here"),
        format!("Next of your {what}"),
    ]
}

/// The link chip menu's items, as the egui Shell's `link_menu`: Not linked, then each Link set.
pub fn link_choices() -> Vec<(Option<char>, String)> {
    std::iter::once(None)
        .chain(obs_engine::LINK_SETS.iter().copied().map(Some))
        .map(|l| {
            let label = l.map_or_else(|| "Not linked".to_string(), |c| format!("Link set {c}"));
            (l, label)
        })
        .collect()
}

/// The Tab's window items (the egui Shell's `window_menu`, #388): Float in new window (unless it
/// is alone in a floating window already) and, in a floating window, Move to main window; each
/// with its command.
pub fn window_choices(ws: &obs_engine::Workspace, tab: TabId) -> Vec<(&'static str, &'static str)> {
    let window = ws.window_of(tab);
    let alone = window.is_some_and(|w| ws.window_tabs(w).len() == 1);
    let mut out = Vec::new();
    if !alone {
        out.push((FLOAT_IN_NEW_WINDOW, "tab.float"));
    }
    if window.is_some() {
        out.push((MOVE_TO_MAIN_WINDOW, "tab.dock"));
    }
    out
}

/// The window items' labels, as the egui Shell's.
pub const FLOAT_IN_NEW_WINDOW: &str = "Float in new window";
pub const MOVE_TO_MAIN_WINDOW: &str = "Move to main window";

/// A rule between a menu's groups of items.
fn menu_separator(look: &Look) -> Div {
    div()
        .my(px(look.pt(space::XS)))
        .h(px(tokens::stroke::HAIR))
        .bg(rgba(look.chrome.rule))
}

/// A window item of Tab `tab`'s menus: it closes the menu and runs `command` on the Tab.
fn window_item(
    tab: TabId,
    label: &'static str,
    command: &'static str,
    focus: FocusHandle,
    look: &Look,
    cx: &mut Context<TabView>,
) -> Button {
    components::menu_item(
        SharedString::from(format!("{command}-{}", tab.0)),
        label,
        None,
        look,
    )
    .track_focus(&focus)
    .on_click(cx.listener(move |this, _, window, cx| {
        this.close_menu(window, cx);
        this.run(cx, command, json!({ "tab": tab.0 }));
    }))
}

impl HeaderState {
    pub fn of(shell: &Shell, tab: TabId) -> Option<Self> {
        let t = shell.session().workspace.tab(tab)?;
        let session = shell.session();
        let shown_title = match &t.kind {
            TabKind::Resource(id) => (session.library.get(id))
                .map(|e| e.manifest.title.clone())
                .unwrap_or_default(),
            _ => t.title.clone(),
        };
        Some(Self {
            title: t.title.clone(),
            shown_title,
            focused: session.workspace.focused() == Some(tab),
            link: t.link,
            has_chip: t.kind.has_link_chip(),
            header_box: t.header_box(),
            box_label: header_box_label(t.header_box(), &t.kind, &t.title),
            can_back: t.history.can_go_back() || t.entry_history.can_go_back(),
            can_forward: t.history.can_go_forward() || t.entry_history.can_go_forward(),
            location: location_text(shell, tab),
            parallel: Parallel::of(shell, tab),
            pinned: shell.session().word_info.pinned,
            text_size: crate::text_size::RowState::of(shell, tab).map(|r| (r.name, r.size)),
            star: crate::favorites::star_of(shell.session(), tab),
        })
    }
}

/// Which of a Tab header's menus is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderMenu {
    /// The link chip's: Not linked, Link set A …
    Link,
    /// A linkable Tab's tab right-clicked: its Link sets, then Float in new window or Move to
    /// main window (#388).
    TabLink,
    /// Another Tab's tab right-clicked: Float in new window or Move to main window (#388).
    Window,
    /// The Parallel resources dropdown.
    Parallel,
    /// ⋯: Close Tab, Reopen closed Tab.
    More,
    /// A Resource Tab's Visual filters (#211), under its Filters button.
    Filters,
    /// A Bible Tab's interlinear lines (#143), under its ⏷ button.
    InterlinearLines,
    /// Aa: the Text size row of the Tab's Resource (#292).
    TextSize,
    /// ⋯ → Add to Favorites folder (#155): each folder and a New folder field.
    FavoriteFolder,
}

/// `key` (an engine key, "Shift+Enter") as people read it on this computer: "⇧Return" on
/// macOS, "Shift+Enter" elsewhere.
pub fn key_label(key: &str) -> String {
    use obs_engine::key_bindings::KeyStyle;
    let style = if cfg!(target_os = "macos") {
        KeyStyle::Mac
    } else {
        KeyStyle::Pc
    };
    obs_engine::key_bindings::key_label(key, style)
}

/// The GPUI key names an engine key name (`obs_engine::key_bindings::canonical_key`'s) is
/// pressed as. Plus is Shift+= on most keyboards, and Ctrl+= too (#137).
pub fn gpui_keys(name: &str) -> Vec<String> {
    let named = match name {
        "Up" => "up",
        "Down" => "down",
        "Left" => "left",
        "Right" => "right",
        "Escape" => "escape",
        "Tab" => "tab",
        "Backspace" => "backspace",
        "Enter" => "enter",
        "Insert" => "insert",
        "Delete" => "delete",
        "Home" => "home",
        "End" => "end",
        "PageUp" => "pageup",
        "PageDown" => "pagedown",
        "Space" => "space",
        "Colon" => ":",
        "Comma" => ",",
        "Minus" => "-",
        "Period" => ".",
        "Plus" => return vec!["+".into(), "=".into()],
        "Equals" => "=",
        "Semicolon" => ";",
        "Backslash" => "\\",
        "Slash" => "/",
        "Pipe" => "|",
        "Questionmark" => "?",
        "Exclamationmark" => "!",
        "OpenBracket" => "[",
        "CloseBracket" => "]",
        "OpenCurlyBracket" => "{",
        "CloseCurlyBracket" => "}",
        "Backtick" => "`",
        "Quote" => "'",
        // Letters, digits and F1–F35.
        other => return vec![other.to_lowercase()],
    };
    vec![named.to_string()]
}

/// Whether `keystroke` is the engine shortcut `shortcut` ("Ctrl+F", "Ctrl+Shift+P",
/// "Ctrl+Plus", "Alt+Left") on this computer ([`shortcut_matches_on`]).
pub fn shortcut_matches(shortcut: &str, keystroke: &gpui_kit::Keystroke) -> bool {
    shortcut_matches_on(shortcut, keystroke, cfg!(target_os = "macos"))
}

/// Whether `m` holds the command modifier, for Ctrl+C, Ctrl/Cmd-click and Ctrl+wheel (the egui
/// app's `command`): Ctrl, or on macOS Cmd too, as [`shortcut_matches`] reads Ctrl. Super is
/// not Ctrl on Linux or Windows.
pub fn command_held(m: &gpui_kit::Modifiers) -> bool {
    command_held_on(m, cfg!(target_os = "macos"))
}

/// [`command_held`] on macOS (`mac`) or another system.
pub fn command_held_on(m: &gpui_kit::Modifiers, mac: bool) -> bool {
    m.control || (mac && m.platform)
}

/// Whether `keystroke` is the engine shortcut `shortcut` on macOS (`mac`) or another system:
/// its key names are the engine's, read as GPUI names them. Ctrl is Ctrl; on macOS Cmd (GPUI's
/// `platform`) is taken for it too, as the egui app reads Ctrl as `command`. Elsewhere
/// `platform` is the Super or Windows key, which is not Ctrl.
pub fn shortcut_matches_on(shortcut: &str, keystroke: &gpui_kit::Keystroke, mac: bool) -> bool {
    let Ok(canonical) = obs_engine::key_bindings::canonical_key(shortcut) else {
        return false;
    };
    let mut parts: Vec<&str> = canonical.split('+').collect();
    let Some(name) = parts.pop() else {
        return false;
    };
    let m = keystroke.modifiers;
    let has = |held: &str| parts.contains(&held);
    // Plus is typed with Shift on most keyboards: Shift is not part of it.
    let shift_ok = name == "Plus" || has("Shift") == m.shift;
    gpui_keys(name)
        .iter()
        .any(|k| keystroke.key.eq_ignore_ascii_case(k))
        && has("Ctrl") == (m.control || (mac && m.platform))
        && shift_ok
        && has("Alt") == m.alt
}

/// One engine Tab in the dock: its header strip and its content.
pub struct TabView {
    pub(crate) shell: WeakEntity<Shell>,
    pub tab: TabId,
    focus: FocusHandle,
    /// The header's reference or Key box.
    reference: Entity<InputState>,
    /// The header menu that is open.
    menu: Option<HeaderMenu>,
    /// The open menu's items, in order: the keyboard goes to the first when it opens, and Up
    /// and Down move it between them.
    pub(crate) menu_items: Vec<FocusHandle>,
    /// How many items the open menu has.
    pub(crate) menu_len: usize,
    /// What opened the open menu: the keyboard goes back to it when the menu closes.
    menu_opener: Option<FocusHandle>,
    /// The open menu's element: the keyboard may be in a field or button of it that is not an
    /// item (Add to Favorites folder's New folder and Add).
    menu_container: FocusHandle,
    /// The menu whose opener the pointer went down on: that press toggles the menu, so the
    /// menu's click-away does not close it first.
    pub(crate) pressed_opener: Option<HeaderMenu>,
    /// The link chip, the Parallel resources dropdown and ⋯: the controls that open the
    /// header menus.
    chip: FocusHandle,
    parallel_button: FocusHandle,
    pub(crate) more_button: FocusHandle,
    /// A Resource Tab's Filters button and a Bible Tab's interlinear lines button (#382).
    pub(crate) filters_opener: FocusHandle,
    pub(crate) lines_opener: FocusHandle,
    aa_button: FocusHandle,
    /// The Tab's tab in its Panel's tab bar: where the keyboard goes when it is sent to the
    /// Tab (Ctrl+1…9, the Tab switcher, F6, #215).
    pub tab_button: FocusHandle,
    /// The Find bar's field (#381), made when the bar first opens.
    find_field: Option<Entity<InputState>>,
    /// The Add to Favorites folder menu's New folder field (#155), in its window.
    pub(crate) new_folder: Option<(gpui_kit::AnyWindowHandle, Entity<InputState>)>,
    /// The header's width and the room its title had, as laid out in the last frame: egui
    /// shows the title only in a header `size::HEADER_NARROW` wide or more, with
    /// `size::HEADER_TITLE_MIN` of room for it (#475).
    header_width: Rc<std::cell::Cell<f32>>,
    title_room: Rc<std::cell::Cell<f32>>,
    /// As laid out in the last frame, for egui's `second_line` and box width (#303): the
    /// header's first line from its box on, its Aa, ★ and ⋯, and its Resource's controls
    /// (egui's `header_controls` and `header_resource_controls`).
    header_rest: Rc<std::cell::Cell<f32>>,
    header_controls: Rc<std::cell::Cell<f32>>,
    header_resource_controls: Rc<std::cell::Cell<f32>>,
}

impl TabView {
    pub fn new(
        shell: WeakEntity<Shell>,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let reference = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&reference, window, |this, state, event, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let text = state.read(cx).value().to_string();
                let tab = this.tab;
                let shell = this.shell.clone();
                // A Filter box filters as it is typed in; Enter goes nowhere.
                let filter = shell.upgrade().is_some_and(|s| {
                    (s.read(cx).session().workspace.tab(tab))
                        .is_some_and(|t| t.header_box() == HeaderBox::Filter)
                });
                if filter {
                    return;
                }
                cx.defer(move |cx| {
                    if let Some(shell) = shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            s.run_in(cx, "tab.go", &json!({ "tab": tab.0, "text": text }));
                        });
                    }
                });
            }
        })
        .detach();
        Self {
            shell,
            tab,
            focus: cx.focus_handle(),
            reference,
            menu: None,
            menu_items: Vec::new(),
            menu_len: 0,
            menu_opener: None,
            menu_container: cx.focus_handle(),
            pressed_opener: None,
            chip: cx.focus_handle(),
            parallel_button: cx.focus_handle(),
            more_button: cx.focus_handle(),
            filters_opener: cx.focus_handle(),
            lines_opener: cx.focus_handle(),
            aa_button: cx.focus_handle(),
            tab_button: cx.focus_handle(),
            find_field: None,
            new_folder: None,
            header_width: Rc::default(),
            title_room: Rc::default(),
            header_rest: Rc::default(),
            header_controls: Rc::default(),
            header_resource_controls: Rc::default(),
        }
    }

    /// Put the keyboard in the header's box (Settings opened with Ctrl+, is ready to type).
    pub fn focus_header_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reference.update(cx, |s, cx| s.focus(window, cx));
    }

    /// The Tab's view has the keyboard: one of its header's controls, its content, or its tab.
    pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx) || self.tab_button.is_focused(window)
    }

    /// Open header menu `menu` from the control `opener` (or close it when it is open).
    pub fn toggle_menu(
        &mut self,
        menu: HeaderMenu,
        opener: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu == Some(menu) {
            self.close_menu(window, cx);
        } else {
            self.open_menu_from(menu, opener, window, cx);
        }
    }

    /// Open header menu `menu`, with the keyboard on its first item; `opener` gets the keyboard
    /// back when it closes (as egui menus do).
    pub fn open_menu_from(
        &mut self,
        menu: HeaderMenu,
        opener: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(menu);
        self.menu_opener = Some(opener);
        self.pressed_opener = None;
        let first = self.menu_item(0, cx);
        window.focus(&first, cx);
        cx.notify();
    }

    /// Close the open menu. If the keyboard was in it, it goes back to what opened it.
    pub(crate) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let opener = self.menu_opener.take();
        let in_menu = self.menu_items.iter().any(|f| f.is_focused(window))
            || self.menu_container.contains_focused(window, cx);
        if in_menu && let Some(opener) = opener {
            window.focus(&opener, cx);
        }
        cx.notify();
    }

    /// The focus handle of the open menu's item `i`.
    pub(crate) fn menu_item(&mut self, i: usize, cx: &mut Context<Self>) -> FocusHandle {
        while self.menu_items.len() <= i {
            self.menu_items.push(cx.focus_handle());
        }
        self.menu_items[i].clone()
    }

    /// A key in the open menu: Esc closes it, Up and Down move between its items.
    fn menu_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.menu_len.min(self.menu_items.len());
        let at = self.menu_items[..n]
            .iter()
            .position(|f| f.is_focused(window));
        let next = match (ev.keystroke.key.as_str(), at) {
            ("escape", _) => {
                self.close_menu(window, cx);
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

    /// The pointer went down outside the open menu: it closes, unless the press is on its own
    /// opener, which toggles it.
    fn menu_clicked_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() && self.pressed_opener.take() != self.menu {
            self.close_menu(window, cx);
        }
    }

    /// The menu `menu` (its opener `opener`) as an element: it takes the keyboard's Esc, Up
    /// and Down, and closes on a press outside it. A menu observed by the test driver
    /// (`test_support`) is observed before its focus is tracked here, so the driver sees it.
    pub(crate) fn menu_frame<E: InteractiveElement>(&self, menu: E, cx: &mut Context<Self>) -> E {
        menu.track_focus(&self.menu_container)
            .on_key_down(cx.listener(Self::menu_key_down))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.menu_clicked_away(window, cx);
            }))
    }

    /// The header menu that is open.
    pub fn open_menu(&self) -> Option<HeaderMenu> {
        self.menu
    }

    /// The Find bar's row under the header (#175, the egui Shell's `find_row`), while the
    /// pane's bar is open: the field, the count, Previous and Next, Close, the options and
    /// Search all Resources. Enter and Shift+Enter in the field step; Esc closes the bar.
    fn find_row<P: FindHost>(
        &mut self,
        pane: &Entity<P>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (focus, text, status, options) = pane
            .read(cx)
            .find_bar()
            .map(|b| (b.focus, b.text.clone(), b.status(), b.options))?;
        let field = match &self.find_field {
            Some(f) => f.clone(),
            None => {
                let state = cx.new(|cx| InputState::new(window, cx));
                let weak = pane.downgrade();
                cx.subscribe_in(&state, window, move |_, state, event, _, cx| {
                    let text = state.read(cx).value().to_string();
                    let _ = weak.update(cx, |p, cx| {
                        match event {
                            InputEvent::Change => {
                                if let Some(bar) = p.find_bar_mut() {
                                    bar.text = text;
                                }
                            }
                            InputEvent::PressEnter { shift, .. } => p.step_find_bar(!shift),
                            _ => return,
                        }
                        cx.notify();
                    });
                })
                .detach();
                self.find_field = Some(state.clone());
                state
            }
        };
        if focus {
            pane.update(cx, |p, _| {
                if let Some(bar) = p.find_bar_mut() {
                    bar.focus = false;
                }
            });
            field.update(cx, |s, cx| {
                if s.value().as_ref() != text {
                    s.set_value(text.clone(), window, cx);
                }
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        }
        let ch = look.chrome;
        let any = matches!(status, crate::find::FindStatus::Found { total, .. } if total > 0);
        let step = |forward: bool, pane: &Entity<P>| {
            let pane = pane.downgrade();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = pane.update(cx, |p, cx| {
                    p.step_find_bar(forward);
                    cx.notify();
                });
            }
        };
        let option = |id: &'static str,
                      label: &'static str,
                      name: &'static str,
                      tip: &'static str,
                      on: bool,
                      pane: &Entity<P>| {
            let pane = pane.downgrade();
            let ch = look.chrome;
            components::button(id, label, look)
                .accessibility_label(name)
                .with_tip(tip)
                .selected(on)
                .when(on, |b| b.bg(rgba(ch.selection)))
                .on_click(move |_, _, cx| {
                    let _ = pane.update(cx, |p, cx| {
                        if let Some(o) = p.find_bar_mut().map(|b| &mut b.options) {
                            match id {
                                "find-case" => o.match_case = !o.match_case,
                                "find-word" => o.whole_word = !o.whole_word,
                                _ => o.ignore_diacritics = !o.ignore_diacritics,
                            }
                        }
                        cx.notify();
                    });
                })
        };
        let shell = self.shell.clone();
        let tab = self.tab;
        let typed = text.trim().to_string();
        Some(
            div()
                .id(("find-row", self.tab.0))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .px(px(look.pt(space::S)))
                .py(px(look.pt(space::XS)))
                .bg(rgba(ch.surface))
                .border_b_1()
                .border_color(rgba(ch.rule))
                .capture_key_down(
                    cx.listener(|this, ev: &gpui_kit::KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "escape" {
                            this.close_find(window, cx);
                            cx.stop_propagation();
                        }
                    }),
                )
                .child(components::text_field(
                    ("find-field", self.tab.0),
                    &field,
                    crate::find::FIND_HINT,
                    look,
                    window,
                    cx,
                ))
                .child(
                    div()
                        .id(("find-status", self.tab.0))
                        .role(Role::Status)
                        .aria_label(SharedString::from(crate::find::status_text(status)))
                        .test_support()
                        .min_w(px(look.pt(size::LABEL_COLUMN)))
                        .text_color(rgba(ch.muted))
                        .text_size(px(look.pt(text::SMALL)))
                        .child(crate::find::status_text(status)),
                )
                .child(
                    components::icon_button_with_tip(
                        "find-previous",
                        Icon::ChevronUp,
                        "Previous match",
                        format!("Previous match ({})", key_label("Shift+Enter")),
                        look,
                    )
                    .disabled(!any)
                    .on_click(step(false, pane)),
                )
                .child(
                    components::icon_button_with_tip(
                        "find-next",
                        Icon::ChevronDown,
                        "Next match",
                        format!("Next match ({})", key_label("Enter")),
                        look,
                    )
                    .disabled(!any)
                    .on_click(step(true, pane)),
                )
                .child(
                    components::icon_button_with_tip(
                        "find-close",
                        Icon::Close,
                        "Close",
                        format!("Close ({})", key_label("Escape")),
                        look,
                    )
                    // The keyboard goes back to the pane, as Esc gives it back.
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
                )
                .child(option(
                    "find-case",
                    "Aa",
                    "Match case",
                    "Match case",
                    options.match_case,
                    pane,
                ))
                .child(option(
                    "find-word",
                    "Whole word",
                    "Whole word",
                    "Whole word",
                    options.whole_word,
                    pane,
                ))
                .child(option(
                    "find-diacritics",
                    "Ignore diacritics",
                    "Ignore diacritics",
                    "Ignore diacritics: “αγαπη” finds ἀγάπη, “agape” too",
                    options.ignore_diacritics,
                    pane,
                ))
                .child(
                    components::button("find-search-all", "Search all Resources", look)
                        .with_tip("Open Search with this text")
                        .disabled(typed.is_empty())
                        .on_click(move |_, _, cx| {
                            let text = typed.clone();
                            if let Some(shell) = shell.upgrade() {
                                shell.update(cx, |s, cx| s.search_all(cx, tab, &text));
                            }
                        }),
                )
                .into_any_element(),
        )
    }

    /// Close the Find bar and give the keyboard back to the pane (or a Text Comparison's
    /// blocks, #393).
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let focus = if let Some(pane) = shell.read(cx).pane(self.tab).cloned() {
            close_find_of(&pane, cx)
        } else if let Some(pane) = shell.read(cx).comparison(self.tab).cloned() {
            close_find_of(&pane, cx)
        } else {
            return;
        };
        window.focus(&focus, cx);
    }

    /// Whether the Tab's Find bar is open with the keyboard in its pane (or a Text
    /// Comparison's blocks) or the Tab itself: Esc there closes it.
    fn find_open_here(&self, window: &Window, cx: &App) -> bool {
        let Some(shell) = self.shell.upgrade() else {
            return false;
        };
        let s = shell.read(cx);
        let open = |bar: bool, focus: FocusHandle| {
            bar && (focus.contains_focused(window, cx) || self.focus.is_focused(window))
        };
        if let Some(p) = s.pane(self.tab) {
            let p = p.read(cx);
            return open(p.find().is_some(), p.focus_handle().clone());
        }
        if let Some(p) = s.comparison(self.tab) {
            let p = p.read(cx);
            return open(p.find().is_some(), p.focus_handle().clone());
        }
        false
    }

    /// A key in the Tab: its Find shortcut (`tab.find`, Ctrl+F unless rebound) opens the Find
    /// bar through the engine; Esc puts the selection toolbar away, closes the Find bar while
    /// no field has the keyboard (the pane or the Tab itself has it) and unpins Word Info
    /// (`word_info.unpin`), as in the egui app.
    fn tab_key(
        &mut self,
        ev: &gpui_kit::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(shell) = self.shell.upgrade() else {
            return false;
        };
        let session = shell.read(cx).session();
        let ks = &ev.keystroke;
        if session
            .shortcut("tab.find")
            .is_some_and(|k| shortcut_matches(k, ks))
        {
            self.run(cx, "tab.find", json!({ "tab": self.tab.0 }));
            return true;
        }
        if ks.key != "escape" {
            return false;
        }
        let unpin = session.word_info.pinned;
        // A Word Study's chooser goes back to the number shown before (#390).
        let stop_choosing = crate::word_study::can_stop_choosing(session, self.tab);
        // So does a Topic Guide's (#391).
        let stop_choosing_topic = crate::topic_guide::can_stop_choosing_topic(session, self.tab);
        // And a Factbook's (#392).
        let stop_choosing_factbook = crate::factbook::can_stop_choosing_factbook(session, self.tab);
        let pane = shell.read(cx).pane(self.tab).cloned();
        // Esc puts the selection toolbar away wherever in the Tab the keyboard is, as egui's
        // does (#382); the key goes on.
        if let Some(p) = &pane {
            p.update(cx, |p, cx| {
                if p.toolbar() {
                    p.hide_toolbar();
                    cx.notify();
                }
            });
        }
        let find_open = self.find_open_here(window, cx);
        if find_open {
            self.close_find(window, cx);
        }
        if unpin {
            self.run(cx, "word_info.unpin", json!({}));
        }
        if stop_choosing {
            // Out of the box too, so it shows the number again (egui's box lets go on Esc).
            window.focus(&self.focus, cx);
            let (shell, tab) = (self.shell.clone(), self.tab);
            cx.defer(move |cx| {
                if let Some(shell) = shell.upgrade() {
                    shell.update(cx, |s, cx| {
                        s.session_mut().workspace.user_focused(tab);
                        s.session_mut().stop_choosing(tab);
                        cx.notify();
                    });
                }
            });
        }
        if stop_choosing_topic {
            window.focus(&self.focus, cx);
            let (shell, tab) = (self.shell.clone(), self.tab);
            cx.defer(move |cx| {
                if let Some(shell) = shell.upgrade() {
                    shell.update(cx, |s, cx| {
                        s.session_mut().workspace.user_focused(tab);
                        s.session_mut().stop_choosing_topic(tab);
                        cx.notify();
                    });
                }
            });
        }
        if stop_choosing_factbook {
            window.focus(&self.focus, cx);
            let (shell, tab) = (self.shell.clone(), self.tab);
            cx.defer(move |cx| {
                if let Some(shell) = shell.upgrade() {
                    shell.update(cx, |s, cx| {
                        s.session_mut().workspace.user_focused(tab);
                        s.session_mut().stop_choosing_factbook(tab);
                        cx.notify();
                    });
                }
            });
        }
        find_open || unpin || stop_choosing || stop_choosing_topic || stop_choosing_factbook
    }

    pub(crate) fn run(&self, cx: &mut App, id: &'static str, params: serde_json::Value) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    s.run_in(cx, id, &params);
                });
            }
        });
    }

    /// The Tab's header strip; `chip_mark` notes where its link chip is laid out, for the
    /// tour's Link sets Coach mark (#218).
    fn header(
        &mut self,
        state: HeaderState,
        chip_mark: Option<AnyElement>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ch = look.chrome;
        let tab = self.tab;
        let HeaderState {
            title,
            shown_title,
            focused: tab_focused,
            link,
            has_chip,
            header_box,
            box_label,
            can_back,
            can_forward,
            location,
            parallel,
            pinned,
            text_size,
            star,
        } = state;
        // Word Info's header has no box and no history (#390): "Pinned" or "Follows hover".
        let follows_hover = header_box == HeaderBox::FollowsHover;
        // egui's `header` (#489): ← → only before a Key box (`history_buttons`), and no box
        // for a Tab with no Key (`header_box`, `HeaderBox::Keyless`: Home, Search, About…).
        let has_history = matches!(
            header_box,
            HeaderBox::Reference
                | HeaderBox::Lexicon
                | HeaderBox::Headword
                | HeaderBox::Word
                | HeaderBox::Name
                | HeaderBox::Topic
        );
        let has_box = !follows_hover && header_box != HeaderBox::Keyless;
        // The box shows the location while it is not being typed in; a Filter box keeps what
        // is typed (#389).
        let focused = self.reference.read(cx).focus_handle(cx).is_focused(window);
        if header_box != HeaderBox::Filter
            && !focused
            && self.reference.read(cx).value().as_ref() != location
        {
            self.reference
                .update(cx, |s, cx| s.set_value(location, window, cx));
        }
        let chip_label: SharedString = match link {
            Some(c) => format!("Link set {c} for {title}").into(),
            None => format!("Not linked: {title}").into(),
        };
        let chip_text: SharedString = link.map_or("–".to_string(), |c| c.to_string()).into();
        let resource_controls = parallel.is_some();
        let (width, room) = (self.header_width.get(), self.title_room.get());
        // egui's `narrow` is the room inside `inset::BAR` (`space::M` each side); the header
        // is measured across its padding.
        let narrow = width > 0.0 && width - look.pt(2.0 * space::M) < look.pt(size::HEADER_NARROW);
        let shows_title = width == 0.0 || (!narrow && room >= look.pt(size::HEADER_TITLE_MIN));
        // egui's `header`: from the widths of the last frame, the room the box leaves for the
        // controls after it (Aa, ★, ⋯), and whether the Resource's controls go to a second line
        // (#303): they do before the box is too short for a whole reference. The box is as wide
        // as the room left, up to `size::HEADER_BOX`, at least `size::FIELD_NUMBER`.
        let gap = look.pt(space::XS);
        let full_box = look.pt(if narrow {
            size::HEADER_BOX_NARROW
        } else {
            size::HEADER_BOX
        });
        let (rest, controls, resource) = (
            self.header_rest.get(),
            self.header_controls.get(),
            self.header_resource_controls.get(),
        );
        let (second_line, box_width) = if rest > 0.0 {
            let room = rest - controls - 2.0 * gap;
            let second_line = resource_controls
                && resource > 0.0
                && room - resource - gap < look.pt(size::HEADER_BOX_NARROW);
            let room = if second_line {
                room
            } else {
                room - resource - gap
            };
            let width = room.min(full_box).max(look.pt(size::FIELD_NUMBER));
            (second_line, width)
        } else {
            (false, full_box)
        };
        // In egui's order on screen (its right-to-left `resource_controls`): the parallel
        // resources, a Bible Tab's Interlinear controls, a Resource Tab's Filters (#382).
        let resource_group = resource_controls.then(|| {
            div()
                .relative()
                .child(measure(&self.header_resource_controls))
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .children(parallel.map(|p| self.parallel_controls(&p, look, cx)))
                .children(self.interlinear_controls(look, cx))
                .children(self.filters_button(look, cx))
        });
        let (first_line_resource, second_line_resource) = if second_line {
            (None, resource_group)
        } else {
            (resource_group, None)
        };
        let left = div()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .when(has_chip, |row| {
                row.child(
                    components::link_chip(("link-chip", tab.0), chip_text, link, look)
                        .accessibility_label(chip_label)
                        .track_focus(&self.chip)
                        .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                            this.pressed_opener = Some(HeaderMenu::Link);
                        }))
                        // The egui chip's menu: Not linked, Link set A … D.
                        .on_click(cx.listener(|this, _, window, cx| {
                            let opener = this.chip.clone();
                            this.toggle_menu(HeaderMenu::Link, opener, window, cx);
                        }))
                        .children(chip_mark),
                )
            })
            .children(crate::contents::contents_button(&self.shell, tab, look, cx))
            .when(follows_hover, |row| {
                row.child(follows_hover_chip(tab, pinned, look, cx))
            })
            .when(has_history, |row| {
                row.child(
                    components::frameless_icon_button(
                        ("back", tab.0),
                        Icon::Back,
                        format!("Back in {title}"),
                        look,
                    )
                    .when(!can_back, |b| b.opacity(0.4))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run(cx, "tab.back", json!({ "tab": tab.0 }));
                    })),
                )
                .child(
                    components::frameless_icon_button(
                        ("forward", tab.0),
                        Icon::Forward,
                        format!("Forward in {title}"),
                        look,
                    )
                    .when(!can_forward, |b| b.opacity(0.4))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run(cx, "tab.forward", json!({ "tab": tab.0 }));
                    })),
                )
            });
        // Aa, ★ and ⋯, measured as egui's `header_controls`.
        let own_controls = div()
            .relative()
            .child(measure(&self.header_controls))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::XS)))
            // Aa opens the Text size row on its own, when the Tab has a Text size Resource
            // (#292); it stays open while it is used.
            .children(text_size.map(|(name, size)| {
                components::button(("aa", tab.0), "Aa", look)
                    .accessibility_label(crate::text_size::aa_name(&name))
                    .with_tip(format!("Text size for {name}: {size:.0} pt"))
                    .text_color(rgba(ch.muted))
                    .track_focus(&self.aa_button)
                    .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                        this.pressed_opener = Some(HeaderMenu::TextSize);
                    }))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let opener = this.aa_button.clone();
                        this.toggle_menu(HeaderMenu::TextSize, opener, window, cx);
                    }))
            }))
            .children(star.map(|favorite| {
                let session = self.shell.upgrade();
                let button = match &session {
                    Some(s) => crate::favorites::star_button(
                        tab,
                        favorite,
                        &title,
                        s.read(cx).session(),
                        look,
                    ),
                    None => Button::new(("favorite-star", tab.0)),
                };
                button.on_click(cx.listener(move |this, _, _, cx| {
                    let (id, params) = crate::favorites::star_command(tab, favorite);
                    this.run(cx, id, params);
                }))
            }))
            .child(
                components::icon_button(
                    ("more", tab.0),
                    Icon::More,
                    format!("More for {title}"),
                    look,
                )
                .track_focus(&self.more_button)
                .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                    this.pressed_opener = Some(HeaderMenu::More);
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    let opener = this.more_button.clone();
                    this.toggle_menu(HeaderMenu::More, opener, window, cx);
                })),
            );
        // egui lays the controls after the box out right to left from the header's right edge:
        // ⋯ stays there, and without room they run over the box rather than out of the header.
        let right_to_left = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .justify_end()
            .items_center()
            .gap(px(look.pt(space::XS)))
            // The title, cut short with "…", right before the controls after it: egui lays them
            // and then the title out right to left (#475). As wide as the room left: shown with
            // room for more than a few letters, in a header that is not narrow (as laid out in
            // the last frame; the first shows it).
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .justify_end()
                    .child(measure(&self.title_room))
                    .when(shows_title, |room| {
                        room.child(
                            div()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(rgba(ch.muted))
                                .text_size(px(look.pt(text::SMALL)))
                                .child(SharedString::from(shown_title)),
                        )
                    }),
            )
            .children(first_line_resource)
            .child(own_controls);
        // From the box to ⋯: the room egui's box starts at (`ui.available_width()` there).
        let rest_of_line = div()
            .relative()
            .child(measure(&self.header_rest))
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .when(has_box, |row| {
                // The box keeps its width; its place gives way only when the header has no
                // room even for it (egui's box runs under the controls then).
                row.child(div().w(px(box_width)).min_w(px(0.0)).child(
                    div().w(px(box_width)).child(components::text_field_filling(
                        ("reference", tab.0),
                        &self.reference,
                        box_label,
                        look,
                        window,
                        cx,
                    )),
                ))
            })
            .child(right_to_left);
        div()
            .id(("tab-header", tab.0))
            .relative()
            .child(measure(&self.header_width))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(look.pt(space::S)))
            // egui's `inset::BAR` and the `space::XS` it adds before the link chip, clear of
            // the Link-set bar (`link_set_bar`).
            .pl(px(look.pt(space::M + space::XS)))
            .pr(px(look.pt(space::M)))
            .py(px(look.pt(space::XS)))
            .bg(rgba(if tab_focused { ch.field } else { ch.surface }))
            .border_b_1()
            .border_color(rgba(ch.rule))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::XS)))
                    .child(left)
                    .child(rest_of_line),
            )
            // egui's second line: the Resource's controls alone, at the right.
            .children(second_line_resource.map(|controls| {
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .items_center()
                    .child(controls)
            }))
    }

    /// The Parallel resources switcher (#151): ◀, the dropdown, ▶; disabled when the library
    /// has no other Resource of the Tab's type. The Tab is the focused one before it switches.
    fn parallel_controls(&self, p: &Parallel, look: &Look, cx: &mut Context<Self>) -> Div {
        let tab = self.tab;
        let others = p.others();
        let [previous, choose, next] = parallel_labels(p.what);
        let none = format!("There are no other {} in the library", p.what);
        let step = |id: &'static str, icon: Icon, name: String, cx: &mut Context<Self>| {
            components::icon_button((id, tab.0), icon, name, look)
                .disabled(!others)
                .when(!others, |b| b.opacity(0.4))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_menu(window, cx);
                    this.run_focused(cx, id, json!({ "tab": tab.0 }));
                }))
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::XXS)))
            .child(step(
                "tab.parallel_previous",
                Icon::ChevronLeft,
                if others { previous } else { none.clone() },
                cx,
            ))
            // egui's ComboBox (`parallel_resources`): at least 72 points, the abbreviation
            // small and whole, ▾.
            .child(
                components::combo_box(
                    ("parallel", tab.0),
                    p.shown(),
                    self.menu == Some(HeaderMenu::Parallel),
                    look,
                )
                .min_w(px(look.pt(size::HEADER_CHOOSER)))
                .flex_none()
                .text_size(px(look.pt(text::SMALL)))
                .accessibility_label(if others { choose } else { none.clone() })
                .disabled(!others)
                .when(!others, |b| b.opacity(0.4))
                .track_focus(&self.parallel_button)
                .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                    this.pressed_opener = Some(HeaderMenu::Parallel);
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    let opener = this.parallel_button.clone();
                    this.toggle_menu(HeaderMenu::Parallel, opener, window, cx);
                })),
            )
            .child(step(
                "tab.parallel_next",
                Icon::ChevronRight,
                if others { next } else { none },
                cx,
            ))
    }

    /// Run command `id` on this Tab as the focused one, as the egui header's controls do.
    pub(crate) fn run_focused(&self, cx: &mut App, id: &'static str, params: serde_json::Value) {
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

    /// The open header menu, over the pane: a click on it goes to the menu only. Its items
    /// take the keyboard (the first when it opens); the current Link set or Resource is the
    /// selected item, for screen readers too.
    fn header_menu(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.menu?;
        let shell = self.shell.upgrade()?;
        let tab = self.tab;
        let top = px(look.pt(size::CONTROL) + look.pt(space::M));
        let m = match menu {
            // Drawn under their buttons, in the header (`crate::filters`, `crate::interlinear`).
            HeaderMenu::Filters | HeaderMenu::InterlinearLines => return None,
            HeaderMenu::More => self.more_menu(look, window, cx),
            HeaderMenu::TextSize => {
                let Some(row) = self.text_size_row(0, look, window, cx) else {
                    // The Tab no longer has a Text size Resource: the menu closes.
                    self.close_menu(window, cx);
                    return None;
                };
                self.menu_len = 4;
                components::menu(crate::text_size::aa_name(&row.1), look)
                    .absolute()
                    .occlude()
                    .top(top)
                    .right(px(look.pt(space::XXL)))
                    .min_w(px(look.pt(size::FIELD_WIDE)))
                    .child(row.0)
            }
            HeaderMenu::FavoriteFolder => self
                .favorite_folder_menu(look, window, cx)
                .absolute()
                .occlude()
                .top(top)
                .right(px(look.pt(space::S))),
            HeaderMenu::Link | HeaderMenu::TabLink | HeaderMenu::Window => {
                let ws = &shell.read(cx).session().workspace;
                let current = ws.tab(tab)?.link;
                let windows = if menu == HeaderMenu::Link {
                    Vec::new()
                } else {
                    window_choices(ws, tab)
                };
                let (name, choices) = if menu == HeaderMenu::Window {
                    ("Window", Vec::new())
                } else {
                    ("Link set", link_choices())
                };
                let mut m = components::menu(name, look)
                    .absolute()
                    .occlude()
                    .top(top)
                    .left(px(look.pt(space::S)));
                let links = choices.len();
                self.menu_len = links + windows.len();
                for (i, (l, label)) in choices.into_iter().enumerate() {
                    let set = l.map(String::from).unwrap_or_default();
                    let id = SharedString::from(format!("link-{}-{}", tab.0, l.unwrap_or('-')));
                    let focus = self.menu_item(i, cx);
                    m = m.child(
                        components::menu_item(id, label, None, look)
                            .track_focus(&focus)
                            .aria_selected(current == l)
                            .when(current == l, |b| b.bg(rgba(look.chrome.selection)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_menu(window, cx);
                                this.run(cx, "tab.link", json!({ "tab": tab.0, "set": set }));
                            })),
                    );
                }
                if links > 0 && !windows.is_empty() {
                    m = m.child(menu_separator(look));
                }
                for (j, (label, command)) in windows.into_iter().enumerate() {
                    let focus = self.menu_item(links + j, cx);
                    m = m.child(window_item(tab, label, command, focus, look, cx));
                }
                m
            }
            HeaderMenu::Parallel => {
                let p = Parallel::of(shell.read(cx), tab)?;
                let mut m = components::menu(format!("Your {}", p.what), look)
                    .absolute()
                    .occlude()
                    .top(top)
                    .right(px(look.pt(space::XXL)));
                self.menu_len = p.resources.len();
                for (i, (id, abbreviation, title)) in p.resources.iter().enumerate() {
                    let label = format!("{abbreviation} — {title}");
                    let chosen = *id == p.current;
                    let id = id.clone();
                    let focus = self.menu_item(i, cx);
                    m = m.child(
                        components::menu_item(
                            SharedString::from(format!("parallel-{}-{id}", tab.0)),
                            label,
                            None,
                            look,
                        )
                        .track_focus(&focus)
                        .aria_selected(chosen)
                        .when(chosen, |b| b.bg(rgba(look.chrome.selection)))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.close_menu(window, cx);
                                if !chosen {
                                    let params = json!({ "tab": tab.0, "id": id });
                                    this.run_focused(cx, "tab.parallel", params);
                                }
                            },
                        )),
                    );
                }
                m
            }
        };
        Some(self.menu_frame(m, cx).into_any_element())
    }

    /// The Text size row of the Tab's Text size Resource (#292), with the open menu's items
    /// from `first` as its four keyboard stops, and the Resource's name.
    fn text_size_row(
        &mut self,
        first: usize,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, String)> {
        let shell = self.shell.upgrade()?;
        let state = crate::text_size::RowState::of(shell.read(cx), self.tab)?;
        let slider = crate::text_size::slider_state(&shell, self.tab, cx);
        // Tab reaches each of them too, as in egui's popover.
        let focus = [0, 1, 2, 3].map(|i| self.menu_item(first + i, cx).tab_stop(true));
        let row = crate::text_size::row(
            &state,
            self.tab,
            &slider,
            &focus,
            &self.shell,
            look,
            window,
            cx,
        );
        Some((row, state.name))
    }

    fn more_menu(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let tab = self.tab;
        // A Tab with a reading pane or a Text Comparison (#393) offers Find, with its key (the
        // egui Tab menu's, #381).
        let find_key = self.shell.upgrade().and_then(|shell| {
            let shell = shell.read(cx);
            if shell.pane(tab).is_none() && shell.comparison(tab).is_none() {
                return None;
            }
            Some(shell.session().shortcut("tab.find").map(key_label))
        });
        // A Guide Tab's sections and Reset arrangement (#390, the egui `guide_menu`).
        let guide_items = self.shell.upgrade().and_then(|shell| {
            let session = shell.read(cx).session();
            match session.workspace.tab(tab)?.kind {
                TabKind::Guide(g) if !g.sections().is_empty() => {
                    Some(crate::guide::guide_menu_items(session, g))
                }
                _ => None,
            }
        });
        let guide_len = guide_items.as_ref().map_or(0, Vec::len);
        let windows = self.shell.upgrade().map_or_else(Vec::new, |shell| {
            window_choices(&shell.read(cx).session().workspace, tab)
        });
        // The Library's offers Import… (#389), after Find as in egui's Tab menu.
        let library = self.shell.upgrade().is_some_and(|shell| {
            (shell.read(cx).session().workspace.tab(tab))
                .is_some_and(|t| t.kind == TabKind::Library)
        });
        // A Tab with a Current location can go into a Favorites folder (#155).
        let favorite = self.shell.upgrade().is_some_and(|shell| {
            crate::favorites::star_of(shell.read(cx).session(), tab).is_some()
        });
        let finds = usize::from(find_key.is_some());
        let imports = usize::from(library);
        let favorites = usize::from(favorite);
        // In egui's order: Find, Import… (the Library's), the Guide's items, Add to Favorites
        // folder, the window items, then Close and Reopen.
        let first = finds + imports + guide_len + favorites + windows.len();
        // The Text size row is drawn first and used in place (#292): a click inside the menu
        // leaves it open. Its controls come after the menu's commands for Up and Down, so the
        // keyboard still opens the menu on its first command.
        let size_row = self
            .text_size_row(first + 2, look, window, cx)
            .map(|(row, _)| row);
        self.menu_len = first + 2 + if size_row.is_some() { 4 } else { 0 };
        let find = self.menu_item(0, cx);
        let import = self.menu_item(finds, cx);
        let guide_focus: Vec<FocusHandle> = (0..guide_len)
            .map(|i| self.menu_item(finds + imports + i, cx))
            .collect();
        let folder = self.menu_item(finds + imports + guide_len, cx);
        let (close, reopen) = (self.menu_item(first, cx), self.menu_item(first + 1, cx));
        let window_items: Vec<Button> = windows
            .into_iter()
            .enumerate()
            .map(|(j, (label, command))| {
                let focus = self.menu_item(finds + imports + guide_len + favorites + j, cx);
                window_item(tab, label, command, focus, look, cx)
            })
            .collect();
        let guide_part = guide_items.is_some();
        components::menu("Tab menu", look)
            .absolute()
            // Over the pane: a click on the menu goes to the menu only.
            .occlude()
            .top(px(look.pt(size::CONTROL) + look.pt(space::M)))
            .right(px(look.pt(space::S)))
            .when_some(size_row, |menu, row| {
                menu.child(row).child(
                    div()
                        .h(px(crate::tokens::stroke::HAIR))
                        .my(px(look.pt(space::XS)))
                        .bg(rgba(look.chrome.rule)),
                )
            })
            .when_some(find_key, |menu, key| {
                menu.child(
                    components::menu_item(("find", tab.0), "Find…", key.as_deref(), look)
                        .track_focus(&find)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close_menu(window, cx);
                            this.run(cx, "tab.find", json!({ "tab": tab.0 }));
                        })),
                )
            })
            .when(library, |menu| {
                menu.child(
                    components::menu_item(("import", tab.0), "Import…", None, look)
                        .track_focus(&import)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close_menu(window, cx);
                            this.run(cx, "library.import", json!({}));
                        })),
                )
            })
            // The egui `guide_menu`'s "Sections" caption, then the items, then a rule.
            .when(guide_part, |menu| {
                menu.child(
                    div()
                        .px(px(look.pt(space::M)))
                        .py(px(look.pt(space::XXS)))
                        .child(crate::guide::hint_for(
                            ("guide-menu-sections", tab.0),
                            crate::guide::SECTIONS,
                            look,
                        )),
                )
            })
            .children(
                guide_items
                    .into_iter()
                    .flatten()
                    .zip(guide_focus)
                    .enumerate()
                    .map(|(i, ((label, checked, id, params), focus))| {
                        crate::menus::row_button(
                            SharedString::from(format!("guide-menu-{}-{i}", tab.0)).into(),
                            &label,
                            None,
                            checked,
                            false,
                            look,
                        )
                        .track_focus(&focus)
                        .when(checked.is_none(), |b| {
                            b.with_tip(crate::guide::RESET_ARRANGEMENT_TIP)
                        })
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.close_menu(window, cx);
                                this.run(cx, id, params.clone());
                            },
                        ))
                    }),
            )
            .when(guide_part, |menu| {
                menu.child(components::menu_separator(look))
            })
            .when(favorite, |menu| {
                menu.child(
                    components::menu_item(
                        ("favorite-folder", tab.0),
                        crate::favorites::ADD_TO_FOLDER,
                        None,
                        look,
                    )
                    .track_focus(&folder)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_favorite_folders(window, cx);
                    })),
                )
            })
            // Float in new window, or Move to main window (#388), as egui's Tab menu.
            .children(window_items)
            .child(
                components::menu_item(("close-tab", tab.0), "Close Tab", None, look)
                    .track_focus(&close)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_menu(window, cx);
                        this.run(cx, "tab.close", json!({ "tab": tab.0 }));
                    })),
            )
            .child(
                components::menu_item(("reopen", tab.0), "Reopen closed Tab", None, look)
                    .track_focus(&reopen)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_menu(window, cx);
                        this.run(cx, "tab.reopen_closed", json!({}));
                    })),
            )
    }
}

impl EventEmitter<PanelEvent> for TabView {}

impl Focusable for TabView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Panel for TabView {
    fn panel_name(&self) -> &'static str {
        "tab"
    }

    fn zoomable(&self, _: &App) -> bool {
        false
    }
}

impl Render for TabView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let Some(state) = HeaderState::of(shell.read(cx), self.tab) else {
            return div().into_any_element();
        };
        // The tour's Link sets Coach mark points at the focused Tab's chip (#218).
        let chip_mark = {
            let s = shell.read(cx);
            let focused = s.session().workspace.focused() == Some(self.tab);
            (s.tour_ui).mark(Spot::Target(TourTarget::LinkSets, focused))
        };
        if state.header_box == HeaderBox::Filter {
            sync_filter_box(&shell, self.tab, &self.reference, window, cx);
        }
        let bar = link_set_bar(state.link, state.focused, &look);
        let header = self.header(state, chip_mark, &look, window, cx);
        let pane = shell.read(cx).pane(self.tab).cloned();
        let comparison = shell.read(cx).comparison(self.tab).cloned();
        let find_row = match (pane, comparison) {
            (Some(p), _) => self.find_row(&p, &look, window, cx),
            // A Text Comparison's Find bar (#393).
            (None, Some(c)) => self.find_row(&c, &look, window, cx),
            (None, None) => None,
        };
        // Word Info and the Word Study draw with the Session at hand (#390).
        let tab = self.tab;
        #[cfg(feature = "bench")]
        let started = crate::feature_bench::start_body(tab);
        let content = shell
            .update(cx, |s, cx| s.tool_content(tab, &look, window, cx))
            .unwrap_or_else(|| tab_content(shell.read(cx), &self.shell, self.tab, &look, cx));
        let content = crate::contents::beside(content, &self.shell, self.tab, &look, window, cx);
        #[cfg(feature = "bench")]
        let content = crate::feature_bench::wrap_body(tab, started, content);
        div()
            .id(("tab-view", self.tab.0))
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(
                cx.listener(|this, ev: &gpui_kit::KeyDownEvent, window, cx| {
                    if this.tab_key(ev, window, cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            // The header and its Find bar, the Link-set bar down their left edge, as in egui's
            // header frame.
            .child(
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .child(header)
                    .children(find_row)
                    .child(bar),
            )
            // egui's `tab_body` starts the body its `item_spacing.y` under the header, on the
            // Panel ground (#476).
            .child(
                div()
                    .flex_none()
                    .h(px(look.pt(space::S)))
                    .bg(rgba(look.chrome.shell)),
            )
            .child(content)
            .children(self.header_menu(&look, window, cx))
            .into_any_element()
    }
}

/// A box of no height across the top of its parent that keeps the width its parent was laid
/// out at in `cell` (asking for another frame when it changed).
fn measure(cell: &Rc<std::cell::Cell<f32>>) -> impl IntoElement {
    let cell = cell.clone();
    gpui_kit::canvas(
        move |bounds, window, _| crate::user_guide::measured_width(&cell, bounds, window),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .w_full()
    .h(px(0.0))
}

/// The Link set's colour down a Tab header's left edge (egui's `header`, #475): `space::XS`
/// wide on the focused Tab, `space::XXS` on the others; the unlinked grey for a Tab in no
/// Link set.
fn link_set_bar(link: Option<char>, focused: bool, look: &Look) -> Div {
    let width = if focused { space::XS } else { space::XXS };
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .w(px(look.pt(width)))
        .bg(rgba(components::link_colour(link, look)))
}

/// The dock's appearance: the Workspace's tab bars and Panel frames in the current Look.
pub struct WorkspaceSkin {
    pub shell: WeakEntity<Shell>,
    /// The floating window the dock is in (none: the main window, #388).
    pub window: Option<WindowId>,
}

impl DockAreaRenderer for WorkspaceSkin {
    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        Rc::new(TabStrip {
            shell: self.shell.clone(),
            window: self.window,
        })
    }

    /// A split's frame notes where it is laid out, for its separators (#398).
    fn split_frame(
        &self,
        node: gpui_kit::base::dock::NodeId,
        _: gpui_kit::Axis,
        _: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let recorder =
            (self.shell.upgrade()).map(|s| s.read(cx).separators.recorder(self.window, node, 0.0));
        div()
            .id(("dock-split-frame", node.as_u64()))
            .relative()
            .children(recorder)
    }
}

/// A Panel's Tab strip: one tab per Tab (its title; drag it to another Panel, or to a Panel's
/// edge to split, or out of the window to float it), its × and the Panel's +.
pub struct TabStrip {
    shell: WeakEntity<Shell>,
    window: Option<WindowId>,
}

impl TabStrip {
    fn tab_of(&self, panel: &Arc<dyn PanelView>) -> Option<Entity<TabView>> {
        panel.as_any().downcast_ref::<Entity<TabView>>().cloned()
    }
}

impl TabGroupRenderer for TabStrip {
    fn frame(&self, group: &TabGroupContext, _: &mut Window, cx: &mut App) -> Stateful<Div> {
        let look = theme::look(cx);
        let ch = look.chrome;
        // Where the Panel is laid out, for Panel motion (#225), drawn in the main window.
        let main = self.window.is_none();
        let record = self.shell.upgrade().filter(|_| main).and_then(|s| {
            let s = s.read(cx);
            let panel = *s.map.groups.get(&group.node())?;
            Some((panel, Rc::clone(&s.panel_motion.drawn)))
        });
        // Where the Panel's slot is laid out, for its separators (#398): the recorder fills the
        // frame inside its 1-px border, and the slot is that with the border and the margin.
        let separators = self.shell.upgrade().map(|s| {
            s.read(cx)
                .separators
                .recorder(self.window, group.node(), look.pt(space::XXS) + 1.0)
        });
        // A Resource dragged out of the Library pane (#478) marks the Panel, or its right
        // quarter, under the pointer and lands there (egui's `library_drag`), in the main
        // window, where the toolbar is.
        let library_drop = record
            .as_ref()
            .map(|(panel, _)| (*panel, self.shell.clone()));
        // A reference, the selection, a Library Tab's Resource or a Note card dragged across
        // the Workspace (#216) marks its Drop target in this Panel and lands there, in any
        // window (egui's `workspace_drag`).
        let in_window = self.window;
        let workspace_drop = self.shell.upgrade().and_then(|s| {
            let panel = s.read(cx).panel_of_group(in_window, group.node())?;
            Some((panel, self.shell.clone()))
        });
        div()
            .id(("panel", group.node().as_u64()))
            .relative()
            .when_some(workspace_drop, |d, (panel, shell)| {
                let landed = shell.clone();
                d.on_drag_move::<WorkspaceDrag>(move |e, _, cx| {
                    let Some(drag) = e.dragged_item().downcast_ref::<WorkspaceDrag>().cloned()
                    else {
                        return;
                    };
                    if let Some(s) = shell.upgrade() {
                        s.update(cx, |s, cx| {
                            s.workspace_drag_moved(
                                in_window,
                                panel,
                                e.bounds,
                                e.event.position,
                                &drag,
                                cx,
                            );
                        });
                    }
                })
                .on_drop::<WorkspaceDrag>(move |drag, window, cx| {
                    let at = window.mouse_position();
                    if let Some(s) = landed.upgrade() {
                        s.update(cx, |s, cx| s.workspace_drag_landed(drag, in_window, at, cx));
                    }
                })
            })
            .when_some(library_drop, |d, (panel, shell)| {
                let landed = shell.clone();
                d.on_drag_move::<crate::launcher_panes::LibraryDrag>(move |e, _, cx| {
                    if let Some(s) = shell.upgrade() {
                        s.update(cx, |s, cx| {
                            s.library_drag_moved(panel, e.bounds, e.event.position, cx);
                        });
                    }
                })
                .on_drop::<crate::launcher_panes::LibraryDrag>(move |drag, window, cx| {
                    if let Some(s) = landed.upgrade() {
                        s.update(cx, |s, cx| s.library_drag_landed(drag, window, cx));
                    }
                })
            })
            .children(separators)
            .children(record.map(|(panel, drawn)| {
                gpui_kit::canvas(
                    move |bounds, _, _| {
                        drawn.borrow_mut().insert(panel, bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
            }))
            .m(px(look.pt(space::XXS)))
            .border_1()
            .border_color(rgba(ch.rule))
            .rounded(px(look.pt(tokens::radius::M)))
            .overflow_hidden()
            .bg(rgba(ch.surface))
    }

    /// Where a Tab dragged over this Panel would go, as egui_tiles' default drag preview
    /// draws it: the Panel outlined, and the part it would take (its half beside the edge it
    /// is dropped at, or all of it to join its Tabs) washed in the selection stroke's colour,
    /// lapis at half strength, with a hairline lapis edge.
    fn render_drop_indicator(
        &self,
        indicator: gpui_kit::base::dock::DropIndicator,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let look = theme::look(cx);
        let lapis = look.chrome.lapis;
        let to = indicator.to();
        #[cfg(feature = "test-support")]
        observed::drew_drop_preview(
            Bounds::new(indicator.bounds().origin + to.origin(), to.size()),
            indicator.placement(),
        );
        let radius = px(look.pt(DROP_PREVIEW_RADIUS));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .border(px(stroke::HAIR))
                .border_color(rgba(lapis))
                .rounded(radius)
                .child(
                    div()
                        .absolute()
                        .left(to.origin().x)
                        .top(to.origin().y)
                        .w(to.size().width)
                        .h(to.size().height)
                        .bg(tokens::with_alpha(lapis, tokens::alpha::HALF))
                        .border(px(stroke::HAIR))
                        .border_color(rgba(lapis))
                        .rounded(radius),
                )
                .into_any_element(),
        )
    }

    fn render_tab_bar(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = theme::look(cx);
        let ch = look.chrome;
        let node = group.node();
        // macOS (#297): a floating window's top tab bar is its title bar; the room it leaves
        // the traffic lights moves the window, and a double-click there zooms or minimizes it.
        let room = self
            .shell
            .upgrade()
            .and_then(|s| s.read(cx).title_bar_room(self.window, node, window, &look));
        let titles: Vec<(usize, Entity<TabView>, TabId, String)> = group
            .panels()
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let view = self.tab_of(p)?;
                let tab = view.read(cx).tab;
                let title = self
                    .shell
                    .upgrade()
                    .and_then(|s| {
                        s.read(cx)
                            .session()
                            .workspace
                            .tab(tab)
                            .map(|t| t.title.clone())
                    })
                    .unwrap_or_default();
                Some((i, view, tab, title))
            })
            .collect();
        let active = group.active_ix();
        let draggable = group.is_draggable();
        let mut bar = div()
            .id(("tab-bar", node.as_u64()))
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .h(px(look.pt(size::ROW)))
            .bg(rgba(ch.shell))
            .border_b_1()
            .border_color(rgba(ch.rule))
            .children(room.map(|w| {
                div()
                    .id(("title-bar-room", node.as_u64()))
                    .flex_none()
                    .w(px(w))
                    .h_full()
                    .window_control_area(gpui_kit::WindowControlArea::Drag)
                    .on_mouse_down(gpui_kit::MouseButton::Left, |e, window, cx| {
                        if e.click_count == 2 {
                            window.titlebar_double_click();
                        } else {
                            // The window owns its title bar's drag (`floating_window_options`).
                            window.start_window_move();
                        }
                        cx.stop_propagation();
                    })
                    .test_support()
            }));
        for (ix, view, tab, title) in titles {
            let selected = ix == active;
            let label: SharedString = title.clone().into();
            let select = group.clone();
            let close = group.clone();
            let panel_id = group.panels().get(ix).map(|p| p.panel_id(cx));
            let ring = rgba(ch.lapis);
            let linkable = self.shell.upgrade().is_some_and(|s| {
                (s.read(cx).session().workspace.tab(tab)).is_some_and(|t| t.kind.has_link_chip())
            });
            let tab_button = view.read(cx).tab_button.clone();
            let tab_el = Button::new(("tab", tab.0))
                .role(Role::Tab)
                // Where the keyboard goes when it is sent to the Tab (#215).
                .track_focus(&tab_button)
                .accessibility_label(label.clone())
                .px(px(look.pt(space::M)))
                .h_full()
                .flex()
                .items_center()
                .text_size(px(look.pt(text::BODY)))
                .text_color(rgba(if selected { ch.ink } else { ch.muted }))
                .when(selected, |b| b.bg(rgba(ch.surface)))
                // The keyboard focus ring (#224); its room is kept, so focus does not move
                // the title.
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .focus_visible(move |s| s.border_color(ring))
                .child(label.clone())
                .on_click({
                    let shell = self.shell.clone();
                    move |_, window, cx| {
                        select.select_tab(ix, window, cx);
                        // A click on a tab focuses its Tab, as in egui (a Tab shown by the
                        // dock itself, a rebuild or a closed neighbour, does not).
                        let shell = shell.clone();
                        cx.defer(move |cx| {
                            if let Some(shell) = shell.upgrade() {
                                shell.update(cx, |s, cx| s.tab_shown(tab, cx));
                            }
                        });
                    }
                });
            // A right click on the tab offers its Link sets (a linkable Tab's) and Float in new
            // window or Move to main window, as in egui: the tab is shown first, so its menu
            // shows under it, with the keyboard in it.
            let shown = group.clone();
            let shell = self.shell.clone();
            let menu = if linkable {
                HeaderMenu::TabLink
            } else {
                HeaderMenu::Window
            };
            let tab_el =
                tab_el.on_mouse_down(gpui_kit::MouseButton::Right, move |_, window, cx| {
                    shown.select_tab(ix, window, cx);
                    let shell = shell.clone();
                    cx.defer(move |cx| {
                        if let Some(shell) = shell.upgrade() {
                            shell.update(cx, |s, cx| s.tab_shown(tab, cx));
                        }
                    });
                    // After the dock has given the shown Tab the keyboard.
                    let view = view.clone();
                    window.defer(cx, move |window, cx| {
                        view.update(cx, |v, cx| {
                            let opener = v.tab_button.clone();
                            v.open_menu_from(menu, opener, window, cx);
                        });
                    });
                });
            let mut tab_el = tab_el;
            if draggable && let Some(drag) = group.drag_panel(ix, cx) {
                let (shell, from) = (self.shell.clone(), self.window);
                tab_el = tab_el.on_drag(drag, move |drag, _, _, cx| {
                    cx.stop_propagation();
                    // Dragged out of the window, it floats (#388).
                    let shell = shell.clone();
                    cx.defer(move |cx| {
                        if let Some(shell) = shell.upgrade() {
                            shell.update(cx, |s, cx| s.tab_drag_started(tab, from, cx));
                        }
                    });
                    cx.new(|_| drag.clone())
                });
            }
            let close_btn = components::icon_button(
                ("close", tab.0),
                Icon::Close,
                format!("Close {title}"),
                &look,
            )
            .on_click(move |_, window, cx| {
                if let Some(p) = panel_id {
                    close.close(p, window, cx);
                }
            });
            bar = bar.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h_full()
                    .border_r_1()
                    .border_color(rgba(ch.rule))
                    .child(tab_el)
                    .child(close_btn),
            );
        }
        bar.child(div().flex_1())
            .child(plus_menu(&self.shell, self.window, node, &look))
            .into_any_element()
    }
}

/// The corner radius of the drop preview: egui_tiles' default `paint_drag_preview`'s.
const DROP_PREVIEW_RADIUS: f32 = 1.0;

/// What the Panel's + is called (the egui `top_bar_right_ui`'s name).
pub const PLUS_NAME: &str = "Open a Tab in this Panel";

/// The tools the + menu offers after the library's Resources, in the egui menu's order.
const PLUS_COMMANDS: [&str; 13] = [
    "library.open",
    "guide.passage_guide",
    "guide.exegetical_guide",
    "guide.word_study",
    "tool.search",
    "tool.text_comparison",
    "tool.notes",
    "tool.word_info",
    "tool.cross_references",
    "tool.atlas",
    "tool.timeline",
    "tool.favorites",
    "tool.history",
];

/// The Panel's + and its menu, opened under it (the egui `top_bar_right_ui`): each Resource in
/// the library ("KJV — King James Version"), then the Library, the Guides and the Tools. One
/// opens in this Panel, or with Ctrl/Cmd held in a new split beside it. A `gpui-base` popover:
/// a click, Enter or Space on the + opens it with the keyboard in it, ↑ ↓ move, Escape or a
/// press outside closes it and the keyboard goes back to the +.
fn plus_menu(
    shell: &WeakEntity<Shell>,
    window: Option<WindowId>,
    node: NodeId,
    look: &Look,
) -> AnyElement {
    let trigger = components::icon_button(("plus", node.as_u64()), Icon::Add, PLUS_NAME, look);
    let host = crate::menus::Host {
        shell: shell.clone(),
        open: Vec::new(),
    };
    let look2 = look.clone();
    crate::menus::popover_with(
        ("plus-menu", node.as_u64()),
        trigger,
        gpui_kit::Anchor::TopLeft,
        host,
        move |host, _, cx| {
            let look = &look2;
            let Some(shell) = host.shell.upgrade() else {
                return div().into_any_element();
            };
            let (panel, rows) = shell.read(cx).plus_menu_rows(window, node);
            let mut menu = components::menu(PLUS_NAME, look)
                .on_key_down(crate::menus::arrow_keys)
                .max_h(px(look.pt(size::PROSE) * 1.4))
                .overflow_y_scroll();
            let resources = rows.iter().filter(|r| r.1 == "resource.open").count();
            for (i, (label, command, params)) in rows.into_iter().enumerate() {
                // After the Resources, even when there are none, as egui's `ui.separator()`.
                if i == resources {
                    menu = menu.child(components::menu_separator(look));
                }
                let host = host.clone();
                menu = menu.child(
                    crate::menus::row_button(
                        SharedString::from(format!("plus-{i}")).into(),
                        &label,
                        None,
                        None,
                        false,
                        look,
                    )
                    .on_click(move |ev, window, cx| {
                        let mut params = params.clone();
                        params["split"] = json!(ev.modifiers().secondary(cx));
                        if let Some(p) = panel {
                            params["panel"] = json!(p.0);
                        }
                        host.run(command, &params, window, cx);
                    }),
                );
            }
            menu.child(components::hint("Ctrl/Cmd-click opens a new split", look))
                .into_any_element()
        },
    )
    .into_any_element()
}

/// Panels settling into a new arrangement (#225), as the egui Shell's `panel_motion`: when the
/// dock's Panels change (a Tab split off, docked or closed, a Panel dropped elsewhere), every
/// Panel takes its new size at once, so its text is laid out once, at its final width; the
/// change is then shown over [`tokens::motion::PANEL`]: an outline eases from each resized
/// Panel's old bounds to its new ones, and a new Panel fades in. Nothing is drawn with motion
/// reduced. A Panel resized by its divider, or the window, follows at once.
///
/// The change is seen in the frame that lays the new arrangement out: each Panel's frame
/// records its bounds in prepaint, and the motion layer, prepainted after the dock, compares
/// them with the last frame's there, before anything is painted.
#[derive(Default)]
pub struct PanelMotion {
    /// Each Panel's bounds as the dock laid it out in this frame (its frame records them in
    /// prepaint). Emptied as each frame starts, so a Panel closed is not in it.
    pub(crate) drawn: Rc<RefCell<HashMap<PanelId, Bounds<Pixels>>>>,
    state: Rc<RefCell<MotionState>>,
}

#[derive(Default)]
struct MotionState {
    /// Each Panel's bounds the frame before.
    last: HashMap<PanelId, Bounds<Pixels>>,
    /// Panels settling into a change.
    settling: HashMap<PanelId, Settling>,
}

impl PanelMotion {
    /// The Panels settling into a change, as of the last frame drawn.
    pub fn settling(&self) -> HashMap<PanelId, Settling> {
        self.state.borrow().settling.clone()
    }

    /// Where the dock laid `panel` out in the last frame of the main window.
    pub fn drawn(&self, panel: PanelId) -> Option<Bounds<Pixels>> {
        self.drawn.borrow().get(&panel).copied()
    }
}

/// A Panel settling: its outline's start and end (a new Panel has none: it fades in), and when
/// it started.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settling {
    pub from: Bounds<Pixels>,
    pub to: Bounds<Pixels>,
    pub new: bool,
    pub start: Instant,
}

/// What changes when the Panels drawn as `last` are drawn as `now`, at time `start`: nothing
/// unless the set of Panels changed; then each Panel whose bounds moved settles from its old
/// bounds, and each new Panel fades in (the egui `panel_motion::changes`).
pub fn panel_changes(
    last: &HashMap<PanelId, Bounds<Pixels>>,
    now: &HashMap<PanelId, Bounds<Pixels>>,
    start: Instant,
) -> Vec<(PanelId, Settling)> {
    let same_panels = last.len() == now.len() && now.keys().all(|p| last.contains_key(p));
    if last.is_empty() || same_panels {
        return Vec::new();
    }
    now.iter()
        .filter_map(|(p, to)| {
            let (from, new) = match last.get(p) {
                Some(old) if old == to => return None,
                Some(old) => (*old, false),
                None => (*to, true),
            };
            Some((
                *p,
                Settling {
                    from,
                    to: *to,
                    new,
                    start,
                },
            ))
        })
        .collect()
}

fn lerp(a: Pixels, b: Pixels, t: f32) -> Pixels {
    a + (b - a) * t
}

/// What a settling Panel draws at `now`: its outline (eased from its old bounds to its new
/// ones) or, for a new Panel, its cover, whether it is new, and the alpha it fades to.
fn settling_shape(s: &Settling, now: Instant) -> (Bounds<Pixels>, bool, f32) {
    let t =
        (now.duration_since(s.start).as_secs_f64() / tokens::motion::PANEL).clamp(0.0, 1.0) as f32;
    let e = obs_reading::reading_tokens::motion::ease_out(t);
    let outline = Bounds::from_corners(
        gpui_kit::point(
            lerp(s.from.origin.x, s.to.origin.x, e),
            lerp(s.from.origin.y, s.to.origin.y, e),
        ),
        gpui_kit::point(
            lerp(s.from.bottom_right().x, s.to.bottom_right().x, e),
            lerp(s.from.bottom_right().y, s.to.bottom_right().y, e),
        ),
    );
    (if s.new { s.to } else { outline }, s.new, 1.0 - t)
}

/// The Workspace's side of the Shell: the dock kept in step with the engine.
impl Shell {
    /// Panels settling into a new arrangement (#225).
    pub fn panel_motion(&self) -> &PanelMotion {
        &self.panel_motion
    }

    /// Panel motion (#225), drawn over the dock: its prepaint runs after every Panel's frame
    /// has recorded where it is laid out in this frame, so a change starts settling in the
    /// frame that shows it, and asks for the frames it settles over.
    pub(crate) fn panel_motion_layer(&mut self, look: &Look) -> AnyElement {
        let m = &self.panel_motion;
        // This frame's Panels record themselves again: a closed one is gone.
        m.drawn.borrow_mut().clear();
        let drawn = Rc::clone(&m.drawn);
        let state = Rc::clone(&m.state);
        let ch = look.chrome;
        let radius = px(look.pt(tokens::radius::S));
        let width = px(tokens::stroke::MEDIUM);
        gpui_kit::canvas(
            move |_, window, cx| {
                let now = Instant::now();
                let rects = drawn.borrow().clone();
                let mut st = state.borrow_mut();
                if cx.reduce_motion() {
                    st.settling.clear();
                } else {
                    let changes = panel_changes(&st.last, &rects, now);
                    st.settling.extend(changes);
                }
                let duration = std::time::Duration::from_secs_f64(tokens::motion::PANEL);
                st.settling
                    .retain(|p, s| rects.contains_key(p) && now.duration_since(s.start) < duration);
                st.last = rects;
                if !st.settling.is_empty() {
                    window.request_animation_frame();
                }
                st.settling
                    .values()
                    .map(|s| settling_shape(s, now))
                    .collect::<Vec<_>>()
            },
            move |_, shapes, window, _| {
                for (bounds, new, fade) in shapes {
                    let quad = if new {
                        gpui_kit::fill(bounds, tokens::with_alpha(ch.shell, fade))
                            .corner_radii(radius)
                    } else {
                        gpui_kit::quad(
                            bounds,
                            radius,
                            gpui_kit::transparent_black(),
                            width,
                            tokens::with_alpha(ch.lapis, fade),
                            gpui_kit::BorderStyle::default(),
                        )
                    };
                    window.paint_quad(quad);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// Run a command from a control in the Workspace, then redraw (its Effects are applied
    /// by the next frame, [`Self::apply_effects`]).
    pub fn run_in(
        &mut self,
        cx: &mut Context<Self>,
        id: &str,
        params: &serde_json::Value,
    ) -> Option<serde_json::Value> {
        let out = self.run(id, params);
        cx.notify();
        out
    }

    /// The Workspace at launch, as the egui Shell's `restore_at_launch`: the Last session,
    /// else the default arrangement, with Home on top when there was none or when "Open Home
    /// at launch" is on (#178), and the First-run tour at the first launch (#218). The dock is
    /// built from it by the first frame. From then on the Last session is written as the
    /// Workspace changes and at quit, as egui writes it ([`Shell::set_save_session`]).
    pub fn restore_at_launch(&mut self) {
        self.restore_workspace_at_launch();
    }

    /// The Workspace at launch ([`Self::restore_at_launch`]) and what the launch shows over it,
    /// as the egui `App::with_file` and its first frame do: a Crash report from the last run
    /// is offered (#219), the launch Update check is armed (#276; it waits for the first frame,
    /// then a few seconds), the Resource of a file given on the command line shows on top
    /// ([`Self::show_startup_resource`]), the first of the `problems` the launch met (a file or
    /// User database that could not be read) is shown as a message, and with `offer_starter`
    /// (no Starter library bundle here, never added) Library → Starter library opens to offer
    /// its download (#131). Returns whether a Last session was restored.
    pub fn show_launch(
        &mut self,
        problems: &[String],
        offer_starter: bool,
        startup_resource: Option<&str>,
    ) -> bool {
        let restored = self.restore_workspace_at_launch();
        self.offer_crash_report();
        self.arm_launch_update_check();
        if let Some(id) = startup_resource {
            self.show_startup_resource(id);
        }
        if let Some(p) = problems.first() {
            (self.session.workspace).push_effect(obs_engine::Effect::Message(p.clone()));
        }
        // After the transport is set (`openbible` sets it before the run), so the Starter
        // library's list comes through it.
        if offer_starter {
            self.run("library.starter", &json!({}));
        }
        restored
    }

    /// Show the Resource `id` given at startup (a file on the command line) on top of what
    /// [`Self::restore_at_launch`] opened, Home included: its most recently active Tab is
    /// focused, else it opens (the egui Shell's `show_startup_resource`).
    pub fn show_startup_resource(&mut self, id: &str) {
        let kind = TabKind::Resource(id.to_string());
        match self.session.workspace.most_recent(|t| t.kind == kind) {
            Some(tab) => self.session.workspace.focus(tab),
            None => {
                self.run("resource.open", &json!({ "id": id }));
            }
        }
    }

    /// Whether startup restored a Last session rather than constructing a fresh Workspace.
    pub(crate) fn restore_workspace_at_launch(&mut self) -> bool {
        let restored = self.session.restore_last_session();
        if !restored {
            self.reset_engine_layout();
            self.session
                .workspace
                .push_effect(obs_engine::Effect::Rebuild);
        }
        if !restored || self.session.home_opens_at_launch() {
            self.run("home.open", &json!({}));
        }
        // The First-run tour (#218), over Home, at the first launch with this User database.
        self.session.start_tour_at_first_launch();
        // From here the Workspace is the user's: it is saved as it changes and at quit (see
        // `save_session`).
        self.save_session = true;
        restored
    }

    /// Make the dock, once: it needs the window.
    pub(crate) fn ensure_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dock.is_some() {
            return;
        }
        let shell = cx.weak_entity();
        let dock = cx.new(|cx| {
            DockArea::new(DOCK_ID, None, window, cx).with_renderer(Rc::new(WorkspaceSkin {
                shell,
                window: None,
            }))
        });
        cx.subscribe_in(&dock, window, |this, _, event, _, cx| match event {
            gpui_kit::base::dock::DockEvent::LayoutChanged => {
                this.record_layout(cx);
                cx.notify();
            }
            // No host drags: a Resource dragged out of the Library pane lands on the Panels'
            // frames (`TabStrip::frame`).
            gpui_kit::base::dock::DockEvent::DragDrop { .. } => {}
        })
        .detach();
        self.dock = Some(dock);
        // Tabs the Session holds already (a restored Last session) are built into the dock.
        if self.session.workspace.tabs().next().is_some() {
            self.session
                .workspace
                .push_effect(obs_engine::Effect::Rebuild);
        }
    }

    /// Apply the engine's Effects to the dock (the egui Shell's `apply_effects`), then tell the
    /// engine what the dock shows.
    pub(crate) fn apply_effects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use obs_engine::Effect;
        if self.dock.is_none() {
            return;
        }
        let mut changed = false;
        loop {
            let effects = self.session.workspace.take_effects();
            if effects.is_empty() {
                break;
            }
            for e in effects {
                // A Link set following moves only panes: nothing to record.
                changed |= !matches!(e, Effect::Follow { .. });
                match e {
                    Effect::Opened { tab, placement } => {
                        if !self.panes.contains_key(&tab) {
                            self.load_pane(tab, cx);
                        }
                        self.insert_tab(tab, placement, window, cx);
                    }
                    Effect::Navigate { tab, verse } => self.navigate_pane(tab, verse, cx),
                    // A member of the Link set the user scrolled or jumped follows (#19).
                    Effect::Follow { tab, verse, flash } => {
                        self.follow_pane(tab, verse, flash, cx);
                    }
                    Effect::NavigateEntry { tab, key } => self.navigate_entry_pane(tab, &key, cx),
                    // Moves into the text of the Tab's pane, landed when it is drawn (#436).
                    Effect::NavigateText {
                        tab,
                        unit,
                        range,
                        key,
                    } => self.navigate_text_pane(tab, &unit, range, key.as_ref(), cx),
                    Effect::ShowUnit { tab, unit } => self.show_unit_pane(tab, &unit, cx),
                    Effect::RevealText { tab, unit, byte } => {
                        self.reveal_text_pane(tab, &unit, byte, cx);
                    }
                    Effect::RestoreScroll { tab, at } => self.restore_scroll_pane(tab, &at, cx),
                    Effect::NavigateStandard { tab, verse } => {
                        self.session.workspace.navigate_standard(tab, verse);
                    }
                    Effect::NavigateOpened { tab, verse, key } => {
                        let ws = &mut self.session.workspace;
                        if let Some(v) = verse {
                            ws.navigate(tab, v);
                        }
                        if let Some(key) = key {
                            ws.navigate_entry(tab, key);
                        }
                    }
                    // A parallel Resource switched in, or the Resource's file replaced: the
                    // pane reads it again, at the Tab's location.
                    Effect::Switched(tab) => {
                        // In the window the Tab is in (#388).
                        let floating = self
                            .window_showing(tab)
                            .and_then(|w| self.floating_window(w))
                            .filter(|h| *h != window.window_handle());
                        let keyboard = self.pane(tab).is_some_and(|p| {
                            let focus = p.read(cx).focus_handle().clone();
                            match floating {
                                Some(h) => h
                                    .update(cx, |_, w, cx| focus.contains_focused(w, cx))
                                    .unwrap_or(false),
                                None => focus.contains_focused(window, cx),
                            }
                        });
                        // Back or Forward returns to where it was scrolled here (#151).
                        self.park_scroll(tab, cx);
                        self.load_pane(tab, cx);
                        // The keyboard stays in the Tab's text (Ctrl+] again goes on).
                        if keyboard && let Some(p) = self.pane(tab) {
                            let focus = p.read(cx).focus_handle().clone();
                            match floating {
                                Some(h) => {
                                    let _ = h.update(cx, |_, w, cx| w.focus(&focus, cx));
                                }
                                None => window.focus(&focus, cx),
                            }
                        }
                    }
                    Effect::Replaced(id) => {
                        // Let go of it first: its Tabs and every Text Comparison read it again
                        // (#393).
                        self.comparison_resource_changed(&id, true);
                        let tabs: Vec<TabId> = self
                            .session
                            .workspace
                            .tabs()
                            .filter(|t| t.kind == TabKind::Resource(id.clone()))
                            .map(|t| t.id)
                            .collect();
                        for tab in tabs {
                            self.parked.remove(&tab);
                            self.load_pane(tab, cx);
                        }
                        // Its About Tabs read the new revision (#389).
                        self.forget_about(&id, cx);
                        // Its Marks, and the interlinear lines that look words up in it (#382).
                        self.resource_replaced(&id, cx);
                        // Copy verses copies its new text; an open Note on it checks its
                        // quote is still there (#259, #395).
                        self.copy_ui.replaced(&id);
                        self.note_editor_replaced(&id);
                    }
                    // Its Marks go with it, as egui forgets them (#382 on #389); Copy verses
                    // no longer chooses it (#395).
                    Effect::Removed(id) => {
                        self.marks.forget(&id);
                        self.comparison_resource_changed(&id, false);
                        self.copy_ui.removed(&id);
                    }
                    // Edit → Copy verses… (#154, #395).
                    Effect::ShowCopyVerses { passages, bibles } => {
                        self.open_copy_verses(passages, bibles, window, cx);
                    }
                    Effect::Focus(tab) | Effect::Activate(tab) => {
                        self.show_tab(tab, window, cx);
                    }
                    // Ctrl+1…9, the Tab switcher, F6 (#215): the Tab shows, with the keyboard
                    // on its tab, where the focus ring shows it.
                    Effect::KeyboardToTab(tab) => {
                        self.show_tab(tab, window, cx);
                        self.keyboard_to_tab(tab, window, cx);
                    }
                    Effect::NextArea { forward } => self.next_area(forward, window, cx),
                    Effect::Closed(tab) => {
                        self.retire_pane(tab, cx);
                        self.parked.remove(&tab);
                        self.remove_tab_view(tab, window, cx);
                    }
                    Effect::Rebuild => self.rebuild(window, cx),
                    Effect::ResetLayout => {
                        self.reset_engine_layout();
                        self.rebuild(window, cx);
                    }
                    Effect::PromptLayoutName { rename } => {
                        self.open_layout_prompt(rename, window, cx);
                    }
                    Effect::Message(m) => self.show_toast(m, cx),
                    // Remove… asks first (#389).
                    Effect::ConfirmRemove {
                        resource_id,
                        title,
                        message,
                    } => self.library.confirm = Some((resource_id, title, message)),
                    Effect::PickImport => self.library.pick_import = true,
                    // Help → About (#389).
                    Effect::Show { title, body } => self.library.window = Some((title, body)),
                    // Find in Resource (#175, #381): the pane's Find bar opens or steps.
                    // A Text Comparison's too (#393).
                    Effect::Find { tab, text } => {
                        if let Some(pane) = self.pane(tab).cloned() {
                            pane.update(cx, |p, cx| {
                                p.open_find(text);
                                cx.notify();
                            });
                        } else {
                            self.comparison_open_find(tab, text, cx);
                        }
                    }
                    Effect::FindStep { tab, forward } => {
                        if let Some(pane) = self.pane(tab).cloned() {
                            pane.update(cx, |p, cx| {
                                p.step_find(forward);
                                cx.notify();
                            });
                        } else {
                            self.comparison_step_find(tab, forward, cx);
                        }
                    }
                    Effect::CopyText(text) => {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                    }
                    // The menu bar's chrome (#387): typed into from a floating window, it
                    // brings the main window to the front (#256, #388).
                    Effect::FocusCommandBox => {
                        self.raise_main_window(window);
                        self.focus_command_box(false);
                    }
                    Effect::ListCommands => {
                        self.raise_main_window(window);
                        self.list_commands(window, cx);
                    }
                    Effect::OpenLauncher(which) => {
                        self.raise_main_window(window);
                        self.toolbar.toggle(which);
                    }
                    // The open pane closes first, as in egui.
                    Effect::CustomizeToolbar => {
                        self.toolbar.close();
                        self.open_customize(window, cx);
                    }
                    Effect::Restart(exe) => self.restart_into(&exe, cx),
                    // Report a problem and the Log folder (#219, #249, #397).
                    Effect::ReportProblem => self.show_report_problem(),
                    Effect::SaveDiagnosticsZip => self.show_diagnostics_zip(),
                    Effect::OpenFolder(path) => self.open_folder(&path, cx),
                    // Floating windows (#152, #388).
                    Effect::Float {
                        tab,
                        window: w,
                        placement,
                        ..
                    } => self.float_tab(tab, w, placement, window, cx),
                    Effect::Dock { tab, panel } => self.dock_tab(tab, panel, window, cx),
                    Effect::DockWindow(w) => self.dock_floating(w, window, cx),
                    // Settings asks Clear or Cancel (#226, #396).
                    Effect::ConfirmSetting { tab, setting } => self.confirm_setting(tab, setting),
                    // The windows that change how the app looks (#396).
                    e @ (Effect::ShowFonts
                    | Effect::ShowHighlightStyles
                    | Effect::ShowVisualFilters
                    | Effect::ShowThemeEditor) => self.show_appearance_window(&e, window, cx),
                }
            }
        }
        // The panes have moved: what each shows is where the next history entry is pushed
        // from (#176).
        self.report_view_units(cx);
        if changed {
            self.record_layout(cx);
            self.session.record_history();
        }
    }

    /// Put a Tab's view into the dock where the engine placed it (the egui Shell's
    /// `insert_tab`), in the window holding the Panel it goes into or beside (#388).
    pub(crate) fn insert_tab(
        &mut self,
        tab: TabId,
        placement: Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.insert_floating(tab, placement) {
            return;
        }
        let Some(dock) = self.dock.clone() else {
            return;
        };
        if self.map.views.contains_key(&tab) {
            self.show_tab(tab, window, cx);
            return;
        }
        let shell = cx.weak_entity();
        let view = cx.new(|cx| TabView::new(shell, tab, window, cx));
        insert_view(&dock, &mut self.map, tab, view, placement, window, cx);
    }

    fn retire_pane(&mut self, tab: TabId, cx: &App) {
        if let Some(pane) = self.panes.remove(&tab) {
            pane.suspend_margin_layout(cx);
        }
    }

    /// Read a Resource Tab's Resource into its pane (the egui Shell's `load`; read once, for
    /// every Tab and Text Comparison, [`Shell::resource_doc`]): the Tab learns
    /// the Resource's numbering and Keys, and the pane starts at the Tab's location (else where
    /// its Link set is, else where another Bible is, else at its first Verse). A Lexicon or
    /// Dictionary starts at the Tab's Key (else its Link set's, else its first entry). The pane
    /// redraws the Shell when it moves, so the Tab's location follows it ([`Self::sync_panes`]).
    pub(crate) fn load_pane(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(TabKind::Resource(id)) = self.session.workspace.tab(tab).map(|t| t.kind.clone())
        else {
            return;
        };
        self.retire_pane(tab, cx);
        // At the Resource's Text settings and the Interface size, in the Tab's own Reading
        // layout (#209), as the pane draws it ([`ReadingPane::sync`]).
        let zoom = theme::look(cx).zoom;
        let (doc, settings) = match self.resource_doc(&id) {
            Ok(doc) => {
                let own = self.session.text_settings_of(&id);
                let settings = obs_layout::TextSettings {
                    layout: self.session.reading_layout(tab),
                    size: own.size * zoom,
                    ..own
                };
                (doc, settings)
            }
            Err(error) => {
                self.panes.insert(
                    tab,
                    ResourcePane::Failed {
                        error,
                        details: false,
                    },
                );
                return;
            }
        };
        let kind = doc.manifest.resource_type;
        if let Some(t) = self.session.workspace.tab_mut(tab) {
            t.versification =
                (kind == ResourceType::Bible).then(|| Arc::new(doc.versification.clone()));
            if kind != ResourceType::Bible {
                t.navigation = Some(Arc::clone(&doc.navigation));
            }
            t.verse_map = doc.verse_map.clone();
            if !doc.manifest.key_schemes.is_empty() {
                t.key_schemes = doc.manifest.key_schemes.clone();
            }
        }
        let arrived = self.session.workspace.arrival(tab);
        let ws = &self.session.workspace;
        let at = arrived
            .or_else(|| ws.tab(tab).and_then(|t| t.history.current()))
            .or_else(|| ws.set_location(tab))
            .or_else(|| {
                ws.tabs()
                    .filter(|t| t.id != tab && t.kind.is_reading() && t.verse_map.is_none())
                    .find_map(|t| t.history.current())
            });
        // A Commentary starts at the section holding the Verse.
        let local = at.and_then(|v| {
            if kind == ResourceType::Commentary {
                doc.navigation.section(v).and_then(|e| match e.key {
                    Key::Passage(p) => Some(p.start()),
                    _ => None,
                })
            } else {
                Some(v)
            }
        });
        let first = doc.verses.first().map(|v| v.verse);
        let entries = matches!(kind, ResourceType::Lexicon | ResourceType::Dictionary);
        // Another Lexicon or Dictionary's Key (a parallel Resource, #151) is looked up in this
        // one.
        let entry = entries
            .then(|| {
                let ws = &self.session.workspace;
                ws.tab(tab)
                    .and_then(|t| t.entry_history.current())
                    .and_then(|k| doc.navigation.lookup(&k).map(|e| e.key.clone()))
                    .or_else(|| ws.set_entry_location(tab))
                    .or_else(|| doc.navigation.entries().next().map(|e| e.key.clone()))
            })
            .flatten();
        let pane = cx.new(|cx| {
            let mut p = ReadingPane::with_doc(doc, settings, cx);
            p.set_tab(tab);
            p
        });
        // A new pane does not glide: it starts where it is put.
        let jumped = local.filter(|v| pane.update(cx, |p, _| p.jump_to(*v)));
        // A parallel switch flashes where it lands (the egui Shell's `load`).
        if let (Some(v), Some(_)) = (jumped, arrived) {
            let now = cx.background_executor().now();
            pane.update(cx, |p, _| p.flash(v, now));
        }
        match (jumped, first) {
            (Some(v), _) => self.session.workspace.scrolled(tab, v),
            // Nowhere to start: a Bible starts at its first Verse, its location from now on.
            (None, Some(v)) if kind == ResourceType::Bible => {
                self.session.workspace.scrolled(tab, v);
            }
            _ => {}
        }
        if let Some(key) = entry
            && pane.update(cx, |p, _| p.view_mut().jump_to_entry(&key))
            && let Some(t) = self.session.workspace.tab_mut(tab)
        {
            t.entry_history.scrolled_to(key);
        }
        if arrived.is_none() {
            self.restore_parked(tab, &pane, cx);
        }
        cx.observe(&pane, |_, _, cx| cx.notify()).detach();
        self.panes.insert(tab, ResourcePane::Reading(pane));
        // A Tab a Footnote's link opened goes to the link's Passage (#208).
        if let Some(standard) = self.footnotes.pending_navigation.remove(&tab) {
            self.session.workspace.navigate_standard(tab, standard);
        }
    }

    /// The engine moved a Tab (a jump, `tab.go`, Back or Forward): its pane goes there.
    fn navigate_pane(&mut self, tab: TabId, verse: obs_scripture::Verse, cx: &mut Context<Self>) {
        let Some(ResourcePane::Reading(pane)) = self.panes.get(&tab) else {
            return;
        };
        let now = cx.background_executor().now();
        let jumped = pane.update(cx, |p, cx| {
            cx.notify();
            let jumped = p.jump_to(verse);
            if jumped {
                p.flash(verse, now);
            }
            jumped
        });
        if !jumped {
            self.show_toast(
                format!("No section or Verse for {verse} in this Resource"),
                cx,
            );
        }
    }

    /// The Link set of Tab `tab` moved (the user scrolled or jumped another member): its pane
    /// follows to `verse`, in its own numbering, without laying out on the UI thread; it lands
    /// when its block arrives from the workers, a few frames later at most (#19 rule 3). It
    /// flashes there when the engine asks (a jump's followers do, a scroll's do not).
    fn follow_pane(
        &mut self,
        tab: TabId,
        verse: obs_scripture::Verse,
        flash: bool,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        if let Some(ResourcePane::Reading(pane)) = self.panes.get(&tab) {
            pane.update(cx, |p, cx| {
                cx.notify();
                if p.follow(verse) && flash {
                    p.flash(verse, now);
                }
            });
        }
    }

    /// The engine moved a Lexicon or Dictionary Tab (`tab.go`, the Key box, Back or Forward):
    /// its pane goes to the entry, as the egui Shell's `NavigateEntry` does.
    fn navigate_entry_pane(&mut self, tab: TabId, key: &Key, cx: &mut Context<Self>) {
        if let Some(ResourcePane::Reading(pane)) = self.panes.get(&tab) {
            pane.update(cx, |p, cx| {
                cx.notify();
                p.jump_to_entry(key);
            });
        }
    }

    /// Each pane's Session state (its Text settings, Page tone, Scroll speed and motion), and
    /// where each pane now is: the Tab's location, shown in its header box and where Back
    /// returns from. Only a pane drawn since the last frame is asked where it is, so a pane
    /// not shown never lays text out here, outside a frame's budget. As the egui Shell's
    /// reading pane does:
    /// - a pane the user scrolled leads its Link set: `Workspace::user_scrolled` moves every
    ///   other member, through each Bible's Verse map, and the followers' `Effect::Follow`s
    ///   are applied in this same frame ([`Self::apply_effects`]);
    /// - a pane that moved by itself (a follow settling, a new width) only updates its Tab
    ///   (`Workspace::scrolled`), and a follow still waiting for its layout reports nothing;
    /// - a Lexicon or Dictionary the user scrolled records the entry at its top, and its Link
    ///   set follows (`Workspace::user_scrolled_entry`).
    pub(crate) fn sync_panes(&mut self, look: &Look, cx: &mut Context<Self>) {
        // The Marks, Visual filters and interlinear lines each pane draws (#382).
        self.sync_reading_extras(cx);
        // What the user did in the Text Comparisons: their Link sets follow too (#393).
        self.comparison_reports(cx);
        let palette = reading::palette_for(&self.session, look);
        let reduce = cx.reduce_motion();
        let mut reports = Vec::new();
        let mut pointer = Vec::new();
        for (tab, pane) in &self.panes {
            let ResourcePane::Reading(pane) = pane else {
                continue;
            };
            let session = &self.session;
            let markers = session
                .workspace
                .tab(*tab)
                .is_none_or(|t| t.footnote_markers);
            let report = pane.update(cx, |p, _| {
                p.set_footnote_markers(markers);
                p.sync(session, palette, reduce, look.zoom);
                pointer.push(PanePointer {
                    tab: *tab,
                    pane: pane.clone(),
                    doc: Arc::clone(&p.view().doc),
                    hovered: p.hovered_word().cloned(),
                    clicked: p.take_clicked_word(),
                    menu: p.take_menu_request(),
                    reference: p.hovered_reference().zip(p.pointer()),
                    reference_clicked: p.take_clicked_reference(),
                });
                let drawn = p.take_drawn();
                let moved = p.take_user_moved();
                // A move into the text waiting for this frame reports nothing yet.
                let waiting = p.pending_jump().is_some();
                let scroll = drawn.then(|| crate::text_jumps::scroll_report(p)).flatten();
                let view = p.view_mut();
                let following = view.is_following() || waiting;
                let at = if drawn && !following {
                    view.current_location()
                } else {
                    None
                };
                let entry = moved.then(|| view.current_entry()).flatten();
                (*tab, at, entry, moved, following, scroll)
            });
            reports.push(report);
        }
        // The panes that moved by themselves first, then the ones the user moved: a follower
        // reporting where it still is must not undo where its leader just sent it.
        let ws = &mut self.session.workspace;
        // Where each pane drawn is scrolled, which Recently closed takes if the user closes
        // its Tab (#214). A reopened Tab not drawn yet still carries where it closed.
        for (tab, .., scroll) in &reports {
            if let Some(at) = scroll
                && ws.tab(*tab).is_some_and(|t| t.scroll != *at)
            {
                ws.view_scrolled(*tab, at.clone());
            }
        }
        for (tab, at, _, moved, following, _) in &reports {
            if let Some(at) = *at
                && !moved
                && !following
                && ws
                    .tab(*tab)
                    .is_some_and(|t| t.history.current() != Some(at))
            {
                ws.scrolled(*tab, at);
            }
        }
        for (tab, at, entry, moved, ..) in reports {
            if let Some(key) = entry {
                ws.user_scrolled_entry(tab, key);
            }
            if let Some(at) = at
                && moved
            {
                ws.user_scrolled(tab, at);
            }
        }
        // What the pointer did in each pane (#381): Word Info's dwell and pin, the right-click
        // menu, the reference preview, and a click on a reference going there (#504, the egui
        // Shell's `pending_clicks`: its first target, as its preview's first part).
        let mut previewing = None;
        for p in pointer {
            self.word_hovered(p.tab, &p.doc, p.hovered, p.clicked, cx);
            if let Some(req) = p.menu {
                self.open_context_menu(p.tab, &p.pane, req, cx);
            }
            if let Some(((unit, span), new_tab)) = p.reference_clicked
                && let Some((passage, _)) = crate::references::first_target(&p.doc, unit, span)
            {
                self.reference_navigate(p.tab, passage, new_tab, cx);
            }
            if let Some((span, at)) = p.reference {
                previewing = Some((p.tab, p.doc, span, at));
            }
        }
        self.preview_reference(previewing);
        self.note_markers_clicked(cx);
    }

    /// Track the reference under the pointer. Its owning window polls the worker reads
    /// while drawing the popup, even if the other windows are idle.
    fn preview_reference(&mut self, hovered: Option<HoveredReference>) {
        let Some((tab, doc, span, at)) = hovered else {
            self.reference_preview = None;
            return;
        };
        if self
            .reference_preview
            .as_ref()
            .is_none_or(|p| p.tab != tab || p.span != span)
        {
            self.reference_preview = Some(crate::references::ReferencePreview::reading(
                tab, &doc, span, at,
            ));
        }
        if let Some(p) = self.reference_preview.as_mut() {
            p.at = at;
        }
    }

    /// The preview of the reference under the pointer, if any.
    pub fn reference_preview(&self) -> Option<&crate::references::ReferencePreview> {
        self.reference_preview.as_ref()
    }

    /// Hand the Find text to the Search Tool as a phrase (the egui Find bar's `search_all`):
    /// over every Bible from a Bible Tab, else over every Commentary, Lexicon and Dictionary.
    pub(crate) fn search_all(&mut self, cx: &mut Context<Self>, tab: TabId, text: &str) {
        if text.is_empty() {
            return;
        }
        let phrase: String = text.chars().filter(|c| *c != '"').collect();
        let bible = match self.session.workspace.tab(tab).map(|t| &t.kind) {
            Some(TabKind::Resource(id)) => self
                .session
                .library
                .get(id)
                .is_some_and(|e| e.manifest.resource_type == ResourceType::Bible),
            _ => true,
        };
        let params = if bible {
            let bibles: Vec<String> = self
                .session
                .library
                .of_type(ResourceType::Bible)
                .map(|e| e.manifest.resource_id.clone())
                .collect();
            json!({
                "text": format!("\"{phrase}\""),
                "mode": "bible",
                "bibles": bibles.join(","),
                "scope": "",
            })
        } else {
            json!({
                "text": format!("\"{phrase}\""),
                "mode": "library",
                "resources": "commentary,lexicon,dictionary",
            })
        };
        self.run_in(cx, "search.run", &params);
    }

    /// The reading pane of Resource Tab `tab`, once read.
    pub fn pane(&self, tab: TabId) -> Option<&Entity<ReadingPane>> {
        match self.panes.get(&tab) {
            Some(ResourcePane::Reading(p)) => Some(p),
            _ => None,
        }
    }

    /// `OBS_GPUI_READ`'s launch (a developer's hook, which egui has not): Resource `resource`
    /// opened over the restored Workspace as [`Self::open_reading`] opens it, and the Last
    /// session no longer written as the Workspace changes or at quit, so the hook's Tab is not
    /// saved over the user's own Last session.
    pub fn read_at_launch(
        &mut self,
        resource: &str,
        reference: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.save_session = false;
        self.open_reading(resource, reference, window, cx)
            .map(|_| ())
    }

    /// Open Resource `resource` in a Resource Tab, at `reference` (a Bible reference in its own
    /// numbering, typed as into the header box) when given, with the keyboard in its pane.
    /// Returns its pane.
    pub fn open_reading(
        &mut self,
        resource: &str,
        reference: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Entity<ReadingPane>, String> {
        self.ensure_dock(window, cx);
        let tab = self
            .run("resource.open", &json!({ "id": resource }))
            .and_then(|v| v["tab"].as_u64())
            .map(TabId)
            .ok_or_else(|| format!("{resource} could not be opened"))?;
        self.apply_effects(window, cx);
        let pane = match self.panes.get(&tab) {
            Some(ResourcePane::Reading(p)) => p.clone(),
            Some(ResourcePane::Failed { error, .. }) => return Err(error.clone()),
            None => return Err(format!("{resource} has no reading pane")),
        };
        if let Some(r) = reference {
            self.toast = None;
            self.run("tab.go", &json!({ "tab": tab.0, "text": r }));
            self.apply_effects(window, cx);
            if let Some(m) = &self.toast {
                return Err(m.clone());
            }
        }
        let focus = pane.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        cx.notify();
        Ok(pane)
    }

    /// The Tabs the docks' tab groups show now (each group's active one), the floating
    /// windows' too (#388); `None` without a dock.
    pub(crate) fn dock_shown_tabs(&self, cx: &App) -> Option<HashSet<TabId>> {
        let tree = self.dock.as_ref()?.read(cx).layout(DockPlacement::Center)?;
        let mut shown = HashSet::new();
        active_tabs(tree.root(), &self.map, &mut shown);
        for id in self.floating_windows() {
            let (Some(dock), Some(map)) = (self.floating_dock(id), self.floating_dock_map(id))
            else {
                continue;
            };
            if let Some(tree) = dock.read(cx).layout(DockPlacement::Center) {
                active_tabs(tree.root(), map, &mut shown);
            }
        }
        Some(shown)
    }

    /// Show a Tab in its group.
    fn show_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.floating_show(tab, false) {
            return;
        }
        if let (Some(dock), Some(id)) = (self.dock.clone(), self.map.dock_panel(tab)) {
            dock.update(cx, |d, cx| d.select_panel(id, window, cx));
        }
    }

    /// Take a Tab's view out of the dock of the window showing it.
    pub(crate) fn remove_tab_view(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.take_floating_view(tab) {
            return;
        }
        let Some(view) = self.map.views.remove(&tab) else {
            return;
        };
        self.map.tabs.retain(|_, t| *t != tab);
        if let Some(dock) = self.dock.clone() {
            dock.update(cx, |d, cx| d.remove_panel(view, window, cx));
        }
    }

    /// A Tab was shown in its group by the user (a click on its tab): it is the focused Tab.
    pub(crate) fn tab_shown(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.session.workspace.focused() != Some(tab) && self.tab_view(tab).is_some() {
            self.session.workspace.user_focused(tab);
            cx.notify();
        }
    }

    /// Rebuild the docks from the engine's Workspace (a Layout or the Last session restored):
    /// the main window's, and a window for each floating window (#388).
    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dock.is_none() {
            return;
        }
        self.close_floating_windows(cx);
        self.footnotes.workspace_rebuilt();
        // The restored Tabs' ids may be the old ones': no Contents pane keeps another's lines.
        self.contents.tabs.clear();
        // The restored Tabs may reuse the ids of those they replace: every pane is read again,
        // at its Tab's location, as the egui Shell's `rebuild` does.
        for pane in self.panes.values() {
            pane.suspend_margin_layout(cx);
        }
        self.panes.clear();
        self.parked.clear();
        self.comparisons_rebuilt();
        // egui makes every Tab's state again (`rebuild` clears its `TabUi`s): a Guide's page
        // (what is expanded, the Factbook's Map), an Atlas's map and search, a Timeline's view
        // start afresh (#392).
        self.tab_pages.clear();
        self.maps.clear();
        self.timelines.clear();
        let ids: Vec<TabId> = self.session.workspace.tabs().map(|t| t.id).collect();
        for t in ids {
            self.load_pane(t, cx);
        }
        self.build_main_dock(false, window, cx);
        self.open_floating_from_engine(window, cx);
    }

    /// Build the main window's dock from the engine's arrangement of it, with every Tab of
    /// the Panels no floating window shows. With `keep_views`, a Tab it shows already keeps
    /// its view (what is half typed in its header, an open header menu, the keyboard there):
    /// only the Tabs new to it get one. A restored Workspace's Tabs may reuse the ids of those
    /// they replace, so they get new views.
    pub(crate) fn build_main_dock(
        &mut self,
        keep_views: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dock) = self.dock.clone() else {
            return;
        };
        let mut kept = if keep_views {
            std::mem::take(&mut self.map.views)
        } else {
            HashMap::new()
        };
        self.map.clear();
        self.shown.clear();
        let floating = self.floating_panels();
        let ws = &self.session.workspace;
        let panels: Vec<(PanelId, Vec<TabId>, Option<TabId>)> = ws
            .panels()
            .filter(|(p, _)| !floating.contains(p))
            .map(|(p, tabs)| (p, tabs.to_vec(), ws.active_in(p)))
            .collect();
        let shell = cx.weak_entity();
        for t in panels.iter().flat_map(|(_, tabs, _)| tabs) {
            let view = kept
                .remove(t)
                .unwrap_or_else(|| cx.new(|cx| TabView::new(shell.clone(), *t, window, cx)));
            self.map
                .tabs
                .insert(DockPanelId::from(view.entity_id()), *t);
            self.map.views.insert(*t, view);
        }
        let arrangement = with_every_tab(ws.arrangement.clone(), &panels);
        let viewport = window.viewport_size();
        let extent = (f32::from(viewport.width), f32::from(viewport.height));
        let views = &self.map.views;
        // A Tab is shown once, where the arrangement first has it.
        let mut placed = HashSet::new();
        let layout = arrangement.and_then(|a| {
            dock_layout(
                &a,
                &mut |t| {
                    if !placed.insert(t) {
                        return None;
                    }
                    views
                        .get(&t)
                        .map(|v| Arc::new(v.clone()) as Arc<dyn PanelView>)
                },
                extent,
                cx,
            )
        });
        let (layout, shape) = layout.unzip();
        dock.update(cx, |d, cx| {
            d.set_center(layout.unwrap_or_else(DockLayout::h_split), window, cx);
        });
        if let Some(shape) = shape
            && let Some(tree) = dock.read(cx).layout(DockPlacement::Center)
        {
            self.map.restore_split_shares(tree.root(), &shape);
        }
        // Each group is the engine Panel its Tabs are in.
        let groups = dock
            .read(cx)
            .layout(DockPlacement::Center)
            .map(|t| groups_below(t.root()))
            .unwrap_or_default();
        for (node, panels, _) in groups {
            let engine = panels
                .first()
                .and_then(|p| self.map.tabs.get(p))
                .and_then(|t| self.session.workspace.panel_of(*t));
            if let Some(p) = engine {
                self.map.groups.insert(node, p);
            }
        }
        if let Some(f) = self.session.workspace.focused()
            && self.map.views.contains_key(&f)
        {
            self.show_tab(f, window, cx);
        }
    }

    /// The default arrangement (the egui Shell's `reset_layout`), in the engine: the ★ Bible
    /// in one Panel, in Link set A; the Library and Word Info in a Panel to its right, the
    /// Library showing; the Bible focused. The dock is rebuilt from it ([`obs_engine::Effect::Rebuild`]).
    fn reset_engine_layout(&mut self) {
        self.session.workspace.clear();
        let _ = self.session.workspace.take_effects();
        let first = self
            .session
            .library
            .preferred(obs_model::ResourceType::Bible)
            .map(|e| e.manifest.resource_id.clone());
        let mut bible = None;
        if let Some(id) = first
            && let Some(t) = self
                .run("resource.open", &json!({ "id": id }))
                .and_then(|v| v["tab"].as_u64())
        {
            self.run("tab.link", &json!({ "tab": t, "set": "A" }));
            bible = Some(TabId(t));
        }
        let library = self
            .run("library.open", &json!({}))
            .and_then(|v| v["tab"].as_u64())
            .map(TabId);
        self.run("tool.word_info", &json!({}));
        // The Library is the Tab its Panel shows until Word Info has content (egui's #50).
        if let Some(t) = library {
            self.session.workspace.focus(t);
        }
        if let Some(t) = bible {
            self.session.workspace.focus(t);
        }
    }

    /// Tell the engine what the dock shows (after drags, splits and × closes): each Panel's
    /// Tabs (a Tab no Panel shows is closed: Recently closed, #214) and the arrangement.
    pub(crate) fn record_layout(&mut self, cx: &mut Context<Self>) {
        let Some(dock) = self.dock.clone() else {
            return;
        };
        // A floating window with changes still to make in its next frame shows them only
        // then: until it has, the engine is told nothing (#388).
        if self.floating_pending() {
            return;
        }
        let mut shown = Vec::new();
        let arrangement = {
            let d = dock.read(cx);
            let Some(tree) = d.layout(DockPlacement::Center) else {
                return;
            };
            shown_groups(
                tree.root(),
                &mut self.map,
                &mut self.session.workspace,
                &mut shown,
            );
            self.map.remember_split_shares(tree.root());
            layout_node(tree.root(), &self.map)
        };
        self.floating_shown(&mut shown, cx);
        shown.sort();
        let ws = &mut self.session.workspace;
        if shown != self.shown {
            ws.sync_panels(shown.clone());
            self.shown = shown;
            let live: Vec<TabId> = ws.tabs().map(|t| t.id).collect();
            self.map.views.retain(|t, _| live.contains(t));
            self.panes.retain(|tab, pane| {
                let keep = live.contains(tab);
                if !keep {
                    pane.suspend_margin_layout(cx);
                }
                keep
            });
            self.map.tabs.retain(|_, t| live.contains(t));
        }
        ws.arrangement = arrangement;
        // Each floating window's arrangement and place; one left with no Tabs closes.
        self.record_floating(cx);
        self.save_last_session(cx);
    }

    /// Write the Last session, when the Workspace is saved as it changes
    /// ([`Shell::set_save_session`]).
    pub(crate) fn save_last_session(&mut self, cx: &mut Context<Self>) {
        if self.save_session
            && let Err(e) = self.session.save_last_session()
        {
            self.show_toast(format!("Could not save the session: {e}"), cx);
        }
    }

    /// Write the Last session now, or, when it was written less than a second ago, when the
    /// second is up: the egui Shell's `save_session(false)`, which saves at most once a second
    /// and asks for the frame that makes a skipped save, so a change is saved within a second
    /// even when the app then idles (and survives a crash, #219). Here the skipped save waits
    /// on a timer, not a frame.
    pub(crate) fn save_last_session_soon(&mut self, cx: &mut Context<Self>) {
        if !self.save_session || self.session_save_queued {
            return;
        }
        let now = cx.background_executor().now();
        let wait = self.session_saved_at.map_or(Duration::ZERO, |at| {
            SESSION_SAVED_EVERY.saturating_sub(now.saturating_duration_since(at))
        });
        if wait.is_zero() {
            self.session_saved_at = Some(now);
            self.save_last_session(cx);
            return;
        }
        self.session_save_queued = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |s, cx| {
                s.session_save_queued = false;
                s.session_saved_at = Some(cx.background_executor().now());
                s.save_last_session(cx);
            });
        })
        .detach();
    }

    /// The engine Panel of dock group `node` in window `window` (none: the main one), and the
    /// rows of its + menu: each Resource in the library, then [`PLUS_COMMANDS`], with their
    /// labels, commands and params.
    pub(crate) fn plus_menu_rows(
        &self,
        window: Option<WindowId>,
        node: NodeId,
    ) -> (
        Option<PanelId>,
        Vec<(String, &'static str, serde_json::Value)>,
    ) {
        let map = match window {
            None => Some(&self.map),
            Some(w) => (self.windows.docks.iter())
                .find(|d| d.id == w)
                .map(|d| &d.map),
        };
        let panel = map.and_then(|m| m.groups.get(&node).copied());
        let mut rows: Vec<(String, &'static str, serde_json::Value)> = (self.session.library)
            .entries()
            .iter()
            .map(|e| {
                (
                    format!("{} — {}", e.manifest.abbreviation, e.manifest.title),
                    "resource.open",
                    json!({ "id": e.manifest.resource_id }),
                )
            })
            .collect();
        let commands = self.session.commands();
        for id in PLUS_COMMANDS {
            let label = commands.get(id).map_or(id, |c| c.label);
            rows.push((label.to_string(), id, json!({})));
        }
        (panel, rows)
    }

    /// The Layout-name prompt, the Tab switcher, the toast and the Page tone hint, over the
    /// Workspace.
    pub(crate) fn overlays(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        // The right-click menu, the reference preview and the Footnote popover of a Tab in a
        // floating window are drawn in that window (#388).
        let floating = |s: &Self, tab: TabId| s.window_showing(tab).is_some();
        if !(self.footnotes.shown()).is_some_and(|(tab, _)| floating(self, tab)) {
            out.extend(self.footnote_popover(look, window, cx));
        }
        if !(self.reference_preview.as_ref()).is_some_and(|p| floating(self, p.tab)) {
            out.extend(self.reference_preview_popover(look, window, cx));
        }
        if !(self.context_menu.as_ref()).is_some_and(|m| floating(self, m.tab)) {
            out.extend(self.context_menu_overlay(look, window, cx));
        }
        out.extend(self.layout_prompt_dialog(look, window, cx));
        out.extend(self.tab_switcher_overlay(None, look, window, cx));
        // The toast: at the window's bottom, in the middle, `size::TOAST_RISE` above its edge,
        // at most three quarters of the window wide (the egui Shell's `overlays`).
        if let Some(m) = &self.toast {
            let widest = window.viewport_size().width * tokens::share::DIALOG;
            out.push(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(look.pt(size::TOAST_RISE)))
                    .flex()
                    .justify_center()
                    .child(
                        components::toast(m.clone(), look)
                            .max_w(widest)
                            .test_support(),
                    )
                    .into_any_element(),
            );
        }
        // The Page tone hint (#240), above a toast.
        out.extend(self.page_tone_hint_overlay(look, window, cx));
        out
    }
}

impl Shell {
    /// The window Panel `panel` is drawn in (none: the main one) and where its slot was laid
    /// out there, as of the last frame (the egui Shell's `panel_rect`).
    pub fn panel_bounds(&self, panel: PanelId) -> Option<(Option<WindowId>, Bounds<Pixels>)> {
        let node =
            |map: &DockMap| (map.groups.iter()).find_map(|(n, p)| (*p == panel).then_some(*n));
        if let Some(n) = node(&self.map) {
            return Some((None, self.separators.slot(None, n)?));
        }
        self.windows.docks.iter().find_map(|d| {
            let window = Some(d.id);
            Some((window, self.separators.slot(window, node(&d.map)?)?))
        })
    }

    /// The Tab switcher (#215), when it is up in window `in_window` (none: the main one): over
    /// its Panel, centred on it as egui's (`tab_switcher_ui`), kept inside the window; over
    /// the window's middle before its Panel has been laid out.
    pub(crate) fn tab_switcher_overlay(
        &self,
        in_window: Option<WindowId>,
        look: &Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sw = self.switcher.as_ref().filter(|s| s.window == in_window)?;
        let ws = &self.session.workspace;
        let narrowest = look.pt(size::MENU_COLUMN) * 1.5;
        let mut list = components::menu(crate::keyboard::SWITCHER_TITLE, look)
            .min_w(px(narrowest))
            .child(components::hint(crate::keyboard::SWITCHER_TITLE, look));
        for (i, t) in sw.order.iter().enumerate() {
            let title = ws.tab(*t).map(|t| t.title.clone()).unwrap_or_default();
            let picked = i == sw.at;
            list = list.child(
                components::menu_item(("switcher", t.0), title, None, look)
                    .when(picked, |b| b.bg(rgba(look.chrome.selection)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.tab_switcher_pick(Some(i));
                        cx.notify();
                    })),
            );
        }
        let viewport = window.viewport_size();
        let over = (sw.order.first())
            .and_then(|t| ws.panel_of(*t))
            .and_then(|p| self.panel_bounds(p))
            .filter(|(w, _)| *w == in_window)
            .map_or_else(
                || Bounds::new(gpui_kit::point(px(0.), px(0.)), viewport),
                |(_, b)| b,
            );
        // No wider than the Panel (at least the list's narrowest), no taller than the window.
        let widest = over.size.width.max(px(narrowest)).min(viewport.width);
        let list = list
            .max_w(widest)
            .max_h(viewport.height)
            .overflow_y_scroll();
        // Centred on the Panel, then moved by as much as its real size needs to stay inside
        // the window, as egui's Area is kept on screen: each axis's spacers
        // (`centred_in_window`).
        let (left, right) = centred_in_window(over.center().x, viewport.width);
        let (top, bottom) = centred_in_window(over.center().y, viewport.height);
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .child(switcher_spacer(top))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .child(switcher_spacer(left))
                        .child(list.flex_none().occlude().test_support())
                        .child(switcher_spacer(right)),
                )
                .child(switcher_spacer(bottom))
                .into_any_element(),
        )
    }
}

/// One of the Tab switcher's spacers (`centred_in_window`), `basis` long.
fn switcher_spacer(basis: Pixels) -> Div {
    div()
        .flex_basis(basis)
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .min_w(px(0.))
        .min_h(px(0.))
}

/// The bases of the two spacers around something centred on `centre` along an axis of
/// `extent` (a window's width or height): with room, they share it equally beyond these
/// bases, so it is centred there; without, only the larger base gives up room (flex shrinks in
/// proportion to the basis; the other's is zero), so it moves just enough to stay inside.
fn centred_in_window(centre: Pixels, extent: Pixels) -> (Pixels, Pixels) {
    let lead = centre * 2. - extent;
    (lead.max(px(0.)), (-lead).max(px(0.)))
}

/// The Layout-name prompt (Save layout as…, Rename…; the egui Shell's `layout_prompt`): the
/// Layout being renamed (none: saving a new one), the name box, and the dialog's focus.
pub(crate) struct LayoutPrompt {
    rename: Option<String>,
    name: Entity<InputState>,
    focus: FocusHandle,
}

impl Shell {
    /// Open the Layout-name prompt, the keyboard in its box.
    fn open_layout_prompt(
        &mut self,
        rename: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = match self.layout_prompt.take() {
            Some(p) => p.focus,
            None => cx.focus_handle(),
        };
        // Closed, it gives the keyboard back (`crate::dialogs`).
        (self.dialog_keyboard).opened("layout-prompt", None, &focus, window, cx);
        let text = rename.clone().unwrap_or_default();
        let name = cx.new(|cx| InputState::new(window, cx));
        name.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
        // Enter in the box saves, as Save does.
        cx.subscribe_in(&name, window, |s, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                s.finish_layout_prompt(true, window, cx);
            }
        })
        .detach();
        self.layout_prompt = Some(LayoutPrompt {
            rename,
            name,
            focus,
        });
        cx.notify();
    }

    /// Save (or rename) the Layout under the name typed (`save`), or cancel. An empty name
    /// leaves the prompt open with the keyboard back in its box, as in egui (whose box asks
    /// for it every frame).
    fn finish_layout_prompt(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.layout_prompt.as_ref() else {
            return;
        };
        let name = p.name.read(cx).value().trim().to_string();
        if save && name.is_empty() {
            p.name.clone().update(cx, |s, cx| s.focus(window, cx));
            return;
        }
        let Some(p) = self.layout_prompt.take() else {
            return;
        };
        if save {
            match p.rename {
                Some(old) => self.run_in(cx, "layout.rename", &json!({ "name": old, "to": name })),
                None => self.run_in(cx, "layout.save", &json!({ "name": name })),
            };
        }
        cx.notify();
    }

    /// The Layout-name prompt, in the middle of the window: the box, Save and Cancel. Escape
    /// cancels it.
    fn layout_prompt_dialog(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = self.layout_prompt.as_ref()?;
        self.dialog_keyboard.drawn("layout-prompt");
        let title = if p.rename.is_some() {
            "Rename layout"
        } else {
            "Save layout as"
        };
        let field = components::text_field("layout-name", &p.name, "Layout name", look, window, cx);
        Some(
            div()
                .id("layout-prompt")
                .absolute()
                .size_full()
                // A dialog: nothing under it takes the pointer (a reading pane would take
                // the keyboard from its box).
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    components::dialog(title, look)
                        .test_support()
                        .track_focus(&p.focus)
                        .on_key_down(cx.listener(|s, ev: &KeyDownEvent, window, cx| {
                            if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
                                s.finish_layout_prompt(false, window, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .child(field)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(look.pt(space::S)))
                                .child(
                                    components::primary_button("layout-save", "Save", look)
                                        .on_click(cx.listener(|s, _, window, cx| {
                                            s.finish_layout_prompt(true, window, cx);
                                        })),
                                )
                                .child(
                                    components::button("layout-cancel", "Cancel", look).on_click(
                                        cx.listener(|s, _, window, cx| {
                                            s.finish_layout_prompt(false, window, cx);
                                        }),
                                    ),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Give the keyboard back to `back`, where it was when a dialog opened, when that is still
    /// drawn; else to the window (nothing has it). As Customize toolbar… does.
    pub(crate) fn give_keyboard_back(
        &self,
        back: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let drawn = |b: &FocusHandle| {
            (self.root_focus.as_ref()).is_some_and(|root| root.contains(b, window))
        };
        match back {
            Some(b) if drawn(&b) => b.focus(window, cx),
            _ => window.blur(cx),
        }
    }
}

/// Put Tab `tab`'s `view` into `dock`, whose groups and panels `map` knows, where the engine
/// placed it: into Panel `p`, or as a new Panel on its side of `beside` (or of the whole
/// dock), `levels` rows and columns out (the egui Shell's `insert_pane` and `attach_beside`).
pub(crate) fn insert_view(
    dock: &Entity<DockArea>,
    map: &mut DockMap,
    tab: TabId,
    view: Entity<TabView>,
    placement: Placement,
    window: &mut Window,
    cx: &mut App,
) {
    let id = DockPanelId::from(view.entity_id());
    map.views.insert(tab, view.clone());
    map.tabs.insert(id, tab);
    let (target, new_panel, reshare) = {
        let d = dock.read(cx);
        let tree = d.layout(DockPlacement::Center);
        let empty = tree.is_none_or(|t| t.panels().next().is_none());
        match placement {
            Placement::Panel(p) => (
                map.group_of(p).map(|node| InsertTarget::Tabs {
                    node,
                    ix: None,
                    activate: true,
                }),
                Some(p),
                None,
            ),
            Placement::NewPanel {
                panel,
                beside,
                side,
                levels,
            } if !empty => {
                let root = tree.map(|t| t.root());
                let mut anchor = beside
                    .and_then(|b| map.group_of(b))
                    .or_else(|| root.map(|r| r.id()));
                if let (Some(root), Some(a)) = (root, anchor.as_mut()) {
                    for _ in 0..levels {
                        match parent_of(root, *a) {
                            Some(p) => *a = p,
                            None => break,
                        }
                    }
                    // gpui-base keeps a split at the root, even with one child: that child
                    // is egui's root, which a walk stops at and a Panel goes beside.
                    if *a == root.id()
                        && let PaneRef::Split { children, .. } = root.kind()
                        && let [only] = children
                    {
                        *a = only.id();
                    }
                }
                // The anchor's row (or column): the new Panel joins it when it runs the same
                // way, else wraps the anchor in its slot.
                let placement = dock_side(side);
                let reshare = root.zip(anchor).and_then(|(root, anchor)| {
                    let parent = parent_of(root, anchor);
                    let node = tree.and_then(|t| t.find_node(anchor));
                    if let Some(merge) = node.and_then(|n| merged_anchor(map, n, placement.axis()))
                    {
                        return Some(Reshare::Merge { row: parent, merge });
                    }
                    let parent = parent?;
                    let same_way = matches!(
                        tree.and_then(|t| t.find_node(parent)).map(|n| n.kind()),
                        Some(PaneRef::Split { axis, .. }) if axis == placement.axis()
                    );
                    Some(if same_way {
                        Reshare::Join {
                            row: parent,
                            anchor,
                        }
                    } else {
                        Reshare::Wrap { row: parent }
                    })
                });
                (
                    anchor.map(|node| InsertTarget::Split {
                        node,
                        placement,
                        size: None,
                    }),
                    Some(panel),
                    reshare,
                )
            }
            Placement::NewPanel { panel, .. } => (None, Some(panel), None),
        }
    };
    dock.update(cx, |d, cx| {
        d.add_panel(view.clone(), DockPlacement::Center, None, window, cx);
        if let Some(target) = target {
            d.move_panel(id, target, window, cx);
        }
        let resized = match reshare {
            Some(Reshare::Join { row, anchor }) => {
                vec![sizes_with_new(d, map, row, anchor, id).map(|sizes| (row, sizes))]
            }
            Some(Reshare::Wrap { row }) => {
                vec![sizes_with_wrapper(d, map, row, id).map(|s| (row, s))]
            }
            Some(Reshare::Merge { row, merge }) => vec![
                sizes_merged(d, map, merge, id),
                row.and_then(|row| sizes_with_wrapper(d, map, row, id).map(|s| (row, s))),
            ],
            None => Vec::new(),
        };
        for (row, sizes) in resized.into_iter().flatten() {
            d.set_split_sizes(row, sizes, window, cx);
        }
        d.select_panel(id, window, cx);
    });
    // The group the Tab landed in is the engine's Panel when it is new.
    if let Some(panel) = new_panel
        && let Some(node) = dock
            .read(cx)
            .layout(DockPlacement::Center)
            .and_then(|t| t.find_panel_node(id))
    {
        map.groups.entry(node).or_insert(panel);
    }
}

/// How `insert_view` re-divides the anchor's row (or column) after the dock's insert, as
/// the egui Shell's `attach_beside` shares it.
enum Reshare {
    /// The new Panel joined `row`, beside `anchor`.
    Join { row: NodeId, anchor: NodeId },
    /// `row` runs the other way: the dock wrapped the anchor in a new split in its slot.
    Wrap { row: NodeId },
    /// The anchor is a split running the new Panel's way, wrapped with it and merged into
    /// the wrapper; `row` (none at the root) holds the wrapper's slot.
    Merge {
        row: Option<NodeId>,
        merge: MergedAnchor,
    },
}

/// A split anchor's children with their weights scaled to sum 1, and its extent: egui wraps
/// such an anchor with the new Panel 1:1, and egui_tiles' simplify merges it into the
/// wrapper at its slot's weight. gpui-base splices it too (rule 3), but leaves the new
/// Panel's size unknown, so the known ones take the row.
struct MergedAnchor {
    weights: HashMap<NodeId, f32>,
    extent: f32,
}

fn merged_anchor(map: &DockMap, node: &PaneNode, axis: Axis) -> Option<MergedAnchor> {
    let PaneRef::Split {
        axis: way,
        children,
        sizes,
    } = node.kind()
    else {
        return None;
    };
    if way != axis || children.len() < 2 {
        return None;
    }
    let extent = sizes
        .iter()
        .map(|s| s.map(f32::from))
        .sum::<Option<f32>>()?;
    let shares = map.split_shares(node.id(), children, sizes);
    let total: f32 = shares.iter().sum();
    (total > 0.0).then(|| MergedAnchor {
        weights: (children.iter().map(PaneNode::id))
            .zip(shares.iter().map(|w| w / total))
            .collect(),
        extent,
    })
}

/// The row the new Panel and the merged anchor's children now share, weighted as egui's
/// simplify leaves it: the anchor's scaled weights and 1.0 for the new Panel. The weights are
/// remembered as the row's raw shares, as the row is new to the map.
fn sizes_merged(
    d: &DockArea,
    map: &mut DockMap,
    merge: MergedAnchor,
    new: DockPanelId,
) -> Option<(NodeId, Vec<Pixels>)> {
    let tree = d.layout(DockPlacement::Center)?;
    let row = parent_of(tree.root(), tree.find_panel_node(new)?)?;
    let PaneRef::Split { children, .. } = tree.find_node(row)?.kind() else {
        return None;
    };
    let weights: Vec<(NodeId, f32)> = children
        .iter()
        .map(|c| (c.id(), merge.weights.get(&c.id()).copied().unwrap_or(1.0)))
        .collect();
    let total: f32 = weights.iter().map(|(_, w)| w).sum();
    let sizes = (weights.iter())
        .map(|(_, w)| px(merge.extent * w / total))
        .collect();
    map.shares.insert(row, weights.into_iter().collect());
    Some((row, sizes))
}

/// The egui Shell's `attach_beside` gives the new tile 1.0 without normalizing the
/// existing weights. Undo the dock's half-anchor allocation using the live point sizes
/// (which can reflect a divider resize) and the row's raw saved total.
fn sizes_with_new(
    d: &DockArea,
    map: &DockMap,
    row: NodeId,
    anchor: NodeId,
    new: DockPanelId,
) -> Option<Vec<Pixels>> {
    let tree = d.layout(DockPlacement::Center)?;
    let group = tree.find_panel_node(new)?;
    let PaneRef::Split {
        children, sizes, ..
    } = tree.find_node(row)?.kind()
    else {
        return None;
    };
    let at = children.iter().position(|c| c.id() == group)?;
    let beside = children.iter().position(|c| c.id() == anchor)?;
    let held = map.shares.get(&row);
    let total: f32 = if children.len() == 2 {
        // The dock always has a split root, even with one child. egui's bare Panel
        // gets a fresh 1:1 split, not the weight it held in a former arrangement.
        1.0
    } else {
        children
            .iter()
            .filter(|c| c.id() != group)
            .map(|c| held.and_then(|s| s.get(&c.id())).copied().unwrap_or(1.0))
            .sum()
    };
    let mut sizes: Vec<Pixels> = sizes.iter().copied().collect::<Option<_>>()?;
    let extent: f32 = sizes.iter().copied().map(f32::from).sum();
    let half = sizes[at];
    sizes[beside] += half;
    let scale = total / (total + 1.0);
    for size in &mut sizes {
        *size *= scale;
    }
    sizes[at] = px(extent / (total + 1.0));
    Some(sizes)
}

/// The egui Shell's `attach_beside` swaps the split wrapping an anchor into the anchor's
/// slot with its own `replace_child`, which leaves the slot's share behind: the wrapper
/// weighs egui_tiles' default 1.0, the others keep theirs. The dock keeps the anchor's size
/// for it instead, so re-divide `row` by those weights.
fn sizes_with_wrapper(
    d: &DockArea,
    map: &DockMap,
    row: NodeId,
    new: DockPanelId,
) -> Option<Vec<Pixels>> {
    let tree = d.layout(DockPlacement::Center)?;
    let wrapper = parent_of(tree.root(), tree.find_panel_node(new)?)?;
    let PaneRef::Split {
        children, sizes, ..
    } = tree.find_node(row)?.kind()
    else {
        return None;
    };
    if children.len() < 2 || children.iter().all(|c| c.id() != wrapper) {
        return None;
    }
    let held = map.shares.get(&row);
    let weights: Vec<f32> = children
        .iter()
        .map(|c| match c.id() {
            id if id == wrapper => 1.0,
            id => held.and_then(|s| s.get(&id)).copied().unwrap_or(1.0),
        })
        .collect();
    let extent: f32 = sizes
        .iter()
        .map(|s| s.map(f32::from))
        .sum::<Option<f32>>()?;
    let total: f32 = weights.iter().sum();
    Some(weights.iter().map(|w| px(extent * w / total)).collect())
}

/// The Tab each tab group below `root` shows now (its active one), added to `shown`.
fn active_tabs(root: &PaneNode, map: &DockMap, shown: &mut HashSet<TabId>) {
    for (_, panels, active) in groups_below(root) {
        shown.extend(panels.get(active).and_then(|p| map.tabs.get(p)).copied());
    }
}

/// The tab groups below `root` as engine Panels and their Tabs, added to `shown` (for
/// `Workspace::sync_panels`): a group the map does not know yet becomes a new Panel, and two
/// groups are never one Panel. Groups gone are forgotten.
pub(crate) fn shown_groups(
    root: &PaneNode,
    map: &mut DockMap,
    ws: &mut obs_engine::Workspace,
    shown: &mut Vec<(PanelId, Vec<TabId>)>,
) {
    let mut present = Vec::new();
    for (node, panels, _) in groups_below(root) {
        let tabs: Vec<TabId> = panels
            .iter()
            .filter_map(|p| map.tabs.get(p).copied())
            .collect();
        if tabs.is_empty() {
            continue;
        }
        present.push(node);
        let mut panel = *map.groups.entry(node).or_insert_with(|| ws.new_panel_id());
        // Two groups are never one Panel: `sync_panels` would keep one group's Tabs.
        if shown.iter().any(|(p, _)| *p == panel) {
            panel = ws.new_panel_id();
            map.groups.insert(node, panel);
        }
        shown.push((panel, tabs));
    }
    map.groups.retain(|n, _| present.contains(n));
}

/// Word Info's header in place of a box (#390, the egui `HeaderBox::FollowsHover`): while a
/// word is pinned, the "Pinned" chip (a click, or Esc, follows hover again); otherwise
/// "Follows hover".
fn follows_hover_chip(
    tab: TabId,
    pinned: bool,
    look: &Look,
    cx: &mut Context<TabView>,
) -> AnyElement {
    use gpui_kit::base::TestTextExt as _;
    let ch = look.chrome;
    let pinned_label = crate::word_info_tab::PINNED;
    if pinned {
        return components::button(("word-info-pinned", tab.0), "", look)
            .accessibility_label(pinned_label)
            .h(px(look.pt(size::CHIP)))
            .px(px(look.pt(space::S)))
            .gap(px(look.pt(space::XS)))
            .rounded(px(look.pt(crate::tokens::radius::PILL)))
            .text_size(px(look.pt(text::SMALL)))
            .child(Icon::Pin.element(look.pt(size::ICON_SMALL), rgba(ch.ink)))
            .child(div().child(pinned_label).test_text(pinned_label))
            .with_tip("Pinned to the clicked word. Click (or press Esc) to follow hover again.")
            .on_click(cx.listener(|this, _, _, cx| {
                this.run(cx, "word_info.unpin", json!({}));
            }))
            .into_any_element();
    }
    let follows = crate::word_info_tab::FOLLOWS_HOVER;
    div()
        .id(("word-info-follows", tab.0))
        .role(Role::Label)
        .aria_label(follows)
        .text_color(rgba(ch.muted))
        .text_size(px(look.pt(text::SMALL)))
        .child(div().child(follows).test_text(follows))
        .test_support()
        .into_any_element()
}

/// What the Workspace drew, for tests (`test-support`).
#[cfg(feature = "test-support")]
pub mod observed {
    use std::cell::RefCell;

    use gpui_kit::base::Placement;
    use gpui_kit::{Bounds, Pixels};

    thread_local! {
        static DROP_PREVIEW: RefCell<Option<(Bounds<Pixels>, Option<Placement>)>> =
            const { RefCell::new(None) };
        static LIBRARY_DROP_TARGET: RefCell<Option<Bounds<Pixels>>> = const { RefCell::new(None) };
        static WORKSPACE_DROP_TARGETS: RefCell<
            std::collections::HashMap<Option<obs_engine::WindowId>, Option<Bounds<Pixels>>>,
        > = RefCell::new(std::collections::HashMap::new());
    }

    /// A frame starts: no drop preview or Library drop target drawn yet.
    pub fn begin_frame() {
        DROP_PREVIEW.with(|d| d.borrow_mut().take());
        LIBRARY_DROP_TARGET.with(|d| d.borrow_mut().take());
    }

    /// Window `window` (none: the main one) drew the mark over a Drop target at `at` (none: no
    /// mark) in its last frame (#216).
    pub(crate) fn drew_workspace_drop_target(
        window: Option<obs_engine::WindowId>,
        at: Option<Bounds<Pixels>>,
    ) {
        WORKSPACE_DROP_TARGETS.with(|d| {
            d.borrow_mut().insert(window, at);
        });
    }

    /// The part of a Panel window `window` marked in its last frame for what is dragged across
    /// the Workspace (#216), in its points: a Tab's text, a Panel's tab bar or its right
    /// quarter.
    pub fn workspace_drop_target(window: Option<obs_engine::WindowId>) -> Option<Bounds<Pixels>> {
        WORKSPACE_DROP_TARGETS.with(|d| d.borrow().get(&window).copied().flatten())
    }

    pub(crate) fn drew_library_drop_target(at: Bounds<Pixels>) {
        LIBRARY_DROP_TARGET.with(|d| *d.borrow_mut() = Some(at));
    }

    /// The part of a Panel marked in the last frame for a Resource dragged out of the Library
    /// pane, in window points: the whole Panel, or its right quarter (a new Panel beside it).
    pub fn library_drop_target() -> Option<Bounds<Pixels>> {
        LIBRARY_DROP_TARGET.with(|d| *d.borrow())
    }

    pub(crate) fn drew_drop_preview(at: Bounds<Pixels>, placement: Option<Placement>) {
        DROP_PREVIEW.with(|d| *d.borrow_mut() = Some((at, placement)));
    }

    /// The drop preview a Panel drew in the last frame, in window points, and the edge a Tab
    /// dropped there splits it at (none: it joins the Panel's Tabs).
    pub fn drop_preview() -> Option<(Bounds<Pixels>, Option<Placement>)> {
        DROP_PREVIEW.with(|d| *d.borrow())
    }
}
