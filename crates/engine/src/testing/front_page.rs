//! Real Starter resource excerpts used by both desktop Screenshot galleries.

use std::path::Path;

use obs_model::Resource;

fn asset(path: &str) -> String {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../formats/tests/assets");
    std::fs::read_to_string(assets.join(path)).unwrap()
}

/// A Bible of the USFM test excerpts in `usfm/<dir>/`.
fn usfm_bible(id: &str, title: &str, abbreviation: &str, dir: &str, books: &[&str]) -> Resource {
    let mut import = obs_formats::UsfmImport::new(obs_formats::UsfmOptions {
        resource_id: id.into(),
        title: title.into(),
        abbreviation: abbreviation.into(),
        language: "en".into(),
        source_file: dir.into(),
        tool_version: "test".into(),
        ..Default::default()
    });
    for book in books {
        import
            .add_book(book, asset(&format!("usfm/{dir}/{book}")))
            .unwrap();
    }
    let mut bible = import.finish().unwrap().0;
    bible.manifest.license = "LicenseRef-PublicDomain".into();
    bible
}

/// The STEPBible Hebrew text (TAHOT) of the test excerpt: Genesis 1:1-5 and a few verses of
/// Genesis to Deuteronomy, with Strong's numbers and morphology.
fn tahot() -> Resource {
    let mut import = obs_formats::StepbibleImport::new(obs_formats::StepbibleOptions {
        text: obs_formats::StepbibleText::Tahot,
        resource_id: "tahot".into(),
        title: "Hebrew Old Testament (STEPBible TAHOT)".into(),
        abbreviation: "TAHOT".into(),
        source_file: "tahot-gen-deu.txt".into(),
        tool_version: "test".into(),
        ..Default::default()
    });
    import.add_file("tahot-gen-deu.txt", asset("stepbible/tahot-gen-deu.txt"));
    let mut tahot = import.finish().unwrap().0;
    tahot.manifest.license = "CC-BY-4.0".into();
    tahot
}

/// Matthew Henry on Genesis 1:1-2 (public domain), as its Wikisource wikitext has it; the
/// text is the Starter build's own (`starter/goldens/mhc/gen-1-1.json`).
fn mhc_genesis_1() -> Resource {
    let mut manifest = obs_model::Manifest::new(
        "mhc",
        "Matthew Henry's Commentary on the Whole Bible",
        "MHC",
        obs_model::ResourceType::Commentary,
        "en",
    );
    manifest.license = "LicenseRef-PublicDomain".into();
    let mut import = obs_formats::StudyImport::new(manifest);
    obs_formats::import_mhc(
        &mut import,
        "<mediawiki><page><title>MHC/Volume 1/Genesis/Chapter 1</title><revision><text>\
         ==Verses 1-2==\n\
         The Creation. (b. c. 4004.)\n\n\
         '''{{sup|1}} In the beginning God created the heaven and the earth. {{sup|2}} And the \
         earth was without form, and void; and darkness was upon the face of the deep. And \
         the Spirit of God moved upon the face of the waters.'''\n\n\
         In these verses we have the work of creation in its epitome and in its embryo.\n\n\
         '''I.''' In its epitome, v. 1, where we find, to our comfort, the first article of \
         our creed, that God the Father Almighty is the Maker of heaven and earth, and as \
         such we believe in him.\n\n\
         '''1.''' Observe, in this verse, four things:—\n\n\
         (1.) The effect produced—the heaven and the earth, that is, the world, including the \
         whole frame and furniture of the universe, the world and all things therein, Acts \
         xvii. 24. The world is a great house, consisting of upper and lower stories, the \
         structure stately and magnificent, uniform and convenient, and every room well and \
         wisely furnished.\n\n\
         (2.) The author and cause of this great work—GOD. The Hebrew word is Elohim, which \
         bespeaks, [1.] The power of God the Creator. El signifies the strong God; and what \
         less than almighty strength could bring all things out of nothing? [2.] The \
         plurality of persons in the Godhead, Father, Son, and Holy Ghost.\n\n\
         (3.) The manner in which this work was effected: God created it, that is, made it \
         out of nothing. There was not any pre-existent matter out of which the world was \
         produced. The fish and fowl were indeed produced out of the waters and the beasts \
         and man out of the earth; but that earth and those waters were made out of \
         nothing.\n\n\
         (4.) When this work was produced: In the beginning, that is, in the beginning of \
         time, when that clock was first set a going: time began with the production of \
         those beings that are measured by time. Before the beginning of time there was \
         none but that Infinite Being that inhabits eternity.\n\
         </text></revision></page></mediawiki>",
    )
    .unwrap();
    import.finish().unwrap().0
}

/// The OpenBible.info cross-reference excerpt.
fn cross_references() -> Resource {
    let options = obs_formats::DatasetOptions {
        resource_id: "openbible-xrefs".into(),
        title: "OpenBible.info Cross References".into(),
        abbreviation: "OpenBible".into(),
        ..Default::default()
    };
    let mut xrefs = obs_formats::import_openbible_cross_references(
        &asset("openbible/cross-references-excerpt.txt"),
        &options,
    )
    .unwrap()
    .0;
    xrefs.manifest.license = "CC-BY-4.0".into();
    xrefs
}

/// The Front page's library, in the Library's order: the KJV first, so it is the Bible a
/// launch opens.
pub fn library() -> Vec<Resource> {
    let mut set = vec![
        usfm_bible(
            "kjv-strongs",
            "King James Version with Strong's Numbers",
            "KJV",
            "kjv2006",
            &["GEN.usfm", "PSA.usfm", "JHN.usfm"],
        ),
        usfm_bible(
            "web",
            "World English Bible",
            "WEB",
            "web",
            &["GEN.usfm", "2KI.usfm", "PSA.usfm", "MAT.usfm", "3JN.usfm"],
        ),
        tahot(),
        mhc_genesis_1(),
        cross_references(),
    ];
    // Licences as `starter/sources.toml` gives them.
    for mut lexicon in super::starter_lexicon_excerpts() {
        let id = lexicon.manifest.resource_id.as_str();
        lexicon.manifest.license = if id.starts_with("tbes") || id == "bdb" {
            "CC-BY-4.0".into()
        } else {
            "LicenseRef-PublicDomain".into()
        };
        set.push(lexicon);
    }
    let tipnr = super::tipnr();
    set.push(super::theographic(Some(&tipnr)));
    set.push(tipnr);
    for r in &mut set {
        r.manifest.origin = obs_model::Origin::Starter;
    }
    set
}

/// Psalm 119:1–30, with a cross-reference from verse 1 to verses 1–26. The preview
/// exceeds both its verse count and its height limit (#308).
pub fn long_psalm_119() -> Resource {
    let mut usfm = String::from("\\id PSA\n\\c 119\n\\p\n");
    for k in 1..=30 {
        usfm.push_str(&format!(
            "\\v {k} Verse {k}: blessed are the undefiled in the way, who walk in the law of the \
             LORD and seek him with the whole heart."
        ));
        if k == 1 {
            usfm.push_str("\\x - \\xo 119:1 \\xt Psalm 119:1-26\\x*");
        }
        usfm.push('\n');
    }
    let mut import = obs_formats::UsfmImport::new(obs_formats::UsfmOptions {
        resource_id: "psalm-119".into(),
        title: "Psalm 119 (test)".into(),
        abbreviation: "PS119".into(),
        language: "en".into(),
        source_file: "PSA.usfm".into(),
        tool_version: "test".into(),
        ..Default::default()
    });
    import.add_book("PSA.usfm", usfm).unwrap();
    let mut psalm = import.finish().unwrap().0;
    psalm.manifest.license = "LicenseRef-PublicDomain".into();
    psalm
}
