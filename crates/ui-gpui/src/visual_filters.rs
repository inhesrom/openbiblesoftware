//! View → Visual filters (#211) on GPUI, the egui app's `shell/visual_filters_window.rs`: the
//! user's Visual filters, each a Search query (and/or text the Resource marks) with the style
//! its matches are painted in.
//!
//! - Each filter is a row: its swatch, name, what it finds, whether it is on in all Tabs, and
//!   Edit and Delete. **New filter…** opens an empty form.
//! - The form: name, query (the Search Tool's grammar), marked text (Words of Christ, Divine
//!   names), the Passages it is limited to, look and colour (a hex field or a preset), and
//!   "On in all Tabs". Save runs `filter.save`; an error stays under the form until the next
//!   try.
//!
//! The Tab header's Filters menu, which switches each filter for one Tab, comes with the
//! reading pane's Visual filters (#382).

use gpui_kit::base::input::InputState;
use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, ElementId, Entity, FocusHandle, Render, ScrollHandle, WeakEntity, Window,
    div, px,
};
use obs_engine::{HighlightLook, MarkedText, Rgb, StyleAppearance, VisualFilter};
use obs_reading::palette::TonePalette;
use serde_json::{Value, json};

use crate::Shell;
use crate::annotate::swatch;
use crate::components::{self, WithTip as _};
use crate::highlight_styles::window_frame;
use crate::popups::{self, HasPopups, Popups};
use crate::theme::Look;
use crate::tokens::{self, rgba, size, space, stroke};

/// The window's title.
pub const TITLE: &str = "Visual filters";

/// What the window says first.
pub const INTRO: &str = "Colour the words that match a search as you read. Switch a filter on \
                         or off in a Tab with its header's Filters menu.";

/// Colours the form offers beside its hex field.
pub const PRESETS: [(&str, Rgb); 8] = tokens::FILTER_PRESETS;

/// What a filter finds, in a few words: its query and marked text, and its Passages.
pub fn finds(f: &VisualFilter) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !f.query.trim().is_empty() {
        parts.push(f.query.trim().to_string());
    }
    if let Some(m) = f.marked {
        parts.push(format!("text marked as {}", m.label()));
    }
    let mut out = parts.join(" or ");
    if !f.scope.trim().is_empty() {
        out.push_str(&format!(" · in {}", f.scope.trim()));
    }
    out
}

/// A refused command's reason, without the command's name.
fn command_message(e: &obs_engine::CommandError) -> String {
    match e {
        obs_engine::CommandError::Failed { message, .. } => message.clone(),
        other => other.to_string(),
    }
}

/// The filter being made or edited: its fields and choices.
struct Form {
    /// The filter edited; none: a new one.
    id: Option<String>,
    name: Entity<InputState>,
    query: Entity<InputState>,
    scope: Entity<InputState>,
    color: Entity<InputState>,
    marked: Option<MarkedText>,
    look: HighlightLook,
    all_tabs: bool,
}

/// The window's drop-downs.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Popup {
    Marked,
    Look,
}

/// The Visual filters window: an entity kept on the Shell while it is open.
pub struct FiltersWindow {
    shell: WeakEntity<Shell>,
    pub focus: FocusHandle,
    form: Option<Form>,
    /// Why the last Save or Delete was refused.
    error: Option<String>,
    popups: Popups<Popup>,
    scroll: ScrollHandle,
}

impl HasPopups for FiltersWindow {
    type Popup = Popup;
    fn popups(&mut self) -> &mut Popups<Popup> {
        &mut self.popups
    }
}

impl FiltersWindow {
    pub fn new(shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        Self {
            shell,
            focus: cx.focus_handle(),
            form: None,
            error: None,
            popups: Popups::default(),
            scroll: ScrollHandle::new(),
        }
    }

    /// Why the last Save or Delete was refused.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether the form is open.
    pub fn editing(&self) -> bool {
        self.form.is_some()
    }

    /// Open the form for `f`, or for a new filter.
    fn edit(&mut self, f: Option<&VisualFilter>, window: &mut Window, cx: &mut Context<Self>) {
        let field = |hint: &str, value: String, window: &mut Window, cx: &mut Context<Self>| {
            let hint = hint.to_string();
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(hint);
                s.set_value(value, window, cx);
                s
            })
        };
        let (name, query, scope, color) = match f {
            Some(f) => (
                f.name.clone(),
                f.query.clone(),
                f.scope.clone(),
                f.color.to_string(),
            ),
            None => (
                String::new(),
                String::new(),
                String::new(),
                tokens::FILTER_DEFAULT.to_string(),
            ),
        };
        let form = Form {
            id: f.map(|f| f.id.clone()),
            name: field("Imperatives in Romans 12", name, window, cx),
            query: field(
                "@imperative · strong:G26 · \"love one another\"",
                query,
                window,
                cx,
            ),
            scope: field("Whole Bible", scope, window, cx),
            color: field("", color, window, cx),
            marked: f.and_then(|f| f.marked),
            look: f.map_or(HighlightLook::Background, |f| f.look),
            all_tabs: f.is_some_and(|f| f.all_tabs),
        };
        form.name.update(cx, |s, cx| s.focus(window, cx));
        self.form = Some(form);
        self.error = None;
        cx.notify();
    }

    /// Run `cmd`; its refusal, if any, shows in the window.
    fn run(&mut self, cmd: &str, params: &Value, cx: &mut Context<Self>) -> bool {
        let Some(shell) = self.shell.upgrade() else {
            return false;
        };
        let out = shell.update(cx, |s, cx| {
            let out = s.session_mut().run(cmd, params);
            cx.notify();
            out
        });
        match out {
            Ok(_) => {
                self.error = None;
                cx.notify();
                true
            }
            Err(e) => {
                self.error = Some(command_message(&e));
                cx.notify();
                false
            }
        }
    }

    /// Save: `filter.save` with the form; it closes once saved, the keyboard back in the
    /// window.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.form else {
            return;
        };
        let text = |s: &Entity<InputState>| s.read(cx).value().to_string();
        let mut p = json!({
            "name": text(&form.name),
            "query": text(&form.query),
            "marked": form.marked.map_or("none", MarkedText::id),
            "scope": text(&form.scope),
            "look": form.look.id(),
            "color": text(&form.color),
            "all_tabs": form.all_tabs,
        });
        if let Some(id) = &form.id {
            p["id"] = json!(id);
        }
        if self.run("filter.save", &p, cx) {
            self.form = None;
            window.focus(&self.focus, cx);
        }
    }

    fn rows(
        &mut self,
        filters: &[VisualFilter],
        palette: &TonePalette,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if filters.is_empty() {
            let t = "You have no Visual filters.";
            return vec![div().child(t).test_text(t).into_any_element()];
        }
        let mut out = Vec::new();
        for f in filters {
            let what = finds(f);
            let (id1, id2) = (f.id.clone(), f.id.clone());
            let edited = f.clone();
            out.push(
                div()
                    .id(ElementId::Name(format!("filter-row-{}", f.id).into()))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::M)))
                    .child(swatch(
                        &f.appearance(),
                        palette,
                        (look.pt(size::CONTROL), look.pt(size::CONTROL_COMPACT)),
                        look,
                    ))
                    .child(
                        div()
                            .id(ElementId::Name(format!("filter-what-{}", f.id).into()))
                            .flex_1()
                            .min_w(px(0.0))
                            .max_w(px(look.pt(size::COLUMN)))
                            .flex()
                            .flex_col()
                            .child(div().child(f.name.clone()).test_text(f.name.clone()))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_color(rgba(look.chrome.muted))
                                    .text_size(px(look.pt(crate::tokens::text::SMALL)))
                                    .child(div().child(what.clone()).test_text(what.clone())),
                            )
                            .tooltip(move |_, cx| components::tip_view(what.clone(), cx)),
                    )
                    .child(
                        components::toggle(
                            ElementId::Name(format!("filter-all-{}", f.id).into()),
                            f.all_tabs,
                            "All Tabs",
                            look,
                            {
                                let this = cx.weak_entity();
                                move |on, _, _, cx| {
                                    let _ = this.update(cx, |w, cx| {
                                        w.run(
                                            "filter.save",
                                            &json!({ "id": id1, "all_tabs": on }),
                                            cx,
                                        );
                                    });
                                }
                            },
                        )
                        .accessibility_label(format!("{} on in all Tabs", f.name))
                        .tooltip(|_, cx| {
                            components::tip_view(
                                "On in every Tab, unless a Tab switches it off",
                                cx,
                            )
                        }),
                    )
                    .child(
                        components::button(
                            ElementId::Name(format!("filter-edit-{}", f.id).into()),
                            "Edit…",
                            look,
                        )
                        .accessibility_label(format!("Edit {}", f.name))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.edit(Some(&edited), window, cx);
                            },
                        )),
                    )
                    .child(
                        components::button(
                            ElementId::Name(format!("filter-delete-{}", f.id).into()),
                            "Delete",
                            look,
                        )
                        .accessibility_label(format!("Delete {}", f.name))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.run("filter.delete", &json!({ "id": id2 }), cx);
                                window.focus(&this.focus, cx);
                            },
                        )),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    #[allow(clippy::too_many_lines)]
    fn form(
        &mut self,
        palette: &TonePalette,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let form = self.form.as_ref()?;
        let (name, query, scope, color) = (
            form.name.clone(),
            form.query.clone(),
            form.scope.clone(),
            form.color.clone(),
        );
        let (marked, look_now, all_tabs, editing) =
            (form.marked, form.look, form.all_tabs, form.id.is_some());
        let label = |t: &'static str| {
            div()
                .w(px(look.pt(size::LABEL_COLUMN_WIDE)))
                .child(div().child(t).test_text(t))
        };
        let line = || {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::M)))
        };
        let marked_opener = components::button(
            "filter-marked",
            marked.map_or("Nothing else", MarkedText::label),
            look,
        )
        .accessibility_label("Also colour marked text")
        .with_tip("Text the Resource itself marks, coloured whatever the query")
        .w(px(look.pt(size::FIELD)));
        let marked_menu = popups::with_popup(
            self,
            Popup::Marked,
            marked_opener,
            move |this, look, _, cx| {
                let choices: Vec<Option<MarkedText>> = std::iter::once(None)
                    .chain(MarkedText::ALL.into_iter().map(Some))
                    .collect();
                let n = choices.len();
                let mut m = components::menu("Also colour", look);
                for (i, c) in choices.into_iter().enumerate() {
                    m = m.child(
                        popups::item(
                            this,
                            i,
                            n,
                            ElementId::Name(
                                format!("filter-marked-{}", c.map_or("none", MarkedText::id))
                                    .into(),
                            ),
                            c.map_or("Nothing else", MarkedText::label),
                            c == marked,
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                popups::close(this, window, cx);
                                if let Some(f) = this.form.as_mut() {
                                    f.marked = c;
                                }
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
        let look_opener = components::button("filter-look", look_now.label(), look)
            .accessibility_label("Filter look")
            .w(px(look.pt(size::FIELD_NARROW)));
        let look_menu = popups::with_popup(
            self,
            Popup::Look,
            look_opener,
            move |this, look, _, cx| {
                let all = HighlightLook::ALL;
                let mut m = components::menu("Looks", look);
                for (i, l) in all.into_iter().enumerate() {
                    m = m.child(
                        popups::item(
                            this,
                            i,
                            all.len(),
                            ElementId::Name(format!("filter-look-{}", l.id()).into()),
                            l.label(),
                            l == look_now,
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                popups::close(this, window, cx);
                                if let Some(f) = this.form.as_mut() {
                                    f.look = l;
                                }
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
        let mut presets = line().gap(px(look.pt(space::XS)));
        for (preset, rgb) in PRESETS {
            let shown = StyleAppearance::new(look_now, rgb);
            let color = color.clone();
            presets = presets.child(
                gpui_kit::base::Button::new(ElementId::Name(
                    format!("filter-preset-{preset}").into(),
                ))
                .accessibility_label(format!("Colour {preset}"))
                .rounded(px(look.pt(crate::tokens::radius::S)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .focus_visible({
                    let ring = rgba(look.chrome.lapis);
                    move |s| s.border_color(ring)
                })
                .child(swatch(
                    &shown,
                    palette,
                    (look.pt(size::ICON_LARGE), look.pt(size::ICON_LARGE)),
                    look,
                ))
                .with_tip(preset)
                .on_click(move |_, window, cx| {
                    color.update(cx, |s, cx| s.set_value(rgb.to_string(), window, cx));
                }),
            );
        }
        let heading = if editing { "Edit filter" } else { "New filter" };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(look.pt(space::S)))
                .child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(div().child(heading).test_text(heading)),
                )
                .child(line().child(label("Name")).child(components::text_field(
                    "filter-name",
                    &name,
                    "Filter name",
                    look,
                    window,
                    cx,
                )))
                .child(
                    line()
                        .child(label("Search query"))
                        .child(components::text_field(
                            "filter-query",
                            &query,
                            "Filter search query",
                            look,
                            window,
                            cx,
                        )),
                )
                .child(line().child(label("Also colour")).child(marked_menu))
                .child(
                    line()
                        .child(label("Passages"))
                        .child(components::text_field(
                            "filter-scope",
                            &scope,
                            "Filter Passages",
                            look,
                            window,
                            cx,
                        )),
                )
                .child(line().child(label("Look")).child(look_menu))
                .child(
                    line()
                        .child(label("Colour"))
                        .child(div().w(px(look.pt(size::FIELD_NARROW))).child(
                            components::text_field_filling(
                                "filter-colour",
                                &color,
                                "Filter colour",
                                look,
                                window,
                                cx,
                            ),
                        ))
                        .child(presets),
                )
                .child(
                    line().child(label("")).child(
                        components::toggle("filter-all-tabs", all_tabs, "On in all Tabs", look, {
                            let this = cx.weak_entity();
                            move |on, _, _, cx| {
                                let _ = this.update(cx, |w, cx| {
                                    if let Some(f) = w.form.as_mut() {
                                        f.all_tabs = on;
                                    }
                                    cx.notify();
                                });
                            }
                        })
                        .tooltip(|_, cx| {
                            components::tip_view(
                                "Otherwise it shows in the Tabs whose Filters menu switches it on",
                                cx,
                            )
                        }),
                    ),
                )
                .child(
                    line()
                        .child(
                            components::primary_button("filter-save", "Save", look)
                                .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                        )
                        .child(
                            components::button("filter-cancel", "Cancel", look).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.form = None;
                                    this.error = None;
                                    window.focus(&this.focus, cx);
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl Render for FiltersWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (filters, tone) = {
            let s = shell.read(cx).session();
            (
                s.visual_filters().to_vec(),
                s.appearance.page_tone.resolve(look.chrome.dark),
            )
        };
        let palette = TonePalette::for_theme(tone, look.chrome.high_contrast);
        let mut body: Vec<AnyElement> = vec![components::hint(INTRO, &look).into_any_element()];
        body.extend(self.rows(&filters, &palette, &look, cx));
        body.push(
            div()
                .flex()
                .child(
                    components::button("filter-new", "New filter…", &look)
                        .on_click(cx.listener(|this, _, window, cx| this.edit(None, window, cx))),
                )
                .into_any_element(),
        );
        if let Some(form) = self.form(&palette, &look, window, cx) {
            body.push(
                div()
                    .h(px(stroke::HAIR))
                    .bg(rgba(look.chrome.rule))
                    .into_any_element(),
            );
            body.push(form);
        }
        if let Some(e) = self.error.clone() {
            body.push(
                div()
                    .text_color(rgba(look.chrome.warn))
                    .child(div().child(e.clone()).test_text(e))
                    .into_any_element(),
            );
        }
        let max_h = window.viewport_size().height.as_f32() - look.pt(size::DIALOG_ROOM);
        window_frame(TITLE, &self.focus, &self.shell, &look, cx)
            .w(px(look.pt(size::DIALOG_WIDTH * 1.25)))
            .child(
                div()
                    .id("filters-scroll")
                    .track_scroll(&self.scroll)
                    .max_h(px(max_h.max(look.pt(size::LABEL_COLUMN_WIDE))))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(look.pt(space::M)))
                    .children(body),
            )
            .test_support()
            .track_focus(&self.focus)
            .into_any_element()
    }
}

/// The open Visual filters window, made with its first showing.
pub fn open(
    shell: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Entity<FiltersWindow> {
    let w = shell.settings_ui.filters.get_or_insert_with(|| {
        let weak = cx.weak_entity();
        cx.new(|cx| FiltersWindow::new(weak, cx))
    });
    let (w, focus) = (w.clone(), w.read(cx).focus.clone());
    // Closed, it gives the keyboard back (#432).
    (shell.dialog_keyboard).opened(crate::visual_filters::TITLE, None, &focus, window, cx);
    window.focus(&focus, cx);
    w
}
