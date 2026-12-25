//! The grid of a table whose cells span rows (HTML's `rowspan`), as a browser lays it out (HTML's
//! table model, §4.9.12.1): a cell stands in the first column of its row that no cell spanning
//! down from a row above is in, and the rows it spans are as tall as it needs. Shared by the
//! reading pane, printing and what's copied.

/// Columns past which a cell is taken to stand in the last.
const MOST_COLUMNS: usize = 10_000;

/// The column each cell of `rows` starts in, row by row, by how many columns (`span`) and rows
/// (`down`) each spans (none is one).
pub fn places<C>(rows: &[Vec<C>], span: impl Fn(&C) -> usize, down: impl Fn(&C) -> usize) -> Vec<Vec<usize>> {
    // The first row each column is free in again, for those a cell above spans into.
    let mut taken: Vec<usize> = Vec::new();
    let mut out = Vec::with_capacity(rows.len());
    for (r, row) in rows.iter().enumerate() {
        let mut at = 0usize;
        let mut starts = Vec::with_capacity(row.len());
        for c in row {
            while taken.get(at).is_some_and(|free| *free > r) {
                at += 1;
            }
            starts.push(at);
            let to = at.saturating_add(span(c).max(1)).min(MOST_COLUMNS);
            let rows = down(c).max(1);
            if rows > 1 {
                if taken.len() < to {
                    taken.resize(to, 0);
                }
                for free in taken.get_mut(at..to).into_iter().flatten() {
                    *free = (*free).max(r.saturating_add(rows));
                }
            }
            at = to;
        }
        out.push(starts);
    }
    out
}

/// How tall the `count` rows from `row` are together, with the room between them.
pub fn height(heights: &[f32], row: usize, count: usize, gap: f32) -> f32 {
    let spanned = heights.get(row..row.saturating_add(count).min(heights.len())).unwrap_or_default();
    spanned.iter().sum::<f32>() + gap * spanned.len().saturating_sub(1) as f32
}

/// Each row's height, from how tall each of its cells is and how many rows it spans: as tall as
/// its tallest cell of one row; then the rows a cell spans grow to hold it, each by its share of
/// their height, as a browser grows them.
pub fn heights(needs: &[Vec<(f32, usize)>], gap: f32) -> Vec<f32> {
    let mut out: Vec<f32> = needs.iter().map(|row| row.iter().filter(|(_, span)| *span <= 1).map(|(h, _)| *h).fold(0.0f32, f32::max)).collect();
    let mut spanning: Vec<(usize, usize, f32)> =
        needs.iter().enumerate().flat_map(|(r, row)| row.iter().filter(|(_, s)| *s > 1).map(move |(h, s)| (*s, r, *h))).collect();
    // Those over fewer rows first: what they add counts for the longer ones.
    spanning.sort_by_key(|(span, row, _)| (*span, *row));
    for (span, row, need) in spanning {
        let more = need - height(&out, row, span, gap);
        if more <= 0.0 {
            continue;
        }
        let Some(rows) = out.get_mut(row..).map(|h| h.iter_mut().take(span)) else { continue };
        let rows: Vec<&mut f32> = rows.collect();
        let (all, count) = (rows.iter().map(|h| **h).sum::<f32>(), rows.len().max(1) as f32);
        for h in rows {
            *h += if all > 0.0 { more * *h / all } else { more / count };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (columns, rows) each cell spans.
    fn at(rows: &[Vec<(usize, usize)>]) -> Vec<Vec<usize>> {
        places(rows, |c| c.0, |c| c.1)
    }

    #[test]
    fn a_cell_stands_in_the_first_free_column() {
        // A month beside its weeks, then the next month.
        assert_eq!(
            at(&[vec![(1, 1), (1, 1)], vec![(1, 2), (1, 1)], vec![(1, 1)], vec![(1, 1), (1, 1)]]),
            [vec![0, 1], vec![0, 1], vec![1], vec![0, 1]]
        );
        // Spans that start in different rows and overlap (a timetable), and one over two columns.
        assert_eq!(
            at(&[vec![(1, 1), (1, 2), (1, 1)], vec![(1, 2), (1, 2)], vec![(1, 1)], vec![(3, 1)]]),
            [vec![0, 1, 2], vec![0, 2], vec![1], vec![0]]
        );
        // Spans as large as can be said.
        assert_eq!(at(&[vec![(usize::MAX, usize::MAX), (1, 1)], vec![(1, 1)]]), [vec![0, 10_000], vec![10_000]]);
    }

    #[test]
    fn rows_grow_to_hold_a_cell_that_spans_them() {
        // Two rows of 20 with 3 between hold 43; a cell of 63 makes each 10 taller.
        assert_eq!(heights(&[vec![(63.0, 2), (20.0, 1)], vec![(20.0, 1)]], 3.0), [30.0, 30.0]);
        assert_eq!(heights(&[vec![(30.0, 2), (20.0, 1)], vec![(20.0, 1)]], 3.0), [20.0, 20.0], "it fits");
        assert_eq!(heights(&[vec![(43.0, 2)], vec![]], 3.0), [20.0, 20.0], "nothing beside it");
        assert_eq!(height(&[10.0, 20.0, 30.0], 1, 9, 2.0), 52.0);
    }
}
