//! Changes to a server account's mail (flags, moves, folders) kept on a thread of the pool's
//! own: made in the cache and queued for the server there, in the order they were made, then the
//! account's thread woken to send them.
//!
//! They were made on the caller's thread, which is the window's: a read mark on a folder of ten
//! thousand messages read and wrote its whole list there, every Down that opened one. The
//! account's own thread can't do it, as it may be minutes into a full sync (and the change has
//! to be in the cache before a folder refresh reads it). One thread for every account keeps the
//! order they were made in; each change says `FolderChanged` once it's on disk, as before (the
//! session knows its own changes coming back, `session/mailboxes/echo.rs`).

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;

/// How long [`Edits::flush`] waits for the changes before it to be on disk.
const FLUSH_WAIT: Duration = Duration::from_secs(10);

enum Edit {
    /// A change to make, and the account's thread to wake after (none when it isn't running);
    /// how many times the account had been removed when it was made ([`Store::while_kept`]).
    Apply { account: String, op: Op, wake: Option<Sender<Job>>, seen: u64 },
    /// Message files to put into a folder of an account on this computer (issue #38).
    File { account: String, folder: String, paths: Vec<String> },
    /// A job for the account's thread, once every change before it is with that thread: mail put
    /// in a folder just made there.
    After { job: Box<Job>, to: Sender<Job> },
    /// Answered once every change before it is on disk.
    Flush(Sender<()>),
}

/// The pool's thread for changes, started with the first one.
#[derive(Default)]
pub(super) struct Edits {
    tx: Option<Sender<Edit>>,
    thread: Option<JoinHandle<()>>,
}

impl Edits {
    /// Make `op` in the cache and queue it for the server, after the changes before it; on this
    /// thread when there's no other to make it on.
    pub(super) fn send(&mut self, store: &Store, sink: &Sink, account: String, op: Op, wake: Option<Sender<Job>>) {
        // The account's files go at once on the window's thread when it's removed, before the
        // pool hears of it: a change queued before that isn't made after.
        let seen = store.removals(&account);
        if let Some(Edit::Apply { account, op, wake, seen }) = self.hand_over(store, sink, Edit::Apply { account, op, wake, seen }) {
            apply(store, sink, &account, op, wake, seen);
        }
    }

    /// Hand `edit` to the thread, started if it isn't; given back when there's none to take it.
    fn hand_over(&mut self, store: &Store, sink: &Sink, edit: Edit) -> Option<Edit> {
        if self.tx.is_none() {
            self.start(store, sink);
        }
        let Some(tx) = self.tx.as_ref() else { return Some(edit) };
        match tx.send(edit) {
            Ok(()) => None,
            // Ended (it never should): started again with the next one.
            Err(mpsc::SendError(edit)) => {
                self.tx = None;
                Some(edit)
            }
        }
    }

    fn start(&mut self, store: &Store, sink: &Sink) {
        let (tx, rx) = mpsc::channel::<Edit>();
        let (store, sink) = (store.clone(), sink.clone());
        let spawned = std::thread::Builder::new().name("mail-edits".into()).spawn(move || {
            for edit in rx {
                match edit {
                    Edit::Apply { account, op, wake, seen } => {
                        // A change that panics is lost, never the ones after it.
                        let folders = op.keys().iter().map(|k| k.folder.clone()).collect::<Vec<_>>();
                        if catch_unwind(AssertUnwindSafe(|| apply(&store, &sink, &account, op, wake, seen))).is_err() {
                            log::error!("{account}: a change to mail failed unexpectedly");
                            echo_failed(&sink, &account, folders, "a change to mail failed unexpectedly".into());
                        }
                    }
                    Edit::File { account, folder, paths } => {
                        if catch_unwind(AssertUnwindSafe(|| super::imports::filing::file_here(&store, &sink, &account, &folder, &paths))).is_err() {
                            log::error!("{account}: putting message files in a folder failed unexpectedly");
                        }
                    }
                    Edit::After { job, to } => {
                        if let Err(mpsc::SendError(job)) = to.send(*job) {
                            unsent(&sink, job);
                        }
                    }
                    Edit::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
        match spawned {
            Ok(t) => {
                self.tx = Some(tx);
                self.thread = Some(t);
            }
            Err(e) => log::warn!("changes to mail: {e}"),
        }
    }

    /// Put message files into a folder of an account on this computer, after the changes before.
    pub(super) fn file(&mut self, store: &Store, sink: &Sink, account: String, folder: String, paths: Vec<String>) {
        if let Some(Edit::File { account, folder, paths }) = self.hand_over(store, sink, Edit::File { account, folder, paths }) {
            super::imports::filing::file_here(store, sink, &account, &folder, &paths);
        }
    }

    /// Hand `job` to the account's thread after the changes before it. They reach that thread from
    /// this one, so sent straight there it would come before them.
    pub(super) fn after(&mut self, store: &Store, sink: &Sink, job: Job, to: Sender<Job>) {
        if let Some(Edit::After { job, to }) = self.hand_over(store, sink, Edit::After { job: Box::new(job), to })
            && let Err(mpsc::SendError(job)) = to.send(*job)
        {
            unsent(sink, job);
        }
    }

    /// Wait (a while at most) until the changes made so far are on disk: before what reads the
    /// cache as a whole (an export).
    pub(super) fn flush(&self) {
        let Some(tx) = self.tx.as_ref() else { return };
        let (done, wait) = mpsc::channel();
        if tx.send(Edit::Flush(done)).is_ok() && wait.recv_timeout(FLUSH_WAIT).is_err() {
            log::warn!("changes to mail: still being saved after {} s", FLUSH_WAIT.as_secs());
        }
    }

    /// Every change made on disk before the app goes: the thread ends with its queue.
    pub(super) fn finish(&mut self) {
        drop(self.tx.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A job put after the changes whose account's thread has stopped: answered for, none of it went.
fn unsent(sink: &Sink, job: Job) {
    let why = || "the account's connection stopped".to_string();
    match job {
        Job::FileCopies { account, folder, mail, moved, .. } => {
            let failed = mail.into_iter().map(|(k, _)| (k, why())).collect();
            sink.emit(Event::CopiesFiled { account, folder, done: Vec::new(), failed, moved });
        }
        Job::FileMessages { account, folder, paths } => {
            let failed = paths.iter().map(|p| (super::imports::filing::file_name(p), why())).collect();
            sink.emit(Event::MessagesFiled { account, folder, added: 0, failed });
        }
        job => log::warn!("{}: a job was dropped, its connection stopped", job.account()),
    }
}

/// Make the change in the cache, queue it for the server and wake the account's thread to send
/// it; each folder it changed is said to have changed. Nothing, for an account removed since.
fn apply(store: &Store, sink: &Sink, account: &str, op: Op, wake: Option<Sender<Job>>, seen: u64) {
    let made = store.while_kept(account, seen, || make(store, sink, account, &op));
    if made.is_none() {
        log::info!("{account}: a change to mail dropped, the account removed");
        return;
    }
    if let Some(tx) = wake {
        let _ = tx.send(Job::Apply { account: account.to_string(), op });
    }
}

/// [`apply`]'s change queued for the server and made in the cache. A change to messages is
/// queued first: a sync of their folder on the account's thread writes what it read before over
/// the cache, then puts back the changes queued by then ([`Worker::reapply_waiting`]), so one made
/// in the cache before it was queued could come between the two and be lost (found by a test
/// under load: a message read here showed unread again until the next sync). A change to the
/// folders is made in the cache first, as before: no sync puts those back from the queue.
fn make(store: &Store, sink: &Sink, account: &str, op: &Op) {
    let queue = || {
        let queued = store.add_op(account, op.clone());
        if let Err(e) = &queued {
            sink.emit(Event::Notice { account: account.to_string(), message: e.to_string() });
        }
        queued.is_ok()
    };
    let first = !op.is_folder_op();
    let queued = first && queue();
    #[cfg(test)]
    if first {
        between_writes(account);
    }
    match store.apply_op(account, op) {
        Ok(changed) => {
            // A list that can't be read isn't said: said empty, the account would show no folders
            // until the next listing, and a folder open would be left for the Inbox.
            if op.is_folder_op() {
                match store.load_folders(account) {
                    Ok(folders) => sink.emit(Event::Folders { account: account.to_string(), folders }),
                    Err(e) => log::warn!("{account}: the folders couldn't be read again: {e}"),
                }
            }
            if !first {
                #[cfg(test)]
                between_writes(account);
                queue();
            }
            for folder in changed {
                sink.emit(Event::FolderChanged { account: account.to_string(), folder });
            }
        }
        Err(e) => {
            // Nothing queued that the cache doesn't have.
            if queued && let Err(e) = store.remove_op(account, op) {
                log::warn!("{account}: a change the cache couldn't take is still queued for the server: {e}");
            }
            let folders = op.keys().iter().map(|k| k.folder.clone()).collect();
            echo_failed(sink, account, folders, e.to_string());
        }
    }
}

/// Tests: what runs once between a change's two writes (the cache and the queue for the server),
/// for the account named: a change held there while something else goes on.
#[cfg(test)]
pub(super) static BETWEEN_WRITES: Mutex<Vec<(String, Box<dyn FnOnce() + Send>)>> = Mutex::new(Vec::new());

#[cfg(test)]
fn between_writes(account: &str) {
    let mut held = BETWEEN_WRITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(at) = held.iter().position(|(a, _)| a == account) else { return };
    let (_, then) = held.remove(at);
    drop(held);
    then();
}

/// A change that didn't reach the cache: said, and its folders read again (the window has it
/// already, which the disk doesn't).
fn echo_failed(sink: &Sink, account: &str, mut folders: Vec<String>, message: String) {
    sink.emit(Event::Notice { account: account.to_string(), message });
    folders.sort();
    folders.dedup();
    for folder in folders {
        sink.emit(Event::FolderChanged { account: account.to_string(), folder });
    }
}
