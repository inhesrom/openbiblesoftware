//! An `m` for a face that has none (#517). GPUI's CoreText and cosmic-text systems refuse a
//! font that does not map `m` (they measure an `em` by it), which is every Hebrew-only font and
//! many other script-only ones; egui draws them. A reading face is painted by glyph id
//! (`reading::ReadingFonts`), never laid out by GPUI from characters, so the face added to GPUI
//! (`renamed_face`) can map U+006D to one of its own glyphs without that glyph ever standing for
//! an `m` on screen. `obs-fonts` lays the face out from the original file, which still has no
//! `m`.
//!
//! Each Unicode or symbol subtable of format 4 or 12 that does not map U+006D gets an entry for
//! it, every other mapping unchanged. The patched subtables are added after the table's own
//! bytes and their encoding records pointed at them (records that shared a subtable still share
//! one); the old subtables stay in place, unreferenced.

/// U+006D, the letter GPUI's text systems look for.
const M: u32 = 0x6D;

/// Where a symbol subtable maps `m`: U+F06D. skrifa, harfrust and swash (cosmic-text) look for
/// a character up to U+00FF there in a symbol subtable that does not map the character itself;
/// CoreText does not, and refuses a font whose `m` is only there, so such a subtable gets
/// U+006D too, mapped to the same glyph.
const SYMBOL_M: u32 = 0xF000 + M;

/// What `m` is mapped to when no subtable has a glyph for it (at U+006D, or a symbol
/// subtable's at U+F06D): the glyph of the first of these the subtable maps (Hebrew mem, Greek
/// mu), else of its first character after the space.
const M_STAND_INS: [u32; 2] = [0x05DE, 0x03BC];

/// The `cmap` table `cmap` with U+006D mapped in every Unicode or symbol subtable of format 4
/// or 12 that lacks it: to the glyph `m` has in one of them (at U+006D, else in a symbol one at
/// [`SYMBOL_M`]), so a face whose symbol subtable maps `m` and whose Unicode one does not keeps
/// its own `m` in both (#521's review); else to a [`M_STAND_INS`] stand-in. `None` when no
/// subtable needed it or could take it (a subtable that cannot be read, or would not fit its
/// format, is left as it is).
pub(crate) fn cmap_with_m(cmap: &[u8]) -> Option<Vec<u8>> {
    let count = usize::from(u16_at(cmap, 2)?);
    // Each Unicode or symbol record: where it is, its subtable's offset, whether it is a
    // symbol record, and its subtable (`None`: not of format 4 or 12, or not readable).
    let mut subtables: Vec<(usize, u32, bool, Option<Subtable>)> = Vec::new();
    for i in 0..count {
        let record = 4 + 8 * i;
        let platform = u16_at(cmap, record)?;
        let encoding = u16_at(cmap, record + 2)?;
        let offset = u32_at(cmap, record + 4)?;
        if matches!((platform, encoding), (0, _) | (3, 0 | 1 | 10)) {
            let symbol = (platform, encoding) == (3, 0);
            subtables.push((record, offset, symbol, Subtable::read(cmap, offset)));
        }
    }
    let read = || {
        subtables
            .iter()
            .filter_map(|(_, _, symbol, t)| Some((*symbol, t.as_ref()?)))
    };
    let own_m = (read().map(|(_, t)| t.glyph(M)))
        .chain(
            read()
                .filter(|(symbol, _)| *symbol)
                .map(|(_, t)| t.glyph(SYMBOL_M)),
        )
        .find(|g| *g != 0);
    let mut out = cmap.to_vec();
    // Old subtable offset → the patched copy's offset.
    let mut patched: Vec<(u32, u32)> = Vec::new();
    for (record, offset, _, subtable) in subtables {
        let new_offset = match patched.iter().find(|(old, _)| *old == offset) {
            Some((_, new)) => *new,
            None => {
                let Some(subtable) = subtable.and_then(|t| t.with_m(own_m)) else {
                    continue;
                };
                out.resize(out.len().div_ceil(4) * 4, 0);
                let new = u32::try_from(out.len()).ok()?;
                out.extend(subtable);
                patched.push((offset, new));
                new
            }
        };
        out.get_mut(record + 4..record + 8)?
            .copy_from_slice(&new_offset.to_be_bytes());
    }
    (!patched.is_empty()).then_some(out)
}

/// A subtable `cmap_with_m` can patch.
enum Subtable {
    Format4(Format4),
    Format12(Format12),
}

impl Subtable {
    /// The subtable at `offset` in `cmap`. `None` when it is not of format 4 or 12 or cannot
    /// be read.
    fn read(cmap: &[u8], offset: u32) -> Option<Self> {
        let start = usize::try_from(offset).ok()?;
        match u16_at(cmap, start)? {
            4 => {
                let len = usize::from(u16_at(cmap, start + 2)?);
                let table = cmap.get(start..start.checked_add(len)?)?;
                Format4::read(table).map(Self::Format4)
            }
            12 => {
                let len = usize::try_from(u32_at(cmap, start + 4)?).ok()?;
                let table = cmap.get(start..start.checked_add(len)?)?;
                Format12::read(table).map(Self::Format12)
            }
            _ => None,
        }
    }

    /// The glyph `c` is mapped to (0: none).
    fn glyph(&self, c: u32) -> u16 {
        match self {
            Self::Format4(t) => t.glyph(c),
            Self::Format12(t) => t.glyph(c),
        }
    }

    /// The subtable's bytes with U+006D mapped to `own_m` (the glyph `m` has in the face's
    /// `cmap`), else to a [`M_STAND_INS`] stand-in. `None` when it maps U+006D already or
    /// cannot be patched.
    fn with_m(self, own_m: Option<u16>) -> Option<Vec<u8>> {
        if self.glyph(M) != 0 {
            return None;
        }
        let glyph = own_m
            .or_else(|| {
                (M_STAND_INS.into_iter())
                    .map(|c| self.glyph(c))
                    .find(|g| *g != 0)
            })
            .or_else(|| match &self {
                Self::Format4(t) => t.first_glyph_after(0x20),
                Self::Format12(t) => t.first_glyph_after(0x20),
            })?;
        match self {
            Self::Format4(t) => t.with(M, glyph)?.write(),
            Self::Format12(t) => t.with(M, glyph).write(),
        }
    }
}

/// A format-4 segment: its characters, `idDelta`, and where its glyph ids start in the glyph id
/// array (`None` for `idRangeOffset` 0: the glyph is the character plus `idDelta`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Segment {
    start: u16,
    end: u16,
    delta: u16,
    array_at: Option<usize>,
}

/// A format-4 subtable (segment mapping to delta values): its language, segments (sorted,
/// apart) and glyph id array.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Format4 {
    language: u16,
    segments: Vec<Segment>,
    glyph_ids: Vec<u16>,
}

impl Format4 {
    /// `None` when a segment is out of order, overlaps the one before, or points past the
    /// glyph id array.
    fn read(table: &[u8]) -> Option<Self> {
        let count = usize::from(u16_at(table, 6)? / 2);
        let array = 16 + 8 * count;
        let glyph_ids = (0..table.len().saturating_sub(array) / 2)
            .map(|i| u16_at(table, array + 2 * i))
            .collect::<Option<Vec<_>>>()?;
        let mut segments: Vec<Segment> = Vec::with_capacity(count);
        for i in 0..count {
            let end = u16_at(table, 14 + 2 * i)?;
            let start = u16_at(table, 16 + 2 * count + 2 * i)?;
            let mut delta = u16_at(table, 16 + 4 * count + 2 * i)?;
            let range_offset = usize::from(u16_at(table, 16 + 6 * count + 2 * i)?);
            if start > end || segments.last().is_some_and(|s| s.end >= start) {
                return None;
            }
            let array_at = if range_offset == 0 {
                None
            } else if start == 0xFFFF {
                // The closing segment, which maps nothing; some fonts point it anywhere. It is
                // written as the specification has it.
                delta = 1;
                None
            } else {
                // From the segment's own idRangeOffset word; the array starts after the last.
                let from_array = (range_offset + 2 * i).checked_sub(2 * count)?;
                let at = (from_array % 2 == 0).then_some(from_array / 2)?;
                (at + usize::from(end - start) < glyph_ids.len()).then_some(at)
            };
            if range_offset != 0 && start != 0xFFFF && array_at.is_none() {
                return None;
            }
            segments.push(Segment {
                start,
                end,
                delta,
                array_at,
            });
        }
        Some(Self {
            language: u16_at(table, 4)?,
            segments,
            glyph_ids,
        })
    }

    /// The glyph segment `s` maps `c` to (0: none).
    fn glyph_in(&self, s: &Segment, c: u16) -> u16 {
        match s.array_at {
            None => c.wrapping_add(s.delta),
            Some(at) => match self.glyph_ids.get(at + usize::from(c - s.start)) {
                None | Some(0) => 0,
                Some(g) => g.wrapping_add(s.delta),
            },
        }
    }

    /// The glyph `c` is mapped to (0: none).
    fn glyph(&self, c: u32) -> u16 {
        let Ok(c) = u16::try_from(c) else { return 0 };
        let at = self.segments.partition_point(|s| s.end < c);
        match self.segments.get(at).filter(|s| s.start <= c) {
            Some(s) => self.glyph_in(s, c),
            None => 0,
        }
    }

    /// The glyph of the first character after `after` that is mapped to one.
    fn first_glyph_after(&self, after: u16) -> Option<u16> {
        (self.segments.iter())
            .flat_map(|s| (s.start.max(after + 1)..=s.end).map(move |c| self.glyph_in(s, c)))
            .find(|g| *g != 0)
    }

    /// The subtable with `c` mapped to `glyph`: a segment of its own, cut out of the segment
    /// that held it (which mapped it to nothing), if any.
    fn with(mut self, c: u32, glyph: u16) -> Option<Self> {
        let c = u16::try_from(c).ok()?;
        let own = Segment {
            start: c,
            end: c,
            delta: glyph.wrapping_sub(c),
            array_at: None,
        };
        let at = self.segments.partition_point(|s| s.end < c);
        match self.segments.get(at).copied().filter(|s| s.start <= c) {
            Some(held) => {
                let mut put = Vec::with_capacity(3);
                if held.start < c {
                    put.push(Segment { end: c - 1, ..held });
                }
                put.push(own);
                if c < held.end {
                    let array_at = held.array_at.map(|a| a + usize::from(c + 1 - held.start));
                    put.push(Segment {
                        start: c + 1,
                        array_at,
                        ..held
                    });
                }
                self.segments.splice(at..=at, put);
            }
            None => self.segments.insert(at, own),
        }
        Some(self)
    }

    /// The subtable's bytes. `None` when it passes the 64 KiB a format-4 subtable can hold.
    fn write(&self) -> Option<Vec<u8>> {
        let count = u16::try_from(self.segments.len()).ok()?;
        let length = 16 + 8 * self.segments.len() + 2 * self.glyph_ids.len();
        let length = u16::try_from(length).ok()?;
        // count ≤ 8189 here (the length fits a u16), so none of these overflow.
        let selector = 15 - count.leading_zeros() as u16;
        let search_range = 2 * (1u16 << selector);
        let mut out = Vec::with_capacity(usize::from(length));
        for v in [4, length, self.language, 2 * count, search_range, selector] {
            out.extend(v.to_be_bytes());
        }
        out.extend((2 * count - search_range).to_be_bytes());
        let segments = &self.segments;
        segments
            .iter()
            .for_each(|s| out.extend(s.end.to_be_bytes()));
        out.extend([0, 0]);
        segments
            .iter()
            .for_each(|s| out.extend(s.start.to_be_bytes()));
        segments
            .iter()
            .for_each(|s| out.extend(s.delta.to_be_bytes()));
        for (i, s) in segments.iter().enumerate() {
            let offset = s
                .array_at
                .map_or(0, |at| 2 * (self.segments.len() - i + at));
            out.extend(u16::try_from(offset).ok()?.to_be_bytes());
        }
        self.glyph_ids
            .iter()
            .for_each(|g| out.extend(g.to_be_bytes()));
        Some(out)
    }
}

/// A format-12 subtable (segmented coverage): its language and groups (first character, last,
/// first glyph), sorted and apart.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Format12 {
    language: u32,
    groups: Vec<(u32, u32, u32)>,
}

impl Format12 {
    /// `None` when a group is out of order or overlaps the one before.
    fn read(table: &[u8]) -> Option<Self> {
        let count = usize::try_from(u32_at(table, 12)?).ok()?;
        let mut groups: Vec<(u32, u32, u32)> = Vec::new();
        for i in 0..count {
            let at = 16 + 12 * i;
            let group = (
                u32_at(table, at)?,
                u32_at(table, at + 4)?,
                u32_at(table, at + 8)?,
            );
            if group.0 > group.1 || groups.last().is_some_and(|g| g.1 >= group.0) {
                return None;
            }
            groups.push(group);
        }
        Some(Self {
            language: u32_at(table, 8)?,
            groups,
        })
    }

    /// The glyph `c` is mapped to (0: none). Glyph ids are 16-bit in every other table.
    #[allow(clippy::cast_possible_truncation)]
    fn glyph(&self, c: u32) -> u16 {
        let at = self.groups.partition_point(|g| g.1 < c);
        (self.groups.get(at))
            .filter(|g| g.0 <= c)
            .map_or(0, |g| g.2.wrapping_add(c - g.0) as u16)
    }

    /// The glyph of the first character after `after` that is mapped to one.
    fn first_glyph_after(&self, after: u32) -> Option<u16> {
        (self.groups.iter())
            .flat_map(|g| (g.0.max(after + 1)..=g.1).map(|c| self.glyph(c)))
            .find(|g| *g != 0)
    }

    /// The subtable with `c` mapped to `glyph`: a group of its own, cut out of the group that
    /// held it (which mapped it to glyph 0), if any.
    fn with(mut self, c: u32, glyph: u16) -> Self {
        let own = (c, c, u32::from(glyph));
        let at = self.groups.partition_point(|g| g.1 < c);
        match self.groups.get(at).copied().filter(|g| g.0 <= c) {
            Some((start, end, first)) => {
                let mut put = Vec::with_capacity(3);
                if start < c {
                    put.push((start, c - 1, first));
                }
                put.push(own);
                if c < end {
                    put.push((c + 1, end, first.wrapping_add(c + 1 - start)));
                }
                self.groups.splice(at..=at, put);
            }
            None => self.groups.insert(at, own),
        }
        self
    }

    /// The subtable's bytes. `None` when its length passes a u32.
    fn write(&self) -> Option<Vec<u8>> {
        let count = u32::try_from(self.groups.len()).ok()?;
        let length = count.checked_mul(12)?.checked_add(16)?;
        let mut out = Vec::new();
        out.extend(12u16.to_be_bytes());
        out.extend(0u16.to_be_bytes());
        for v in [length, self.language, count] {
            out.extend(v.to_be_bytes());
        }
        for (start, end, first) in &self.groups {
            for v in [start, end, first] {
                out.extend(v.to_be_bytes());
            }
        }
        Some(out)
    }
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
pub(super) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use obs_fonts::FaceId;
    use std::collections::BTreeMap;

    /// Where table `tag` of the font file `font` starts, and its length.
    fn table_at(font: &[u8], tag: &[u8; 4]) -> (usize, usize) {
        let n = usize::from(u16_at(font, 4).unwrap());
        let r = (0..n)
            .map(|i| 12 + 16 * i)
            .find(|r| &font[*r..*r + 4] == tag)
            .unwrap();
        (
            u32_at(font, r + 8).unwrap() as usize,
            u32_at(font, r + 12).unwrap() as usize,
        )
    }

    pub(in crate::fonts) fn cmap_of(font: &[u8]) -> &[u8] {
        let (at, len) = table_at(font, b"cmap");
        &font[at..at + len]
    }

    /// A `cmap`'s encoding records: platform, encoding, subtable offset.
    pub(in crate::fonts) fn records(cmap: &[u8]) -> Vec<(u16, u16, usize)> {
        (0..usize::from(u16_at(cmap, 2).unwrap()))
            .map(|i| {
                let r = 4 + 8 * i;
                let offset = u32_at(cmap, r + 4).unwrap() as usize;
                (
                    u16_at(cmap, r).unwrap(),
                    u16_at(cmap, r + 2).unwrap(),
                    offset,
                )
            })
            .collect()
    }

    /// Every character a format 4 or 12 subtable maps, and its glyph, read as the OpenType
    /// specification has it (not by the code under test).
    pub(in crate::fonts) fn decoded(subtable: &[u8]) -> BTreeMap<u32, u16> {
        let at = |o: usize| u16_at(subtable, o).unwrap();
        let mut out = BTreeMap::new();
        match at(0) {
            4 => {
                let n = usize::from(at(6) / 2);
                for i in 0..n {
                    let (end, start) = (at(14 + 2 * i), at(16 + 2 * n + 2 * i));
                    let delta = at(16 + 4 * n + 2 * i);
                    let range_word = 16 + 6 * n + 2 * i;
                    let range = usize::from(at(range_word));
                    for c in start..=end {
                        let g = if range == 0 {
                            c.wrapping_add(delta)
                        } else {
                            match at(range_word + range + 2 * usize::from(c - start)) {
                                0 => 0,
                                g => g.wrapping_add(delta),
                            }
                        };
                        if g != 0 && c != 0xFFFF {
                            out.insert(u32::from(c), g);
                        }
                    }
                }
            }
            12 => {
                for i in 0..u32_at(subtable, 12).unwrap() as usize {
                    let w = |o: usize| u32_at(subtable, 16 + 12 * i + o).unwrap();
                    for c in w(0)..=w(4) {
                        let g = (w(8) + c - w(0)) as u16;
                        if g != 0 {
                            out.insert(c, g);
                        }
                    }
                }
            }
            f => panic!("format {f}"),
        }
        out
    }

    /// Checks a format 4 or 12 subtable's structure: its length, the binary search fields,
    /// segments or groups sorted and apart, format 4's closing 0xFFFF segment and reserved pad.
    pub(in crate::fonts) fn assert_valid(subtable: &[u8]) {
        let at = |o: usize| u16_at(subtable, o).unwrap();
        match at(0) {
            4 => {
                assert_eq!(usize::from(at(2)), subtable.len(), "length");
                let n = usize::from(at(6) / 2);
                assert_eq!(at(6) % 2, 0);
                let power = 1usize << (usize::BITS - 1 - n.leading_zeros());
                assert_eq!(usize::from(at(8)), 2 * power, "searchRange");
                assert_eq!(1usize << at(10), power, "entrySelector");
                assert_eq!(usize::from(at(12)), 2 * n - 2 * power, "rangeShift");
                assert_eq!(at(14 + 2 * n), 0, "reservedPad");
                let end = |i: usize| at(14 + 2 * i);
                let start = |i: usize| at(16 + 2 * n + 2 * i);
                assert_eq!((start(n - 1), end(n - 1)), (0xFFFF, 0xFFFF), "closing");
                for i in 0..n {
                    assert!(start(i) <= end(i), "segment {i}");
                    if i > 0 {
                        assert!(end(i - 1) < start(i), "segment {i} after {}", i - 1);
                    }
                    let range_word = 16 + 6 * n + 2 * i;
                    let range = usize::from(at(range_word));
                    if range != 0 {
                        assert_eq!(range % 2, 0);
                        let last = range_word + range + 2 * usize::from(end(i) - start(i));
                        assert!(last + 2 <= subtable.len(), "segment {i}'s glyph ids");
                    }
                }
            }
            12 => {
                let groups = u32_at(subtable, 12).unwrap() as usize;
                assert_eq!(u32_at(subtable, 4).unwrap() as usize, subtable.len());
                assert_eq!(16 + 12 * groups, subtable.len());
                let w = |i: usize, o: usize| u32_at(subtable, 16 + 12 * i + o).unwrap();
                for i in 0..groups {
                    assert!(w(i, 0) <= w(i, 4), "group {i}");
                    if i > 0 {
                        assert!(w(i - 1, 4) < w(i, 0), "group {i} after {}", i - 1);
                    }
                }
            }
            f => panic!("format {f}"),
        }
    }

    /// The subtable a record's `offset` points to in `cmap`.
    pub(in crate::fonts) fn subtable(cmap: &[u8], offset: usize) -> &[u8] {
        let len = match u16_at(cmap, offset).unwrap() {
            4 => usize::from(u16_at(cmap, offset + 2).unwrap()),
            12 => u32_at(cmap, offset + 4).unwrap() as usize,
            f => panic!("format {f}"),
        };
        &cmap[offset..offset + len]
    }

    /// A format 4 subtable of `segments` (start, end, idDelta, idRangeOffset) and `glyph_ids`,
    /// its search fields worked out here; a closing 0xFFFF segment is added.
    fn format4(segments: &[(u16, u16, u16, u16)], glyph_ids: &[u16]) -> Vec<u8> {
        let mut segments = segments.to_vec();
        segments.push((0xFFFF, 0xFFFF, 1, 0));
        let n = segments.len() as u16;
        let power = 1u16 << (15 - n.leading_zeros());
        let len = 16 + 8 * n + 2 * glyph_ids.len() as u16;
        let mut out = Vec::new();
        for v in [
            4,
            len,
            0,
            2 * n,
            2 * power,
            power.trailing_zeros() as u16,
            2 * (n - power),
        ] {
            out.extend(v.to_be_bytes());
        }
        segments.iter().for_each(|s| out.extend(s.1.to_be_bytes()));
        out.extend([0, 0]);
        segments.iter().for_each(|s| out.extend(s.0.to_be_bytes()));
        segments.iter().for_each(|s| out.extend(s.2.to_be_bytes()));
        segments.iter().for_each(|s| out.extend(s.3.to_be_bytes()));
        glyph_ids.iter().for_each(|g| out.extend(g.to_be_bytes()));
        out
    }

    /// A format 12 subtable of `groups` (first character, last, first glyph).
    fn format12(groups: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut out = vec![0, 12, 0, 0];
        let n = groups.len() as u32;
        for v in [16 + 12 * n, 0, n] {
            out.extend(v.to_be_bytes());
        }
        for (a, b, g) in groups {
            for v in [a, b, g] {
                out.extend(v.to_be_bytes());
            }
        }
        out
    }

    /// A `cmap` table of one subtable, under each of the (platform, encoding) `records`.
    fn cmap(records: &[(u16, u16)], subtable: Vec<u8>) -> Vec<u8> {
        cmap_of_subtables(&[(records, subtable)])
    }

    /// (platform, encoding) records, and the subtable they point to.
    type RecordedSubtable<'a> = (&'a [(u16, u16)], Vec<u8>);

    /// A `cmap` table of `subtables`, each under its (platform, encoding) records.
    fn cmap_of_subtables(subtables: &[RecordedSubtable]) -> Vec<u8> {
        let count: usize = subtables.iter().map(|(records, _)| records.len()).sum();
        let mut out = vec![0, 0];
        out.extend((count as u16).to_be_bytes());
        let mut at = 4 + 8 * count as u32;
        for (records, subtable) in subtables {
            for (platform, encoding) in *records {
                out.extend(platform.to_be_bytes());
                out.extend(encoding.to_be_bytes());
                out.extend(at.to_be_bytes());
            }
            at += subtable.len() as u32;
        }
        subtables.iter().for_each(|(_, s)| out.extend(s));
        out
    }

    /// `cmap_with_m` of a cmap with one subtable: the patched subtable, checked to be valid
    /// and to map what `before` did plus `m`, which it maps to the returned glyph.
    fn patched_one(before: &[u8]) -> (Vec<u8>, u16) {
        let table = cmap(&[(3, 1)], before.to_vec());
        let out = cmap_with_m(&table).expect("patched");
        // The one record (12 bytes in) points elsewhere; the old subtable stays.
        assert_eq!(
            &out[12..table.len()],
            &table[12..],
            "the table's own bytes stay"
        );
        let (_, _, offset) = records(&out)[0];
        let after = subtable(&out, offset).to_vec();
        assert_valid(&after);
        let mut expected = decoded(before);
        let m = *decoded(&after).get(&0x6D).expect("m is mapped");
        expected.insert(0x6D, m);
        assert_eq!(decoded(&after), expected, "every other character as before");
        (after, m)
    }

    /// A format 4 subtable with no segment for `m` gets one of its own, mapped to mem's glyph;
    /// the segments after it, one reading the glyph id array, keep their glyphs.
    #[test]
    fn a_format_4_subtable_gets_a_segment_for_m() {
        // 0x20–0x40 → 3…; alef–tav (U+05D0–U+05EA) → 100…; U+FB1D–U+FB1F through the array.
        let before = format4(
            &[
                (0x20, 0x40, 3u16.wrapping_sub(0x20), 0),
                (0x5D0, 0x5EA, 100u16.wrapping_sub(0x5D0), 0),
                (0xFB1D, 0xFB1F, 0, 2 * 2),
            ],
            &[200, 0, 202],
        );
        assert_valid(&before);
        let (after, m) = patched_one(&before);
        assert_eq!(m, 100 + 0x0E, "mem's glyph");
        assert_eq!(u16_at(&after, 6), Some(2 * 5), "one segment more");
    }

    /// A segment that holds `m` but maps it to nothing (through the glyph id array) is cut
    /// around it; its glyph ids above `m`, and a later segment's, are still found.
    #[test]
    fn a_segment_that_maps_m_to_nothing_is_cut_around_it() {
        let ids: Vec<u16> = (0x60..=0x70)
            .map(|c| if c == 0x6D { 0 } else { c - 0x40 })
            .collect();
        let n = 3; // with the closing segment
        let before = format4(
            &[
                (0x60, 0x70, 0, 2 * n),
                (0x3B1, 0x3C9, 500u16.wrapping_sub(0x3B1), 0),
            ],
            &ids,
        );
        assert_valid(&before);
        assert!(!decoded(&before).contains_key(&0x6D));
        let (after, m) = patched_one(&before);
        assert_eq!(m, 500 + 11, "mu's glyph (no mem)");
        assert_eq!(
            u16_at(&after, 6),
            Some(2 * 5),
            "60–6C, 6D, 6E–70, α–ω, closing"
        );
    }

    /// The first glyph after the space stands in when there is no mem or mu.
    #[test]
    fn without_mem_or_mu_the_first_character_after_the_space_stands_in() {
        let before = format4(&[(0x20, 0x22, 7u16.wrapping_sub(0x20), 0)], &[]);
        assert_eq!(patched_one(&before).1, 8);
    }

    /// A format 12 subtable with no group for `m` gets one; a group holding `m` at glyph 0 is
    /// cut around it.
    #[test]
    fn a_format_12_subtable_gets_a_group_for_m() {
        let before = format12(&[
            (0x20, 0x40, 3),
            (0x5D0, 0x5EA, 100),
            (0x1D400, 0x1D433, 900),
        ]);
        assert_valid(&before);
        let (after, m) = patched_one(&before);
        assert_eq!(m, 100 + 0x0E);
        assert_eq!(u32_at(&after, 12), Some(4));

        let before = format12(&[(0x60, 0x6C, 1), (0x6D, 0x70, 0), (0x3B1, 0x3C9, 500)]);
        let (after, m) = patched_one(&before);
        assert_eq!(m, 500 + 11);
        assert_eq!(u32_at(&after, 12), Some(4), "60–6C, 6D, 6E–70, α–ω");
    }

    /// A cmap whose subtables map `m` is left as it is: the bundled fonts'.
    #[test]
    fn a_cmap_that_maps_m_is_left_as_it_is() {
        for id in [FaceId::Regular, FaceId::Hebrew] {
            assert_eq!(cmap_with_m(cmap_of(id.bundled_bytes().unwrap())), None);
        }
    }

    /// The patched subtables of `cmap_with_m(table)`, by record, each checked to be valid and
    /// to map what it did before plus `m`; and the glyph each maps `m` to.
    fn patched_all(table: &[u8]) -> Vec<u16> {
        let out = cmap_with_m(table).expect("patched");
        let (old, new) = (records(table), records(&out));
        (old.iter().zip(&new))
            .map(|((p, e, from), (_, _, to))| {
                let after = subtable(&out, *to);
                assert_valid(after);
                let mut expected = decoded(subtable(table, *from));
                let m = *decoded(after).get(&0x6D).expect("m is mapped");
                expected.insert(0x6D, m);
                assert_eq!(decoded(after), expected, "({p}, {e})");
                m
            })
            .collect()
    }

    /// A symbol subtable that maps `m` only at U+F06D (where skrifa and swash look for it,
    /// but CoreText does not) gets U+006D too, mapped to that glyph: the font's own `m`.
    #[test]
    fn a_symbol_subtable_maps_m_to_its_glyph_at_f06d() {
        let symbol = format4(&[(0xF020, 0xF0FF, 3u16.wrapping_sub(0xF020), 0)], &[]);
        let f06d = decoded(&symbol)[&0xF06D];
        assert_eq!(patched_all(&cmap(&[(3, 0)], symbol.clone())), [f06d]);
        // Under a Unicode record the same subtable has no `m`: its first character stands in.
        assert_eq!(patched_all(&cmap(&[(3, 1)], symbol)), [3]);
    }

    /// A subtable without `m` takes the glyph `m` has in another subtable (#521 review), not
    /// a stand-in: a Unicode one the symbol subtable's at U+F06D, and a format 12 one the
    /// format 4 one's at U+006D. A record that shares the symbol subtable shares its patch.
    #[test]
    fn a_subtable_without_m_takes_the_glyph_m_has_in_another() {
        let symbol = format4(&[(0xF020, 0xF07F, 3u16.wrapping_sub(0xF020), 0)], &[]);
        let f06d = decoded(&symbol)[&0xF06D];
        let hebrew = format4(&[(0x5D0, 0x5EA, 100u16.wrapping_sub(0x5D0), 0)], &[]);
        let table = cmap_of_subtables(&[(&[(0, 3), (3, 0)], symbol), (&[(3, 1)], hebrew)]);
        assert_eq!(patched_all(&table), [f06d; 3], "not mem's glyph");

        let latin = format4(&[(0x20, 0x7E, 3u16.wrapping_sub(0x20), 0)], &[]);
        let m = decoded(&latin)[&0x6D];
        let greek = format12(&[(0x20, 0x40, 3), (0x3B1, 0x3C9, 500)]);
        let table = cmap_of_subtables(&[(&[(3, 1)], latin.clone()), (&[(3, 10)], greek)]);
        let out = cmap_with_m(&table).expect("patched");
        let (_, _, latin_at) = records(&out)[0];
        assert_eq!(
            subtable(&out, latin_at),
            &latin[..],
            "the format 4 one as it was"
        );
        let (_, _, greek_at) = records(&out)[1];
        let greek = subtable(&out, greek_at);
        assert_valid(greek);
        assert_eq!(decoded(greek)[&0x6D], m, "not mu's glyph");
    }

    /// A closing 0xFFFF segment whose `idRangeOffset` points anywhere (past the subtable
    /// here), as some fonts have it, does not stop the subtable being patched; it is written
    /// as the specification has it (`idDelta` 1, `idRangeOffset` 0).
    #[test]
    fn a_closing_segment_with_a_range_offset_is_written_as_the_specification_has_it() {
        let canonical = format4(&[(0x5D0, 0x5EA, 100u16.wrapping_sub(0x5D0), 0)], &[]);
        let n = 2;
        let (delta, range) = (16 + 4 * n + 2 * (n - 1), 16 + 6 * n + 2 * (n - 1));
        let mut odd = canonical.clone();
        odd[delta..delta + 2].copy_from_slice(&0u16.to_be_bytes());
        odd[range..range + 2].copy_from_slice(&0x8000u16.to_be_bytes());
        let out = cmap_with_m(&cmap(&[(3, 1)], odd)).expect("patched");
        let (_, _, offset) = records(&out)[0];
        let after = subtable(&out, offset);
        assert_valid(after);
        let mut expected = decoded(&canonical);
        expected.insert(0x6D, 100 + 0x0E);
        assert_eq!(decoded(after), expected);
        let n = 3;
        let word = |o: usize| u16_at(after, o).unwrap();
        let closing = (16 + 4 * n + 2 * (n - 1), 16 + 6 * n + 2 * (n - 1));
        assert_eq!(
            (word(closing.0), word(closing.1)),
            (1, 0),
            "closing segment"
        );
    }

    /// `cmap_with_m` never panics on a cut or damaged `cmap`: every prefix of the bundled
    /// fonts' cmaps, and of them without Latin letters (which it patches), and every copy
    /// with one byte flipped.
    #[test]
    fn a_cut_or_damaged_cmap_does_not_panic() {
        for id in [FaceId::Regular, FaceId::Hebrew] {
            let font = id.bundled_bytes().unwrap();
            let without_latin = without_latin(font);
            for table in [cmap_of(font), cmap_of(&without_latin)] {
                for len in 0..table.len() {
                    let _ = cmap_with_m(&table[..len]);
                }
                let mut damaged = table.to_vec();
                for at in 0..table.len() {
                    for flip in [0xFF, 0x01] {
                        damaged[at] ^= flip;
                        let _ = cmap_with_m(&damaged);
                        damaged[at] ^= flip;
                    }
                }
            }
        }
    }

    /// A subtable that cannot take `m` is left as it is: one whose segments are out of order,
    /// one whose glyph ids are past its end, and one that would pass 64 KiB.
    #[test]
    fn a_subtable_that_cannot_take_m_is_left_as_it_is() {
        let unordered = format4(&[(0x5D0, 0x5EA, 0, 0), (0x20, 0x40, 0, 0)], &[]);
        let past_the_end = format4(&[(0x20, 0x40, 0, 2 * 2)], &[1, 2]);
        let full = format4(&[(0x20, 0x40, 0, 0)], &vec![1; (0xFFFF - 16 - 16) / 2]);
        assert!(full.len() > 0xFFFF - 8, "{}", full.len());
        for before in [unordered, past_the_end, full] {
            assert_eq!(cmap_with_m(&cmap(&[(3, 1)], before)), None);
        }
        // Not Unicode or symbol, or another format: left as it is.
        let latin_less = format4(&[(0x5D0, 0x5EA, 0, 0)], &[]);
        assert_eq!(cmap_with_m(&cmap(&[(1, 0)], latin_less)), None);
        let mut format6 = vec![0, 6];
        format6.extend([0, 12, 0, 0, 0x05, 0xD0, 0, 1, 0, 9]);
        assert_eq!(cmap_with_m(&cmap(&[(3, 1)], format6)), None);
    }

    /// `font` without Latin letters, as a Hebrew-only or Greek-only font: in each format 4 or
    /// 12 subtable, the segment or group holding `m` (the bundled fonts' run from the space to
    /// `~`) ends at `@`, and a byte-encoding (format 0) subtable maps none of `A`–`~`.
    pub(in crate::fonts) fn without_latin(font: &[u8]) -> Vec<u8> {
        let mut out = font.to_vec();
        let (cmap, _) = table_at(font, b"cmap");
        for (_, _, offset) in records(cmap_of(font)) {
            let sub = cmap + offset;
            match u16_at(font, sub).unwrap() {
                0 => out[sub + 6 + 0x41..=sub + 6 + 0x7E].fill(0),
                4 => {
                    let n = usize::from(u16_at(font, sub + 6).unwrap() / 2);
                    for k in 0..n {
                        let (end, start) = (sub + 14 + 2 * k, sub + 16 + 2 * (n + k));
                        let (s, e) = (u16_at(font, start).unwrap(), u16_at(font, end).unwrap());
                        if s <= 0x6D && 0x6D <= e {
                            out[end..end + 2].copy_from_slice(&0x40u16.to_be_bytes());
                        }
                    }
                }
                12 => {
                    for k in 0..u32_at(font, sub + 12).unwrap() as usize {
                        let group = sub + 16 + 12 * k;
                        let s = u32_at(font, group).unwrap();
                        let e = u32_at(font, group + 4).unwrap();
                        if s <= 0x6D && 0x6D <= e {
                            out[group + 4..group + 8].copy_from_slice(&0x40u32.to_be_bytes());
                        }
                    }
                }
                f => panic!("cmap format {f}"),
            }
        }
        out
    }

    /// Gentium Plus without Latin letters (a face without Latin): both its subtables (format 4
    /// under (0, 3) and (3, 1), format 12 under (0, 4) and (3, 10)) map `m` to mu's glyph and
    /// everything else as before, and records that shared a subtable still share one.
    #[test]
    fn records_that_shared_a_subtable_still_share_one() {
        let font = without_latin(FaceId::Regular.bundled_bytes().unwrap());
        let before = cmap_of(&font);
        let after = cmap_with_m(before).unwrap();
        let (old, new) = (records(before), records(&after));
        assert_eq!(new.len(), 4);
        let mu = decoded(subtable(before, old[0].2))[&0x3BC];
        for ((p, e, from), (p2, e2, to)) in old.iter().zip(&new) {
            assert_eq!((p, e), (p2, e2));
            assert!(
                to >= &before.len(),
                "({p}, {e}) points at its patched subtable"
            );
            let patched = subtable(&after, *to);
            assert_valid(patched);
            let mut expected = decoded(subtable(before, *from));
            assert!(!expected.contains_key(&0x6D));
            expected.insert(0x6D, mu);
            assert_eq!(decoded(patched), expected, "({p}, {e})");
        }
        assert_eq!(
            (old[0].2, new[0].2),
            (old[2].2, new[2].2),
            "(0, 3) and (3, 1)"
        );
        assert_eq!(
            (old[1].2, new[1].2),
            (old[3].2, new[3].2),
            "(0, 4) and (3, 10)"
        );
    }
}
