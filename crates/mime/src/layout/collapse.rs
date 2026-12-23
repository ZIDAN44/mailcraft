//! A table whose borders collapse (`border-collapse: collapse`): two cells side by side, or one
//! over the other, share the line between them, as a browser draws it. Each cell kept its own,
//! and the line between two was twice as thick as the table's others.

use std::collections::HashMap;

use super::{Cell, Line};

const TOP: usize = 0;
const RIGHT: usize = 1;
const BOTTOM: usize = 2;
const LEFT: usize = 3;

/// A cell's lines: top, right, bottom, left.
type Lines = [Option<Line>; 4];

/// Leave one line where two cells meet ([`shared_lines`]).
pub(super) fn share_lines(rows: &mut [Vec<Cell>]) {
    let shared = shared_lines(rows);
    for (row, lines) in rows.iter_mut().zip(shared) {
        for (cell, lines) in row.iter_mut().zip(lines) {
            cell.borders = lines;
        }
    }
}

/// Where a cell is: the columns and the rows it covers, each from its first to past its last.
#[derive(Clone, Copy)]
struct Place {
    columns: (usize, usize),
    rows: (usize, usize),
}

/// Each cell's lines with one left where two cells meet: the wider, or the one above or to the
/// left when they're as wide. A side with no line of its own keeps its neighbour's. Cells over
/// several columns or rows meet all those beside them.
pub(super) fn shared_lines(rows: &[Vec<Cell>]) -> Vec<Vec<Lines>> {
    let mut lines: Vec<Lines> = rows.iter().flatten().map(|c| c.borders).collect();
    let starts = super::row_spans::places(rows);
    let mut places: Vec<Place> = Vec::with_capacity(lines.len());
    for (r, (row, starts)) in rows.iter().zip(&starts).enumerate() {
        for (c, at) in row.iter().zip(starts) {
            places.push(Place {
                columns: (*at, at.saturating_add(usize::from(c.span.max(1)))),
                rows: (r, r.saturating_add(usize::from(c.rows.max(1)))),
            });
        }
    }
    meet(&mut lines, &places, (RIGHT, LEFT), |p| p.columns, |p| p.rows);
    meet(&mut lines, &places, (BOTTOM, TOP), |p| p.rows, |p| p.columns);
    let mut lines = lines.into_iter();
    rows.iter().map(|row| lines.by_ref().take(row.len()).collect()).collect()
}

/// Leave one line where cells meet along one side: `sides` that of the first (above, or to the
/// left) and that of the second; `across` what a cell covers from one to the other, `along` what
/// it covers along the line between them.
fn meet(
    lines: &mut [Lines],
    places: &[Place],
    sides: (usize, usize),
    across: impl Fn(&Place) -> (usize, usize),
    along: impl Fn(&Place) -> (usize, usize),
) {
    let line = |lines: &[Lines], cell: usize, side: usize| lines.get(cell).and_then(|l| l.get(side)).copied().flatten();
    let clear = |lines: &mut [Lines], cell: usize, side: usize| {
        if let Some(l) = lines.get_mut(cell).and_then(|l| l.get_mut(side)) {
            *l = None;
        }
    };
    // The cells that end at each line, in their order along it.
    let mut ending: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, p) in places.iter().enumerate() {
        ending.entry(across(p).1).or_default().push(i);
    }
    let of = |i: &usize| places.get(*i).map_or((0, 0), &along);
    for cells in ending.values_mut() {
        cells.sort_by_key(|i| of(i).0);
    }
    for (second, p) in places.iter().enumerate() {
        let Some(own) = line(lines, second, sides.1) else { continue };
        let (from, to) = along(p);
        let Some(before) = ending.get(&across(p).0) else { continue };
        let first = before.partition_point(|i| of(i).1 <= from);
        let firsts: Vec<usize> = before.iter().skip(first).take_while(|i| of(i).0 < to).copied().collect();
        let (Some(a), Some(b)) = (firsts.first(), firsts.last()) else { continue };
        let covered = of(a).0 <= from && of(b).1 >= to;
        if covered && firsts.iter().all(|i| line(lines, *i, sides.0).is_some_and(|l| l.width >= own.width)) {
            // Theirs along all of it: its own goes.
            clear(lines, second, sides.1);
        } else if firsts.iter().all(|i| line(lines, *i, sides.0).is_none_or(|l| l.width < own.width) && of(i).0 >= from && of(i).1 <= to) {
            // Its own is the wider, and along all of theirs: theirs go.
            for i in firsts {
                clear(lines, i, sides.0);
            }
        }
    }
}
