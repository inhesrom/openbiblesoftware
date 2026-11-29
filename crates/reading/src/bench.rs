//! The documents `cargo xtask bench` (#19) reads, built the same way every run: a
//! Bible-shaped synthetic text with Tagged words and Footnotes, its original-language twin,
//! and a document of whole-Bible references.

use std::sync::Arc;

use obs_model::{
    KeyScheme, Manifest, ParaStyle, ResourceBuilder, ResourceType, SpanKind, TextAccumulator,
    UnitId, UnitKind,
};
use obs_scripture::{Book, Passage, Standard, Verse, VerseMap, VerseMapEntry, Versification};

use crate::doc::ReadingDoc;

/// A deterministic Bible-shaped document for CI, where no real Bible is available: Genesis to
/// Deuteronomy chapter and verse counts, prose paragraphs of 3–8 verses, every fifth chapter
/// poetry, verses of 12–60 words. About seven words in ten are Tagged words with a Hebrew
/// Lemma, as in an English Bible with Strong's numbers (for interlinear lines, #143). Every
/// sixth verse ends with a Footnote marker, about as often as in the BSB (#208).
pub fn synthetic_bible() -> Arc<ReadingDoc> {
    match synthetic_bible_resource() {
        Some(r) => Arc::new(ReadingDoc::from_resource(r)),
        None => unreachable!("synthetic bible is invalid"),
    }
}

/// [`synthetic_bible`] as a Resource (`bench-bible`), for the feature scenarios' libraries.
pub fn synthetic_bible_resource() -> Option<obs_model::Resource> {
    synthetic_tagged_bible("bench-bible", "Bench Bible", "BB", "en", false)
}

/// [`synthetic_bible`]'s text as an original-language Bible (`bench-hebrew`) whose Tagged
/// words carry Morphology too (every "to say" an imperative), for the `filters` scenario to
/// align `@imperative` through Strong's numbers (#211).
pub fn synthetic_hebrew_bible() -> Arc<ReadingDoc> {
    match synthetic_tagged_bible("bench-hebrew", "Bench Hebrew", "BH", "hbo", true) {
        Some(r) => Arc::new(ReadingDoc::from_resource(r)),
        None => unreachable!("synthetic hebrew bible is invalid"),
    }
}

fn synthetic_tagged_bible(
    id: &str,
    title: &str,
    abbrev: &str,
    language: &str,
    morph: bool,
) -> Option<obs_model::Resource> {
    // Strong's number, Lemma, Gloss and (for `morph`) Morphology.
    const LEMMAS: &[(&str, &str, &str, &str)] = &[
        ("H1254", "בָּרָא", "to create", "HVqp3ms"),
        ("H430", "אֱלֹהִים", "God", "HNcmpa"),
        ("H776", "אֶרֶץ", "land", "HNcbsa"),
        ("H8064", "שָׁמַיִם", "heavens", "HNcmpa"),
        ("H120", "אָדָם", "man", "HNcmsa"),
        ("H3117", "יוֹם", "day", "HNcmsa"),
        ("H216", "אוֹר", "light", "HNcbsa"),
        ("H4325", "מַיִם", "water", "HNcmpa"),
        ("H559", "אָמַר", "to say", "HVqv2ms"),
        ("H3068", "יְהוָה", "LORD", "HNpm"),
        ("H1121", "בֵּן", "son", "HNcmsc"),
        ("H3605", "כֹּל", "all", "HNcmsc"),
    ];
    // Common words repeat as in real text; the rest are made from syllables, giving a
    // vocabulary of thousands of words so the shape cache sees realistic misses.
    const WORDS: &[&str] = &[
        "and", "the", "LORD", "said", "unto", "of", "that", "they", "me", "an", "every", "man",
        "his", "ye", "shall", "my", "this", "is", "which", "in", "to", "be", "for", "with",
    ];
    const SYLLABLES: &[&str] = &[
        "ab", "ra", "ham", "el", "i", "sa", "ac", "ja", "cob", "mo", "ses", "ben", "ja", "min",
        "na", "than", "she", "ba", "le", "vi", "ju", "dah", "gad", "ash", "er", "zeb", "u", "lun",
        "dan", "naph", "ta", "li", "jo", "seph", "re", "u", "ben", "sim", "e", "on",
    ];
    let mut m = Manifest::new(id, title, abbrev, ResourceType::Bible, language);
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "LicenseRef-PD".into();
    let mut b = ResourceBuilder::new(m);
    let mut notes = 0u32;
    let mut seed: u64 = 0x5eed;
    let mut rand = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for book in [
        Book::Genesis,
        Book::Exodus,
        Book::Leviticus,
        Book::Numbers,
        Book::Deuteronomy,
    ] {
        let id = UnitId::book(book);
        let mut t = TextAccumulator::new();
        let mut verses = Vec::new();
        let mut paras = Vec::new();
        let mut tagged = Vec::new();
        let mut footnotes = Vec::new();
        for chapter in 1..=Standard.chapter_count(book) {
            let last = Standard.last_verse(book, chapter).unwrap_or(1);
            let poetry = chapter % 5 == 0;
            let mut para_start = t.pos();
            let mut in_para = 0;
            let mut para_len = 3 + rand(6);
            for v in 1..=last {
                if t.pos() > para_start {
                    t.push(" ");
                }
                let words = 12 + rand(49) as usize;
                let text: Vec<String> = (0..words)
                    .map(|_| {
                        if rand(10) < 6 {
                            WORDS[rand(WORDS.len() as u64) as usize].to_string()
                        } else {
                            (0..1 + rand(3))
                                .map(|_| SYLLABLES[rand(SYLLABLES.len() as u64) as usize])
                                .collect()
                        }
                    })
                    .collect();
                let r = t.push(&format!("{}.", text.join(" ")));
                let mut at = r.start;
                for w in &text {
                    // From the word's position, not `rand`: the text stays as it was.
                    let mix = (at as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32;
                    if mix % 10 < 7 {
                        let (strongs, lemma, gloss, code) =
                            LEMMAS[(mix / 10) as usize % LEMMAS.len()];
                        let mut part = obs_model::MorphemePart::new(
                            strongs
                                .parse()
                                .unwrap_or_else(|_| unreachable!("{strongs}")),
                        );
                        part.lemma = Some(lemma.into());
                        part.gloss = Some(gloss.into());
                        part.morph = morph.then(|| code.into());
                        tagged.push((at..at + w.len(), part));
                    }
                    at += w.len() + 1;
                }
                if v % 6 == 0 {
                    notes += 1;
                    footnotes.push((r.end, UnitId::note(notes)));
                }
                verses.push((r.clone(), Verse::new(book, chapter, v)));
                in_para += 1;
                if poetry || in_para as u64 >= para_len || v == last {
                    let style = if poetry {
                        ParaStyle::Poetry1
                    } else {
                        ParaStyle::Prose
                    };
                    paras.push((para_start..r.end, style));
                    t.push("\n");
                    para_start = t.pos();
                    in_para = 0;
                    para_len = 3 + rand(6);
                }
            }
        }
        b.add_unit(
            id.clone(),
            UnitKind::BibleBook,
            Some(book.name().into()),
            t.into_string(),
        );
        for (r, style) in paras {
            b.add_span(&id, r, SpanKind::Para { style });
        }
        for (r, v) in verses {
            b.add_verse(&id, r, v, v.verse);
        }
        for (r, part) in tagged {
            b.add_span(&id, r, SpanKind::TaggedWord { parts: vec![part] });
        }
        for (at, note) in footnotes {
            b.add_unit(
                note.clone(),
                UnitKind::Note,
                None,
                "Or the word; Hebrew uncertain".into(),
            );
            b.add_span(
                &id,
                at..at,
                SpanKind::NoteRef {
                    note,
                    note_kind: obs_model::NoteKind::Footnote,
                },
            );
        }
    }
    b.build().ok()
}

/// Small readable fixture with a full-size native Verse map and whole-Bible references.
/// Shared by the scroll benchmark and the hover regression so both hit the shell's cache.
pub fn large_reference_doc() -> Arc<ReadingDoc> {
    let Ok(passage) = Passage::new(
        Verse::new(Book::Genesis, 1, 1),
        Verse::new(Book::Revelation, 22, 21),
    ) else {
        unreachable!("Genesis precedes Revelation")
    };
    let manifest = Manifest::new(
        "large-reference",
        "Large reference",
        "LR",
        ResourceType::Bible,
        "en",
    );
    let mut builder = ResourceBuilder::new(manifest);
    let unit = UnitId::book(Book::Genesis);
    builder.add_unit(
        unit.clone(),
        UnitKind::BibleBook,
        None,
        "Whole Bible".into(),
    );
    builder.add_verse(&unit, 0..11, passage.start(), 1);
    let mut doc = match builder.build() {
        Ok(r) => ReadingDoc::from_resource(r),
        Err(e) => unreachable!("large reference fixture is invalid: {e}"),
    };
    doc.units[0].spans = (0..16)
        .map(|_| obs_model::Span {
            start: 0,
            end: 11,
            kind: SpanKind::ScriptureRef {
                targets: vec![passage].into(),
            },
        })
        .collect();
    doc.versification =
        obs_scripture::ListedVersification::new(passage.verses(&Standard).map(|v| (v, v.verse)));
    doc.verse_map = Some(Arc::new(VerseMap::new(
        passage
            .verses(&Standard)
            .map(|v| VerseMapEntry {
                verse: v,
                last: v.verse,
                standard: Some(Passage::verse(v)),
            })
            .collect(),
        vec![],
        &Standard,
    )));
    Arc::new(doc)
}
