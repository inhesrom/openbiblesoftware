//! View → Highlight styles (#181, ADR 0012) on GPUI, the egui app's
//! `shell/highlight_styles_window.rs`: the user's own Highlight styles and palettes.
//!
//! - The palette row switches the active palette (the selection toolbar, right-click menu and
//!   Alt+1…9 follow it), makes, renames and deletes palettes, and exports or imports one as a
//!   small JSON file through the system's file dialogs.
//! - Each style of the active palette is a row: its swatch and key, name, look, colour (a hex
//!   field or a preset), ⏶ ⏷ to reorder, and Delete. Deleting a style that Highlights use asks
//!   which style they move to; Ctrl+Z brings both back.
//! - The chosen style's colour in each Page tone, shown on that tone's page with its contrast:
//!   derived unless adjusted, and an adjustment that fails WCAG AA (#21) is not saved.
//!
//! Every change is an engine command, so each is one undo step. The styles, palettes and how
//! many Highlights use each are read from the User database when the window opens and again
//! only when the engine's annotation revision moves.

use std::collections::HashMap;

use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, FocusHandle, Render, ScrollHandle, SharedString,
    WeakEntity, Window, div, px,
};
use obs_engine::{
    HighlightLook, HighlightPalette, HighlightStyle, Rgb, SELECTION_KEYS, STYLE_SLOTS,
    SelectionAction, Session, StyleAppearance, StyleTone, style_label,
};
use obs_reading::palette::{TonePalette, contrast};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::drafts::Draft;
use crate::icons::Icon;
use crate::menus::with_key;
use crate::popups::{self, HasPopups, Popups};
use crate::theme::Look;
use crate::tokens::{self, radius, rgba, size, space, stroke, text};

/// The window's title.
pub const TITLE: &str = "Highlight styles";

/// What the style rows' hint says.
pub const HINT: &str = "Alt+1…9 highlight with the first nine styles, in this order. A colour \
                        is adjusted for each page tone so text stays readable.";

/// A hex field's placeholder.
pub const HEX_HINT: &str = "#rrggbb";

/// Colours offered beside the hex field: the built-ins' and a few strong ones for lines,
/// boxes and text.
pub const PRESETS: [(&str, Rgb); 12] = tokens::HIGHLIGHT_PRESETS;

/// The styles, the palettes, the active one and how many Highlights use each style, as the
/// egui `StyleBook`.
#[derive(Debug, Clone, Default)]
pub struct StyleBook {
    /// Every style, by palette and then in order.
    pub all: Vec<HighlightStyle>,
    pub palettes: Vec<HighlightPalette>,
    /// The active palette's id.
    pub active: String,
    /// How many Highlights use each style.
    pub uses: HashMap<String, u64>,
}

impl StyleBook {
    pub fn load(session: &Session) -> Self {
        if session.user.is_none() {
            return Self::default();
        }
        Self {
            all: session.highlight_styles().unwrap_or_default(),
            palettes: session.highlight_palettes().unwrap_or_default(),
            active: session
                .active_highlight_palette()
                .map(|p| p.id)
                .unwrap_or_default(),
            uses: session.highlight_style_uses().unwrap_or_default(),
        }
    }

    /// The styles of palette `id`, in order.
    pub fn of_palette<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a HighlightStyle> {
        self.all.iter().filter(move |s| s.palette_id == id)
    }

    /// The active palette's styles, in order.
    pub fn active_styles(&self) -> Vec<&HighlightStyle> {
        self.of_palette(&self.active).collect()
    }

    pub fn get(&self, id: &str) -> Option<&HighlightStyle> {
        self.all.iter().find(|s| s.id == id)
    }

    /// What the UI calls style `id`: its name, or its place ("Style 3").
    pub fn label(&self, id: &str) -> String {
        self.get(id)
            .map_or_else(|| id.to_string(), |s| style_label(s, &self.all))
    }
}

/// The key of the active palette's style at place `i` (0 first), as the platform writes it.
fn slot_key(session: &Session, i: usize) -> String {
    if i >= STYLE_SLOTS {
        return String::new();
    }
    (SELECTION_KEYS.iter())
        .find(|k| k.action == SelectionAction::Highlight(i))
        .and_then(|k| session.shortcut(k.id))
        .map(crate::workspace::key_label)
        .unwrap_or_default()
}

/// "Edit → Undo (Ctrl+Z) brings back …", as the egui `undo_hint`.
pub fn undo_hint(session: &Session, brings: &str) -> String {
    match session.menu_path("edit.undo") {
        Some(path) => with_key(session, &format!("{path} {brings}"), "edit.undo"),
        None => format!("{} {brings}", with_key(session, "Undo", "edit.undo")),
    }
}

/// A style's colour as typed for a tone, checked against that tone's AA rules.
pub fn adjust(palette: &TonePalette, style: &HighlightStyle, typed: &str) -> Result<Rgb, String> {
    let c: Rgb = typed.parse()?;
    palette
        .check(style.appearance.look, c)
        .map_err(|short| format!("does not meet WCAG AA here ({short}); not saved"))?;
    Ok(c)
}

/// "7.2:1 meets AA" for the contrast that decides whether a colour passes in a tone.
pub fn contrast_text(palette: &TonePalette, look: HighlightLook, color: Rgb) -> String {
    let ratio = match look {
        HighlightLook::Background => palette
            .inks()
            .iter()
            .map(|(_, ink)| contrast(*ink, color))
            .fold(f32::MAX, f32::min),
        HighlightLook::TextColor => palette
            .overlays()
            .iter()
            .map(|(_, bg)| contrast(color, *bg))
            .fold(f32::MAX, f32::min),
        HighlightLook::Underline | HighlightLook::Box => contrast(color, palette.page),
    };
    // Text is held to AAA in High contrast (#224); a line or box to 3:1 in every theme.
    let text = matches!(look, HighlightLook::Background | HighlightLook::TextColor);
    let level = if palette.high_contrast && text {
        "AAA"
    } else {
        "AA"
    };
    let ok = if palette.check(look, color).is_ok() {
        "meets"
    } else {
        "below"
    };
    format!("{ratio:.1}:1 {ok} {level}")
}

/// A style's look drawn in a small box on `palette`'s page: a fill, a line, a box or a letter.
pub fn swatch(
    a: &StyleAppearance,
    palette: &TonePalette,
    (w, h): (f32, f32),
    look: &Look,
) -> gpui_kit::Div {
    let paint = palette.paint(a);
    let page = rgba(palette.page);
    let color = rgba(paint.color);
    let inset = h * 0.2;
    let base = div()
        .w(px(w))
        .h(px(h))
        .rounded(px(look.pt(radius::S)))
        .border(px(stroke::HAIR))
        .border_color(rgba(look.chrome.rule))
        .flex()
        .items_center()
        .justify_center();
    match paint.look {
        HighlightLook::Background => base.bg(color),
        HighlightLook::Underline => base.bg(page).child(
            div()
                .absolute()
                .bottom(px(inset))
                .left(px(inset))
                .right(px(inset))
                .h(px(stroke::THICK))
                .bg(color),
        ),
        HighlightLook::Box => base.bg(page).child(
            div()
                .w(px(w - 2.0 * inset))
                .h(px(h - 2.0 * inset))
                .rounded(px(look.pt(radius::XS)))
                .border(px(stroke::THICK))
                .border_color(color),
        ),
        HighlightLook::TextColor => base
            .bg(page)
            .text_color(color)
            .text_size(px(h * 0.7))
            .child("A"),
    }
    .relative()
}

/// "Rom 8:28" marked as the style marks text on `palette`'s page.
fn sample(a: &StyleAppearance, palette: &TonePalette, look: &Look) -> gpui_kit::Div {
    let paint = palette.paint(a);
    let color = rgba(paint.color);
    let words = div()
        .px(px(look.pt(space::XXS)))
        .text_color(rgba(if paint.look == HighlightLook::TextColor {
            paint.color
        } else {
            palette.ink
        }))
        .child("Rom 8:28");
    let words = match paint.look {
        HighlightLook::Background => words.bg(color).rounded(px(look.pt(radius::XS))),
        HighlightLook::Box => words
            .border(px(stroke::MEDIUM))
            .border_color(color)
            .rounded(px(look.pt(radius::XS))),
        HighlightLook::Underline => words.border_b(px(stroke::MEDIUM)).border_color(color),
        HighlightLook::TextColor => words,
    };
    div()
        .w(px(look.pt(size::FIELD_NARROW)))
        .h(px(look.pt(size::CONTROL)))
        .rounded(px(look.pt(radius::S)))
        .border(px(stroke::HAIR))
        .border_color(rgba(look.chrome.rule))
        .bg(rgba(palette.page))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(look.pt(text::BODY)))
        .child(words)
}

/// The window's drop-downs.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Popup {
    Palette,
    Look(String),
    Presets(String),
    Replacement,
}

/// A deletion waiting for its replacement.
#[derive(Debug, Clone)]
struct Deleting {
    id: String,
    palette: bool,
    uses: u64,
    replacement: String,
}

/// The Highlight styles window: an entity kept on the Shell while it is open.
pub struct StylesWindow {
    shell: WeakEntity<Shell>,
    pub focus: FocusHandle,
    book: StyleBook,
    revision: Option<u64>,
    /// The style whose tone colours are shown.
    chosen: Option<String>,
    names: HashMap<String, Draft<Self>>,
    colors: HashMap<String, Draft<Self>>,
    tones: HashMap<(String, StyleTone), Draft<Self>>,
    /// A palette name being typed: for a new palette (`None`) or a rename.
    palette_name: Option<(Option<String>, Draft<Self>)>,
    /// Text typed in a field the keyboard left, to apply after this frame's rows.
    left: Vec<(String, crate::drafts::Commit<Self>)>,
    deleting: Option<Deleting>,
    /// The last thing refused (a contrast failure, a bad colour).
    error: Option<String>,
    popups: Popups<Popup>,
    scroll: ScrollHandle,
}

impl HasPopups for StylesWindow {
    type Popup = Popup;
    fn popups(&mut self) -> &mut Popups<Popup> {
        &mut self.popups
    }
}

impl StylesWindow {
    pub fn new(shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        Self {
            shell,
            focus: cx.focus_handle(),
            book: StyleBook::default(),
            revision: None,
            chosen: None,
            names: HashMap::new(),
            colors: HashMap::new(),
            tones: HashMap::new(),
            palette_name: None,
            deleting: None,
            error: None,
            popups: Popups::default(),
            scroll: ScrollHandle::new(),
            left: Vec::new(),
        }
    }

    /// The last thing refused, shown in the window.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Run `id` on the Shell; its result, or `None` (the toast says why).
    fn run(&mut self, id: &str, params: &Value, cx: &mut Context<Self>) -> Option<Value> {
        self.error = None;
        let shell = self.shell.upgrade()?;
        let out = shell.update(cx, |s, cx| s.run_in(cx, id, params));
        cx.notify();
        out
    }

    fn edit(&mut self, id: &str, params: Value, cx: &mut Context<Self>) {
        let mut p = params;
        p["id"] = json!(id);
        self.run("highlight_style.edit", &p, cx);
    }

    /// The book as of the engine's annotation revision now.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let s = shell.read(cx).session();
        let revision = s.annotations_revision();
        if self.revision != Some(revision) {
            self.revision = Some(revision);
            self.book = StyleBook::load(s);
        }
    }

    /// Start deleting a style or palette: at once when no Highlight uses it, else ask where
    /// its Highlights go.
    fn ask_delete(&mut self, id: String, palette: bool, cx: &mut Context<Self>) {
        let book = &self.book;
        let ids: Vec<String> = if palette {
            book.of_palette(&id).map(|s| s.id.clone()).collect()
        } else {
            vec![id.clone()]
        };
        let uses: u64 = ids.iter().filter_map(|s| book.uses.get(s)).sum();
        let cmd = if palette {
            "highlight_palette.delete"
        } else {
            "highlight_style.delete"
        };
        if uses == 0 {
            self.run(cmd, &json!({ "id": id }), cx);
            return;
        }
        let replacement = book
            .all
            .iter()
            .find(|s| !ids.contains(&s.id))
            .map(|s| s.id.clone())
            .unwrap_or_default();
        self.deleting = Some(Deleting {
            id,
            palette,
            uses,
            replacement,
        });
        cx.notify();
    }

    /// Export palette `export` to `path`, or import the palette at `path` (the window's file
    /// dialogs answered), as the egui `palette_file_chosen`.
    pub fn palette_file_chosen(
        &mut self,
        export: Option<String>,
        path: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        let path_text = path.to_string_lossy();
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        shell.update(cx, |s, cx| {
            match export {
                Some(id) => {
                    if s.run(
                        "highlight_palette.export",
                        &json!({ "id": id, "path": path_text }),
                    )
                    .is_some()
                    {
                        s.show_message(format!("Exported the palette to {}", path.display()), cx);
                    }
                }
                None => {
                    if let Some(out) =
                        s.run("highlight_palette.import", &json!({ "path": path_text }))
                    {
                        let name = out["palette"]["name"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string();
                        if let Some(id) = out["id"].as_str() {
                            s.run("highlight_palette.activate", &json!({ "id": id }));
                        }
                        s.show_message(format!("Imported the palette “{name}”"), cx);
                    }
                }
            }
            cx.notify();
        });
    }

    /// Ask where to save the active palette, or which file to import: GPUI's file dialogs.
    fn file_dialog(&mut self, export: Option<String>, cx: &mut Context<Self>) {
        let name = export.as_ref().map(|id| {
            let name = (self.book.palettes.iter())
                .find(|p| p.id == *id)
                .map_or("palette", |p| p.name.as_str())
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '-' })
                .collect::<String>();
            format!("{name}.highlights.json")
        });
        let home = crate::search::export_folder(cfg!(windows), |k| std::env::var_os(k));
        let answer = match &name {
            Some(name) => {
                let rx = cx.prompt_for_new_path(&home, Some(name));
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(path))) = rx.await {
                        let _ = this.update(cx, |w, cx| w.palette_file_chosen(export, &path, cx));
                    }
                })
            }
            None => {
                let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Import Highlight palette".into()),
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = rx.await
                        && let Some(path) = paths.into_iter().next()
                    {
                        let _ = this.update(cx, |w, cx| w.palette_file_chosen(None, &path, cx));
                    }
                })
            }
        };
        answer.detach();
    }

    fn palette_row(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let current = (self.book.palettes.iter())
            .find(|p| p.id == self.book.active)
            .map_or_else(String::new, |p| p.name.clone());
        let palettes = self.book.palettes.clone();
        let active = self.book.active.clone();
        let opener = components::button("styles-palette", current.clone(), look)
            .accessibility_label(format!("Palette: {current}"));
        let chooser = popups::with_popup(
            self,
            Popup::Palette,
            opener,
            move |this, look, _, cx| {
                let n = palettes.len();
                let mut m = components::menu("Palettes", look);
                for (i, p) in palettes.iter().enumerate() {
                    let id = p.id.clone();
                    let chosen = p.id == active;
                    m = m.child(
                        popups::item(
                            this,
                            i,
                            n,
                            ElementId::Name(format!("styles-palette-{}", p.id).into()),
                            p.name.clone(),
                            chosen,
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                popups::close(this, window, cx);
                                if !chosen {
                                    this.run(
                                        "highlight_palette.activate",
                                        &json!({ "id": id }),
                                        cx,
                                    );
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
        let several = self.book.palettes.len() > 1;
        let active = self.book.active.clone();
        let (a1, a2) = (active.clone(), active.clone());
        let row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(div().child("Palette").test_text("Palette"))
            .child(chooser)
            .child(
                components::button("styles-new-palette", "New palette…", look).on_click(
                    cx.listener(|this, _, window, cx| {
                        let draft = this.palette_draft(window, cx);
                        this.palette_name = Some((None, draft));
                        cx.notify();
                    }),
                ),
            )
            .child(
                components::button("styles-rename-palette", "Rename…", look).on_click(cx.listener(
                    move |this, _, window, cx| {
                        let draft = this.palette_draft(window, cx);
                        let name = (this.book.palettes.iter())
                            .find(|p| p.id == a1)
                            .map_or_else(String::new, |p| p.name.clone());
                        draft
                            .state
                            .update(cx, |s, cx| s.set_value(name, window, cx));
                        this.palette_name = Some((Some(a1.clone()), draft));
                        cx.notify();
                    },
                )),
            )
            .child(
                components::button("styles-delete-palette", "Delete palette…", look)
                    .disabled(!several)
                    .when(!several, |b| {
                        b.opacity(0.4)
                            .with_tip("The last palette cannot be deleted")
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ask_delete(a2.clone(), true, cx);
                    })),
            )
            .child(
                components::button("styles-export", "Export…", look).on_click(
                    cx.listener(move |this, _, _, cx| this.file_dialog(Some(active.clone()), cx)),
                ),
            )
            .child(
                components::button("styles-import", "Import…", look)
                    .on_click(cx.listener(|this, _, _, cx| this.file_dialog(None, cx))),
            );
        let mut out = vec![row.into_any_element()];
        if let Some((renaming, draft)) = &self.palette_name {
            let label = if renaming.is_some() {
                "New name"
            } else {
                "Name of the new palette"
            };
            out.push(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(div().child(label).test_text(label))
                    .child(components::text_field(
                        "styles-palette-name",
                        &draft.state,
                        "Palette name",
                        look,
                        window,
                        cx,
                    ))
                    .child(
                        components::button("styles-palette-ok", "OK", look)
                            .on_click(cx.listener(|this, _, _, cx| this.name_palette(cx))),
                    )
                    .child(
                        components::button("styles-palette-cancel", "Cancel", look).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.palette_name = None;
                                cx.notify();
                            }),
                        ),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    /// The palette-name field, its keyboard in it; Enter names the palette.
    fn palette_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Draft<Self> {
        let draft = Draft::new("", window, cx, |this: &mut Self, _, _, cx| {
            this.name_palette(cx);
        });
        draft.state.update(cx, |s, cx| s.focus(window, cx));
        draft
    }

    /// OK on the palette name: rename the active palette, or make one and make it active.
    fn name_palette(&mut self, cx: &mut Context<Self>) {
        let Some((renaming, draft)) = self.palette_name.take() else {
            return;
        };
        let name = draft.text(cx);
        match renaming {
            Some(id) => {
                self.run(
                    "highlight_palette.rename",
                    &json!({ "id": id, "name": name }),
                    cx,
                );
            }
            None => {
                if let Some(out) =
                    self.run("highlight_palette.create", &json!({ "name": name }), cx)
                    && let Some(id) = out["id"].as_str()
                {
                    self.run("highlight_palette.activate", &json!({ "id": id }), cx);
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn style_rows(
        &mut self,
        session_keys: &[String],
        palette: &TonePalette,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let styles: Vec<HighlightStyle> = self.book.active_styles().into_iter().cloned().collect();
        let n = styles.len();
        let mut out = vec![components::hint(HINT, look).into_any_element()];
        if styles.is_empty() {
            out.push(
                div()
                    .child("This palette has no styles yet.")
                    .test_text("This palette has no styles yet.")
                    .into_any_element(),
            );
        }
        for (i, style) in styles.iter().enumerate() {
            let label = self.book.label(&style.id);
            let sid = style.id.clone();
            let chosen = self.chosen.as_deref() == Some(style.id.as_str());
            let swatch_button =
                gpui_kit::base::Button::new(ElementId::Name(format!("styles-swatch-{sid}").into()))
                    .accessibility_label(format!("Show {label} in each page tone"))
                    .rounded(px(look.pt(radius::S)))
                    .border(px(look.focus_width()))
                    .border_color(if chosen {
                        gpui_kit::Hsla::from(rgba(look.chrome.lapis))
                    } else {
                        gpui_kit::transparent_black()
                    })
                    .focus_visible({
                        let ring = rgba(look.chrome.lapis);
                        move |s| s.border_color(ring)
                    })
                    .child(swatch(
                        &style.appearance,
                        palette,
                        (look.pt(size::CONTROL), look.pt(size::CONTROL_COMPACT)),
                        look,
                    ))
                    .with_tip("Show its colour in each page tone")
                    .on_click(cx.listener({
                        let sid = sid.clone();
                        move |this, _, _, cx| {
                            this.chosen = Some(sid.clone());
                            cx.notify();
                        }
                    }));
            let key = session_keys.get(i).cloned().unwrap_or_default();
            // The name field.
            let name_field = {
                let sid2 = sid.clone();
                let stored = style.name.clone();
                let draft = self.names.entry(sid.clone()).or_insert_with(|| {
                    Draft::new(&label, window, cx, move |this: &mut Self, name, _, cx| {
                        let now = this.book.get(&sid2).map(|s| s.name.clone());
                        if now.as_deref() != Some(name.as_str()) {
                            this.edit(&sid2, json!({ "name": name }), cx);
                        }
                    })
                });
                self.left.extend(draft.show(&stored, window, cx));
                let state = draft.state.clone();
                div()
                    .w(px(look.pt(size::FIELD_NARROW)))
                    .child(components::text_field_filling(
                        ElementId::Name(format!("styles-name-{sid}").into()),
                        &state,
                        format!("Name of {label}"),
                        look,
                        window,
                        cx,
                    ))
            };
            // The look.
            let look_now = style.appearance.look;
            let look_opener = components::button(
                ElementId::Name(format!("styles-look-{sid}").into()),
                look_now.label(),
                look,
            )
            .accessibility_label(format!("Look of {label}"))
            .w(px(look.pt(size::FIELD_NARROW)));
            let look_sid = sid.clone();
            let looks = popups::with_popup(
                self,
                Popup::Look(sid.clone()),
                look_opener,
                move |this, look, _, cx| {
                    let mut m = components::menu("Looks", look);
                    let all = HighlightLook::ALL;
                    for (j, l) in all.into_iter().enumerate() {
                        let sid = look_sid.clone();
                        m = m.child(
                            popups::item(
                                this,
                                j,
                                all.len(),
                                ElementId::Name(format!("styles-look-{sid}-{}", l.id()).into()),
                                l.label(),
                                l == look_now,
                                look,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    popups::close(this, window, cx);
                                    if l != look_now {
                                        this.edit(&sid, json!({ "look": l.id() }), cx);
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
            // The colour: its hex field and presets.
            let color_field = {
                let sid2 = sid.clone();
                let stored = style.appearance.color.to_string();
                let draft = self.colors.entry(sid.clone()).or_insert_with(|| {
                    Draft::new(
                        HEX_HINT,
                        window,
                        cx,
                        move |this: &mut Self, typed, _, cx| match typed.trim().parse::<Rgb>() {
                            Ok(c) => {
                                let now = this.book.get(&sid2).map(|s| s.appearance.color);
                                if now != Some(c) {
                                    this.edit(&sid2, json!({ "color": c.to_string() }), cx);
                                }
                            }
                            Err(e) => {
                                this.error = Some(e);
                                cx.notify();
                            }
                        },
                    )
                });
                self.left.extend(draft.show(&stored, window, cx));
                let state = draft.state.clone();
                div()
                    .w(px(look.pt(size::FIELD_NARROW)))
                    .child(components::text_field_filling(
                        ElementId::Name(format!("styles-colour-{sid}").into()),
                        &state,
                        format!("Colour of {label}"),
                        look,
                        window,
                        cx,
                    ))
            };
            let presets_opener = components::icon_button_with_tip(
                ElementId::Name(format!("styles-presets-{sid}").into()),
                Icon::ChevronDown,
                format!("Preset colours for {label}"),
                "Preset colours",
                look,
            );
            let preset_sid = sid.clone();
            let presets = popups::with_popup(
                self,
                Popup::Presets(sid.clone()),
                presets_opener,
                move |this, look, _, cx| {
                    let mut m = components::menu("Preset colours", look);
                    for (j, (name, c)) in PRESETS.into_iter().enumerate() {
                        let sid = preset_sid.clone();
                        m = m.child(
                            popups::item(
                                this,
                                j,
                                PRESETS.len(),
                                ElementId::Name(format!("styles-preset-{sid}-{name}").into()),
                                name,
                                false,
                                look,
                                cx,
                            )
                            .child(
                                div()
                                    .size(px(look.pt(size::ICON_SMALL)))
                                    .rounded(px(look.pt(radius::XS)))
                                    .bg(rgba(c)),
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    popups::close(this, window, cx);
                                    this.edit(&sid, json!({ "color": c.to_string() }), cx);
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
            let (up_sid, down_sid) = (sid.clone(), sid.clone());
            let uses = self.book.uses.get(&style.id).copied().unwrap_or(0);
            let del_sid = sid.clone();
            out.push(
                div()
                    .id(ElementId::Name(format!("styles-row-{sid}").into()))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(look.pt(space::XS)))
                    .child(swatch_button)
                    .child(
                        div()
                            .w(px(look.pt(size::LABEL_COLUMN)))
                            .text_color(rgba(look.chrome.muted))
                            .text_size(px(look.pt(text::SMALL)))
                            .child(div().child(key.clone()).test_text(key)),
                    )
                    .child(name_field)
                    .child(looks)
                    .child(color_field)
                    .child(presets)
                    .child(
                        components::icon_button_with_tip(
                            ElementId::Name(format!("styles-up-{sid}").into()),
                            Icon::MoveUp,
                            format!("Move {label} up"),
                            "Move up",
                            look,
                        )
                        .disabled(i == 0)
                        .when(i == 0, |b| b.opacity(0.4))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run(
                                "highlight_style.move",
                                &json!({ "id": up_sid, "position": i.saturating_sub(1) }),
                                cx,
                            );
                        })),
                    )
                    .child(
                        components::icon_button_with_tip(
                            ElementId::Name(format!("styles-down-{sid}").into()),
                            Icon::MoveDown,
                            format!("Move {label} down"),
                            "Move down",
                            look,
                        )
                        .disabled(i + 1 >= n)
                        .when(i + 1 >= n, |b| b.opacity(0.4))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run(
                                "highlight_style.move",
                                &json!({ "id": down_sid, "position": i + 1 }),
                                cx,
                            );
                        })),
                    )
                    .child(
                        components::button(
                            ElementId::Name(format!("styles-delete-{sid}").into()),
                            "Delete…",
                            look,
                        )
                        .accessibility_label(format!("Delete {label}"))
                        .with_tip(format!("{uses} Highlight(s) use it"))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.ask_delete(del_sid.clone(), false, cx);
                                window.focus(&this.focus, cx);
                            },
                        )),
                    )
                    .into_any_element(),
            );
        }
        let active = self.book.active.clone();
        out.push(
            div()
                .flex()
                .child(
                    components::button("styles-new", "+ New style", look).on_click(cx.listener(
                        move |this, _, _, cx| {
                            let color = PRESETS[n % PRESETS.len()].1;
                            if let Some(out) = this.run(
                                "highlight_style.create",
                                &json!({ "palette": active, "color": color.to_string() }),
                                cx,
                            ) {
                                this.chosen = out["id"].as_str().map(String::from);
                            }
                        },
                    )),
                )
                .into_any_element(),
        );
        out
    }

    /// The question a deletion of a used style or palette asks: where its Highlights go.
    fn deleting_card(
        &mut self,
        hint: &str,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let d = self.deleting.clone()?;
        let book = self.book.clone();
        let leaving: Vec<String> = if d.palette {
            book.of_palette(&d.id).map(|s| s.id.clone()).collect()
        } else {
            vec![d.id.clone()]
        };
        let what = if d.palette {
            (book.palettes.iter())
                .find(|p| p.id == d.id)
                .map_or_else(String::new, |p| format!("the palette “{}”", p.name))
        } else {
            format!("“{}”", book.label(&d.id))
        };
        let question = format!("{} Highlight(s) use {what}. Move them to:", d.uses);
        let opener = components::button("styles-replacement", book.label(&d.replacement), look)
            .accessibility_label("Move the Highlights to");
        let choices: Vec<(String, String)> = (book.palettes.iter())
            .flat_map(|p| {
                book.of_palette(&p.id)
                    .filter(|s| !leaving.contains(&s.id))
                    .map(|s| (s.id.clone(), format!("{} ({})", book.label(&s.id), p.name)))
                    .collect::<Vec<_>>()
            })
            .collect();
        let replacement = d.replacement.clone();
        let chooser = popups::with_popup(
            self,
            Popup::Replacement,
            opener,
            move |this, look, _, cx| {
                let n = choices.len();
                let mut m = components::menu("Styles", look);
                for (j, (id, label)) in choices.iter().enumerate() {
                    let id = id.clone();
                    let chosen = id == replacement;
                    m = m.child(
                        popups::item(
                            this,
                            j,
                            n,
                            ElementId::Name(format!("styles-replace-{id}").into()),
                            label.clone(),
                            chosen,
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                popups::close(this, window, cx);
                                if let Some(d) = this.deleting.as_mut() {
                                    d.replacement = id.clone();
                                }
                                cx.notify();
                            },
                        )),
                    );
                }
                m.max_h(px(look.pt(size::LIST_TALL))).overflow_y_scroll()
            },
            look,
            window,
            cx,
        );
        let cmd = if d.palette {
            "highlight_palette.delete"
        } else {
            "highlight_style.delete"
        };
        let (id, rep) = (d.id.clone(), d.replacement.clone());
        Some(
            components::card(look)
                .child(div().child(question.clone()).test_text(question))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(look.pt(space::S)))
                        .child(chooser)
                        .child(
                            components::button("styles-delete-move", "Delete and move", look)
                                .disabled(rep.is_empty())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.deleting = None;
                                    this.run(cmd, &json!({ "id": id, "replacement": rep }), cx);
                                    window.focus(&this.focus, cx);
                                })),
                        )
                        .child(
                            components::button("styles-delete-cancel", "Cancel", look).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.deleting = None;
                                    window.focus(&this.focus, cx);
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .child(components::hint(format!("{hint}."), look))
                .into_any_element(),
        )
    }

    /// The chosen style in each Page tone: a sample on the tone's page, whether its colour
    /// there is derived or adjusted, its contrast, and a field to adjust it.
    fn tones(
        &mut self,
        high_contrast: bool,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let active: Vec<HighlightStyle> = self.book.active_styles().into_iter().cloned().collect();
        let Some(style) = (self.chosen.as_deref())
            .and_then(|id| active.iter().find(|s| s.id == id))
            .or(active.first())
            .cloned()
        else {
            return Vec::new();
        };
        let label = self.book.label(&style.id);
        let heading = format!("{label} in each page tone");
        let mut out = vec![
            div()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .child(heading.clone())
                .test_text(heading)
                .into_any_element(),
        ];
        for tone in StyleTone::ALL {
            // What the page draws in this tone (derived to AAA in High contrast, #224); a
            // typed adjustment is checked at AA, as it is stored for every theme.
            let palette = TonePalette::for_style_tone(tone, high_contrast);
            let stored_in = TonePalette::for_style_tone(tone, false);
            let paint = palette.paint(&style.appearance);
            let adjusted = tone.adjusted(&style.appearance);
            let state = match adjusted {
                Some(c) if palette.check(style.appearance.look, c).is_ok() => "adjusted",
                Some(_) => "adjusted colour too faint: derived",
                None => "derived",
            };
            let ratio = contrast_text(&palette, style.appearance.look, paint.color);
            let line = format!("{} · {state} · {ratio}", paint.color);
            let key = (style.id.clone(), tone);
            let stored = adjusted.map(|c| c.to_string()).unwrap_or_default();
            let sid = style.id.clone();
            let style2 = style.clone();
            let label2 = label.clone();
            let draft = self.tones.entry(key).or_insert_with(|| {
                Draft::new(
                    HEX_HINT,
                    window,
                    cx,
                    move |this: &mut Self, typed, _, cx| {
                        let typed = typed.trim().to_string();
                        let now = this
                            .book
                            .get(&sid)
                            .cloned()
                            .unwrap_or_else(|| style2.clone());
                        let adjusted = tone.adjusted(&now.appearance);
                        if typed.is_empty() {
                            if adjusted.is_some() {
                                this.edit(&sid, json!({ tone.id(): "" }), cx);
                            }
                            return;
                        }
                        match adjust(&stored_in, &now, &typed) {
                            Ok(c) if Some(c) != adjusted => {
                                this.edit(&sid, json!({ tone.id(): c.to_string() }), cx);
                            }
                            Ok(_) => {}
                            Err(e) => {
                                this.error = Some(format!("{label2} in {}: {e}", tone.label()));
                                cx.notify();
                            }
                        }
                    },
                )
            });
            self.left.extend(draft.show(&stored, window, cx));
            let state_entity = draft.state.clone();
            let derive_sid = style.id.clone();
            let derive_key = (style.id.clone(), tone);
            out.push(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(
                        div()
                            .w(px(look.pt(size::LABEL_COLUMN)))
                            .child(div().child(tone.label()).test_text(tone.label())),
                    )
                    .child(sample(&style.appearance, &palette, look))
                    .child(
                        div()
                            .text_size(px(look.pt(text::SMALL)))
                            .child(div().child(line.clone()).test_text(line)),
                    )
                    .child(div().w(px(look.pt(size::FIELD_NARROW))).child(
                        components::text_field_filling(
                            ElementId::Name(
                                format!("styles-tone-{}-{}", style.id, tone.id()).into(),
                            ),
                            &state_entity,
                            format!("{} colour of {label}", tone.label()),
                            look,
                            window,
                            cx,
                        ),
                    ))
                    .child(
                        components::button(
                            ElementId::Name(
                                format!("styles-derive-{}-{}", style.id, tone.id()).into(),
                            ),
                            "Derive",
                            look,
                        )
                        .accessibility_label(format!(
                            "Derive the {} colour of {label}",
                            tone.label()
                        ))
                        .disabled(adjusted.is_none())
                        .when(adjusted.is_none(), |b| b.opacity(0.4))
                        .with_tip("Go back to the colour derived for this tone")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.tones.remove(&derive_key);
                            this.edit(&derive_sid, json!({ tone.id(): "" }), cx);
                        })),
                    )
                    .into_any_element(),
            );
        }
        out
    }
}

impl Render for StylesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        self.refresh(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (keys, hint, tone) = {
            let s = shell.read(cx).session();
            let keys: Vec<String> = (0..STYLE_SLOTS).map(|i| slot_key(s, i)).collect();
            let hint = undo_hint(s, "brings back the style and its Highlights");
            let tone = s.appearance.page_tone.resolve(look.chrome.dark);
            (keys, hint, tone)
        };
        let high_contrast = look.chrome.high_contrast;
        let palette = TonePalette::for_theme(tone, high_contrast);
        let mut body: Vec<AnyElement> = self.palette_row(&look, window, cx);
        body.push(rule(&look));
        body.extend(self.style_rows(&keys, &palette, &look, window, cx));
        body.extend(self.deleting_card(&hint, &look, window, cx));
        body.push(rule(&look));
        body.extend(self.tones(high_contrast, &look, window, cx));
        // What was typed in a field the keyboard left (its Blur not seen).
        for (text, commit) in std::mem::take(&mut self.left) {
            commit(self, text, window, cx);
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
            .w(px(look.pt(size::DIALOG_WIDTH * 1.5)))
            .child(
                div()
                    .id("styles-scroll")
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

/// A rule between the window's parts.
fn rule(look: &Look) -> AnyElement {
    div()
        .h(px(stroke::HAIR))
        .bg(rgba(look.chrome.rule))
        .into_any_element()
}

/// An appearance window's frame (#396): the dialog in the current Look, named by its title,
/// with its Close button; Esc in it closes it. It does not block the window under it, as the
/// egui windows do not.
pub fn window_frame<V: 'static>(
    title: &'static str,
    focus: &FocusHandle,
    shell: &WeakEntity<Shell>,
    look: &Look,
    cx: &mut Context<V>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let close_label: SharedString = format!("Close {title}").into();
    let (s1, s2) = (shell.clone(), shell.clone());
    let _ = focus;
    components::dialog(title, look)
        .occlude()
        .relative()
        .on_key_down(
            cx.listener(move |_, e: &gpui_kit::KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && !e.keystroke.modifiers.modified() {
                    close_window(&s1, title, window, cx);
                    cx.stop_propagation();
                }
            }),
        )
        .child(
            div()
                .absolute()
                .top(px(look.pt(space::M)))
                .right(px(look.pt(space::M)))
                .child(
                    components::icon_button(
                        ElementId::Name(format!("close-{title}").into()),
                        Icon::Close,
                        close_label,
                        look,
                    )
                    .on_click(move |_, window, cx| close_window(&s2, title, window, cx)),
                ),
        )
}

/// Close the appearance window named `title`, after the event (the window is in use).
fn close_window(shell: &WeakEntity<Shell>, title: &'static str, window: &mut Window, cx: &mut App) {
    let shell = shell.clone();
    window.defer(cx, move |window, cx| {
        if let Some(shell) = shell.upgrade() {
            shell.update(cx, |s, cx| {
                s.close_appearance_window(title, window, cx);
            });
        }
    });
}

/// The open Highlight styles window, made with its first showing.
pub fn open(
    shell: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Entity<StylesWindow> {
    let w = shell.settings_ui.styles.get_or_insert_with(|| {
        let weak = cx.weak_entity();
        cx.new(|cx| StylesWindow::new(weak, cx))
    });
    let focus = w.read(cx).focus.clone();
    window.focus(&focus, cx);
    w.clone()
}
