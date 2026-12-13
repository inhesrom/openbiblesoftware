//! Visual filters on GPUI (#211, #382): a filter for the imperatives of Romans 12 switched on
//! from each Tab header's Filters menu colours the Greek imperatives in TAGNT and, through
//! Strong's alignment, the English words that render them in the KJV; a Page tone switch
//! recolours them without laying the text out again. Each test names the egui test it ports
//! (`crates/ui-egui/src/visual_filters_tests.rs` and the unit tests of
//! `crates/ui-egui/src/filters.rs`); the Visual filters window is #396.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::sync::Arc;

use gpui_kit::{AppContext as _, Entity, TestAppContext};
use obs_engine::{TabId, VisualFilter};
use obs_model::{ResourceType, SpanKind};
use obs_reading::{DocPos, ReadingDoc, range_rects};
use obs_scripture::StrongsLanguage;
use obs_ui_gpui::filters::{FilterSource, OriginalBible, block_matches};
use obs_ui_gpui::reading::ReadingPane;
use serde_json::json;
use support::marks as m;
use support::pane::{self, Open};

/// A User database and a library of the KJV and TAGNT at Romans 12:2, 12:13, 12:14 and 13:14
/// only; the KJV open at Rom 12:2.
fn setup(cx: &mut TestAppContext, name: &str) -> Open {
    let (mut session, lab) = support::session(name);
    support::only(
        &mut session,
        &lab,
        &[
            obs_engine::testing::kjv_romans_12(),
            obs_engine::testing::tagnt_romans_12(),
        ],
    );
    session.appearance.reduce_motion = true;
    pane::open_session(cx, session, lab, "kjv", "Rom 12:2")
}

/// Open Resource `id` at `reference` in a new Panel.
fn open_split(
    cx: &mut TestAppContext,
    o: &Open,
    id: &str,
    reference: &str,
) -> (TabId, Entity<ReadingPane>) {
    let tab = o.shell.update(cx, |s, cx| {
        let tab = s
            .run("resource.open", &json!({ "id": id, "split": true }))
            .unwrap()["tab"]
            .as_u64()
            .unwrap();
        s.run("tab.go", &json!({ "tab": tab, "text": reference }))
            .unwrap();
        cx.notify();
        TabId(tab)
    });
    pane::frames(cx, o.handle, 2);
    let p = o.shell.read_with(cx, |s, _| s.pane(tab).unwrap().clone());
    (tab, p)
}

/// Frames until every pane's layouts and filters' matches are done.
fn settle_filters(cx: &mut TestAppContext, o: &Open, panes: &[&Entity<ReadingPane>]) {
    for _ in 0..400 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        let busy = panes.iter().any(|p| {
            p.read_with(cx, |p, _| {
                p.view().has_pending() || p.filters().is_pending()
            })
        });
        if !busy {
            pane::frames(cx, o.handle, 2);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the filters never finished");
}

/// The Tagged words in view in `pane` that a background painted in `color` covers, in text
/// order.
fn painted_words(
    cx: &mut TestAppContext,
    pane: &Entity<ReadingPane>,
    color: obs_engine::Rgb,
) -> Vec<String> {
    let painted = m::backgrounds(&m::layer_of(cx, pane), color);
    pane.read_with(cx, |p, _| {
        let v = p.view();
        let [ox, oy] = v.text_origin;
        let height = f32::from(p.bounds().size.height);
        let mut out = Vec::new();
        for (index, _, _) in v.laid_in_view(height) {
            let block = &v.doc.blocks[index];
            let unit = &v.doc.units[block.unit];
            for s in &unit.spans {
                let (a, b) = (s.start as usize, s.end as usize);
                if !matches!(s.kind, SpanKind::TaggedWord { .. })
                    || a < block.source.range.start
                    || b > block.source.range.end
                {
                    continue;
                }
                let at = |byte| DocPos {
                    unit: block.unit,
                    byte,
                };
                let covered =
                    range_rects(v, &[(at(a), at(b))], height)[0]
                        .iter()
                        .any(|[x0, y0, x1, y1]| {
                            let c = (ox + (x0 + x1) / 2.0, oy + (y0 + y1) / 2.0);
                            painted.iter().any(|r| m::contains(*r, c))
                        });
                if covered {
                    out.push(unit.text[a..b].to_string());
                }
            }
        }
        out
    })
}

/// Open `tab`'s Filters menu from its header (in a narrow Panel the button is on the header's
/// second line, #303) and click the filter named `name` in it.
fn switch_in_header(cx: &mut TestAppContext, o: &Open, tab: TabId, name: &str) {
    let label = obs_ui_gpui::filters::FILTERS_IN_TAB;
    let at = cx
        .update_window(o.handle, |_, window, cx| {
            use support::Driver;
            window.frame(cx);
            let path = format!("NamedInteger(\"filters\", {})", tab.0);
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some(label) && format!("{:?}", e.path()).contains(&path))
                .unwrap_or_else(|| panic!("no Filters button for {tab:?}"))
                .bounds()
                .center()
        })
        .unwrap();
    pane::click(cx, o, at);
    assert!(
        pane::shows(cx, o, label),
        "the menu is open: {:?}",
        pane::labels(cx, o)
    );
    pane::click_label(cx, o, name);
}

/// The text drawn inside `tab`'s header Filters button in the last frame.
fn filters_button_text(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<String> {
    cx.update_window(o.handle, |_, window, cx| {
        use support::Driver;
        window.frame(cx);
        let path = format!("NamedInteger(\"filters\", {})", tab.0);
        let button = window
            .elements()
            .into_iter()
            .find(|e| {
                e.label() == Some(obs_ui_gpui::filters::FILTERS_IN_TAB)
                    && format!("{:?}", e.path()).contains(&path)
            })
            .unwrap_or_else(|| panic!("no Filters button for {tab:?}"))
            .bounds();
        gpui_base::test_support::texts(window)
            .into_iter()
            .filter(|t| t.visible() && t.text().starts_with("Filters"))
            .find(|t| {
                let b = t.bounds();
                b.left() >= button.left()
                    && b.right() <= button.right()
                    && b.top() >= button.top()
                    && b.bottom() <= button.bottom()
            })
            .map(|t| t.text().to_string())
    })
    .unwrap()
}

/// Acceptance (#211): "imperatives in Romans 12" colours the right words in TAGNT and, through
/// Strong's alignment, in the KJV, switched on from each Tab's header.
#[gpui_kit::test]
fn imperatives_in_romans_12_are_painted_in_tagnt_and_through_strongs_alignment_in_the_kjv(
    cx: &mut TestAppContext,
) {
    let o = setup(cx, "filters-romans");
    let made = o.shell.update(cx, |s, _| {
        s.run(
            "filter.save",
            &json!({
                "name": "Imperatives in Romans 12",
                "query": "@imperative",
                "scope": "Rom 12",
                "look": "background",
                "color": "#ffd6aa",
            }),
        )
        .unwrap()
    });
    let id = made["id"].as_str().unwrap().to_string();
    let (kjv, kjv_pane) = (o.tab, o.pane.clone());
    let (tagnt, tagnt_pane) = open_split(cx, &o, "tagnt", "Rom 12:2");
    let appearance = o.shell.read_with(cx, |s, _| {
        s.session().visual_filters().last().unwrap().appearance()
    });
    let colour = |cx: &mut TestAppContext| m::palette(cx, &o).paint(&appearance).color;
    settle_filters(cx, &o, &[&kjv_pane, &tagnt_pane]);
    let c = colour(cx);
    assert!(
        painted_words(cx, &kjv_pane, c).is_empty(),
        "off until switched on"
    );
    assert_eq!(filters_button_text(cx, &o, kjv).as_deref(), Some("Filters"));

    for tab in [tagnt, kjv] {
        assert!(
            o.shell
                .read_with(cx, |s, _| s.session().tab_visual_filters(tab).is_empty())
        );
        switch_in_header(cx, &o, tab, "Imperatives in Romans 12");
        let shown: Vec<String> = o.shell.read_with(cx, |s, _| {
            s.session()
                .tab_visual_filters(tab)
                .into_iter()
                .map(|f| f.id)
                .collect()
        });
        assert_eq!(shown, std::slice::from_ref(&id), "switched on in that Tab");
        pane::press(cx, &o, "escape");
    }
    settle_filters(cx, &o, &[&kjv_pane, &tagnt_pane]);
    let greek = [
        "συσχηματίζεσθε",
        "μεταμορφοῦσθε",
        "εὐλογεῖτε",
        "εὐλογεῖτε",
        "καταρᾶσθε",
    ];
    let english = ["be", "conformed", "transformed", "Bless", "bless", "curse"];
    let c = colour(cx);
    assert_eq!(painted_words(cx, &tagnt_pane, c), greek);
    assert_eq!(
        painted_words(cx, &kjv_pane, c),
        english,
        "the KJV words carrying the Greek imperatives' Strong's numbers, in Romans 12 only"
    );
    // The header counts them: the KJV's Filters button draws "Filters 1".
    assert_eq!(
        filters_button_text(cx, &o, kjv).as_deref(),
        Some("Filters 1")
    );

    // A Page tone switch recolours them at once, without laying the text out again.
    let laid = |cx: &mut TestAppContext| -> Vec<usize> {
        kjv_pane.read_with(cx, |p, _| {
            let height = f32::from(p.bounds().size.height);
            p.view()
                .laid_in_view(height)
                .iter()
                .map(|(_, _, l)| Arc::as_ptr(l) as usize)
                .collect()
        })
    };
    let before = laid(cx);
    let paper = colour(cx);
    pane::run(cx, &o, "view.page_tone", json!({ "value": "dark" }));
    let dark = colour(cx);
    assert_ne!(dark, paper);
    assert_eq!(painted_words(cx, &kjv_pane, dark), english);
    assert_eq!(painted_words(cx, &tagnt_pane, dark), greek);
    assert_eq!(laid(cx), before, "no block was laid out again");

    // Switched off in the KJV's header, it goes from there only.
    switch_in_header(cx, &o, kjv, "Imperatives in Romans 12");
    settle_filters(cx, &o, &[&kjv_pane, &tagnt_pane]);
    assert!(painted_words(cx, &kjv_pane, dark).is_empty());
    assert_eq!(painted_words(cx, &tagnt_pane, dark), greek);
    drop((kjv_pane, tagnt_pane));
    pane::close(cx, o);
}

fn imperatives() -> Vec<VisualFilter> {
    obs_engine::built_in_filters()
        .into_iter()
        .filter(|f| f.id == "imperatives")
        .collect()
}

/// Review of #211: Strong's alignment reads the original-language Bible's Verses as a search
/// does, without their headings. With TAGNT's καταρᾶσθε (G2672, an imperative) of Romans 12:14
/// marked as a heading, the Imperatives filter leaves it plain in TAGNT and the KJV's "curse"
/// (G2672) plain too. (The egui `filters.rs` unit test.)
#[test]
fn alignment_leaves_the_original_bibles_headings_out() {
    let kjv = ReadingDoc::from_resource(obs_engine::testing::kjv_romans_12());
    let words = |doc: &ReadingDoc, original: &Arc<ReadingDoc>| -> Vec<String> {
        let source = FilterSource::new(
            imperatives(),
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

/// Review of #211: outside Bibles a block's matches read the paragraphs around it, as the
/// Search index reads `WITHIN n paragraphs`, and a filter limited to Passages colours nothing
/// there. (The egui `filters.rs` unit test.)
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

/// Review of #211: a relayout (new width, Text settings) gives every block a new layout, and
/// the painter's cached rectangles follow it rather than the layout they were taken from.
/// (The egui `filters.rs` unit test, on the KJV of Romans 12 aligned through its TAGNT in
/// place of the bench's synthetic Bibles.)
#[test]
fn cached_rectangles_follow_each_relayout() {
    use obs_ui_gpui::filters::{FilterPainter, FilterRects};
    let tagnt = Arc::new(ReadingDoc::from_resource(
        obs_engine::testing::tagnt_romans_12(),
    ));
    let source = || {
        FilterSource::new(
            imperatives(),
            vec![],
            vec![OriginalBible::new(
                StrongsLanguage::Greek,
                None,
                Some(Arc::clone(&tagnt)),
            )],
        )
    };
    let height = 600.0;
    let mut view = obs_reading::ReadingView::new(
        Arc::new(ReadingDoc::from_resource(
            obs_engine::testing::kjv_romans_12(),
        )),
        obs_layout::TextSettings::default(),
    );
    view.set_width(450.0);
    let mut painter = FilterPainter::default();
    painter.set(Some((1, source())));
    let fresh_source = source();
    let painted = |view: &mut obs_reading::ReadingView, painter: &mut FilterPainter| {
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
    let fresh = |view: &obs_reading::ReadingView| -> Vec<Vec<[f32; 4]>> {
        let mut out = Vec::new();
        for (index, top, laid) in view.laid_in_view(height) {
            let ranges: Vec<(DocPos, DocPos)> = block_matches(&view.doc, index, &fresh_source)
                .into_iter()
                .map(|(_, a, b)| (a, b))
                .collect();
            let rects = obs_reading::selection::block_range_rects(&view.doc, index, &laid, &ranges);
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

/// The Filters menu from the keyboard alone (#211, #382): Tab to the header's Filters button,
/// Enter opens its menu with the keyboard on the first filter, Space switches it on in this
/// Tab.
#[gpui_kit::test]
fn keyboard_only_visual_filters(cx: &mut TestAppContext) {
    let o = setup(cx, "filters-keyboard");
    let first = o
        .shell
        .read_with(cx, |s, _| s.session().visual_filters()[0].clone());
    pane::tab_to(cx, &o, obs_ui_gpui::filters::FILTERS_IN_TAB);
    pane::press(cx, &o, "enter");
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some(first.name.as_str())
    );
    pane::press(cx, &o, "space");
    pane::frames(cx, o.handle, 2);
    let shown: Vec<String> = o.shell.read_with(cx, |s, _| {
        s.session()
            .tab_visual_filters(o.tab)
            .into_iter()
            .map(|f| f.id)
            .collect()
    });
    assert_eq!(shown, [first.id]);
    pane::close(cx, o);
}

/// Review of #382: each filter's swatch in the Filters menu is a large icon wide and an icon
/// tall, as egui's `filters_items` draws it; Visual filters is enabled (#396).
#[gpui_kit::test]
fn the_filters_menu_swatches_are_a_large_icon_wide_and_an_icon_tall(cx: &mut TestAppContext) {
    use obs_ui_gpui::tokens::size;
    let o = setup(cx, "filters-swatch");
    pane::tab_to(cx, &o, obs_ui_gpui::filters::FILTERS_IN_TAB);
    pane::press(cx, &o, "enter");
    let swatches: Vec<_> = cx
        .update_window(o.handle, |_, window, _| {
            gpui_base::test_support::texts(window)
                .into_iter()
                .filter(|t| t.visible() && t.text() == obs_ui_gpui::annotate::SWATCH_ALT)
                .map(|t| t.bounds().size)
                .collect()
        })
        .unwrap();
    assert!(!swatches.is_empty(), "the menu shows the filters' swatches");
    // Visual filters opens its window (#396): it is enabled.
    let window_item = cx
        .update_window(o.handle, |_, window, _| {
            use support::Driver;
            window.find_by_label("Visual filters")
        })
        .unwrap();
    assert_ne!(window_item.disabled(), Some(true));
    for s in swatches {
        let (w, h) = (f32::from(s.width), f32::from(s.height));
        assert!(
            (w / h - size::ICON_LARGE / size::ICON).abs() < 0.01,
            "{w} × {h}"
        );
    }
    pane::close(cx, o);
}

/// The egui `filters_items`' Visual filters (`view.visual_filters`): the Filters menu's last
/// item opens the Visual filters window (#211, #396), from the keyboard too.
#[gpui_kit::test]
fn the_filters_menus_visual_filters_opens_its_window(cx: &mut TestAppContext) {
    let o = setup(cx, "filters-window");
    let open = |cx: &mut TestAppContext, o: &Open| {
        o.shell.read_with(cx, |s, _| s.filters_window().is_some())
    };
    pane::tab_to(cx, &o, obs_ui_gpui::filters::FILTERS_IN_TAB);
    pane::press(cx, &o, "enter");
    assert!(!open(cx, &o));
    pane::tab_to(cx, &o, "Visual filters");
    pane::press(cx, &o, "enter");
    pane::frames(cx, o.handle, 2);
    assert!(open(cx, &o), "Visual filters opens its window");
    pane::close(cx, o);
}
