//! An account's worker: an Exchange account's online archive beside its mail. It may be on another
//! server, or in the cloud, so its trouble is its own: the account's mail goes on without it.

use super::*;

impl Worker {
    /// The folders listed before (from the disk at first), for a listing that can't read the
    /// archive to keep its own.
    pub(super) fn archive_before(&self) -> Vec<Folder> {
        match &self.conn {
            Some(Conn::Ews(_)) => self.folders.clone(),
            _ => Vec::new(),
        }
    }

    /// Whether `path` is a folder of the online archive, or would be: every one is under its top
    /// folder. Told from the folders listed, so with the account not connected too.
    fn in_archive(&self, path: &str) -> bool {
        self.acc.ews.is_some()
            && crate::ews::archive_top(&self.folders, &self.acc.email).is_some_and(|(top, d)| mailcraft_model::is_within(path, top, d))
    }

    /// The folder of the online archive the change `op` is made in, from or to, if any.
    fn archive_folder_of<'a>(&self, op: &'a Op) -> Option<&'a str> {
        let named: [Option<&str>; 2] = match op {
            Op::Move { to, .. } => [Some(to), None],
            Op::CreateFolder { path } | Op::DeleteFolder { path } => [Some(path), None],
            Op::RenameFolder { from, to } => [Some(from), Some(to)],
            o => [o.whole_folder(), None],
        };
        op.keys().iter().map(|k| k.folder.as_str()).chain(named.into_iter().flatten()).find(|p| self.in_archive(p))
    }

    /// Which of the changes `waiting`, oldest first, is made next: the first that doesn't wait for
    /// the archive, nor builds on one that does (a folder emptied once a message was moved from it
    /// to the archive would lose that message).
    pub(crate) fn next_to_make<'a>(&self, waiting: impl Iterator<Item = &'a Op>) -> Option<usize> {
        let delimiter = self.folders.iter().find_map(|f| f.delimiter);
        let mut held: Vec<&Op> = Vec::new();
        for (i, op) in waiting.enumerate() {
            if !self.waits_for_archive(op) && !held.iter().any(|h| builds_on(op, h, delimiter)) {
                return Some(i);
            }
            held.push(op);
        }
        None
    }

    /// Whether the change `op` waits for the archive to be read again: one made in it can't be
    /// now, and the account's other changes don't wait behind it.
    fn waits_for_archive(&self, op: &Op) -> bool {
        self.archive_folder_of(op).is_some_and(|p| self.archive_left(p))
    }

    /// [`Self::archive_failed`] for the change `op`.
    pub(crate) fn archive_refused(&self, op: &Op, e: &NetError) -> bool {
        self.archive_folder_of(op).is_some_and(|p| self.archive_failed(p, e))
    }

    /// Before a full sync: the changes that waited for the archive are made once it answers
    /// again, ahead of the listing, which would show the server's side of them.
    pub(super) fn archive_again(&mut self) {
        let Some(Conn::Ews(c)) = &self.conn else { return };
        let waiting = self.store.load_ops(&self.acc.id).unwrap_or_default();
        if waiting.iter().any(|op| self.archive_folder_of(op).is_some()) && (!c.archive_unread() || c.archive_back()) {
            self.replay();
        }
    }

    /// Whether `path` is left as it is until the next listing: a folder of an archive that can't
    /// be read now.
    pub(crate) fn archive_left(&self, path: &str) -> bool {
        matches!(&self.conn, Some(Conn::Ews(c)) if c.archive_unread()) && self.in_archive(path)
    }

    /// Work in `path` failed with `e` (the connection lost, or refused for now): whether that's the
    /// archive's trouble alone (the mailbox itself answers), and it's left until the next listing.
    /// The account isn't said to have failed, nor connected again, which had its mail start over
    /// each time.
    pub(crate) fn archive_failed(&self, path: &str, e: &NetError) -> bool {
        let refused = crate::ews::for_now(e);
        if !(e.is_fatal() || refused) || !self.in_archive(path) {
            return false;
        }
        let Some(Conn::Ews(c)) = &self.conn else { return false };
        // Refused with the archive itself answering, it's that message or folder the server fails
        // on, each time maybe: waiting for it would hold up every later change there for good.
        if !c.answers() || (refused && c.archive_back()) {
            return false;
        }
        c.leave_archive(e);
        if self.last_full.is_some() {
            self.status(SyncStatus::Online { at: now() });
        }
        true
    }

    /// How much of `path` is kept here: as the settings say, and more where more was asked for.
    /// Settings that keep every message aren't the archive's: it's mail put away, as big as the
    /// mailbox or many times that, and Outlook keeps none of it on the computer. It keeps what
    /// the settings do when they aren't changed.
    pub(crate) fn opts_for(&self, path: &str) -> SyncOptions {
        let mut opts = self.opts;
        if self.in_archive(path) {
            let usual = SyncOptions::default();
            if opts.window == usize::MAX {
                opts.window = usual.window;
            }
            if opts.keeps_every_message() {
                opts.prefetch = usual.prefetch;
            }
        }
        opts.window = self.windows.get(path).copied().unwrap_or(0).max(opts.window);
        opts
    }
}

/// Whether the change `later` may come out otherwise made before `earlier`: both are of a message,
/// or one is of a folder as a whole (made, renamed, deleted, emptied, marked read) that the other
/// takes messages from, puts them in, or is of too.
fn builds_on(later: &Op, earlier: &Op, delimiter: Option<char>) -> bool {
    let whole = |op: &Op| -> Vec<String> {
        match op {
            Op::CreateFolder { path } | Op::DeleteFolder { path } => vec![path.clone()],
            Op::RenameFolder { from, to } => vec![from.clone(), to.clone()],
            o => o.whole_folder().map(str::to_string).into_iter().collect(),
        }
    };
    let used = |op: &Op| -> Vec<String> {
        let mut used = whole(op);
        used.extend(op.keys().iter().map(|k| k.folder.clone()));
        if let Op::Move { to, .. } = op {
            used.push(to.clone());
        }
        used.sort_unstable();
        used.dedup();
        used
    };
    let meet = |a: &[String], b: &[String]| {
        let within = |x: &str, y: &str| mailcraft_model::is_within(x, y, delimiter) || mailcraft_model::is_within(y, x, delimiter);
        a.iter().any(|x| b.iter().any(|y| within(x, y)))
    };
    let same_message = || {
        let theirs: std::collections::HashSet<&MessageKey> = earlier.keys().iter().collect();
        later.keys().iter().any(|k| theirs.contains(k))
    };
    same_message() || meet(&whole(later), &used(earlier)) || meet(&used(later), &whole(earlier))
}
