//! An account's worker: syncing folders, calendars and contacts (`calendars.rs`), searching the
//! server (`searching.rs`), and waiting for new mail.

use super::*;
use crate::sync::Midway;
use mailcraft_store::FolderState;

mod archive;
mod calendars;
mod searching;
mod waiting;
mod watching;

// Run once, on this thread, as [`Worker::publish_folders`] is about to write the folder list: a
// test's way to come between deciding to write it and writing it.
#[cfg(test)]
thread_local!(pub(crate) static BEFORE_FOLDERS_SAVED: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) });

/// How often a full sync says the counts of the folders it has synced, at most.
const COUNTS_EVERY: Duration = Duration::from_secs(1);
/// A minute of an account's own time between looks for new mail (short in tests, to see some pass).
const MINUTE: Duration = if cfg!(test) { Duration::from_millis(100) } else { Duration::from_secs(60) };

impl Worker {
    pub(crate) fn inbox(&self) -> Option<String> {
        self.folders.iter().find(|f| f.role == FolderRole::Inbox).map(|f| f.path.clone())
    }

    /// Refresh the folder list from the server; `false` when that failed.
    pub(crate) fn relist(&mut self) -> bool {
        self.relist_as(false)
    }

    /// [`Worker::relist`]; `quiet`, the second connection's: the list is its own (not published
    /// or saved), and a failure only logged (the account's status is the main one's to say).
    pub(crate) fn relist_as(&mut self, quiet: bool) -> bool {
        self.relist_with(quiet, true)
    }

    /// [`Worker::relist_as`]; the main connection's list not said (nor written) unless `say`.
    pub(crate) fn relist_with(&mut self, quiet: bool, say: bool) -> bool {
        let id = self.id();
        let before = self.archive_before();
        let listed = match self.conn.as_mut() {
            Some(Conn::Imap(c)) => c.list(&id),
            Some(Conn::Jmap(c)) => jmap::list_folders(c, &mut self.jstate, &id),
            Some(Conn::Graph(c)) => crate::graph::list_folders(c, &mut self.jstate, &id),
            Some(Conn::Ews(c)) => crate::ews::list_folders_after(c, &mut self.jstate, &id, &before),
            Some(Conn::Pop) => crate::pop::folders(&self.store, &id),
            None => Err(NetError::Closed("not connected".into())),
        };
        let api = matches!(self.conn, Some(Conn::Jmap(_) | Conn::Graph(_) | Conn::Ews(_)));
        if api {
            self.save_jstate();
        }
        match listed {
            Ok(mut list) => {
                // JMAP, Graph and Exchange list the counts; IMAP's come from each folder's sync.
                for f in list.iter_mut().filter(|_| !api) {
                    if let Some(old) = self.folders.iter().find(|o| o.path == f.path) {
                        f.unread = old.unread;
                        f.total = old.total;
                    }
                }
                sort_folders(&mut list);
                // The second connection keeps its list to itself: the main one says what the
                // account has (its counts kept up), and clears what's gone.
                if quiet {
                    self.folders = list;
                    return true;
                }
                // Folders gone from the server lose their cache; not one the list on disk still
                // has while changes to the folders are still to be sent, which may make it (found
                // in review: a folder renamed twice offline, listed after the first rename, lost
                // its cache, and its mail was downloaded again). That one's looked at again at the
                // next listing, once they're sent (found in review: one deleted on the server
                // meanwhile kept its cache for good). Changes or a list that can't be read (the
                // disk failing) can't say which those are: every one keeps its cache till the next
                // listing, as does one whose cache couldn't be cleared (found in review: taken for
                // nothing waiting, they lost it all).
                let here = self.kept_while_waiting(&id);
                let mut gone: Vec<String> = self.folders.iter().map(|f| f.path.clone()).chain(std::mem::take(&mut self.gone_meanwhile)).collect();
                gone.retain(|p| !list.iter().any(|f| f.path == *p));
                gone.sort_unstable();
                gone.dedup();
                for path in gone {
                    if here.as_ref().is_none_or(|here| here.iter().any(|f| f.path == path)) {
                        self.gone_meanwhile.push(path);
                    } else if let Err(e) = self.store.clear_folder(&id, &path) {
                        log::warn!("{id}: a folder gone from the server keeps its cache for now: {e}");
                        self.gone_meanwhile.push(path);
                    }
                }
                self.folders = list;
                if say {
                    self.publish_folders();
                }
                self.say_refused_shared();
                true
            }
            Err(e) if quiet => {
                log::info!("{}: the folders weren't listed again: {e}", self.acc.id);
                false
            }
            Err(e) => {
                self.failed(e);
                false
            }
        }
    }

    /// The shared mailboxes added that the listing just done couldn't open, and why (none when
    /// every one opened): said for Account settings, an Exchange or Microsoft 365 account's.
    fn say_refused_shared(&self) {
        if self.acc.shared_mailboxes.is_empty() {
            return;
        }
        let refused = match self.conn.as_ref() {
            Some(Conn::Graph(c)) => c.refused_shared(),
            Some(Conn::Ews(c)) => c.refused_shared(),
            _ => return,
        };
        self.sink.emit(Event::SharedRefused { account: self.id(), refused });
    }

    /// The folders the list on disk has while changes to the folders wait to be sent (none when
    /// none wait); `None`, said in the log, when either can't be read.
    fn kept_while_waiting(&self, id: &str) -> Option<Vec<Folder>> {
        let read = || -> std::result::Result<Vec<Folder>, mailcraft_store::StoreError> {
            if self.store.load_ops(id)?.iter().any(Op::is_folder_op) { self.store.load_folders(id) } else { Ok(Vec::new()) }
        };
        read().inspect_err(|e| log::warn!("{id}: the folders gone from the server keep their cache for now: {e}")).ok()
    }

    /// The server's list of categories (Exchange, Microsoft 365), for the window's: read before
    /// the mail that's in them. An account without one, or that won't say, has its mail's named.
    fn read_categories(&self) {
        let list = match &self.conn {
            Some(Conn::Graph(c)) => c.category_list(),
            Some(Conn::Ews(c)) => c.category_list(),
            _ => return,
        };
        match list {
            Ok(list) if !list.is_empty() => self.sink.emit(Event::CategoriesRead { account: self.id(), list }),
            Ok(_) => {}
            Err(e) => log::info!("{}: the server's list of categories couldn't be read: {e}", self.id()),
        }
    }

    /// The folder list, then every folder (Inbox first), staying responsive to opened messages.
    pub(crate) fn sync_all(&mut self, rx: &Receiver<Job>) {
        let began = Instant::now();
        self.archive_again();
        if !self.relist() {
            return;
        }
        self.read_categories();
        // Exchange: told from now on which folders change, for the looks between full syncs (a
        // change during this one is read again at the next look, which costs little).
        self.watch_from_now();
        // A full sync lists each folder whole, what was removed on the server taken out.
        self.ahead_only.clear();
        self.more_ahead.clear();
        let paths: Vec<String> = self.folders.iter().filter(|f| f.selectable).map(|f| f.path.clone()).collect();
        // Counts are said as folders are synced, once a second at most: each time writes them
        // into the account's folder list, and says all of it.
        let mut said = Instant::now();
        // An account whose calendars and contacts were never read has them read once its first
        // folder (the Inbox) is in, not after every folder: a big mailbox's first sync takes
        // hours, and its calendar stayed empty until then (issue #80). Only on the first full
        // sync after connecting: an account with no calendars to find is looked at after its
        // mail, as ever.
        let mut calendars_due = self.last_full.is_none() && !self.calendars_read_before();
        let mut calendars_read = false;
        // An IMAP or Exchange (EWS, issue #231) account's Send / Receive: its folders, one by one
        // (a POP account says its download as it goes, `transfers.rs`).
        let told = matches!(self.conn, Some(Conn::Imap(_) | Conn::Ews(_)));
        let mut going = Transfer { folders_total: u32::try_from(paths.len()).unwrap_or(u32::MAX), ..Transfer::working(TransferKind::Receiving) };
        let mut pace = transfers::Pace::default();
        for (i, path) in paths.iter().enumerate() {
            let path = path.clone();
            self.sync_left = paths.get(i.saturating_add(1)..).unwrap_or_default().to_vec();
            if self.cancel_asked() {
                break;
            }
            if told && pace.due() {
                self.tell_transfer(Transfer { folder: path.clone(), ..going.clone() });
            }
            if !self.counts_unsaid.is_empty() && said.elapsed() >= COUNTS_EVERY {
                self.say_counts();
                said = Instant::now();
            }
            self.serve_between_folders(rx);
            if self.closed || self.conn.is_none() {
                break;
            }
            // A folder renamed or deleted here meanwhile, the change made on the server between
            // two folders, is passed over (found in review: read by the name it had, it said "no
            // such mailbox"; renamed, it's synced under its new name after the change).
            if !self.folders.iter().any(|f| f.path == path) {
                continue;
            }
            // An account left to itself: the look after this sync counts from when it read the
            // Inbox, its first folder, not from its end; and a sync longer than that looks for new
            // mail between its folders, as the calendars after it do (issue #145: the two minutes
            // counted from the end, after a minute and more of 47 folders, and new mail waited
            // four minutes). One looking at set times looks at them, as ever. A Microsoft 365
            // account's too (issue #460: its new mail waited for the whole sync, up to a quarter
            // of an hour on a big mailbox).
            let left_to_itself = self.check_every().is_none();
            if left_to_itself && self.folders.iter().any(|f| f.path == path && f.role == FolderRole::Inbox) {
                self.looked = Some(Instant::now());
            } else if left_to_itself
                && matches!(self.conn, Some(Conn::Ews(_) | Conn::Graph(_)))
                && self.looked.is_some_and(|t| t >= began)
                && Instant::now() >= self.look_due()
            {
                self.look_for_mail();
                if self.closed || self.conn.is_none() {
                    break;
                }
            }
            going.folder.clone_from(&path);
            if self.sync_counted(&path) {
                self.counts_unsaid.push(path);
            }
            going.folders_done = going.folders_done.saturating_add(1);
            if std::mem::take(&mut calendars_due) && !self.closed && self.conn.is_some() && !self.in_pim {
                self.say_counts();
                said = Instant::now();
                self.calendars_and_contacts(rx);
                calendars_read = true;
            }
        }
        self.sync_left.clear();
        // What came during the last folder doesn't wait for the calendars and contacts either: a
        // folder renamed here meanwhile has its counts said under its new name now (found in
        // review: the old name's, said first, were lost, and it showed empty until then).
        if !self.closed && self.conn.is_some() {
            self.serve_between_folders(rx);
        }
        self.say_counts();
        if told && !self.closed {
            // Its connection lost on the way: failed, the account's status saying why.
            let lost = self.conn.is_none().then(String::new);
            self.transfer_ended(Transfer { folder: String::new(), ..going }, lost);
        }
        if self.closed {
            return;
        }
        // Report Online after mail; CalDAV/EWS calendars and contacts can take far longer and
        // shouldn't hold the status bar on the last folder name.
        if self.conn.is_some() {
            self.report_quota();
            self.prune_jmap_numbers();
            self.last_full = Some(Instant::now());
            if self.check_every().is_some() || self.looked.is_none_or(|t| t < began) {
                self.looked = self.last_full;
            }
            // All of it read: a connection lost from here on is tried again soonest.
            self.backoff = FIRST_BACKOFF;
            // Anything left from a failed attempt gets another try every full sync.
            self.flush_outbox();
            log::info!("{}: synced {} folders in {:.1} s", self.acc.id, self.folders.len(), began.elapsed().as_secs_f32());
            self.status(SyncStatus::Online { at: now() });
            // After the mail: one that ends the connection each time holds up nothing else.
            self.file_sent_copies();
        }
        // Not while they're being read already: this is a Send / Receive between two of their steps.
        if self.conn.is_some() && !calendars_read && !self.in_pim {
            self.calendars_and_contacts(rx);
        }
    }

    /// The account's calendars and contacts, synced with their server now.
    fn calendars_and_contacts(&mut self, rx: &Receiver<Job>) {
        let began = Instant::now();
        self.sync_dav(Some(rx));
        log::info!("{}: PIM pass took {:?}", self.acc.id, began.elapsed());
    }

    /// Between two folders of a full sync: body fetches and local edits served, ahead of the rest,
    /// and a message whose text went first brought whole, unless one was just opened.
    fn serve_between_folders(&mut self, rx: &Receiver<Job>) {
        self.drain(rx);
        let (urgent, rest): (VecDeque<Job>, VecDeque<Job>) = std::mem::take(&mut self.queue).into_iter().partition(between_folders);
        self.queue = rest;
        let opened = !urgent.is_empty();
        for j in urgent {
            self.handle(j);
        }
        if !opened && let Some(key) = self.rest.pop_front() {
            self.fetch_whole(key);
        }
    }

    /// Forget the numbers of JMAP messages no longer cached (nor waiting in a change). Not when
    /// the changes or a folder can't be read (the disk failing): their numbers would be lost, and
    /// the changes never sent (found in review). The next full sync tries again.
    pub(crate) fn prune_jmap_numbers(&mut self) {
        if !matches!(self.conn, Some(Conn::Jmap(_) | Conn::Graph(_) | Conn::Ews(_))) {
            return;
        }
        let read = || -> std::result::Result<std::collections::HashSet<u32>, mailcraft_store::StoreError> {
            let ops = self.store.load_ops(&self.acc.id)?;
            let mut keep: std::collections::HashSet<u32> = ops.iter().flat_map(|o| o.keys().iter().map(|k| k.uid)).collect();
            for f in &self.folders {
                keep.extend(self.store.folder_uids(&self.acc.id, &f.path)?);
            }
            Ok(keep)
        };
        match read() {
            Ok(keep) => {
                self.jstate.prune(&keep);
                self.save_jstate();
            }
            Err(e) => log::warn!("{}: the server's message numbers are all kept for now: {e}", self.acc.id),
        }
    }

    /// The account's folder list read again from disk (a folder made, renamed or deleted here),
    /// the counts a full sync hasn't said yet written into it first: they'd be lost (found in
    /// review). Its counts are taken as they are there, with the window's of mail read here: the
    /// pool said that list as it made the change on disk (a POP account's worker says it next),
    /// and this worker's lists say them from now on, so the next isn't news, and write nothing
    /// over them (found in review: said and written with this worker's counts from before, mail
    /// read here came back unread, in the window and at the next start). A list that can't be
    /// read (the disk failing) leaves this worker's as it was, and `false` (found in review: it
    /// was left with none, and a POP account's wrote that over the one on disk, its mail out of
    /// reach).
    pub(crate) fn reload_folders(&mut self) -> bool {
        self.say_counts();
        match self.store.load_folders(&self.acc.id) {
            Ok(folders) => {
                self.folders = folders;
                true
            }
            Err(e) => {
                log::warn!("{}: the folder list wasn't read again: {e}", self.acc.id);
                false
            }
        }
    }

    /// A folder renamed here (`from` to `to`, with the folders in it): this worker's list and the
    /// counts it hasn't said yet follow it, so they're said under the new name (found in review:
    /// said under the old one, which the list on disk had no more, they were lost, and the
    /// renamed folder showed empty).
    pub(crate) fn renamed(&mut self, from: &str, to: &str) {
        let delimiter = self.folders.iter().find_map(|f| f.delimiter);
        for f in &mut self.folders {
            if let Some(new) = mailcraft_model::rebase_path(&f.path, from, to, f.delimiter.or(delimiter)) {
                f.path = new;
            }
        }
        for p in &mut self.counts_unsaid {
            if let Some(new) = mailcraft_model::rebase_path(p, from, to, delimiter) {
                *p = new;
            }
        }
    }

    /// A folder renamed or deleted here (`op`, with the folders in it) as this worker read it:
    /// the read, ending after the folder's cache went with it to its new name (or went), wrote it
    /// again under the name it had, which the account's list has no more. That copy goes (found
    /// in review: left for good beside the renamed folder). Called before this worker's list
    /// follows the change; one the list on disk has again (made anew since) stays.
    pub(crate) fn clear_left_behind(&self, op: &Op) {
        let (Op::RenameFolder { from: gone, .. } | Op::DeleteFolder { path: gone }) = op else { return };
        let Ok(listed) = self.store.load_folders(&self.acc.id) else { return };
        let delimiter = self.folders.iter().find_map(|f| f.delimiter);
        let within = self.folders.iter().filter(|f| mailcraft_model::is_within(&f.path, gone, f.delimiter.or(delimiter))).map(|f| f.path.as_str());
        let mut paths: Vec<&str> = std::iter::once(gone.as_str()).chain(within).collect();
        paths.sort_unstable();
        paths.dedup();
        for path in paths.into_iter().filter(|p| !listed.iter().any(|f| f.path == *p)) {
            let cleared = self.store.while_kept(&self.acc.id, self.removals, || self.store.clear_folder(&self.acc.id, path));
            if let Some(Err(e)) = cleared {
                log::warn!("{}: the cache {path} had is still there: {e}", self.acc.id);
            }
        }
    }

    /// The folders of `list` this worker has counted take its counts (the server's, as last
    /// synced): the window's own on disk (mail read here) aren't the pool's to report.
    fn counted_here(&self, list: &mut [Folder]) {
        for f in list {
            if let Some(mine) = self.folders.iter().find(|m| m.path == f.path) {
                (f.unread, f.total) = (mine.unread, mine.total);
            }
        }
    }

    /// The counts synced and not said yet ([`Worker::counts_unsaid`]) written into the account's
    /// folder list as it is on disk, and that list said. The rest of it stays as it is there: a
    /// folder made, renamed or deleted here meanwhile, in the list on disk already, isn't undone
    /// by this worker's list from before it (found in review: the old name came back, and a view
    /// of the renamed folder fell back to the Inbox). It's said with this worker's counts, as a
    /// list it publishes is: the session takes a count the pool reports unchanged as no news, and
    /// the window's own count on disk isn't the pool's to report. A list on disk that's gone or
    /// was set aside (damaged) is written whole from this worker's. The counts of a folder the
    /// list on disk hasn't (renamed here, the worker yet to hear of it) stay unsaid, to follow it
    /// to its new name ([`Worker::renamed`]), or go with it from this worker's list. Nothing once
    /// the account was removed.
    pub(crate) fn say_counts(&mut self) {
        let paths = std::mem::take(&mut self.counts_unsaid);
        let counts: Vec<(String, u32, u32)> =
            paths.iter().filter_map(|p| self.folders.iter().find(|f| f.path == *p)).map(|f| (f.path.clone(), f.unread, f.total)).collect();
        if counts.is_empty() {
            return;
        }
        let id = self.id();
        let listed = self.store.while_kept(&id, self.removals, || -> Result<Vec<Folder>> {
            self.store.update_folder_counts(&id, &counts)?;
            Ok(self.store.load_folders(&id)?)
        });
        match listed {
            None => {}
            Some(Ok(folders)) if folders.is_empty() => self.publish_folders(),
            Some(Ok(mut folders)) => {
                let (said, unsaid): (Vec<_>, Vec<_>) = counts.into_iter().partition(|(p, ..)| folders.iter().any(|f| f.path == *p));
                for (path, ..) in unsaid {
                    if !self.counts_unsaid.contains(&path) {
                        self.counts_unsaid.push(path);
                    }
                }
                if !said.is_empty() {
                    self.counted_here(&mut folders);
                    self.sink.emit(Event::Folders { account: id, folders });
                }
            }
            Some(Err(e)) => {
                log::warn!("{id}: the folders' counts weren't written into their list: {e}");
                self.publish_folders();
            }
        }
    }

    /// The account's folders written and said as this worker has them (listed from the server);
    /// not once it was removed (found in review: its files came back). Written while it's kept
    /// ([`Store::while_kept`]): a removal coming as it's written waits for it, and one just before
    /// is seen (a look first, then the write, let one in between bring the list back).
    pub(crate) fn publish_folders(&self) {
        #[cfg(test)]
        if let Some(before) = BEFORE_FOLDERS_SAVED.with(|b| b.borrow_mut().take()) {
            before();
        }
        if self.store.while_kept(&self.acc.id, self.removals, || self.store.save_folders(&self.acc.id, &self.folders)).is_none() {
            return;
        }
        self.sink.emit(Event::Folders { account: self.id(), folders: self.folders.clone() });
    }

    /// [`Self::sync_one`] for a folder a message was just filed in. A POP account's folders other
    /// than its Inbox are only on this computer, so reading one finds nothing new: said here, or
    /// the list on screen went without it until MailCraft started again (issue #57).
    pub(crate) fn sync_filed(&mut self, path: &str) {
        if matches!(self.conn, Some(Conn::Pop)) {
            self.sink.emit(Event::FolderChanged { account: self.id(), folder: path.to_string() });
        }
        self.sync_one(path);
    }

    pub(crate) fn sync_one(&mut self, path: &str) {
        if self.sync_counted(path) {
            self.counts_unsaid.push(path.to_string());
            self.say_counts();
        }
    }

    /// [`Self::sync_one`], its count left for the caller to say: whether it's to be said (it
    /// changed, or the folder's mail did).
    fn sync_counted(&mut self, path: &str) -> bool {
        if self.archive_left(path) {
            return false;
        }
        self.working(true);
        let waiting = self.waiting_folders(path);
        self.status(SyncStatus::Syncing { folder: path.to_string(), progress: None, waiting: waiting.clone() });
        // A folder asked to keep more keeps them (the API servers keep only the newest window).
        let opts = self.opts_for(path);
        let window = opts.window;
        let newest_only = self.ahead_only.remove(path) == Some(window);
        self.more_ahead.retain(|f| f != path);
        let (store, opts, id, seen) = (self.store.clone(), SyncOptions { newest_only, ..opts }, self.id(), self.removals);
        // Nothing of it written once its account is removed, the sync on its way (found in review:
        // its folder came back with the Inbox in it, over IMAP, JMAP, Graph, Exchange and POP).
        // What's saved shown as the sync goes: the folder's new list, then every hundred messages
        // downloaded ahead (a first sync of every message kept showed nothing till the end),
        // with the changes waiting here on it.
        let mut shown = Saving::new(self, path).saying(self.says_progress(path, waiting));
        let result = match self.conn.as_mut() {
            Some(Conn::Imap(_)) => self.sync_imap_folder(path, &store, &opts, seen),
            Some(Conn::Jmap(c)) => {
                let r = jmap::sync_folder_as(c, &mut self.jstate, &store, &id, path, &opts, seen, &mut shown);
                self.save_jstate();
                r
            }
            Some(Conn::Graph(c)) => {
                let r = crate::graph::sync_folder_as(c, &mut self.jstate, &store, &id, path, &opts, seen, &mut shown);
                self.save_jstate();
                r
            }
            Some(Conn::Ews(c)) => {
                let r = crate::ews::sync_folder_as(c, &mut self.jstate, &store, &id, path, &opts, seen, &mut shown);
                self.save_jstate();
                r
            }
            // POP: the Inbox is downloaded; every other folder is here only.
            Some(Conn::Pop) if self.folders.iter().any(|f| f.path == path && f.role == FolderRole::Inbox) => self.receive_pop(&store, path, seen),
            Some(Conn::Pop) => crate::pop::local_counts(&store, &id, path),
            None => Err(NetError::Closed("not connected".into())),
        };
        match result {
            Ok(mut r) => {
                // The token worked: a later refusal gets a fresh one again.
                self.token_retried = false;
                // The listing predates any queued edits: replay them locally (RFC 4549).
                if self.reapply_waiting(path) {
                    r.changed += 1;
                }
                let first = self.folders.iter().find(|f| f.path == path).is_some_and(|f| f.total == 0 && r.total > 0);
                let mut counts_changed = false;
                if let Some(f) = self.folders.iter_mut().find(|f| f.path == path) {
                    counts_changed = f.unread != r.unread || f.total != r.total;
                    f.unread = r.unread;
                    f.total = r.total;
                }
                // Changed, then counted: a folder whose mail changed has its count said after it,
                // the same as before or not (the window counted mail read here that another
                // device has marked unread again since).
                let touched = r.touched() || first;
                // More to download ahead (or to list) than one sync takes: the folder again,
                // after what's waiting and what comes meanwhile ([`Worker::go_on_ahead`]). Not
                // once it was cancelled: left to the next full sync.
                if r.more_ahead && !self.cancel_asked() {
                    self.more_ahead.push_back(path.to_string());
                    // Its list whole: the next sync is for the downloads, the newest listed only.
                    if !r.more_listed {
                        self.ahead_only.insert(path.to_string(), window);
                    }
                }
                if touched {
                    self.sink.emit(Event::FolderChanged { account: id, folder: path.to_string() });
                }
                if self.last_full.is_some() {
                    self.status(SyncStatus::Online { at: now() });
                }
                counts_changed || touched
            }
            // Its account removed meanwhile: nothing to say of it.
            Err(e) if self.removed() => {
                log::info!("{}: a folder of an account removed wasn't synced: {e}", self.acc.id);
                false
            }
            Err(e) => {
                if !self.archive_failed(path, &e) {
                    self.failed(e);
                }
                false
            }
        }
    }

    /// An IMAP folder synced, its list shown as soon as it's saved, with the changes waiting
    /// here put back over it (issue #357): then its newest messages are downloaded and its mail
    /// counted, which took seconds more, or minutes for a first sync's 40 newest of each folder.
    fn sync_imap_folder(&mut self, path: &str, store: &Store, opts: &SyncOptions, seen: u64) -> Result<SyncReport> {
        let id = self.id();
        let listed = match self.conn.as_mut() {
            Some(Conn::Imap(c)) => crate::sync::list_folder_as(c, store, &id, path, opts, seen)?,
            _ => return Err(NetError::Closed("not connected".into())),
        };
        let r = &listed.report;
        if r.new + r.changed + r.removed > 0 || r.reset {
            self.reapply_waiting(path);
            self.sink.emit(Event::FolderChanged { account: id.clone(), folder: path.to_string() });
        }
        let mut shown = Saving::new(self, path).saying(self.says_progress(path, self.waiting_folders(path)));
        match self.conn.as_mut() {
            Some(Conn::Imap(c)) => crate::sync::finish_folder_as(c, store, &id, path, listed, opts, seen, &mut shown),
            _ => Err(NetError::Closed("not connected".into())),
        }
    }

    /// Report the space used on the server (when it publishes a quota).
    pub(crate) fn report_quota(&mut self) {
        let q = match self.conn.as_mut() {
            Some(Conn::Imap(c)) => c.quota(),
            Some(Conn::Jmap(c)) => c.quota(),
            // Exchange says it of the mailbox's folders (issue #143).
            Some(Conn::Ews(c)) => c.quota(),
            // Graph doesn't tell a mailbox's size to the mailbox's owner.
            Some(Conn::Graph(_) | Conn::Pop) | None => return,
        };
        match q {
            Ok(Some((used, limit))) => self.sink.emit(Event::Quota { account: self.id(), used, limit }),
            Ok(None) => {}
            Err(e) if e.is_fatal() => self.failed(e),
            Err(e) => log::info!("{}: quota: {e}", self.acc.id),
        }
    }
}

/// What a folder's sync saves and shows before it ends ([`Midway`]): the changes waiting here put
/// back over it, then said to have changed.
struct Saving {
    store: Store,
    account: String,
    path: String,
    sink: Sink,
    /// The account's removals when the sync began: nothing removed once it's removed again.
    seen: u64,
    /// How far the sync has come said with the account's status, while that's this worker's to
    /// say ([`Worker::says_progress`]).
    says: Option<SaysProgress>,
    /// Messages the changes put back took out of the list, their sources to go as soon as it's
    /// saved without them (at the sync's end, a step failing after that save left them for good).
    /// Downloaded meanwhile (a folder emptied here as a batch came), they stayed with no message
    /// in any list: the changes put back at the end found none to take out.
    gone: Vec<MessageKey>,
    /// Receiving was cancelled ([`Worker::cancel_asked`]), and the worker stopped.
    cancel: Arc<AtomicBool>,
    stop: Arc<changes::Stopped>,
}

impl Saving {
    fn new(w: &Worker, path: &str) -> Saving {
        Saving {
            store: w.store.clone(),
            account: w.id(),
            path: path.to_string(),
            sink: w.sink.clone(),
            seen: w.removals,
            says: None,
            gone: Vec::new(),
            cancel: w.cancel.clone(),
            stop: w.stop.clone(),
        }
    }

    fn saying(self, says: Option<SaysProgress>) -> Saving {
        Saving { says, ..self }
    }
}

/// What a sync's progress is said with ([`Midway::progress`]).
struct SaysProgress {
    /// The folders to be synced after it.
    waiting: Vec<String>,
    /// The folder's total in the folder list, for a server that doesn't say it with the sync.
    total: u32,
}

impl Worker {
    /// What the sync of `path` says its progress with: nothing from the second connection,
    /// whose comings and goings aren't the account's (as [`Worker::status`]).
    /// The folder list's total is up to the folder's window, as a sync's own is (found in
    /// review: a folder keeping its newest thousand of 5,000 said 1,000 of 5,000 listed).
    fn says_progress(&self, path: &str, waiting: Vec<String>) -> Option<SaysProgress> {
        let total = self.folders.iter().find(|f| f.path == path).map_or(0, |f| f.total);
        let total = crate::sync::to_list(total, &self.opts_for(path));
        self.main.is_none().then_some(SaysProgress { waiting, total })
    }

    /// The folders to be synced after `path`, in turn: the rest of a full sync, those asked for
    /// on their own, then those with more to download ahead (each once).
    fn waiting_folders(&self, path: &str) -> Vec<String> {
        let queued = self.queue.iter().filter_map(|j| match j {
            Job::SyncFolder { folder, .. } => Some(folder),
            _ => None,
        });
        let mut waiting: Vec<String> = Vec::new();
        for f in self.sync_left.iter().chain(queued).chain(&self.more_ahead) {
            if f != path && !waiting.contains(f) {
                waiting.push(f.clone());
            }
        }
        waiting
    }
}

impl Midway for Saving {
    fn waiting(&mut self, fs: &mut FolderState) {
        self.gone = Worker::put_back_waiting(&self.store, &self.account, &self.path, fs);
    }

    fn saved(&mut self) {
        let gone = std::mem::take(&mut self.gone);
        if !gone.is_empty() {
            self.store.while_kept(&self.account, self.seen, || self.store.remove_bodies(&self.account, &gone));
        }
    }

    fn shown(&mut self) {
        self.sink.emit(Event::FolderChanged { account: self.account.clone(), folder: self.path.clone() });
    }

    fn progress(&mut self, mut progress: SyncProgress) {
        let Some(says) = &self.says else { return };
        if self.stop.done.load(Ordering::Relaxed) {
            return;
        }
        // A server that doesn't say its total with the sync: the folder list's.
        if progress.total == 0 {
            progress.total = says.total;
        }
        let status = SyncStatus::Syncing { folder: self.path.clone(), progress: Some(progress), waiting: says.waiting.clone() };
        self.sink.emit(Event::Status { account: self.account.clone(), status });
    }

    fn going_on(&self) -> bool {
        !self.cancel.load(Ordering::Relaxed) && !self.stop.done.load(Ordering::Relaxed)
    }
}
