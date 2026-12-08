//! What a frame painted, for the contrast audit (#398): each run of text the frame painted, in
//! its colour, and the solid fills painted under it.
//!
//! GPUI's test windows paint text through a text system that draws no glyphs, and the scene
//! they paint is private. So the audit draws in a headless context (as `tests/rendering.rs`
//! does) with a real text system and a recording renderer of its own ([`renderer`]): GPUI
//! hands it each frame's scene when the test asks for a capture, and it keeps, per glyph
//! sprite, the colour, the place and the draw order, per quad its solid fill and where it is
//! clipped to, and per solid path its bounds and colour. Its atlas ([`RecordingAtlas`])
//! remembers which glyph each tile holds (font, glyph and size), and [`RecordingTextSystem`]
//! which character each glyph was shaped from and which fonts are bold. Nothing in the app
//! changes: only the test's platform does.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui_kit::{
    AtlasKey, AtlasTile, Bounds, DevicePixels, Font, FontId, FontMetrics, FontRun, FontWeight,
    GlyphId, HeadlessAtlas, Hsla, LineLayout, Pixels, PlatformAtlas, PlatformHeadlessRenderer,
    PlatformTextSystem, RenderGlyphParams, Rgba, Scene, Size, TextRenderingMode,
};

/// An opaque sRGB colour, 0–255 a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Srgb(pub u8, pub u8, pub u8);

impl Srgb {
    pub fn of(rgb: obs_engine::Rgb) -> Self {
        let [r, g, b] = rgb.0;
        Self(r, g, b)
    }

    /// `top` (with its alpha) over `self`, as an opaque colour (the egui audit's `over`).
    pub fn under(self, top: Hsla) -> Self {
        let Rgba { r, g, b, a } = Rgba::from(top);
        let mix = |t: f32, u: u8| (t * 255.0 * a + f32::from(u) * (1.0 - a)).round() as u8;
        Self(mix(r, self.0), mix(g, self.1), mix(b, self.2))
    }

    pub fn rgb(self) -> obs_engine::Rgb {
        obs_engine::Rgb([self.0, self.1, self.2])
    }
}

impl std::fmt::Display for Srgb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// One glyph a frame painted, in logical pixels.
#[derive(Debug, Clone)]
pub struct PaintedGlyph {
    /// The character it was shaped from; `None` for a glyph not shaped by GPUI's line layout
    /// (Resource text, laid out by the layout workers).
    pub ch: Option<char>,
    pub color: Hsla,
    pub bounds: Bounds<f32>,
    pub size: f32,
    pub bold: bool,
    /// Its place in paint order (GPUI's draw order: what overlaps it and was painted before it
    /// has a lower one).
    pub order: u32,
}

/// One solid fill a frame painted, clipped, in logical pixels.
#[derive(Debug, Clone)]
pub struct PaintedFill {
    pub bounds: Bounds<f32>,
    pub color: Hsla,
    pub order: u32,
}

/// What one frame painted.
#[derive(Debug, Clone, Default)]
pub struct PaintedFrame {
    pub glyphs: Vec<PaintedGlyph>,
    pub fills: Vec<PaintedFill>,
    /// The solid paths (shapes drawn with `paint_path`: a ComboBox's triangle, #475), by their
    /// bounds.
    pub paths: Vec<PaintedFill>,
    /// The icons (SVG sprites, which have no glyph), by their bounds and colour (#479).
    pub icons: Vec<PaintedFill>,
    /// The text underlines (a link's in High contrast, #504), by their bounds and colour.
    pub underlines: Vec<PaintedFill>,
}

/// A run of text a frame painted: neighbouring glyphs on one row in one colour on one
/// background.
#[derive(Debug, Clone)]
pub struct PaintedText {
    pub text: String,
    pub color: Srgb,
    pub background: Srgb,
    pub size: f32,
    pub bold: bool,
    pub bounds: Bounds<f32>,
    /// Whether it is laid out by the layout workers (Resource text, a Note's, the User
    /// guide's), not by GPUI: its characters are not known, and it is read as words.
    pub laid: bool,
}

impl PaintedText {
    /// The egui audit's `PaintedText::required`: WCAG AA, 4.5:1, or 3:1 for large text (24 pt,
    /// or 18.66 pt bold); in a High contrast theme AAA, 7:1, or 4.5:1 for large text (#224).
    /// Symbols that are not words (icons drawn as glyphs: ★, ≡, ×) count as graphics: 3:1.
    pub fn required(&self, high_contrast: bool) -> f32 {
        let large = self.size >= 24.0 || (self.bold && self.size >= 18.66);
        if !self.laid && !self.text.chars().any(char::is_alphanumeric) {
            3.0
        } else if high_contrast {
            if large { 4.5 } else { 7.0 }
        } else if large {
            3.0
        } else {
            4.5
        }
    }
}

impl PaintedFrame {
    /// Every glyph over what it is painted on (the solid fills painted before it whose clip
    /// holds its middle, over `base`), joined into runs: the egui audit's `painted_texts`.
    pub fn texts(&self, base: Srgb, viewport: Bounds<f32>) -> Vec<PaintedText> {
        let mut glyphs: Vec<(&PaintedGlyph, Srgb, Srgb)> = (self.glyphs.iter())
            .filter(|g| g.bounds.intersects(&viewport))
            .map(|g| {
                let at = g.bounds.center();
                let background = (self.fills.iter())
                    .filter(|f| f.order <= g.order && f.bounds.contains(&at))
                    .fold(base, |under, f| under.under(f.color));
                (g, background.under(g.color), background)
            })
            .collect();
        // Rows top to bottom, each left to right.
        glyphs.sort_by(|a, b| {
            let (a, b) = (&a.0.bounds, &b.0.bounds);
            (a.center().y.round(), a.origin.x)
                .partial_cmp(&(b.center().y.round(), b.origin.x))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut out: Vec<PaintedText> = Vec::new();
        let mut last_right = f32::MIN;
        for (g, color, background) in glyphs {
            let laid = g.ch.is_none();
            let joins = out.last().is_some_and(|run| {
                run.color == color
                    && run.background == background
                    && run.laid == laid
                    && (run.bounds.center().y - g.bounds.center().y).abs() < g.size * 0.5
                    && g.bounds.origin.x - last_right < g.size
                    && g.bounds.origin.x >= run.bounds.origin.x
            });
            last_right = g.bounds.right();
            let ch = g.ch.unwrap_or('·');
            if joins {
                let run = out.last_mut().unwrap();
                let gap = g.bounds.origin.x - run.bounds.right();
                if gap > g.size * 0.2 {
                    run.text.push(' ');
                }
                run.text.push(ch);
                run.bounds = run.bounds.union(&g.bounds);
                run.size = run.size.max(g.size);
                run.bold |= g.bold;
            } else {
                out.push(PaintedText {
                    text: ch.to_string(),
                    color,
                    background,
                    size: g.size,
                    bold: g.bold,
                    bounds: g.bounds,
                    laid,
                });
            }
        }
        out
    }
}

thread_local! {
    /// The last frame a [`RecordingRenderer`] was handed on this thread.
    static LAST: RefCell<Option<PaintedFrame>> = const { RefCell::new(None) };
}

/// The frame last captured on this thread (`HeadlessAppContext::capture_screenshot`).
pub fn last_frame() -> PaintedFrame {
    LAST.with(|l| l.borrow().clone())
        .expect("no frame captured with the recording renderer")
}

/// The headless context a test draws in to read what was painted (the contrast audit, #398;
/// the Guides' Page tone, #453): the platform's text system (on Linux, the bundled fonts only,
/// as `tests/rendering.rs` draws), read through [`RecordingTextSystem`], the app's icons (#432,
/// as the goldens draw them: SVG sprites with no glyph, which the recorder does not read) and
/// the recording renderer.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn context() -> gpui_kit::HeadlessAppContext {
    #[cfg(target_os = "linux")]
    let platform: Arc<dyn PlatformTextSystem> =
        Arc::new(gpui_wgpu::CosmicTextSystem::new_without_system_fonts(
            obs_ui_gpui::theme::DEFAULT_INTERFACE_FAMILY,
        ));
    #[cfg(target_os = "macos")]
    let platform: Arc<dyn PlatformTextSystem> = Arc::new(gpui_apple::AppleTextSystem::new());
    let text = Arc::new(RecordingTextSystem::new(platform));
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        text.clone(),
        Arc::new(obs_ui_gpui::icons::Assets),
        renderer(text, SCALE),
    );
    cx.update(obs_ui_gpui::install);
    cx
}

/// The scale GPUI's headless windows are drawn at.
pub const SCALE: f32 = 2.0;

/// What a glyph tile holds, by its texture and tile.
type TileKey = (u32, u32);

/// An atlas that hands out tiles as GPUI's headless one does and remembers, for each glyph
/// tile, the glyph it holds.
#[derive(Default)]
pub struct RecordingAtlas {
    inner: HeadlessAtlas,
    glyphs: Mutex<HashMap<TileKey, RenderGlyphParams>>,
}

impl PlatformAtlas for RecordingAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> gpui_kit::Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> gpui_kit::Result<Option<AtlasTile>> {
        let glyph = match &key {
            AtlasKey::Glyph(params) => Some(params.clone()),
            _ => None,
        };
        let tile = self.inner.get_or_insert_with(key, build)?;
        if let (Some(tile), Some(params)) = (&tile, glyph) {
            self.glyphs
                .lock()
                .unwrap()
                .insert((tile.texture_id.index, tile.tile_id.0), params);
        }
        Ok(tile)
    }

    fn remove(&self, key: &AtlasKey) {
        self.inner.remove(key);
    }
}

/// A renderer that draws nothing and records what each scene it is handed painted.
pub struct RecordingRenderer {
    atlas: Arc<RecordingAtlas>,
    text: Arc<RecordingTextSystem>,
    scale: f32,
}

/// The renderer factory for `HeadlessAppContext::with_platform`: one [`RecordingRenderer`] a
/// window, reading glyphs through `text`, for windows drawn at `scale` (GPUI's headless windows
/// are drawn at 2×).
pub fn renderer(
    text: Arc<RecordingTextSystem>,
    scale: f32,
) -> impl Fn() -> gpui_kit::Result<Option<Box<dyn PlatformHeadlessRenderer>>> + 'static {
    move || {
        Ok(Some(Box::new(RecordingRenderer {
            atlas: Arc::default(),
            text: text.clone(),
            scale,
        }) as Box<dyn PlatformHeadlessRenderer>))
    }
}

impl RecordingRenderer {
    fn record(&self, scene: &Scene) {
        let scale = self.scale;
        let logical = |b: Bounds<gpui_kit::ScaledPixels>| Bounds {
            origin: gpui_kit::point(b.origin.x.0 / scale, b.origin.y.0 / scale),
            size: gpui_kit::size(b.size.width.0 / scale, b.size.height.0 / scale),
        };
        let tiles = self.atlas.glyphs.lock().unwrap();
        let mut frame = PaintedFrame::default();
        for q in &scene.quads {
            let Some(color) = q.background.as_solid() else {
                continue;
            };
            if color.a <= 0.0 {
                continue;
            }
            let clipped = q.bounds.intersect(&q.content_mask.bounds);
            if clipped.size.width.0 <= 0.0 || clipped.size.height.0 <= 0.0 {
                continue;
            }
            frame.fills.push(PaintedFill {
                bounds: logical(clipped),
                color,
                order: q.order,
            });
        }
        for u in &scene.underlines {
            let clipped = u.bounds.intersect(&u.content_mask.bounds);
            if u.color.a <= 0.0 || clipped.size.width.0 <= 0.0 || clipped.size.height.0 <= 0.0 {
                continue;
            }
            frame.underlines.push(PaintedFill {
                bounds: logical(clipped),
                color: u.color,
                order: u.order,
            });
        }
        for p in &scene.paths {
            let Some(color) = p.color.as_solid() else {
                continue;
            };
            let clipped = p.bounds.intersect(&p.content_mask.bounds);
            if color.a <= 0.0 || clipped.size.width.0 <= 0.0 || clipped.size.height.0 <= 0.0 {
                continue;
            }
            frame.paths.push(PaintedFill {
                bounds: logical(clipped),
                color,
                order: p.order,
            });
        }
        let mut glyph =
            |tile: &AtlasTile, bounds, mask: &gpui_kit::ContentMask<_>, color, order| {
                let bounds: Bounds<gpui_kit::ScaledPixels> = bounds;
                let clipped = bounds.intersect(&mask.bounds);
                if clipped.size.width.0 <= 0.0 || clipped.size.height.0 <= 0.0 {
                    return;
                }
                let Some(params) = tiles.get(&(tile.texture_id.index, tile.tile_id.0)) else {
                    // No glyph: an icon.
                    frame.icons.push(PaintedFill {
                        bounds: logical(clipped),
                        color,
                        order,
                    });
                    return;
                };
                frame.glyphs.push(PaintedGlyph {
                    ch: self.text.char_of(params.font_id, params.glyph_id),
                    color,
                    bounds: logical(clipped),
                    size: f32::from(params.font_size),
                    bold: self.text.is_bold(params.font_id),
                    order,
                });
            };
        for s in &scene.monochrome_sprites {
            glyph(&s.tile, s.bounds, &s.content_mask, s.color, s.order);
        }
        for s in &scene.subpixel_sprites {
            glyph(&s.tile, s.bounds, &s.content_mask, s.color, s.order);
        }
        LAST.with(|l| *l.borrow_mut() = Some(frame));
    }
}

impl PlatformHeadlessRenderer for RecordingRenderer {
    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        size: Size<DevicePixels>,
    ) -> gpui_kit::Result<image::RgbaImage> {
        self.record(scene);
        Ok(image::RgbaImage::new(size.width.0.max(1) as u32, 1))
    }

    fn render_scene(&mut self, scene: &Scene, _: Size<DevicePixels>) -> gpui_kit::Result<()> {
        self.record(scene);
        Ok(())
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.atlas.clone()
    }
}

/// A platform text system that remembers which character each glyph it shapes stands for and
/// which fonts are bold; everything else is the wrapped one's.
pub struct RecordingTextSystem {
    inner: Arc<dyn PlatformTextSystem>,
    chars: Mutex<HashMap<(FontId, GlyphId), char>>,
    weights: Mutex<HashMap<FontId, FontWeight>>,
}

impl RecordingTextSystem {
    pub fn new(inner: Arc<dyn PlatformTextSystem>) -> Self {
        Self {
            inner,
            chars: Mutex::default(),
            weights: Mutex::default(),
        }
    }

    fn char_of(&self, font: FontId, glyph: GlyphId) -> Option<char> {
        self.chars.lock().unwrap().get(&(font, glyph)).copied()
    }

    fn is_bold(&self, font: FontId) -> bool {
        (self.weights.lock().unwrap().get(&font)).is_some_and(|w| *w >= FontWeight::SEMIBOLD)
    }
}

impl PlatformTextSystem for RecordingTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> gpui_kit::Result<()> {
        self.inner.add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        self.inner.all_font_names()
    }

    fn font_id(&self, descriptor: &Font) -> gpui_kit::Result<FontId> {
        let id = self.inner.font_id(descriptor)?;
        self.weights.lock().unwrap().insert(id, descriptor.weight);
        Ok(id)
    }

    fn prewarm_fonts(&self, font_ids: &[FontId]) {
        self.inner.prewarm_fonts(font_ids);
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        self.inner.font_metrics(font_id)
    }

    fn typographic_bounds(
        &self,
        font_id: FontId,
        glyph_id: GlyphId,
    ) -> gpui_kit::Result<Bounds<f32>> {
        self.inner.typographic_bounds(font_id, glyph_id)
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> gpui_kit::Result<Size<f32>> {
        self.inner.advance(font_id, glyph_id)
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        let glyph = self.inner.glyph_for_char(font_id, ch)?;
        self.chars.lock().unwrap().insert((font_id, glyph), ch);
        Some(glyph)
    }

    fn glyph_raster_bounds(
        &self,
        params: &RenderGlyphParams,
    ) -> gpui_kit::Result<Bounds<DevicePixels>> {
        self.inner.glyph_raster_bounds(params)
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> gpui_kit::Result<(Size<DevicePixels>, Vec<u8>)> {
        self.inner.rasterize_glyph(params, raster_bounds)
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        let layout = self.inner.layout_line(text, font_size, runs);
        let mut chars = self.chars.lock().unwrap();
        for run in &layout.runs {
            for g in &run.glyphs {
                if let Some(ch) = text.get(g.index..).and_then(|t| t.chars().next()) {
                    chars.entry((run.font_id, g.id)).or_insert(ch);
                }
            }
        }
        layout
    }

    fn recommended_rendering_mode(&self, font_id: FontId, font_size: Pixels) -> TextRenderingMode {
        self.inner.recommended_rendering_mode(font_id, font_size)
    }

    fn glyph_dilation_for_color(&self, color: Hsla) -> u8 {
        self.inner.glyph_dilation_for_color(color)
    }
}
