//! The egui runner of the benchmark behind `cargo xtask bench` (#19): the reading scenarios,
//! their configuration and reports are [`obs_reading::bench`]; the Shell-driven feature
//! scenarios of [`tools`] (Atlas, Search Grid and Chart, Exegetical and Topic Guides, Get
//! Resources, Text size, the Command box's Search preview) drive the egui Shell, each with
//! its own settle-frame count.

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use obs_reading::bench::library;
#[cfg(not(target_arch = "wasm32"))]
pub mod scale;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod search_preview;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod text_size;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod tools;
#[cfg(not(target_arch = "wasm32"))]
pub mod windowed;

use std::sync::Arc;

use crate::doc::ReadingDoc;
#[cfg(not(target_arch = "wasm32"))]
use obs_scripture::Book;

pub use obs_reading::bench::{
    BenchConfig, BenchReport, SHELL_SCENARIOS, ScenarioReport, synthetic_bible,
};
#[cfg(test)]
pub(crate) use obs_reading::bench::{FIND_SPARSE, synthetic_hebrew_bible};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use obs_reading::bench::{SETTLE_LIMIT, Samples, percentile, synthetic_bible_resource};

/// Two whole Bibles for desktop text-size benchmarks, one with Strong's numbers.
#[cfg(not(target_arch = "wasm32"))]
pub fn text_size_bench_bibles() -> Result<[obs_model::Resource; 2], String> {
    text_size::whole_bibles()
}

/// Two whole Bibles and a whole-Bible Commentary for the desktop text-size benchmark.
#[cfg(not(target_arch = "wasm32"))]
pub fn text_size_bench_resources() -> Result<[obs_model::Resource; 3], String> {
    let [a, b] = text_size::whole_bibles()?;
    let commentary = tools::built(scale::commentary("bench-commentary", 3), "Commentary")?;
    Ok([a, b, commentary])
}

/// Shared Command box Search preview workload for both desktop UI benchmarks.
#[cfg(not(target_arch = "wasm32"))]
pub fn search_preview_fixture() -> Result<([obs_model::Resource; 2], [&'static str; 4]), String> {
    Ok((text_size::whole_bibles()?, search_preview::QUERIES))
}

/// The Atlas workload for both desktop UI benches: the shared Torah and the place index, and
/// the chapter naming 120 places.
#[cfg(not(target_arch = "wasm32"))]
pub fn atlas_bench_resources() -> Option<([obs_model::Resource; 2], u16)> {
    Some((
        [synthetic_bible_resource()?, library::places()?],
        library::BUSY_CHAPTER,
    ))
}

/// Three whole Bibles with hits in every book, for the desktop Grid and Chart benches.
#[cfg(not(target_arch = "wasm32"))]
pub fn search_view_bench_resources() -> Result<Vec<obs_model::Resource>, String> {
    [("bench-a", "BA"), ("bench-b", "BB"), ("bench-c", "BC")]
        .into_iter()
        .zip(1u64..)
        .map(|((id, abbreviation), seed)| {
            library::english_bible(id, abbreviation, &Book::ALL, 6..18, false, seed)
                .ok_or_else(|| format!("building benchmark Bible {id} failed"))
        })
        .collect()
}

/// Hebrew Torah fixture resources and the (book, chapter, word count) workload.
#[cfg(not(target_arch = "wasm32"))]
pub type ExegeticalFixture = ([obs_model::Resource; 3], [(Book, u16, usize); 4]);

/// The Exegetical Guide workload for both desktop UI benches: the shared Torah, a Hebrew Bible
/// and a Lexicon, and each chapter moved to with its Word by word count.
#[cfg(not(target_arch = "wasm32"))]
pub fn exegetical_bench_resources() -> Option<ExegeticalFixture> {
    let hebrew = library::hebrew_bible()?;
    let chapters = [
        (Book::Numbers, 7),
        (Book::Exodus, 20),
        (Book::Genesis, 1),
        (Book::Deuteronomy, 28),
    ]
    .map(|(book, chapter)| (book, chapter, library::tagged_words(&hebrew, book, chapter)));
    Some((
        [synthetic_bible_resource()?, hebrew, library::lexicon()?],
        chapters,
    ))
}

/// Topic Guide workload: two topical indexes, one dictionary, and the shared Torah.
#[cfg(not(target_arch = "wasm32"))]
pub fn topic_bench_resources() -> Option<[obs_model::Resource; 4]> {
    Some([
        synthetic_bible_resource()?,
        library::topical_index("nave")?,
        library::topical_index("torrey")?,
        library::dictionary()?,
    ])
}

/// Shared (title, number of subtopics, passages per subtopic) benchmark inputs.
#[cfg(not(target_arch = "wasm32"))]
pub const TOPIC_BENCH_TOPICS: [(&str, usize, usize); 2] = library::LONG_TOPICS;

/// The same synthetic SWORD catalog for both desktop Get Resources benchmarks.
#[cfg(not(target_arch = "wasm32"))]
pub fn get_resources_bench_catalog(fetched_at: u64) -> obs_engine::get_bibles::ResourceCatalog {
    library::catalog(fetched_at)
}

/// Run the benchmark on a document: the reading scenarios ([`obs_reading::bench::run`]), then
/// the Shell-driven ones of [`tools`].
pub fn run(doc: Arc<ReadingDoc>, cfg: BenchConfig) -> BenchReport {
    obs_reading::bench::run(doc, cfg, shell_scenarios)
}

#[cfg(not(target_arch = "wasm32"))]
fn shell_scenarios(cfg: &BenchConfig) -> obs_reading::bench::ShellReports {
    tools::run(cfg)
}

#[cfg(target_arch = "wasm32")]
fn shell_scenarios(_: &BenchConfig) -> obs_reading::bench::ShellReports {
    (
        Vec::new(),
        vec!["the Shell scenarios write a library to disk".into()],
    )
}
