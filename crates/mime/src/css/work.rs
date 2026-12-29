//! How much is done with a message's rules, all of it on one count: each rule looked up for an
//! element, each part of a selector asked of one, each declaration put into a style and each style
//! written. A message is written by anyone, and a hundred kilobytes of it can ask for minutes of
//! any of these; past [`MOST`] its elements get no more of its rules, whichever it was that took
//! them.

use std::cell::Cell;

/// The most that's done for one message: under a second, and many times what mail takes.
const MOST: usize = 12_000_000;
/// What putting one declaration into a style counts for.
pub(super) const DECLARATION: usize = 8;

/// What writing `style` into an element counts for: it's read again by all that comes after.
pub(super) fn written(style: &str) -> usize {
    style.len().saturating_mul(4)
}

/// The work done so far.
#[derive(Debug, Default)]
pub(super) struct Work(Cell<usize>);

impl Work {
    /// `more` of it to do: whether that's still to be done, or there was too much before it.
    pub(super) fn take(&self, more: usize) -> bool {
        let done = self.0.get();
        self.0.set(done.saturating_add(more));
        done < MOST
    }

    /// Something wasn't done, or won't be, for there being too much.
    pub(super) fn over(&self) -> bool {
        self.0.get() >= MOST
    }
}
