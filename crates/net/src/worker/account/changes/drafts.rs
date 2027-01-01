//! An account's worker: drafts saved to the server, and kept on this computer when they can't be
//! (#53). Keeping a draft, the order drafts were handed out in, and the drafts the pool keeps as
//! it stops a worker. How the kept drafts are kept: `drafts/stored.rs`; filed at each
//! connection: `drafts/kept.rs`; MailCraft's own copies of a draft on an IMAP server:
//! `drafts/copies.rs`.

use super::*;

use mailcraft_mime::written_message_id;
use mailcraft_model::MessageKey;

mod copies;
mod kept;
mod stored;
#[cfg(test)]
mod tests;

pub(crate) use kept::KeptDrafts;
use stored::{Digest, Kept};
#[cfg(test)]
pub(crate) use stored::{KEPT_DRAFTS, PENDING_DRAFTS, PendingDraft, kept_raws, sweep as sweep_kept};

/// The order, in this run, in which drafts were handed out to be saved and kept as the newest
/// version of their draft (`Job::KeepDraft`, as MailCraft closes): a save handed out before its
/// draft was kept so, kept as it fails or its worker stops, never replaces it (found in review:
/// saved, written on and closed, and what was written after the save was lost). Kept in memory
/// only: a save made in a later run, or later in this one, is newer, and replaces it (found in
/// review: a mark kept in the file stopped the next run's saves of the draft, and lost them).
#[derive(Default)]
pub(crate) struct DraftOrder {
    next: u64,
    /// Each draft handed out to be saved (its source's hash), and when.
    handed: VecDeque<(u64, u64)>,
    /// Each draft kept as the newest version of itself, and when.
    newest: VecDeque<Newest>,
}

struct Newest {
    account: String,
    message_id: String,
    replaces: Option<MessageKey>,
    at: u64,
}

/// Which draft a version is of, as the drafts' bookkeeping knows it: its Message-ID, and the copy
/// on the server it replaces.
#[derive(Clone, Copy)]
pub(crate) struct DraftId<'a> {
    pub(crate) message_id: &'a str,
    pub(crate) replaces: Option<&'a MessageKey>,
}

impl DraftId<'_> {
    /// Whether `other` is a version of the same draft: it replaces the same copy, or has the same
    /// Message-ID (an empty one matches none).
    pub(crate) fn same(&self, other: &DraftId<'_>) -> bool {
        (self.replaces.is_some() && self.replaces == other.replaces) || (!self.message_id.is_empty() && self.message_id == other.message_id)
    }
}

impl Newest {
    fn draft(&self) -> DraftId<'_> {
        DraftId { message_id: &self.message_id, replaces: self.replaces.as_ref() }
    }
}

/// Drafts handed out and kept as the newest remembered, at most (the oldest forgotten: a save
/// not remembered is kept as it always was).
const MAX_ORDER: usize = 1024;

pub(crate) type Order = Arc<std::sync::Mutex<DraftOrder>>;

/// A draft's source's hash, the same from run to run (a draft kept on this computer is known by it
/// too, [`Digest::hash`]).
pub(crate) fn hash_of(raw: &[u8]) -> u64 {
    Digest::of(raw).hash()
}

impl DraftOrder {
    fn tick(&mut self) -> u64 {
        self.next = self.next.saturating_add(1);
        self.next
    }

    /// A draft handed out to be saved.
    pub(crate) fn handed(order: &Order, raw: &[u8]) {
        let Ok(mut o) = order.lock() else { return };
        let at = o.tick();
        if o.handed.len() >= MAX_ORDER {
            o.handed.pop_front();
        }
        o.handed.push_back((hash_of(raw), at));
    }

    /// When a draft (its source's `hash`) was last handed out to be saved, if this run remembers it.
    fn handed_at(&self, hash: u64) -> Option<u64> {
        self.handed.iter().rev().find(|(h, _)| *h == hash).map(|(_, at)| *at)
    }

    /// Whether a version of `draft` was kept as the newest after `at`.
    fn kept_newest_after(&self, account: &str, at: u64, draft: &DraftId<'_>) -> bool {
        self.newest.iter().any(|n| n.account == account && n.at > at && draft.same(&n.draft()))
    }

    /// Whether a version of `draft` (its source's `hash`) was handed out to be saved before a
    /// version of it was kept as the newest.
    fn older(&self, account: &str, hash: u64, draft: &DraftId<'_>) -> bool {
        self.handed_at(hash).is_some_and(|handed| self.kept_newest_after(account, handed, draft))
    }

    /// Whether `kept`, another version of the draft `filed` (`draft`) kept on this computer, is
    /// older than `filed`, filed just now: handed out to be saved before it (to a worker, or kept
    /// at once with the account offline), or not in this run (kept in an earlier one), and with
    /// no version of the draft kept as the newest since `filed` was handed out. Never when this
    /// run doesn't remember `filed` handed out (a draft read from the kept drafts' file itself).
    /// Both by their sources' hashes.
    fn superseded(&self, account: &str, filed: u64, kept: u64, draft: &DraftId<'_>) -> bool {
        let Some(at) = self.handed_at(filed) else { return false };
        !self.handed_at(kept).is_some_and(|k| k > at) && !self.kept_newest_after(account, at, draft)
    }

    fn kept_newest(&mut self, account: &str, message_id: String, replaces: Option<MessageKey>) {
        let at = self.tick();
        if self.newest.len() >= MAX_ORDER {
            self.newest.pop_front();
        }
        self.newest.push_back(Newest { account: account.to_string(), message_id, replaces, at });
    }
}

/// The kept drafts' file is read and written by more than one thread (an account's old worker
/// keeping what it had still to save while its new one takes them to the server): one at a time.
static PENDING_FILE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn pending_file() -> std::sync::MutexGuard<'static, ()> {
    PENDING_FILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Keep a draft on this computer for the next connection (`newest`: as MailCraft closes, the
/// draft as it was written last). A list that can't be read stops it: saved as just this one, the
/// drafts waiting in it would be lost.
pub(crate) fn keep_draft(
    store: &Store,
    account: &str,
    folder: &str,
    replaces: Option<MessageKey>,
    raw: Vec<u8>,
    newest: bool,
    order: &Order,
) -> Result<()> {
    let _one_at_a_time = pending_file();
    // Another version of the same draft (its Message-ID, or the copy it replaces) is replaced
    // by this one, as is the same one kept twice (MailCraft closing while its save was on the
    // way: kept by both).
    let id = written_message_id(&raw);
    let draft = DraftId { message_id: &id, replaces: replaces.as_ref() };
    // Unless this is a save handed out before the draft was kept as the newest version of itself:
    // older, and that one stays.
    let source = Digest::of(&raw);
    if !newest && order.lock().is_ok_and(|o| o.older(account, source.hash(), &draft)) {
        log::info!("{account}: a save older than the draft kept as MailCraft closed is left");
        return Ok(());
    }
    // Its source written first, then the list; the sources of those it replaces go after that.
    let list = stored::load(store, account)?;
    // A newer version of a draft kept here that replaces no copy (saved again before Drafts was
    // listed, the same draft by its Message-ID) replaces the copy that one was to (found with
    // #327: saved twice offline, the copy on the server before stayed beside the new one).
    let inherited = replaces.clone().or_else(|| list.iter().filter(|k| draft.same(&k.draft())).find_map(|k| k.replaces.clone()));
    let kept = stored::add(store, account, &list, folder, inherited.clone(), &raw, source)?;
    let (gone, mut list): (Vec<Kept>, Vec<Kept>) = list.into_iter().partition(|k| draft.same(&k.draft()));
    let new = kept.id;
    list.push(kept);
    if let Err(e) = stored::save(store, account, &list) {
        stored::forget_sources(store, account, &[new]);
        return Err(e);
    }
    stored::remove_sources(store, account, &gone);
    if newest && let Ok(mut o) = order.lock() {
        o.kept_newest(account, id, inherited);
    }
    Ok(())
}

/// What's said of drafts kept on this computer as an account's connection stopped: where they are.
const KEPT_HERE: &str = "the draft is kept on this computer; it goes to Drafts when the account connects";
/// What's said of a draft kept on this computer as the account's connection before this one is
/// still saving a version of it.
const KEPT_MEANWHILE: &str = "the draft is kept on this computer while the account's previous connection finishes saving it; it goes to Drafts then";

/// A draft handed to an account's worker to save, until its save is said done: by the worker, or
/// by the pool, which keeps it on this computer if it stops the worker first (#53).
pub(crate) struct SaveOnItsWay {
    message_id: String,
    /// Its source's hash, which the worker knows it by.
    hash: u64,
    raw: Vec<u8>,
    folder: String,
    replaces: Option<MessageKey>,
}

/// The pool's and a worker's: what the pool did as it stopped the worker, and the saves handed to
/// the worker, each said done once, by whichever of the two takes it first.
#[derive(Default)]
pub(crate) struct Stopped {
    /// That it did: the account's status, and its folders read again, are its next worker's to
    /// say (or Work Offline's), never this one's (found in review: a save filed after Work Offline
    /// was turned on read Drafts again, and the status bar said the account was online).
    pub(crate) done: AtomicBool,
    saves: std::sync::Mutex<Saves>,
}

/// The saves handed to a worker ([`Stopped`]).
#[derive(Default)]
struct Saves {
    /// Not said done yet, at most [`MAX_ON_ITS_WAY`] (one forgotten past it is the worker's alone
    /// to say).
    on_their_way: VecDeque<SaveOnItsWay>,
    /// Those the pool said done as it stopped the worker, and kept on this computer (or said why
    /// not), by their sources' hashes: the worker leaves them.
    said_by_pool: std::collections::HashSet<u64>,
}

/// Saves on their way to a worker, at most (the oldest forgotten past it).
const MAX_ON_ITS_WAY: usize = 64;

impl Stopped {
    fn saves(&self) -> std::sync::MutexGuard<'_, Saves> {
        self.saves.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Pool {
    /// A draft handed to a worker to save.
    pub(crate) fn save_on_its_way(&self, job: &Job) {
        let Job::SaveDraft { account, raw, folder, replaces } = job else { return };
        let Some(h) = self.workers.get(account) else { return };
        let message_id = written_message_id(raw);
        DraftOrder::handed(&self.order, raw);
        let mut saves = h.stop.saves();
        if saves.on_their_way.len() >= MAX_ON_ITS_WAY {
            saves.on_their_way.pop_front();
        }
        let hash = hash_of(raw);
        saves.on_their_way.push_back(SaveOnItsWay { message_id, hash, raw: raw.clone(), folder: folder.clone(), replaces: replaces.clone() });
    }

    /// An account's worker stopping (working offline, its settings or password changed,
    /// MailCraft closing): the drafts it was handed and hasn't said done with are kept on this
    /// computer now, before a new worker reads what's kept, and said done; the old worker, which
    /// may only notice it's stopped after a whole sync, leaves them be, and says nothing more of
    /// the account ([`Stopped`]). Taken, kept and noted as the pool's while the worker waits to say
    /// any done itself; one the worker has said done is the pool's no more (found in review: taken
    /// off the list only as the window heard it said done, a save filed and said done was kept
    /// again, the worker stopped before the window heard, said done twice, and filed again at the
    /// next connection).
    pub(crate) fn keep_saves_on_their_way(&self, account: &str, stopped: &Stopped) {
        stopped.done.store(true, Ordering::Relaxed);
        let mut said = Vec::new();
        {
            let mut saves = stopped.saves();
            for s in std::mem::take(&mut saves.on_their_way) {
                saves.said_by_pool.insert(s.hash);
                let error = keep_draft(&self.store, account, &s.folder, s.replaces, s.raw, false, &self.order).err().map(|e| e.to_string());
                said.push((s.message_id, error));
            }
        }
        let kept_here = said.iter().any(|(_, error)| error.is_none());
        for (message_id, error) in said {
            self.sink.emit(Event::DraftSaved { account: account.to_string(), message_id, error });
        }
        // Said where it went, after the saves' ends ("Saved in Drafts" alone would be wrong).
        if kept_here {
            self.sink.emit(Event::DraftNotice { account: account.to_string(), message: KEPT_HERE.into() });
        }
    }

    /// An account removed: what was on its way goes with it.
    pub(crate) fn forget_saves(&self, account: &str) {
        if let Some(h) = self.workers.get(account) {
            h.stop.saves().on_their_way.clear();
        }
    }
}

/// How a save handed to a worker went, short of failing.
enum Saving {
    /// Filed: where, and whether that folder was made for it; being filed until it's kept on
    /// this computer no more.
    Filed((String, bool), Filed),
    /// Left to the pool, which kept it as it stopped this worker (found once connected: the
    /// connecting can take long).
    LeftToPool,
    /// Another worker is filing a version of it: the account's connection before this one, or
    /// after it (which read it as kept).
    Elsewhere,
}

/// What's done once a save handed to a worker went as it went ([`Worker::save_draft`]): one way
/// each, whatever the order they're looked at in ([`Outcome::of`]).
enum Outcome {
    /// The pool kept it as it stopped this worker, and said so: left to it. With why this
    /// worker's own filing failed, when it did.
    LeftToPool(Option<NetError>),
    /// Its account removed meanwhile: nothing of it written again, nor said. With why it wasn't
    /// filed, when it wasn't.
    Removed(Option<NetError>),
    /// Filed: where, and whether that folder was made for it; being filed until it's kept on this
    /// computer no more.
    Filed((String, bool), Filed),
    /// Another worker is filing a version of it: kept on this computer meanwhile.
    KeepMeanwhile,
    /// Not filed, and this worker's to say: kept on this computer, filed when the account
    /// connects.
    Failed(NetError),
}

impl Outcome {
    /// How a save went (`r`), given whether it's this worker's to say done (`ours`: the pool
    /// didn't say it first) and whether its account was removed meanwhile (asked only of a save
    /// filed, or failed and ours).
    fn of(r: Result<Saving>, ours: bool, removed: impl FnOnce() -> bool) -> Outcome {
        match (r, ours) {
            (Ok(Saving::LeftToPool), _) | (Ok(Saving::Elsewhere), false) => Outcome::LeftToPool(None),
            (Ok(Saving::Elsewhere), true) => Outcome::KeepMeanwhile,
            (Err(e), false) => Outcome::LeftToPool(Some(e)),
            (Ok(Saving::Filed(filed, being_filed)), _) => {
                if removed() {
                    Outcome::Removed(None)
                } else {
                    Outcome::Filed(filed, being_filed)
                }
            }
            (Err(e), true) => {
                if removed() {
                    Outcome::Removed(Some(e))
                } else {
                    Outcome::Failed(e)
                }
            }
        }
    }
}

impl Worker {
    /// Save a draft handed to this worker on the server ([`Job::SaveDraft`]), and say how that
    /// went (#53): saved; or kept on this computer, to be saved when the account connects; or,
    /// kept nowhere, why, for the session to give the message back.
    pub(super) fn save_draft(&mut self, raw: Vec<u8>, folder: String, replaces: Option<MessageKey>) {
        let (message_id, source) = (written_message_id(&raw), Digest::of(&raw));
        let hash = source.hash();
        // Not connected, and not to connect again yet (a connection failed a moment ago, or the
        // sign-in was refused): kept on this computer for the next connection, as offline. Its
        // own connection would ignore the wait (found in review: with a kept draft that dropped
        // each connection, every save connected again at once, 605 sign-ins in 6 s).
        if self.conn.is_none() && (self.auth_failed || Instant::now() < self.next_attempt) {
            if !self.says_done(hash) {
                self.left_to_pool();
                return;
            }
            let Some(kept) = self.keep_here(&folder, replaces, raw) else {
                log::info!("{}: a draft of an account removed isn't kept", self.acc.id);
                return;
            };
            let error = kept.err().map(|k| format!("the account isn't connected, and this computer couldn't keep it: {k}"));
            let kept = error.is_none();
            self.sink.emit(Event::DraftSaved { account: self.id(), message_id, error });
            if kept {
                self.kept.waiting.insert(hash);
                self.draft_notice(KEPT_HERE);
            }
            return;
        }
        let connected = self.connect();
        // Connected for this save: the drafts kept on this computer, older, go first. Once one
        // has failed in this run (it may drop each connection), only the versions of this draft do.
        if connected.is_ok() {
            self.queue_kept_drafts();
            if !self.kept.goes_ahead(&message_id, replaces.as_ref()) {
                self.queue.push_front(Job::SaveDraft { account: self.id(), raw, folder, replaces });
                return;
            }
        }
        // Whether a failure is the filing's own (not the connection's).
        let filing = connected.is_ok();
        // Filed once no other worker is filing a version of it, the pool's keeping looked at
        // after that.
        let r = connected.and_then(|()| {
            let Some(being_filed) = Filing::begin(&self.filing, &self.acc.id, hash, &message_id) else { return Ok(Saving::Elsewhere) };
            if self.pool_said(hash) {
                return Ok(Saving::LeftToPool);
            }
            self.file_draft(&folder, replaces.clone(), &raw, &message_id, false).map(|filed| Saving::Filed(filed, being_filed))
        });
        // This worker's to say done from here, unless the pool said it first, as it stopped this
        // worker; taken before the draft is kept, or kept no more, so the pool never keeps it after.
        let ours = self.says_done(hash);
        match Outcome::of(r, ours, || self.removed()) {
            Outcome::LeftToPool(None) => self.left_to_pool(),
            // Failed once the pool had kept it: kept already, and said so.
            Outcome::LeftToPool(Some(e)) => log::info!("{}: a draft the pool kept wasn't saved here: {e}", self.acc.id),
            Outcome::Removed(None) => log::info!("{}: a draft of an account removed was saved", self.acc.id),
            // Nothing to keep it for.
            Outcome::Removed(Some(e)) => log::info!("{}: a draft of an account removed isn't kept: {e}", self.acc.id),
            Outcome::KeepMeanwhile => self.keep_meanwhile(&folder, replaces, raw, message_id, hash),
            // Filed: said done, unless the pool kept it and said so as it stopped this worker; kept
            // on this computer no more either way (the next worker set it aside, and leaves it).
            Outcome::Filed(filed, being_filed) => {
                if ours {
                    self.sink.emit(Event::DraftSaved { account: self.id(), message_id: message_id.clone(), error: None });
                }
                self.draft_filed(&source, replaces.as_ref(), &message_id, filed, being_filed);
            }
            Outcome::Failed(e) => {
                // Not lost: kept on this computer and saved when the account connects.
                // Neither kept: the session gives the message back to be written, saying
                // both reasons (#53). One notice either way: the connection's own trouble
                // still goes to its status.
                let error = self
                    .keep_here(&folder, replaces, raw)
                    .and_then(|r| r.err())
                    .map(|k| format!("{e}; and this computer couldn't keep it either: {k}"));
                let kept = error.is_none();
                self.sink.emit(Event::DraftSaved { account: self.id(), message_id, error });
                // Said after the save's end, so it's the last word on it.
                if kept {
                    self.draft_notice(format!(
                        "the draft couldn't be saved to the server ({e}); it's kept on this computer and saved there when the account connects"
                    ));
                }
                // Its own filing failed (it may be what drops the connection): kept now, it's
                // tried again after a wait of its own, as a kept draft that failed is, and said
                // no more; a connection it dropped is made again at once.
                if filing && kept {
                    self.kept.note_failed(hash);
                    self.filing_failed(e);
                    return;
                }
                if kept {
                    self.kept.waiting.insert(hash);
                }
                if e.is_fatal() || matches!(e, NetError::Auth(_)) {
                    self.failed(e);
                } else {
                    log::warn!("{}: {e}", self.acc.id);
                }
            }
        }
    }

    /// Where a draft whose save it just said done went, kept on this computer: said after the
    /// save's end, as its own event (the session says it, unless it saved that draft on its own).
    fn draft_notice(&self, message: impl Into<String>) {
        self.sink.emit(Event::DraftNotice { account: self.id(), message: message.into() });
    }

    /// A save the pool said done as it stopped this worker, keeping it on this computer: its own.
    fn left_to_pool(&self) {
        log::info!("{}: a draft the pool kept as it stopped this connection is left to it", self.acc.id);
    }

    /// A save of a draft another worker is filing a version of (the account's connection started
    /// again as it did): kept on this computer and set aside, filed once that filing ends, and
    /// said kept, so the message held for it goes; or, kept nowhere, why.
    fn keep_meanwhile(&mut self, folder: &str, replaces: Option<MessageKey>, raw: Vec<u8>, message_id: String, hash: u64) {
        let Some(kept) = self.keep_here(folder, replaces, raw) else {
            log::info!("{}: a draft of an account removed isn't kept", self.acc.id);
            return;
        };
        let error = kept.err().map(|k| format!("the account's previous connection is saving this draft, and this computer couldn't keep it: {k}"));
        let kept = error.is_none();
        self.sink.emit(Event::DraftSaved { account: self.id(), message_id: message_id.clone(), error });
        if kept {
            self.kept.aside.push(&self.acc.id, hash, &message_id);
            self.draft_notice(KEPT_MEANWHILE);
        }
    }

    /// File a draft in `folder` on the server, replacing the copy it replaces, and MailCraft's own
    /// copies of it there already where they may be (`again`: a draft kept on this computer, its
    /// save maybe there too; or one that replaces no copy known): the folder it went in, and
    /// whether that was made for it.
    pub(super) fn file_draft(
        &mut self,
        folder: &str,
        replaces: Option<MessageKey>,
        raw: &[u8],
        message_id: &str,
        again: bool,
    ) -> Result<(String, bool)> {
        if let Some(Conn::Pop) = self.conn.as_ref() {
            let flags = mailcraft_model::Flags { draft: true, seen: true, ..Default::default() };
            let (store, id) = (&self.store, &self.acc.id);
            self.store
                .while_kept(id, self.removals, || -> Result<()> {
                    crate::pop::file_locally(store, id, folder, raw, flags, now())?;
                    if let Some(old) = replaces {
                        store.apply_op(id, &Op::Expunge { keys: vec![old] })?;
                    }
                    Ok(())
                })
                .ok_or_else(|| NetError::Closed("the account was removed".into()))??;
            return Ok((folder.to_string(), false));
        }
        // An API server's earlier copies of the same draft (#462): filed by a save the session
        // didn't know of yet (Drafts not listed after it), so the next save replaced nothing, and
        // a copy stayed in Drafts after the message was sent. Looked for where IMAP's are, below.
        let api = matches!(self.conn, Some(Conn::Jmap(_) | Conn::Graph(_) | Conn::Ews(_)));
        let found = if api { self.drafts_there(folder) } else { None };
        let folder = found.as_deref().unwrap_or(folder);
        let earlier = if api && (again || replaces.is_none()) { self.listed_copies(folder, message_id, replaces.as_ref()) } else { Vec::new() };
        if let Some(r) = self.conn.as_mut().and_then(|c| c.file_api_draft(&self.jstate, folder, raw, replaces.as_ref())) {
            r?;
            // Only the replaced copy's failure is the filing's, as on IMAP ([`Self::remove_copies`]).
            if !earlier.is_empty()
                && let Some(c) = self.conn.as_mut()
                && let Err(e) = c.apply_remote(&self.jstate, &Op::Expunge { keys: earlier }, None)
            {
                log::info!("{}: an earlier copy of a draft stays: {e}", self.acc.id);
            }
            return Ok((folder.to_string(), false));
        }
        // A server without Drafts gets one, as it gets Sent Items: once its folders are known
        // (those listed here before, when this connection hasn't listed them).
        if self.folders.is_empty()
            && let Ok(listed) = self.store.load_folders(&self.acc.id)
        {
            self.folders = listed;
        }
        let mut filed = folder.to_string();
        let missing = !self.folders.is_empty() && !self.folders.iter().any(|f| f.path == folder);
        if missing && FolderRole::from_name(folder, None) == FolderRole::Drafts {
            filed = self.role_folder(FolderRole::Drafts, "Drafts")?.unwrap_or(filed);
        }
        let trash = self.folders.iter().find(|f| f.role == FolderRole::Trash).map(|f| f.path.clone());
        // MailCraft's own copies of the same draft there already (its save got there before
        // MailCraft closed, and it was kept too): replaced by this one, as the copy it replaces.
        // Looked for only where they may be, not at every save of a draft whose copy is known
        // (found in review: the copy replaced was taken for one, and went to Trash at each save).
        let own = if again || replaces.is_none() { self.copies_of(&filed, message_id, replaces.as_ref()) } else { Vec::new() };
        // Its copy marked as MailCraft's, and remembered so before it goes: the server may keep
        // it without its answer getting here (the connection lost, MailCraft closed meanwhile),
        // and the draft, kept here, is filed again (found in review: twice in Drafts). Remembered
        // for a filing that failed, it matches no copy there.
        let mark = copies::new_mark();
        let copy = match mark.as_deref() {
            Some(mark) => {
                self.filed_draft(message_id, mark);
                std::borrow::Cow::Owned(copies::marked(raw, mark))
            }
            None => std::borrow::Cow::Borrowed(raw),
        };
        let (filed, made) = self.file_in(&filed, FolderRole::Drafts, "\\Draft \\Seen", &copy)?;
        self.remove_copies(&own, replaces, trash.as_deref())?;
        Ok((filed, made))
    }

    /// Where the API server has Drafts, when it has no `folder`: its folders not listed yet, or
    /// Drafts under another name there (an account moved to Microsoft Graph files the drafts it
    /// kept over IMAP before its first sync). `None`: `folder` it is.
    fn drafts_there(&mut self, folder: &str) -> Option<String> {
        let there = |w: &Self| w.folders.iter().find(|f| f.role == FolderRole::Drafts && w.jstate.mailbox(&f.path).is_ok()).map(|f| f.path.clone());
        if self.jstate.mailbox(folder).is_ok() {
            return None;
        }
        there(self).or_else(|| {
            self.relist_as(self.main.is_some());
            there(self)
        })
    }

    /// The copies of a draft (its Message-ID) in `folder` on an API server, as this computer last
    /// listed it (each filing lists it again), but the copy the filing replaces (`but`): its own,
    /// as the session finds the copy it sends from Drafts by its Message-ID. Sixteen at most.
    fn listed_copies(&self, folder: &str, message_id: &str, but: Option<&MessageKey>) -> Vec<MessageKey> {
        if message_id.is_empty() {
            return Vec::new();
        }
        let Ok(listed) = self.store.load_folder(&self.acc.id, folder) else { return Vec::new() };
        listed
            .messages
            .iter()
            .filter(|m| mailcraft_model::thread::norm_id(&m.message_id) == message_id && Some(&m.key) != but)
            .map(|m| m.key.clone())
            .take(16)
            .collect()
    }

    /// A draft filed on the server (`source`: what it is; `filed`: where, and whether that folder
    /// was made for it): kept on this computer no more, nor an older version of it, and then filed
    /// (`being_filed` ended, for another worker that set it aside); the folder read again.
    fn draft_filed(&mut self, source: &Digest, replaces: Option<&MessageKey>, message_id: &str, (folder, made): (String, bool), being_filed: Filed) {
        self.kept_no_more(source, replaces, message_id);
        drop(being_filed);
        // Stopped meanwhile: the folders are the next connection's to read.
        if self.stopped() {
            return;
        }
        if made {
            self.relist();
        }
        self.sync_filed(&folder);
    }

    /// A draft filed: kept on this computer no more, nor another version of it kept there that's
    /// older ([`DraftOrder::superseded`]), which would replace it on the server at the next
    /// connection. A newer one stays, to replace it.
    fn kept_no_more(&mut self, source: &Digest, replaces: Option<&MessageKey>, message_id: &str) {
        let account = self.id();
        let draft = DraftId { message_id, replaces };
        let (store, order, queued) = (&self.store, &self.order, &mut self.kept.queued);
        // The account, then the file, then the order, as a draft is kept ([`Self::keep_here`]).
        let written = store.while_kept(&account, self.removals, || -> Result<()> {
            let _one_at_a_time = pending_file();
            let order = order.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let goes =
                |d: &Kept| d.source == *source || (draft.same(&d.draft()) && order.superseded(&account, source.hash(), d.source.hash(), &draft));
            queued.retain(|d| !goes(d));
            // The list written first, then the sources of those gone from it.
            let (gone, left): (Vec<Kept>, Vec<Kept>) = stored::load(store, &account)?.into_iter().partition(|d| goes(d));
            if !gone.is_empty() {
                stored::save(store, &account, &left)?;
                stored::remove_sources(store, &account, &gone);
            }
            Ok(())
        });
        if let Some(Err(e)) = written {
            log::warn!("{account}: a draft filed is still kept on this computer: {e}");
        }
    }

    /// Stopped with drafts still to be saved: each is kept on this computer, saved to the server
    /// when the account connects, and said done, so the message held for it goes; one that can't
    /// be kept is said so, and the message comes back (#53). Those the pool kept as it stopped
    /// this worker are left to it, and those read from the kept drafts' file stay there.
    /// A message still to be sent waits in the Outbox.
    pub(crate) fn keep_unsaved_drafts(&mut self, rx: &Receiver<Job>) {
        self.drain(rx);
        let mut kept_here = false;
        for job in std::mem::take(&mut self.queue) {
            // Mail that was to be copied here stays where it is, and that's said: unanswered,
            // it couldn't be moved again until MailCraft started again.
            if let Job::FileCopies { account, folder, mail, moved, .. } = job {
                let failed = mail.into_iter().map(|(k, _)| (k, "the account's connection stopped first".to_string())).collect();
                self.sink.emit(Event::CopiesFiled { account, folder, done: Vec::new(), failed, moved });
                continue;
            }
            // Handed over by the second connection as this one stopped (found in the thirty-second
            // review: unanswered, a message closed while it was being sent was lost).
            if let Job::Send { id, raw, from, recipients, sent_folder, .. } = job {
                self.keep_unsent(id, &raw, &from, &recipients, sent_folder, &NetError::Refused("the account's connection stopped first".into()));
                continue;
            }
            let Job::SaveDraft { raw, folder, replaces, .. } = job else { continue };
            if !self.says_done(hash_of(&raw)) {
                continue;
            }
            let message_id = written_message_id(&raw);
            let Some(kept) = self.keep_here(&folder, replaces, raw) else {
                log::info!("{}: a draft of an account removed isn't kept", self.acc.id);
                continue;
            };
            let error = kept.err().map(|e| e.to_string());
            kept_here |= error.is_none();
            self.sink.emit(Event::DraftSaved { account: self.id(), message_id, error });
        }
        if kept_here {
            self.draft_notice(KEPT_HERE);
        }
    }

    /// Keep a draft this worker couldn't save on this computer, unless its account was removed
    /// since the worker started (`None`): an account added again later by the same name would
    /// have it (found in review).
    fn keep_here(&self, folder: &str, replaces: Option<MessageKey>, raw: Vec<u8>) -> Option<Result<()>> {
        self.store.while_kept(&self.acc.id, self.removals, || keep_draft(&self.store, &self.acc.id, folder, replaces, raw, false, &self.order))
    }

    /// Whether this worker's account was removed since it started.
    pub(crate) fn removed(&self) -> bool {
        self.store.while_kept(&self.acc.id, self.removals, || ()).is_none()
    }

    /// Whether the pool said a save handed to this worker (its source's `hash`) done as it stopped
    /// the worker, and kept it on this computer (or said why not).
    fn pool_said(&self, hash: u64) -> bool {
        self.stop.saves().said_by_pool.contains(&hash)
    }

    /// Whether this worker says a save handed to it (its source's `hash`) done: taken off the
    /// saves on their way to it, so the pool never keeps it again as it stops the worker, nor says
    /// it done too. Not when the pool did so first.
    fn says_done(&self, hash: u64) -> bool {
        let mut saves = self.stop.saves();
        if let Some(i) = saves.on_their_way.iter().position(|s| s.hash == hash) {
            saves.on_their_way.remove(i);
            return true;
        }
        !saves.said_by_pool.contains(&hash)
    }

    /// Whether what waits for the account (its Outbox, its changes) is another connection's now:
    /// this one stopped, or its account removed, or moved under the same id (found in the
    /// thirty-third review: a message Microsoft Graph was sending was sent again over SMTP).
    pub(crate) fn let_go_of(&self) -> bool {
        self.stopped() || self.removed()
    }

    /// Whether the pool has stopped this worker ([`Stopped`]).
    pub(crate) fn stopped(&self) -> bool {
        self.stop.done.load(Ordering::Relaxed)
    }
}
