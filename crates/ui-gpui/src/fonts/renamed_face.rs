//! A face of a font file as a font file of its own under a family name no other font has
//! (#515), so GPUI's text system resolves that name to that face and no other: it cannot ask
//! for a width (Condensed…), and a family can be listed under other names than the ones
//! CoreText, DirectWrite or fontdb find it by. Every table but `name` and `cmap` is the face's
//! own (`DSIG`, signing the old bytes, is left out), so its glyph ids, outlines and metrics are
//! the ones `obs-fonts` lays out with. `cmap` is too, but in a face without an `m`, which GPUI
//! would refuse: there it maps `m` to one of the face's glyphs (#517, [`cmap_with_m`]).

use std::collections::HashMap;

use super::cmap_with_m::cmap_with_m;

/// Name IDs given the new name (family, full name, PostScript name) or left out (typographic
/// and WWS family and subfamily, which would put the face back in its family).
const RENAMED: [u16; 7] = [1, 4, 6, 16, 17, 21, 22];

/// The Windows platform, Unicode BMP, US English: the record every text system reads.
const WINDOWS_ENGLISH: (u16, u16, u16) = (3, 1, 0x0409);

/// Face `index` of font file `data` (a `.ttf`, `.otf` or `.ttc`) as one font file whose family
/// and full name are `family` and PostScript name `postscript` (ASCII both), mapping `m` when
/// the face does not ([`cmap_with_m`]). `None` when
/// `data` is not a font file with that face, or the face does not fit one (4096 tables or more,
/// a `name` table whose strings pass 64 KiB).
pub fn renamed_face(data: &[u8], index: u32, family: &str, postscript: &str) -> Option<Vec<u8>> {
    let offset = if data.get(0..4)? == b"ttcf" {
        // Past `numFonts` the offsets would be read from the first face's tables.
        if index >= u32_at(data, 8)? {
            return None;
        }
        let at = 12 + 4 * usize::try_from(index).ok()?;
        usize::try_from(u32_at(data, at)?).ok()?
    } else if index == 0 {
        0
    } else {
        return None;
    };
    let version = u32_at(data, offset)?;
    let count = usize::from(u16_at(data, offset + 4)?);
    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::with_capacity(count + 1);
    let mut names = None;
    for i in 0..count {
        let record = offset + 12 + 16 * i;
        let tag: [u8; 4] = data.get(record..record + 4)?.try_into().ok()?;
        let start = usize::try_from(u32_at(data, record + 8)?).ok()?;
        let len = usize::try_from(u32_at(data, record + 12)?).ok()?;
        let bytes = data.get(start..start.checked_add(len)?)?;
        match &tag {
            b"name" => names = Some(bytes),
            b"DSIG" => {}
            b"cmap" => {
                let cmap = cmap_with_m(bytes).unwrap_or_else(|| bytes.to_vec());
                tables.push((tag, cmap));
            }
            _ => tables.push((tag, bytes.to_vec())),
        }
    }
    tables.push((*b"name", renamed_names(names, family, postscript)?));
    tables.sort_by_key(|(tag, _)| *tag);
    // The whole-file checksum is made with `head`'s adjustment at zero.
    let head = tables.iter_mut().find(|(tag, _)| tag == b"head");
    if let Some(adjustment) = head.and_then(|(_, h)| h.get_mut(8..12)) {
        adjustment.fill(0);
    }
    let mut out = Vec::new();
    let n = u16::try_from(tables.len()).ok()?;
    // 4096 tables or more do not fit the header's u16 fields.
    let size = n.checked_mul(16)?;
    let selector = 15 - n.leading_zeros() as u16;
    let range = (1u16 << selector) * 16;
    out.extend(version.to_be_bytes());
    for v in [n, range, selector, size - range] {
        out.extend(v.to_be_bytes());
    }
    let mut at = 12 + 16 * tables.len();
    for (tag, bytes) in &tables {
        out.extend(tag);
        out.extend(checksum(bytes).to_be_bytes());
        out.extend(u32::try_from(at).ok()?.to_be_bytes());
        out.extend(u32::try_from(bytes.len()).ok()?.to_be_bytes());
        at += padded(bytes.len());
    }
    let mut head_at = None;
    for (tag, bytes) in &tables {
        if tag == b"head" {
            head_at = Some(out.len());
        }
        out.extend(bytes);
        out.resize(padded(out.len()), 0);
    }
    if let Some(head) = head_at {
        let adjustment = 0xB1B0_AFBA_u32.wrapping_sub(checksum(&out));
        out.get_mut(head + 8..head + 12)?
            .copy_from_slice(&adjustment.to_be_bytes());
    }
    Some(out)
}

/// The `name` table (format 0) with `names`' records but [`RENAMED`]'s, and the family, full
/// and PostScript names in every platform, encoding and language the family was named in, and
/// in US English on Windows. A record that cannot be read is left out, as are language-tag
/// records (format 1), which have no language in format 0. Identical strings are stored once.
fn renamed_names(names: Option<&[u8]>, family: &str, postscript: &str) -> Option<Vec<u8>> {
    // (platform, encoding, language, name ID, string)
    let mut records: Vec<(u16, u16, u16, u16, Vec<u8>)> = Vec::new();
    let mut named_in = vec![WINDOWS_ENGLISH];
    let header = names.and_then(|table| Some((table, u16_at(table, 2)?, u16_at(table, 4)?)));
    if let Some((table, count, storage)) = header {
        for i in 0..usize::from(count) {
            let r = 6 + 12 * i;
            let [platform, encoding, language, id, len, at] =
                [0, 2, 4, 6, 8, 10].map(|o| u16_at(table, r + o));
            let (Some(platform), Some(encoding), Some(language), Some(id), Some(len), Some(at)) =
                (platform, encoding, language, id, len, at)
            else {
                continue;
            };
            if language >= 0x8000 {
                continue;
            }
            if id == 1 && !named_in.contains(&(platform, encoding, language)) {
                named_in.push((platform, encoding, language));
            }
            if RENAMED.contains(&id) {
                continue;
            }
            let start = usize::from(storage) + usize::from(at);
            let Some(string) = table.get(start..start + usize::from(len)) else {
                continue;
            };
            records.push((platform, encoding, language, id, string.to_vec()));
        }
    }
    for (platform, encoding, language) in named_in {
        for (id, text) in [(1, family), (4, family), (6, postscript)] {
            // Macintosh names are single-byte (Roman); the others UTF-16BE.
            let string = if platform == 1 {
                text.bytes().collect()
            } else {
                text.encode_utf16().flat_map(u16::to_be_bytes).collect()
            };
            records.push((platform, encoding, language, id, string));
        }
    }
    records.sort_by_key(|r| (r.0, r.1, r.2, r.3));
    let count = u16::try_from(records.len()).ok()?;
    let mut out = Vec::new();
    for v in [0, count, count.checked_mul(12)?.checked_add(6)?] {
        out.extend(v.to_be_bytes());
    }
    let mut storage: Vec<u8> = Vec::new();
    let mut stored: HashMap<&[u8], u16> = HashMap::new();
    for (platform, encoding, language, id, string) in &records {
        let len = u16::try_from(string.len()).ok()?;
        let at = match stored.get(string.as_slice()) {
            Some(at) => *at,
            None => {
                let at = u16::try_from(storage.len()).ok()?;
                storage.extend(string);
                stored.insert(string, at);
                at
            }
        };
        for v in [*platform, *encoding, *language, *id, len, at] {
            out.extend(v.to_be_bytes());
        }
    }
    out.extend(storage);
    Some(out)
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// `len` rounded up to the 4 bytes tables are aligned to.
fn padded(len: usize) -> usize {
    len.div_ceil(4) * 4
}

/// The OpenType checksum: the sum of the big-endian words, the last padded with zeros.
fn checksum(bytes: &[u8]) -> u32 {
    bytes.chunks(4).fold(0u32, |sum, word| {
        let mut w = [0; 4];
        w[..word.len()].copy_from_slice(word);
        sum.wrapping_add(u32::from_be_bytes(w))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use obs_fonts::FaceId;

    /// The table records of the font at `offset` in `data`: tag, offset, length.
    fn records(data: &[u8], offset: usize) -> Vec<([u8; 4], usize, usize)> {
        let n = usize::from(u16_at(data, offset + 4).unwrap());
        (0..n)
            .map(|i| {
                let r = offset + 12 + 16 * i;
                let tag = data[r..r + 4].try_into().unwrap();
                let at = u32_at(data, r + 8).unwrap() as usize;
                (tag, at, u32_at(data, r + 12).unwrap() as usize)
            })
            .collect()
    }

    fn table<'a>(data: &'a [u8], tag: &[u8; 4]) -> &'a [u8] {
        let (_, at, len) = records(data, 0)
            .into_iter()
            .find(|(t, _, _)| t == tag)
            .unwrap();
        &data[at..at + len]
    }

    /// Every name with `id` in the `name` table, as text.
    fn names(data: &[u8], id: u16) -> Vec<String> {
        let t = table(data, b"name");
        let storage = usize::from(u16_at(t, 4).unwrap());
        (0..usize::from(u16_at(t, 2).unwrap()))
            .filter_map(|i| {
                let r = 6 + 12 * i;
                (u16_at(t, r + 6) == Some(id)).then(|| {
                    let at = storage + usize::from(u16_at(t, r + 10).unwrap());
                    let s = &t[at..at + usize::from(u16_at(t, r + 8).unwrap())];
                    if u16_at(t, r) == Some(1) {
                        String::from_utf8(s.to_vec()).unwrap()
                    } else {
                        let units: Vec<u16> = (s.chunks(2))
                            .map(|c| u16::from_be_bytes([c[0], c[1]]))
                            .collect();
                        String::from_utf16(&units).unwrap()
                    }
                })
            })
            .collect()
    }

    /// Two font files as one collection (`.ttc`), their tables moved by where each now starts.
    fn collection(fonts: [&[u8]; 2]) -> Vec<u8> {
        let mut out = b"ttcf".to_vec();
        out.extend(0x0001_0000_u32.to_be_bytes());
        out.extend(2u32.to_be_bytes());
        let first = 12 + 8;
        out.extend((first as u32).to_be_bytes());
        out.extend(((first + fonts[0].len()) as u32).to_be_bytes());
        for font in fonts {
            let base = out.len();
            let mut moved = font.to_vec();
            for i in 0..records(font, 0).len() {
                let r = 12 + 16 * i + 8;
                let at = u32_at(font, r).unwrap() + base as u32;
                moved[r..r + 4].copy_from_slice(&at.to_be_bytes());
            }
            out.extend(moved);
        }
        out
    }

    /// The renamed face has only the new family, full and PostScript names (its subfamily
    /// and copyright stay), every other table byte for byte, and valid checksums.
    #[test]
    fn a_face_is_renamed_and_keeps_every_other_table() {
        let bold = FaceId::Bold.bundled_bytes().unwrap();
        let out = renamed_face(bold, 0, "OBS Face 1", "OBSFace-1").unwrap();
        assert_eq!(names(bold, 1)[0], "Gentium Plus");
        for id in [1, 4] {
            let n = names(&out, id);
            assert!(
                !n.is_empty() && n.iter().all(|n| n == "OBS Face 1"),
                "{n:?}"
            );
        }
        assert!(names(&out, 6).iter().all(|n| n == "OBSFace-1"));
        assert!(names(&out, 16).is_empty());
        assert_eq!(names(&out, 2), names(bold, 2), "the subfamily stays");
        assert_eq!(names(&out, 0), names(bold, 0), "the copyright stays");
        for (tag, at, len) in records(bold, 0) {
            if &tag != b"name" && &tag != b"head" {
                assert_eq!(table(&out, &tag), &bold[at..at + len], "{tag:?}");
            }
        }
        for (i, (tag, at, len)) in records(&out, 0).into_iter().enumerate() {
            let expected = u32_at(&out, 12 + 16 * i + 4).unwrap();
            let mut bytes = out[at..at + len].to_vec();
            if &tag == b"head" {
                bytes[8..12].fill(0);
            }
            assert_eq!(checksum(&bytes), expected, "{tag:?}");
        }
        assert_eq!(
            checksum(&out),
            0xB1B0_AFBA,
            "the whole file sums to the magic number"
        );
        // `obs-fonts` reads it as the same face.
        let id = obs_fonts::load_user_face(std::sync::Arc::new(out), 0).unwrap();
        let (renamed, original) = (obs_fonts::face(id).unwrap(), obs_fonts::face(FaceId::Bold));
        let original = original.unwrap();
        assert_eq!(renamed.metrics, original.metrics);
        assert_eq!(renamed.attributes(), original.attributes());
        for c in "mWאα".chars() {
            assert_eq!(renamed.advance_of(c), original.advance_of(c), "{c}");
        }
        obs_fonts::unload_user_face(id);
    }

    /// #517: a face without an `m` (Ezra SIL without Latin letters, a Hebrew-only font) is
    /// given one, mapped to its mem's glyph, so GPUI's text systems take it; every other table
    /// stays the face's, the checksums hold, and `obs-fonts` reads every other character, and
    /// its glyph, as in the face.
    #[test]
    fn a_face_without_an_m_is_given_one() {
        use crate::fonts::cmap_with_m::tests::{
            cmap_of, decoded, records as cmap_records, subtable, without_latin,
        };
        let hebrew_only = without_latin(FaceId::Hebrew.bundled_bytes().unwrap());
        let out = renamed_face(&hebrew_only, 0, "OBS Face 13", "OBSFace-13").unwrap();
        for (tag, at, len) in records(&hebrew_only, 0) {
            if !matches!(&tag, b"name" | b"head" | b"cmap") {
                assert_eq!(table(&out, &tag), &hebrew_only[at..at + len], "{tag:?}");
            }
        }
        assert_eq!(checksum(&out), 0xB1B0_AFBA);
        let (before, after) = (cmap_of(&hebrew_only), cmap_of(&out));
        let unicode = |cmap| {
            let (_, _, offset) = (cmap_records(cmap).into_iter())
                .find(|r| (r.0, r.1) == (3, 1))
                .unwrap();
            decoded(subtable(cmap, offset))
        };
        let (old, new) = (unicode(before), unicode(after));
        assert!(!old.contains_key(&0x6D));
        assert_eq!(new.get(&0x6D), old.get(&0x05DE), "m is mem's glyph");
        assert_eq!(new.len(), old.len() + 1);
        assert!(old.iter().all(|(c, g)| new.get(c) == Some(g)));

        let id = obs_fonts::load_user_face(std::sync::Arc::new(out), 0).unwrap();
        let original = obs_fonts::load_user_face(std::sync::Arc::new(hebrew_only), 0).unwrap();
        let (renamed, original_face) = (obs_fonts::face(id).unwrap(), obs_fonts::face(original));
        let original_face = original_face.unwrap();
        assert!(renamed.covers('m') && !original_face.covers('m'));
        for c in (0..0x1_0000)
            .filter_map(char::from_u32)
            .filter(|c| *c != 'm')
        {
            assert_eq!(renamed.covers(c), original_face.covers(c), "{c:?}");
            assert_eq!(renamed.advance_of(c), original_face.advance_of(c), "{c:?}");
        }
        obs_fonts::unload_user_face(id);
        obs_fonts::unload_user_face(original);
    }

    /// A face of a collection is taken out of it: its own tables, not the first face's.
    #[test]
    fn a_face_of_a_collection_is_the_one_asked_for() {
        let regular = FaceId::Regular.bundled_bytes().unwrap();
        let bold = FaceId::Bold.bundled_bytes().unwrap();
        let ttc = collection([regular, bold]);
        let out = renamed_face(&ttc, 1, "OBS Face 2", "OBSFace-2").unwrap();
        assert_eq!(table(&out, b"hmtx"), table(bold, b"hmtx"));
        assert_eq!(names(&out, 2), names(bold, 2));
        let first = renamed_face(&ttc, 0, "OBS Face 3", "OBSFace-3").unwrap();
        assert_eq!(table(&first, b"hmtx"), table(regular, b"hmtx"));
        assert_eq!(renamed_face(&ttc, 2, "OBS Face 4", "OBSFace-4"), None);
        assert_eq!(renamed_face(regular, 1, "OBS Face 5", "OBSFace-5"), None);
        assert_eq!(
            renamed_face(b"not a font", 0, "OBS Face 6", "OBSFace-6"),
            None
        );
    }

    /// A face of a collection past its `numFonts` is not taken from where its offset would
    /// be (the first face's tables).
    #[test]
    fn a_face_past_the_collections_count_is_none() {
        let regular = FaceId::Regular.bundled_bytes().unwrap();
        let bold = FaceId::Bold.bundled_bytes().unwrap();
        let mut ttc = collection([regular, bold]);
        ttc[8..12].copy_from_slice(&1u32.to_be_bytes());
        assert!(renamed_face(&ttc, 0, "OBS Face 7", "OBSFace-7").is_some());
        assert_eq!(renamed_face(&ttc, 1, "OBS Face 8", "OBSFace-8"), None);
    }

    /// 4096 tables (with the new `name`) do not fit the table directory's u16 fields: no file,
    /// and no overflow.
    #[test]
    fn a_face_with_4096_tables_is_none() {
        let count = 4095u16;
        let mut font = 0x0001_0000_u32.to_be_bytes().to_vec();
        font.extend(count.to_be_bytes());
        font.extend([0; 6]);
        for i in 0..count {
            let [hi, lo] = i.to_be_bytes();
            font.extend([b'x', hi, lo, b'x']);
            font.extend([0; 12]);
        }
        assert_eq!(renamed_face(&font, 0, "OBS Face 9", "OBSFace-9"), None);
    }

    /// A format-0 `name` table: records (platform, encoding, language, ID, length, offset)
    /// over `storage`.
    fn name_table(records: &[[u16; 6]], storage: &[u8]) -> Vec<u8> {
        let count = records.len() as u16;
        let mut out = Vec::new();
        for v in [0, count, 6 + 12 * count] {
            out.extend(v.to_be_bytes());
        }
        for record in records {
            for v in record {
                out.extend(v.to_be_bytes());
            }
        }
        out.extend(storage);
        out
    }

    /// A `name` table's records: platform, encoding, language, ID and string.
    fn name_records(table: &[u8]) -> Vec<(u16, u16, u16, u16, Vec<u8>)> {
        let storage = usize::from(u16_at(table, 4).unwrap());
        (0..usize::from(u16_at(table, 2).unwrap()))
            .map(|i| {
                let [p, e, l, id, len, at] =
                    [0, 2, 4, 6, 8, 10].map(|o| u16_at(table, 6 + 12 * i + o).unwrap());
                let at = storage + usize::from(at);
                (p, e, l, id, table[at..at + usize::from(len)].to_vec())
            })
            .collect()
    }

    /// Language-tag records (language 0x8000 and up) have no language in format 0: the family
    /// is not named in them, and their strings are left out.
    #[test]
    fn language_tag_records_are_left_out() {
        let input = name_table(
            &[
                [3, 1, 0x0409, 1, 2, 0],
                [3, 1, 0x8000, 1, 2, 0],
                [3, 1, 0x8001, 2, 2, 0],
            ],
            b"\0F",
        );
        let out = renamed_names(Some(&input), "OBS Face 10", "OBSFace-10").unwrap();
        let records = name_records(&out);
        assert!(!records.is_empty());
        assert!(records.iter().all(|r| r.2 < 0x8000), "{records:?}");
    }

    /// A record whose string is not in the table is left out; the others, and the face, stay.
    #[test]
    fn a_bad_name_record_is_left_out() {
        let input = name_table(
            &[[3, 1, 0x0409, 0, 4, 1000], [3, 1, 0x0409, 2, 2, 0]],
            b"\0R",
        );
        let out = renamed_names(Some(&input), "OBS Face 11", "OBSFace-11").unwrap();
        let records = name_records(&out);
        assert!(records.iter().all(|r| r.3 != 0), "{records:?}");
        assert!(records.contains(&(3, 1, 0x0409, 2, b"\0R".to_vec())));
    }

    /// Identical strings are stored once: a 40 KB string under two IDs, and the new names in
    /// several languages, fit the table's 64 KiB of storage.
    #[test]
    fn identical_name_strings_are_stored_once() {
        let long = vec![b'a'; 40_000];
        let input = name_table(
            &[
                [3, 1, 0x0409, 0, 40_000, 0],
                [3, 1, 0x0409, 13, 40_000, 0],
                [3, 1, 0x0407, 1, 0, 0],
                [3, 1, 0x040C, 1, 0, 0],
            ],
            &long,
        );
        let out = renamed_names(Some(&input), "OBS Face 12", "OBSFace-12").unwrap();
        let records = name_records(&out);
        assert_eq!(
            records.len(),
            2 + 3 * 3,
            "{:?}",
            records.iter().map(|r| r.3).collect::<Vec<_>>()
        );
        assert!(records.iter().any(|r| r.3 == 13 && r.4 == long));
        let family = "OBS Face 12".encode_utf16().count() * 2;
        let postscript = "OBSFace-12".encode_utf16().count() * 2;
        let storage = out.len() - (6 + 12 * records.len());
        assert_eq!(storage, 40_000 + family + postscript);
    }
}
