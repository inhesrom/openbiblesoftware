//! The Note margin (#210): where a reading pane in Margin mode (Note display) sets its text
//! column and the column of Note cards beside it, and where each card goes
//! ([`obs_reading::note_margin`]).

pub use obs_reading::note_margin::*;

#[cfg(test)]
use obs_layout::ColumnWidth;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_margin_follows_the_reading_column_and_sits_where_lines_end() {
        // Medium (38 em of 20 pt = 760) in a wide pane: the margin is 40% of it.
        let s = split(1600.0, 20.0, ColumnWidth::Medium, false).unwrap();
        assert_eq!((s.measure, s.margin), (760.0, 304.0));
        assert!(s.margin_left >= s.text_left + s.measure + GUTTER - 0.01);
        // Centred together.
        let right = 1600.0 - (s.margin_left + s.margin);
        assert!((right - s.text_left).abs() <= 1.0, "{s:?}");
        // A Narrow column gets a narrower margin.
        let n = split(1600.0, 16.0, ColumnWidth::Narrow, false).unwrap();
        assert_eq!(n.measure, 16.0 * 30.0);
        assert!((n.margin - 16.0 * 30.0 * 0.4).abs() < 0.01, "{n:?}");
        // Full width: the text takes what the widest margin leaves.
        let f = split(1200.0, 20.0, ColumnWidth::Full, false).unwrap();
        assert_eq!(f.margin, CARD_MAX);
        assert_eq!(f.measure, 1200.0 - GUTTER - CARD_MAX);
        // Right to left: the margin is on the left.
        let r = split(1600.0, 20.0, ColumnWidth::Medium, true).unwrap();
        assert!(
            r.margin_left + r.margin + GUTTER <= r.text_left + 0.01,
            "{r:?}"
        );
    }

    #[test]
    fn a_narrow_pane_shrinks_the_margin_then_has_none() {
        // 600 points: the text keeps 16 em, the margin gets the rest.
        let s = split(600.0, 20.0, ColumnWidth::Medium, false).unwrap();
        assert_eq!(s.measure, 320.0);
        assert_eq!(s.margin, 600.0 - GUTTER - 320.0);
        // Too narrow for the smallest card beside 16 em of text.
        assert_eq!(
            split(
                320.0 + GUTTER + CARD_MIN - 2.0,
                20.0,
                ColumnWidth::Medium,
                false
            ),
            None
        );
        assert!(split(320.0 + GUTTER + CARD_MIN, 20.0, ColumnWidth::Medium, false).is_some());
    }

    #[test]
    fn overlapping_cards_stack_in_text_order_and_others_stay_put() {
        let tops = stack(&[0.0, 10.0, 200.0, 205.0], &[50.0, 50.0, 30.0, 30.0]);
        assert_eq!(tops, vec![0.0, 56.0, 200.0, 236.0]);
        // Pushed far enough, a card pushes the next one too.
        let tops = stack(&[0.0, 10.0, 60.0], &[100.0, 20.0, 20.0]);
        assert_eq!(tops, vec![0.0, 106.0, 132.0]);
    }

    #[test]
    fn cards_running_past_the_pane_move_up_into_it_but_not_past_its_top() {
        // In the pane: unchanged.
        let tops = [0.0, 56.0, 600.0];
        assert_eq!(fit(&tops, &[50.0, 50.0, 300.0], 0.0, 1000.0), tops);
        // The last card would end at 1100: it ends at 1000, and pushes the one above it up.
        let tops = [0.0, 700.0, 756.0];
        assert_eq!(
            fit(&tops, &[50.0, 50.0, 344.0], 0.0, 1000.0),
            vec![0.0, 600.0, 656.0]
        );
        // Taller together than the pane: from its top down, the rest past its foot.
        let tops = [0.0, 56.0, 112.0];
        assert_eq!(
            fit(&tops, &[50.0, 50.0, 2000.0], 0.0, 1000.0),
            vec![0.0, 56.0, 112.0]
        );
        // A card already above the pane's top (its marker scrolled up) stays where it is.
        let tops = [-40.0, 900.0];
        assert_eq!(fit(&tops, &[50.0, 200.0], 0.0, 1000.0), vec![-40.0, 800.0]);
    }
}
