//! View → Theme editor, and Settings → Theme and Page tone (#224) on GPUI, the egui app's
//! `shell/theme_editor_window.rs`: the user's Custom theme.
//!
//! - **Start from** a built-in theme (Light, Dark, High contrast light or dark): the Custom
//!   theme becomes that theme's colours, with none changed (asked first when some are).
//! - Each colour role is a row: its colour (egui's colour button, opening egui's colour picker,
//!   [`crate::colour_picker`]), a hex field, and Reset when it differs from the base. Every
//!   change runs `theme.set_color`, which makes the Custom theme the app's Theme, so the whole
//!   window is the live preview; the preview picture shows it too, whatever the Theme. While
//!   the picker is dragged the colour shows without being saved, and is saved when let go.
//! - **Contrast**: [`contrast_shorts`] of the theme as it is now, each pair that does not read
//!   named with its ratio and what it needs (AAA when the base is High contrast).
//! - **Export…** and **Import…** write and read the theme as a small JSON file through GPUI's
//!   file dialogs (`theme.export`, `theme.import`).

use std::collections::HashMap;

use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, DispatchPhase, ElementId, Entity, FocusHandle, MouseButton, MouseUpEvent,
    Render, Role, ScrollHandle, SharedString, WeakEntity, Window, canvas, div, px,
};
use obs_engine::{CustomTheme, Rgb, Theme, ThemeRole};
use obs_reading::palette::{AAA_TEXT_CONTRAST, MARK_CONTRAST, TEXT_CONTRAST, contrast};
use serde_json::{Value, json};

use crate::Shell;
use crate::colour_picker::{self, ColourPicker, PicksColours};
use crate::components::{self, WithTip as _};
use crate::drafts::Draft;
use crate::highlight_styles::window_frame;
use crate::popups::{HasPopups, Popups};
use crate::theme::{Look, custom_chrome, role_color};
use crate::tokens::{self, Chrome, radius, rgba, size, space, stroke, text};

/// The window's title.
pub const TITLE: &str = "Theme editor";

/// What the window says first.
pub const INTRO: &str = "Start from a built-in theme and change its colours. Each change makes \
                         this your Theme at once, so the whole window shows it; warnings name \
                         colours that do not read.";

/// The preview picture's accessible name.
pub const PREVIEW: &str = "Preview of the Custom theme";

/// The colour roles the chrome draws text in.
const TEXT_ROLES: [ThemeRole; 5] = [
    ThemeRole::Ink,
    ThemeRole::Muted,
    ThemeRole::Lapis,
    ThemeRole::Verdigris,
    ThemeRole::Warn,
];

/// One pair of colours that does not reach WCAG.
#[derive(Debug, Clone, PartialEq)]
pub struct ChromeShort {
    pub what: String,
    pub on: &'static str,
    pub ratio: f32,
    pub needed: f32,
}

impl std::fmt::Display for ChromeShort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} on {}: {:.1}:1, needs {:.1}:1",
            self.what, self.on, self.ratio, self.needed
        )
    }
}

/// What text needs against what it is drawn on in `ch`: WCAG AA, AAA in High contrast.
pub fn text_contrast(ch: &Chrome) -> f32 {
    if ch.high_contrast {
        AAA_TEXT_CONTRAST
    } else {
        TEXT_CONTRAST
    }
}

/// The text colour for a label on a solid `fill` in `ch` (the egui `theme::text_on_in`).
pub fn text_on_in(ch: &Chrome, fill: Rgb) -> Rgb {
    let white = Rgb::new(255, 255, 255);
    let black = Rgb::new(0, 0, 0);
    let ink = tokens::LIGHT.ink;
    let best = if contrast(white, fill) >= contrast(ink, fill) {
        white
    } else {
        ink
    };
    if contrast(best, fill) < text_contrast(ch) && contrast(black, fill) > contrast(best, fill) {
        black
    } else {
        best
    }
}

/// Every pair of `ch`'s colours that does not reach WCAG (#182, #224), as the egui
/// `theme::contrast_shorts`: each text colour on each background it can sit on (AA, AAA in
/// High contrast), the star and the focus ring at 3:1, the text on each chip and badge, and in
/// High contrast the borders at 3:1 so controls show their edges without colour.
pub fn contrast_shorts(ch: &Chrome) -> Vec<ChromeShort> {
    let label = ThemeRole::label;
    let backgrounds = [
        ThemeRole::Shell,
        ThemeRole::Surface,
        ThemeRole::Field,
        ThemeRole::Hover,
        ThemeRole::Selection,
    ];
    let text = text_contrast(ch);
    let mut drawn: Vec<(String, Rgb, f32)> = TEXT_ROLES
        .into_iter()
        .map(|r| (label(r).to_string(), role_color(ch, r), text))
        .collect();
    drawn.push(("Star marks".to_string(), ch.gilt, MARK_CONTRAST));
    drawn.push(("Focus ring".to_string(), ch.lapis, MARK_CONTRAST));
    if ch.high_contrast {
        drawn.push((label(ThemeRole::Rule).to_string(), ch.rule, MARK_CONTRAST));
    }
    let mut out = Vec::new();
    for bg in backgrounds {
        for (what, fg, needed) in &drawn {
            let ratio = contrast(*fg, role_color(ch, bg));
            if ratio < *needed {
                out.push(ChromeShort {
                    what: what.clone(),
                    on: label(bg),
                    ratio,
                    needed: *needed,
                });
            }
        }
    }
    if ch.high_contrast {
        let ratio = contrast(ch.hover_rule, ch.hover);
        if ratio < MARK_CONTRAST {
            out.push(ChromeShort {
                what: label(ThemeRole::HoverRule).to_string(),
                on: label(ThemeRole::Hover),
                ratio,
                needed: MARK_CONTRAST,
            });
        }
    }
    // Chips and badges: their text is chosen for their fill.
    for fill in [
        ThemeRole::Lapis,
        ThemeRole::Verdigris,
        ThemeRole::Violet,
        ThemeRole::Gilt,
        ThemeRole::Unlinked,
    ] {
        let color = role_color(ch, fill);
        let ratio = contrast(text_on_in(ch, color), color);
        if ratio < text {
            out.push(ChromeShort {
                what: "Chip text".to_string(),
                on: label(fill),
                ratio,
                needed: text,
            });
        }
    }
    out
}

/// The Theme editor: an entity kept on the Shell while it is open.
pub struct ThemeEditor {
    shell: WeakEntity<Shell>,
    pub focus: FocusHandle,
    /// Each role's hex field.
    hex: HashMap<ThemeRole, Draft<Self>>,
    /// The built-in theme Start from was pressed for while colours are changed, until the
    /// user says to replace them or keep them.
    confirm_start: Option<Theme>,
    scroll: ScrollHandle,
    /// Text typed in a field the keyboard left, to apply after this frame's rows.
    left: Vec<(String, crate::drafts::Commit<Self>)>,
    /// The colour picker open beside a role's hex field (#504), by its role.
    popups: Popups<ThemeRole>,
    picker: ColourPicker,
}

impl HasPopups for ThemeEditor {
    type Popup = ThemeRole;
    fn popups(&mut self) -> &mut Popups<ThemeRole> {
        &mut self.popups
    }
}

impl PicksColours for ThemeEditor {
    fn picker(&mut self) -> &mut ColourPicker {
        &mut self.picker
    }

    fn picked(&mut self, c: Rgb, held: bool, cx: &mut Context<Self>) {
        let Some(role) = self.popups.open().copied() else {
            return;
        };
        if held && let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |s, _| s.settings_ui.theme_dragging = Some(role));
        }
        self.run(
            "theme.set_color",
            &json!({ "role": role.id(), "color": c.to_string(), "save": !held }),
            cx,
        );
    }

    /// egui's `save_dragged_color`, kept on the Shell (`Shell::save_dragged_color`).
    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |s, cx| s.save_dragged_color(cx));
        }
        cx.notify();
    }
}

impl ThemeEditor {
    pub fn new(shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        Self {
            shell,
            focus: cx.focus_handle(),
            hex: HashMap::new(),
            confirm_start: None,
            scroll: ScrollHandle::new(),
            left: Vec::new(),
            popups: Popups::default(),
            picker: ColourPicker::default(),
        }
    }

    fn run(&mut self, id: &str, params: &Value, cx: &mut Context<Self>) -> Option<Value> {
        let shell = self.shell.upgrade()?;
        let out = shell.update(cx, |s, cx| s.run_in(cx, id, params));
        cx.notify();
        out
    }

    /// Export the Custom theme to `path`, or import the theme at `path` and use it (the
    /// window's file dialogs answered), as the egui `theme_file_chosen`.
    pub fn theme_file_chosen(
        &mut self,
        export: bool,
        path: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        let path_text = path.to_string_lossy();
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        shell.update(cx, |s, cx| {
            if export {
                if s.run("theme.export", &json!({ "path": path_text }))
                    .is_some()
                {
                    s.show_message(
                        format!("Exported the Custom theme to {}", path.display()),
                        cx,
                    );
                }
            } else if s
                .run("theme.import", &json!({ "path": path_text }))
                .is_some()
            {
                s.show_message(format!("Imported the theme in {}", path.display()), cx);
            }
            cx.notify();
        });
    }

    /// Ask where to export the Custom theme, or which file to import: GPUI's file dialogs.
    fn file_dialog(&mut self, export: bool, cx: &mut Context<Self>) {
        let home = crate::search::export_folder(cfg!(windows), |k| std::env::var_os(k));
        let task = if export {
            let rx = cx.prompt_for_new_path(&home, Some("custom.theme.json"));
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(Some(path))) = rx.await {
                    let _ = this.update(cx, |w, cx| w.theme_file_chosen(true, &path, cx));
                }
            })
        } else {
            let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Import a theme".into()),
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(Some(paths))) = rx.await
                    && let Some(path) = paths.into_iter().next()
                {
                    let _ = this.update(cx, |w, cx| w.theme_file_chosen(false, &path, cx));
                }
            })
        };
        task.detach();
    }

    fn start_from(
        &mut self,
        custom: &CustomTheme,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(div().child("Start from").test_text("Start from"));
        let changed = !custom.colors.is_empty();
        let base = custom.base;
        for t in Theme::BUILT_IN {
            row = row.child(
                components::button(
                    ElementId::Name(format!("theme-start-{}", t.id()).into()),
                    t.label(),
                    look,
                )
                .accessibility_label(format!("Start from {}", t.label()))
                .selected(base == t)
                .when(base == t, |b| b.bg(rgba(look.chrome.selection)))
                .with_tip("The Custom theme becomes this theme's colours, none changed")
                .on_click(cx.listener(move |this, _, _, cx| {
                    // Changed colours are kept unless the user says to replace them; the base
                    // already chosen with none changed is left as it is.
                    if changed {
                        this.confirm_start = Some(t);
                        cx.notify();
                    } else if base != t {
                        this.run("theme.start_from", &json!({ "base": t.id() }), cx);
                    }
                })),
            );
        }
        let mut out = vec![row.into_any_element()];
        if let Some(t) = self.confirm_start {
            let n = custom.colors.len();
            let colours = if n == 1 { "colour" } else { "colours" };
            let ask = format!(
                "Start from {}? Your {n} changed {colours} will be lost.",
                t.label()
            );
            out.push(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(div().child(ask.clone()).test_text(ask))
                    .child(
                        components::button("theme-replace", "Replace", look).on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.confirm_start = None;
                                this.run("theme.start_from", &json!({ "base": t.id() }), cx);
                                window.focus(&this.focus, cx);
                            },
                        )),
                    )
                    .child(
                        components::button("theme-keep", "Keep my colours", look).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.confirm_start = None;
                                window.focus(&this.focus, cx);
                                cx.notify();
                            }),
                        ),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    fn roles(
        &mut self,
        custom: &CustomTheme,
        ch: &Chrome,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for (role, id, label) in ThemeRole::ALL {
            let now = role_color(ch, role);
            let stored = now.to_string();
            let draft = self.hex.entry(role).or_insert_with(|| {
                Draft::new(
                    "#rrggbb",
                    window,
                    cx,
                    move |this: &mut Self, typed, _, cx| {
                        let typed = typed.trim().to_string();
                        this.run(
                            "theme.set_color",
                            &json!({ "role": id, "color": typed }),
                            cx,
                        );
                    },
                )
            });
            self.left.extend(draft.show(&stored, window, cx));
            let state = draft.state.clone();
            let changed = custom.colors.contains_key(&role);
            let base = custom.base.label();
            out.push(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::M)))
                    .child(
                        div()
                            .w(px(look.pt(size::FIELD)))
                            .child(div().child(label).test_text(label)),
                    )
                    .child(colour_picker::colour_button(
                        self,
                        role,
                        ElementId::Name(format!("theme-colour-{id}").into()),
                        format!("{label} colour"),
                        now,
                        look,
                        window,
                        cx,
                    ))
                    .child(div().w(px(look.pt(size::FIELD_NARROW))).child(
                        components::text_field_filling(
                            ElementId::Name(format!("theme-hex-{id}").into()),
                            &state,
                            format!("{label} hex colour"),
                            look,
                            window,
                            cx,
                        ),
                    ))
                    .child(
                        crate::settings::link(
                            ElementId::Name(format!("theme-reset-{id}").into()),
                            "Reset",
                            changed,
                            look,
                        )
                        .accessibility_label(format!("Reset {label}"))
                        .with_tip(if changed {
                            format!("Back to {base}'s colour")
                        } else {
                            "The base theme's colour".to_string()
                        })
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.run("theme.set_color", &json!({ "role": id }), cx);
                                window.focus(&this.focus, cx);
                            },
                        )),
                    )
                    .into_any_element(),
            );
        }
        out
    }
}

/// The contrast warnings of the theme as it is now, or that every pair reads.
fn contrast_lines(ch: &Chrome, look: &Look) -> Vec<AnyElement> {
    let shorts = contrast_shorts(ch);
    let level = if ch.high_contrast { "AAA" } else { "AA" };
    let line = |t: String, color: Rgb| {
        div()
            .text_color(rgba(color))
            .child(div().child(t.clone()).test_text(t))
            .into_any_element()
    };
    if shorts.is_empty() {
        return vec![line(
            format!("Contrast: every text colour reads at WCAG {level} on every background."),
            look.chrome.muted,
        )];
    }
    let mut out = vec![line(
        format!(
            "Contrast warnings ({}): these do not reach WCAG {level}",
            shorts.len()
        ),
        look.chrome.warn,
    )];
    for s in shorts {
        out.push(line(format!("Low contrast: {s}"), look.chrome.ink));
    }
    out
}

/// A picture of the theme: a panel with text, secondary text, a link and a warning, a field,
/// a selected and a hovered row, the Link set chips and a focused button.
fn preview(ch: &Chrome, look: &Look) -> AnyElement {
    let line = |t: &'static str, c: Rgb, size: f32| {
        div()
            .text_color(rgba(c))
            .text_size(px(look.pt(size)))
            .child(t)
    };
    let row = |t: &'static str, bg: Rgb, border: Option<Rgb>| {
        div()
            .h(px(look.pt(size::ROW_COMPACT)))
            .px(px(look.pt(space::M)))
            .flex()
            .items_center()
            .rounded(px(look.pt(radius::S)))
            .bg(rgba(bg))
            .when_some(border, |d, b| {
                d.border(px(stroke::HAIR)).border_color(rgba(b))
            })
            .text_color(rgba(ch.ink))
            .child(t)
    };
    let mut chips = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(look.pt(space::XS)));
    for (letter, fill) in [
        ("A", ch.lapis),
        ("B", ch.verdigris),
        ("C", ch.violet),
        ("D", ch.gilt),
        ("–", ch.unlinked),
    ] {
        chips = chips.child(
            div()
                .size(px(look.pt(size::CHIP)))
                .rounded_full()
                .bg(rgba(fill))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(look.pt(text::LABEL)))
                .text_color(rgba(text_on_in(ch, fill)))
                .child(letter),
        );
    }
    let ring = if ch.high_contrast {
        stroke::HEAVY
    } else {
        stroke::THICK
    };
    chips = chips.child(
        div()
            .ml(px(look.pt(space::M)))
            .h(px(look.pt(size::CHIP)))
            .px(px(look.pt(space::M)))
            .flex()
            .items_center()
            .rounded(px(look.pt(radius::M)))
            .border(px(ring))
            .border_color(rgba(ch.lapis))
            .text_color(rgba(ch.ink))
            .child("Focused"),
    );
    div()
        .id("theme-preview")
        .role(Role::Image)
        .aria_label(SharedString::from(PREVIEW))
        .test_support()
        .flex()
        .flex_row()
        .gap(px(look.pt(space::M)))
        .p(px(look.pt(space::M)))
        .rounded(px(look.pt(radius::M)))
        .border(px(stroke::HAIR))
        .border_color(rgba(ch.rule))
        .bg(rgba(ch.shell))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(look.pt(space::XXS)))
                .p(px(look.pt(space::M)))
                .rounded(px(look.pt(radius::S)))
                .border(px(stroke::HAIR))
                .border_color(rgba(ch.rule))
                .bg(rgba(ch.surface))
                .child(line("Panel heading", ch.ink, text::SUBTITLE))
                .child(line("Text in a panel", ch.ink, text::BODY))
                .child(line("Secondary text", ch.muted, text::SMALL))
                .child(line("A link", ch.lapis, text::BODY).underline())
                .child(line("A warning", ch.warn, text::SMALL)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(look.pt(space::XS)))
                .child(row("Text in a field", ch.field, Some(ch.rule)))
                .child(row(
                    "A selected row",
                    ch.selection,
                    ch.high_contrast.then_some(ch.rule),
                ))
                .child(row("A hovered row", ch.hover, Some(ch.hover_rule)))
                .child(chips),
        )
        .into_any_element()
}

impl Render for ThemeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (custom, in_use) = {
            let s = shell.read(cx).session();
            (s.custom_theme.clone(), s.appearance.theme == Theme::Custom)
        };
        let ch = custom_chrome(&custom);
        if self.popups.open().is_none() {
            self.picker.closed();
        }
        let mut body: Vec<AnyElement> = vec![components::hint(INTRO, &look).into_any_element()];
        body.extend(self.start_from(&custom, &look, cx));
        if !in_use {
            let t = "Your Theme is not the Custom theme now.";
            body.push(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(
                        div()
                            .text_color(rgba(look.chrome.muted))
                            .child(div().child(t).test_text(t)),
                    )
                    .child(
                        components::button("theme-use", "Use the Custom theme", &look).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.run("view.theme", &json!({ "value": "custom" }), cx);
                            }),
                        ),
                    )
                    .into_any_element(),
            );
        }
        body.push(preview(&ch, &look));
        body.extend(contrast_lines(&ch, &look));
        body.extend(self.roles(&custom, &ch, &look, window, cx));
        for (text, commit) in std::mem::take(&mut self.left) {
            commit(self, text, window, cx);
        }
        body.push(
            div()
                .flex()
                .flex_row()
                .gap(px(look.pt(space::S)))
                .child(
                    components::button("theme-export", "Export…", &look)
                        .with_tip("Save the Custom theme as a JSON file")
                        .on_click(cx.listener(|this, _, _, cx| this.file_dialog(true, cx))),
                )
                .child(
                    components::button("theme-import", "Import…", &look)
                        .with_tip("Use a theme from a JSON file as your Custom theme")
                        .on_click(cx.listener(|this, _, _, cx| this.file_dialog(false, cx))),
                )
                .into_any_element(),
        );
        let max_h = window.viewport_size().height.as_f32() - look.pt(size::DIALOG_ROOM);
        window_frame(TITLE, &self.focus, &self.shell, &look, cx)
            .w(px(look.pt(size::DIALOG_WIDTH * 1.25)))
            .child(
                div()
                    .id("theme-scroll")
                    .track_scroll(&self.scroll)
                    .max_h(px(max_h.max(look.pt(size::LABEL_COLUMN_WIDE))))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(look.pt(space::S)))
                    .children(body),
            )
            .test_support()
            .track_focus(&self.focus)
            .into_any_element()
    }
}

impl Shell {
    /// egui's `save_dragged_color`: the colour of the role a picker was dragged in, saved once
    /// the pointer is let go.
    pub(crate) fn save_dragged_color(&mut self, cx: &mut Context<Self>) {
        let Some(role) = self.settings_ui.theme_dragging.take() else {
            return;
        };
        let color = (self.session().custom_theme.colors.get(&role)).map(Rgb::to_string);
        self.run_in(
            cx,
            "theme.set_color",
            &json!({ "role": role.id(), "color": color }),
        );
    }

    /// While a picker's colour is held unsaved: the pointer let go anywhere saves it, though
    /// the picker (and its own listeners) or the Theme editor itself closed meanwhile, as egui
    /// saves it at the first frame the pointer is up whether or not the editor is open.
    pub(crate) fn save_dragged_color_when_let_go(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.settings_ui.theme_dragging?;
        let shell = cx.weak_entity();
        let listener = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                        let _ = shell.update(cx, |s, cx| s.save_dragged_color(cx));
                    }
                });
            },
        );
        Some(listener.absolute().size_0().into_any_element())
    }
}

/// The open Theme editor, made with its first showing.
pub fn open(
    shell: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Entity<ThemeEditor> {
    let w = shell.settings_ui.theme_editor.get_or_insert_with(|| {
        let weak = cx.weak_entity();
        cx.new(|cx| ThemeEditor::new(weak, cx))
    });
    let (w, focus) = (w.clone(), w.read(cx).focus.clone());
    // Closed, it gives the keyboard back (#432).
    (shell.dialog_keyboard).opened(crate::theme_editor::TITLE, None, &focus, window, cx);
    window.focus(&focus, cx);
    w
}
