//! Help → User guide (#218): the egui app's `shell/user_guide_tab.rs`. The offline guide's
//! pages in one Tab. The pages are listed in a column (a row of links when the Tab is
//! narrow); the page shown is drawn as a Note's text is (Note formatting): each line laid out
//! by the layout workers (`SnippetCache::get_formatted`, never on the UI thread) and painted
//! with `paint_glyph`, with its screenshots between its paragraphs. Typing in the header's box
//! searches every page: each page that holds every word is listed with the lines that hold
//! one, and clicking it shows the page. Links to other pages show them; Bible references open
//! as in a Note (`notes.show_passage`); web addresses open in the browser.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, ElementId, Image, ImageFormat, ObjectFit,
    Pixels, Render, Role, ScrollHandle, SharedString, WeakEntity, Window, canvas, div, img, px,
};
use obs_engine::{
    GuideBlock, GuideMatch, GuidePage, NoteBodyLine, TabId, USER_GUIDE, guide_blocks,
    link_passages, search_user_guide,
};
use obs_layout::{ColorRole, SnippetStyle};
use obs_model::{NoteLineKind, NoteMarkKind};
use obs_reading::SnippetCache;
use obs_scripture::{PassageList, RefStyle, Standard, format_passage};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::reading::{SnippetElement, laid_range_rects, palette_for, role_color};
use crate::theme::{self, Look};
use crate::tokens::{rgba, scale, size, space, stroke, text};
use crate::workspace::command_held;
use obs_reading::TonePalette;

/// The screenshots the guide shows, compiled in: their file names in `docs/previews/` (the
/// screenshot gallery) and their PNG bytes (the egui app's `GUIDE_IMAGES`).
pub const GUIDE_IMAGES: &[(&str, &[u8])] = &[
    (
        "user-guide-window.png",
        include_bytes!("../../../docs/previews/user-guide-window.png"),
    ),
    (
        "user-guide-reading.png",
        include_bytes!("../../../docs/previews/user-guide-reading.png"),
    ),
    (
        "user-guide-link-sets.png",
        include_bytes!("../../../docs/previews/user-guide-link-sets.png"),
    ),
    (
        "user-guide-passage-guide.png",
        include_bytes!("../../../docs/previews/user-guide-passage-guide.png"),
    ),
    (
        "user-guide-word-study.png",
        include_bytes!("../../../docs/previews/user-guide-word-study.png"),
    ),
    (
        "user-guide-search.png",
        include_bytes!("../../../docs/previews/user-guide-search.png"),
    ),
    (
        "user-guide-notes.png",
        include_bytes!("../../../docs/previews/user-guide-notes.png"),
    ),
    (
        "user-guide-get-resources.png",
        include_bytes!("../../../docs/previews/user-guide-get-resources.png"),
    ),
    (
        "user-guide-layouts.png",
        include_bytes!("../../../docs/previews/user-guide-layouts.png"),
    ),
    (
        "user-guide-keyboard.png",
        include_bytes!("../../../docs/previews/user-guide-keyboard.png"),
    ),
];

/// The page list's Take the tour link.
pub const TAKE_THE_TOUR: &str = "Take the tour";

/// Narrower than this, the pages are a row of links above the page instead of a column.
const COLUMN_TAB: f32 = size::SIDEBAR_TAB;

/// A PNG's pixel size, read from its header (`IHDR`), without decoding it.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || !bytes.starts_with(SIGNATURE) || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((w, h))
}

/// Where a link or Bible reference in a guide line goes (the egui `NoteLinkTarget`).
#[derive(Debug, Clone)]
pub enum LinkTarget {
    Passages(PassageList),
    Url(String),
    /// Another page of the User guide.
    GuidePage(&'static GuidePage),
    Other(String),
}

/// A line's links and Bible references, as byte ranges of its text, with where each goes (the
/// egui `note_link_targets`).
pub fn link_targets(body: &NoteBodyLine) -> Vec<(Range<usize>, LinkTarget)> {
    let mut targets: Vec<(Range<usize>, LinkTarget)> = (body.references.iter())
        .map(|(r, list)| (r.clone(), LinkTarget::Passages(list.clone())))
        .collect();
    for m in &body.line.marks {
        if let NoteMarkKind::Link(to) = &m.kind {
            let target = match link_passages(to) {
                Some(list) => LinkTarget::Passages(list),
                None if ["https://", "http://", "mailto:"]
                    .iter()
                    .any(|p| to.starts_with(p)) =>
                {
                    LinkTarget::Url(to.clone())
                }
                None => match obs_engine::page_for_link(to) {
                    Some(page) => LinkTarget::GuidePage(page),
                    None => LinkTarget::Other(to.clone()),
                },
            };
            targets.push((m.range.clone(), target));
        }
    }
    targets
}

/// A page's blocks, and each line's links and Bible references by block, then line.
type Parsed = (Vec<GuideBlock>, Vec<Vec<Vec<(Range<usize>, LinkTarget)>>>);

/// A screenshot made into an image, and its size in pixels.
type Screenshot = (Arc<Image>, (u32, u32));

/// The User guide Tab's page (one per Tab).
pub struct GuideView {
    shell: WeakEntity<Shell>,
    tab: TabId,
    /// Each page's blocks, parsed the first time it is shown, with each line's links and
    /// Bible references (by block, then line).
    blocks: HashMap<&'static str, Arc<Parsed>>,
    /// The last search and what it found, kept while the query is unchanged.
    search: Option<(String, Arc<Vec<GuideMatch>>)>,
    /// The page's lines, laid out by the layout workers.
    snippets: SnippetCache,
    /// The screenshots, made once each (GPUI decodes them off the UI thread).
    images: HashMap<String, Option<Screenshot>>,
    /// Each page's scroll (and the search's), so a page opens at its top.
    scrolls: HashMap<&'static str, ScrollHandle>,
    /// The page column's width in the last frame.
    width: Rc<Cell<f32>>,
    /// The Tab's width in the last frame: a narrow one lists the pages in a row.
    tab_width: Rc<Cell<f32>>,
    /// What the page or the search results showed last frame: each line's text and each
    /// screenshot's description, in order (for tests).
    drawn: Vec<String>,
    /// Lines still waiting for a layout worker.
    pending: bool,
}

impl GuideView {
    pub fn new(shell: WeakEntity<Shell>, tab: TabId, _: &mut Context<Self>) -> Self {
        Self {
            shell,
            tab,
            blocks: HashMap::new(),
            search: None,
            snippets: SnippetCache::default(),
            images: HashMap::new(),
            scrolls: HashMap::new(),
            width: Rc::new(Cell::new(0.0)),
            tab_width: Rc::new(Cell::new(0.0)),
            drawn: Vec::new(),
            pending: false,
        }
    }

    /// What the last frame showed: each line's text and each screenshot's description.
    pub fn drawn(&self) -> &[String] {
        &self.drawn
    }

    /// Whether lines are still waiting for a layout worker.
    pub fn has_pending(&self) -> bool {
        self.pending || self.snippets.has_pending()
    }

    /// Whether the screenshot `file` has been made into an image for the page.
    pub fn has_image(&self, file: &str) -> bool {
        self.images.get(file).is_some_and(Option::is_some)
    }

    fn blocks(&mut self, page: &'static GuidePage) -> Arc<Parsed> {
        Arc::clone((self.blocks).entry(page.id).or_insert_with(|| {
            let blocks = guide_blocks(page);
            let links = (blocks.iter())
                .map(|b| match b {
                    GuideBlock::Text(lines) => lines.iter().map(link_targets).collect(),
                    GuideBlock::Image { .. } => Vec::new(),
                })
                .collect();
            Arc::new((blocks, links))
        }))
    }

    /// What `query` finds, searched again only when the query changes.
    fn found(&mut self, query: &str) -> Arc<Vec<GuideMatch>> {
        match &self.search {
            Some((q, found)) if q == query => Arc::clone(found),
            _ => {
                let found = Arc::new(search_user_guide(query));
                self.search = Some((query.to_string(), Arc::clone(&found)));
                found
            }
        }
    }

    fn image(&mut self, file: &str) -> Option<Screenshot> {
        (self.images.entry(file.to_string()))
            .or_insert_with(|| {
                let bytes = GUIDE_IMAGES.iter().find(|(f, _)| *f == file)?.1;
                let size = png_size(bytes)?;
                Some((
                    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())),
                    size,
                ))
            })
            .clone()
    }

    /// Run `id` in the Shell after this event; a page asked for is shown, not the search that
    /// found it.
    fn run(&self, cx: &mut App, id: &'static str, params: Value) {
        let shell = self.shell.clone();
        let tab = self.tab;
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    if matches!(id, "user_guide.page" | "help.user_guide") {
                        s.set_tab_filter(tab, "");
                    }
                    s.run_in(cx, id, &params);
                });
            }
        });
    }

    /// A page's link in the list: the page shown is the selected one.
    fn page_link(
        &self,
        p: &'static GuidePage,
        shown: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Button {
        let ch = look.chrome;
        let id = p.id;
        let ring = rgba(ch.lapis);
        Button::new(ElementId::Name(format!("guide-page-{id}").into()))
            .accessibility_label(p.title)
            .selected(shown)
            .aria_selected(shown)
            .justify_start()
            .min_h(px(look.pt(size::ROW_COMPACT)))
            .px(px(look.pt(space::S)))
            .rounded(px(look.pt(crate::tokens::radius::S)))
            .text_color(rgba(ch.ink))
            .border(px(look.focus_width()))
            .border_color(gpui_kit::transparent_black())
            .when(shown, |b| b.bg(rgba(ch.selection)))
            .hover(move |s| s.bg(rgba(ch.hover)))
            .focus_visible(move |s| s.border_color(ring))
            .child(div().child(p.title).test_text(p.title))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.run(cx, "user_guide.page", json!({ "page": id }));
            }))
    }

    /// The pages, the one shown marked; Take the tour under them.
    fn page_list(
        &self,
        page: &GuidePage,
        showing: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = div()
            .id("guide-pages")
            .role(Role::List)
            .aria_label("User guide pages")
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XXS)));
        for p in USER_GUIDE {
            list = list.child(self.page_link(p, showing && p.id == page.id, look, cx));
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(look.pt(size::SIDE_LIST)))
            .gap(px(look.pt(space::M)))
            .child(components::title("User guide", look).test_support())
            .child(list.test_support())
            .child(div().h(px(look.pt(space::XL))))
            .child(
                link_button("guide-tour", TAKE_THE_TOUR, look)
                    .on_click(cx.listener(|v, _, _, cx| v.run(cx, "help.tour", json!({})))),
            )
    }

    /// The page shown (or the search's results), scrolling on its own.
    fn page_column(
        &mut self,
        page: &'static GuidePage,
        query: &str,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = if query.is_empty() { page.id } else { "search" };
        let scroll = self.scrolls.entry(key).or_default().clone();
        let width = self.width.clone();
        let measured = self.width.get();
        let column = if measured > 0.0 {
            measured
        } else {
            look.pt(size::PAGE_MAX)
        };
        let page_w = column.min(look.pt(size::PAGE_MAX));
        let body = if query.is_empty() {
            self.page_body(page, page_w, look, window, cx)
        } else {
            self.results(query, look, cx)
        };
        div()
            .id(SharedString::from(format!("guide-scroll-{key}")))
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(
                canvas(
                    move |bounds, window, _| measured_width(&width, bounds, window),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(0.0)),
            )
            .child(div().w(px(page_w)).flex().flex_col().child(body))
            .into_any_element()
    }

    /// A page: its lines as a Note's are shown, its screenshots, then the next page.
    fn page_body(
        &mut self,
        page: &'static GuidePage,
        width: f32,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(shell) = self.shell.upgrade() else {
            return div();
        };
        let (settings, palette) = {
            let s = shell.read(cx);
            (look.text(s.session().text), palette_for(s.session(), look))
        };
        let parsed = self.blocks(page);
        let (blocks, links) = &*parsed;
        let mut out = div().flex().flex_col();
        for (b, block) in blocks.iter().enumerate() {
            match block {
                GuideBlock::Text(lines) => {
                    for (l, line) in lines.iter().enumerate() {
                        self.drawn.push(line.line.text.clone());
                        out = out.child(self.body_line(
                            (b, l),
                            line,
                            &links[b][l],
                            width,
                            &settings,
                            &palette,
                            look,
                            cx,
                        ));
                    }
                }
                GuideBlock::Image { file, alt } => {
                    self.drawn.push(alt.clone());
                    out = out.child(self.screenshot(file, alt, width, look));
                }
            }
        }
        out = out.child(div().h(px(look.pt(space::XL))));
        let at = USER_GUIDE.iter().position(|p| p.id == page.id);
        if let Some(next) = at.and_then(|i| USER_GUIDE.get(i + 1)) {
            let label = format!("Next page: {}", next.title);
            let id = next.id;
            out = out.child(
                link_button("guide-next", &label, look).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.run(cx, "user_guide.page", json!({ "page": id }));
                    },
                )),
            );
        }
        if self.snippets.has_pending() || self.pending {
            window.request_animation_frame();
        }
        out
    }

    /// One line, laid out by the workers (a faint bar until it is), with its list marker or
    /// quote bar, and a button over each of its links and Bible references.
    #[allow(clippy::too_many_arguments)]
    fn body_line(
        &mut self,
        at: (usize, usize),
        body: &NoteBodyLine,
        links: &[(Range<usize>, LinkTarget)],
        width: f32,
        settings: &obs_layout::TextSettings,
        palette: &TonePalette,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let line = &body.line;
        let size = settings.size;
        let level = space::XL;
        let (factor, base, marker, gutter, above) = match line.kind {
            NoteLineKind::Blank => {
                return div().h(px(size * scale::BLANK_LINE)).into_any_element();
            }
            NoteLineKind::Text => (1.0, ColorRole::Ink, None, 0.0, 0.0),
            NoteLineKind::Heading(n) => {
                let f = *scale::HEADINGS.get(usize::from(n) - 1).unwrap_or(&1.0);
                (f, ColorRole::Accent, None, 0.0, size * scale::HEADING_SPACE)
            }
            NoteLineKind::Bullet { level: l } => {
                let bullet = ['•', '○', '–'][usize::from(l) % 3];
                let x = f32::from(l) * level;
                (
                    1.0,
                    ColorRole::Ink,
                    Some((bullet.to_string(), x)),
                    x + level,
                    0.0,
                )
            }
            NoteLineKind::Numbered { level: l, number } => {
                let x = f32::from(l) * level;
                let w = space::L + space::M * number.to_string().len() as f32;
                (
                    1.0,
                    ColorRole::Ink,
                    Some((format!("{number}."), x)),
                    x + w,
                    0.0,
                )
            }
            NoteLineKind::Quote => (1.0, ColorRole::Ink, None, space::L, 0.0),
        };
        let mut styled: Vec<(Range<usize>, SnippetStyle)> = Vec::new();
        if let NoteLineKind::Heading(_) = line.kind {
            styled.push((
                0..line.text.len(),
                SnippetStyle {
                    bold: true,
                    ..SnippetStyle::default()
                },
            ));
        }
        let link = SnippetStyle {
            role: Some(ColorRole::Link),
            ..SnippetStyle::default()
        };
        for m in &line.marks {
            let style = match m.kind {
                NoteMarkKind::Bold => SnippetStyle {
                    bold: true,
                    ..SnippetStyle::default()
                },
                NoteMarkKind::Italic => SnippetStyle {
                    italic: true,
                    ..SnippetStyle::default()
                },
                NoteMarkKind::Link(_) => link,
            };
            styled.push((m.range.clone(), style));
        }
        styled.extend(body.references.iter().map(|(r, _)| (r.clone(), link)));
        let text_w = (width - gutter).max(size::TEXT_MIN);
        let laid = self
            .snippets
            .get_formatted(&line.text, base, &styled, factor, text_w, settings);
        let marker = marker.and_then(|(m, x)| {
            let laid = self.snippets.get_formatted(
                &m,
                ColorRole::VerseNumber,
                &[],
                factor,
                gutter.max(size::TEXT_MIN),
                settings,
            );
            self.pending |= laid.is_none();
            Some((laid?, x))
        });
        let Some(laid) = laid else {
            self.pending = true;
            let h = size * settings.line_spacing * factor;
            return div()
                .mt(px(above))
                .w(px(width))
                .h(px(h))
                .child(
                    div()
                        .mt(px(h * 0.3))
                        .h(px(h * 0.35))
                        .w(px(text_w.min(size * 8.0)))
                        .bg(role_color(palette, ColorRole::Ink).opacity(0.06)),
                )
                .into_any_element();
        };
        let label = match &marker {
            Some((m, _)) => format!("{} {}", m.text, line.text),
            None => line.text.clone(),
        };
        let mut row = div()
            .id(ElementId::Name(
                format!("guide-line-{}-{}", at.0, at.1).into(),
            ))
            .role(Role::Label)
            .aria_label(SharedString::from(label))
            .relative()
            .mt(px(above))
            .w(px(width))
            .h(px(laid.height))
            // A Page tone that is not the Theme's (Paper in Dark): the lines keep their own
            // page, as a Guide's snippets do (#306), so the page's ink reads (#398).
            .when(!crate::guide::text_reads_on_page(palette, look), |d| {
                d.bg(rgba(palette.page))
            })
            .child(
                div()
                    .absolute()
                    .left(px(gutter))
                    .top_0()
                    .child(SnippetElement::from_laid(Arc::clone(&laid), *palette, cx)),
            );
        if let Some((m, x)) = marker {
            row = row.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top_0()
                    .child(SnippetElement::from_laid(m, *palette, cx)),
            );
        }
        if line.kind == NoteLineKind::Quote {
            row = row.child(
                div()
                    .absolute()
                    .left(px(space::XXS))
                    .top(px(space::PX))
                    .w(px(size::DOT))
                    .h(px((laid.height - 2.0 * space::PX).max(0.0)))
                    .rounded(px(size::DOT / 2.0))
                    .bg(rgba(look.chrome.rule)),
            );
        }
        for (k, (range, target)) in links.iter().enumerate() {
            let name = line.text.get(range.clone()).unwrap_or_default().to_string();
            for (j, [x0, y0, x1, y1]) in laid_range_rects(&laid, range).into_iter().enumerate() {
                let id = ElementId::Name(format!("guide-link-{}-{}-{k}-{j}", at.0, at.1).into());
                let underline =
                    role_color(palette, ColorRole::Link).opacity(crate::tokens::alpha::SOFT);
                let key = (at.0 * 1000 + at.1) * 1000 + k;
                let button = self
                    .link_over(id, &name, key, target, look, cx)
                    .absolute()
                    .left(px(gutter + x0))
                    .top(px(y0))
                    .w(px(x1 - x0))
                    .h(px(y1 - y0))
                    .border_b(px(stroke::HAIR))
                    .border_color(underline);
                // One stop for the keyboard and one node for screen readers per link, however
                // many lines it wraps over.
                let button = if j == 0 {
                    button
                } else {
                    button
                        .tab_index(-1)
                        .role(gpui_kit::base::RoleOverride::Presentational)
                };
                row = row.child(button);
            }
        }
        row.test_support().into_any_element()
    }

    /// A transparent button over a link's text, link `key` of the page (the egui `note_link`, as
    /// a Note card's): the pointer on a Bible reference shows its reference preview (#504), a
    /// click goes where it says (Ctrl/Cmd for a Passage: a new Tab), and the other links'
    /// tooltips say where. `id` also tells which piece of the link this is, one a line it
    /// wraps over.
    fn link_over(
        &self,
        id: ElementId,
        name: &str,
        key: usize,
        target: &LinkTarget,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Button {
        let ring = rgba(look.chrome.lapis);
        let fragment = id.clone();
        let b = Button::new(id)
            .role(Role::Link)
            .accessibility_label(name.to_string())
            .cursor_pointer()
            .rounded(px(crate::tokens::radius::XS))
            .focus_visible(move |s| s.border(px(stroke::MEDIUM)).border_color(ring));
        let b = match target {
            LinkTarget::Passages(list) => {
                let (shell, tab, list) = (self.shell.clone(), self.tab, list.clone());
                b.on_hover(move |hovered, window, cx| {
                    let at = window.mouse_position();
                    let owner = crate::notes::NoteLinkOwner {
                        tab,
                        key,
                        fragment: fragment.clone(),
                        window: window.window_handle(),
                    };
                    if let Some(shell) = shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            s.note_link_hovered(owner, hovered.then(|| (vec![list.clone()], at)));
                            cx.notify();
                        });
                    }
                })
            }
            LinkTarget::Url(url) => b.with_tip(format!("{url}\nClick to open it in the browser")),
            LinkTarget::GuidePage(page) => b.with_tip(format!("User guide: {}", page.title)),
            LinkTarget::Other(to) => {
                b.with_tip(format!("“{to}” is not a Bible reference or a web address"))
            }
        };
        let target = target.clone();
        b.on_click(cx.listener(move |v, e: &ClickEvent, _, cx| match &target {
            LinkTarget::Passages(list) => {
                if let Some(p) = list.passages().first() {
                    let passage = format_passage(*p, &Standard, RefStyle::Short);
                    let split = command_held(&e.modifiers());
                    v.run(
                        cx,
                        "notes.show_passage",
                        json!({ "passage": passage, "split": split }),
                    );
                }
            }
            LinkTarget::Url(url) => cx.open_url(url),
            LinkTarget::GuidePage(page) => {
                v.run(cx, "help.user_guide", json!({ "page": page.id }));
            }
            LinkTarget::Other(_) => {}
        }))
    }

    /// A screenshot, as wide as the page (never wider than it was taken), with its
    /// description under it.
    fn screenshot(&mut self, file: &str, alt: &str, width: f32, look: &Look) -> Div {
        let ch = look.chrome;
        let alt_s: SharedString = alt.to_string().into();
        let pic = match self.image(file) {
            Some((image, (w, h))) => {
                let shown = width.min(w as f32);
                div()
                    .id(SharedString::from(format!("guide-image-{file}")))
                    .role(Role::Image)
                    .aria_label(alt_s.clone())
                    .child(
                        img(image)
                            .w(px(shown))
                            .h(px(shown * h as f32 / w as f32))
                            .object_fit(ObjectFit::Contain),
                    )
                    .test_support()
                    .into_any_element()
            }
            None => div()
                .text_color(rgba(ch.muted))
                .child(format!("[{alt}]"))
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .py(px(look.pt(space::M)))
            .gap(px(look.pt(space::XS)))
            .child(pic)
            .child(components::hint(alt_s.clone(), look).test_text(alt_s))
    }

    /// Every page that holds each word of `query`, with the lines that hold one.
    fn results(&mut self, query: &str, look: &Look, cx: &mut Context<Self>) -> Div {
        let ch = look.chrome;
        let found = self.found(query);
        let mut out = div().flex().flex_col().gap(px(look.pt(space::XS)));
        if found.is_empty() {
            let text = format!("Nothing in the User guide matches “{query}”.");
            self.drawn.push(text.clone());
            return out.child(
                div()
                    .text_color(rgba(ch.muted))
                    .child(text.clone())
                    .test_text(text),
            );
        }
        for m in found.iter() {
            self.drawn.push(m.page.title.to_string());
            let id = m.page.id;
            out = out.child(
                link_button(
                    ElementId::Name(format!("guide-result-{id}").into()),
                    m.page.title,
                    look,
                )
                .text_size(px(look.pt(text::SUBTITLE)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.run(cx, "user_guide.page", json!({ "page": id }));
                })),
            );
            for line in &m.lines {
                self.drawn.push(line.clone());
                out = out.child(
                    div()
                        .text_color(rgba(ch.muted))
                        .child(line.clone())
                        .test_text(line.clone()),
                );
            }
            out = out.child(div().h(px(look.pt(space::L))));
        }
        out
    }
}

impl Render for GuideView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (query, page) = {
            let s = shell.read(cx);
            (
                s.tab_filter(self.tab).trim().to_string(),
                s.session().user_guide().page(),
            )
        };
        self.drawn.clear();
        self.pending = false;
        // As the Tab was wide in the last frame (wide in the first).
        let tab_w = self.tab_width.get();
        let wide = tab_w == 0.0 || tab_w >= look.pt(COLUMN_TAB);
        let measure = self.tab_width.clone();
        let column = self.page_column(page, &query, &look, window, cx);
        let ch = look.chrome;
        let body = if wide {
            div()
                .flex()
                .flex_row()
                .size_full()
                .gap(px(look.pt(space::L)))
                .child(self.page_list(page, query.is_empty(), &look, cx))
                .child(div().w(px(stroke::HAIR)).h_full().bg(rgba(ch.rule)))
                .child(column)
        } else {
            let mut links = div()
                .id("guide-pages")
                .role(Role::List)
                .aria_label("User guide pages")
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(look.pt(space::XXS)));
            for p in USER_GUIDE {
                let shown = p.id == page.id && query.is_empty();
                links = links.child(self.page_link(p, shown, &look, cx));
            }
            div()
                .flex()
                .flex_col()
                .size_full()
                .gap(px(look.pt(space::S)))
                .child(links.test_support())
                .child(div().h(px(stroke::HAIR)).w_full().bg(rgba(ch.rule)))
                .child(column)
        };
        components::page(&look)
            .id(("user-guide", self.tab.0))
            .relative()
            .size_full()
            .child(
                canvas(
                    move |bounds, window, _| measured_width(&measure, bounds, window),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(0.0)),
            )
            .child(body)
            .into_any_element()
    }
}

/// Keep the width `bounds` were laid out at in `cell`. The frame was drawn for the width kept
/// before, so a new one asks for another frame (nothing else may draw one after a split, or a
/// Tab closed beside the guide).
pub(crate) fn measured_width(cell: &Cell<f32>, bounds: Bounds<Pixels>, window: &mut Window) {
    let width = f32::from(bounds.size.width);
    if cell.replace(width) != width {
        window.request_animation_frame();
    }
}

/// A link-like button in lapis, underlined at rest in High contrast (egui's
/// `components::link`, as Settings' Reset links, #396).
fn link_button(id: impl Into<ElementId>, label: &str, look: &Look) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.to_string().into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .role(Role::Link)
        .accessibility_label(label.clone())
        .justify_start()
        .px(px(look.pt(space::XXS)))
        .rounded(px(look.pt(crate::tokens::radius::S)))
        .text_color(rgba(ch.lapis))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .child(
            components::link_underline(div(), look)
                .child(label.clone())
                .test_text(label),
        )
}
