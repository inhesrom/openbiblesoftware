//! The headless test driver for GPUI surfaces (#379): fixtures, a Session over them, and the
//! golden comparison of ADR 0019 (amended by #374). Shared by `tests/gpui/interaction.rs` and
//! `tests/rendering.rs`.
//!
//! The fixtures are the egui tests': the accessibility audit's Starter subset (the released
//! Starter library's Resources) plus the BSB's Genesis 1, a User database in a scratch folder,
//! and the clock fixed at [`NOW_MS`] (`obs_store::clock`, per thread).

#![allow(dead_code)] // Each test binary uses part of it.

pub mod marks;
pub mod paint;
pub mod pane;
pub mod people;
pub mod scroll_bar;
pub mod tool_tabs;
pub mod windows;

use std::path::{Path, PathBuf};

use obs_engine::{JobMode, Library, Session};
use obs_scripture::{Book, Passage, Verse};

/// The gallery's fixed time (the egui gallery's `NOW_MS`).
pub const NOW_MS: i64 = 1_794_220_200_000;

/// ADR 0019: a pixel matches when no channel is more than 2 levels off, and an image matches
/// when no more than 0.01 % of its pixels differ beyond that.
pub const CHANNEL_TOLERANCE: u8 = 2;
pub const PIXEL_SHARE: f64 = 0.0001;

/// A scratch folder for one test's Library and User database, removed when dropped.
pub struct Lab {
    pub root: PathBuf,
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The BSB's Genesis 1 (the egui gallery's `bsb_genesis_1`).
pub fn bsb_genesis_1() -> obs_model::Resource {
    let usfm = "\\id GEN\n\\c 1\n\\s1 The Creation\n\\p\n\\v 1 In the beginning God created \
                the heavens and the earth.\\x - \\xo 1:1 \\xt Genesis 1:3\\x*\n\\v 2 Now the \
                earth was formless and void, and darkness was over the surface of the deep. \
                And the Spirit of God was hovering over the surface of the waters.\n\\v 3 And \
                God said, “Let there be light,”\\f + \\fr 1:3 \\ft Cited in 2 Corinthians \
                4:6\\f* and there was light.\n";
    let mut import = obs_formats::UsfmImport::new(obs_formats::UsfmOptions {
        resource_id: "bsb".into(),
        title: "Berean Standard Bible (test)".into(),
        abbreviation: "BSB".into(),
        language: "en".into(),
        source_file: "GEN.usfm".into(),
        tool_version: "test".into(),
        ..Default::default()
    });
    import.add_book("GEN.usfm", usfm.into()).unwrap();
    let mut bsb = import.finish().unwrap().0;
    bsb.manifest.license = "LicenseRef-PublicDomain".into();
    bsb
}

fn cross_references() -> obs_model::Resource {
    let options = obs_formats::DatasetOptions {
        resource_id: "openbible-xrefs".into(),
        title: "OpenBible.info Cross-references".into(),
        ..Default::default()
    };
    obs_formats::import_openbible_cross_references(
        include_str!("../../../formats/tests/assets/openbible/cross-references-excerpt.txt"),
        &options,
    )
    .unwrap()
    .0
}

/// The accessibility audit's Starter subset (the egui tests' `release_set`): the KJV with
/// Strong's and the Lexicons, a Commentary, the Cross-reference set, TIPNR and Greek Bibles.
pub fn starter_subset() -> Vec<obs_model::Resource> {
    let john = Passage::verse(Verse::new(Book::John, 3, 16));
    let mut set = obs_engine::testing::starter_set();
    set.extend([
        obs_engine::testing::commentary(
            "mhc",
            "Matthew Henry (test)",
            "MHC",
            &[(john, None, "God so loved the world.")],
        ),
        cross_references(),
        obs_engine::testing::bsb_parallels(),
        obs_engine::testing::tipnr(),
        obs_engine::testing::tagnt_grace(),
        obs_engine::testing::tagnt_love(),
    ]);
    for r in &mut set {
        r.manifest.origin = obs_model::Origin::Starter;
        if r.manifest.license.is_empty() {
            r.manifest.license = "LicenseRef-PublicDomain".into();
        }
    }
    set
}

/// A Session over the fixtures, as the egui tests launch one: the Starter subset and the BSB's
/// Genesis 1 in a Library in a scratch folder, a User database there, jobs run inline, and
/// this thread's clock fixed at [`NOW_MS`].
pub fn session(name: &str) -> (Session, Lab) {
    session_with(name, JobMode::Inline)
}

/// [`session`], its jobs run as `mode` says (`JobMode::Threads` for work on worker threads,
/// as on the desktop).
pub fn session_with(name: &str, mode: JobMode) -> (Session, Lab) {
    obs_store::clock::fix(Some(NOW_MS));
    let root = std::env::temp_dir().join(format!(
        "obs-ui-gpui-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("library")).unwrap();
    let mut session = Session::new(mode);
    let (store, _) = obs_store::UserStore::open(&root.join("user.db")).unwrap();
    session.attach_user(Box::new(store));
    session.set_search_cache_dir(root.join("cache"));
    session.library = Library::new();
    session.library.set_directory(root.join("library"));
    let mut set = starter_subset();
    set.push(bsb_genesis_1());
    for r in &set {
        let path = root
            .join("library")
            .join(format!("{}.obr", r.manifest.resource_id));
        obs_store::write_obr(r, &path).unwrap();
        session.library.add_file(&path).unwrap();
    }
    (session, Lab { root })
}

/// A Session over `lab`'s Library and User database again, as the app opens them at its next
/// launch (a restart).
pub fn reopen(lab: &Lab) -> Session {
    let mut session = Session::new(JobMode::Inline);
    let (store, _) = obs_store::UserStore::open(&lab.root.join("user.db")).unwrap();
    session.attach_user(Box::new(store));
    session.set_search_cache_dir(lab.root.join("cache"));
    session.library = Library::new();
    session.library.set_directory(lab.root.join("library"));
    let mut files: Vec<PathBuf> = std::fs::read_dir(lab.root.join("library"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    for path in files {
        session.library.add_file(&path).unwrap();
    }
    session
}

/// `session` with only `resources` in its Library (written into `lab`'s), in that Preferred
/// order, and their Search indexes being built (the egui search tests' `harness_of`).
pub fn only(session: &mut Session, lab: &Lab, resources: &[obs_model::Resource]) {
    let dir = lab.root.join("only");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    session.library = Library::new();
    session.library.set_directory(dir.clone());
    for r in resources {
        let path = dir.join(format!("{}.obr", r.manifest.resource_id));
        obs_store::write_obr(r, &path).unwrap();
        session.library.add_file(&path).unwrap();
    }
    session.library.set_preferred_order(
        resources
            .iter()
            .map(|r| r.manifest.resource_id.clone())
            .collect(),
    );
    session.refresh_search_indexes();
}

/// Add `r` to `session`'s Library, written into the Lab's library folder (#380's reading
/// fixtures).
pub fn add_resource(session: &mut Session, lab: &Lab, r: &obs_model::Resource) {
    let path = lab
        .root
        .join("library")
        .join(format!("{}.obr", r.manifest.resource_id));
    obs_store::write_obr(r, &path).unwrap();
    session.library.add_file(&path).unwrap();
}

/// A topical index laid out as Nave's (`→` subtopics) with one long topic, PRAYER: 60
/// subtopics ("Subtopic 0" …) of 20 Passages each (egui's bench `LONG_TOPICS`).
pub fn long_topical_index() -> obs_model::Resource {
    use obs_model::{Key, KeyScheme, Manifest, ResourceBuilder, ResourceType, SpanKind, UnitId};
    use obs_scripture::{RefStyle, Standard, format_passage};
    let mut m = Manifest::new(
        "nave",
        "Long Topical Bible",
        "LNave",
        ResourceType::Dictionary,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Headword];
    m.license = "LicenseRef-PD".into();
    let mut b = ResourceBuilder::new(m);
    let mut text = String::new();
    let mut spans = Vec::new();
    for s in 0..60u16 {
        text.push_str(&format!("→ Subtopic {s}"));
        for p in 0..20u16 {
            text.push_str(if p == 0 { " " } else { "; " });
            let passage = Passage::verse(Verse::new(Book::Psalms, 1 + s, 1 + p % 6));
            let start = text.len();
            text.push_str(&format_passage(passage, &Standard, RefStyle::Short));
            spans.push((
                start..text.len(),
                SpanKind::ScriptureRef {
                    targets: vec![passage].into(),
                },
            ));
        }
        text.push('\n');
    }
    let unit = UnitId::new("prayer").unwrap();
    b.add_unit(
        unit.clone(),
        obs_model::UnitKind::Entry,
        Some("PRAYER".into()),
        text,
    );
    for (r, kind) in spans {
        b.add_span(&unit, r, kind);
    }
    b.add_key(Key::Headword("PRAYER".into()), &unit, None, false);
    b.build().unwrap()
}

/// Bibles with Matthew 3:13-14, so a Text Comparison has text in each (the egui narrow
/// Panels' `matthew_bibles`; #393's narrow-Panel test and scene).
pub fn matthew_bibles() -> Vec<obs_model::Resource> {
    use obs_engine::testing::bibles::bible;
    let matthew = |n: u16, s: &'static str| (Verse::new(Book::Matthew, 3, n), s);
    vec![
        bible(
            "asv",
            "ASV",
            &[
                matthew(
                    13,
                    "Then cometh Jesus from Galilee to the Jordan unto John, to be baptized of \
                     him.",
                ),
                matthew(
                    14,
                    "But John would have hindered him, saying, I have need to be baptized of \
                     thee, and comest thou to me?",
                ),
            ],
            None,
            &[],
        ),
        bible(
            "web",
            "WEB",
            &[matthew(
                13,
                "Then Jesus came from Galilee to the Jordan to John, to be baptized by him.",
            )],
            None,
            &[],
        ),
        bible(
            "tagnt-matthew",
            "TAGNT",
            &[matthew(
                13,
                "Τότε παραγίνεται ὁ Ἰησοῦς ἀπὸ τῆς Γαλιλαίας ἐπὶ τὸν Ἰορδάνην πρὸς τὸν \
                 Ἰωάννην τοῦ βαπτισθῆναι ὑπ’ αὐτοῦ.",
            )],
            None,
            &[],
        ),
        obs_engine::testing::bibles::tahot(),
    ]
}

/// Genesis 1:1-5 in Hebrew with points and cantillation, as TAHOT prints it: one right-to-left
/// paragraph, so its lines wrap right to left (#380).
pub fn hebrew_genesis_1() -> obs_model::Resource {
    use obs_engine::testing::bibles::{paragraphed_bible, v};
    let verses = [
        (
            v(Book::Genesis, 1, 1),
            "בְּרֵאשִׁ֖ית בָּרָ֣א אֱלֹהִ֑ים אֵ֥ת הַשָּׁמַ֖יִם וְאֵ֥ת הָאָֽרֶץ׃",
        ),
        (
            v(Book::Genesis, 1, 2),
            "וְהָאָ֗רֶץ הָיְתָ֥ה תֹ֙הוּ֙ וָבֹ֔הוּ וְחֹ֖שֶׁךְ עַל־פְּנֵ֣י תְה֑וֹם וְר֣וּחַ אֱלֹהִ֔ים מְרַחֶ֖פֶת עַל־פְּנֵ֥י הַמָּֽיִם׃",
        ),
        (v(Book::Genesis, 1, 3), "וַיֹּ֥אמֶר אֱלֹהִ֖ים יְהִ֣י א֑וֹר וַֽיְהִי־אֽוֹר׃"),
        (
            v(Book::Genesis, 1, 4),
            "וַיַּ֧רְא אֱלֹהִ֛ים אֶת־הָא֖וֹר כִּי־ט֑וֹב וַיַּבְדֵּ֣ל אֱלֹהִ֔ים בֵּ֥ין הָא֖וֹר וּבֵ֥ין הַחֹֽשֶׁךְ׃",
        ),
        (
            v(Book::Genesis, 1, 5),
            "וַיִּקְרָ֨א אֱלֹהִ֤ים ׀ לָאוֹר֙ י֔וֹם וְלַחֹ֖שֶׁךְ קָ֣רָא לָ֑יְלָה וַֽיְהִי־עֶ֥רֶב וַֽיְהִי־בֹ֖קֶר י֥וֹם אֶחָֽד׃",
        ),
    ];
    let mut r = paragraphed_bible("tahot-test", "TAHOT", &verses, obs_model::Direction::Rtl);
    r.manifest.language = "hbo".into();
    r
}

/// John 1:1-5 in Greek: one left-to-right paragraph whose lines break at spaces (#380).
pub fn greek_john_1() -> obs_model::Resource {
    use obs_engine::testing::bibles::{paragraphed_bible, v};
    let verses = [
        (
            v(Book::John, 1, 1),
            "Ἐν ἀρχῇ ἦν ὁ λόγος, καὶ ὁ λόγος ἦν πρὸς τὸν θεόν, καὶ θεὸς ἦν ὁ λόγος.",
        ),
        (v(Book::John, 1, 2), "οὗτος ἦν ἐν ἀρχῇ πρὸς τὸν θεόν."),
        (
            v(Book::John, 1, 3),
            "πάντα δι’ αὐτοῦ ἐγένετο, καὶ χωρὶς αὐτοῦ ἐγένετο οὐδὲ ἕν ὃ γέγονεν.",
        ),
        (
            v(Book::John, 1, 4),
            "ἐν αὐτῷ ζωὴ ἦν, καὶ ἡ ζωὴ ἦν τὸ φῶς τῶν ἀνθρώπων·",
        ),
        (
            v(Book::John, 1, 5),
            "καὶ τὸ φῶς ἐν τῇ σκοτίᾳ φαίνει, καὶ ἡ σκοτία αὐτὸ οὐ κατέλαβεν.",
        ),
    ];
    let mut r = paragraphed_bible("tagnt-test", "TAGNT", &verses, obs_model::Direction::Ltr);
    r.manifest.language = "grc".into();
    r
}

/// Psalm 119 as one long paragraph (176 verses, about 30 KB): a jump deep into it lands in a
/// block far too long to lay out within one frame's budget (#380).
pub fn long_psalm() -> obs_model::Resource {
    use obs_engine::testing::bibles::{paragraphed_bible, v};
    const TEXT: &str = "Blessed are those whose ways are blameless, who walk according to                         the law of the LORD; blessed are those who keep his statutes and seek                         him with all their heart.";
    let verses: Vec<(Verse, &str)> = (1..=176).map(|n| (v(Book::Psalms, 119, n), TEXT)).collect();
    paragraphed_bible("long-psalm", "LP", &verses, obs_model::Direction::Ltr)
}

const WORDS: &[&str] = &[
    "And", "Laban", "said", "to", "Jacob", "behold", "this", "heap", "and", "pillar", "which", "I",
    "have", "cast", "betwixt", "me", "and", "thee", "is", "a", "witness",
];

fn verse_text(n: u16) -> String {
    let len = 18 + (n as usize * 7) % 23;
    (0..len)
        .map(|i| WORDS[(i + n as usize) % WORDS.len()])
        .collect::<Vec<_>>()
        .join(" ")
        + "."
}

/// The egui tests' `numbered_bible_resource` (`crates/ui-egui/src/tests.rs`): Genesis 30–33,
/// one paragraph per 6 verses, so verses start mid-line. `hebrew` numbers it the Hebrew way
/// (KJV Gen 31:55 is 32:1 and KJV 32:n is 32:n+1), with the Verse map that says so: a Link
/// set follows it through that map (#386).
pub fn numbered_bible(id: &str, title: &str, abbrev: &str, hebrew: bool) -> obs_model::Resource {
    use obs_model::{
        KeyScheme, Manifest, ParaStyle, ResourceBuilder, ResourceType, SpanKind, TextAccumulator,
        UnitId, UnitKind,
    };
    use obs_scripture::{Standard, VerseMap, VerseMapEntry};
    let mut m = Manifest::new(id, title, abbrev, ResourceType::Bible, "en");
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "LicenseRef-PD".into();
    let mut b = ResourceBuilder::new(m);
    let genesis = UnitId::book(Book::Genesis);
    let mut t = TextAccumulator::new();
    let mut verses = Vec::new();
    let mut paras = Vec::new();
    let chapters: [(u16, u16); 4] = if hebrew {
        [(30, 43), (31, 54), (32, 33), (33, 20)]
    } else {
        [(30, 43), (31, 55), (32, 32), (33, 20)]
    };
    let mut map = Vec::new();
    for (chapter, count) in chapters {
        let mut para_start = t.pos();
        for v in 1..=count {
            let native = Verse::new(Book::Genesis, chapter, v);
            let std = match (hebrew, chapter, v) {
                (true, 32, 1) => Verse::new(Book::Genesis, 31, 55),
                (true, 32, n) => Verse::new(Book::Genesis, 32, n - 1),
                _ => native,
            };
            map.push(VerseMapEntry {
                verse: native,
                last: v,
                standard: Some(Passage::verse(std)),
            });
            if t.pos() > 0 && t.as_str().ends_with('.') {
                t.push(" ");
            }
            let r = t.push(&verse_text(v));
            verses.push((r.clone(), Verse::new(Book::Genesis, chapter, v)));
            if v % 6 == 0 || v == count {
                paras.push(para_start..r.end);
                t.push("\n");
                para_start = t.pos();
            }
        }
    }
    let text = t.into_string();
    b.add_unit(
        genesis.clone(),
        UnitKind::BibleBook,
        Some("Genesis".into()),
        text,
    );
    for p in paras {
        b.add_span(
            &genesis,
            p,
            SpanKind::Para {
                style: ParaStyle::Prose,
            },
        );
    }
    for (r, v) in verses {
        b.add_verse(&genesis, r, v, v.verse);
    }
    if hebrew {
        b.set_verse_map(VerseMap::new(map, vec![], &Standard));
    }
    b.build().unwrap()
}

/// [`long_lexicon`] under another id and title: a second Lexicon to link with the first.
pub fn long_lexicon_as(id: &str, title: &str) -> obs_model::Resource {
    let entries: Vec<(String, String)> = (1..=80)
        .map(|n| {
            let text = format!(
                "G{n} — {title} {n}\nA definition long enough to wrap onto a second line of \
                 the Reading column, as a Lexicon's entries do."
            );
            (format!("G{n}"), text)
        })
        .collect();
    lexicon(id, title, &entries, &[])
}

/// The egui `resource_tabs_tests` study Lexicon (`study_resource(ResourceType::Lexicon)`):
/// G25, G26 (also under its Lemma ἀγάπη) and G27, one entry unit each.
pub fn study_lexicon() -> obs_model::Resource {
    let entries = [
        ("G25", "G25 — ἀγαπάω\nTo love."),
        ("G26", "G26 — ἀγάπη\nLove; affection."),
        ("G27", "G27 — ἀγαπητός\nBeloved."),
    ]
    .map(|(n, t)| (n.to_string(), t.to_string()));
    lexicon(
        "test-lexicon",
        "Test Lexicon",
        &entries,
        &[("G26", "ἀγάπη")],
    )
}

/// A Dictionary of headwords from A to E, with Abram as an alias of Abraham: each entry one
/// prose paragraph.
pub fn headword_dictionary() -> obs_model::Resource {
    use obs_model::{
        Key, KeyScheme, Manifest, ParaStyle, ResourceBuilder, ResourceType, SpanKind, UnitId,
        UnitKind,
    };
    let mut m = Manifest::new(
        "test-easton",
        "Test Bible Dictionary",
        "TBD",
        ResourceType::Dictionary,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Headword];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    for headword in [
        "Aaron",
        "Abaddon",
        "Abel",
        "Abraham",
        "Abraham’s bosom",
        "Adam",
        "Babel",
        "Bethel",
        "Cain",
        "David",
        "Eden",
    ] {
        let unit = UnitId::new(headword).unwrap();
        let text = format!("{headword}. {}", "An entry of the dictionary. ".repeat(30));
        b.add_unit(
            unit.clone(),
            UnitKind::Entry,
            Some(headword.into()),
            text.clone(),
        );
        b.add_span(
            &unit,
            0..text.len(),
            SpanKind::Para {
                style: ParaStyle::Prose,
            },
        );
        b.add_key(Key::Headword(headword.into()), &unit, None, false);
    }
    b.add_key(
        Key::Headword("Abram".into()),
        &UnitId::new("Abraham").unwrap(),
        None,
        true,
    );
    b.build().unwrap()
}

/// The egui `resource_tabs_tests` study Commentary (`study_resource(ResourceType::Commentary)`,
/// "TC"): sections on Gen 31:50-54 and Gen 32:5-9, each a heading and one prose paragraph.
pub fn study_commentary() -> obs_model::Resource {
    use obs_model::{
        Key, KeyScheme, Manifest, ParaStyle, ResourceBuilder, ResourceType, SpanKind, UnitId,
        UnitKind,
    };
    let ge = |c, v| Verse::new(Book::Genesis, c, v);
    let mut manifest = Manifest::new(
        "test-commentary",
        "Test Commentary",
        "TC",
        ResourceType::Commentary,
        "en",
    );
    manifest.key_schemes = vec![KeyScheme::Passage];
    manifest.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(manifest);
    for (unit, start, end, text) in [
        (
            "GEN.31.50",
            ge(31, 50),
            ge(31, 54),
            "Genesis 31:50–54\nA witness between Jacob and Laban.",
        ),
        (
            "GEN.32.5",
            ge(32, 5),
            ge(32, 9),
            "Genesis 32:5–9\nJacob prepares to meet Esau.",
        ),
    ] {
        let id = UnitId::new(unit).unwrap();
        let split = text.find('\n').unwrap();
        b.add_unit(id.clone(), UnitKind::Section, None, text.into());
        b.add_span(&id, 0..split, SpanKind::Heading { level: 1 });
        b.add_span(
            &id,
            split + 1..text.len(),
            SpanKind::Para {
                style: ParaStyle::Prose,
            },
        );
        b.add_key(
            Key::Passage(Passage::new(start, end).unwrap()),
            &id,
            None,
            false,
        );
    }
    b.build().unwrap()
}

/// A Lexicon of 80 entries, G1 to G80, many pages long: far down it, blocks are not laid out
/// until they are drawn (#380).
pub fn long_lexicon() -> obs_model::Resource {
    let entries: Vec<(String, String)> = (1..=80)
        .map(|n| {
            let text = format!(
                "G{n} — entry {n}\nA definition long enough to wrap onto a second line of the \
                 Reading column, as a Lexicon's entries do."
            );
            (format!("G{n}"), text)
        })
        .collect();
    lexicon("long-lexicon", "Long Lexicon", &entries, &[])
}

/// A Lexicon keyed by Strong's numbers (and the Lemmas in `lemmas`, by number): each entry one
/// unit, its first line a heading and the rest one prose paragraph.
fn lexicon(
    id: &str,
    title: &str,
    entries: &[(String, String)],
    lemmas: &[(&str, &str)],
) -> obs_model::Resource {
    use obs_model::{
        Key, KeyScheme, Manifest, ParaStyle, ResourceBuilder, ResourceType, SpanKind, UnitId,
        UnitKind,
    };
    let mut manifest = Manifest::new(id, title, "TL", ResourceType::Lexicon, "en");
    manifest.key_schemes = vec![KeyScheme::StrongsNumber, KeyScheme::Lemma];
    manifest.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(manifest);
    for (number, text) in entries {
        let unit = UnitId::new(number).unwrap();
        let split = text.find('\n').unwrap();
        b.add_unit(unit.clone(), UnitKind::Entry, None, text.clone());
        b.add_span(&unit, 0..split, SpanKind::Heading { level: 1 });
        b.add_span(
            &unit,
            split + 1..text.len(),
            SpanKind::Para {
                style: ParaStyle::Prose,
            },
        );
        b.add_key(
            Key::StrongsNumber(number.parse().unwrap()),
            &unit,
            None,
            false,
        );
        for (_, lemma) in lemmas.iter().filter(|(n, _)| n == number) {
            b.add_key(Key::Lemma((*lemma).into()), &unit, None, false);
        }
    }
    b.build().unwrap()
}

/// How a frame compares with another under ADR 0019's tolerance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Comparison {
    /// Pixels with a channel more than [`CHANNEL_TOLERANCE`] levels off.
    pub off: usize,
    pub total: usize,
    /// The largest channel difference.
    pub max: u8,
    /// Whether the sizes are the same and `off` is within [`PIXEL_SHARE`] of `total`.
    pub matches: bool,
}

pub fn compare(a: &image::RgbaImage, b: &image::RgbaImage) -> Comparison {
    let total = (a.width() as usize) * (a.height() as usize);
    if a.dimensions() != b.dimensions() {
        return Comparison {
            off: total,
            total,
            max: u8::MAX,
            matches: false,
        };
    }
    let mut off = 0;
    let mut max = 0u8;
    for (p, q) in a.pixels().zip(b.pixels()) {
        let d = (0..4).map(|i| p[i].abs_diff(q[i])).max().unwrap_or(0);
        max = max.max(d);
        if d > CHANNEL_TOLERANCE {
            off += 1;
        }
    }
    Comparison {
        off,
        total,
        max,
        matches: (off as f64) <= PIXEL_SHARE * total as f64,
    }
}

/// `goldens/<os>/` in this crate.
pub fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("goldens")
        .join(std::env::consts::OS)
}

/// Where frames are written for review: `ui-gpui-frames/` in `CARGO_TARGET_DIR` when it is set
/// (a relative one from the workspace), else in the workspace's `target/`.
pub fn frame_dir() -> PathBuf {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) if !dir.is_empty() => workspace.join(dir),
        _ => workspace.join("target"),
    };
    let dir = target.join("ui-gpui-frames");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `UPDATE_GOLDEN=1` rewrites goldens that are missing or off (as the egui goldens' switch).
pub fn bless() -> bool {
    std::env::var_os("UPDATE_GOLDEN").is_some()
}

/// Whether a frame is drawn at all: more than one colour in it.
pub fn not_blank(image: &image::RgbaImage) -> bool {
    let mut pixels = image.pixels();
    match pixels.next() {
        Some(first) => pixels.any(|p| p != first),
        None => false,
    }
}

// ---------------------------------------------------------------------------------------
// Driving a window: what the egui harness and `OBS_STEPS` do, on GPUI. Elements are found by
// the accessibility snapshots `gpui-base` records under its `test-support` feature (role,
// label, value, focus, bounds: what GPUI writes into each AccessKit node). GPUI Kit wraps the
// same snapshots in its own test API, but its `test-support` feature names its optional
// styled and GPUI Fast layers. GPUI Fast is in Cargo.lock already (an optional dependency of
// `gpui-base`) though in no build; the feature would add the styled layer's and GPUI Fast's
// platform crates and an HTTP client, and fail the layering check. So the driver uses
// `gpui-base` and GPUI directly.

use gpui_base::test_support::{self as observation, ElementSnapshot};
use gpui_kit::{
    App, InputEvent as _, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, ModifiersChangedEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, Window,
};

/// What a test does with a window: draw a frame, find elements by accessible label or role,
/// and send pointer and keyboard input. Each input step completes a frame after it.
pub trait Driver {
    /// Lay out and paint a frame, so the snapshots are current.
    fn frame(&mut self, cx: &mut App);
    /// Every element the last frame exposed, top to bottom, then left to right.
    fn elements(&self) -> Vec<ElementSnapshot>;
    /// The one element whose accessible name is `label`; panics if there is none or more.
    fn find_by_label(&self, label: &str) -> ElementSnapshot;
    fn find_all_by_role(&self, role: Role) -> Vec<ElementSnapshot>;
    fn pointer_move(&mut self, at: Point<Pixels>, cx: &mut App);
    fn pointer_down(&mut self, at: Point<Pixels>, cx: &mut App);
    fn pointer_up(&mut self, at: Point<Pixels>, cx: &mut App);
    /// Move to the centre of the element labelled `label` and click it there.
    fn click_label(&mut self, label: &str, cx: &mut App);
    /// A key down and up, as `"enter"`, `"tab"` or `"ctrl-f"`.
    fn press(&mut self, key: &str, cx: &mut App);
    /// Type `text`, one character at a time, into whatever has the keyboard.
    fn type_text(&mut self, text: &str, cx: &mut App);
    /// Hold `modifiers` (none: let them all go), as the platform reports a change.
    fn hold(&mut self, modifiers: Modifiers, cx: &mut App);
}

impl Driver for Window {
    fn frame(&mut self, cx: &mut App) {
        self.refresh();
        self.draw(cx).clear(cx);
    }

    fn elements(&self) -> Vec<ElementSnapshot> {
        let mut elements = observation::snapshots(self);
        elements.sort_by_cached_key(|e| {
            (
                e.bounds().origin.y,
                e.bounds().origin.x,
                format!("{:?}", e.path()),
            )
        });
        elements
    }

    fn find_by_label(&self, label: &str) -> ElementSnapshot {
        let mut found: Vec<ElementSnapshot> = self
            .elements()
            .into_iter()
            .filter(|e| e.label() == Some(label))
            .collect();
        assert!(
            found.len() == 1,
            "{} elements labelled {label:?}; the frame exposes: {:?}",
            found.len(),
            self.elements()
        );
        found.remove(0)
    }

    fn find_all_by_role(&self, role: Role) -> Vec<ElementSnapshot> {
        self.elements()
            .into_iter()
            .filter(|e| e.role() == Some(role))
            .collect()
    }

    fn pointer_move(&mut self, at: Point<Pixels>, cx: &mut App) {
        let modifiers = self.modifiers();
        self.dispatch_event(
            MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers,
            }
            .to_platform_input(),
            cx,
        );
        self.frame(cx);
    }

    fn pointer_down(&mut self, at: Point<Pixels>, cx: &mut App) {
        let modifiers = self.modifiers();
        self.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        self.frame(cx);
    }

    fn pointer_up(&mut self, at: Point<Pixels>, cx: &mut App) {
        let modifiers = self.modifiers();
        self.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        self.frame(cx);
    }

    fn click_label(&mut self, label: &str, cx: &mut App) {
        self.frame(cx);
        let target = self.find_by_label(label);
        assert!(target.visible(), "{label:?} is not visible");
        let at = target.bounds().center();
        self.pointer_move(at, cx);
        self.pointer_down(at, cx);
        self.pointer_up(at, cx);
    }

    fn press(&mut self, key: &str, cx: &mut App) {
        let keystroke = Keystroke::parse_with_os(key, cx.platform_info().os)
            .unwrap_or_else(|e| panic!("{key:?}: {e}"));
        self.frame(cx);
        self.dispatch_event(
            KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            }
            .to_platform_input(),
            cx,
        );
        // Buttons act on key up, so the pair is always completed.
        self.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
        self.frame(cx);
    }

    fn hold(&mut self, modifiers: Modifiers, cx: &mut App) {
        let capslock = self.capslock();
        self.dispatch_event(
            ModifiersChangedEvent {
                modifiers,
                capslock,
            }
            .to_platform_input(),
            cx,
        );
        self.frame(cx);
    }

    fn type_text(&mut self, text: &str, cx: &mut App) {
        self.frame(cx);
        for c in text.chars() {
            let s = c.to_string();
            let mut keystroke = Keystroke::parse_with_os(&s, cx.platform_info().os)
                .unwrap_or_else(|e| panic!("{s:?}: {e}"));
            keystroke.key_char = Some(s);
            self.dispatch_keystroke(keystroke, cx);
            self.frame(cx);
        }
    }
}

/// The egui `find_tests.rs`' English Bible: one book's `verses` (chapter, verse, text), one
/// paragraph per five verses and at each chapter's end.
pub fn english_bible(
    id: &str,
    title: &str,
    abbrev: &str,
    book: Book,
    verses: &[(u16, u16, String)],
) -> obs_model::Resource {
    use obs_model::{
        KeyScheme, Manifest, ParaStyle, ResourceBuilder, ResourceType, SpanKind, TextAccumulator,
        UnitId, UnitKind,
    };
    let mut m = Manifest::new(id, title, abbrev, ResourceType::Bible, "en");
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "LicenseRef-PD".into();
    let mut b = ResourceBuilder::new(m);
    let unit = UnitId::book(book);
    let mut t = TextAccumulator::new();
    let mut spans = Vec::new();
    let mut paras = Vec::new();
    let mut para_start = t.pos();
    for (k, (chapter, v, text)) in verses.iter().enumerate() {
        if t.pos() > para_start {
            t.push(" ");
        }
        let r = t.push(text);
        spans.push((r.clone(), Verse::new(book, *chapter, *v)));
        let chapter_ends = verses.get(k + 1).is_none_or(|(c, _, _)| c != chapter);
        if v % 5 == 0 || chapter_ends {
            paras.push(para_start..r.end);
            t.push("\n");
            para_start = t.pos();
        }
    }
    b.add_unit(
        unit.clone(),
        UnitKind::BibleBook,
        Some(book.name().into()),
        t.into_string(),
    );
    for p in paras {
        b.add_span(
            &unit,
            p,
            SpanKind::Para {
                style: ParaStyle::Prose,
            },
        );
    }
    for (r, v) in spans {
        b.add_verse(&unit, r, v, v.verse);
    }
    b.build().unwrap()
}

/// Verses of John (KJV, public domain) where "love" is (the egui `find_tests.rs`' `JOHN_LOVE`).
pub const JOHN_LOVE: &[(u16, u16, &str)] = &[
    (
        3,
        16,
        "For God so loved the world, that he gave his only begotten Son, that whosoever \
         believeth in him should not perish, but have everlasting life.",
    ),
    (
        3,
        19,
        "And this is the condemnation, that light is come into the world, and men loved \
         darkness rather than light, because their deeds were evil.",
    ),
    (
        3,
        35,
        "The Father loveth the Son, and hath given all things into his hand.",
    ),
    (
        13,
        34,
        "A new commandment I give unto you, That ye love one another; as I have loved you, \
         that ye also love one another.",
    ),
    (
        13,
        35,
        "By this shall all men know that ye are my disciples, if ye have love one to another.",
    ),
    (14, 15, "If ye love me, keep my commandments."),
    (
        15,
        9,
        "As the Father hath loved me, so have I loved you: continue ye in my love.",
    ),
    (
        15,
        13,
        "Greater love hath no man than this, that a man lay down his life for his friends.",
    ),
    (
        21,
        15,
        "So when they had dined, Jesus saith to Simon Peter, Simon, son of Jonas, lovest thou \
         me more than these? He saith unto him, Yea, Lord; thou knowest that I love thee. He \
         saith unto him, Feed my lambs.",
    ),
    (
        21,
        17,
        "He saith unto him the third time, Simon, son of Jonas, Lovest thou me? Peter was \
         grieved because he said unto him the third time, Lovest thou me? And he said unto \
         him, Lord, thou knowest all things; thou knowest that I LOVE thee. Jesus saith unto \
         him, Feed my sheep.",
    ),
];

const FILLER: &[&str] = &[
    "and",
    "Jesus",
    "answered",
    "said",
    "unto",
    "them",
    "verily",
    "I",
    "say",
    "you",
    "the",
    "disciples",
    "went",
    "into",
    "Galilee",
    "with",
    "him",
    "came",
    "to",
    "Jerusalem",
];

/// The egui `find_tests.rs`' Gospel of John (`kjv-john`, "KJVJ"): every chapter at its KJV
/// length, one paragraph per five verses, the verses of [`JOHN_LOVE`] in their KJV words and
/// the others filler without "love".
pub fn full_kjv_john() -> obs_model::Resource {
    use obs_scripture::{Standard, Versification};
    let mut verses = Vec::new();
    for chapter in 1..=21u16 {
        for v in 1..=Standard.last_verse(Book::John, chapter).unwrap() {
            let text = JOHN_LOVE
                .iter()
                .find(|(c, n, _)| (*c, *n) == (chapter, v))
                .map_or_else(
                    || {
                        let n = 14 + (usize::from(v) * 5 + usize::from(chapter)) % 17;
                        let words: Vec<&str> = (0..n)
                            .map(|i| FILLER[(i * 7 + usize::from(v)) % FILLER.len()])
                            .collect();
                        format!("{}.", words.join(" "))
                    },
                    |(_, _, text)| (*text).to_string(),
                );
            verses.push((chapter, v, text));
        }
    }
    english_bible("kjv-john", "KJV John", "KJVJ", Book::John, &verses)
}

/// A Commentary section that cites Genesis 1:1 with a Scripture reference (#381): the
/// reference preview's tests and golden.
pub fn commentary_citing_genesis_1_1() -> obs_model::Resource {
    commentary_citing(
        "Genesis 1:1",
        Passage::verse(Verse::new(Book::Genesis, 1, 1)),
    )
}

/// A Commentary section (on John 1:1) whose text cites `written` with a Scripture reference to
/// `target`.
pub fn commentary_citing(written: &str, target: Passage) -> obs_model::Resource {
    use obs_model::{
        KeyScheme, Manifest, ParaStyle, ResourceBuilder, ResourceType, SpanKind, UnitId, UnitKind,
    };
    let section = Passage::verse(Verse::new(Book::John, 1, 1));
    let mut m = Manifest::new(
        "refs-test",
        "References (test)",
        "REF",
        ResourceType::Commentary,
        "en",
    );
    m.key_schemes = vec![KeyScheme::Passage];
    m.license = "CC0-1.0".into();
    let mut b = ResourceBuilder::new(m);
    let unit = UnitId::new("John.1.1-John.1.1").unwrap();
    let text = format!("In the beginning: compare {written} with this verse.");
    let start = text.find(written).unwrap();
    let end = start + written.len();
    b.add_unit(
        unit.clone(),
        UnitKind::Section,
        Some(section.to_string()),
        text.clone(),
    );
    b.add_span(
        &unit,
        0..text.len(),
        SpanKind::Para {
            style: ParaStyle::Prose,
        },
    );
    b.add_span(
        &unit,
        start..end,
        SpanKind::ScriptureRef {
            targets: vec![target].into(),
        },
    );
    b.add_key(obs_model::Key::Passage(section), &unit, None, false);
    b.build().unwrap()
}

/// Psalm 119:1-60 (`tagged-psalm`, "TPS"), a Verse a paragraph, each Verse's first word a
/// Tagged word of its own Strong's number (`W001` is H1, `W002` H2, ...): a pane tall enough
/// to scroll under a still pointer, and a reference preview of twenty Verses far taller than a
/// popover (#381).
pub fn tagged_psalm_119() -> obs_model::Resource {
    use obs_engine::testing::bibles::{bible, v};
    let texts: Vec<(Verse, String)> = (1..=60)
        .map(|n| {
            let text = format!(
                "W{n:03} blessed are those whose ways are blameless, who walk according to the \
                 law of the LORD."
            );
            (v(Book::Psalms, 119, n), text)
        })
        .collect();
    let words: Vec<(String, String)> = (1..=60)
        .map(|n| (format!("W{n:03}"), format!("H{n}")))
        .collect();
    let verses: Vec<(Verse, &str)> = texts.iter().map(|(v, t)| (*v, t.as_str())).collect();
    let tagged: Vec<(&str, &str)> = words
        .iter()
        .map(|(w, s)| (w.as_str(), s.as_str()))
        .collect();
    bible("tagged-psalm", "TPS", &verses, None, &tagged)
}

/// Events of [`crowded_events`]: one a year from 1050 to 971 BC.
pub const CROWDED_EVENTS: i32 = 80;
/// Lifespans of [`crowded_events`], each across the whole of its Events.
pub const CROWDED_LIFESPANS: i32 = 10;

/// A People & places index (`crowded`) whose Events crowd the years around Solomon's temple:
/// more Events and Lifespans than an axis has rows for (#304). Each Event tells a Verse of
/// 1 Kings 4, so none is emphasised by 1 Kings 6 (the egui `timeline_tests::crowded_events`).
pub fn crowded_events() -> obs_model::Resource {
    use obs_model::{Event, EventKind, HistoricalDate};
    let mut r = obs_engine::testing::theographic(None);
    r.manifest.resource_id = "crowded".into();
    r.manifest.title = "Crowded Timeline (test)".into();
    r.manifest.abbreviation = "Crowded".into();
    r.entities.clear();
    r.mentions.clear();
    let event =
        |id: String, title: String, kind, start, end: Option<i32>, passage: Option<Passage>| {
            Event {
                id,
                title,
                kind,
                start: HistoricalDate::bc(start),
                end: end.map(HistoricalDate::bc),
                approximate: false,
                part_of: None,
                people: Vec::new(),
                places: Vec::new(),
                passages: passage.into_iter().collect(),
            }
        };
    r.events = (0..CROWDED_EVENTS)
        .map(|n| {
            let verse = u16::try_from(n % 34 + 1).unwrap();
            event(
                format!("event:crowd-{n:02}"),
                format!("Crowded event {}", n + 1),
                EventKind::Event,
                1050 - n,
                None,
                Some(Passage::verse(Verse::new(Book::FirstKings, 4, verse))),
            )
        })
        .chain((0..CROWDED_LIFESPANS).map(|n| {
            event(
                format!("lifespan:crowd-{n:02}"),
                format!("Crowded life {}", n + 1),
                EventKind::Lifespan,
                1060 - n,
                Some(960 - n),
                None,
            )
        }))
        .collect();
    r.events.sort_by(|a, b| a.id.cmp(&b.id));
    r
}

/// `resources` written into `session`'s library folder and added to it (the egui front page's
/// `add`).
pub fn add_to_library(session: &mut Session, resources: &[obs_model::Resource]) {
    let dir = session
        .library
        .directory()
        .expect("a library folder")
        .to_path_buf();
    for r in resources {
        let path = dir.join(format!("{}.obr", r.manifest.resource_id));
        obs_store::write_obr(r, &path).unwrap();
        session.library.add_file(&path).unwrap();
    }
}

/// The height of the shortest snippet of Resource text the last frame painted (a Guide's,
/// the Notes Tool's, the User guide's lines): one line of its text, which the Text size and
/// the Interface size set.
pub fn shortest_snippet() -> f32 {
    obs_ui_gpui::reading::observed::snippet_bounds()
        .iter()
        .map(|b| f32::from(b.size.height))
        .filter(|h| *h > 0.5)
        .fold(f32::MAX, f32::min)
}

/// The height of the snippet of Resource text `text` the last frame painted (the first, when
/// it painted more), or `None` when it painted none.
pub fn snippet_height(text: &str) -> Option<f32> {
    let texts = obs_ui_gpui::reading::observed::snippets();
    let bounds = obs_ui_gpui::reading::observed::snippet_bounds();
    texts
        .iter()
        .zip(bounds)
        .find(|(t, _)| *t == text)
        .map(|(_, b)| f32::from(b.size.height))
}

/// `a` is `b` within half a point and 4 %: a measurement at the Interface size and the same
/// one scaled.
pub fn near_scaled(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() <= 0.5 + b.abs() * 0.04, "{what}: {a} vs {b}");
}
