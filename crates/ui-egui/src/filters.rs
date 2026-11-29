//! Visual filters (#211) in a reading pane: the words of each visible block that a Tab's
//! filters match, found on a worker thread ([`obs_reading::filters`]) and drawn in the
//! filters' looks.

pub use obs_reading::filters::*;

#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use obs_engine::VisualFilter;
#[cfg(test)]
use obs_model::{ResourceType, SpanKind};
#[cfg(test)]
use obs_scripture::StrongsLanguage;

#[cfg(test)]
use crate::doc::ReadingDoc;
#[cfg(test)]
use crate::selection::DocPos;
#[cfg(test)]
use crate::view::ReadingView;

#[cfg(test)]
mod tests {
    use super::*;

    /// The bench's `filters` scenario measures Strong's alignment, not an empty filter: its
    /// English Bible's imperatives come from the synthetic Hebrew Bible.
    #[test]
    fn the_bench_bible_aligns_imperatives_through_the_synthetic_hebrew_bible() {
        let english = crate::bench::synthetic_bible();
        let hebrew = crate::bench::synthetic_hebrew_bible();
        let imperatives: Vec<VisualFilter> = obs_engine::built_in_filters()
            .into_iter()
            .filter(|f| f.id == "imperatives")
            .collect();
        let aligned = FilterSource::new(
            imperatives.clone(),
            vec![],
            vec![OriginalBible::new(
                StrongsLanguage::Hebrew,
                None,
                Some(hebrew),
            )],
        );
        let unaligned = FilterSource::new(imperatives, vec![], vec![]);
        let count = |source: &FilterSource| -> usize {
            (0..20)
                .map(|i| block_matches(&english, i, source).len())
                .sum()
        };
        assert!(count(&aligned) > 20, "{}", count(&aligned));
        assert_eq!(count(&unaligned), 0);
    }

    /// Review of #211: Strong's alignment reads the original-language Bible's Verses as a
    /// search does, without their headings. With TAGNT's καταρᾶσθε (G2672, an imperative) of
    /// Romans 12:14 marked as a heading, the Imperatives filter leaves it plain in TAGNT and
    /// the KJV's "curse" (G2672) plain too.
    #[test]
    fn alignment_leaves_the_original_bibles_headings_out() {
        let imperatives: Vec<VisualFilter> = obs_engine::built_in_filters()
            .into_iter()
            .filter(|f| f.id == "imperatives")
            .collect();
        let kjv = ReadingDoc::from_resource(obs_engine::testing::kjv_romans_12());
        let words = |doc: &ReadingDoc, original: &Arc<ReadingDoc>| -> Vec<String> {
            let source = FilterSource::new(
                imperatives.clone(),
                vec![],
                vec![OriginalBible::new(
                    StrongsLanguage::Greek,
                    None,
                    Some(Arc::clone(original)),
                )],
            );
            (0..doc.blocks.len())
                .flat_map(|i| block_matches(doc, i, &source))
                .map(|(_, a, b)| doc.units[a.unit].text[a.byte..b.byte].to_string())
                .collect()
        };
        let plain = Arc::new(ReadingDoc::from_resource(
            obs_engine::testing::tagnt_romans_12(),
        ));
        assert!(words(&kjv, &plain).contains(&"curse".to_string()));
        assert!(words(&plain, &plain).contains(&"καταρᾶσθε".to_string()));

        let mut tagnt = obs_engine::testing::tagnt_romans_12();
        let unit = &mut tagnt.units[0];
        let at = unit.text.find("καταρᾶσθε").unwrap();
        unit.spans.push(obs_model::Span {
            start: at as u32,
            end: (at + "καταρᾶσθε".len()) as u32,
            kind: SpanKind::Heading { level: 2 },
        });
        let headed = Arc::new(ReadingDoc::from_resource(tagnt));
        let greek = words(&headed, &headed);
        assert!(!greek.contains(&"καταρᾶσθε".to_string()), "{greek:?}");
        assert!(greek.contains(&"εὐλογεῖτε".to_string()), "{greek:?}");
        let english = words(&kjv, &headed);
        assert!(
            !english.contains(&"curse".to_string()),
            "the heading's G2672 aligns nothing: {english:?}"
        );
        assert!(english.contains(&"bless".to_string()), "{english:?}");
    }

    /// Review of #211: a relayout (new width, Text settings) gives every block a new layout, and
    /// the painter's cached rectangles follow it rather than the layout they were taken from,
    /// even should the new layout reuse the old one's address.
    #[test]
    fn cached_rectangles_follow_each_relayout() {
        let source = || {
            FilterSource::new(
                obs_engine::built_in_filters()
                    .into_iter()
                    .filter(|f| f.id == "imperatives")
                    .collect(),
                vec![],
                vec![OriginalBible::new(
                    StrongsLanguage::Hebrew,
                    None,
                    Some(crate::bench::synthetic_hebrew_bible()),
                )],
            )
        };
        let height = 600.0;
        let mut view = ReadingView::new(
            crate::bench::synthetic_bible(),
            obs_layout::TextSettings::default(),
        );
        view.set_width(450.0);
        let mut painter = FilterPainter::default();
        painter.set(Some((1, source())));
        let fresh_source = source();
        // Lay out the view and find its matches, then the painter's rectangles.
        let painted = |view: &mut ReadingView, painter: &mut FilterPainter| {
            for _ in 0..5000 {
                view.frame(height, None);
                let rects = painter.rects(view, height, None);
                if !view.has_pending() && !painter.is_pending() && painter.missing() == 0 {
                    return rects;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            panic!("layout or matching never finished");
        };
        // The same rectangles worked out afresh from the layouts in view.
        let fresh = |view: &ReadingView| -> Vec<Vec<[f32; 4]>> {
            let mut out = Vec::new();
            for (index, top, laid) in view.laid_in_view(height) {
                let ranges: Vec<(DocPos, DocPos)> = block_matches(&view.doc, index, &fresh_source)
                    .into_iter()
                    .map(|(_, a, b)| (a, b))
                    .collect();
                let rects = crate::selection::block_range_rects(&view.doc, index, &laid, &ranges);
                out.extend(rects.into_iter().map(|r| {
                    r.into_iter()
                        .map(|[x0, y0, x1, y1]| [x0, y0 + top, x1, y1 + top])
                        .collect::<Vec<_>>()
                }));
            }
            out
        };
        let only_rects =
            |r: Vec<FilterRects>| -> Vec<Vec<[f32; 4]>> { r.into_iter().map(|(_, r)| r).collect() };
        let first = only_rects(painted(&mut view, &mut painter));
        assert!(!first.is_empty());
        assert_eq!(first, fresh(&view));
        let settings = obs_layout::TextSettings {
            size: view.settings().size * 1.5,
            ..*view.settings()
        };
        view.set_settings(settings);
        let larger = only_rects(painted(&mut view, &mut painter));
        assert_ne!(larger, first, "a larger text size moves the matches");
        assert_eq!(larger, fresh(&view));
        view.set_width(300.0);
        let narrower = only_rects(painted(&mut view, &mut painter));
        assert_ne!(narrower, larger, "a narrower pane moves the matches");
        assert_eq!(narrower, fresh(&view));
    }

    /// Review of #211: outside Bibles a block's matches read the paragraphs around it, as the
    /// Search index reads `WITHIN n paragraphs`, and a filter limited to Passages colours
    /// nothing there.
    #[test]
    fn a_dictionary_block_reads_its_neighbouring_paragraphs() {
        let manifest = obs_model::Manifest::new(
            "test-dict",
            "Test Dictionary",
            "TD",
            ResourceType::Dictionary,
            "en",
        );
        let doc = ReadingDoc::from_text(
            manifest,
            "GRACE\nFavour freely shown.\nThe grace of God that bringeth salvation.",
        );
        assert_eq!(doc.blocks.len(), 3);
        let filter = |query: &str, scope: &str| VisualFilter {
            id: "f".into(),
            name: "F".into(),
            query: query.into(),
            marked: None,
            scope: scope.into(),
            look: obs_engine::HighlightLook::Underline,
            color: obs_engine::Rgb::new(20, 130, 120),
            all_tabs: false,
        };
        let coloured = |f: VisualFilter| -> Vec<Vec<String>> {
            let source = FilterSource::new(vec![f], vec![], vec![]);
            (0..doc.blocks.len())
                .map(|i| {
                    block_matches(&doc, i, &source)
                        .into_iter()
                        .map(|(_, a, b)| doc.units[a.unit].text[a.byte..b.byte].to_string())
                        .collect()
                })
                .collect()
        };
        assert_eq!(
            coloured(filter("favour WITHIN 2 paragraphs salvation", "")),
            [
                vec![],
                vec!["Favour".to_string()],
                vec!["salvation".to_string()]
            ]
        );
        assert!(
            coloured(filter("favour salvation", ""))
                .iter()
                .all(Vec::is_empty)
        );
        assert!(
            coloured(filter("grace", "Rom 12"))
                .iter()
                .all(Vec::is_empty),
            "no Verse of Romans 12 is in a dictionary"
        );
    }

    /// Manual check against the built Starter set (`cargo xtask starter` writes `dist/starter`;
    /// skips when it is absent): "imperatives in Romans 12" in the real TAGNT and KJV+Strong's.
    #[test]
    #[ignore = "reads dist/starter/tagnt.obr and kjv-strongs.obr from a Starter build"]
    fn starter_imperatives_in_romans_12() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/starter");
        let (tagnt, kjv) = (dir.join("tagnt.obr"), dir.join("kjv-strongs.obr"));
        if !tagnt.exists() || !kjv.exists() {
            eprintln!("no Starter build; skipped");
            return;
        }
        let tagnt = Arc::new(ReadingDoc::open(&tagnt).unwrap());
        let kjv = Arc::new(ReadingDoc::open(&kjv).unwrap());
        let mut filter = obs_engine::built_in_filters()
            .into_iter()
            .find(|f| f.id == "imperatives")
            .unwrap();
        filter.scope = "Rom 12".into();
        let rom_12 = |doc: &ReadingDoc| -> Vec<usize> {
            let verses: Vec<(Option<usize>, std::ops::Range<usize>)> = (doc.verses.iter())
                .enumerate()
                .filter(|(_, v)| {
                    v.verse.book == obs_scripture::Book::Romans && v.verse.chapter == 12
                })
                .map(|(i, v)| (doc.verse_unit(i), v.start as usize..v.end as usize))
                .collect();
            (0..doc.blocks.len())
                .filter(|i| {
                    let b = &doc.blocks[*i];
                    let r = &b.source.range;
                    verses
                        .iter()
                        .any(|(u, v)| *u == Some(b.unit) && v.start < r.end && r.start < v.end)
                })
                .collect()
        };
        for (name, doc) in [("TAGNT", &tagnt), ("KJV", &kjv)] {
            let source = FilterSource::new(
                vec![filter.clone()],
                vec![],
                vec![OriginalBible::new(
                    StrongsLanguage::Greek,
                    None,
                    Some(Arc::clone(&tagnt)),
                )],
            );
            let started = std::time::Instant::now();
            let mut words = Vec::new();
            let blocks = rom_12(doc);
            for i in &blocks {
                for (_, a, b) in block_matches(doc, *i, &source) {
                    words.push(doc.units[a.unit].text[a.byte..b.byte].to_string());
                }
            }
            println!(
                "{name}: {} words in {} blocks ({:?}): {}",
                words.len(),
                blocks.len(),
                started.elapsed(),
                words.join(", ")
            );
            assert!(!words.is_empty(), "{name}");
        }
    }
}
