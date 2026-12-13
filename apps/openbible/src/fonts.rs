//! The fonts installed on this computer, for View → Fonts (#138), read with `fontdb`: the
//! egui and GPUI Fonts windows (#396) each have their own `SystemFonts` trait, and both read
//! the same lists and files from here.
//!
//! Only the app enumerates and reads font files; `obs-fonts` gets their bytes, so the
//! libraries stay free of platform font code. The system is scanned the first time a font is
//! listed or loaded, not at start-up.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use fontdb::{Database, FaceInfo, Family, Query, Stretch, Style, Weight};

/// One face's file: its bytes, its index in the file and the key naming it.
type FaceFile = (Arc<Vec<u8>>, u32, String);

pub struct FontdbFonts {
    /// Folders to read instead of the system's (tests).
    dirs: Option<Vec<PathBuf>>,
    db: OnceLock<Database>,
}

impl FontdbFonts {
    /// The fonts installed on this computer.
    pub fn system() -> Self {
        Self {
            dirs: None,
            db: OnceLock::new(),
        }
    }

    /// The fonts in these folders only.
    #[cfg(test)]
    pub fn from_dirs(dirs: Vec<PathBuf>) -> Self {
        Self {
            dirs: Some(dirs),
            db: OnceLock::new(),
        }
    }

    fn db(&self) -> &Database {
        self.db.get_or_init(|| {
            let mut db = Database::new();
            match &self.dirs {
                Some(dirs) => dirs.iter().for_each(|d| db.load_fonts_dir(d)),
                None => db.load_system_fonts(),
            }
            db
        })
    }
}

/// A face's family name: the first one it lists (fontdb puts the English name first).
fn family(face: &FaceInfo) -> Option<&str> {
    face.families.first().map(|(name, _)| name.as_str())
}

/// The style name of a face from its width, weight and slant: "Regular", "Bold Italic",
/// "Condensed Light"…
pub fn style_name(face: &FaceInfo) -> String {
    let mut parts: Vec<String> = Vec::new();
    if face.stretch != Stretch::Normal {
        parts.push(format!("{:?}", face.stretch));
    }
    let weight = match face.weight.0 {
        0..=150 => "Thin",
        151..=250 => "ExtraLight",
        251..=350 => "Light",
        351..=450 => "",
        451..=550 => "Medium",
        551..=650 => "SemiBold",
        651..=750 => "Bold",
        751..=850 => "ExtraBold",
        _ => "Black",
    };
    if !weight.is_empty() {
        parts.push(weight.into());
    }
    match face.style {
        Style::Normal => {}
        Style::Italic => parts.push("Italic".into()),
        Style::Oblique => parts.push("Oblique".into()),
    }
    if parts.is_empty() {
        "Regular".into()
    } else {
        parts.join(" ")
    }
}

impl FontdbFonts {
    /// Every installed family and the names of its styles, sorted by name.
    pub fn installed_families(&self) -> Vec<(String, Vec<String>)> {
        let mut faces: Vec<&FaceInfo> = self.db().faces().filter(|f| family(f).is_some()).collect();
        faces.sort_by_key(|f| (f.stretch.to_number(), f.weight, f.style != Style::Normal));
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        for f in faces {
            let (Some(name), style) = (family(f), style_name(f)) else {
                continue;
            };
            match out.iter_mut().find(|(family, _)| family == name) {
                Some((_, styles)) if !styles.contains(&style) => styles.push(style),
                Some(_) => {}
                None => out.push((name.to_string(), vec![style])),
            }
        }
        out.sort_by_key(|(name, _)| name.to_lowercase());
        out
    }

    /// The face of family `name` in `style`; with `bold` or `italic`, the family's face nearest
    /// to that style made bold or italic. `None` when the family is not installed.
    pub fn face_file(&self, name: &str, style: &str, bold: bool, italic: bool) -> Option<FaceFile> {
        let db = self.db();
        let in_family = || db.faces().filter(move |f| family(f) == Some(name));
        let base = in_family().find(|f| style_name(f) == style);
        let id = match (base, bold || italic) {
            (Some(f), false) => f.id,
            _ => {
                // Nearest face of the family (CSS font matching), from the chosen style.
                let (weight, stretch, slant) = base
                    .map_or((Weight::NORMAL, Stretch::Normal, Style::Normal), |f| {
                        (f.weight, f.stretch, f.style)
                    });
                let weight = match (bold, weight.0) {
                    (true, w) if w >= 600 => Weight::BLACK,
                    (true, _) => Weight::BOLD,
                    (false, _) => weight,
                };
                let slant = if italic { Style::Italic } else { slant };
                let id = db.query(&Query {
                    families: &[Family::Name(name)],
                    weight,
                    stretch,
                    style: slant,
                })?;
                // `query` matches any family name a face lists; keep to this family.
                in_family().find(|f| f.id == id)?.id
            }
        };
        let (source, index) = db.face_source(id)?;
        let key = match &source {
            fontdb::Source::File(path) => format!("{}#{index}", path.display()),
            _ => format!("{id:?}"),
        };
        let data = db.with_face_data(id, |data, _| data.to_vec())?;
        Some((Arc::new(data), index, key))
    }
}

#[cfg(feature = "egui")]
impl obs_ui_egui::SystemFonts for FontdbFonts {
    fn families(&self) -> Vec<obs_ui_egui::InstalledFamily> {
        (self.installed_families().into_iter())
            .map(|(name, styles)| obs_ui_egui::InstalledFamily { name, styles })
            .collect()
    }

    fn load(
        &self,
        name: &str,
        style: &str,
        bold: bool,
        italic: bool,
    ) -> Option<obs_ui_egui::FontFile> {
        let (data, index, key) = self.face_file(name, style, bold, italic)?;
        Some(obs_ui_egui::FontFile { data, index, key })
    }
}

#[cfg(feature = "gpui")]
impl obs_ui_gpui::fonts::SystemFonts for FontdbFonts {
    fn families(&self) -> Vec<obs_ui_gpui::fonts::InstalledFamily> {
        (self.installed_families().into_iter())
            .map(|(name, styles)| obs_ui_gpui::fonts::InstalledFamily { name, styles })
            .collect()
    }

    fn load(
        &self,
        name: &str,
        style: &str,
        bold: bool,
        italic: bool,
    ) -> Option<obs_ui_gpui::fonts::FontFile> {
        let (data, index, key) = self.face_file(name, style, bold, italic)?;
        Some(obs_ui_gpui::fonts::FontFile { data, index, key })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use obs_fonts::{Coverage, FaceId, ReadingScript, face, load_user_face, script_coverage};

    use super::*;

    /// A folder holding the bundled Gentium Plus files, as if they were installed.
    fn installed(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("obs-fontdb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for id in [
            FaceId::Regular,
            FaceId::Italic,
            FaceId::Bold,
            FaceId::BoldItalic,
        ] {
            std::fs::write(dir.join(id.file()), id.bundled_bytes().unwrap()).unwrap();
        }
        dir
    }

    #[test]
    fn families_list_their_styles_and_load_by_name() {
        let dir = installed("families");
        let fonts = FontdbFonts::from_dirs(vec![dir.clone()]);
        assert_eq!(
            fonts.installed_families(),
            [(
                "Gentium Plus".to_string(),
                vec![
                    "Regular".to_string(),
                    "Italic".into(),
                    "Bold".into(),
                    "Bold Italic".into()
                ],
            )]
        );
        let bytes = |style: &str, bold: bool, italic: bool| {
            fonts
                .face_file("Gentium Plus", style, bold, italic)
                .unwrap()
                .0
        };
        let (regular, index, key) = fonts
            .face_file("Gentium Plus", "Regular", false, false)
            .unwrap();
        assert_eq!(regular.as_slice(), FaceId::Regular.bundled_bytes().unwrap());
        assert!(key.ends_with("GentiumPlus-Regular.ttf#0"), "{key}");
        // Variants are the family's own faces.
        assert_eq!(
            bytes("Regular", true, true).as_slice(),
            FaceId::BoldItalic.bundled_bytes().unwrap()
        );
        assert_eq!(
            bytes("Bold", false, true).as_slice(),
            FaceId::BoldItalic.bundled_bytes().unwrap(),
            "italic of the Bold style"
        );
        // A style the family lacks falls back to its nearest face; a family it lacks is missing.
        assert_eq!(
            bytes("Light", false, false).as_slice(),
            FaceId::Regular.bundled_bytes().unwrap()
        );
        assert!(
            fonts
                .face_file("Charis SIL", "Regular", false, false)
                .is_none()
        );
        // The bytes load as a reading font that has no Hebrew letters.
        let id = load_user_face(regular, index).unwrap();
        assert_eq!(
            script_coverage(&face(id).unwrap(), ReadingScript::Hebrew),
            Coverage::None
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The egui Fonts window's source lists and loads what this one does.
    #[cfg(feature = "egui")]
    #[test]
    fn the_egui_fonts_window_reads_the_installed_families_and_files() {
        use obs_ui_egui::{InstalledFamily, SystemFonts};
        let dir = installed("egui");
        let fonts = FontdbFonts::from_dirs(vec![dir.clone()]);
        let families = SystemFonts::families(&fonts);
        let listed: Vec<_> = (families.into_iter())
            .map(|InstalledFamily { name, styles }| (name, styles))
            .collect();
        assert_eq!(listed, fonts.installed_families());
        let file = SystemFonts::load(&fonts, "Gentium Plus", "Bold", false, true).unwrap();
        let (data, index, key) = fonts
            .face_file("Gentium Plus", "Bold", false, true)
            .unwrap();
        assert_eq!((file.data, file.index, file.key), (data, index, key));
        assert!(SystemFonts::load(&fonts, "Charis SIL", "Regular", false, false).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The GPUI Fonts window's source (#396) lists and loads what the egui one does.
    #[cfg(feature = "gpui")]
    #[test]
    fn the_gpui_fonts_window_reads_the_installed_families_and_files() {
        use obs_ui_gpui::fonts::{InstalledFamily, SystemFonts};
        let dir = installed("gpui");
        let fonts = FontdbFonts::from_dirs(vec![dir.clone()]);
        let families = SystemFonts::families(&fonts);
        let listed: Vec<_> = (families.into_iter())
            .map(|InstalledFamily { name, styles }| (name, styles))
            .collect();
        assert_eq!(listed, fonts.installed_families());
        let file = SystemFonts::load(&fonts, "Gentium Plus", "Bold", false, true).unwrap();
        let (data, index, key) = fonts
            .face_file("Gentium Plus", "Bold", false, true)
            .unwrap();
        assert_eq!((file.data, file.index, file.key), (data, index, key));
        assert!(SystemFonts::load(&fonts, "Charis SIL", "Regular", false, false).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The fonts on this computer: every listed family's first style loads (the first 40).
    #[test]
    fn system_fonts_enumerate_and_load() {
        let fonts = FontdbFonts::system();
        let families = fonts.installed_families();
        println!("{} installed families", families.len());
        let mut unusable = Vec::new();
        for (name, styles) in families.iter().take(40) {
            let style = &styles[0];
            let (data, index, _) = fonts
                .face_file(name, style, false, false)
                .unwrap_or_else(|| panic!("{name} {style}"));
            assert!(!data.is_empty());
            match load_user_face(data, index) {
                Ok(id) => {
                    let latin = script_coverage(&face(id).unwrap(), ReadingScript::Latin);
                    let hebrew = script_coverage(&face(id).unwrap(), ReadingScript::Hebrew);
                    println!("{name} {style}: Latin {latin:?}, Hebrew {hebrew:?}");
                }
                Err(_) => unusable.push(name.clone()),
            }
        }
        // Bitmap-only or otherwise odd files may be refused; ordinary fonts must load.
        assert!(unusable.len() * 2 <= families.len().min(40), "{unusable:?}");
    }
}
