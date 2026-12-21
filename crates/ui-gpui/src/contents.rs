//! The Contents pane (#176) on GPUI: the egui Shell's `contents_pane.rs`. A Resource Tab's
//! outline beside its text: a Bible's books and chapters, a Commentary's volumes, books,
//! chapters and sections, a Lexicon's or Dictionary's entries A–Z with a filter box. The line
//! of the Current location is highlighted and kept in view as the text scrolls; clicking a
//! line jumps the Tab (and its Link set) there.
//!
//! The outline ([`obs_engine::contents::Contents`]) is built once per Resource on a worker, the
//! first time a pane of it opens, and shared by every Tab showing that Resource.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Weak};

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{Button, TestSupportExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, BoxShadow, Context, Entity, Role, ScrollStrategy,
    SharedString, UniformListScrollHandle, WeakEntity, Window, div, point, px, relative,
    uniform_list,
};
use obs_engine::contents::{Contents, ContentsTarget};
use obs_engine::{JobEventKind, JobId, JobQueue, TabId, TabKind, WindowId};
use obs_model::ResourceType;
use obs_reading::ReadingDoc;
use serde_json::json;

use crate::Shell;
use crate::components;
use crate::icons::Icon;
use crate::theme::Look;
use crate::tokens::{self, radius, rgba, share, size, space};
use crate::workspace::ResourcePane;

/// Indent per level of the outline.
const INDENT: f32 = space::L;

/// The header button's name, and its tooltip.
pub const CONTENTS: &str = "Contents";
pub const CONTENTS_TIP: &str = "Contents: the table of contents beside the text";
/// The filter box's name and placeholder.
pub const FILTER: &str = "Filter A–Z";
pub const LOADING: &str = "Loading contents…";
pub const EMPTY: &str = "This Resource has no contents to list.";
pub const CLOSE: &str = "Close Contents";
pub const NO_MATCH: &str = "No entry matches the filter.";
pub const CLEAR: &str = "Clear the filter";

/// The pane while its Contents is built (the egui `loading_state`): what is loading, in a
/// hint line, over the skeleton's bars.
fn loading(look: &Look) -> impl IntoElement {
    components::loading_state(LOADING, None, look)
        .text_size(px(look.pt(tokens::text::SMALL)))
        .test_support()
        .child(components::loading_skeleton(look))
}

/// Each Resource's Contents, by resource id, with the content it was built from: a new
/// revision (another content hash) is built again. Every reading pane reads its own copy of
/// the Resource (the GPUI build has no document cache yet), so a Contents is kept, and shared,
/// while any pane of that content is open.
#[derive(Default)]
pub struct ContentsCache {
    jobs: Option<JobQueue>,
    /// Each build: its Resource, the content hash, and the document it was asked for (so a
    /// build that finishes after its panes closed is not kept, as the egui cache).
    pending: BTreeMap<JobId, (String, String, Weak<ReadingDoc>)>,
    ready: HashMap<String, Built>,
    /// Tests and the gallery: builds wait, so the Contents pane stays loading (#223's loading
    /// state).
    pub hold: bool,
}

/// One Resource's Contents: the content hash it was built from, and the documents of that
/// content open in panes.
struct Built {
    hash: String,
    docs: Vec<Weak<ReadingDoc>>,
    contents: Arc<Contents>,
}

impl ContentsCache {
    /// `doc`'s Contents, or `None` while a worker builds it (the build starts on first ask).
    /// `threaded`: build on a worker thread; else the build runs here, a step a frame (tests
    /// without threads).
    pub fn get(&mut self, doc: &Arc<ReadingDoc>, threaded: bool) -> Option<Arc<Contents>> {
        let id = &doc.manifest.resource_id;
        let hash = &doc.manifest.content_hash;
        if let Some(found) = self.ready_for(doc) {
            return Some(found);
        }
        let jobs = self.jobs.get_or_insert_with(|| {
            if threaded {
                JobQueue::threaded(1)
            } else {
                JobQueue::inline()
            }
        });
        if !jobs.is_threaded() && !self.hold {
            jobs.pump(1);
        }
        for event in jobs.drain_events() {
            if !event.kind.is_terminal() {
                continue;
            }
            let Some((resource, built_hash, asked)) = self.pending.remove(&event.id) else {
                continue;
            };
            if let JobEventKind::Finished(value) = event.kind
                && let Ok(contents) = value.downcast::<Contents>()
            {
                self.ready.insert(
                    resource,
                    Built {
                        hash: built_hash,
                        docs: vec![asked],
                        contents: Arc::new(*contents),
                    },
                );
            }
        }
        if let Some(found) = self.ready_for(doc) {
            return Some(found);
        }
        // Resources closed or replaced since are dropped.
        self.ready
            .retain(|_, b| b.docs.iter().any(|d| d.strong_count() > 0));
        let building = (self.pending.values()).any(|(r, h, _)| r == id && h == hash);
        if !building && let Some(jobs) = &self.jobs {
            let source = Arc::clone(doc);
            let job = jobs.submit_fn("Contents", move |_| {
                Ok::<_, String>(Contents::build(
                    source.manifest.resource_type,
                    &source.verses,
                    &source.units,
                    &source.navigation,
                    &source.volumes,
                ))
            });
            self.pending
                .insert(job, (id.clone(), hash.clone(), Arc::downgrade(doc)));
        }
        None
    }

    /// The Contents built for `doc`'s content, kept for as long as `doc` (or another pane's
    /// copy of it) is open. Resources closed or replaced since are dropped.
    fn ready_for(&mut self, doc: &Arc<ReadingDoc>) -> Option<Arc<Contents>> {
        let built = self.ready.get_mut(&doc.manifest.resource_id)?;
        if built.hash != doc.manifest.content_hash {
            return None;
        }
        if !built.docs.iter().any(|d| d.as_ptr() == Arc::as_ptr(doc)) {
            built.docs.push(Arc::downgrade(doc));
        }
        let contents = Arc::clone(&built.contents);
        self.ready
            .retain(|_, b| b.docs.iter().any(|d| d.strong_count() > 0));
        Some(contents)
    }

    /// Whether a build is under way.
    pub fn is_building(&self) -> bool {
        !self.pending.is_empty()
    }
}

/// One Tab's Contents pane.
pub struct ContentsUi {
    /// The filter box (Lexicons and Dictionaries).
    pub filter: Entity<InputState>,
    /// The window the filter box was made with.
    window: AnyWindowHandle,
    /// Lines whose children show.
    pub expanded: BTreeSet<usize>,
    /// The highlighted line: the Current location's, as of this frame.
    pub current: Option<usize>,
    /// The outline, once built.
    pub contents: Option<Arc<Contents>>,
    /// The list's scroll, which keeps the highlighted line in view.
    scroll: UniformListScrollHandle,
    /// The highlighted line changed: bring it into view (only if it is out of view).
    scroll_to: bool,
}

/// Every Resource Tab's Contents pane, and the Contents they share.
#[derive(Default)]
pub struct ContentsPanes {
    pub cache: ContentsCache,
    pub tabs: BTreeMap<TabId, ContentsUi>,
}

/// The lines shown: the top-level ones, and the children of every expanded line.
fn visible_rows(contents: &Contents, expanded: &BTreeSet<usize>) -> Vec<usize> {
    let mut out = Vec::new();
    let mut stack: Vec<usize> = contents.roots().iter().rev().copied().collect();
    while let Some(n) = stack.pop() {
        out.push(n);
        if expanded.contains(&n) {
            stack.extend(contents.node(n).children.iter().rev());
        }
    }
    out
}

/// Which rows of a list were in view in its last frame; `None` before it is drawn.
fn rows_in_view(scroll: &UniformListScrollHandle) -> Option<std::ops::Range<usize>> {
    let state = scroll.0.borrow();
    let row = f32::from(state.last_item_size?.item.height);
    if row <= 0.0 {
        return None;
    }
    let top = -f32::from(state.base_handle.offset().y);
    let height = f32::from(state.base_handle.bounds().size.height);
    let first = (top / row).floor().max(0.0) as usize;
    let last = ((top + height) / row).ceil().max(0.0) as usize;
    Some(first..last)
}

impl Shell {
    /// The Contents panes.
    pub fn contents_panes(&self) -> &ContentsPanes {
        &self.contents
    }

    /// Tests and the gallery: hold the Contents builds, so a pane stays loading.
    pub fn hold_contents(&mut self, hold: bool) {
        self.contents.cache.hold = hold;
    }

    /// Each open Contents pane this frame (the egui Shell's `contents_pane`, its state): the
    /// outline once built, and the Current location's line, as the view stands after this
    /// frame's scrolling, its ancestors opened and brought into view when it changes. Each
    /// window does this for the Tabs it shows (`in_window`; none: the main window), before it
    /// draws them (#388).
    pub(crate) fn contents_frame(
        &mut self,
        in_window: Option<WindowId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let threaded = self.session.jobs().is_threaded();
        let resource_tabs: Vec<(TabId, bool)> = (self.session.workspace.tabs())
            .filter(|t| matches!(t.kind, TabKind::Resource(_)))
            .map(|t| (t.id, t.contents))
            .collect();
        // A hidden pane keeps its filter and its open lines for when it shows again (the egui
        // Tab's `contents`); a closed Tab's go.
        (self.contents.tabs).retain(|t, _| resource_tabs.iter().any(|(r, _)| r == t));
        let open: Vec<TabId> = (resource_tabs.iter())
            .filter(|(t, open)| *open && self.window_showing(*t) == in_window)
            .map(|(t, _)| *t)
            .collect();
        let mut building = false;
        for tab in open {
            let Some(ResourcePane::Reading(pane)) = self.panes.get(&tab) else {
                continue;
            };
            let pane = pane.clone();
            // The filter box is made with the window showing the pane: its caret, its focus
            // events and its Enter are that window's. A Tab floated or docked gets one made
            // with its new window, its text kept (as `sync_search_tools` makes a Search Tab's
            // fields, #388).
            let here = window.window_handle();
            match self.contents.tabs.get_mut(&tab) {
                Some(state) if state.window == here => {}
                Some(state) => {
                    let value = state.filter.read(cx).value();
                    state.filter = Self::contents_filter(tab, value, window, cx);
                    state.window = here;
                }
                None => {
                    let filter = Self::contents_filter(tab, SharedString::default(), window, cx);
                    self.contents.tabs.insert(
                        tab,
                        ContentsUi {
                            filter,
                            window: here,
                            expanded: BTreeSet::new(),
                            current: None,
                            contents: None,
                            scroll: UniformListScrollHandle::new(),
                            scroll_to: false,
                        },
                    );
                }
            }
            let doc = Arc::clone(&pane.read(cx).view().doc);
            let contents = self.contents.cache.get(&doc, threaded);
            building |= contents.is_none();
            // Only a pane drawn last frame is asked where it is: one not shown (a Tab behind
            // another) would lay its text out here, on the UI thread (#380). Its line stays
            // as it was until it shows.
            let drawn = pane.read(cx).was_drawn();
            let located = contents.as_ref().filter(|_| drawn).map(|contents| {
                pane.update(cx, |p, _| {
                    let view = p.view_mut();
                    if doc.manifest.resource_type == ResourceType::Bible {
                        view.current_location().and_then(|v| contents.at_verse(v))
                    } else {
                        let unit = view.top_unit()?;
                        contents.at_unit(&doc.units.get(unit)?.id)
                    }
                })
            });
            let Some(state) = self.contents.tabs.get_mut(&tab) else {
                continue;
            };
            state.contents = contents.clone();
            let current = located.unwrap_or(state.current);
            if current != state.current {
                state.current = current;
                if let (Some(line), Some(contents)) = (current, &contents) {
                    state.expanded.extend(contents.ancestors(line));
                    state.scroll_to = true;
                }
            }
            // Bring the highlighted line into view, only when it is out of view, so the list
            // does not jump while the line shows; among the matches while filtering.
            if std::mem::take(&mut state.scroll_to)
                && let Some(contents) = &contents
            {
                let text = state.filter.read(cx).value().to_string();
                let rows = if text.trim().is_empty() {
                    visible_rows(contents, &state.expanded)
                } else {
                    contents.filter(&text)
                };
                if let Some(i) = rows.iter().position(|&n| Some(n) == current) {
                    let shown = rows_in_view(&state.scroll);
                    let well_in = shown
                        .as_ref()
                        .is_some_and(|r| (r.start + 1..r.end.saturating_sub(1)).contains(&i));
                    if !well_in {
                        state.scroll.scroll_to_item(i, ScrollStrategy::Center);
                    }
                }
            }
        }
        // A build on a worker: look again next frame.
        if building && !self.contents.cache.hold {
            window.request_animation_frame();
        }
    }

    /// Tab `tab`'s Contents filter box, made with `window` and holding `value`: Enter in it
    /// opens the first match.
    fn contents_filter(
        tab: TabId,
        value: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(FILTER)
                .default_value(value)
        });
        cx.subscribe_in(&filter, window, move |s: &mut Self, state, event, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                // Enter opens the first match.
                let text = state.read(cx).value().to_string();
                let target = (s.contents.tabs.get(&tab))
                    .and_then(|c| c.contents.clone())
                    .and_then(|c| {
                        c.filter(&text)
                            .first()
                            .and_then(|&n| c.node(n).target.clone())
                    });
                if let Some(target) = target {
                    s.contents_go(tab, &target);
                }
            }
            cx.notify();
        })
        .detach();
        filter
    }

    /// Go where a Contents line points, as a user's jump in the Tab.
    fn contents_go(&mut self, tab: TabId, target: &ContentsTarget) {
        self.session.workspace.user_focused(tab);
        obs_engine::contents::go(&mut self.session.workspace, tab, target);
    }
}

/// The header's Contents button, at its left like a sidebar's: an outline icon that shows or
/// hides the pane, selected while the pane shows. Only a Resource Tab has one.
pub fn contents_button(
    shell: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
    cx: &App,
) -> Option<AnyElement> {
    let s = shell.upgrade()?;
    let t = s.read(cx).session().workspace.tab(tab)?;
    if !matches!(t.kind, TabKind::Resource(_)) {
        return None;
    }
    let on = t.contents;
    let ch = look.chrome;
    let shell = shell.clone();
    Some(
        components::icon_button_with_tip(
            ("contents", tab.0),
            Icon::Contents,
            CONTENTS,
            CONTENTS_TIP,
            look,
        )
        .selected(on)
        .when(on, |b| {
            b.bg(rgba(ch.selection)).border_color(rgba(ch.selection))
        })
        .on_click(move |_, _, cx| {
            let shell = shell.clone();
            cx.defer(move |cx| {
                if let Some(s) = shell.upgrade() {
                    s.update(cx, |s, cx| {
                        s.session_mut().workspace.user_focused(tab);
                        s.run_in(cx, "tab.contents", &json!({ "tab": tab.0 }));
                    });
                }
            });
        })
        .into_any_element(),
    )
}

/// A Resource Tab's `content` with its Contents pane beside it when the pane is open (the
/// egui Shell's `reading_body`): about a third of the Tab, within limits.
pub fn beside(
    content: AnyElement,
    shell: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let Some(s) = shell.upgrade() else {
        return content;
    };
    let open = (s.read(cx).session().workspace.tab(tab))
        .is_some_and(|t| t.contents && matches!(t.kind, TabKind::Resource(_)));
    if !open {
        return content;
    }
    let pane = contents_pane(&s, shell, tab, look, window, cx);
    div()
        .id(("reading-body", tab.0))
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_row()
        .child(pane)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(content),
        )
        .into_any_element()
}

/// The pane: the outline's lines (a filter box over them for a Lexicon or Dictionary), the
/// Current location's highlighted; or why there is none yet.
fn contents_pane(
    s: &Entity<Shell>,
    shell: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let ch = look.chrome;
    let frame = div()
        .id(("contents-pane", tab.0))
        .role(Role::Navigation)
        .aria_label(CONTENTS)
        .flex_none()
        .w(relative(share::SIDE_PANE))
        .min_w(px(look.pt(size::FIELD)))
        .max_w(px(look.pt(size::FIELD_WIDE)))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::XXS)))
        .px(px(look.pt(space::S)))
        .py(px(look.pt(space::XS)))
        .bg(rgba(ch.surface))
        .border_r_1()
        .border_color(rgba(ch.rule));
    let Some(state) = s.read(cx).contents.tabs.get(&tab) else {
        return frame.child(loading(look)).into_any_element();
    };
    let Some(contents) = state.contents.clone() else {
        return frame.child(loading(look)).into_any_element();
    };
    let filter = state.filter.clone();
    let expanded = state.expanded.clone();
    let current = state.current;
    let scroll = state.scroll.clone();
    if contents.is_empty() {
        let shell = shell.clone();
        let action =
            components::button(("contents-close", tab.0), CLOSE, look).on_click(move |_, _, cx| {
                let shell = shell.clone();
                cx.defer(move |cx| {
                    if let Some(s) = shell.upgrade() {
                        s.update(cx, |s, cx| {
                            s.run_in(cx, "tab.contents", &json!({ "tab": tab.0 }));
                        });
                    }
                });
            });
        return frame
            .child(components::empty_state(EMPTY, action, look))
            .into_any_element();
    }
    let mut frame = frame;
    let text = filter.read(cx).value().to_string();
    if contents.is_filterable() {
        frame = frame.child(div().w_full().child(components::text_field(
            ("contents-filter", tab.0),
            &filter,
            FILTER,
            look,
            window,
            cx,
        )));
    }
    let filtering = !text.trim().is_empty();
    let rows = if filtering {
        contents.filter(&text)
    } else {
        visible_rows(&contents, &expanded)
    };
    if filtering && rows.is_empty() {
        let field = filter.clone();
        let action = components::button(("contents-clear", tab.0), CLEAR, look).on_click(
            move |_, window, cx| {
                field.update(cx, |f, cx| f.set_value("", window, cx));
            },
        );
        return frame
            .child(components::empty_state(NO_MATCH, action, look))
            .into_any_element();
    }
    let look = look.clone();
    let shell = shell.clone();
    let rows = Arc::new(rows);
    let count = rows.len();
    let list = uniform_list(("contents-rows", tab.0), count, move |range, _, _| {
        range
            .filter_map(|i| rows.get(i).copied())
            .map(|n| {
                row(
                    &contents, n, filtering, &expanded, current, &shell, tab, &look,
                )
            })
            .collect()
    })
    .track_scroll(&scroll)
    .flex_1()
    .min_h(px(0.0));
    frame.child(list).into_any_element()
}

/// One line of the outline: its disclosure triangle when it has children (not while
/// filtering), then its label, highlighted when it is the Current location's.
#[allow(clippy::too_many_arguments)]
fn row(
    contents: &Contents,
    n: usize,
    filtering: bool,
    expanded: &BTreeSet<usize>,
    current: Option<usize>,
    shell: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
) -> AnyElement {
    let ch = look.chrome;
    let node = contents.node(n);
    let depth = if filtering { 0 } else { node.depth };
    let open = expanded.contains(&n);
    let parent = !node.children.is_empty();
    let selected = Some(n) == current;
    let label = SharedString::from(node.label.clone());
    let target = node.target.clone();
    let toggle = {
        let shell = shell.clone();
        move |cx: &mut App| {
            if let Some(s) = shell.upgrade() {
                s.update(cx, |s, cx| {
                    if let Some(state) = s.contents.tabs.get_mut(&tab)
                        && !state.expanded.remove(&n)
                    {
                        state.expanded.insert(n);
                    }
                    cx.notify();
                });
            }
        }
    };
    let indent = px(look.pt(INDENT));
    // The keyboard's ring, drawn inside the control so focus moves nothing.
    let ring = vec![BoxShadow {
        color: rgba(ch.lapis).into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(look.focus_width()),
        inset: true,
    }];
    let line_ring = ring.clone();
    let mut line = div()
        .id(("contents-row", n))
        .h(px(look.pt(size::ROW_COMPACT)))
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .pl(indent * depth as f32);
    if !filtering && parent {
        let toggle = toggle.clone();
        line = line.child(
            Button::new(("contents-toggle", n))
                .accessibility_label(SharedString::from(format!(
                    "{} {}",
                    if open { "Collapse" } else { "Expand" },
                    node.label
                )))
                .aria_expanded(open)
                .w(indent)
                .h_full()
                .flex_none()
                .rounded(px(look.pt(radius::S)))
                .cursor_pointer()
                .focus_visible(move |s| s.shadow(ring.clone()))
                .child(
                    if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    }
                    .element(look.pt(size::DISCLOSURE), rgba(ch.muted)),
                )
                .on_click(move |_, _, cx| toggle(cx)),
        );
    } else {
        line = line.child(div().w(indent).flex_none());
    }
    let shell = shell.clone();
    line.child(
        Button::new(("contents-line", n))
            .accessibility_label(label.clone())
            .selected(selected)
            .aria_selected(selected)
            .ml(px(look.pt(space::XXS)))
            .flex_1()
            .min_w(px(0.0))
            .h(px(look.pt(size::CONTROL_COMPACT)))
            .px(px(look.pt(space::XS)))
            .justify_start()
            .rounded(px(look.pt(radius::S)))
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .cursor_pointer()
            .when(selected, |d| d.bg(rgba(ch.selection)))
            .when(!selected, |d| d.hover(|s| s.bg(tokens::rgba(ch.hover))))
            .focus_visible(move |s| s.shadow(line_ring.clone()))
            .child(label)
            .on_click(move |_, _, cx| {
                let target = target.clone();
                if let Some(s) = shell.upgrade() {
                    s.update(cx, |s, cx| {
                        if parent
                            && !open
                            && let Some(state) = s.contents.tabs.get_mut(&tab)
                        {
                            state.expanded.insert(n);
                        }
                        if let Some(target) = target {
                            s.contents_go(tab, &target);
                        }
                        cx.notify();
                    });
                }
            }),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(resource: obs_model::Resource) -> Arc<ReadingDoc> {
        Arc::new(ReadingDoc::from_resource(resource))
    }

    /// A Contents whose build finishes after every pane of its Resource has closed is not
    /// kept: the build records the document it was asked for (the egui `ContentsCache`).
    #[test]
    fn a_contents_built_after_its_panes_closed_is_dropped() {
        let mut cache = ContentsCache::default();
        let bsb = doc(obs_engine::testing::bibles::bsb_john_1());
        assert!(cache.get(&bsb, false).is_none(), "building");
        let id = bsb.manifest.resource_id.clone();
        drop(bsb);
        // Another Resource's pane asks: the closed one's build runs and finishes.
        let other = doc(obs_engine::testing::bibles::kjv());
        for _ in 0..8 {
            cache.get(&other, false);
        }
        assert!(cache.get(&other, false).is_some());
        assert!(!cache.is_building());
        assert!(
            !cache.ready.contains_key(&id),
            "the closed Resource's is dropped"
        );
    }
}
