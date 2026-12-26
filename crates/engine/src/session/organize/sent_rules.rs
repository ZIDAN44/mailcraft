//! Rules for mail the user sends (issue #202), as Outlook's rules can be for messages sent: they
//! run as each message's copy reaches Sent. That's mail new in Sent past what was there when it
//! was last looked at, and the copy of each message sent from here, wherever it's first seen: a
//! Sent folder its first copy made (a new mailbox) has no mark yet, so nothing in it is new.
//! Replies are then put with the messages they answer, when the user keeps them there
//! (discussion 565).

use std::collections::{HashMap, HashSet};

use mailcraft_model::thread::norm_id;

use super::*;

impl Session {
    /// A message about to go from a server account (`raw`, as sent): its copy in Sent is looked
    /// for, when something is done to it ([`Session::looks_at_sent`]).
    pub(crate) fn note_sending(&mut self, account: &str, raw: &[u8]) {
        if !self.looks_at_sent() {
            return;
        }
        let id = mailcraft_mime::written_message_id(raw);
        if !id.is_empty() {
            self.sent_here.insert((account.to_string(), String::new(), id));
        }
    }

    /// Mail new in Sent (`arrived`, past its mark) and the copies there of mail sent from here:
    /// the rules for mail sent run on them, and nothing is announced.
    pub(in crate::session) fn sent_arrived(&mut self, account: &str, folder: &str, arrived: Vec<Summary>) {
        // Nothing done to mail sent: nothing to look for (a Sent of 50,000 was read through at
        // each of its changes).
        if !self.looks_at_sent() {
            return;
        }
        let mut mail = arrived;
        // Copies looked for only while mail sent from here waits for them.
        let waiting = self.sent_here.iter().any(|(a, _, _)| a == account);
        let here: Vec<Summary> = if !waiting {
            Vec::new()
        } else {
            self.folder_state(account, folder)
                .messages
                .iter()
                .filter(|m| !m.message_id.is_empty() && !mail.iter().any(|a| a.key == m.key))
                .map(|m| Summary::clone(m))
                .collect()
        };
        for m in here {
            if self.sent_here.remove(&(account.to_string(), String::new(), m.message_id.clone())) {
                mail.push(m);
            }
        }
        // Those above the mark were sent from here too, or elsewhere: either way not looked for.
        for m in &mail {
            self.sent_here.remove(&(account.to_string(), String::new(), m.message_id.clone()));
        }
        self.run_rules(&mail);
        if self.prefs.replies_in_folder {
            self.keep_with_answered(account, folder, &mail);
        }
    }

    /// Whether anything is done to mail as it reaches Sent: rules for mail sent, or replies kept
    /// with what they answer.
    fn looks_at_sent(&self) -> bool {
        self.prefs.replies_in_folder || self.rules.iter().any(|r| r.sent && r.enabled)
    }

    /// The replies among `mail`, in Sent (`folder`), moved to the folders of the messages they
    /// answer; one a rule filed elsewhere stays there.
    fn keep_with_answered(&mut self, account: &str, folder: &str, mail: &[Summary]) {
        let mut moves: std::collections::BTreeMap<String, Vec<MessageKey>> = Default::default();
        let answered = mail.iter().map(|m| norm_id(&m.in_reply_to)).filter(|id| !id.is_empty()).collect();
        let folders = self.folders_of_answered(account, answered);
        for m in mail {
            if let Some(to) = folders.get(&norm_id(&m.in_reply_to)).filter(|to| *to != folder)
                && self.folder_state(account, folder).messages.iter().any(|x| x.key == m.key)
            {
                moves.entry(to.clone()).or_default().push(m.key.clone());
            }
        }
        for (to, keys) in moves {
            self.apply_op(account, Op::Move { keys, to });
        }
    }

    /// The folder of the user's own that holds each message with one of these Message-IDs: the
    /// archive or one they made. None for one in the Inbox (its replies stay in Sent, as in
    /// Outlook), in a folder for other mail (Deleted Items, Junk, Drafts), snoozed, or in a shared
    /// mailbox. Each folder's list is gone through once for all of them, those read already
    /// before any is read from disk, and no more once all are found.
    fn folders_of_answered(&self, account: &str, mut ids: HashSet<String>) -> HashMap<String, String> {
        let mut found = HashMap::new();
        let Some(a) = self.account(account) else { return found };
        // Gmail's archive is All Mail, which has what's in Sent already.
        let archive = !mailcraft_model::files_sent_mail_itself(&a.config.smtp.host);
        let snoozed = |f: &Folder| f.display_name().eq_ignore_ascii_case(SNOOZED) && f.depth() <= 1;
        // The Inbox first: a message under a label too is still in the Inbox.
        let place = |f: &&Folder| match f.role {
            FolderRole::Inbox => Some(0),
            FolderRole::Other if !snoozed(f) => Some(1),
            FolderRole::Archive if archive => Some(2),
            _ => None,
        };
        let mut folders: Vec<(u8, &Folder)> =
            a.folders.iter().filter(|f| f.selectable && f.mailbox.is_none()).filter_map(|f| Some((place(&f)?, f))).collect();
        let read = |f: &Folder| self.cache.contains_key(&(account.to_string(), f.path.clone()));
        folders.sort_by_key(|(n, f)| (*n, !read(f)));
        for (n, f) in folders {
            if ids.is_empty() {
                break;
            }
            for id in self.held_messages(account, &f.path, &ids) {
                if ids.remove(&id) && n > 0 {
                    found.insert(id, f.path.clone());
                }
            }
        }
        found
    }
}
