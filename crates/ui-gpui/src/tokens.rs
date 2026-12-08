//! Design tokens (ADR 0015) for the GPUI UI: spacing, type sizes, corner radii, strokes,
//! elevations, insets, control sizes and the chrome's colour roles.
//!
//! The values are the egui app's (`obs_ui_egui::tokens` and `obs_ui_egui::Palette`). They are
//! copied, not shared, because those modules are written in egui's types and a GPUI-only build
//! compiles no egui; the one place they could both read from would be below the UI layer,
//! which is outside this crate. `tests/gpui/tokens.rs` checks every value here against the egui
//! one, so the two cannot drift: change a value in both places, or the test fails.

use gpui_kit::{BoxShadow, Hsla, Rgba, hsla, point, px};
use obs_engine::Rgb;

/// The spacing scale, in points.
pub mod space {
    pub const PX: f32 = 1.0;
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const S: f32 = 6.0;
    pub const M: f32 = 8.0;
    pub const L: f32 = 12.0;
    pub const XL: f32 = 16.0;
    pub const XXL: f32 = 24.0;
    pub const XXXL: f32 = 32.0;
}

/// The type scale, in points (the chrome; Resource text has its own size setting).
pub mod text {
    pub const CAPTION: f32 = 11.0;
    pub const SMALL: f32 = 12.0;
    pub const LABEL: f32 = 13.0;
    pub const BODY: f32 = 14.0;
    pub const SUBTITLE: f32 = 16.0;
    pub const TITLE: f32 = 20.0;
    pub const DISPLAY: f32 = 24.0;
    pub const MONO: f32 = 12.0;
    pub const LABEL_LINE: f32 = 18.0;
    pub const CAPTION_LINE: f32 = 15.0;
}

/// Corner radii, in points.
pub mod radius {
    pub const XS: f32 = 2.0;
    pub const S: f32 = 4.0;
    pub const M: f32 = 6.0;
    pub const L: f32 = 8.0;
    pub const XL: f32 = 10.0;
    pub const PILL: f32 = super::size::CHIP / 2.0;
}

/// Stroke widths, in points.
pub mod stroke {
    pub const HAIR: f32 = 1.0;
    pub const MEDIUM: f32 = 1.5;
    pub const THICK: f32 = 2.0;
    /// The keyboard focus ring in a High contrast theme (#224).
    pub const HEAVY: f32 = 3.0;
}

/// The marks drawn over Resource text (the egui app's `tokens::mark`, the parts #381 uses).
pub mod mark {
    /// A Find match's and a Highlight's band: this many ems tall round the line's middle.
    pub const BAND_EMS: f32 = 1.4;
    /// How far an underline sits above its line's bottom at the least, in points; and the
    /// thinnest a Highlight's line or box gets.
    pub const LINE_MIN: f32 = 1.5;
    /// A Background Highlight's corners, and a Note marker's (#382).
    pub const RADIUS: f32 = 1.5;
    /// Words this close (ems) on one line share one underline or box.
    pub const JOIN_EMS: f32 = 0.6;
    /// An Underline Highlight: how far above the band's bottom, and how thick.
    pub const UNDERLINE_DROP_EMS: f32 = 0.1;
    pub const UNDERLINE_EMS: f32 = 0.09;
    /// A Box Highlight's line.
    pub const BOX_EMS: f32 = 0.08;
    /// The gap between margin marks beside a verse number, and its floor in points.
    pub const GAP_EMS: f32 = 0.12;
    pub const GAP_MIN: f32 = 2.0;
    /// A margin mark's width, and its floor in points.
    pub const MARGIN_EMS: f32 = 0.16;
    pub const MARGIN_MIN: f32 = 2.5;
    /// A Note marker: a small card raised like a superscript.
    pub const NOTE_WIDTH_EMS: f32 = 0.42;
    pub const NOTE_HEIGHT_EMS: f32 = 0.48;
    /// Its two ruled lines, as fractions of its height.
    pub const NOTE_RULES: [f32; 2] = [0.38, 0.66];
    /// How far round a marker the pointer still hovers it.
    pub const HIT_SLOP: f32 = 3.0;
    /// A Highlight's sample in the chrome (an underline swatch's padding), in points.
    pub const SAMPLE_PAD: (f32, f32) = (3.0, 1.0);
    /// A Highlight style's swatch (the selection toolbar, the Filters menu), in fractions of
    /// its height: a Box's inset, an Underline's height above the bottom, a Text colour's
    /// letter.
    pub const SWATCH_INSET: f32 = 0.22;
    pub const SWATCH_UNDERLINE: f32 = 0.28;
    pub const SWATCH_LETTER: f32 = 0.7;
    /// The caret under a difference in Text Comparison (#393): its half-width and its rise, in
    /// ems and in half-widths.
    pub const CARET_EMS: f32 = 0.3;
    pub const CARET_RISE: f32 = 1.4;
}

/// Opacity factors for washes and tints.
pub mod alpha {
    pub const WASH: f32 = 0.12;
    pub const TINT: f32 = 0.2;
    pub const HALF: f32 = 0.5;
    pub const SOFT: f32 = 0.6;
    pub const STRONG: f32 = 0.75;
    /// The halo behind a map label, out of 255 (#150).
    pub const HALO: u8 = 210;
}

/// Control and row sizes, in points: the ones the shared components use.
pub mod size {
    pub const ICON_SMALL: f32 = 12.0;
    pub const ICON: f32 = 16.0;
    pub const ICON_LARGE: f32 = 18.0;
    pub const CONTROL: f32 = 28.0;
    pub const CONTROL_COMPACT: f32 = 22.0;
    pub const CHIP: f32 = 22.0;
    pub const ROW_COMPACT: f32 = 24.0;
    pub const ROW: f32 = 28.0;
    pub const TAB_BAR: f32 = 31.0;
    /// A Tab header narrower than this drops the title (#475).
    pub const HEADER_NARROW: f32 = 430.0;
    /// A Tab header's box (a reference, a Key, a filter), and in a narrow header (#475).
    pub const HEADER_BOX: f32 = 140.0;
    pub const HEADER_BOX_NARROW: f32 = 110.0;
    /// A Tab header's Resource chooser (the parallel resources' ComboBox, #475).
    pub const HEADER_CHOOSER: f32 = 72.0;
    /// The least room a Tab header shows its title in (#475).
    pub const HEADER_TITLE_MIN: f32 = 72.0;
    pub const SCROLLBAR: f32 = 10.0;
    pub const THUMB_MIN: f32 = 24.0;
    /// A Library row's drag handle, and a licence badge's height.
    pub const HANDLE: f32 = 22.0;
    pub const BADGE: f32 = 16.0;
    /// A field for a short number (a Reading plan's days, #147), and the narrowest a Library
    /// row's title gets (#302).
    pub const FIELD_NUMBER: f32 = 48.0;
    pub const TITLE_MIN: f32 = 120.0;
    /// A list in a dialog, before it scrolls.
    pub const LIST_MAX: f32 = 260.0;
    /// A row of two and of three lines (the Starter library's, Get Resources').
    pub const ROW_DOUBLE: f32 = 64.0;
    pub const ROW_TRIPLE: f32 = 80.0;
    /// A drop-down column (Get Resources' languages), and a column of names beside their
    /// controls (Keyboard shortcuts' commands, #396).
    pub const COLUMN: f32 = 300.0;
    /// A small dot or bar (a quote's bar in a Note line).
    pub const DOT: f32 = 3.0;
    pub const FIELD_NARROW: f32 = 120.0;
    pub const FIELD: f32 = 180.0;
    pub const FIELD_WIDE: f32 = 280.0;
    pub const PROSE: f32 = 460.0;
    pub const POPOVER: f32 = 360.0;
    /// The text column of a pop-up showing Resource text beside its marker (a Footnote).
    pub const POPOVER_TEXT: f32 = 340.0;
    /// A pop-up's room for its header and the window's edges (the tour's Coach marks want
    /// twice it under or over what they point at), and the shortest its scrolling text gets.
    pub const POPOVER_ROOM: f32 = 120.0;
    pub const POPOVER_BODY_MIN: f32 = 60.0;
    /// A disclosure triangle (the Contents pane's lines).
    pub const DISCLOSURE: f32 = 9.0;
    pub const TOAST_RISE: f32 = super::space::XXXL + super::space::XL;
    pub const DIALOG_WIDTH: f32 = 480.0;
    /// A dialog's room at most (width, height): an About Tab's Attribution is no taller.
    pub const DIALOG: (f32, f32) = (600.0, 400.0);
    /// A dialog with a long text in it (Report a problem's review, #219).
    pub const DIALOG_WIDE: f32 = 640.0;
    pub const MENU_COLUMN: f32 = 160.0;
    /// A short label column (the Find bar's count, the right-click menu's targets).
    pub const LABEL_COLUMN: f32 = 72.0;
    pub const LABEL_COLUMN_WIDE: f32 = 120.0;
    /// An appearance window's top, from the window's (#396).
    pub const DIALOG_TOP: f32 = 60.0;
    /// The window's height an appearance window's list leaves to its top, title and edges.
    pub const DIALOG_ROOM: f32 = 160.0;
    /// macOS (#297): the system's title bar, in its own points.
    pub const TITLE_BAR: f32 = 32.0;
    /// macOS (#297): from the window's left edge to past the traffic lights' zoom button, with
    /// the gap before the close button kept after it too, in the system's own points.
    pub const TRAFFIC_LIGHTS: f32 = 78.0;
    /// A toolbar Launcher button's height.
    pub const LAUNCHER: f32 = 30.0;
    pub const PAGE_MAX: f32 = 720.0;
    /// A drop-down list's height before it scrolls.
    pub const LIST_TALL: f32 = 400.0;
    /// A Search Tab at least this wide shows its sidebar by itself.
    pub const SIDEBAR_TAB: f32 = 640.0;
    /// A side list beside a map, chart or editor (the Search sidebar).
    pub const SIDE_LIST: f32 = 220.0;
    /// The narrowest text column Resource text is laid out in.
    pub use obs_reading::reading_tokens::size::TEXT_MIN;
}

/// Multiples of the Resource text size, for chrome drawn beside Resource text.
pub mod scale {
    /// A row of Resource text in a list (Search results, Analysis): its line spacing opened a
    /// little.
    pub const ROW_LINE: f32 = 1.2;
    /// A label drawn with Resource text, a little smaller than it (a Library hit's title).
    pub const LABEL: f32 = 0.85;
    /// A Lemma shown large (Word Info's headword).
    pub const HEADWORD: f32 = 1.9;
    /// A secondary line under a headword (a transliteration, a gloss).
    pub const SUBHEAD: f32 = 1.3;
    /// A Lemma in a list, a little larger than the text around it.
    pub const LEMMA: f32 = 1.15;
    /// A placeholder bar's length in ems, when the line's length is not known.
    pub const PLACEHOLDER_EMS: f32 = 8.0;
    /// A line's placeholder bar where its x-height will be (the egui `text_placeholder`): its
    /// top and its height, in lines.
    pub const PLACEHOLDER_TOP: f32 = 0.3;
    pub const PLACEHOLDER_HEIGHT: f32 = 0.35;
    /// The gap between paragraphs of Resource text in a preview (Copy verses, #154).
    pub const PARAGRAPH_GAP: f32 = 0.6;
    /// A blank line in a Note or a User guide page (the gap plain-text Notes have always had).
    pub const BLANK_LINE: f32 = 0.8;
    /// A Note's headings (levels 1 to 3; deeper ones are body size), and the room above one,
    /// in ems.
    pub const HEADINGS: [f32; 3] = [1.35, 1.2, 1.08];
    pub const HEADING_SPACE: f32 = 0.25;
}

/// Fractions of the room available.
pub mod share {
    /// A label column: at most this much of its row.
    pub const LABEL: f32 = 0.4;
    /// A side pane beside text (Contents): about a third.
    pub const SIDE_PANE: f32 = 0.36;
    /// The Fonts window's list: at most this much of the window's height (egui's
    /// `share::DIALOG`).
    pub const DIALOG: f32 = 0.75;
    /// A scrolling list or text inside a dialog: at most this much of the window's height.
    pub const LIST: f32 = 0.4;
}

/// The Search Tool's results views (#146).
pub mod chart {
    /// One row of bars (the Word Study's Occurrences by book), and a bar's inset from its row.
    pub const ROW: f32 = 18.0;
    pub const BAR_INSET: f32 = 3.0;
    /// A Search Chart's bar row, its label column and its longest bar.
    pub const BAR: f32 = 20.0;
    pub const BAR_LABEL: f32 = 130.0;
    pub const BAR_MAX: f32 = 640.0;
    /// A Search Grid's cell (width, height).
    pub const CELL: (f32, f32) = (64.0, 24.0);
    /// A Grid cell's heat: the faintest share of lapis a cell with a hit takes.
    pub const HEAT_MIN: f32 = 0.15;
    /// The Search Analysis table's fixed columns (Reference, Bible, Word, Lemma, Morphology;
    /// Context takes the rest), and its Context column at the least.
    pub const ANALYSIS_COLUMNS: [f32; 5] = [150.0, 64.0, 130.0, 120.0, 180.0];
    pub const ANALYSIS_CONTEXT_MIN: f32 = 260.0;
    /// The least each column (Context last) gives way to in a narrow Tab (#303).
    pub const ANALYSIS_COLUMNS_LEAST: [f32; 6] = [84.0, 48.0, 72.0, 72.0, 96.0, 120.0];

    /// The Timeline's axis (#185): the tick labels, the Eras' band; a tick's length into the
    /// axis and the room each tick label is given; a point Event's diamond (half its width).
    pub const TICKS: f32 = 20.0;
    pub const BAND: f32 = 22.0;
    pub const TICK: f32 = 5.0;
    pub const TICK_SPACING: f32 = 70.0;
    pub const DIAMOND: f32 = 4.5;
    /// The shortest an axis gets under its list.
    pub const AXIS_MIN: f32 = 120.0;
    /// A place marker's radius, a strong one's (named by the Verse or picked), and the gap
    /// to the ring round a picked one (#150).
    pub const MARKER: f32 = 5.0;
    pub const MARKER_STRONG: f32 = 6.5;
    pub const RING_GAP: f32 = 3.5;
    /// How near the pointer must be to a marker to hover or click it.
    pub const HIT: f32 = 10.0;
    /// The Factbook's map.
    pub const MINI_MAP: f32 = 240.0;
    /// The room round places when a map fits them.
    pub const MAP_FIT_PAD: f64 = 28.0;
    /// A map's share of a narrow Tab, above its place list.
    pub const MAP_SHARE: f32 = 0.62;
    /// Mixes into the field colour: an Era's shade over the rows, its band, a bar, a point
    /// Event, a grid line (each weak, then strong where the Passage names it).
    pub const SHADE: f32 = 0.05;
    pub const SHADE_STRONG: f32 = 0.1;
    pub const TINT: f32 = 0.16;
    pub const TINT_STRONG: f32 = 0.32;
    pub const POINT: f32 = 0.8;
    pub const GRID: f32 = 0.6;
}

/// The Atlas's map colours in one theme (#150).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapColors {
    pub water: Rgb,
    pub land: Rgb,
    pub coast: Rgb,
    pub river: Rgb,
    /// Behind a place's label, so it reads over coast and river lines (at [`alpha::HALO`]).
    pub halo: Rgb,
}

pub const MAP_LIGHT: MapColors = MapColors {
    water: c(203, 220, 230),
    land: c(240, 235, 221),
    coast: c(140, 150, 150),
    river: c(120, 160, 192),
    halo: c(255, 255, 253),
};

pub const MAP_DARK: MapColors = MapColors {
    water: c(27, 38, 50),
    land: c(55, 58, 52),
    coast: c(98, 108, 108),
    river: c(68, 106, 138),
    halo: c(40, 45, 50),
};

/// Insets of frames, as (horizontal, vertical) points.
pub mod inset {
    use super::space;
    pub const PAGE: (f32, f32) = (space::XL, space::L);
    pub const CARD: (f32, f32) = (space::L, space::L);
    pub const NOTICE: (f32, f32) = (space::L, space::S);
    pub const POPOVER: (f32, f32) = (space::M, space::M);
    pub const WINDOW: (f32, f32) = (space::L, space::L);
    pub const BAR: (f32, f32) = (space::M, space::XS);
    pub const CHIP: (f32, f32) = (space::S, 0.0);
    pub const BAND: (f32, f32) = (space::L, space::XS);
    pub const MENU_BAR: (f32, f32) = (space::L, space::S);
    pub const WORKSPACE: (f32, f32) = (space::M, space::M);
}

/// Elevation: the shadows of things that float over the Workspace, as egui's `Shadow`
/// (offset y, blur, black alpha out of 255 in a light and a dark theme).
pub mod elevation {
    /// A window: offset 8, blur 24, alpha 34 light / 90 dark.
    pub const WINDOW: (f32, f32, u8, u8) = (8.0, 24.0, 34, 90);
    /// A popover, menu or Launcher pane: offset 6, blur 18, alpha 30 light / 80 dark.
    pub const POPUP: (f32, f32, u8, u8) = (6.0, 18.0, 30, 80);
}

/// A shadow from an [`elevation`] token.
pub fn shadow(token: (f32, f32, u8, u8), dark: bool) -> Vec<BoxShadow> {
    let (y, blur, light_alpha, dark_alpha) = token;
    let a = if dark { dark_alpha } else { light_alpha };
    vec![BoxShadow {
        color: hsla(0.0, 0.0, 0.0, f32::from(a) / 255.0),
        offset: point(px(0.0), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.0),
        inset: false,
    }]
}

/// Motion (#225): how long each kind of movement takes, in seconds.
pub mod motion {
    pub const POPOVER: f64 = 0.12;
    pub const POPOVER_SCALE: f32 = 0.96;
    pub const PANEL: f64 = 0.18;
    pub const JUMP: f64 = 0.28;
    pub const SCROLL: f64 = 0.14;
    pub const FLASH: f64 = 1.2;
    pub const SHIMMER: f64 = 1.4;
}

/// A colour of a token, as GPUI draws it.
pub fn rgba(c: Rgb) -> Rgba {
    let [r, g, b] = c.0;
    Rgba {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: 1.0,
    }
}

/// A colour of a token with an opacity factor (an [`alpha`] token).
pub fn with_alpha(c: Rgb, a: f32) -> Hsla {
    let mut h: Hsla = rgba(c).into();
    h.a = a;
    h
}

/// The chrome's colour roles in one theme (the egui app's `tokens::Chrome`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chrome {
    pub dark: bool,
    pub high_contrast: bool,
    pub shell: Rgb,
    pub surface: Rgb,
    pub field: Rgb,
    pub rule: Rgb,
    pub ink: Rgb,
    pub muted: Rgb,
    pub lapis: Rgb,
    pub verdigris: Rgb,
    pub violet: Rgb,
    pub gilt: Rgb,
    pub selection: Rgb,
    pub hover: Rgb,
    pub hover_rule: Rgb,
    pub warn: Rgb,
    pub unlinked: Rgb,
}

const fn c(r: u8, g: u8, b: u8) -> Rgb {
    Rgb::new(r, g, b)
}

/// Cool linen surfaces, iron ink, lapis and verdigris (the Study desk, #13).
pub const LIGHT: Chrome = Chrome {
    dark: false,
    high_contrast: false,
    shell: c(232, 236, 235),
    surface: c(244, 246, 244),
    field: c(255, 255, 253),
    rule: c(205, 213, 211),
    ink: c(32, 38, 41),
    muted: c(80, 91, 96),
    lapis: c(45, 78, 134),
    verdigris: c(36, 104, 94),
    violet: c(112, 79, 145),
    gilt: c(150, 112, 30),
    selection: c(211, 224, 244),
    hover: c(226, 235, 247),
    hover_rule: c(166, 184, 211),
    warn: c(150, 60, 30),
    unlinked: c(154, 162, 164),
};

/// The same desk at night.
pub const DARK: Chrome = Chrome {
    dark: true,
    high_contrast: false,
    shell: c(24, 27, 30),
    surface: c(33, 37, 41),
    field: c(40, 45, 50),
    rule: c(58, 64, 70),
    ink: c(222, 226, 228),
    muted: c(160, 170, 176),
    lapis: c(132, 168, 226),
    verdigris: c(96, 184, 168),
    violet: c(160, 128, 200),
    gilt: c(206, 168, 88),
    selection: c(28, 44, 74),
    hover: c(48, 56, 66),
    hover_rule: c(84, 104, 136),
    warn: c(232, 140, 100),
    unlinked: c(104, 112, 118),
};

/// High contrast on white (#224).
pub const HIGH_CONTRAST_LIGHT: Chrome = Chrome {
    dark: false,
    high_contrast: true,
    shell: c(242, 242, 242),
    surface: c(255, 255, 255),
    field: c(255, 255, 255),
    rule: c(64, 64, 64),
    ink: c(0, 0, 0),
    muted: c(51, 51, 51),
    lapis: c(0, 51, 153),
    verdigris: c(0, 70, 60),
    violet: c(80, 0, 130),
    gilt: c(110, 80, 0),
    selection: c(210, 228, 255),
    hover: c(230, 240, 255),
    hover_rule: c(0, 0, 0),
    warn: c(130, 20, 0),
    unlinked: c(70, 70, 70),
};

/// High contrast on black (#224).
pub const HIGH_CONTRAST_DARK: Chrome = Chrome {
    dark: true,
    high_contrast: true,
    shell: c(0, 0, 0),
    surface: c(18, 18, 18),
    field: c(28, 28, 28),
    rule: c(180, 180, 180),
    ink: c(255, 255, 255),
    muted: c(220, 220, 220),
    lapis: c(160, 200, 255),
    verdigris: c(110, 220, 190),
    violet: c(200, 170, 255),
    gilt: c(240, 200, 80),
    selection: c(20, 40, 100),
    hover: c(40, 48, 64),
    hover_rule: c(255, 255, 255),
    warn: c(255, 170, 140),
    unlinked: c(150, 150, 150),
};

/// The page's colours in one Page tone (the egui app's `Palette`: page and ink, which the
/// chrome's reading surfaces use; the Highlight tones stay with the reading pane, #380).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub page: Rgb,
    pub ink: Rgb,
    pub verse_number: Rgb,
    pub link: Rgb,
}

pub const PAPER: Page = Page {
    page: c(250, 251, 248),
    ink: c(32, 38, 41),
    verse_number: c(110, 82, 26),
    link: c(38, 68, 122),
};

pub const SEPIA: Page = Page {
    page: c(244, 236, 216),
    ink: c(56, 44, 30),
    verse_number: c(104, 72, 24),
    link: c(40, 66, 112),
};

pub const PAGE_DARK: Page = Page {
    page: c(22, 22, 24),
    ink: c(228, 226, 220),
    verse_number: c(214, 192, 142),
    link: c(164, 198, 248),
};

pub const PAPER_HIGH_CONTRAST: Page = Page {
    page: c(255, 255, 255),
    ink: c(0, 0, 0),
    verse_number: c(100, 60, 0),
    link: c(0, 51, 153),
};

pub const SEPIA_HIGH_CONTRAST: Page = Page {
    page: c(250, 240, 215),
    ink: c(30, 20, 0),
    verse_number: c(90, 50, 0),
    link: c(0, 45, 130),
};

pub const DARK_HIGH_CONTRAST: Page = Page {
    page: c(0, 0, 0),
    ink: c(255, 255, 255),
    verse_number: c(240, 210, 150),
    link: c(170, 210, 255),
};

/// The page of a resolved Page tone (`Auto` reads as Paper), High contrast or not (the egui
/// app's `Palette::for_theme`).
pub fn page_for(tone: obs_engine::PageTone, high_contrast: bool) -> Page {
    use obs_engine::PageTone;
    match (tone, high_contrast) {
        (PageTone::Sepia, false) => SEPIA,
        (PageTone::Dark, false) => PAGE_DARK,
        (PageTone::Paper | PageTone::Auto, false) => PAPER,
        (PageTone::Sepia, true) => SEPIA_HIGH_CONTRAST,
        (PageTone::Dark, true) => DARK_HIGH_CONTRAST,
        (PageTone::Paper | PageTone::Auto, true) => PAPER_HIGH_CONTRAST,
    }
}

/// The window the app opens at (points), as the egui app's `main_viewport`.
pub const WINDOW_WIDTH: f32 = 1280.0;
pub const WINDOW_HEIGHT: f32 = 800.0;

/// The title bar's height (points): `size::CONTROL` plus the menu bar's vertical inset.
pub const TITLE_BAR_HEIGHT: f32 = size::CONTROL + 2.0 * inset::MENU_BAR.1;

/// Colours offered beside a Highlight style's hex field (#181), the egui
/// `tokens::HIGHLIGHT_PRESETS`: the built-ins' and a few strong ones for lines, boxes and text.
pub const HIGHLIGHT_PRESETS: [(&str, obs_engine::Rgb); 12] = [
    ("Yellow", obs_engine::Rgb::new(255, 236, 140)),
    ("Green", obs_engine::Rgb::new(200, 238, 190)),
    ("Blue", obs_engine::Rgb::new(196, 222, 250)),
    ("Pink", obs_engine::Rgb::new(250, 206, 224)),
    ("Orange", obs_engine::Rgb::new(255, 214, 170)),
    ("Lavender", obs_engine::Rgb::new(222, 210, 250)),
    ("Gold", obs_engine::Rgb::new(201, 162, 39)),
    ("Red", obs_engine::Rgb::new(200, 40, 40)),
    ("Teal", obs_engine::Rgb::new(20, 130, 120)),
    ("Navy", obs_engine::Rgb::new(40, 70, 150)),
    ("Purple", obs_engine::Rgb::new(120, 60, 160)),
    ("Brown", obs_engine::Rgb::new(130, 80, 40)),
];

/// Colours offered beside a Visual filter's hex field (#211), the egui
/// `tokens::FILTER_PRESETS`: strong ones for text, lines and boxes, then Highlight backgrounds.
pub const FILTER_PRESETS: [(&str, obs_engine::Rgb); 8] = [
    ("Red", obs_engine::Rgb::new(200, 40, 40)),
    ("Gold", obs_engine::Rgb::new(201, 162, 39)),
    ("Teal", obs_engine::Rgb::new(20, 130, 120)),
    ("Navy", obs_engine::Rgb::new(40, 70, 150)),
    ("Purple", obs_engine::Rgb::new(120, 60, 160)),
    ("Yellow", FILTER_DEFAULT),
    ("Green", obs_engine::Rgb::new(200, 238, 190)),
    ("Blue", obs_engine::Rgb::new(196, 222, 250)),
];

/// A new Visual filter's colour: the yellow Highlight background.
pub const FILTER_DEFAULT: obs_engine::Rgb = obs_engine::Rgb::new(255, 236, 140);
