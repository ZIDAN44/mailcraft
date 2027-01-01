//! Which characters of a message's text stand for one of its tables (the engine's
//! `session/writing/tables.rs`) or are its signature (`session/writing/signatures.rs`), kept in
//! their styles ([`Style::table`], [`Style::signed`]): they move with the text through every change
//! and Undo, so neither is ever taken for words that read as it does.

use std::ops::Range;

use super::*;

impl Styles {
    /// Characters `range` stand for table `n` (`None`: for themselves).
    pub fn mark_table(&mut self, text: &str, range: Range<usize>, n: Option<u16>) {
        self.mark(text, range, |s| s.table = n);
    }

    /// Characters `range` are the signature, and no others.
    pub fn mark_signature(&mut self, text: &str, range: Range<usize>) {
        self.forget_signature();
        self.mark(text, range, |s| s.signed = true);
    }

    /// No characters are the signature any more.
    pub fn forget_signature(&mut self) {
        self.palette.iter_mut().for_each(|s| s.signed = false);
    }

    /// The characters that are the signature, from the first to the last, and whether all between
    /// them are too (one typed in it isn't). `None` without any.
    pub fn signature_run(&self) -> Option<(Range<usize>, bool)> {
        let of: Vec<bool> = self.palette.iter().map(|s| s.signed).collect();
        if !of.contains(&true) {
            return None;
        }
        let signed = |c: &u16| of.get(usize::from(*c)).copied().unwrap_or(false);
        let run = self.chars.iter().position(signed)?..self.chars.iter().rposition(signed)? + 1;
        let whole = self.chars.get(run.clone())?.iter().all(signed);
        Some((run, whole))
    }

    /// Characters `range` are replaced: a signature all among them is gone, whatever comes in its
    /// place reads like.
    pub fn replaces_signature(&mut self, range: &Range<usize>) {
        if self.signature_run().is_some_and(|(r, _)| range.start <= r.start && r.end <= range.end) {
            self.forget_signature();
        }
    }

    /// The styles of characters `range` changed by `f`.
    fn mark(&mut self, text: &str, range: Range<usize>, f: impl Fn(&mut Style)) {
        self.fit(text);
        let end = range.end.min(self.chars.len());
        let mut changed: Vec<Option<u16>> = vec![None; self.palette.len()];
        for i in range.start.min(end)..end {
            let old = self.chars.get(i).copied().unwrap_or(0);
            let id = match changed.get(usize::from(old)).copied().flatten() {
                Some(id) => id,
                None => {
                    let mut next = self.style(i);
                    f(&mut next);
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
