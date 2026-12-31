//! Which characters of a message's text stand for one of its tables (the engine's
//! `session/writing/tables.rs`), kept in their styles ([`Style::table`]): they move with the text
//! through every change and Undo, so a table is never taken for a line that reads as it does.

use std::ops::Range;

use super::*;

impl Styles {
    /// Characters `range` stand for table `n` (`None`: for themselves).
    pub fn mark_table(&mut self, text: &str, range: Range<usize>, n: Option<u16>) {
        self.fit(text);
        let end = range.end.min(self.chars.len());
        let mut changed: Vec<Option<u16>> = vec![None; self.palette.len()];
        for i in range.start.min(end)..end {
            let old = self.chars.get(i).copied().unwrap_or(0);
            let id = match changed.get(usize::from(old)).copied().flatten() {
                Some(id) => id,
                None => {
                    let next = Style { table: n, ..self.style(i) };
                    let id = self.intern(next);
                    if let Some(slot) = changed.get_mut(usize::from(old)) {
                        *slot = Some(id);
                    }
                    id
                }
            };
            if let Some(c) = self.chars.get_mut(i) {
                *c = id;
            }
        }
    }

    /// Each run of characters that stand for a table, and which, in order.
    pub fn table_runs(&self) -> Vec<(u16, Range<usize>)> {
        let of: Vec<Option<u16>> = self.palette.iter().map(|s| s.table).collect();
        if of.iter().all(Option::is_none) {
            return Vec::new();
        }
        let mut out: Vec<(u16, Range<usize>)> = Vec::new();
        for (i, c) in self.chars.iter().enumerate() {
            let Some(n) = of.get(usize::from(*c)).copied().flatten() else { continue };
            match out.last_mut() {
                Some((last, r)) if *last == n && r.end == i => r.end = i + 1,
                _ => out.push((n, i..i + 1)),
            }
        }
        out
    }

    /// The tables are numbered as `now` has them (`None`: one there is no more).
    pub fn renumber_tables(&mut self, now: impl Fn(u16) -> Option<u16>) {
        for s in &mut self.palette {
            s.table = s.table.and_then(&now);
        }
    }
}
