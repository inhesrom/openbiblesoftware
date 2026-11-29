//! Design tokens (#221): the one place the interface's spacing, type sizes, corner radii,
//! stroke widths, elevations, control sizes and chrome colour roles are written down. Every
//! surface takes its measurements from here, mostly through the shared components in
//! [`crate::components`], so Tabs, panes, menus and windows look like one app. A test
//! (`design_tokens_tests.rs`) fails on a spacing, size or colour literal anywhere else in the
//! crate, with an allowlist for the few that are not part of the look.
//!
//! The values are [`obs_reading::tokens`], in plain points and RGB or RGBA; this module
//! re-exports them and gives the ones egui takes as egui types (`Vec2`, `Margin`, `Shadow`,
//! `Color32`).
//!
//! Page colours (the Resource text's ink, paper and Highlight tones) are the other colour
//! token set and live in [`crate::Palette`].

use egui::{Color32, CornerRadius, Margin, Shadow, Vec2, vec2};
use obs_reading::tokens as plain;

use crate::palette::to_color;

pub use obs_reading::tokens::{
    FILTER_DEFAULT, FILTER_PRESETS, HIGHLIGHT_PRESETS, alpha, motion, radius, scale, share, space,
    stroke, text,
};

/// A size token as egui's `Vec2`.
const fn v([x, y]: [f32; 2]) -> Vec2 {
    vec2(x, y)
}

/// An unmultiplied RGBA token as egui's `Color32`.
const fn rgba([r, g, b, a]: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

/// Control and row sizes, in points.
pub mod size {
    pub use obs_reading::tokens::size::*;

    use super::{Vec2, plain, v};

    /// A Layout card in the Layouts pane.
    pub const LAYOUT_CARD: Vec2 = v(plain::size::LAYOUT_CARD);
    /// A dialog window's default size.
    pub const DIALOG: Vec2 = v(plain::size::DIALOG);
    /// A small dialog window's default size.
    pub const DIALOG_SMALL: Vec2 = v(plain::size::DIALOG_SMALL);
}

/// Elevation: the shadows of things that float over the Workspace.
pub mod elevation {
    use super::{Shadow, plain, rgba};

    fn shadow(s: plain::elevation::Shadow) -> Shadow {
        Shadow {
            offset: s.offset,
            blur: s.blur,
            spread: s.spread,
            color: rgba(s.color),
        }
    }

    /// A window (a floating Tab, Fonts, Highlight styles).
    pub fn window(dark: bool) -> Shadow {
        shadow(plain::elevation::window(dark))
    }

    /// A popover, a menu or a Launcher pane.
    pub fn popup(dark: bool) -> Shadow {
        shadow(plain::elevation::popup(dark))
    }
}

/// Insets of frames, from the spacing scale.
pub mod inset {
    use super::{Margin, plain};

    const fn m([x, y]: [f32; 2]) -> Margin {
        Margin::symmetric(x as i8, y as i8)
    }

    /// A Tab's page: its content stands this far from the Panel's edge.
    pub const PAGE: Margin = m(plain::inset::PAGE);
    /// A card, a notice or a group on a page.
    pub const CARD: Margin = m(plain::inset::CARD);
    /// A notice: a one-line band washed in a colour role (an update, offline).
    pub const NOTICE: Margin = m(plain::inset::NOTICE);
    /// A popover or a menu.
    pub const POPOVER: Margin = m(plain::inset::POPOVER);
    /// A window.
    pub const WINDOW: Margin = m(plain::inset::WINDOW);
    /// A bar across a Tab (a header, the Find bar, a view switcher).
    pub const BAR: Margin = m(plain::inset::BAR);
    /// A chip's sides.
    pub const CHIP: Margin = m(plain::inset::CHIP);
    /// A band inside a Tab under its header (Search's views, a chart's controls).
    pub const BAND: Margin = m(plain::inset::BAND);
    /// The menu bar.
    pub const MENU_BAR: Margin = m(plain::inset::MENU_BAR);
    /// The Workspace around its Panels.
    pub const WORKSPACE: Margin = m(plain::inset::WORKSPACE);
}

/// Shorthand for [`CornerRadius`] from a radius token.
pub fn corner(r: f32) -> CornerRadius {
    CornerRadius::from(r)
}

/// The chrome's colour roles in one theme ([`obs_reading::tokens::Chrome`] in egui's colours).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chrome {
    pub dark: bool,
    /// A High contrast theme, or a Custom theme started from one (#224): text reads at WCAG
    /// AAA, the focus ring is heavy, borders and links show without colour.
    pub high_contrast: bool,
    pub shell: Color32,
    pub surface: Color32,
    pub field: Color32,
    pub rule: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub lapis: Color32,
    pub verdigris: Color32,
    pub violet: Color32,
    pub gilt: Color32,
    pub selection: Color32,
    pub hover: Color32,
    pub hover_rule: Color32,
    pub warn: Color32,
    /// The link chip of a Tab with no Link set.
    pub unlinked: Color32,
}

impl Chrome {
    const fn from_plain(c: plain::Chrome) -> Self {
        Self {
            dark: c.dark,
            high_contrast: c.high_contrast,
            shell: to_color(c.shell),
            surface: to_color(c.surface),
            field: to_color(c.field),
            rule: to_color(c.rule),
            ink: to_color(c.ink),
            muted: to_color(c.muted),
            lapis: to_color(c.lapis),
            verdigris: to_color(c.verdigris),
            violet: to_color(c.violet),
            gilt: to_color(c.gilt),
            selection: to_color(c.selection),
            hover: to_color(c.hover),
            hover_rule: to_color(c.hover_rule),
            warn: to_color(c.warn),
            unlinked: to_color(c.unlinked),
        }
    }
}

/// Cool linen surfaces, iron ink, lapis and verdigris (the Study desk, #13).
pub const LIGHT: Chrome = Chrome::from_plain(plain::LIGHT);
/// The same desk at night: slate surfaces, light ink, brighter accents.
pub const DARK: Chrome = Chrome::from_plain(plain::DARK);
/// High contrast on white (#224): black text, every text colour at 7:1 (WCAG AAA) on every
/// background, borders and the hover border at 3:1 or more so controls show their edges
/// without colour.
pub const HIGH_CONTRAST_LIGHT: Chrome = Chrome::from_plain(plain::HIGH_CONTRAST_LIGHT);
/// High contrast on black (#224): white text, light accents at 7:1 on every background.
pub const HIGH_CONTRAST_DARK: Chrome = Chrome::from_plain(plain::HIGH_CONTRAST_DARK);

/// The inks [`crate::theme::text_on`] chooses from for a label on a solid fill (with the
/// light theme's ink).
pub const INK_WHITE: Color32 = to_color(plain::INK_WHITE);
pub const INK_BLACK: Color32 = to_color(plain::INK_BLACK);

/// The Atlas's map colours in one theme (#150).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapColors {
    pub water: Color32,
    pub land: Color32,
    pub coast: Color32,
    pub river: Color32,
    /// Behind a place's label, so it reads over coast and river lines.
    pub halo: Color32,
}

impl MapColors {
    const fn from_plain(m: plain::MapColors) -> Self {
        Self {
            water: to_color(m.water),
            land: to_color(m.land),
            coast: to_color(m.coast),
            river: to_color(m.river),
            halo: rgba(m.halo),
        }
    }
}

pub const MAP_LIGHT: MapColors = MapColors::from_plain(plain::MAP_LIGHT);

pub const MAP_DARK: MapColors = MapColors::from_plain(plain::MAP_DARK);

/// Marks drawn on the reading page (#21, #63, #181) and their samples in the chrome, in ems
/// of the Resource text size with a floor in points, so they scale with the text.
pub mod mark {
    pub use obs_reading::tokens::mark::*;

    use super::{Vec2, plain, v};

    /// A Highlight's sample in the chrome: the band round "Rom 8:28".
    pub const SAMPLE_PAD: Vec2 = v(plain::mark::SAMPLE_PAD);
}

/// The Note margin (#210): Note cards in a column beside the reading pane's text.
pub use obs_reading::tokens::note_margin;

/// Charts and maps (the Timeline, the Atlas, Search's Chart and Grid): their geometry, and
/// how much of a colour role a mark takes when mixed into the field colour.
pub mod chart {
    pub use obs_reading::tokens::chart::*;

    use super::{Vec2, plain, v};

    /// A Search Grid's cell.
    pub const CELL: Vec2 = v(plain::chart::CELL);
}

/// A grid's gaps between columns and rows.
pub const GRID_SPACING: Vec2 = v(plain::GRID_SPACING);
/// A dense table's gaps (credits, licences).
pub const TABLE_SPACING: Vec2 = v(plain::TABLE_SPACING);

/// The item spacing every `Ui` starts with.
pub const ITEM_SPACING: Vec2 = v(plain::ITEM_SPACING);
/// A button's padding.
pub const BUTTON_PADDING: Vec2 = v(plain::BUTTON_PADDING);

#[cfg(test)]
#[path = "design_tokens_tests.rs"]
mod tests;
