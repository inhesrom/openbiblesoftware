//! Edit → Copy verses… (#154) on GPUI: the egui app's `shell/copy_window.rs`. A Passage list
//! from one or more Bibles, laid out by the Copy verses options or a Copy preset, previewed
//! (each line laid out by the layout workers and painted with `paint_glyph`, ADR 0004), then
//! copied as plain text, rich text (HTML with its plain-text form, through a
//! [`RichClipboard`]) or Markdown, or printed / saved as PDF (`export.rs`).
//!
//! The window is the main window's, as egui's: centred, over the Workspace without blocking
//! it; Esc in it, or its ×, closes it (with the keyboard in a Panel too, as the appearance
//! windows', #396). What it copies is made again only when its choices, the options or a
//! chosen Bible change (an update or a removal while it is open copies the library as it is).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClipboardItem, Context, ElementId, Entity, FocusHandle, KeyDownEvent, Render, Role,
    ScrollHandle, SharedString, WeakEntity, Window, anchored, deferred, div, point, px,
};
use obs_engine::copy_verses::OPTION_CHOICES;
use obs_engine::{
    CopiedBible, CopiedText, CopyFormat, CopyOptions, ReferencePlacement, TabKind, VerseLayout,
    html_document,
};
use obs_layout::{ColorRole, LaidBlock};
use obs_model::ResourceType;
use obs_reading::{ReadingDoc, SnippetCache};
use obs_scripture::{Passage, RefStyle, Standard, format_passage, parse_reference};
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::reading::{SnippetElement, palette_for, role_color};
use crate::tokens::{rgba, scale, share, size, space, stroke};

/// The window's title.
pub const TITLE: &str = "Copy verses";

/// A clipboard that takes HTML with its plain-text form (a copy of the egui crate's trait:
/// on `master` it is only in `obs-ui-egui`). The desktop app supplies the system clipboard
/// ([`Shell::set_rich_clipboard`]); without one, rich text is copied as plain text.
pub trait RichClipboard: Send + Sync {
    /// Put `html` on the clipboard as rich text, with `plain` for pastes that take text only.
    fn copy_html(&self, html: &str, plain: &str) -> Result<(), String>;
}

/// What a copy was made from: made again when any of it changes, including a chosen Bible
/// being updated or removed while the window is open.
#[derive(Debug, Clone, PartialEq)]
struct Made {
    passages: String,
    bibles: Vec<String>,
    /// Each chosen Bible's revision, content hash and file, `None` when not in the library.
    editions: Vec<Option<(u32, String, std::path::PathBuf)>>,
    options: CopyOptions,
}

/// One line of the preview, drawn by the text pipeline: Hebrew lines read right to left.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewLine {
    pub text: String,
    /// Byte ranges drawn in the verse-number colour (rich text's verse numbers).
    pub numbers: Vec<Range<usize>>,
    /// The line's first strong character reads right to left.
    pub rtl: bool,
}

/// The Copy verses window's choices, kept while the app runs (the egui `CopyUi`).
#[derive(Default)]
pub struct CopyUi {
    /// The Bible reference typed (Standard versification).
    pub passages: String,
    /// The Bibles chosen, as resource ids, in the order picked.
    pub bibles: Vec<String>,
    /// The preview's format.
    pub preview: CopyFormat,
    made: Option<(Made, Result<Arc<CopiedText>, String>)>,
    /// The chosen Bibles no open Tab reads, read once each until removed or replaced.
    docs: HashMap<String, Arc<ReadingDoc>>,
    pub(crate) window: Option<Entity<CopyWindow>>,
    pub(crate) rich_clipboard: Option<Arc<dyn RichClipboard>>,
}

impl CopyUi {
    /// The Bible `id` is gone from the library: it is no longer chosen.
    pub(crate) fn removed(&mut self, id: &str) {
        self.bibles.retain(|b| b != id);
        self.docs.remove(id);
        self.made = None;
    }

    /// The Bible `id` was updated: copy its new text.
    pub(crate) fn replaced(&mut self, id: &str) {
        self.docs.remove(id);
        if self.bibles.iter().any(|b| b == id) {
            self.made = None;
        }
    }
}

/// One button's action.
#[derive(Debug, Clone)]
enum Act {
    Option(&'static str, &'static str),
    Preset(&'static str, String),
    Copy(CopyFormat),
    Print,
}

impl Shell {
    /// The Copy verses window's choices.
    pub fn copy_ui(&self) -> &CopyUi {
        &self.copy_ui
    }

    /// The Copy verses window, while it is open.
    pub fn copy_window(&self) -> Option<&Entity<CopyWindow>> {
        self.copy_ui.window.as_ref()
    }

    /// Where rich text (HTML with its plain-text form) is copied: the system clipboard the
    /// desktop app supplies, or a test's.
    pub fn set_rich_clipboard(&mut self, clipboard: Arc<dyn RichClipboard>) {
        self.copy_ui.rich_clipboard = Some(clipboard);
    }

    /// Open Copy verses with `passages` and `bibles` when given; otherwise at the Current
    /// location of the most recently used Bible Tab, with that Bible chosen when none is.
    pub(crate) fn open_copy_verses(
        &mut self,
        passages: Option<String>,
        bibles: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_ui.made = None;
        if !bibles.is_empty() {
            self.copy_ui.bibles = bibles;
        }
        let given = passages.is_some();
        if let Some(passages) = passages {
            self.copy_ui.passages = passages;
        }
        let library = &self.session.library;
        let is_bible = |id: &str| {
            library
                .get(id)
                .is_some_and(|e| e.manifest.resource_type == ResourceType::Bible)
        };
        let recent = self
            .session
            .workspace
            .most_recent(|t| matches!(&t.kind, TabKind::Resource(id) if is_bible(id)))
            .and_then(|t| self.session.workspace.tab(t));
        let mut bible = None;
        if let Some(t) = recent
            && let TabKind::Resource(id) = &t.kind
        {
            bible = Some(id.clone());
            if !given && let Some(native) = t.history.current() {
                let standard = match &t.verse_map {
                    Some(map) => map.to_standard(native).map(|p| p.start()),
                    None => Some(native),
                };
                if let Some(v) = standard {
                    self.copy_ui.passages =
                        format_passage(Passage::verse(v), &Standard, RefStyle::Short);
                }
            }
        }
        self.copy_ui.bibles.retain(|id| is_bible(id));
        if self.copy_ui.bibles.is_empty() {
            let first = bible.or_else(|| {
                library
                    .preferred(ResourceType::Bible)
                    .map(|e| e.manifest.resource_id.clone())
            });
            self.copy_ui.bibles.extend(first);
        }
        let passages = self.copy_ui.passages.clone();
        match &self.copy_ui.window {
            Some(w) => {
                w.update(cx, |w, cx| w.set_passages(&passages, window, cx));
            }
            None => {
                let shell = cx.weak_entity();
                let w = cx.new(|cx| CopyWindow::new(shell, &passages, window, cx));
                self.copy_ui.window = Some(w);
            }
        }
        cx.notify();
    }

    /// Bible `id`'s document: an open pane's (of this revision), else read once and kept.
    fn copy_doc(&mut self, id: &str, cx: &gpui_kit::App) -> Result<Arc<ReadingDoc>, String> {
        let hash = self
            .session
            .library
            .get(id)
            .map(|e| e.manifest.content_hash.clone());
        let open = self.panes.values().find_map(|p| match p {
            crate::workspace::ResourcePane::Reading(pane) => {
                let doc = &pane.read(cx).view().doc;
                (doc.manifest.resource_id == id
                    && Some(&doc.manifest.content_hash) == hash.as_ref())
                .then(|| Arc::clone(doc))
            }
            crate::workspace::ResourcePane::Failed { .. } => None,
        });
        if let Some(doc) = open {
            return Ok(doc);
        }
        if let Some(doc) = self.copy_ui.docs.get(id) {
            return Ok(Arc::clone(doc));
        }
        let (doc, _) = crate::reading::open_doc(&self.session, id)?;
        self.copy_ui.docs.insert(id.to_string(), Arc::clone(&doc));
        Ok(doc)
    }

    /// The copy for the window's choices, made again only when they change.
    fn copied(&mut self, cx: &gpui_kit::App) -> Result<Arc<CopiedText>, String> {
        let library = &self.session.library;
        let editions = (self.copy_ui.bibles.iter())
            .map(|id| {
                library.get(id).map(|e| {
                    let m = &e.manifest;
                    (m.revision, m.content_hash.clone(), e.path.clone())
                })
            })
            .collect();
        let made = Made {
            passages: self.copy_ui.passages.clone(),
            bibles: self.copy_ui.bibles.clone(),
            editions,
            options: self.session.copy_verses.options,
        };
        if let Some((from, result)) = &self.copy_ui.made
            && *from == made
        {
            return result.clone();
        }
        let result = self.make_copy(&made, cx);
        self.copy_ui.made = Some((made, result.clone()));
        result
    }

    fn make_copy(&mut self, made: &Made, cx: &gpui_kit::App) -> Result<Arc<CopiedText>, String> {
        if made.passages.trim().is_empty() {
            return Err("Type the Passages to copy, such as Jn 3:16-18; Rom 5:8".into());
        }
        let list = parse_reference(&made.passages, &Standard, None).map_err(|e| e.to_string())?;
        if made.bibles.is_empty() {
            return Err("Choose at least one Bible".into());
        }
        let mut docs: Vec<Arc<ReadingDoc>> = Vec::new();
        for id in &made.bibles {
            docs.push(self.copy_doc(id, cx)?);
        }
        let bibles: Vec<&dyn CopiedBible> = docs
            .iter()
            .map(|d| d.as_ref() as &dyn CopiedBible)
            .collect();
        let copied = obs_engine::copy_verses(&list, &bibles, made.options);
        if copied.blocks.is_empty() {
            return Err("None of these Passages is in the chosen Bibles".into());
        }
        Ok(Arc::new(copied))
    }

    fn copy_act(&mut self, act: Act, cx: &mut Context<Self>) {
        match act {
            Act::Option(name, value) => {
                self.run_toasting("copy.option", &json!({ "name": name, "value": value }), cx);
            }
            Act::Preset(command, name) => {
                if self
                    .run_toasting(command, &json!({ "name": name }), cx)
                    .is_some()
                    && command == "copy.preset_save"
                    && let Some(w) = self.copy_ui.window.clone()
                {
                    w.update(cx, |w, cx| w.clear_preset_name(cx));
                }
            }
            Act::Copy(format) => {
                if let Ok(copied) = self.copied(cx) {
                    self.copy_to_clipboard(&copied, format, cx);
                }
            }
            Act::Print => {
                if let Ok(copied) = self.copied(cx) {
                    let title = self.copy_ui.passages.trim().to_string();
                    let page = html_document(&title, &copied.html(), true);
                    self.open_print_page(&title, &page, cx);
                }
            }
        }
        cx.notify();
    }

    fn copy_to_clipboard(
        &mut self,
        copied: &CopiedText,
        format: CopyFormat,
        cx: &mut Context<Self>,
    ) {
        let plain = copied.plain_text();
        let text = |cx: &mut Context<Self>, t: String| {
            cx.write_to_clipboard(ClipboardItem::new_string(t));
        };
        match format {
            CopyFormat::RichText => match self.copy_ui.rich_clipboard.clone() {
                Some(clipboard) => match clipboard.copy_html(&copied.html(), &plain) {
                    Ok(()) => self.show_toast("Copied as rich text".into(), cx),
                    Err(e) => {
                        text(cx, plain);
                        self.show_toast(
                            format!("Rich text could not be copied ({e}); copied as plain text"),
                            cx,
                        );
                    }
                },
                None => {
                    text(cx, plain);
                    self.show_toast(
                        "Rich text cannot be copied here; copied as plain text".into(),
                        cx,
                    );
                }
            },
            CopyFormat::PlainText => {
                text(cx, plain);
                self.show_toast("Copied as plain text".into(), cx);
            }
            CopyFormat::Markdown => {
                text(cx, copied.markdown());
                self.show_toast("Copied as Markdown".into(), cx);
            }
        }
    }
}

/// The Copy verses window, made when it opens and dropped when it closes.
pub struct CopyWindow {
    shell: WeakEntity<Shell>,
    pub focus: FocusHandle,
    passages: Entity<InputState>,
    preset_name: Entity<InputState>,
    /// The preset list is open.
    presets_open: bool,
    preset_button: FocusHandle,
    preset_items: Vec<FocusHandle>,
    /// A preset was saved: its name field empties at the next frame.
    clear_name: bool,
    snippets: SnippetCache,
    /// What the preview drew last frame, with the layouts of the lines laid out by then.
    shown: Vec<(PreviewLine, Option<Arc<LaidBlock>>)>,
    scroll: ScrollHandle,
}

impl CopyWindow {
    fn new(
        shell: WeakEntity<Shell>,
        passages: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("Jn 3:16-18; Rom 5:8");
            s.set_value(passages.to_string(), window, cx);
            s
        });
        cx.subscribe(&field, |this, f, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                let text = f.read(cx).value().to_string();
                if let Some(shell) = this.shell.upgrade() {
                    shell.update(cx, |s, cx| {
                        s.copy_ui.passages = text;
                        cx.notify();
                    });
                }
                cx.notify();
            }
        })
        .detach();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Preset name"));
        cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        Self {
            shell,
            focus: cx.focus_handle(),
            passages: field,
            preset_name: name,
            presets_open: false,
            preset_button: cx.focus_handle(),
            preset_items: Vec::new(),
            clear_name: false,
            snippets: SnippetCache::default(),
            shown: Vec::new(),
            scroll: ScrollHandle::new(),
        }
    }

    /// The preview's lines as drawn last frame, with their layouts once laid out (tests).
    pub fn shown(&self) -> &[(PreviewLine, Option<Arc<LaidBlock>>)] {
        &self.shown
    }

    /// Lines still waiting for a layout worker.
    pub fn has_pending(&self) -> bool {
        self.snippets.has_pending()
    }

    fn set_passages(&mut self, passages: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.passages.read(cx).value().as_ref() != passages {
            self.passages
                .update(cx, |s, cx| s.set_value(passages.to_string(), window, cx));
        }
        cx.notify();
    }

    fn clear_preset_name(&mut self, cx: &mut Context<Self>) {
        self.clear_name = true;
        cx.notify();
    }

    fn act(&self, act: Act, cx: &mut gpui_kit::App) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| s.copy_act(act, cx));
            }
        });
    }

    /// The copy as it will paste, line by line through the text pipeline: plain text and
    /// Markdown as their text, rich text with its verse numbers marked.
    fn preview(
        &mut self,
        copied: &CopiedText,
        format: CopyFormat,
        width: f32,
        settings: &obs_layout::TextSettings,
        palette: &obs_reading::TonePalette,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let lines = preview_lines(copied, format);
        let gap = settings.size * scale::PARAGRAPH_GAP;
        let mut out = div().flex().flex_col();
        let mut shown = Vec::with_capacity(lines.len());
        for (i, line) in lines.into_iter().enumerate() {
            if line.text.is_empty() {
                out = out.child(div().h(px(gap)));
                shown.push((line, None));
                continue;
            }
            let numbers: Vec<(Range<usize>, ColorRole)> = (line.numbers.iter())
                .map(|r| (r.clone(), ColorRole::VerseNumber))
                .collect();
            let laid = self.snippets.get_styled(
                &line.text,
                ColorRole::Ink,
                &numbers,
                line.rtl,
                width,
                settings,
            );
            let label: SharedString = line.text.clone().into();
            out = out.child(match &laid {
                Some(laid) => div()
                    .id(("copy-preview-line", i))
                    .role(Role::Label)
                    .aria_label(label)
                    .h(px(laid.height))
                    .child(SnippetElement::from_laid(Arc::clone(laid), *palette, cx))
                    .test_support()
                    .into_any_element(),
                None => {
                    let h = settings.size * settings.line_spacing;
                    div()
                        .w(px(width))
                        .h(px(h))
                        .child(
                            div()
                                .mt(px(h * 0.3))
                                .h(px(h * 0.35))
                                .w(px(width.min(settings.size * 8.0)))
                                .bg(role_color(palette, ColorRole::Ink).opacity(0.06)),
                        )
                        .into_any_element()
                }
            });
            shown.push((line, laid));
        }
        self.shown = shown;
        out
    }
}

impl Render for CopyWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        let ch = look.chrome;
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        if std::mem::take(&mut self.clear_name) {
            self.preset_name
                .update(cx, |s, cx| s.set_value("", window, cx));
        }
        let (copied, options, current, presets, bibles, chosen, preview_format, settings, palette) =
            shell.update(cx, |s, cx| {
                let copied = s.copied(cx);
                let session = s.session();
                let options = session.copy_verses.options;
                let current = session.copy_verses.current_preset().map(|p| p.name.clone());
                let presets: Vec<String> = (session.copy_verses.presets.iter())
                    .map(|p| p.name.clone())
                    .collect();
                let bibles: Vec<(String, String, String)> = session
                    .library
                    .of_type(ResourceType::Bible)
                    .map(|e| {
                        (
                            e.manifest.resource_id.clone(),
                            e.manifest.abbreviation.clone(),
                            e.manifest.title.clone(),
                        )
                    })
                    .collect();
                (
                    copied,
                    options,
                    current,
                    presets,
                    bibles,
                    s.copy_ui.bibles.clone(),
                    s.copy_ui.preview,
                    session.text,
                    palette_for(session, &look),
                )
            });
        let label = |t: &'static str| {
            div()
                .flex_none()
                .w(px(look.pt(size::LABEL_COLUMN_WIDE)))
                .child(t)
                .test_text(t)
        };
        let row = |l: &'static str| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::M)))
                .child(label(l))
        };
        let mut grid = div().flex().flex_col().gap(px(look.pt(space::S)));
        grid = grid.child(
            row("Passages").child(div().w(px(look.pt(size::PROSE))).child(
                components::text_field_filling(
                    "copy-passages",
                    &self.passages,
                    "Passages",
                    &look,
                    window,
                    cx,
                ),
            )),
        );
        // The Bibles: a switch per Bible, its title on hover.
        let mut chips = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(look.pt(space::S)))
            .max_w(px(look.pt(size::PROSE)));
        for (id, abbrev, title) in bibles {
            let on = chosen.contains(&id);
            let shell = self.shell.clone();
            chips = chips.child(
                div()
                    .id(ElementId::Name(format!("copy-bible-tip-{abbrev}").into()))
                    .with_tip(title)
                    .child(components::toggle(
                        ElementId::Name(format!("copy-bible-{id}").into()),
                        on,
                        abbrev,
                        &look,
                        move |now, _, _, cx| {
                            let id = id.clone();
                            if let Some(shell) = shell.upgrade() {
                                shell.update(cx, |s, cx| {
                                    if now {
                                        if !s.copy_ui.bibles.contains(&id) {
                                            s.copy_ui.bibles.push(id);
                                        }
                                    } else {
                                        s.copy_ui.bibles.retain(|b| *b != id);
                                    }
                                    cx.notify();
                                });
                            }
                        },
                    )),
            );
        }
        grid = grid.child(row("Bibles").child(chips));
        // The preset: its list, a name and Save preset, Delete preset.
        let shown_preset = current.clone().unwrap_or_else(|| "Custom".into());
        let name = self.preset_name.read(cx).value().trim().to_string();
        while self.preset_items.len() < presets.len() {
            self.preset_items.push(cx.focus_handle());
        }
        let mut preset =
            div()
                .relative()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(look.pt(space::S)))
                .child(
                    components::button("copy-preset", shown_preset.clone(), &look)
                        .accessibility_label(format!("Preset: {shown_preset}"))
                        .track_focus(&self.preset_button)
                        .aria_expanded(self.presets_open)
                        .on_click(cx.listener(|w, _, window, cx| {
                            w.presets_open = !w.presets_open;
                            if w.presets_open
                                && let Some(f) = w.preset_items.first()
                            {
                                window.focus(f, cx);
                            }
                            cx.notify();
                        })),
                )
                .child(div().w(px(look.pt(size::FIELD_NARROW))).child(
                    components::text_field_filling(
                        "copy-preset-name",
                        &self.preset_name,
                        "Preset name",
                        &look,
                        window,
                        cx,
                    ),
                ))
                .child({
                    let name = name.clone();
                    components::button("copy-preset-save", "Save preset", &look)
                        .disabled(name.is_empty())
                        .when(name.is_empty(), |b| b.opacity(0.4))
                        .on_click(cx.listener(move |w, _, _, cx| {
                            w.act(Act::Preset("copy.preset_save", name.clone()), cx);
                        }))
                });
        if let Some(c) = current.clone() {
            preset = preset.child(
                components::button("copy-preset-delete", "Delete preset", &look).on_click(
                    cx.listener(move |w, _, _, cx| {
                        w.act(Act::Preset("copy.preset_delete", c.clone()), cx);
                    }),
                ),
            );
        }
        if self.presets_open {
            let mut m = components::menu("Preset", &look)
                .occlude()
                .on_mouse_down_out(cx.listener(|w, _, _, cx| {
                    w.presets_open = false;
                    cx.notify();
                }))
                .on_key_down(cx.listener(|w, ev: &KeyDownEvent, window, cx| {
                    let n = w.preset_items.len();
                    let at = w.preset_items.iter().position(|f| f.is_focused(window));
                    let next = match (ev.keystroke.key.as_str(), at) {
                        ("escape", _) => {
                            w.presets_open = false;
                            window.focus(&w.preset_button, cx);
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                        _ if n == 0 => return,
                        ("down", Some(i)) => (i + 1) % n,
                        ("up", Some(i)) => (i + n - 1) % n,
                        ("down", None) => 0,
                        ("up", None) => n - 1,
                        _ => return,
                    };
                    window.focus(&w.preset_items[next], cx);
                    cx.stop_propagation();
                }));
            if presets.is_empty() {
                m = m.child(
                    div()
                        .px(px(look.pt(space::M)))
                        .text_color(rgba(ch.muted))
                        .child("No presets saved yet")
                        .test_text("No presets saved yet"),
                );
            }
            for (i, p) in presets.iter().enumerate() {
                let on = current.as_deref() == Some(p.as_str());
                let p2 = p.clone();
                m = m.child(
                    components::menu_item(("copy-preset-item", i), p.clone(), None, &look)
                        .track_focus(&self.preset_items[i])
                        .selected(on)
                        .aria_selected(on)
                        .when(on, |b| b.bg(rgba(ch.selection)))
                        .on_click(cx.listener(move |w, _, window, cx| {
                            w.presets_open = false;
                            window.focus(&w.preset_button, cx);
                            if !on {
                                w.act(Act::Preset("copy.preset_apply", p2.clone()), cx);
                            }
                            cx.notify();
                        })),
                );
            }
            preset = preset.child(
                deferred(
                    anchored()
                        .position_mode(gpui_kit::AnchoredPositionMode::Local)
                        .position(point(px(0.0), px(look.pt(size::CONTROL))))
                        .snap_to_window()
                        .child(m.test_support()),
                )
                .with_priority(3),
            );
        }
        grid = grid.child(row("Preset").child(preset));
        // The options, each a row of radios.
        for (name, label_text, values) in OPTION_CHOICES {
            let mut radios = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(look.pt(space::M)));
            for (value, value_label) in *values {
                let on = options.value(name) == Some(*value);
                let (name, value) = (*name, *value);
                let w = cx.weak_entity();
                radios = radios.child(
                    components::radio(
                        ElementId::Name(format!("copy-option-{name}-{value}").into()),
                        on,
                        *value_label,
                        &look,
                        move |_, _, _, cx| {
                            if !on {
                                let _ = w.update(cx, |w, cx| w.act(Act::Option(name, value), cx));
                            }
                        },
                    )
                    .accessibility_label(format!("{label_text}: {value_label}")),
                );
            }
            grid = grid.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::M)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(look.pt(size::LABEL_COLUMN_WIDE)))
                            .child(*label_text)
                            .test_text(*label_text),
                    )
                    .child(radios),
            );
        }
        // The preview's format, then the preview.
        let ring = rgba(ch.lapis);
        let mut formats = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::S)))
            // egui's `strong`: the lapis text colour.
            .child(div().text_color(rgba(ch.lapis)).child("Preview"));
        for format in CopyFormat::ALL {
            let on = preview_format == format;
            let shell = self.shell.clone();
            formats = formats.child(
                Button::new(SharedString::from(format!(
                    "copy-format-{}",
                    format.label()
                )))
                .accessibility_label(format.label())
                .selected(on)
                .aria_selected(on)
                .h(px(look.pt(size::CONTROL_COMPACT)))
                .px(px(look.pt(space::S)))
                .rounded(px(look.pt(crate::tokens::radius::S)))
                .text_color(rgba(ch.ink))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .when(on, |b| b.bg(rgba(ch.selection)))
                .hover(move |s| s.bg(rgba(ch.hover)))
                .focus_visible(move |s| s.border_color(ring))
                .child(div().child(format.label()).test_text(format.label()))
                .on_click(move |_, _, cx| {
                    if let Some(shell) = shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            s.copy_ui.preview = format;
                            cx.notify();
                        });
                    }
                }),
            );
        }
        let width = look.pt(size::DIALOG.0)
            - 2.0 * look.pt(crate::tokens::inset::POPOVER.0)
            - 2.0 * look.pt(crate::tokens::inset::WINDOW.0);
        let max_h = f32::from(window.viewport_size().height) * share::LIST;
        let body = match &copied {
            Ok(c) => self
                .preview(
                    c,
                    preview_format,
                    width.max(size::TEXT_MIN),
                    &settings,
                    &palette,
                    cx,
                )
                .into_any_element(),
            Err(e) => {
                self.shown.clear();
                div()
                    .id("copy-error")
                    .role(Role::Alert)
                    .aria_label(SharedString::from(e.clone()))
                    .text_color(rgba(ch.warn))
                    .child(e.clone())
                    .test_text(e.clone())
                    .test_support()
                    .into_any_element()
            }
        };
        if self.snippets.has_pending() {
            window.request_animation_frame();
        }
        let preview_box = div()
            .id("copy-preview")
            .track_scroll(&self.scroll)
            .max_h(px(max_h))
            .overflow_y_scroll()
            .p(px(look.pt(crate::tokens::inset::POPOVER.0)))
            .bg(rgba(palette.page))
            .rounded(px(look.pt(crate::tokens::radius::S)))
            .border(px(stroke::HAIR))
            .border_color(rgba(ch.rule))
            .child(body);
        let ok = copied.is_ok();
        let mut buttons = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(look.pt(space::S)));
        for (format, l) in [
            (CopyFormat::PlainText, "Copy plain text"),
            (CopyFormat::RichText, "Copy rich text"),
            (CopyFormat::Markdown, "Copy Markdown"),
        ] {
            buttons = buttons.child(
                components::button(
                    SharedString::from(format!("copy-{}", format.label())),
                    l,
                    &look,
                )
                .disabled(!ok)
                .when(!ok, |b| b.opacity(0.4))
                .on_click(cx.listener(move |w, _, _, cx| w.act(Act::Copy(format), cx))),
            );
        }
        buttons = buttons.child(
            components::button("copy-print", "Print…", &look)
                .disabled(!ok)
                .when(!ok, |b| b.opacity(0.4))
                .with_tip("Opens in your browser, to print or save as PDF")
                .on_click(cx.listener(|w, _, _, cx| w.act(Act::Print, cx))),
        );
        crate::highlight_styles::window_frame(TITLE, &self.focus, &self.shell, &look, cx)
            .w(px(look.pt(size::DIALOG.0)))
            .child(grid)
            .child(div().h(px(stroke::HAIR)).bg(rgba(ch.rule)))
            .child(formats)
            .child(preview_box)
            .child(buttons)
            .test_support()
            .track_focus(&self.focus)
            .into_any_element()
    }
}

/// The preview's lines for `format`; an empty line is a gap between paragraphs.
pub fn preview_lines(copied: &CopiedText, format: CopyFormat) -> Vec<PreviewLine> {
    let plain = |text: &str| PreviewLine {
        text: text.to_string(),
        numbers: Vec::new(),
        rtl: obs_layout::starts_rtl(text),
    };
    match format {
        CopyFormat::PlainText | CopyFormat::Markdown => {
            copied.render(format).split('\n').map(plain).collect()
        }
        CopyFormat::RichText => rich_text_lines(copied),
    }
}

/// Rich text as a word processor shows it, a line per paragraph: verse numbers marked (joined
/// to their verse by a no-break space), and the Attributions after the blocks.
fn rich_text_lines(copied: &CopiedText) -> Vec<PreviewLine> {
    let o = copied.options;
    let mut lines: Vec<PreviewLine> = Vec::new();
    let gap = |lines: &mut Vec<PreviewLine>| {
        if !lines.is_empty() {
            lines.push(PreviewLine {
                text: String::new(),
                numbers: Vec::new(),
                rtl: false,
            });
        }
    };
    let plain = |text: &str| PreviewLine {
        text: text.to_string(),
        numbers: Vec::new(),
        rtl: obs_layout::starts_rtl(text),
    };
    for block in &copied.blocks {
        if o.reference == ReferencePlacement::Before {
            gap(&mut lines);
            lines.push(plain(&block.reference));
        }
        let last_paragraph = block.paragraphs.len().saturating_sub(1);
        for (p, paragraph) in block.paragraphs.iter().enumerate() {
            if !(o.layout == VerseLayout::VersePerLine && p > 0) {
                gap(&mut lines);
            }
            let mut text = String::new();
            let mut numbers = Vec::new();
            if o.quotation_marks && p == 0 {
                text.push('“');
            }
            for (i, verse) in paragraph.iter().enumerate() {
                if i > 0 {
                    text.push(' ');
                }
                if o.verse_numbers && !verse.number.is_empty() {
                    numbers.push(text.len()..text.len() + verse.number.len());
                    text.push_str(&verse.number);
                    text.push('\u{a0}');
                }
                text.push_str(&verse.text);
            }
            if o.quotation_marks && p == last_paragraph {
                text.push('”');
            }
            let rtl = obs_layout::starts_rtl(&text);
            lines.push(PreviewLine { text, numbers, rtl });
        }
        if o.reference == ReferencePlacement::After {
            gap(&mut lines);
            lines.push(plain(&block.reference));
        }
    }
    for a in &copied.attributions {
        gap(&mut lines);
        lines.push(plain(a));
    }
    lines
}

/// The window, in the middle of the main window, while it is open.
pub(crate) fn overlay(shell: &Shell) -> Option<AnyElement> {
    let w = shell.copy_ui.window.clone()?;
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(w)
            .into_any_element(),
    )
}
