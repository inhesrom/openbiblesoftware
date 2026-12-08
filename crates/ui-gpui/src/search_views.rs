//! The Search Tool's results views on GPUI (#146, #394; the egui `shell/search_views.rs`),
//! above Bible mode's results: Verses (the Verse list), Grid (a heat map of matching Verses by
//! Bible book × Bible), Chart (bars by Bible book, or by chapter of one book) and Analysis (a
//! sortable table of the matched words, exported as CSV). A Grid cell or Chart bar narrows the
//! Verse list to it and shows it; the filter reads as a chip above the list until it is
//! cleared.
//!
//! Book names and counts are chrome; the Analysis table's words, Lemmas and Context are
//! Resource text, laid out on the layout workers and painted with `paint_glyph`
//! ([`crate::reading::SnippetElement`]), as the Verse list's (ADR 0004).

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::TestSupportExt;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, ElementId, Hsla, Role, SharedString, Stateful, Window, div, px,
};
use obs_engine::{AnalysisColumn, ChartBy, HitGrid, ResultsView, SearchTab, chart_bars};
use obs_layout::ColorRole;
use serde_json::{Value, json};

use crate::components::{self, LightButton, WithTip};
use crate::icons::Icon;
use crate::reading::SnippetElement;
use crate::search::{Popup, SearchTool, labelled, selectable};
use crate::theme::{Look, text_on};
use crate::tokens::{self, alpha, chart, radius, rgba, scale, size, space, stroke, text};

/// The Analysis table's column widths in `room`: each column its own width while the table
/// fits, Context taking the rest. In a narrower Tab every column gives way in proportion, down
/// to its least, so a centre Panel shows all six; past that the table scrolls sideways (#303).
pub fn analysis_widths(room: f32) -> [f32; 6] {
    let mut full = [chart::ANALYSIS_CONTEXT_MIN; 6];
    full[..5].copy_from_slice(&chart::ANALYSIS_COLUMNS);
    let least = chart::ANALYSIS_COLUMNS_LEAST;
    let full_sum: f32 = full.iter().sum();
    let least_sum: f32 = least.iter().sum();
    if room >= full_sum {
        full[5] = room - (full_sum - chart::ANALYSIS_CONTEXT_MIN);
        return full;
    }
    let t = ((room - least_sum) / (full_sum - least_sum)).clamp(0.0, 1.0);
    std::array::from_fn(|i| least[i] + (full[i] - least[i]) * t)
}

/// What the Analysis rows in view are drawn from (the uniform list asks for them in its
/// prepaint).
#[derive(Clone)]
pub(crate) struct AnalysisView {
    analysis: Arc<obs_engine::SearchAnalysis>,
    order: Arc<Vec<usize>>,
    widths: [f32; 6],
    total: f32,
    row_height: f32,
    line: f32,
    palette: obs_reading::TonePalette,
    look: Look,
}

/// A table cell's inset from its column's left.
const CELL_PAD: f32 = space::L;

/// A Grid cell's fill: the field for no hit, then from a pale to a full lapis by heat.
pub fn heat_fill(heat: f32, look: &Look) -> obs_engine::Rgb {
    let ch = look.chrome;
    if heat <= 0.0 {
        return ch.field;
    }
    let t = chart::HEAT_MIN + (1.0 - chart::HEAT_MIN) * heat;
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    let (a, b) = (ch.field.0, ch.lapis.0);
    obs_engine::Rgb::new(mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2]))
}

/// Whether a text is Hebrew (laid out right to left).
fn is_hebrew(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c as u32, 0x0590..=0x05FF | 0xFB1D..=0xFB4F))
}

fn hsla(c: obs_engine::Rgb) -> Hsla {
    rgba(c).into()
}

impl SearchTool {
    /// The Verses / Grid / Chart / Analysis switch, and in Verses the Results filter's chip.
    pub(crate) fn results_view_switch(
        &mut self,
        st: &SearchTab,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = self.tab;
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::XXS)));
        for v in ResultsView::ALL {
            let on = st.view == v;
            row = row.child(
                selectable(
                    ElementId::Name(format!("search-view-{}", v.id()).into()),
                    v.label(),
                    on,
                    look,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !on {
                        this.run(cx, "search.view", json!({ "tab": tab.0, "value": v.id() }));
                    }
                })),
            );
        }
        if st.view == ResultsView::Verses
            && let (Some(filter), Some(all)) = (st.filter, st.all_results())
        {
            let label = format!("Only {}", filter.label(all));
            let me = self.runner();
            row = row
                .child(div().w(px(look.pt(space::L))))
                .child(components::chip(
                    ("search-filter-chip", tab.0),
                    label,
                    look,
                    Some(Box::new(move |_, _, cx| {
                        me.run(cx, "search.filter", json!({ "tab": tab.0 }));
                    })),
                ));
        }
        row
    }

    /// The Grid: a row per Bible book with a hit, a column per Bible, each cell the matching
    /// Verses shaded by how many. A cell shows that book's Verses of that Bible; a book name
    /// shows the book's Verses of every Bible.
    pub(crate) fn results_grid(
        &mut self,
        st: &SearchTab,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let tab = self.tab;
        let ch = look.chrome;
        let mut table = div().flex().flex_col().gap(px(look.pt(space::XS)));
        let Some(results) = st.all_results().cloned() else {
            return div().id(("search-grid", tab.0));
        };
        let grid = HitGrid::new(&results);
        let (cell_w, cell_h) = (look.pt(chart::CELL.0), look.pt(chart::CELL.1));
        let label_w = look.pt(size::LABEL_COLUMN_WIDE);
        let mut head = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .child(
                div()
                    .w(px(label_w))
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.muted))
                    .child("Bible book"),
            );
        for (j, b) in grid.bibles.iter().enumerate() {
            head = head.child(
                labelled(
                    ("search-grid-bible", j),
                    Role::ColumnHeader,
                    b.clone(),
                    text::BODY,
                    rgba(ch.ink).into(),
                    look,
                )
                .w(px(cell_w))
                .flex()
                .justify_center()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD),
            );
        }
        table = table.child(head);
        #[cfg(feature = "test-support")]
        observed::begin_grid();
        for (i, book) in grid.books.iter().enumerate() {
            let osis = book.osis();
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .child(
                    components::light_button(
                        ("search-grid-book", i),
                        book.name(),
                        &self
                            .view_focus
                            .handle_for(&format!("search-grid-book-{i}").into(), cx),
                        look,
                    )
                    .w(px(label_w))
                    .bg(rgba(ch.surface))
                    .border_color(rgba(ch.surface))
                    .with_tip(format!("Show the Verses in {}", book.name()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run(cx, "search.filter", json!({ "tab": tab.0, "book": osis }));
                    })),
                );
            for (j, count) in grid.counts[i].iter().copied().enumerate() {
                let heat = grid.heat(count);
                let fill = heat_fill(heat, look);
                let ink = if count == 0 {
                    ch.muted
                } else if heat > 0.0 {
                    text_on(fill, look)
                } else {
                    ch.ink
                };
                let bible = grid.bibles[j].clone();
                let label = format!("{} in {bible}: {count}", book.name());
                #[cfg(feature = "test-support")]
                observed::record_cell(&label, heat);
                let bible_id = results.bibles[j].id.clone();
                let name = SharedString::from(format!("search-grid-cell-{i}-{j}"));
                let id = ElementId::Name(name.clone());
                // A cell with no Verses is a disabled Button; the others (most of a large
                // search's, as many as 66 books by three Bibles) are lighter (#499). Both take
                // the keyboard with the same handle, so a cell that has it keeps it when its
                // count drops to 0, as egui's (whatever its count) does: a disabled Button
                // holds a handle only while it has the keyboard, and is no Tab stop (#502).
                let focus = self.view_focus.handle_for(&name, cx);
                let cell = if count == 0 {
                    let cell = gpui_kit::base::Button::new(id)
                        .disabled(true)
                        .track_focus(&focus);
                    grid_cell(cell, (cell_w, cell_h), fill, ink, count, look)
                        .accessibility_label(label)
                        .into_any_element()
                } else {
                    let cell = LightButton::new(id).track_focus(&focus);
                    grid_cell(cell, (cell_w, cell_h), fill, ink, count, look)
                        .accessibility_label(label)
                        .hover(move |s| s.border_color(hsla(ch.ink)))
                        .focus_visible(move |s| s.border_color(hsla(ch.lapis)))
                        .with_tip(format!(
                            "Show the {count} Verses of {} in {bible}",
                            book.name()
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run(
                                cx,
                                "search.filter",
                                json!({ "tab": tab.0, "book": osis, "bible": bible_id }),
                            );
                        }))
                        .into_any_element()
                };
                row = row.child(cell);
            }
            table = table.child(row);
        }
        div()
            .id(("search-grid", tab.0))
            .flex_1()
            .min_h(px(0.0))
            .overflow_scroll()
            .track_scroll(&self.grid_scroll)
            .child(
                div()
                    .px(px(look.pt(tokens::inset::BAND.0)))
                    .py(px(look.pt(tokens::inset::BAND.1)))
                    .child(table),
            )
    }

    /// The Chart: a bar per Bible book with a hit, or per chapter of one book; a bar shows
    /// its Verses.
    pub(crate) fn results_chart(
        &mut self,
        st: &SearchTab,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let tab = self.tab;
        let ch = look.chrome;
        let Some(results) = st.all_results().cloned() else {
            return Vec::new();
        };
        let books = chart_bars(&results, ChartBy::Book);
        let bars = chart_bars(&results, st.chart);
        let current = match st.chart {
            ChartBy::Book => "By chapter of…".to_string(),
            ChartBy::Chapter(b) => format!("Chapters of {}", b.name()),
        };
        let chart_by = st.chart;
        let chooser = self.with_popup(
            Popup::ChartBook,
            components::button(("search-chart-book", tab.0), current, look)
                .accessibility_label("Chart chapters of"),
            move |this, look, _, cx| {
                let mut m = components::menu("Chart chapters of", look)
                    .max_h(px(look.pt(size::LIST_TALL)))
                    .overflow_y_scroll();
                this.popup_len = books.len();
                for (i, bar) in books.iter().enumerate() {
                    let book = bar.filter.book;
                    let on = chart_by == ChartBy::Chapter(book);
                    let osis = book.osis();
                    m = m.child(
                        this.item(i, ("search-chart-chapters", i), book.name(), on, look, cx)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_popup(window, cx);
                                this.run(
                                    cx,
                                    "search.chart",
                                    json!({ "tab": tab.0, "value": osis }),
                                );
                            })),
                    );
                }
                m
            },
            look,
            window,
            cx,
        );
        let head = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::S)))
            .px(px(look.pt(tokens::inset::BAND.0)))
            .py(px(look.pt(tokens::inset::BAND.1)))
            .child(
                selectable(
                    ("search-chart-by-book", tab.0),
                    "By book",
                    st.chart == ChartBy::Book,
                    look,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.run(
                        cx,
                        "search.chart",
                        json!({ "tab": tab.0, "value": "books" }),
                    );
                })),
            )
            .child(chooser);
        let max = bars.iter().map(|b| b.count).max().unwrap_or(0).max(1);
        // The room the longest bar takes: what the Tab has after the label column, at most
        // `BAR_MAX` (egui's).
        let width = self.width_for_chart();
        let room = (width - chart::BAR_LABEL - space::XXXL).clamp(space::XXL, chart::BAR_MAX);
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)))
            .px(px(look.pt(tokens::inset::BAND.0)))
            .py(px(look.pt(tokens::inset::BAND.1)));
        #[cfg(feature = "test-support")]
        observed::begin_bars();
        for (k, bar) in bars.iter().enumerate() {
            let w = room * bar.count as f32 / max as f32;
            #[cfg(feature = "test-support")]
            observed::record_bar(&bar.label, w);
            let count = bar.count;
            let f = bar.filter;
            let mut params: Value = json!({ "tab": tab.0, "book": f.book.osis() });
            if let Some(c) = f.chapter {
                params["chapter"] = json!(c);
            }
            let label = format!("{}: {}", bar.label, bar.count);
            let id = ElementId::from(("search-chart-bar", k));
            // A bar with no Verses is a disabled Button; the others are lighter (#499). One
            // that had the keyboard lets it go, as egui's (sensing only the pointer) does
            // (#502).
            let row = if count == 0 {
                let bar_ = gpui_kit::base::Button::new(id).disabled(true);
                chart_bar(bar_, &bar.label, w, count, look)
                    .accessibility_label(label)
                    .into_any_element()
            } else {
                let focus =
                    (self.view_focus).handle_for(&format!("search-chart-bar-{k}").into(), cx);
                let hover = ch.hover;
                chart_bar(
                    LightButton::new(id).track_focus(&focus),
                    &bar.label,
                    w,
                    count,
                    look,
                )
                .accessibility_label(label)
                .hover(move |s| s.bg(hsla(hover)))
                .focus_visible(move |s| s.border_color(hsla(ch.lapis)))
                .with_tip(format!("Show the {} Verses of {}", count, bar.label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.run(cx, "search.filter", params.clone());
                }))
                .into_any_element()
            };
            list = list.child(row);
        }
        vec![
            head.into_any_element(),
            div()
                .id(("search-chart", tab.0))
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .track_scroll(&self.chart_scroll)
                .child(list)
                .into_any_element(),
        ]
    }

    /// The Analysis table: a header of sortable columns (click again to reverse), a row per
    /// matched word, and Export CSV. A row opens its Verse; Ctrl/Cmd opens a new Tab.
    pub(crate) fn results_analysis(
        &mut self,
        st: &SearchTab,
        palette: obs_reading::TonePalette,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let tab = self.tab;
        let ch = look.chrome;
        let muted: Hsla = rgba(ch.muted).into();
        let band = || {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::S)))
                .px(px(look.pt(tokens::inset::BAND.0)))
                .py(px(look.pt(tokens::inset::BAND.1)))
        };
        #[cfg(feature = "test-support")]
        observed::begin_analysis();
        let Some((analysis, order)) = st.analysis_rows() else {
            // A failed Analysis says why, with Retry, over the results (#223); no skeleton
            // here then.
            let failed = !st.analysis_running() && st.error.is_some();
            let body = if failed {
                labelled(
                    ("search-analysis-failed", tab.0),
                    Role::Label,
                    "The Analysis could not be made.",
                    text::BODY,
                    muted,
                    look,
                )
                .into_any_element()
            } else {
                components::loading_state("Analysing the matched words…", None, look)
                    .test_support()
                    .into_any_element()
            };
            if !failed && !st.analysis_running() {
                self.run(
                    cx,
                    "search.view",
                    json!({ "tab": tab.0, "value": "analysis" }),
                );
            }
            return vec![
                band()
                    .pt(px(look.pt(space::XXXL)))
                    .child(body)
                    .into_any_element(),
            ];
        };
        let n = analysis.rows.len();
        let query = st.query.clone();
        let head = band()
            .child(labelled(
                ("search-analysis-count", tab.0),
                Role::Status,
                format!("{n} matched {}", if n == 1 { "word" } else { "words" }),
                text::BODY,
                muted,
                look,
            ))
            .child(
                components::button(("search-export-csv", tab.0), "Export CSV…", look)
                    .with_tip("Save the table, in this order, for a spreadsheet")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.export_csv(&query, cx);
                    })),
            );
        let settings = self.analysis_settings();
        let line = settings.size * settings.line_spacing * scale::ROW_LINE;
        let row_height = line + space::S;
        let widths = analysis_widths(self.width_for_table() - 2.0 * CELL_PAD);
        let total: f32 = widths.iter().sum::<f32>() + 2.0 * CELL_PAD;
        let sort = st.analysis_sort;
        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .w(px(total))
            .h(px(look.pt(size::ROW)))
            .pl(px(CELL_PAD))
            .bg(rgba(ch.surface));
        for (column, w) in AnalysisColumn::ALL.iter().zip(&widths) {
            let column = *column;
            let sorted = (sort.column == column).then_some(sort.descending);
            let name = match sorted {
                Some(false) => format!("{}, sorted ascending", column.label()),
                Some(true) => format!("{}, sorted descending", column.label()),
                None => column.label().to_string(),
            };
            let ink = if sorted.is_some() { ch.ink } else { ch.lapis };
            header = header.child(
                gpui_kit::base::Button::new(ElementId::Name(
                    format!("search-sort-{}", column.id()).into(),
                ))
                .accessibility_label(name)
                .w(px(*w))
                .h_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_start()
                .gap(px(look.pt(space::XS)))
                .text_size(px(look.pt(text::LABEL)))
                .text_color(hsla(ink))
                .hover(move |s| s.text_color(hsla(ch.ink)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .focus_visible(move |s| s.border_color(hsla(ch.lapis)))
                .with_tip(format!("Sort by {}", column.label()))
                .child(column.label())
                // The sorted column's chevron: down descending, up ascending.
                .children(sorted.map(|descending| {
                    let icon = if descending {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronUp
                    };
                    icon.element(look.pt(size::ICON_SMALL), hsla(ink))
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.run(
                        cx,
                        "search.sort",
                        json!({ "tab": tab.0, "column": column.id() }),
                    );
                })),
            );
        }
        let order = self.analysis_order(st, order);
        let Some(analysis) = st.analysis.clone() else {
            return Vec::new();
        };
        self.analysis_view = Some(AnalysisView {
            analysis,
            order: Arc::clone(&order),
            widths,
            total,
            row_height,
            line,
            palette,
            look: look.clone(),
        });
        let rows = gpui_kit::uniform_list(
            ("search-analysis-rows", tab.0),
            order.len(),
            cx.processor(|this, range: Range<usize>, window, cx| {
                this.analysis_rows_in(range, window, cx)
            }),
        )
        .track_scroll(&self.analysis_scroll)
        .size_full();
        vec![
            head.into_any_element(),
            // The header stays on top and scrolls sideways with the rows.
            div()
                .id(("search-analysis-x", tab.0))
                .flex_1()
                .min_h(px(0.0))
                .overflow_x_scroll()
                .track_scroll(&self.analysis_x)
                .child(
                    div()
                        .w(px(total))
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(header)
                        .child(
                            div()
                                .id(("search-analysis", tab.0))
                                .role(Role::Table)
                                .aria_label("Analysis")
                                .test_support()
                                .flex_1()
                                .min_h(px(0.0))
                                .bg(hsla(palette.page))
                                .child(rows),
                        ),
                )
                .into_any_element(),
        ]
    }

    /// The Analysis rows' order, kept while the table and its sort are the same (it is
    /// copied from the engine only when one changes).
    fn analysis_order(&mut self, st: &SearchTab, order: &[usize]) -> Arc<Vec<usize>> {
        let key = (
            st.analysis.as_ref().map_or(0, |a| Arc::as_ptr(a) as usize),
            st.analysis_sort,
        );
        match &self.analysis_cache {
            Some((k, o)) if *k == key => Arc::clone(o),
            _ => {
                let o = Arc::new(order.to_vec());
                self.analysis_cache = Some((key, Arc::clone(&o)));
                o
            }
        }
    }

    /// The Analysis rows `range` (in the table's order) the list shows: only those in view are
    /// made, so a long table costs no more than a short one.
    fn analysis_rows_in(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(v) = self.analysis_view.clone() else {
            return Vec::new();
        };
        range
            .filter_map(|k| {
                let i = *v.order.get(k)?;
                let row = v.analysis.rows.get(i)?;
                Some(self.analysis_row(
                    k,
                    row,
                    &v.widths,
                    v.total,
                    v.row_height,
                    v.line,
                    v.palette,
                    &v.look,
                    window,
                    cx,
                ))
            })
            .collect()
    }

    /// One row of the Analysis table: Reference, Bible and Morphology as chrome; the word, its
    /// Lemma and the Context as Resource text, laid out by the workers.
    #[allow(clippy::too_many_arguments)]
    fn analysis_row(
        &mut self,
        k: usize,
        row: &obs_engine::AnalysisRow,
        widths: &[f32; 6],
        total: f32,
        row_height: f32,
        line: f32,
        palette: obs_reading::TonePalette,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.tab;
        let ch = look.chrome;
        let rule = hsla(palette.verse_number).opacity(alpha::TINT);
        let label = format!(
            "{} {} {} {} {}",
            row.reference, row.bible, row.word, row.lemma, row.morphology
        );
        let (r, h) = (row.row, row.hit);
        let chrome_cell = |i: usize, text_: String, ink: Hsla| {
            div()
                .w(px(widths[i]))
                .flex_none()
                .pr(px(space::M))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(look.pt(text::LABEL)))
                .text_color(ink)
                .child(text_)
        };
        let lemma_rtl = is_hebrew(&row.lemma);
        let (excerpt, word) = row.excerpt(5, 8);
        let word_cell = self.table_cell_text(
            &row.word, row.rtl, None, widths[2], line, palette, window, cx,
        );
        let lemma_cell = self.table_cell_text(
            &row.lemma, lemma_rtl, None, widths[3], line, palette, window, cx,
        );
        let context_cell = self.table_cell_text(
            &excerpt,
            row.rtl,
            Some(word),
            widths[5],
            line,
            palette,
            window,
            cx,
        );
        let morph_tip = (!row.morph_codes.is_empty()).then(|| {
            SharedString::from(format!(
                "{}\nMorphology code: {}",
                row.morphology, row.morph_codes
            ))
        });
        // The Morphology cell's tooltip: the whole parsing (a long one is clipped in the cell)
        // and the code as the Bible tags it. An untagged word's empty cell is no node: it
        // would have no name.
        let morphology = chrome_cell(4, row.morphology.clone(), rgba(ch.muted).into())
            .id(("search-analysis-morph", k))
            .when(!row.morphology.is_empty(), |d| {
                d.role(Role::Cell)
                    .aria_label(SharedString::from(row.morphology.clone()))
            })
            .when_some(morph_tip, |d, tip| {
                d.tooltip(move |_, cx| components::tip_view(tip.clone(), cx))
            })
            .test_support();
        gpui_kit::base::Button::new(("search-analysis-row", k))
            .accessibility_label(label)
            .w(px(total))
            .h(px(row_height))
            .flex()
            .flex_row()
            .items_center()
            .pl(px(CELL_PAD))
            .border_b(px(stroke::HAIR))
            .border_color(rule)
            .hover(move |s| s.bg(hsla(palette.hover)))
            .focus_visible(move |s| s.bg(hsla(palette.selection)))
            .child(chrome_cell(0, row.reference.clone(), rgba(ch.ink).into()))
            .child(chrome_cell(1, row.bible.clone(), rgba(ch.muted).into()))
            .child(word_cell)
            .child(lemma_cell)
            .child(morphology)
            .child(context_cell)
            .on_click(cx.listener(move |this, ev: &gpui_kit::ClickEvent, _, cx| {
                let split = crate::workspace::command_held(&ev.modifiers());
                this.with_shell(cx, |s, cx| {
                    s.session_mut().workspace.user_focused(tab);
                    s.run_in(
                        cx,
                        "search.open",
                        &json!({ "tab": tab.0, "row": r, "hit": h, "all": true, "split": split }),
                    );
                });
            }))
            .into_any_element()
    }

    /// Resource text in a table cell, laid out by the workers on one line, clipped to the
    /// cell, with `highlight` marked as the Verse list marks hits (right-to-left text against
    /// the cell's right edge). A faint bar until it is laid out, which asks for the next
    /// frame: the list's rows are made in its prepaint, after this frame's render, and no
    /// input may come to draw the text once it is ready.
    #[allow(clippy::too_many_arguments)]
    fn table_cell_text(
        &mut self,
        text_: &str,
        rtl: bool,
        highlight: Option<Range<usize>>,
        width: f32,
        line: f32,
        palette: obs_reading::TonePalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cell = div()
            .w(px(width))
            .h(px(line))
            .flex_none()
            .pr(px(space::M))
            .overflow_hidden()
            .flex()
            .flex_row()
            .when(rtl, |d| d.justify_end());
        if text_.is_empty() {
            return cell.into_any_element();
        }
        let settings = self.analysis_settings();
        // Laid on one line: wide enough for any cell's text.
        let laid = self
            .list
            .snippets
            .get(text_, ColorRole::Ink, rtl, 2000.0, &settings);
        match laid {
            Some(laid) => {
                let hits: Vec<Range<usize>> = highlight.into_iter().collect();
                cell.child(
                    div()
                        .flex_none()
                        .child(SnippetElement::from_laid(laid, palette, cx).with_hits(&hits)),
                )
                .into_any_element()
            }
            None => {
                window.request_animation_frame();
                #[cfg(feature = "test-support")]
                observed::record_placeholder();
                cell.child(
                    div()
                        .w(px((width - space::M).min(size::LABEL_COLUMN)))
                        .h(px(line))
                        .rounded(px(radius::XS))
                        .bg(hsla(palette.verse_number).opacity(alpha::WASH)),
                )
                .into_any_element()
            }
        }
    }
}

/// A Grid cell's box, colours and count (a Button, or a [`LightButton`] when it has Verses).
fn grid_cell<E: Styled + ParentElement>(
    cell: E,
    (w, h): (f32, f32),
    fill: obs_engine::Rgb,
    ink: obs_engine::Rgb,
    count: usize,
    look: &Look,
) -> E {
    cell.w(px(w))
        .h(px(h))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(look.pt(radius::S)))
        .bg(hsla(fill))
        .text_color(hsla(ink))
        .text_size(px(look.pt(text::LABEL)))
        .border(px(stroke::MEDIUM))
        .border_color(gpui_kit::transparent_black())
        .child(count.to_string())
}

/// A Chart bar's row: its label, the bar `w` points long and its count (a Button, or a
/// [`LightButton`] when it has Verses).
fn chart_bar<E: Styled + ParentElement>(
    row: E,
    label: &str,
    w: f32,
    count: usize,
    look: &Look,
) -> E {
    let ch = look.chrome;
    row.h(px(look.pt(chart::BAR)))
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .rounded(px(look.pt(radius::XS)))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .child(
            div()
                .w(px(look.pt(chart::BAR_LABEL)))
                .flex_none()
                .text_size(px(look.pt(text::LABEL)))
                .text_color(rgba(ch.ink))
                .child(label.to_string()),
        )
        .child(
            div()
                .w(px(look.pt(w)))
                .h(px(look.pt(chart::BAR - 2.0 * chart::BAR_INSET)))
                .flex_none()
                .rounded(px(look.pt(radius::XS)))
                .bg(rgba(ch.lapis)),
        )
        .child(
            div()
                .pl(px(look.pt(space::S)))
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.muted))
                .child(count.to_string()),
        )
}

/// Tests (#394): what the last frame's Grid, Chart and Analysis drew, as egui's tests read its
/// shapes.
#[cfg(feature = "test-support")]
pub mod observed {
    use std::cell::RefCell;

    thread_local! {
        static CELLS: RefCell<Vec<(String, f32)>> = const { RefCell::new(Vec::new()) };
        static BARS: RefCell<Vec<(String, f32)>> = const { RefCell::new(Vec::new()) };
        static PLACEHOLDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    pub(super) fn begin_analysis() {
        PLACEHOLDERS.with(|p| p.set(0));
    }

    pub(super) fn record_placeholder() {
        PLACEHOLDERS.with(|p| p.set(p.get() + 1));
    }

    /// How many Analysis cells the last Analysis drew as a placeholder bar (their Resource
    /// text still being laid out).
    pub fn analysis_placeholders() -> usize {
        PLACEHOLDERS.with(std::cell::Cell::get)
    }

    pub(super) fn begin_grid() {
        CELLS.with(|c| c.borrow_mut().clear());
    }

    pub(super) fn record_cell(label: &str, heat: f32) {
        CELLS.with(|c| c.borrow_mut().push((label.to_string(), heat)));
    }

    pub(super) fn begin_bars() {
        BARS.with(|c| c.borrow_mut().clear());
    }

    pub(super) fn record_bar(label: &str, width: f32) {
        BARS.with(|c| c.borrow_mut().push((label.to_string(), width)));
    }

    /// The Grid's cells the last Grid drew: each one's name ("John in KJV: 4") and heat.
    pub fn cells() -> Vec<(String, f32)> {
        CELLS.with(|c| c.borrow().clone())
    }

    /// The Chart's bars the last Chart drew: each one's label and the bar's width in points.
    pub fn bars() -> Vec<(String, f32)> {
        BARS.with(|c| c.borrow().clone())
    }
}
