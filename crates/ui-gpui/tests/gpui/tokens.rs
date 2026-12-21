//! The GPUI tokens are the egui app's (ADR 0015): every value copied into
//! `obs_ui_gpui::tokens` must equal the one in `obs_ui_egui::tokens` / `Palette`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use obs_engine::{CustomTheme, PageTone, Rgb, Theme, ThemeRole};
use obs_ui_egui::tokens as e;
use obs_ui_gpui::theme::{self, Look};
use obs_ui_gpui::tokens as g;

macro_rules! from_egui {
    ($c:expr) => {{
        let c = $c;
        Rgb::new(c.r(), c.g(), c.b())
    }};
}

fn chrome_of(c: &e::Chrome) -> g::Chrome {
    g::Chrome {
        dark: c.dark,
        high_contrast: c.high_contrast,
        shell: from_egui!(c.shell),
        surface: from_egui!(c.surface),
        field: from_egui!(c.field),
        rule: from_egui!(c.rule),
        ink: from_egui!(c.ink),
        muted: from_egui!(c.muted),
        lapis: from_egui!(c.lapis),
        verdigris: from_egui!(c.verdigris),
        violet: from_egui!(c.violet),
        gilt: from_egui!(c.gilt),
        selection: from_egui!(c.selection),
        hover: from_egui!(c.hover),
        hover_rule: from_egui!(c.hover_rule),
        warn: from_egui!(c.warn),
        unlinked: from_egui!(c.unlinked),
    }
}

#[test]
fn chromes_equal_the_egui_ones() {
    assert_eq!(g::LIGHT, chrome_of(&e::LIGHT));
    assert_eq!(g::DARK, chrome_of(&e::DARK));
    assert_eq!(g::HIGH_CONTRAST_LIGHT, chrome_of(&e::HIGH_CONTRAST_LIGHT));
    assert_eq!(g::HIGH_CONTRAST_DARK, chrome_of(&e::HIGH_CONTRAST_DARK));
}

#[test]
fn pages_equal_the_egui_palettes() {
    use obs_ui_egui::Palette;
    for (tone, hc) in [
        (PageTone::Paper, false),
        (PageTone::Sepia, false),
        (PageTone::Dark, false),
        (PageTone::Paper, true),
        (PageTone::Sepia, true),
        (PageTone::Dark, true),
    ] {
        let p = Palette::for_theme(tone, hc);
        let ours = g::page_for(tone, hc);
        assert_eq!(ours.page, from_egui!(p.page), "{tone:?} {hc}");
        assert_eq!(ours.ink, from_egui!(p.ink), "{tone:?} {hc}");
        assert_eq!(
            ours.verse_number,
            from_egui!(p.verse_number),
            "{tone:?} {hc}"
        );
        assert_eq!(ours.link, from_egui!(p.link), "{tone:?} {hc}");
    }
}

#[test]
fn measurements_equal_the_egui_ones() {
    let pairs: &[(&str, f32, f32)] = &[
        ("space::PX", g::space::PX, e::space::PX),
        ("space::XXS", g::space::XXS, e::space::XXS),
        ("space::XS", g::space::XS, e::space::XS),
        ("space::S", g::space::S, e::space::S),
        ("space::M", g::space::M, e::space::M),
        ("space::L", g::space::L, e::space::L),
        ("space::XL", g::space::XL, e::space::XL),
        ("space::XXL", g::space::XXL, e::space::XXL),
        ("space::XXXL", g::space::XXXL, e::space::XXXL),
        ("text::CAPTION", g::text::CAPTION, e::text::CAPTION),
        ("text::SMALL", g::text::SMALL, e::text::SMALL),
        ("text::LABEL", g::text::LABEL, e::text::LABEL),
        ("text::BODY", g::text::BODY, e::text::BODY),
        ("text::SUBTITLE", g::text::SUBTITLE, e::text::SUBTITLE),
        ("text::TITLE", g::text::TITLE, e::text::TITLE),
        ("text::DISPLAY", g::text::DISPLAY, e::text::DISPLAY),
        ("text::MONO", g::text::MONO, e::text::MONO),
        ("text::LABEL_LINE", g::text::LABEL_LINE, e::text::LABEL_LINE),
        (
            "text::CAPTION_LINE",
            g::text::CAPTION_LINE,
            e::text::CAPTION_LINE,
        ),
        ("radius::XS", g::radius::XS, e::radius::XS),
        ("radius::S", g::radius::S, e::radius::S),
        ("radius::M", g::radius::M, e::radius::M),
        ("radius::L", g::radius::L, e::radius::L),
        ("radius::XL", g::radius::XL, e::radius::XL),
        ("radius::PILL", g::radius::PILL, e::radius::PILL),
        ("stroke::HAIR", g::stroke::HAIR, e::stroke::HAIR),
        ("stroke::MEDIUM", g::stroke::MEDIUM, e::stroke::MEDIUM),
        ("stroke::THICK", g::stroke::THICK, e::stroke::THICK),
        ("stroke::HEAVY", g::stroke::HEAVY, e::stroke::HEAVY),
        ("alpha::WASH", g::alpha::WASH, e::alpha::WASH),
        ("alpha::TINT", g::alpha::TINT, e::alpha::TINT),
        ("alpha::HALF", g::alpha::HALF, e::alpha::HALF),
        ("alpha::SOFT", g::alpha::SOFT, e::alpha::SOFT),
        ("alpha::STRONG", g::alpha::STRONG, e::alpha::STRONG),
        ("size::ICON_SMALL", g::size::ICON_SMALL, e::size::ICON_SMALL),
        ("size::ICON", g::size::ICON, e::size::ICON),
        ("size::ICON_LARGE", g::size::ICON_LARGE, e::size::ICON_LARGE),
        ("size::CONTROL", g::size::CONTROL, e::size::CONTROL),
        (
            "size::CONTROL_COMPACT",
            g::size::CONTROL_COMPACT,
            e::size::CONTROL_COMPACT,
        ),
        ("size::CHIP", g::size::CHIP, e::size::CHIP),
        (
            "size::ROW_COMPACT",
            g::size::ROW_COMPACT,
            e::size::ROW_COMPACT,
        ),
        ("size::ROW", g::size::ROW, e::size::ROW),
        ("size::TAB_BAR", g::size::TAB_BAR, e::size::TAB_BAR),
        (
            "size::HEADER_NARROW",
            g::size::HEADER_NARROW,
            e::size::HEADER_NARROW,
        ),
        ("size::HEADER_BOX", g::size::HEADER_BOX, e::size::HEADER_BOX),
        (
            "size::HEADER_BOX_NARROW",
            g::size::HEADER_BOX_NARROW,
            e::size::HEADER_BOX_NARROW,
        ),
        (
            "size::HEADER_CHOOSER",
            g::size::HEADER_CHOOSER,
            e::size::HEADER_CHOOSER,
        ),
        (
            "size::HEADER_TITLE_MIN",
            g::size::HEADER_TITLE_MIN,
            e::size::HEADER_TITLE_MIN,
        ),
        ("size::SCROLLBAR", g::size::SCROLLBAR, e::size::SCROLLBAR),
        ("size::THUMB_MIN", g::size::THUMB_MIN, e::size::THUMB_MIN),
        ("size::HANDLE", g::size::HANDLE, e::size::HANDLE),
        ("size::BADGE", g::size::BADGE, e::size::BADGE),
        (
            "size::FIELD_NUMBER",
            g::size::FIELD_NUMBER,
            e::size::FIELD_NUMBER,
        ),
        ("size::TITLE_MIN", g::size::TITLE_MIN, e::size::TITLE_MIN),
        ("size::LIST_MAX", g::size::LIST_MAX, e::size::LIST_MAX),
        ("size::ROW_DOUBLE", g::size::ROW_DOUBLE, e::size::ROW_DOUBLE),
        ("size::ROW_TRIPLE", g::size::ROW_TRIPLE, e::size::ROW_TRIPLE),
        ("size::COLUMN", g::size::COLUMN, e::size::COLUMN),
        ("size::DIALOG.x", g::size::DIALOG.0, e::size::DIALOG.x),
        ("size::DIALOG.y", g::size::DIALOG.1, e::size::DIALOG.y),
        (
            "size::FIELD_NARROW",
            g::size::FIELD_NARROW,
            e::size::FIELD_NARROW,
        ),
        ("size::FIELD", g::size::FIELD, e::size::FIELD),
        ("size::FIELD_WIDE", g::size::FIELD_WIDE, e::size::FIELD_WIDE),
        ("size::PROSE", g::size::PROSE, e::size::PROSE),
        (
            "size::TWO_COLUMNS",
            g::size::TWO_COLUMNS,
            e::size::TWO_COLUMNS,
        ),
        ("size::POPOVER", g::size::POPOVER, e::size::POPOVER),
        (
            "size::POPOVER_TEXT",
            g::size::POPOVER_TEXT,
            e::size::POPOVER_TEXT,
        ),
        (
            "size::POPOVER_ROOM",
            g::size::POPOVER_ROOM,
            e::size::POPOVER_ROOM,
        ),
        (
            "size::POPOVER_BODY_MIN",
            g::size::POPOVER_BODY_MIN,
            e::size::POPOVER_BODY_MIN,
        ),
        ("size::DISCLOSURE", g::size::DISCLOSURE, e::size::DISCLOSURE),
        ("size::TOAST_RISE", g::size::TOAST_RISE, e::size::TOAST_RISE),
        (
            "size::DIALOG_WIDTH",
            g::size::DIALOG_WIDTH,
            e::size::DIALOG_WIDTH,
        ),
        (
            "size::MENU_COLUMN",
            g::size::MENU_COLUMN,
            e::size::MENU_COLUMN,
        ),
        ("size::PAGE_MAX", g::size::PAGE_MAX, e::size::PAGE_MAX),
        (
            "size::LABEL_COLUMN",
            g::size::LABEL_COLUMN,
            e::size::LABEL_COLUMN,
        ),
        (
            "size::LABEL_COLUMN_WIDE",
            g::size::LABEL_COLUMN_WIDE,
            e::size::LABEL_COLUMN_WIDE,
        ),
        ("size::DIALOG_TOP", g::size::DIALOG_TOP, e::size::DIALOG_TOP),
        (
            "size::DIALOG_ROOM",
            g::size::DIALOG_ROOM,
            e::size::DIALOG_ROOM,
        ),
        ("size::LIST_TALL", g::size::LIST_TALL, e::size::LIST_TALL),
        (
            "size::SIDEBAR_TAB",
            g::size::SIDEBAR_TAB,
            e::size::SIDEBAR_TAB,
        ),
        ("size::SIDE_LIST", g::size::SIDE_LIST, e::size::SIDE_LIST),
        ("size::TEXT_MIN", g::size::TEXT_MIN, e::size::TEXT_MIN),
        ("scale::ROW_LINE", g::scale::ROW_LINE, e::scale::ROW_LINE),
        ("scale::LABEL", g::scale::LABEL, e::scale::LABEL),
        ("scale::HEADWORD", g::scale::HEADWORD, e::scale::HEADWORD),
        ("scale::SUBHEAD", g::scale::SUBHEAD, e::scale::SUBHEAD),
        ("scale::LEMMA", g::scale::LEMMA, e::scale::LEMMA),
        (
            "scale::PLACEHOLDER_EMS",
            g::scale::PLACEHOLDER_EMS,
            e::scale::PLACEHOLDER_EMS,
        ),
        ("chart::ROW", g::chart::ROW, e::chart::ROW),
        (
            "scale::PARAGRAPH_GAP",
            g::scale::PARAGRAPH_GAP,
            e::scale::PARAGRAPH_GAP,
        ),
        (
            "scale::BLANK_LINE",
            g::scale::BLANK_LINE,
            e::scale::BLANK_LINE,
        ),
        (
            "scale::HEADING_SPACE",
            g::scale::HEADING_SPACE,
            e::scale::HEADING_SPACE,
        ),
        (
            "scale::HEADINGS[0]",
            g::scale::HEADINGS[0],
            e::scale::HEADINGS[0],
        ),
        (
            "scale::HEADINGS[1]",
            g::scale::HEADINGS[1],
            e::scale::HEADINGS[1],
        ),
        (
            "scale::HEADINGS[2]",
            g::scale::HEADINGS[2],
            e::scale::HEADINGS[2],
        ),
        ("size::DOT", g::size::DOT, e::size::DOT),
        ("share::LABEL", g::share::LABEL, e::share::LABEL),
        ("share::LIST", g::share::LIST, e::share::LIST),
        (
            "size::DIALOG_WIDE",
            g::size::DIALOG_WIDE,
            e::size::DIALOG_WIDE,
        ),
        ("chart::BAR_INSET", g::chart::BAR_INSET, e::chart::BAR_INSET),
        ("chart::BAR", g::chart::BAR, e::chart::BAR),
        ("chart::BAR_LABEL", g::chart::BAR_LABEL, e::chart::BAR_LABEL),
        ("chart::BAR_MAX", g::chart::BAR_MAX, e::chart::BAR_MAX),
        ("chart::CELL.x", g::chart::CELL.0, e::chart::CELL.x),
        ("chart::CELL.y", g::chart::CELL.1, e::chart::CELL.y),
        ("chart::HEAT_MIN", g::chart::HEAT_MIN, e::chart::HEAT_MIN),
        (
            "chart::ANALYSIS_CONTEXT_MIN",
            g::chart::ANALYSIS_CONTEXT_MIN,
            e::chart::ANALYSIS_CONTEXT_MIN,
        ),
        ("mark::BAND_EMS", g::mark::BAND_EMS, e::mark::BAND_EMS),
        ("mark::LINE_MIN", g::mark::LINE_MIN, e::mark::LINE_MIN),
        ("mark::HIT_SLOP", g::mark::HIT_SLOP, e::mark::HIT_SLOP),
        ("share::SIDE_PANE", g::share::SIDE_PANE, e::share::SIDE_PANE),
        ("share::DIALOG", g::share::DIALOG, e::share::DIALOG),
        ("mark::RADIUS", g::mark::RADIUS, e::mark::RADIUS),
        ("mark::JOIN_EMS", g::mark::JOIN_EMS, e::mark::JOIN_EMS),
        (
            "mark::UNDERLINE_DROP_EMS",
            g::mark::UNDERLINE_DROP_EMS,
            e::mark::UNDERLINE_DROP_EMS,
        ),
        (
            "mark::UNDERLINE_EMS",
            g::mark::UNDERLINE_EMS,
            e::mark::UNDERLINE_EMS,
        ),
        ("mark::BOX_EMS", g::mark::BOX_EMS, e::mark::BOX_EMS),
        ("mark::CARET_EMS", g::mark::CARET_EMS, e::mark::CARET_EMS),
        ("mark::CARET_RISE", g::mark::CARET_RISE, e::mark::CARET_RISE),
        ("mark::GAP_EMS", g::mark::GAP_EMS, e::mark::GAP_EMS),
        ("mark::GAP_MIN", g::mark::GAP_MIN, e::mark::GAP_MIN),
        ("mark::MARGIN_EMS", g::mark::MARGIN_EMS, e::mark::MARGIN_EMS),
        ("mark::MARGIN_MIN", g::mark::MARGIN_MIN, e::mark::MARGIN_MIN),
        (
            "mark::NOTE_WIDTH_EMS",
            g::mark::NOTE_WIDTH_EMS,
            e::mark::NOTE_WIDTH_EMS,
        ),
        (
            "mark::NOTE_HEIGHT_EMS",
            g::mark::NOTE_HEIGHT_EMS,
            e::mark::NOTE_HEIGHT_EMS,
        ),
        (
            "mark::SWATCH_INSET",
            g::mark::SWATCH_INSET,
            e::mark::SWATCH_INSET,
        ),
        (
            "mark::SWATCH_UNDERLINE",
            g::mark::SWATCH_UNDERLINE,
            e::mark::SWATCH_UNDERLINE,
        ),
        (
            "mark::SWATCH_LETTER",
            g::mark::SWATCH_LETTER,
            e::mark::SWATCH_LETTER,
        ),
    ];
    for (name, ours, theirs) in pairs {
        assert_eq!(ours, theirs, "{name}");
    }
    assert_eq!(g::chart::ANALYSIS_COLUMNS, e::chart::ANALYSIS_COLUMNS);
    assert_eq!(
        g::chart::ANALYSIS_COLUMNS_LEAST,
        e::chart::ANALYSIS_COLUMNS_LEAST
    );
    assert_eq!(g::mark::NOTE_RULES, e::mark::NOTE_RULES, "mark::NOTE_RULES");
    // The Atlas and the Timeline (#392).
    for (name, ours, theirs) in [
        ("chart::TICKS", g::chart::TICKS, e::chart::TICKS),
        ("chart::BAND", g::chart::BAND, e::chart::BAND),
        ("chart::TICK", g::chart::TICK, e::chart::TICK),
        (
            "chart::TICK_SPACING",
            g::chart::TICK_SPACING,
            e::chart::TICK_SPACING,
        ),
        ("chart::DIAMOND", g::chart::DIAMOND, e::chart::DIAMOND),
        ("chart::AXIS_MIN", g::chart::AXIS_MIN, e::chart::AXIS_MIN),
        ("chart::MARKER", g::chart::MARKER, e::chart::MARKER),
        (
            "chart::MARKER_STRONG",
            g::chart::MARKER_STRONG,
            e::chart::MARKER_STRONG,
        ),
        ("chart::RING_GAP", g::chart::RING_GAP, e::chart::RING_GAP),
        ("chart::HIT", g::chart::HIT, e::chart::HIT),
        ("chart::MINI_MAP", g::chart::MINI_MAP, e::chart::MINI_MAP),
        ("chart::MAP_SHARE", g::chart::MAP_SHARE, e::chart::MAP_SHARE),
        ("chart::SHADE", g::chart::SHADE, e::chart::SHADE),
        (
            "chart::SHADE_STRONG",
            g::chart::SHADE_STRONG,
            e::chart::SHADE_STRONG,
        ),
        ("chart::TINT", g::chart::TINT, e::chart::TINT),
        (
            "chart::TINT_STRONG",
            g::chart::TINT_STRONG,
            e::chart::TINT_STRONG,
        ),
        ("chart::POINT", g::chart::POINT, e::chart::POINT),
        ("chart::GRID", g::chart::GRID, e::chart::GRID),
    ] {
        assert_eq!(ours, theirs, "{name}");
    }
    assert_eq!(
        g::chart::MAP_FIT_PAD,
        e::chart::MAP_FIT_PAD,
        "chart::MAP_FIT_PAD"
    );
    assert_eq!(g::alpha::HALO, e::alpha::HALO, "alpha::HALO");
    assert_eq!(
        g::mark::SAMPLE_PAD,
        (e::mark::SAMPLE_PAD.x, e::mark::SAMPLE_PAD.y),
        "mark::SAMPLE_PAD"
    );
}

/// The Atlas's map colours (#150, #392): the halo's colour, its opacity being `alpha::HALO`.
#[test]
fn map_colours_equal_the_egui_ones() {
    for (ours, theirs) in [(g::MAP_LIGHT, e::MAP_LIGHT), (g::MAP_DARK, e::MAP_DARK)] {
        assert_eq!(ours.water, from_egui!(theirs.water));
        assert_eq!(ours.land, from_egui!(theirs.land));
        assert_eq!(ours.coast, from_egui!(theirs.coast));
        assert_eq!(ours.river, from_egui!(theirs.river));
        let [r, g_, b, a] = theirs.halo.to_srgba_unmultiplied();
        assert_eq!(ours.halo, Rgb::new(r, g_, b));
        assert_eq!(a, g::alpha::HALO);
    }
}

#[test]
fn insets_motion_and_elevation_equal_the_egui_ones() {
    for (name, ours, theirs) in [
        ("PAGE", g::inset::PAGE, e::inset::PAGE),
        ("CARD", g::inset::CARD, e::inset::CARD),
        ("NOTICE", g::inset::NOTICE, e::inset::NOTICE),
        ("POPOVER", g::inset::POPOVER, e::inset::POPOVER),
        ("WINDOW", g::inset::WINDOW, e::inset::WINDOW),
        ("BAR", g::inset::BAR, e::inset::BAR),
        ("CHIP", g::inset::CHIP, e::inset::CHIP),
        ("BAND", g::inset::BAND, e::inset::BAND),
        ("MENU_BAR", g::inset::MENU_BAR, e::inset::MENU_BAR),
        ("WORKSPACE", g::inset::WORKSPACE, e::inset::WORKSPACE),
    ] {
        assert_eq!(
            (ours.0 as i8, ours.1 as i8, ours.0 as i8, ours.1 as i8),
            (theirs.left, theirs.top, theirs.right, theirs.bottom),
            "inset::{name}"
        );
    }
    assert_eq!(g::motion::POPOVER, e::motion::POPOVER);
    assert_eq!(g::motion::POPOVER_SCALE, e::motion::POPOVER_SCALE);
    assert_eq!(g::motion::PANEL, e::motion::PANEL);
    assert_eq!(g::motion::JUMP, e::motion::JUMP);
    assert_eq!(g::motion::SCROLL, e::motion::SCROLL);
    assert_eq!(g::motion::FLASH, e::motion::FLASH);
    assert_eq!(g::motion::SHIMMER, e::motion::SHIMMER);
    for dark in [false, true] {
        for (ours, theirs) in [
            (g::elevation::WINDOW, e::elevation::window(dark)),
            (g::elevation::POPUP, e::elevation::popup(dark)),
        ] {
            assert_eq!(ours.0, f32::from(theirs.offset[1]));
            assert_eq!(ours.1, f32::from(theirs.blur));
            assert_eq!(if dark { ours.3 } else { ours.2 }, theirs.color.a());
        }
    }
}

#[test]
fn the_theme_chooses_the_chrome_as_the_egui_app_does() {
    let custom = CustomTheme::default();
    for t in [
        Theme::Light,
        Theme::Dark,
        Theme::HighContrastLight,
        Theme::HighContrastDark,
    ] {
        let ([light, dark], ground) = obs_ui_egui::theme::chromes_of(t, &custom);
        let egui_chrome = if ground == Some(egui::Theme::Dark) {
            dark
        } else {
            light
        };
        assert_eq!(
            theme::chrome_of(t, &custom, false),
            chrome_of(&egui_chrome),
            "{t:?}"
        );
    }
    assert_eq!(theme::chrome_of(Theme::System, &custom, true), g::DARK);
    assert_eq!(theme::chrome_of(Theme::System, &custom, false), g::LIGHT);
}

#[test]
fn a_custom_theme_is_its_base_with_the_changed_roles() {
    let mut custom = CustomTheme {
        base: Theme::Dark,
        ..CustomTheme::default()
    };
    custom.colors.insert(ThemeRole::Lapis, Rgb::new(1, 2, 3));
    custom.colors.insert(ThemeRole::Shell, Rgb::new(9, 8, 7));
    let ours = theme::chrome_of(Theme::Custom, &custom, false);
    assert_eq!(ours, chrome_of(&obs_ui_egui::theme::custom_chrome(&custom)));
    assert_eq!(
        theme::role_color(&ours, ThemeRole::Lapis),
        Rgb::new(1, 2, 3)
    );
    assert_eq!(ours.surface, g::DARK.surface);
}

#[test]
fn the_look_follows_the_appearance() {
    let mut a = obs_engine::Appearance::default();
    let fonts = obs_engine::FontChoices::default();
    let custom = CustomTheme::default();
    a.theme = Theme::Dark;
    a.page_tone = PageTone::Auto;
    let l = Look::resolve(&a, &custom, &fonts, false);
    assert_eq!(
        l.page,
        g::PAGE_DARK,
        "Auto with a dark theme is the Dark page"
    );
    a.page_tone = PageTone::Sepia;
    a.interface_size = obs_engine::InterfaceSize::Larger;
    let l = Look::resolve(&a, &custom, &fonts, false);
    assert_eq!(l.page, g::SEPIA);
    assert_eq!(l.zoom, 1.25);
    assert_eq!(l.pt(g::size::CONTROL), 35.0);
    assert!(!l.reduce_motion, "the app's setting only");
    a.reduce_motion = true;
    assert!(
        Look::resolve(&a, &custom, &fonts, false).reduce_motion,
        "the app's"
    );
    a.theme = Theme::HighContrastLight;
    let l = Look::resolve(&a, &custom, &fonts, false);
    assert_eq!(l.focus_width(), g::stroke::HEAVY);
    assert_eq!(l.page, g::SEPIA_HIGH_CONTRAST);
    assert_eq!(l.interface_family, theme::DEFAULT_INTERFACE_FAMILY);
    assert_eq!(l.interface_weight, theme::DEFAULT_INTERFACE_WEIGHT);
}

#[test]
fn every_icon_of_the_egui_set_is_here_by_the_same_file() {
    let egui: Vec<&str> = obs_ui_egui::icons::Icon::ALL
        .iter()
        .map(|i| i.file())
        .collect();
    let ours: Vec<&str> = obs_ui_gpui::icons::Icon::ALL
        .iter()
        .map(|i| i.file())
        .collect();
    assert_eq!(ours, egui);
    use gpui_kit::AssetSource;
    for i in obs_ui_gpui::icons::Icon::ALL {
        let bytes = obs_ui_gpui::icons::Assets.load(&i.path()).ok().flatten();
        assert!(
            bytes.is_some_and(|b| b.windows(4).any(|w| w == b"<svg")),
            "{i:?}"
        );
    }
}
