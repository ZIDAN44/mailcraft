//! How much is done with a message's rules, all of it on one count: each rule looked up for an
//! element, each part of a selector asked of one, each declaration put into a style and each style
//! written. A message is written by anyone, and a hundred kilobytes of it can ask for minutes of
//! any of these; past [`MOST`] its elements get no more of its rules, whichever it was that took
//! them, but those that hide something ([`super::merged`]).
//!
//! One is about ten nanoseconds, whatever it's for: what's counted dearer than it is takes the
//! colours from big plain mail (a table of 700 rows out of Excel lost a sixth of them).

use std::cell::Cell;

/// The most that's done for one message: about a second. All the styles that are written in at
/// all ([`crate::WRITTEN_MAX`]) are within it, each made anew.
const MOST: usize = 120_000_000;
/// What putting one declaration into a style counts for.
pub(super) const DECLARATION: usize = 8;

/// What writing `style` into an element counts for: it's read again by all that comes after, and
/// as long to read for one made before.
pub(super) fn written(style: &str) -> usize {
    style.len().saturating_mul(3)
}

/// Whether what's been done of something is past the `most` that's done of it for one message.
/// Every limit that costs a message some of its looks asks here, so that a test can read big plain
/// mail without them ([`limits`]): none may be missed.
pub(crate) fn past(done: usize, most: usize) -> bool {
    done > most && !limits::lifted()
}

/// The work done so far.
#[derive(Debug, Default)]
pub(super) struct Work(Cell<usize>);

impl Work {
    /// For a few rules more once there was too much: a quarter of it.
    pub(super) fn little() -> Work {
        Work(Cell::new(MOST - MOST / 4))
    }

    /// `more` of it to do: whether that's still to be done, or there was too much before it.
    pub(super) fn take(&self, more: usize) -> bool {
        let done = self.0.get();
        self.0.set(done.saturating_add(more));
        !past(done, MOST)
    }

    /// Something wasn't done, or won't be, for there being too much.
    pub(super) fn over(&self) -> bool {
        past(self.0.get(), MOST)
    }
}

#[cfg(not(test))]
mod limits {
    pub(super) fn lifted() -> bool {
        false
    }
}

/// Reading without limits, on the thread of the test that asks for it.
#[cfg(test)]
pub(crate) mod limits {
    std::thread_local! {
        static LIFTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static REACHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// (Asked where one is reached.)
    pub(super) fn lifted() -> bool {
        REACHED.set(true);
        LIFTED.get()
    }

    /// What `read` says, and whether a limit was reached.
    pub(crate) fn reached<T>(read: impl Fn() -> T) -> (T, bool) {
        REACHED.set(false);
        (read(), REACHED.get())
    }

    /// What `read` says without limits.
    pub(crate) fn without<T>(read: impl Fn() -> T) -> T {
        LIFTED.set(true);
        let said = read();
        LIFTED.set(false);
        said
    }
}
