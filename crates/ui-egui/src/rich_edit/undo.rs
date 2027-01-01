//! Undo and Redo in the message editor: the text and its look as they were. The newest step is
//! kept whole, each older one as what differs from the step after it (each step was a whole
//! copy: a 300 KB message took some 180 MB at 200 steps), and the oldest go when the steps take
//! more room than [`UNDO_BYTES`].

use std::collections::VecDeque;

use super::*;

/// Most undo steps kept.
pub(super) const UNDO_MAX: usize = 200;
/// Most room the steps take (bytes; the newest is kept whatever its size).
pub(super) const UNDO_BYTES: usize = 32 << 20;

/// The text and its look as they were, the original quoted under it (shared, not copied), and
/// where the cursor was.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Snap {
    pub text: String,
    pub styles: Styles,
    pub quote: Option<Arc<Quote>>,
    /// Its tables (shared with the steps they're the same in).
    pub tables: Tables,
    pub cursor: usize,
    /// When it was taken, among all the steps of all the text boxes ([`next_step`]).
    pub made: u64,
}

/// A message as it was before something other than its editor changed it.
pub(crate) struct Now(Snap);

/// A message's tables, as a step keeps them.
pub(super) type Tables = Arc<Vec<mailcraft_engine::mime::PastedTable>>;

fn tables_bytes(t: &Tables) -> usize {
    t.iter().map(|t| t.code.len() + t.text.len()).sum()
}

/// The next step's place in the order steps are taken in, in every text box.
pub(super) fn next_step() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Snap {
    pub(super) fn of(c: &Compose, cursor: usize) -> Snap {
        Snap { text: c.body.clone(), styles: c.styles.clone(), quote: c.quote.clone(), tables: Arc::new(c.tables.clone()), cursor, made: 0 }
    }

    fn bytes(&self) -> usize {
        self.text.len()
            + std::mem::size_of_val(self.styles.chars.as_slice())
            + palette_bytes(&self.styles.palette)
            + std::mem::size_of_val(self.styles.paras.as_slice())
            + tables_bytes(&self.tables)
    }
}

/// Steps to go back (or forward) to, the newest last.
#[derive(Default)]
pub(super) struct History {
    steps: VecDeque<Kept>,
    bytes: usize,
}

/// A step: whole (the newest), or what differs in it from the step after it.
enum Kept {
    Whole(Snap),
    Diff(Diff),
}

impl Kept {
    fn bytes(&self) -> usize {
        match self {
            Kept::Whole(s) => s.bytes(),
            Kept::Diff(d) => d.bytes(),
        }
    }
}

impl History {
    pub(super) fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// When the newest step was taken ([`Snap::made`]).
    pub(super) fn newest(&self) -> Option<u64> {
        match self.steps.back()? {
            Kept::Whole(s) => Some(s.made),
            Kept::Diff(d) => Some(d.made),
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.steps.len()
    }

    /// The room the steps take (bytes).
    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(super) fn clear(&mut self) {
        self.steps.clear();
        self.bytes = 0;
    }

    /// Keep `s` as the newest step; the one that was is kept as what differs from it. The
    /// oldest go past [`UNDO_MAX`] steps or [`UNDO_BYTES`].
    pub(super) fn push(&mut self, mut s: Snap) {
        if let Some(top) = self.steps.pop_back() {
            if let Kept::Whole(top) = &top
                && top.tables == s.tables
            {
                s.tables = top.tables.clone();
            }
            self.bytes = self.bytes.saturating_sub(top.bytes());
            let kept = match top {
                Kept::Whole(top) => Kept::Diff(Diff::between(&s, &top)),
                diff => diff,
            };
            self.bytes = self.bytes.saturating_add(kept.bytes());
            self.steps.push_back(kept);
        }
        self.bytes = self.bytes.saturating_add(s.bytes());
        self.steps.push_back(Kept::Whole(s));
        while self.steps.len() > UNDO_MAX || (self.bytes > UNDO_BYTES && self.steps.len() > 1) {
            if let Some(old) = self.steps.pop_front() {
                self.bytes = self.bytes.saturating_sub(old.bytes());
            }
        }
    }

    /// The newest step, taken off; the one before it is whole again.
    pub(super) fn pop(&mut self) -> Option<Snap> {
        let Some(Kept::Whole(top)) = self.steps.pop_back() else {
            // (Never so: the newest is kept whole.)
            self.clear();
            return None;
        };
        self.bytes = self.bytes.saturating_sub(top.bytes());
        if let Some(Kept::Diff(d)) = self.steps.pop_back() {
            self.bytes = self.bytes.saturating_sub(d.bytes());
            match d.apply(&top) {
                Some(before) => {
                    self.bytes = self.bytes.saturating_add(before.bytes());
                    self.steps.push_back(Kept::Whole(before));
                }
                // (Never so: a step's difference is from the one after it.) What's older is
                // forgotten rather than put back wrong.
                None => self.clear(),
            }
        }
        Some(top)
    }
}

/// What differs in a step from the step after it: in each part, what's put in place of a run of
/// the newer step's.
struct Diff {
    text: Splice<String>,
    chars: Splice<Vec<u16>>,
    palette: Splice<Vec<Style>>,
    paras: Splice<Vec<rich::Para>>,
    quote: Option<Arc<Quote>>,
    tables: Tables,
    /// The room its tables take, when they aren't the ones of the step after it.
    tables_bytes: usize,
    cursor: usize,
    made: u64,
}

impl Diff {
    /// `old` as what differs in it from `new`.
    fn between(new: &Snap, old: &Snap) -> Diff {
        Diff {
            text: Splice::text(&new.text, &old.text),
            chars: Splice::list(&new.styles.chars, &old.styles.chars),
            palette: Splice::list(&new.styles.palette, &old.styles.palette),
            paras: Splice::list(&new.styles.paras, &old.styles.paras),
            quote: old.quote.clone(),
            tables: old.tables.clone(),
            tables_bytes: if Arc::ptr_eq(&new.tables, &old.tables) { 0 } else { tables_bytes(&old.tables) },
            cursor: old.cursor,
            made: old.made,
        }
    }

    /// The step this was, from the one after it (`None` if it isn't that one's).
    fn apply(&self, new: &Snap) -> Option<Snap> {
        let text = self.text.onto_text(&new.text)?;
        let chars = self.chars.onto_list(&new.styles.chars)?;
        let palette = self.palette.onto_list(&new.styles.palette)?;
        let paras = self.paras.onto_list(&new.styles.paras)?;
        Some(Snap {
            text,
            styles: Styles { chars, palette, paras },
            quote: self.quote.clone(),
            tables: self.tables.clone(),
            cursor: self.cursor,
            made: self.made,
        })
    }

    fn bytes(&self) -> usize {
        self.text.with.len()
            + std::mem::size_of_val(self.chars.with.as_slice())
            + palette_bytes(&self.palette.with)
            + std::mem::size_of_val(self.paras.with.as_slice())
            + self.tables_bytes
    }
}

/// `with` in place of `at..at + len` of a newer one.
struct Splice<W> {
    at: usize,
    len: usize,
    with: W,
}

/// How long the same start and end of `a` and `b` are, not overlapping (compared a block at a
/// time first: a step is taken on every pause in typing, and a long message's text compared one
/// letter at a time took a millisecond).
fn same_ends<T: PartialEq>(a: &[T], b: &[T]) -> (usize, usize) {
    const BLOCK: usize = 256;
    let (la, lb) = (a.len(), b.len());
    let shorter = la.min(lb);
    let mut prefix = 0;
    while prefix + BLOCK <= shorter && a.get(prefix..prefix + BLOCK) == b.get(prefix..prefix + BLOCK) {
        prefix += BLOCK;
    }
    prefix += a.iter().skip(prefix).zip(b.iter().skip(prefix)).take_while(|(x, y)| x == y).count();
    let room = shorter - prefix;
    let mut suffix = 0;
    while suffix + BLOCK <= room && a.get(la - suffix - BLOCK..la - suffix) == b.get(lb - suffix - BLOCK..lb - suffix) {
        suffix += BLOCK;
    }
    suffix += a.iter().rev().skip(suffix).zip(b.iter().rev().skip(suffix)).take(room - suffix).take_while(|(x, y)| x == y).count();
    (prefix, suffix)
}

impl<T: Clone + PartialEq> Splice<Vec<T>> {
    /// `old` as what's put in place of the run that differs in `new`.
    fn list(new: &[T], old: &[T]) -> Self {
        let (prefix, suffix) = same_ends(new, old);
        let with = old.get(prefix..old.len().saturating_sub(suffix)).unwrap_or_default().to_vec();
        Splice { at: prefix, len: new.len().saturating_sub(suffix).saturating_sub(prefix), with }
    }

    /// The older list, from `new`.
    fn onto_list(&self, new: &[T]) -> Option<Vec<T>> {
        let (head, tail) = (new.get(..self.at)?, new.get(self.at.checked_add(self.len)?..)?);
        let mut out = Vec::with_capacity(head.len() + self.with.len() + tail.len());
        out.extend_from_slice(head);
        out.extend_from_slice(&self.with);
        out.extend_from_slice(tail);
        Some(out)
    }
}

impl Splice<String> {
    /// As [`Splice::list`] on the texts' bytes, the run starting and ending between characters.
    fn text(new: &str, old: &str) -> Self {
        let (mut prefix, mut suffix) = same_ends(new.as_bytes(), old.as_bytes());
        while !(new.is_char_boundary(prefix) && old.is_char_boundary(prefix)) {
            prefix = prefix.saturating_sub(1);
        }
        let ends = |suffix: usize| (new.len().saturating_sub(suffix), old.len().saturating_sub(suffix));
        while suffix > 0 && !(new.is_char_boundary(ends(suffix).0) && old.is_char_boundary(ends(suffix).1)) {
            suffix -= 1;
        }
        let (new_end, old_end) = ends(suffix);
        let with = old.get(prefix..old_end.max(prefix)).unwrap_or_default().to_string();
        Splice { at: prefix, len: new_end.saturating_sub(prefix), with }
    }

    /// The older text, from `new`.
    fn onto_text(&self, new: &str) -> Option<String> {
        let (head, tail) = (new.get(..self.at)?, new.get(self.at.checked_add(self.len)?..)?);
        let mut out = String::with_capacity(head.len() + self.with.len() + tail.len());
        out.push_str(head);
        out.push_str(&self.with);
        out.push_str(tail);
        Some(out)
    }
}

/// The room a palette takes (bytes): its looks, and the names in them.
fn palette_bytes(p: &[Style]) -> usize {
    let names = |s: &Style| [&s.font, &s.link, &s.picture].iter().map(|x| x.as_ref().map_or(0, String::len)).sum::<usize>();
    std::mem::size_of_val(p) + p.iter().map(names).sum::<usize>()
}

/// The box's newest steps, by when each was taken among all the boxes' ([`Snap::made`]).
impl Editor {
    /// The last change made here.
    pub(crate) fn last_made(&self) -> Option<u64> {
        self.undo.newest()
    }

    /// Whether the text was typed in at `now`: what's done to it otherwise (a look)
    /// isn't typing.
    pub(crate) fn typed_at(&self, now: f64) -> bool {
        self.last_change == now
    }

    /// Something changed in another of the message's boxes since: what's typed here next is a
    /// step of its own, however soon, and nothing undone here can be done again.
    pub(crate) fn changed_elsewhere(&mut self) {
        self.last_change = f64::NEG_INFINITY;
        self.redo.clear();
    }

    /// A step before what's changed in cell `n` of table `i`, the message still as it was: one for
    /// what's typed in it without a pause, as in the text (`typed`: when it was). What the ribbon
    /// does to it is always one of its own.
    pub(crate) fn remember_cell(&mut self, c: &Compose, (i, n): (usize, usize), typed: Option<f64>) {
        let now = typed.unwrap_or(f64::NEG_INFINITY);
        if typed.is_none_or(|t| t - self.last_change > 1.0) || self.last_cell != Some((i, n)) || self.undo.is_empty() {
            self.remember(c, self.sel.start);
        }
        self.redo.clear();
        self.last_change = now;
        self.last_cell = Some((i, n));
    }

    /// A step before the message's tables are changed whole.
    pub(crate) fn remember_table(&mut self, c: &Compose) {
        self.remember(c, self.sel.start);
        self.last_change = f64::NEG_INFINITY;
    }

    /// The message as it is now, for [`Editor::remember_now`] once something else changed it.
    pub(crate) fn now(&self, c: &Compose) -> Now {
        Now(Snap::of(c, self.sel.start))
    }

    /// A step back to `was`.
    pub(crate) fn remember_now(&mut self, was: Now) {
        self.remember_snap(was.0);
        self.last_change = f64::NEG_INFINITY;
    }

    /// Its own steps let go: they're another box's.
    pub(crate) fn forget_steps(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// The last change undone here.
    pub(crate) fn last_undone(&self) -> Option<u64> {
        self.redo.newest()
    }
}
