//! Find in Resource (#175): a Tab's Find bar finds every match of what is typed in the whole
//! Resource (or every row of a Text Comparison) on a worker ([`obs_reading::find`]), and the
//! pane draws them as an overlay over the laid-out clusters, so they follow scrolling, text
//! size and width exactly like the selection does.

pub(crate) use obs_reading::find::found_rects;
pub use obs_reading::find::{FindMatch, FindStatus, Found};

#[cfg(test)]
use obs_reading::find::FindSource;
#[cfg(test)]
use obs_search::{FindOptions, Finder};
#[cfg(test)]
use std::sync::atomic::AtomicBool;

/// One Tab's Find bar, with where egui drew its arrows.
pub(crate) type FindBar = obs_reading::find::FindBar<egui::Rect>;

/// Find in a Text Comparison's rows, then show the current match
/// ([`obs_reading::find::FindBar::update_comparison`]). True when the view moved.
pub(crate) fn update_comparison(
    bar: &mut FindBar,
    view: &mut crate::compare_view::ComparisonView,
    ctx: &egui::Context,
) -> bool {
    bar.update_comparison(
        view.generation(),
        || view.find_rows(),
        view.top_block(),
        &crate::repaint(ctx),
    )
    .is_some_and(|block| view.reveal_match(block))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_superseded_comparison_search_stops_at_the_next_row() {
        let finder = Finder::new("love", FindOptions::default()).unwrap();
        let rows = FindSource::Rows(vec![
            (0, 0, "God so loved the world".into()),
            (0, 1, "love is patient".into()),
        ]);
        assert_eq!(rows.find(&finder, &AtomicBool::new(false)).len(), 2);
        assert!(rows.find(&finder, &AtomicBool::new(true)).is_empty());
    }
}
