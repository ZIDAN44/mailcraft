//! The store: an Outlook data file opened as a mailbox (File › Open & Export) keeps MailCraft's
//! copy beside it, `archive.pst` → `archive.mailcraft` in the same folder (`archive (2).mailcraft`
//! when that name is another file's), as Outlook keeps an account's `.pst` where the user put it.
//! MailCraft never writes into the Outlook file: everything changed in MailCraft is in the copy.
//! Opened again, the same file finds its copy there (made from a file of that name, and no
//! account's now) and goes on with it. A folder that can't be written (read-only media, a
//! protected folder, a share refusing writes) has the copy go with the other data files.
//!
//! A copy says which MailCraft data folder it's an account of (`packed/owner.rs`): another data
//! folder (the CLI's, a `--data` run) finding it is told it's held there ([`Found::held`]) while
//! that folder is there and still names it, and takes it on only when asked to.

use crate::*;

pub(super) mod merging;

/// Among an account's files: its data file is the user's own, taken on where it is
/// ([`Store::use_in_place`]), and never removed by MailCraft.
pub(crate) const IN_PLACE: &str = "in-place.json";

/// Where MailCraft's copy of an Outlook data file goes, or is already ([`Store::copy_beside`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Beside {
    /// The copy; the folder it goes in when it's [`Beside::elsewhere`].
    pub path: PathBuf,
    /// A copy made from this file earlier, there already, and what its note says of it.
    pub found: Option<Found>,
    /// Not beside the file: its folder can't be written, so it goes with the other data files
    /// (named as any other account's, as it's first written).
    pub elsewhere: bool,
}

/// A copy of a data file made earlier, as its import's note tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// How far the import that made it got: "running" (cut off), "cancelled" (stopped by the
    /// user) or "done".
    pub state: String,
    /// The file as the copy read it: its size and when it last changed (Unix seconds).
    pub size: u64,
    pub modified: i64,
    /// The file has changed since (its size or time isn't the one read).
    pub changed: bool,
    /// The account it was last, as its folder list names it ("" when it doesn't say).
    pub account: String,
    /// It notes what came in from the file ([`Store::has_seen`]): the file changed since can be
    /// read into it again.
    pub seen: bool,
    /// The MailCraft data folder it's an account of, by its id, and that folder's path to show
    /// ("" for both: made before copies said so, or no folder's since its account was removed).
    pub owner: String,
    pub owner_path: String,
    /// That folder is this one.
    pub ours: bool,
    /// Another data folder has it: one that's still there and still names it as an account's
    /// data file (only its list of data files read; whatever can't be read counts as having it).
    /// Opened here only when the user takes it over.
    pub held: bool,
}

/// A file's size and when it last changed (Unix seconds), as the file system says; `None` when
/// it can't be told (the file isn't there, or this is the browser).
pub fn stamp(path: &Path) -> Option<(u64, i64)> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let m = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
        let modified = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        Some((m.len(), modified))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        None
    }
}

impl Store {
    /// Where MailCraft's copy of the Outlook data file at `source` goes when it's opened as a
    /// mailbox, or is already: beside it, else with the other data files. Nothing is changed
    /// (whether the folder can be written is tried by making the copy's file and removing it at
    /// once). `None` when the cache doesn't keep accounts in data files.
    pub fn copy_beside(&self, source: &Path) -> Option<Beside> {
        self.beside(source, None, false)
    }

    /// [`Store::copy_beside`], and `account`'s data file is that copy from now on: the one found
    /// there, or one made there as the account's mail is first written. Going elsewhere, it's
    /// named as any other account's. `None` too when `account` has a data file already.
    pub fn place_beside(&self, account: &str, source: &Path) -> Option<Beside> {
        if self.data_file(account).is_some() {
            return None;
        }
        self.beside(source, Some(account), false)
    }

    /// [`Store::place_beside`] for a copy of its own: one found there is passed over (another
    /// copy of a file already open as an account).
    pub fn place_new_beside(&self, account: &str, source: &Path) -> Option<Beside> {
        if self.data_file(account).is_some() {
            return None;
        }
        self.beside(source, Some(account), true)
    }

    fn beside(&self, source: &Path, take: Option<&str>, fresh: bool) -> Option<Beside> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(x) = self.data_files() {
            let mut beside = x.beside(source, take.map(safe_segment).as_deref(), fresh);
            if let Some(found) = beside.found.as_mut() {
                found.changed = stamp(source).is_none_or(|now| now != (found.size, found.modified));
            }
            return Some(beside);
        }
        let _ = (source, take, fresh);
        None
    }

    /// `account`'s data file is the MailCraft data file at `source`, where it is (a POP account set
    /// up with one, as Outlook takes an existing `.pst`): checked, and named as the account's;
    /// nothing of it is written until [`Store::take_on_in_place`]. MailCraft never removes it
    /// (`packed/in_place.rs`). Why not, in plain words, when it can't be: it's then copied in.
    pub fn use_in_place(&self, account: &str, source: &Path) -> std::result::Result<PathBuf, String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(x) = self.data_files() {
            if self.data_file(account).is_some() {
                return Err("the account has a data file already".into());
            }
            return x.take_in_place(&safe_segment(account), source);
        }
        let _ = (account, source);
        Err("MailCraft keeps no data files here".into())
    }

    /// `account`'s data file is a new, empty one at `source` (Outlook's New Outlook Data File,
    /// issue #360): made there as it's first written, and the user's own, never removed by
    /// MailCraft; [`Store::take_on_in_place`] then makes it this account's. Why not, in plain
    /// words, when it can't be.
    pub fn new_in_place(&self, account: &str, source: &Path) -> std::result::Result<PathBuf, String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(x) = self.data_files() {
            if self.data_file(account).is_some() {
                return Err("the account has a data file already".into());
            }
            return x.name_new_in_place(&safe_segment(account), source);
        }
        let _ = (account, source);
        Err("MailCraft keeps no data files here".into())
    }

    /// The data file named by [`Store::use_in_place`] opened as `account`'s: this data folder's,
    /// noted as the user's own, and its folders and messages this account's. The old account's
    /// changes still to make on its server, and the note of an import into it, go: they were
    /// another account's. Its unsent mail stays, this account's to send, as Outlook sends what an
    /// existing `.pst`'s Outbox has. Returns how many messages it has.
    pub fn take_on_in_place(&self, account: &str) -> Result<usize> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((x, a)) = self.in_data_file(account) {
            x.set_owner(&a, true).map_err(|source| StoreError::Io { path: a, source })?;
        }
        self.save_account_doc(account, IN_PLACE, &true)?;
        for doc in ["ops.json", "import.json"] {
            self.remove_account_doc(account, doc)?;
        }
        self.claim_folders(account)
    }

    /// `account` lets go of the data file it was to use where it is, which stays there as it was
    /// (one that couldn't be opened: the account starts a file of its own).
    pub fn let_go_in_place(&self, account: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((x, a)) = self.in_data_file(account) {
            x.let_go(&a);
        }
        let _ = account;
    }

    /// This data folder's own id, made the first time it's asked for (`datafolder.json` in its
    /// root); `None` for a cache that doesn't keep accounts in data files, or one whose folder
    /// can't be written.
    pub fn data_folder_id(&self) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(x) = self.data_files() {
            return x.folder_id();
        }
        None
    }

    /// A copy taken on as `account`'s (from an account it was before): its folders and their
    /// messages name the account they belong to, this one now. Returns how many messages it has.
    pub fn claim_folders(&self, account: &str) -> Result<usize> {
        let mut folders = self.load_folders(account)?;
        if folders.iter().any(|f| f.account != account) {
            for f in &mut folders {
                f.account = account.to_string();
            }
            self.save_folders(account, &folders)?;
        }
        let mut messages = 0;
        for f in folders {
            let mut st = self.load_folder(account, &f.path)?;
            messages += st.messages.len();
            if st.messages.iter().any(|m| m.key.account != account) {
                for m in &mut st.messages {
                    SharedSummary::make_mut(m).key.account = account.to_string();
                }
                self.save_folder(account, &f.path, &st)?;
            }
        }
        Ok(messages)
    }
}
