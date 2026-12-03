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

pub use obs_reading::bench::{
    BenchConfig, BenchReport, SHELL_SCENARIOS, ScenarioReport, synthetic_bible,
};
#[cfg(test)]
pub(crate) use obs_reading::bench::{FIND_SPARSE, synthetic_hebrew_bible};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use obs_reading::bench::{SETTLE_LIMIT, Samples, percentile, synthetic_bible_resource};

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
