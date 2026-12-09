//! Following up mail sent (issue #297): a message flagged while it's written, as Outlook's
//! Follow Up flags one for the sender, is flagged in Sent once its copy is there, due on its day
//! and reminding when asked, so it's in the To-Do Bar; a reply to it from anyone else marks it
//! complete, and it no longer waits there.
//!
//! What's watched is kept by Message-ID ([`REPLY_WATCHES`]): the copy is found in the account's
//! Sent folder as it changes (filed by MailCraft, by the server, or after a restart), and a
//! reply in any folder its mail is read in as that changes, by its `In-Reply-To` or
//! `References`. An automatic answer (an out-of-office, RFC 3834's `Auto-Submitted`) or mail
//! sent in bulk isn't a reply: it was never someone answering.

use serde::{Deserialize, Serialize};

use super::*;

/// Where the messages waiting for their copy or a reply are kept.
pub(crate) const REPLY_WATCHES: &str = "reply-watches.json";
/// Messages watched at most; past it, the oldest are let go.
const WATCHES_MAX: usize = 1000;
/// Days after it went (or was due) a watched message is let go: its copy never came (it was
/// never sent, or kept nowhere), or no reply came to it.
const LET_GO_DAYS: i64 = 60;

/// The follow-up flag a message being written goes with (Follow Up while writing): the day it's
/// due (`None`: no date) and when it reminds, set on its copy in Sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentFollowUp {
    /// The local day it's due (days since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<i64>,
    /// When it reminds (Unix seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder: Option<i64>,
}

/// A message sent with a follow-up flag, waiting for its copy in Sent, then for a reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReplyWatch {
    pub account: String,
    pub message_id: String,
    #[serde(default)]
    pub follow_up: SentFollowUp,
    /// Its copy was found and flagged.
    #[serde(default)]
    pub flagged: bool,
    /// When it went, or is to go (Delay Delivery).
    pub since: i64,
}

impl ReplyWatch {
    /// Whether what was read from the disk can be one: a Message-ID as kept for a follow-up,
    /// its day and its reminder's on days a follow-up may have.
    fn sound(&self) -> bool {
        !self.account.is_empty() && sound(&self.message_id, self.follow_up)
    }
}

/// Whether a follow-up kept under `message_id` (read from the disk) can be one: a Message-ID as
/// kept for a follow-up, its day and its reminder's on days a follow-up may have.
pub(super) fn sound(message_id: &str, f: SentFollowUp) -> bool {
    let day = |d: i64| mailcraft_model::organize::FOLLOW_UP_DAYS.contains(&d);
    !message_id.trim().is_empty()
        && message_id.len() <= mailcraft_model::organize::MAX_FOLLOW_UP_ID
        && f.due.is_none_or(day)
        && f.reminder.is_none_or(|at| day(at.div_euclid(86_400)))
}

/// The watches read from the disk that can be ones, at most [`WATCHES_MAX`] (the newest).
pub(crate) fn sound_watches(mut read: Vec<ReplyWatch>) -> Vec<ReplyWatch> {
    read.retain(ReplyWatch::sound);
    let over = read.len().saturating_sub(WATCHES_MAX);
    read.drain(..over);
    read
}

impl Session {
    /// `c`, as `raw`, is on its way (or waits in the Outbox until `at`): with a follow-up flag,
    /// its copy is looked for in Sent, then a reply to it.
    pub(crate) fn watch_for_reply(&mut self, c: &Compose, raw: &[u8], at: i64) {
        let Some(follow_up) = c.follow_up else { return };
        let message_id = mailcraft_mime::written_message_id(raw).trim().to_string();
        let watch = ReplyWatch { account: c.account.clone(), message_id, follow_up, flagged: false, since: at };
        if !watch.sound() {
            return;
        }
        self.reply_watches.retain(|w| w.message_id != watch.message_id);
        if self.reply_watches.len() >= WATCHES_MAX {
            self.reply_watches.remove(0);
        }
        self.reply_watches.push(watch);
        self.save_reply_watches();
    }

    /// Mail waiting in the Outbox with Message-ID `id` (as it waits there, signed or encrypted
    /// as it goes) is taken back to be written again (changed, or Undo Send): it's no longer
    /// watched under it (it goes again under another), and its follow-up goes with the message
    /// being written.
    pub(crate) fn take_watch(&mut self, id: &str) -> Option<SentFollowUp> {
        let id = mailcraft_model::thread::norm_id(id);
        let at = self.reply_watches.iter().position(|w| !w.flagged && !id.is_empty() && w.message_id == id)?;
        let w = self.reply_watches.remove(at);
        self.save_reply_watches();
        Some(w.follow_up)
    }

    /// A folder's mail changed: in a Sent folder, the copies of mail sent with a follow-up flag
    /// are flagged; in a folder mail is read in, the replies to them mark them complete.
    pub(crate) fn follow_up_folder_changed(&mut self, account: &str, folder: &str) {
        if self.reply_watches.is_empty() {
            return;
        }
        let now = self.clock.now;
        let before = self.reply_watches.len();
        self.reply_watches
            .retain(|w| w.follow_up.due.map_or(w.since, |d| w.since.max(d.saturating_mul(86_400))).saturating_add(LET_GO_DAYS * 86_400) > now);
        let mut changed = self.reply_watches.len() != before;
        // The account's own folders: not a colleague's mailbox opened in it.
        match self.folder(account, folder).filter(|f| f.mailbox.is_none()).map(|f| f.role) {
            Some(FolderRole::Sent) => changed |= self.flag_sent_copies(account, folder),
            Some(FolderRole::Drafts | FolderRole::Trash | FolderRole::Junk) | None => {}
            Some(_) => changed |= self.replies_arrived(account, folder),
        }
        if changed {
            self.save_reply_watches();
        }
    }

    /// The copies in `account`'s Sent `folder` of mail sent with a follow-up flag, flagged as it
    /// was written; whether any was.
    fn flag_sent_copies(&mut self, account: &str, folder: &str) -> bool {
        let waiting: HashMap<String, SentFollowUp> =
            self.reply_watches.iter().filter(|w| !w.flagged && w.account == account).map(|w| (w.message_id.clone(), w.follow_up)).collect();
        if waiting.is_empty() {
            return false;
        }
        let found: Vec<(SharedSummary, SentFollowUp)> = self
            .folder_state(account, folder)
            .messages
            .iter()
            .filter(|m| !m.flags.deleted)
            .filter_map(|m| waiting.get(m.message_id.trim()).map(|f| (SharedSummary::clone(m), *f)))
            .collect();
        if found.is_empty() {
            return false;
        }
        for (m, f) in &found {
            // Not on Undo: MailCraft did it, as the message was written to have it.
            self.flag_for_follow_up(std::slice::from_ref(m), Some(f.due), Some(f.reminder));
            if let Some(w) = self.reply_watches.iter_mut().find(|w| w.message_id == m.message_id.trim()) {
                w.flagged = true;
            }
        }
        true
    }

    /// The replies in `account`'s `folder` from anyone else to mail sent with a follow-up flag:
    /// its copy, still flagged, is marked complete, and it's no longer watched; whether any was.
    fn replies_arrived(&mut self, account: &str, folder: &str) -> bool {
        let watched: HashSet<String> = self.reply_watches.iter().map(|w| w.message_id.clone()).collect();
        // Only mail come since the first of them went (a day's leeway for clocks) can answer one.
        let oldest = self.reply_watches.iter().map(|w| w.since).min().unwrap_or(0).saturating_sub(86_400);
        let mine: HashSet<String> = self.my_addresses().into_iter().collect();
        let answered: HashSet<String> = self
            .folder_state(account, folder)
            .messages
            .iter()
            .filter(|m| m.when() >= oldest && !m.bulk && !mine.contains(&m.from.email.trim().to_ascii_lowercase()))
            .flat_map(|m| std::iter::once(&m.in_reply_to).chain(&m.references))
            .map(|id| id.trim())
            .filter(|id| watched.contains(*id))
            .map(str::to_string)
            .collect();
        if answered.is_empty() {
            return false;
        }
        let (done, kept): (Vec<ReplyWatch>, Vec<ReplyWatch>) =
            std::mem::take(&mut self.reply_watches).into_iter().partition(|w| answered.contains(&w.message_id));
        self.reply_watches = kept;
        for w in done.into_iter().filter(|w| w.flagged) {
            let copies = self.sent_copies(&w.account, &w.message_id);
            let still: Vec<&Summary> = copies.iter().map(|m| &**m).filter(|m| m.flags.flagged).collect();
            if !still.is_empty() {
                // Not on Undo either: the reply did it.
                self.complete(&still);
            }
        }
        true
    }

    /// The copies in `account`'s Sent folders of the message with this Message-ID.
    fn sent_copies(&mut self, account: &str, message_id: &str) -> Vec<SharedSummary> {
        let sent: Vec<String> = self
            .account(account)
            .map(|a| a.folders.iter().filter(|f| f.selectable && f.mailbox.is_none() && f.role == FolderRole::Sent).map(|f| f.path.clone()).collect())
            .unwrap_or_default();
        let mut out = Vec::new();
        for folder in sent {
            out.extend(
                self.folder_state(account, &folder).messages.iter().filter(|m| !m.flags.deleted && m.message_id.trim() == message_id).cloned(),
            );
        }
        out
    }

    fn save_reply_watches(&self) {
        // What couldn't be read isn't written over.
        if self.docs_unread.contains(REPLY_WATCHES) {
            return;
        }
        if let Some(store) = &self.store
            && let Err(e) = store.save_doc(REPLY_WATCHES, &self.reply_watches)
        {
            log::warn!("{REPLY_WATCHES}: {e}");
        }
    }
}
