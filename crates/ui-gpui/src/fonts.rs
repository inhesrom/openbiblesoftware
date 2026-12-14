//! View → Fonts (#138) on GPUI, the egui app's `shell/fonts_window.rs`: a reading font per
//! script (Latin, Greek, Hebrew) and the interface font, each the bundled one or a font
//! installed on this computer. Choices are stored by name in the User database
//! (`view.font`); here they are loaded, checked for coverage and handed to layout, which falls
//! back to the bundled faces for anything a chosen font lacks.
//!
//! Installed fonts come from a [`SystemFonts`] the app installs ([`install_system_fonts`],
//! [`crate::run_with`]) or hands the Shell ([`Shell::set_system_fonts`]). Without one only the
//! bundled fonts can be chosen, and a chosen font is unknown, not missing: no notice, and the
//! interface family is still handed to GPUI, which finds it on the computer. The egui app's
//! trait of the same name lives in `obs-ui-egui`, which the GPUI-only build does not have, so
//! this crate has its own.
//!
//! Each face loaded from the computer is painted from that face, as egui paints it (#515): it is
//! added to GPUI's text system under a family of its own ([`gpui_family`], `renamed_face`), so
//! GPUI resolves no other face for it (another width such as Condensed, which GPUI's `Font`
//! cannot ask for, or a family GPUI knows by another name). A reading face is drawn from the
//! GPUI font that family resolves to (`reading::ReadingFonts::insert`) only when that font
//! measures as the face does (#396 review N1: [`gpui_font_for`]); a face GPUI cannot load
//! leaves its script in the bundled font, as for a font without outlines. A face without an `m`,
//! which GPUI's text systems refuse, is added with one (#517, `cmap_with_m`): a reading face is
//! painted by glyph id, so that `m` is never drawn. An interface face without an `m` is not
//! used: GPUI lays the interface's text out, and would draw that glyph for every `m`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, FocusHandle, FontId, FontStyle, FontWeight,
    Render, ScrollHandle, WeakEntity, Window, div, font, px,
};
use obs_engine::{FontSlot, Session};
use obs_fonts::{
    Coverage, Face, FaceId, FaceSet, FaceSlant, ReadingFaces, ReadingScript, ShapeCache, face,
    has_outlines, load_user_face, script_coverage, unload_user_face,
};
use serde_json::json;

use crate::Shell;
use crate::components;
use crate::highlight_styles::window_frame;
use crate::popups::{self, HasPopups, Popups};
use crate::theme::{DISPLAY_FAMILY, Look};
use crate::tokens::{rgba, size, space, text};

mod cmap_with_m;
pub mod renamed_face;

/// The window's title.
pub const TITLE: &str = "Fonts";

/// What the window says first.
pub const INTRO: &str = "Choose a font for each script and for the interface. Letters a font \
                         lacks are drawn in the bundled font.";

/// When there is no installed-fonts source (the app is not wired to one).
pub const NOT_AVAILABLE: &str =
    "Installed fonts are not available in this build; only the bundled fonts can be used.";

/// When no installed font was found.
pub const NONE_FOUND: &str = "No installed fonts were found; only the bundled fonts can be used.";

/// Jn 1:1 in English and Greek, Gen 1:1 in Hebrew: the preview of each reading font.
const PREVIEWS: [(ReadingScript, &str); 3] = [
    (
        ReadingScript::Latin,
        "In the beginning was the Word, and the Word was with God, and the Word was God.",
    ),
    (
        ReadingScript::Greek,
        "Ἐν ἀρχῇ ἦν ὁ λόγος, καὶ ὁ λόγος ἦν πρὸς τὸν θεόν, καὶ θεὸς ἦν ὁ λόγος.",
    ),
    (ReadingScript::Hebrew, "בְּרֵאשִׁ֖ית בָּרָ֣א אֱלֹהִ֑ים אֵ֥ת הַשָּׁמַ֖יִם וְאֵ֥ת הָאָֽרֶץ׃"),
];

/// One installed font family and the names of its styles (`"Regular"`, `"Bold Italic"`…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledFamily {
    pub name: String,
    pub styles: Vec<String>,
}

/// One face read from an installed font file.
#[derive(Clone)]
pub struct FontFile {
    pub data: Arc<Vec<u8>>,
    /// The face's index in its file (a `.ttc` collection holds several).
    pub index: u32,
    /// Names the face (its file and index): the same key is the same face, loaded once.
    pub key: String,
}

/// Where installed fonts come from (the egui app's `SystemFonts`).
pub trait SystemFonts: Send + Sync {
    /// Every installed family, sorted by name.
    fn families(&self) -> Vec<InstalledFamily>;

    /// The face of `family` in `style`; with `bold` or `italic`, the family's face nearest to
    /// that style made bold or italic (the style itself when the family has no such face).
    /// `None` when the family is not installed.
    fn load(&self, family: &str, style: &str, bold: bool, italic: bool) -> Option<FontFile>;
}

/// The installed fonts the app's windows load chosen fonts from ([`install_system_fonts`]).
struct InstalledFonts(Arc<dyn SystemFonts>);

impl gpui_kit::Global for InstalledFonts {}

/// Where the app's windows find installed fonts (#138): call it before the main window opens,
/// so its first frame loads the chosen fonts from them. Without it only the bundled fonts can
/// be chosen.
pub fn install_system_fonts(cx: &mut gpui_kit::App, source: Arc<dyn SystemFonts>) {
    cx.set_global(InstalledFonts(source));
}

/// A source with no installed fonts (a computer without any): a chosen font is not
/// installed here.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSystemFonts;

impl SystemFonts for NoSystemFonts {
    fn families(&self) -> Vec<InstalledFamily> {
        Vec::new()
    }

    fn load(&self, _: &str, _: &str, _: bool, _: bool) -> Option<FontFile> {
        None
    }
}

/// Why a chosen font is not used: the bundled font is drawn instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unusable {
    NotInstalled,
    /// Installed, but without outline glyphs (a bitmap-only font) or not readable: glyphs are
    /// painted from outlines only.
    Undrawable,
    /// Installed and readable, but GPUI's text system cannot load it (it cannot be made a font
    /// file of its own, or GPUI refuses it), or draws another face for it, or one that measures
    /// otherwise (a variable face drawn at another instance): its glyphs would be the wrong
    /// ones.
    GpuiCannotLoad,
}

/// Family and style chosen for each reading script.
type ReadingWanted = [Option<(String, String)>; 3];

/// The fonts loaded for the current choices, and the Fonts window.
#[derive(Default)]
pub struct FontsUi {
    /// Where installed fonts come from; `None` when the app has none (not wired to one).
    source: Option<Arc<dyn SystemFonts>>,
    /// The source's families, read when the Fonts window first opens.
    families: Option<Arc<Vec<InstalledFamily>>>,
    /// The choices the loaded faces were made for (`None`: not applied yet).
    applied_reading: Option<ReadingWanted>,
    applied_interface: Option<Option<(String, String)>>,
    /// User faces loaded for the reading fonts, unloaded when the choice changes.
    loaded: Vec<FaceId>,
    /// Faces already offered to GPUI's text system under their [`gpui_family`], by key, and
    /// whether it took them. They stay for the app's life (GPUI cannot remove fonts).
    registered: HashMap<String, bool>,
    /// Slots whose chosen font cannot be used here, and why.
    missing: [Option<Unusable>; 4],
    /// The GPUI family each slot's chosen face is painted in ([`gpui_family`]).
    painted_families: [Option<String>; 4],
    /// The window, while it is open.
    pub(crate) window: Option<Entity<FontsWindow>>,
    /// The source installed for the app ([`install_system_fonts`]) was taken.
    taken: bool,
}

impl FontsUi {
    /// Why slot `slot`'s chosen font is not used, if it is not.
    pub fn missing(&self, slot: FontSlot) -> Option<Unusable> {
        self.missing[slot as usize]
    }

    /// The GPUI family slot `slot`'s chosen face (its upright one for a reading script) is
    /// painted in: [`gpui_family`] of its file, when GPUI draws it from there.
    pub fn painted_family(&self, slot: FontSlot) -> Option<&str> {
        self.painted_families[slot as usize].as_deref()
    }

    /// Whether there is an installed-fonts source.
    pub fn has_source(&self) -> bool {
        self.source.is_some()
    }

    /// The installed families, read from the source once (none without a source).
    fn families(&mut self) -> Arc<Vec<InstalledFamily>> {
        let source = self.source.clone();
        Arc::clone(
            self.families
                .get_or_insert_with(|| Arc::new(source.map(|s| s.families()).unwrap_or_default())),
        )
    }

    /// The GPUI family `file`'s face is in: the face added to GPUI's text system (once) as a
    /// font of its own named [`gpui_family`]. `None` when GPUI did not take it.
    fn registered_family(&mut self, file: &FontFile, cx: &App) -> Option<String> {
        let family = gpui_family(&file.key);
        let added = *self.registered.entry(file.key.clone()).or_insert_with(|| {
            let postscript = format!("OBSFace-{:016X}", face_number(&file.key));
            let Some(bytes) =
                renamed_face::renamed_face(&file.data, file.index, &family, &postscript)
            else {
                log::warn!(
                    "{}: face {} could not be made a font file of its own",
                    file.key,
                    file.index
                );
                return false;
            };
            let added = cx.text_system().add_fonts(vec![Cow::Owned(bytes)]);
            if let Err(e) = &added {
                log::warn!("{}: {e}", file.key);
            }
            added.is_ok()
        });
        added.then_some(family)
    }
}

/// The family a face loaded from the computer is added to GPUI's text system under (#515):
/// one no other font has, made from the face's key (its file and index).
pub fn gpui_family(key: &str) -> String {
    format!("OBS Face {:016X}", face_number(key))
}

/// A number for the face with key `key` (FNV-1a, the same in every run).
fn face_number(key: &str) -> u64 {
    key.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
    })
}

fn wanted(s: &Session, slot: FontSlot) -> Option<(String, String)> {
    s.fonts
        .get(slot)
        .map(|c| (c.family.clone(), c.style.clone()))
}

/// A loaded face and the file it came from.
type Loaded = (FaceId, FontFile);

/// A family's faces as GPUI paints them: the faces laid out, each face's GPUI font, and the
/// GPUI family of the upright face.
type PaintedSet = (FaceSet, Vec<(FaceId, FontId)>, String);

/// The four faces of a chosen family, loaded (each file once, by key). An error when the
/// family is not installed or its upright face cannot be used; a bold or italic face that
/// cannot be used is replaced by the upright one.
fn load_set(
    source: &dyn SystemFonts,
    family: &str,
    style: &str,
    by_key: &mut HashMap<String, Loaded>,
) -> Result<(FaceSet, [Option<FontFile>; 4]), Unusable> {
    let mut load = |bold: bool, italic: bool| -> Result<(FaceId, FontFile), Unusable> {
        let file = source
            .load(family, style, bold, italic)
            .ok_or(Unusable::NotInstalled)?;
        if let Some((id, f)) = by_key.get(&file.key) {
            return Ok((*id, f.clone()));
        }
        let id =
            load_user_face(Arc::clone(&file.data), file.index).map_err(|_| Unusable::Undrawable)?;
        by_key.insert(file.key.clone(), (id, file.clone()));
        Ok((id, file))
    };
    let (regular, file) = load(false, false)?;
    let mut files = [Some(file), None, None, None];
    let mut other = |i: usize, bold: bool, italic: bool| match load(bold, italic) {
        Ok((id, f)) => {
            files[i] = Some(f);
            id
        }
        Err(_) => regular,
    };
    let set = FaceSet {
        regular,
        italic: other(1, false, true),
        bold: other(2, true, false),
        bold_italic: other(3, true, true),
    };
    Ok((set, files))
}

fn missing_notice(slot: FontSlot, family: &str, style: &str, why: Unusable) -> String {
    let what = match slot.script() {
        Some(s) => format!("for {} text", s.label()),
        None => "for the interface".into(),
    };
    let problem = match why {
        Unusable::NotInstalled => "is not installed on this computer",
        Unusable::Undrawable => "cannot be drawn (no outline glyphs, or not a readable font)",
        Unusable::GpuiCannotLoad => "cannot be drawn by this app's text system",
    };
    format!(
        "The font “{family} {style}” {problem}; {} is used {what}.",
        slot.bundled_family()
    )
}

impl Shell {
    /// Where installed fonts come from (#138): the choices are loaded again from it.
    pub fn set_system_fonts(&mut self, source: Arc<dyn SystemFonts>) {
        let f = &mut self.settings_ui.fonts;
        f.source = Some(source);
        f.families = None;
        f.applied_reading = None;
        f.applied_interface = None;
    }

    /// The fonts loaded for the current choices and the Fonts window.
    pub fn fonts_ui(&self) -> &FontsUi {
        &self.settings_ui.fonts
    }

    /// The Fonts window, while it is open.
    pub fn fonts_window(&self) -> Option<&Entity<FontsWindow>> {
        self.settings_ui.fonts.window.as_ref()
    }

    /// Load the chosen fonts when the choice changed (and on the first frame): reading faces
    /// go into the Text settings, so every pane lays its text out again. A font not installed
    /// here falls back to the bundled one, with a notice the first time.
    pub(crate) fn apply_fonts(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.settings_ui.fonts.taken, true)
            && let Some(source) = cx.try_global::<InstalledFonts>()
        {
            self.settings_ui.fonts.source = Some(Arc::clone(&source.0));
            self.settings_ui.fonts.families = None;
        }
        let slots = [FontSlot::Latin, FontSlot::Greek, FontSlot::Hebrew];
        let reading = slots.map(|slot| wanted(&self.session, slot));
        let interface = wanted(&self.session, FontSlot::Interface);
        // Without a source a chosen font is unknown: neither loaded nor called missing.
        let source = self.settings_ui.fonts.source.clone();
        let mut notices = Vec::new();
        if self.settings_ui.fonts.applied_reading.as_ref() != Some(&reading) {
            let mut by_key = HashMap::new();
            let mut faces = ReadingFaces::default();
            let mut painted: Vec<(FaceId, FontId)> = Vec::new();
            for (i, slot) in slots.into_iter().enumerate() {
                let (Some((family, style)), Some(script), Some(source)) =
                    (&reading[i], slot.script(), &source)
                else {
                    self.settings_ui.fonts.missing[slot as usize] = None;
                    self.settings_ui.fonts.painted_families[slot as usize] = None;
                    continue;
                };
                let set = load_set(&**source, family, style, &mut by_key)
                    .and_then(|(set, files)| self.painted_set(set, files, cx));
                self.settings_ui.fonts.missing[slot as usize] = set.as_ref().err().copied();
                self.settings_ui.fonts.painted_families[slot as usize] =
                    set.as_ref().ok().map(|(_, _, family)| family.clone());
                match set {
                    Ok((set, fonts, _)) => {
                        faces.set(script, set);
                        painted.extend(fonts);
                        self.session.font_found(slot);
                    }
                    Err(why) if self.session.font_missing(slot) => {
                        notices.push(missing_notice(slot, family, style, why));
                    }
                    Err(_) => {}
                }
            }
            for id in std::mem::take(&mut self.settings_ui.fonts.loaded) {
                unload_user_face(id);
                if cx.has_global::<crate::reading::ReadingFonts>() {
                    cx.update_global::<crate::reading::ReadingFonts, _>(|f, _| f.remove(id));
                }
            }
            self.settings_ui.fonts.loaded = by_key.values().map(|(id, _)| *id).collect();
            if cx.has_global::<crate::reading::ReadingFonts>() {
                cx.update_global::<crate::reading::ReadingFonts, _>(|fonts, _| {
                    for (face, font) in painted {
                        fonts.insert(face, font);
                    }
                });
            }
            if self.session.text.fonts != faces {
                self.session.text.fonts = faces;
                // Shaped segments of the old faces are never asked for again.
                ShapeCache::shared().clear();
            }
            self.settings_ui.fonts.applied_reading = Some(reading);
        }
        if self.settings_ui.fonts.applied_interface.as_ref() != Some(&interface) {
            let slot = FontSlot::Interface;
            self.settings_ui.fonts.missing[slot as usize] = None;
            self.settings_ui.fonts.painted_families[slot as usize] = None;
            if let (Some((family, style)), Some(source)) = (&interface, &source) {
                let file = source
                    .load(family, style, false, false)
                    .ok_or(Unusable::NotInstalled)
                    .and_then(|f| {
                        has_outlines(&f.data, f.index)
                            .then_some(f)
                            .ok_or(Unusable::Undrawable)
                    });
                self.settings_ui.fonts.missing[slot as usize] = file.as_ref().err().copied();
                match &file {
                    Ok(file) => {
                        self.session.font_found(slot);
                        self.settings_ui.fonts.painted_families[slot as usize] =
                            self.painted_interface_family(file, cx);
                    }
                    Err(why) if self.session.font_missing(slot) => {
                        notices.push(missing_notice(slot, family, style, *why));
                    }
                    Err(_) => {}
                }
            }
            self.settings_ui.fonts.applied_interface = Some(interface);
            // The Look is made again with the interface font, or without it.
            self.look_asked = None;
        }
        if !notices.is_empty() {
            self.show_toast(notices.join("\n"), cx);
        }
    }

    /// A chosen family's loaded faces (`set`, read from `files`) as GPUI paints them, and the
    /// GPUI family of the upright one: each face is added to GPUI's text system as a font of
    /// its own (once, [`FontsUi::registered_family`]) and paired with the GPUI font that draws
    /// its glyph ids ([`gpui_font_for`]). A bold or italic face GPUI cannot draw is replaced by
    /// the upright one; when the upright one cannot be drawn, neither can the family.
    fn painted_set(
        &mut self,
        set: FaceSet,
        files: [Option<FontFile>; 4],
        cx: &mut Context<Self>,
    ) -> Result<PaintedSet, Unusable> {
        let mut gpui_font = |id: FaceId, file: &FontFile| -> Option<(FontId, String)> {
            let family = self.settings_ui.fonts.registered_family(file, cx)?;
            let font = gpui_font_for(cx, &family, &*face(id).ok()?)?;
            Some((font, family))
        };
        let [regular_file, italic_file, bold_file, bold_italic_file] = &files;
        let (regular, family) = regular_file
            .as_ref()
            .and_then(|file| gpui_font(set.regular, file))
            .ok_or(Unusable::GpuiCannotLoad)?;
        let mut painted = vec![(set.regular, regular)];
        let mut variant = |id: FaceId, file: &Option<FontFile>| match file {
            Some(file) if id != set.regular => match gpui_font(id, file) {
                Some((font, _)) => {
                    painted.push((id, font));
                    id
                }
                None => set.regular,
            },
            _ => set.regular,
        };
        let set = FaceSet {
            regular: set.regular,
            italic: variant(set.italic, italic_file),
            bold: variant(set.bold, bold_file),
            bold_italic: variant(set.bold_italic, bold_italic_file),
        };
        Ok((set, painted, family))
    }

    /// The GPUI family the chosen interface face (`file`) is painted in, as egui paints it:
    /// its own ([`FontsUi::registered_family`]) when GPUI draws the face from there, else
    /// `None` (the Look keeps the family's name, which GPUI finds on the computer). A face
    /// without an `m` is not painted from its own: GPUI lays the interface's text out, and the
    /// `m` it is added with (#517) would be drawn for every `m`.
    fn painted_interface_family(
        &mut self,
        file: &FontFile,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let id = load_user_face(Arc::clone(&file.data), file.index).ok()?;
        let drawn = face(id).ok().filter(|f| f.covers('m')).and_then(|f| {
            let family = self.settings_ui.fonts.registered_family(file, cx)?;
            gpui_font_for(cx, &family, &f).map(|_| family)
        });
        unload_user_face(id);
        drawn
    }

    /// Whether the chosen interface font can be used (installed, with outlines, or unknown
    /// without a source).
    pub(crate) fn interface_font_usable(&self) -> bool {
        self.settings_ui.fonts.missing[FontSlot::Interface as usize].is_none()
    }
}

/// Letters a reading face is checked by against the GPUI font that would paint it: those of
/// them the face maps (Latin, Greek and Hebrew, so a font for any reading script has some).
const CHECKED_LETTERS: &str = "aegmnoAGMW0αβγδεωΩאבגדהשת";

/// How many of its first characters after the space a face that maps no [`CHECKED_LETTERS`]
/// letter (an Arabic or Armenian font, a symbol font) is checked by instead.
const CHECKED_OTHERWISE: usize = 8;

/// The GPUI font that paints `face`'s glyph ids, if any (#396 review N1): `family` (the face's
/// own, [`gpui_family`]) asked for in the face's weight and slant, used only when GPUI resolved
/// that family itself, not a fallback for it, and the font measures as the face does: the same
/// units per em and, for every [`CHECKED_LETTERS`] letter the face maps (one at least; else its
/// first [`CHECKED_OTHERWISE`] characters, #517), the same advance to a unit. GPUI does not
/// tell a character's glyph id, so glyph ids are not compared; no font of another family can
/// pass. GPUI's test platform's text system, which lists no fonts and draws none, cannot be
/// checked: under test (`App::is_test`) there the font it resolves is taken.
pub fn gpui_font_for(cx: &App, family: &str, face: &Face) -> Option<FontId> {
    let text_system = cx.text_system();
    let attributes = face.attributes();
    let mut asked = font(family.to_string());
    asked.weight = FontWeight(attributes.weight);
    asked.style = match attributes.slant {
        FaceSlant::Upright => FontStyle::Normal,
        FaceSlant::Italic => FontStyle::Italic,
        FaceSlant::Oblique => FontStyle::Oblique,
    };
    let id = text_system.resolve_font(&asked);
    if cx.is_test() && text_system.all_font_names().is_empty() {
        return Some(id);
    }
    let resolved = text_system
        .get_font_for_id(id)
        .is_some_and(|f| f.family.as_ref() == family);
    let mut checked: Vec<char> = CHECKED_LETTERS
        .chars()
        .filter(|c| face.covers(*c))
        .collect();
    if checked.is_empty() {
        checked = ('!'..=char::MAX)
            .filter(|c| face.covers(*c))
            .take(CHECKED_OTHERWISE)
            .collect();
    }
    let units = face.metrics.units_per_em;
    let em = px(f32::from(units));
    let same = text_system.units_per_em(id) == u32::from(units)
        && checked.iter().all(|c| {
            let advance = face.advance_of(*c);
            (text_system.advance(id, em, *c)).is_ok_and(|a| {
                advance.is_some_and(|advance| (f32::from(a.width) - advance).abs() <= 1.0)
            })
        });
    (resolved && same && !checked.is_empty()).then_some(id)
}

/// What the window says about a reading font's coverage of its script, if anything.
fn coverage_note(session: &Session, script: ReadingScript) -> Option<String> {
    let id = session.text.fonts.get(script).regular;
    if id.is_bundled() {
        return None;
    }
    let f = face(id).ok()?;
    let (name, bundled) = (script.label(), script.bundled_family());
    match script_coverage(&f, script) {
        Coverage::Full => None,
        Coverage::None => Some(format!(
            "This font has no {name} letters; {bundled} will be used."
        )),
        Coverage::Partial { missing } => Some(format!(
            "This font lacks {missing} {name} character{}; {bundled} draws {}.",
            if missing == 1 { "" } else { "s" },
            if missing == 1 { "it" } else { "those" },
        )),
    }
}

/// The window's drop-downs.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Popup {
    Family(FontSlot),
    Style(FontSlot),
}

/// The Fonts window: an entity kept on the Shell while it is open.
pub struct FontsWindow {
    shell: WeakEntity<Shell>,
    pub focus: FocusHandle,
    filter: Entity<InputState>,
    popups: Popups<Popup>,
    scroll: ScrollHandle,
}

impl HasPopups for FontsWindow {
    type Popup = Popup;
    fn popups(&mut self) -> &mut Popups<Popup> {
        &mut self.popups
    }
}

impl FontsWindow {
    pub fn new(shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        Self {
            shell,
            focus: cx.focus_handle(),
            filter,
            popups: Popups::default(),
            scroll: ScrollHandle::new(),
        }
    }

    fn pick(&mut self, slot: FontSlot, pick: Option<(String, String)>, cx: &mut Context<Self>) {
        let (family, style) = pick.unwrap_or_default();
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |s, cx| {
                s.run_in(
                    cx,
                    "view.font",
                    &json!({ "slot": slot.id(), "family": family, "style": style }),
                );
            });
        }
    }

    #[allow(clippy::too_many_lines)]
    fn slot(
        &mut self,
        slot: FontSlot,
        families: &Arc<Vec<InstalledFamily>>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (current, missing, note, painted_family) = {
            let s = shell.read(cx);
            let session = s.session();
            let current = wanted(session, slot);
            let missing = s.fonts_ui().missing(slot);
            let note = slot.script().and_then(|sc| coverage_note(session, sc));
            let painted = s.fonts_ui().painted_family(slot).map(str::to_string);
            (current, missing, note, painted)
        };
        let bundled = match slot.script() {
            Some(_) => format!("{} (bundled)", slot.bundled_family()),
            None => "Bundled interface font".to_string(),
        };
        let filter = self.filter.read(cx).value().trim().to_lowercase();
        let family_text = current.as_ref().map_or(bundled.clone(), |c| c.0.clone());
        let opener = components::button(
            ElementId::Name(format!("font-family-{}", slot.id()).into()),
            family_text,
            look,
        )
        .accessibility_label(format!("{} font", slot.label()))
        .w(px(look.pt(size::FIELD_WIDE)));
        let list: Vec<InstalledFamily> = (families.iter())
            .filter(|f| filter.is_empty() || f.name.to_lowercase().contains(&filter))
            .cloned()
            .collect();
        let chosen_family = current.as_ref().map(|c| c.0.clone());
        let bundled2 = bundled.clone();
        let family_menu = popups::with_popup(
            self,
            Popup::Family(slot),
            opener,
            move |this, look, _, cx| {
                let n = list.len() + 1;
                let mut m = components::menu(format!("{} fonts", slot.label()), look)
                    .max_h(px(look.pt(size::LIST_TALL)))
                    .overflow_y_scroll();
                m = m.child(
                    popups::item(
                        this,
                        0,
                        n,
                        ElementId::Name(format!("font-bundled-{}", slot.id()).into()),
                        bundled2.clone(),
                        chosen_family.is_none(),
                        look,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        popups::close(this, window, cx);
                        this.pick(slot, None, cx);
                    })),
                );
                for (i, f) in list.iter().enumerate() {
                    let style = (f.styles.iter())
                        .find(|s| s.as_str() == "Regular")
                        .or(f.styles.first())
                        .cloned()
                        .unwrap_or_else(|| "Regular".into());
                    let name = f.name.clone();
                    m = m.child(
                        popups::item(
                            this,
                            i + 1,
                            n,
                            ElementId::Name(format!("font-{}-{}", slot.id(), f.name).into()),
                            f.name.clone(),
                            chosen_family.as_deref() == Some(f.name.as_str()),
                            look,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                popups::close(this, window, cx);
                                this.pick(slot, Some((name.clone(), style.clone())), cx);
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
        let mut line = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(family_menu);
        if let Some((family, style)) = &current {
            let styles: Vec<String> = (families.iter())
                .find(|f| &f.name == family)
                .map(|f| f.styles.clone())
                .unwrap_or_default();
            let opener = components::button(
                ElementId::Name(format!("font-style-{}", slot.id()).into()),
                style.clone(),
                look,
            )
            .accessibility_label(format!("{} style", slot.label()))
            .w(px(look.pt(size::FIELD_NARROW)));
            let (family, style) = (family.clone(), style.clone());
            line = line.child(popups::with_popup(
                self,
                Popup::Style(slot),
                opener,
                move |this, look, _, cx| {
                    let n = styles.len();
                    let mut m = components::menu(format!("{} styles", slot.label()), look);
                    for (i, st) in styles.iter().enumerate() {
                        let pick = (family.clone(), st.clone());
                        m = m.child(
                            popups::item(
                                this,
                                i,
                                n,
                                ElementId::Name(format!("font-style-{}-{st}", slot.id()).into()),
                                st.clone(),
                                *st == style,
                                look,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    popups::close(this, window, cx);
                                    this.pick(slot, Some(pick.clone()), cx);
                                },
                            )),
                        );
                    }
                    m
                },
                look,
                window,
                cx,
            ));
        }
        let warn = |t: String| {
            div()
                .text_color(rgba(look.chrome.warn))
                .child(div().child(t.clone()).test_text(t))
        };
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)))
            .mt(px(look.pt(space::L)))
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(div().child(slot.label()).test_text(slot.label())),
            )
            .child(line);
        if let Some(why) = missing {
            let problem = match why {
                Unusable::NotInstalled => "Not installed on this computer",
                Unusable::Undrawable => "Cannot be drawn (no outline glyphs)",
                Unusable::GpuiCannotLoad => "Cannot be drawn by this app's text system",
            };
            out = out.child(warn(format!(
                "{problem}; {} is used.",
                slot.bundled_family()
            )));
        }
        match slot.script() {
            Some(script) => {
                if let Some(note) = note {
                    out = out.child(warn(note));
                }
                if let Some((_, sample)) = PREVIEWS.iter().find(|p| p.0 == script) {
                    // The sample in the chosen face when GPUI paints it, in the chosen family
                    // when the font is unknown (no source), else in the bundled one.
                    let family = match (painted_family, &current, missing) {
                        (Some(painted), _, _) => painted,
                        (None, Some((f, _)), None) => f.clone(),
                        _ if script == ReadingScript::Hebrew => "Ezra SIL".to_string(),
                        _ => DISPLAY_FAMILY.to_string(),
                    };
                    out = out.child(
                        components::card(look)
                            // Hebrew reads right to left.
                            .when(script == ReadingScript::Hebrew, |c| c.items_end())
                            .font_family(family)
                            .text_size(px(look.pt(text::SUBTITLE)))
                            .child(div().child(*sample).test_text(*sample)),
                    );
                }
            }
            None => {
                let t = "Menus, buttons and labels: Library · Guides · Tools";
                out = out.child(div().child(t).test_text(t));
            }
        }
        out.into_any_element()
    }
}

impl Render for FontsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (has_source, families) = shell.update(cx, |s, _| {
            (s.fonts_ui().has_source(), s.settings_ui.fonts.families())
        });
        let mut body: Vec<AnyElement> = vec![
            components::hint(INTRO, &look).into_any_element(),
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::S)))
                .child(div().child("Filter installed fonts"))
                .child(components::text_field(
                    "fonts-filter",
                    &self.filter,
                    "Filter installed fonts",
                    &look,
                    window,
                    cx,
                ))
                .into_any_element(),
        ];
        if families.is_empty() {
            let t = if has_source {
                NONE_FOUND
            } else {
                NOT_AVAILABLE
            };
            body.push(
                div()
                    .text_color(rgba(look.chrome.muted))
                    .child(div().child(t).test_text(t))
                    .into_any_element(),
            );
        }
        for slot in FontSlot::ALL {
            body.push(self.slot(slot, &families, &look, window, cx));
        }
        // As egui's: the list at most this share of the window's height.
        let max_h = window.viewport_size().height.as_f32() * crate::tokens::share::DIALOG;
        window_frame(TITLE, &self.focus, &self.shell, &look, cx)
            .w(px(look.pt(size::DIALOG_WIDTH * 1.25)))
            .child(
                div()
                    .id("fonts-scroll")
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

/// The open Fonts window, made with its first showing.
pub fn open(
    shell: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Entity<FontsWindow> {
    let w = shell.settings_ui.fonts.window.get_or_insert_with(|| {
        let weak = cx.weak_entity();
        cx.new(|cx| FontsWindow::new(weak, window, cx))
    });
    let (w, focus) = (w.clone(), w.read(cx).focus.clone());
    // Closed, it gives the keyboard back (#432).
    (shell.dialog_keyboard).opened(crate::fonts::TITLE, None, &focus, window, cx);
    window.focus(&focus, cx);
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No preview has an `m`: GPUI lays a preview out in the reading face's own family, where
    /// a face without an `m` maps it to a stand-in glyph (`cmap_with_m`, #517).
    #[test]
    fn the_previews_have_no_m() {
        for (script, preview) in PREVIEWS {
            assert!(!preview.contains('m'), "{script:?}");
        }
    }
}
