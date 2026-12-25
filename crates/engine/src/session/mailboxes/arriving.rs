//! What has arrived, kept from one start to the next (issue #20): how far each account's Inbox
//! was looked through, and the messages whose text hadn't come yet to look for an invitation in.
//! Without it, a start took for seen whatever the folder's list held: mail the sync had saved as
//! MailCraft closed was never looked at, one still waiting for its text was forgotten, and an
//! account kept online only, with no list on the disk, had its whole Inbox arrive at each start.
//!
//! Only a session that syncs moves it on: opening the data to read it (`mailcraft-cli list`)
//! takes nothing in and writes nothing.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::*;

/// The document it's kept in: each account's with its mail, and in one of the store's own, by
/// account, for those kept online only, whose own documents go as MailCraft closes.
const ARRIVED_DOC: &str = "arrived.json";
/// The most of it read (a few hundred numbers an account).
const ARRIVED_DOC_MAX: u64 = 1 << 20;
/// The largest message not known for a meeting's whose text is asked for to look for one in it.
const ASK_MAX: u32 = 1 << 20;
/// How often a message's text is asked for since MailCraft started, where it fails to come.
const ASK_TIMES: u8 = 3;

/// An account's Inbox, how far it was looked through ([`Session::seen_uid`]), and those of its
/// messages still waiting for their text ([`Session::arrived_invites`]), by UID.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Arrived {
    folder: String,
    validity: u32,
    uid: u32,
    waiting: Vec<u32>,
}

/// What's kept of it beside those.
#[derive(Debug, Default)]
pub(crate) struct Arriving {
    /// As last written, by account: written again only when it changed.
    kept: BTreeMap<String, Arrived>,
    /// The accounts whose Inbox is still to be looked at since this start, once they're online.
    owed: HashSet<String>,
    /// The messages whose text was asked for.
    asked: HashSet<MessageKey>,
    /// How often it failed to come.
    failed: HashMap<MessageKey, u8>,
}

impl Arriving {
    fn forget(&mut self, account: &str) {
        self.kept.remove(account);
        self.owed.remove(account);
        self.asked.retain(|k| k.account != account);
        self.failed.retain(|k, _| k.account != account);
    }

    /// The text of `key` didn't come (the connection went): asked for again once the account is
    /// next online, a few times.
    pub(crate) fn text_failed(&mut self, key: &MessageKey) {
        if self.asked.contains(key) {
            let times = self.failed.entry(key.clone()).or_default();
            *times = times.saturating_add(1);
            if *times < ASK_TIMES {
                self.asked.remove(key);
            }
        }
    }
}

/// Where an account's is kept.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    WithItsMail,
    /// Online only, by IMAP: the server's UIDs are the same at the next start.
    Apart,
    /// Online only through a web API, whose messages are numbered here, afresh at each start: a
    /// number from before says nothing of what's new.
    Nowhere,
}

fn place(c: &AccountConfig) -> Place {
    match (c.keeps_online(), c.is_imap()) {
        (false, _) => Place::WithItsMail,
        (true, true) => Place::Apart,
        (true, false) => Place::Nowhere,
    }
}

impl Session {
    /// `account`'s Inbox as it was looked through when MailCraft last ran, taken up again;
    /// `false` when nothing was kept of it, or its Inbox is another folder now than `path` (`None`:
    /// not listed yet, as an account's kept online only). What came since is looked at once the
    /// account is online ([`Session::arrived_meanwhile`]): its calendar and rules aren't read yet
    /// here.
    pub(crate) fn resume_arrived(&mut self, account: &str, path: Option<&str>) -> bool {
        let (Some(store), Some(a)) = (&self.store, self.account(account).filter(|a| !a.is_local())) else { return false };
        let read = match place(&a.config) {
            Place::WithItsMail => store.load_account_doc_at_most::<Arrived>(account, ARRIVED_DOC, ARRIVED_DOC_MAX),
            Place::Apart => store
                .load_doc_at_most::<BTreeMap<String, Arrived>>(ARRIVED_DOC, ARRIVED_DOC_MAX)
                .map(|mut all| all.remove(account).unwrap_or_default()),
            Place::Nowhere => return false,
        };
        let kept = match read {
            Ok(k) => k,
            Err(e) => {
                log::warn!("{account}: how far the Inbox was looked through couldn't be read: {e}");
                return false;
            }
        };
        if kept.validity == 0 || path.is_some_and(|p| p != kept.folder) {
            return false;
        }
        let path = kept.folder.as_str();
        self.seen_uid.insert((account.to_string(), path.to_string()), (kept.validity, kept.uid));
        let key = |uid: &u32| MessageKey { account: account.into(), folder: path.into(), validity: kept.validity, uid: *uid };
        self.arrived_invites.extend(kept.waiting.iter().take(invite::MAX_ARRIVED_INVITES).map(key));
        self.arriving.owed.insert(account.to_string());
        self.arriving.kept.insert(account.to_string(), kept);
        true
    }

    /// Account `account` is online, its mail synced: what came into its Inbox since MailCraft last
    /// ran is looked at, and the text of what's still waiting for one asked for.
    pub(crate) fn arrived_meanwhile(&mut self, account: &str) {
        let Some(path) = self.account(account).and_then(|a| a.folder(FolderRole::Inbox)).map(|f| f.path.clone()) else { return };
        if self.arriving.owed.remove(account) {
            self.note_new_mail(account, &path);
            self.invitations_downloaded(account, &path);
        }
        self.ask_arrived(account);
        self.keep_arrived(account);
    }

    /// The text of `account`'s messages waiting to be looked at for an invitation, asked for
    /// (each once): a sync brings the newest messages' alone, and none of an account's kept online
    /// only. Not a big one's, unless it's known for a meeting's (a web API's list says which
    /// are); nor where the server puts the invitations it delivers in the calendar itself. One
    /// gone from its folder before its text came (deleted, filed elsewhere) isn't waited for.
    pub(crate) fn ask_arrived(&mut self, account: &str) {
        if self.exchange_places_invites(account) || !self.arrived_invites.iter().any(|k| k.account == account) {
            return;
        }
        let says = self.account(account).is_some_and(|a| a.config.is_api());
        let waiting: Vec<MessageKey> = self.arrived_invites.iter().filter(|k| k.account == account).cloned().collect();
        for key in waiting {
            let listed = self.folder_state(account, &key.folder);
            let found = listed.messages.iter().find(|m| m.key == key).map(|m| !m.meeting.is_none() || (!says && m.size <= ASK_MAX));
            match found {
                Some(true) if self.arriving.asked.insert(key.clone()) => self.jobs.push(Job::FetchBody { key }),
                // Its list couldn't be read, or its text was asked for ahead of a move: it stays.
                None if self.cache.contains_key(&(key.account.clone(), key.folder.clone())) && !self.arriving.asked.contains(&key) => {
                    self.arrived_invites.retain(|k| *k != key)
                }
                _ => {}
            }
        }
    }

    /// Account `account` is gone, or starts again as another: nothing of it is kept.
    pub(crate) fn forget_arrived(&mut self, account: &str) {
        self.arriving.forget(account);
        self.take_apart(account);
    }

    /// Account `account` was made online only, or keeps its mail here again: how far its Inbox was
    /// looked through goes where that's kept now, and an old number is left in neither place (at a
    /// later switch, mail long seen would count as new).
    pub(crate) fn arrived_elsewhere(&mut self, account: &str) {
        self.arriving.kept.remove(account);
        if self.account(account).is_some_and(|a| place(&a.config) != Place::Apart) {
            self.take_apart(account);
        }
        self.write_arrived(account);
    }

    /// Account `account`'s taken out of the store's own document.
    fn take_apart(&self, account: &str) {
        let Some(store) = &self.store else { return };
        let left = store.load_doc_at_most::<BTreeMap<String, Arrived>>(ARRIVED_DOC, ARRIVED_DOC_MAX).and_then(|mut all| match all.remove(account) {
            Some(_) => store.save_doc(ARRIVED_DOC, &all),
            None => Ok(()),
        });
        if let Err(e) = left {
            log::warn!("{account}: how far its Inbox was looked through couldn't be taken out: {e}");
        }
    }

    /// Keep how far `account`'s Inbox has been looked through, when that changed; not before
    /// what came since the last start was looked at.
    pub(crate) fn keep_arrived(&mut self, account: &str) {
        if !self.arriving.owed.contains(account) {
            self.write_arrived(account);
        }
    }

    fn write_arrived(&mut self, account: &str) {
        let Some(a) = self.account(account).filter(|a| !a.is_local()) else { return };
        let place = place(&a.config);
        let Some(folder) = a.folder(FolderRole::Inbox).map(|f| f.path.clone()) else { return };
        let Some(&(validity, uid)) = self.seen_uid.get(&(account.to_string(), folder.clone())) else { return };
        // An Inbox never listed: nothing known of it yet.
        if place == Place::Nowhere || validity == 0 {
            return;
        }
        let here = |k: &&MessageKey| k.account == account && k.folder == folder && k.validity == validity;
        let waiting = self.arrived_invites.iter().filter(here).map(|k| k.uid).collect();
        let now = Arrived { folder, validity, uid, waiting };
        if self.arriving.kept.get(account) == Some(&now) {
            return;
        }
        let Some(store) = &self.store else { return };
        let saved = match place {
            Place::Apart => store.load_doc_at_most::<BTreeMap<String, Arrived>>(ARRIVED_DOC, ARRIVED_DOC_MAX).and_then(|mut all| {
                // Those of accounts gone since go with this write.
                all.retain(|id, _| self.account(id).is_some());
                all.insert(account.to_string(), now.clone());
                store.save_doc(ARRIVED_DOC, &all)
            }),
            _ => store.save_account_doc(account, ARRIVED_DOC, &now),
        };
        match saved {
            Ok(()) => {
                self.arriving.kept.insert(account.to_string(), now);
            }
            Err(e) => log::warn!("{account}: how far the Inbox was looked through couldn't be kept: {e}"),
        }
    }
}
