//! What JMAP sync keeps between runs (states, ids), and messages' summaries from their properties.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

/// What an account keeps between syncs: the numbers given to message ids, and the mailbox id
/// behind each folder path.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub(super) next: u32,
    #[serde(default)]
    pub(super) ids: HashMap<String, u32>,
    #[serde(default)]
    pub mailboxes: BTreeMap<String, String>,
    /// Messages a search of the server found in each folder (issue #4), kept there past the
    /// newest window while the server has them there.
    #[serde(default)]
    pub found: BTreeMap<String, Vec<u32>>,
    /// Microsoft Graph's delta links (issue #460), by folder id: asked, each says what changed
    /// in its folder since the last ask.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deltas: BTreeMap<String, String>,
    /// Microsoft Graph's flagged messages whose reminder the server couldn't say (busy), by
    /// folder id: asked again at the folder's next sync, as no delta round says them again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reminders_left: BTreeMap<String, BTreeSet<String>>,
    /// The folders (their ids) whose categories are the server's (issue #568): a folder synced by
    /// a version that kept them here alone has its own sent there first.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub categorized: BTreeSet<String>,
    /// Categories put on messages here before the server kept them that it won't take (a mailbox
    /// only to be read), by the message's number: they stay on this computer.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub categories_here: BTreeMap<u32, BTreeSet<String>>,
    /// First delta rounds of whole folders that stopped on the way (issue #499), by folder id:
    /// gone on with on this run, begun again on the next.
    #[serde(skip)]
    pub rounds: HashMap<String, Round>,
    /// The server refused a delta query on this run: its folders are listed whole.
    #[serde(skip)]
    pub delta_refused: bool,
    #[serde(skip)]
    pub(super) numbers: HashMap<u32, String>,
    /// Numbers given since the state was last kept ([`State::save_list`]).
    #[serde(skip)]
    unkept: bool,
    /// Set once another holder of the account's state has taken over ([`State::until`]).
    #[serde(skip)]
    taken_over: Option<Arc<AtomicBool>>,
}

/// A delta round read in part, all it said so far in the folder's list.
#[derive(Clone, Debug, Default)]
pub struct Round {
    /// The address of its next page.
    pub next: String,
    /// The ids of the messages it said.
    pub said: HashSet<String>,
}

/// Messages a folder's search of the server brings in, at most.
pub const FOUND_MAX: usize = 500;

pub(super) const STATE_DOC: &str = "jmap.json";

impl State {
    pub fn load(store: &Store, account: &str) -> State {
        let mut s: State = store.load_account_doc(account, STATE_DOC).unwrap_or_default();
        s.numbers = s.ids.iter().map(|(k, v)| (*v, k.clone())).collect();
        s.next = s.next.max(s.numbers.keys().max().copied().unwrap_or(0));
        s
    }

    /// Nothing of this state is kept once `taken_over` is set: an account's worker started again
    /// (its settings changed) goes on from the state on disk while the one before it ends its
    /// sync. Both gave the next numbers, to different messages, and each kept its own over the
    /// other's: messages opened with another's text.
    pub fn until(&mut self, taken_over: Arc<AtomicBool>) {
        self.taken_over = Some(taken_over);
    }

    fn is_taken_over(&self) -> bool {
        self.taken_over.as_ref().is_some_and(|t| t.load(Ordering::Acquire))
    }

    pub fn save(&self, store: &Store, account: &str) -> Result<()> {
        if self.is_taken_over() {
            return Ok(());
        }
        Ok(store.save_account_doc(account, STATE_DOC, self)?)
    }

    /// The number standing for a message id (given on first sight).
    pub fn number(&mut self, id: &str) -> u32 {
        if let Some(n) = self.ids.get(id) {
            return *n;
        }
        self.next = self.next.saturating_add(1);
        self.ids.insert(id.to_string(), self.next);
        self.numbers.insert(self.next, id.to_string());
        self.unkept = true;
        self.next
    }

    /// `fs` kept as `folder`'s list, the numbers given its messages kept first when any is new:
    /// a list (and the sources downloaded under its numbers) is never kept with numbers the
    /// state on disk doesn't have. Found in use: MailCraft closed while a sync downloaded, the
    /// list kept and the state not, the next start gave those numbers to other messages, and
    /// thousands of messages opened with another's text. Refused once another holds the account's
    /// state ([`State::until`]).
    pub fn save_list(&mut self, store: &Store, account: &str, folder: &str, fs: &FolderState) -> mailcraft_store::Result<()> {
        if self.unkept && !self.is_taken_over() {
            store.save_account_doc(account, STATE_DOC, &*self)?;
            self.unkept = false;
        }
        self.save_same(store, account, folder, fs)
    }

    /// [`State::save_list`] for a list with no new number since it was last kept, as its sources
    /// come: refused the same way, or the one before put its older list over the next one's.
    pub fn save_same(&self, store: &Store, account: &str, folder: &str, fs: &FolderState) -> mailcraft_store::Result<()> {
        if self.is_taken_over() {
            return Err(mailcraft_store::StoreError::Busy { path: format!("{account}/{STATE_DOC}") });
        }
        store.save_folder(account, folder, fs)
    }

    /// The number a message id was given, if any (none given here).
    pub fn number_of(&self, id: &str) -> Option<u32> {
        self.ids.get(id).copied()
    }

    pub fn id(&self, n: u32) -> Option<&str> {
        self.numbers.get(&n).map(String::as_str)
    }

    /// The mailbox id behind a folder path.
    pub fn mailbox(&self, path: &str) -> Result<&str> {
        self.mailboxes.get(path).map(String::as_str).ok_or_else(|| Error::No(format!("there is no folder {} on the server", utf7::decode(path))))
    }

    /// The parent mailbox id (`None` at the top) and the leaf name of a folder path (JMAP's, and
    /// the Exchange transports', which number their folders the same way).
    pub fn split_path(&self, path: &str) -> Result<(Option<String>, String)> {
        match path.rsplit_once('/') {
            Some((parent, leaf)) => Ok((Some(self.mailbox(parent)?.to_string()), utf7::decode(leaf))),
            None => Ok((None, utf7::decode(path))),
        }
    }

    /// Forget numbers no cached message uses any more.
    pub fn prune(&mut self, keep: &std::collections::HashSet<u32>) {
        self.ids.retain(|_, n| keep.contains(n));
        self.numbers.retain(|n, _| keep.contains(n));
        for v in self.found.values_mut() {
            v.retain(|n| keep.contains(n));
        }
        self.found.retain(|_, v| !v.is_empty());
    }

    /// Whether a search of the server found this message in this folder (kept past the window).
    pub fn was_found(&self, folder: &str, n: u32) -> bool {
        self.found.get(folder).is_some_and(|v| v.contains(&n))
    }

    /// What a folder's search of the server found, added to what earlier ones did (the newest
    /// finds first, [`FOUND_MAX`] at most), as IMAP keeps what it fetches.
    pub fn add_found(&mut self, folder: &str, found: &[u32]) {
        if found.is_empty() || (self.found.len() >= 1000 && !self.found.contains_key(folder)) {
            return;
        }
        let v = self.found.entry(folder.to_string()).or_default();
        let mut next: Vec<u32> = found.to_vec();
        next.extend(v.iter().filter(|n| !found.contains(n)));
        next.truncate(FOUND_MAX);
        *v = next;
    }

    /// Keep, of a folder's finds, those its server still has there.
    pub fn keep_found(&mut self, folder: &str, still: impl Fn(u32) -> bool) {
        if let Some(v) = self.found.get_mut(folder) {
            v.retain(|n| still(*n));
            if v.is_empty() {
                self.found.remove(folder);
            }
        }
    }

    /// The server ids of a folder's cached messages that are there only because a search found
    /// them (out of the newest window `wanted`): to check they're still there, and their flags.
    pub fn found_outside(&self, folder: &str, cached: &[SharedSummary], wanted: &HashMap<u32, Flags>) -> Vec<String> {
        cached
            .iter()
            .filter(|m| !wanted.contains_key(&m.key.uid) && self.was_found(folder, m.key.uid))
            .filter_map(|m| self.id(m.key.uid).map(str::to_string))
            .collect()
    }
}

/// How a folder sync goes.
#[derive(Clone, Copy, Debug)]
pub struct SyncOptions {
    /// How many of the newest messages the first sync of a folder fetches.
    pub window: usize,
    /// How many of the newest message sources to keep downloaded.
    pub prefetch: usize,
    /// Sources larger than this are only downloaded when opened.
    pub prefetch_max_bytes: u32,
    /// The most sources one folder sync downloads ahead ([`PREFETCH_PER_SYNC`]; the tests take
    /// fewer, so they wait on tens of messages, not thousands).
    pub ahead_per_sync: usize,
    /// One folder sync stops downloading ahead once it has this many bytes
    /// ([`AHEAD_BYTES_PER_SYNC`]), the rest left to the next sync.
    pub ahead_bytes_per_sync: u64,
    /// The folder's list is whole already and this sync is for the next sources downloaded ahead
    /// (Exchange): only the newest are listed, for mail come meanwhile, and nothing is taken out
    /// of the list for not being in it. A whole listing of a big folder takes half an hour on
    /// Graph; before each thousand downloaded, it held a mailbox's download for days. What was
    /// removed on the server goes with the next whole listing.
    pub newest_only: bool,
}

impl Default for SyncOptions {
    fn default() -> Self {
        SyncOptions {
            window: 1000,
            prefetch: 40,
            prefetch_max_bytes: mailcraft_model::OFFLINE_MB << 20,
            ahead_per_sync: PREFETCH_PER_SYNC,
            ahead_bytes_per_sync: AHEAD_BYTES_PER_SYNC,
            newest_only: false,
        }
    }
}

/// The most sources one folder sync downloads ahead, so a folder of every message kept offline
/// doesn't hold new mail back for hours the first time: when that many came, the folder is synced
/// again at once for the next ones ([`SyncReport::more_ahead`]) till all are here.
pub const PREFETCH_PER_SYNC: usize = 1000;

/// The most bytes one folder sync downloads ahead: a thousand messages of 20 MB were 20 GB in one
/// sync, which a message opened or Work offline waited behind. Past it, the folder is synced
/// again for the rest ([`SyncReport::more_ahead`]), after the jobs waiting by then.
pub const AHEAD_BYTES_PER_SYNC: u64 = 200 << 20;

impl SyncOptions {
    /// File › Options › Mail's offline settings as these options: the newest `offline` messages
    /// downloaded ahead ([`OFFLINE_ALL`](mailcraft_model::OFFLINE_ALL): every one, mail with files
    /// too), each of up to `offline_mb` megabytes (0: any size). Never past what a source may be
    /// ([`MAX_BLOB`](crate::MAX_BLOB)).
    pub fn with_offline(self, offline: u32, offline_mb: u32) -> SyncOptions {
        let prefetch = if offline == mailcraft_model::OFFLINE_ALL { usize::MAX } else { usize::try_from(offline).unwrap_or(usize::MAX) };
        let most = u32::try_from(crate::MAX_BLOB).unwrap_or(u32::MAX);
        let bytes = if offline_mb == 0 { most } else { offline_mb.saturating_mul(1 << 20).min(most) };
        SyncOptions { prefetch, prefetch_max_bytes: bytes, ..self }
    }

    /// Downloading ahead, the folder is saved and shown again after this many sources, a tenth
    /// of one sync's (a hundred of a thousand): what came is read and searched while the rest
    /// come (a first sync of every message showed an empty folder till they all had).
    /// Never 0, which the count is divided by.
    pub fn shown_every(&self) -> usize {
        (self.ahead_per_sync / 10).max(1)
    }

    /// Whether every kept message is downloaded ahead ([`SyncOptions::with_offline`]).
    pub fn keeps_every_message(&self) -> bool {
        self.prefetch == usize::MAX
    }
}

/// What a folder sync does with what it saves before it ends: the folder's new list, then its
/// sources as they come ([`SyncOptions::shown_every`]).
pub trait Midway {
    /// Before each save: the changes made here that the server doesn't have yet put back over
    /// the folder (RFC 4549), so what's saved and shown has them. A message moved or read here
    /// came back, or showed unread, while a long download ahead went on.
    fn waiting(&mut self, fs: &mut FolderState);
    /// The save after [`Midway::waiting`] went through: what the changes took out of the list
    /// can go (their sources). Never called for a save that failed.
    fn saved(&mut self);
    /// What's saved is worth showing.
    fn shown(&mut self);
    /// How far the sync has come ([`progress_of`]): once the folder's list is saved, and every
    /// [`SyncOptions::shown_every`] sources downloaded ahead.
    fn progress(&mut self, _: SyncProgress) {}
    /// Whether to go on downloading ahead, asked before each source: not once it was cancelled,
    /// or the account's worker stopped (a batch is up to 200 MB, minutes on a slow line).
    fn going_on(&self) -> bool {
        true
    }
}

/// How far a folder's sync has come, but the server's total (the sync sets it when it knows it):
/// its list here, those of it to be downloaded ahead (`ahead` says which, of the newest
/// [`SyncOptions::prefetch`]) and how many of those are.
pub fn progress_of(store: &Store, fs: &FolderState, opts: &SyncOptions, ahead: impl Fn(&Summary) -> bool) -> SyncProgress {
    let (mut meant, mut downloaded) = (0u32, 0u32);
    for m in fs.messages.iter().take(opts.prefetch).filter(|m| ahead(m)) {
        meant = meant.saturating_add(1);
        if store.has_body(&m.key) {
            downloaded = downloaded.saturating_add(1);
        }
    }
    SyncProgress { listed: u32::try_from(fs.messages.len()).unwrap_or(u32::MAX), total: 0, downloaded, ahead: meant }
}

/// `so_far` counted again from the folder's list when a save took messages out of it (changes
/// made here meanwhile, put back over it): those downloaded and removed were still counted
/// (found in review). Only then: each count asks the disk for every message's source.
pub fn progress_again(store: &Store, fs: &FolderState, opts: &SyncOptions, ahead: impl Fn(&Summary) -> bool, so_far: &mut SyncProgress) {
    if u32::try_from(fs.messages.len()).ok() != Some(so_far.listed) {
        *so_far = SyncProgress { total: so_far.total, ..progress_of(store, fs, opts, ahead) };
    }
}

/// How many of a folder's `total` on the server a sync lists: as many as its window keeps.
pub fn to_list(total: u32, opts: &SyncOptions) -> u32 {
    total.min(u32::try_from(opts.window).unwrap_or(u32::MAX))
}

/// Showing alone, nothing waiting (the tests', the CLI's).
impl<F: FnMut()> Midway for F {
    fn waiting(&mut self, _: &mut FolderState) {}

    fn saved(&mut self) {}

    fn shown(&mut self) {
        self()
    }
}

/// What a folder sync changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub new: usize,
    pub changed: usize,
    pub removed: usize,
    pub total: u32,
    pub unread: u32,
    /// The cache was emptied because UIDVALIDITY changed.
    pub reset: bool,
    /// Message sources downloaded ahead (their summaries filled in, their words searchable).
    pub fetched: usize,
    /// More are to be downloaded ahead than one sync takes ([`PREFETCH_PER_SYNC`], or
    /// [`AHEAD_BYTES_PER_SYNC`]), and some came this time, or (Exchange) more of the window is to
    /// be listed than this sync did: the folder is synced again at once for the next ones.
    pub more_ahead: bool,
    /// (Exchange) More of the window is to be listed than this sync did: the next sync lists
    /// the next part, not only the newest ([`SyncOptions::newest_only`]).
    pub more_listed: bool,
}

impl SyncReport {
    pub fn touched(&self) -> bool {
        self.new + self.changed + self.removed + self.fetched > 0 || self.reset
    }
}

/// Fill in what only the full source tells (preview, attachments, size).
pub fn fill_from_source(m: &mut Summary, raw: &[u8]) {
    let full = mime::summary_from_full(raw, m.key.clone(), m.flags.clone(), m.size, m.date);
    m.preview = full.preview;
    m.has_attachments = full.has_attachments;
    // Entries built from a Graph listing carry no References or List-Id: take them now.
    let threaded = !m.in_reply_to.is_empty() || !m.references.is_empty();
    if !threaded {
        (m.in_reply_to, m.references) = (full.in_reply_to, full.references);
    }
    m.bulk = m.bulk || full.bulk;
    if m.list_id.is_empty() {
        m.list_id = full.list_id;
    }
    m.reaction = full.reaction;
    // A draft's header as Graph and EWS list it may leave out the message it forwards.
    if !full.forward_of.is_empty() {
        m.forward_of = full.forward_of;
    }
    m.importance = if m.importance != 0 { m.importance } else { full.importance };
    // A meeting's mail, as its calendar says (its header alone often doesn't, issue #424).
    if !full.meeting.is_none() {
        m.meeting = full.meeting;
    }
    if m.size == 0 {
        m.size = u32::try_from(raw.len()).unwrap_or(u32::MAX);
    }
}

/// A message's source just downloaded, kept: cached, and its summary in its folder's list filled
/// from it and saved. The summary as saved, when the folder has the message (for the window to
/// take, [`mailcraft_model::Event::Filled`], rather than reading the folder again).
pub fn keep_source(store: &Store, key: &MessageKey, raw: &[u8]) -> std::result::Result<Option<Summary>, StoreError> {
    store.write_body(key, raw)?;
    let mut fs = store.load_folder(&key.account, &key.folder)?;
    if fs.validity != key.validity {
        return Ok(None);
    }
    let Some(m) = fs.find_mut(key.uid) else { return Ok(None) };
    fill_from_source(m, raw);
    let filled = m.clone();
    store.save_folder(&key.account, &key.folder, &fs)?;
    Ok(Some(filled))
}

/// A message's list entry from its `Email/get` details.
pub(super) fn email_summary(e: &Value, key: MessageKey) -> Summary {
    let mut header = Vec::new();
    for h in list(Some(e), "headers").iter().take(500) {
        let (Some(name), Some(value)) = (h.get("name").and_then(Value::as_str), h.get("value").and_then(Value::as_str)) else { continue };
        if name.is_empty() || name.contains([':', '\r', '\n']) {
            continue;
        }
        header.extend_from_slice(format!("{name}:{value}\r\n").as_bytes());
    }
    header.extend_from_slice(b"\r\n");
    let size = e.get("size").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    let received = e.get("receivedAt").and_then(Value::as_str).and_then(utc_date).unwrap_or(0);
    let mut s = mime::summary_from_header(&header, key, keywords(e.get("keywords")), size, received);
    s.preview = e.get("preview").and_then(Value::as_str).map(mime::preview).unwrap_or_default();
    s.has_attachments = e.get("hasAttachment").and_then(Value::as_bool).unwrap_or(false);
    s
}
