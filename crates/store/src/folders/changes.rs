//! A change to mail made here put on a folder's list: on the one saved as it's made
//! ([`Store::apply_op`]), and on one read from the server before the server has it (RFC 4549),
//! as a sync saves it.

use std::collections::HashSet;

use mailcraft_model::{MessageKey, Op, SharedSummary};

use super::FolderState;

/// What [`FolderState::change`] changed.
pub(crate) struct Changed {
    /// Only these messages' flags (`None`: the list otherwise).
    pub(crate) flags_of: Option<HashSet<u32>>,
    /// The messages taken out of the folder: their sources go with them.
    pub(crate) gone: Vec<MessageKey>,
}

impl FolderState {
    /// `op`, a change to `account`'s mail, put on this list of its `folder` as
    /// [`Store::apply_op`](crate::Store::apply_op) puts it on the one saved. The messages it took
    /// out of the folder: their sources go once the list is saved without them.
    pub fn put_on(&mut self, account: &str, folder: &str, op: &Op) -> Vec<MessageKey> {
        self.change(account, folder, op).map(|c| c.gone).unwrap_or_default()
    }

    /// [`FolderState::put_on`], saying what changed (`None`: nothing of this folder).
    pub(crate) fn change(&mut self, account: &str, folder: &str, op: &Op) -> Option<Changed> {
        let validity = self.validity;
        let in_folder = |k: &MessageKey| k.account == account && k.folder == folder && k.validity == validity;
        // A set: every message of a folder may change at once (looked up in a list, that was quadratic).
        let uids = |keys: &[MessageKey]| -> HashSet<u32> { keys.iter().filter(|k| in_folder(k)).map(|k| k.uid).collect() };
        let flags = |st: &mut FolderState, uids: HashSet<u32>, set: &dyn Fn(&mut mailcraft_model::Summary)| {
            for m in st.messages.iter_mut().filter(|m| uids.contains(&m.key.uid)) {
                set(SharedSummary::make_mut(m));
            }
            Some(Changed { flags_of: Some(uids), gone: Vec::new() })
        };
        match op {
            Op::SetFlag { keys, flag, on } => flags(self, uids(keys), &|m| flag.set(&mut m.flags, *on)),
            Op::SetKeyword { keys, keyword, on } => flags(self, uids(keys), &|m| m.flags.set_keyword(keyword, *on)),
            Op::SetFollowUp { keys, due } => flags(self, uids(keys), &|m| m.flags.follow_up_due = due.map(|d| d.day)),
            Op::SetReminder { keys, at } => flags(self, uids(keys), &|m| m.flags.reminder = *at),
            Op::Move { to, .. } if to == folder => None,
            Op::Move { keys, .. } | Op::Expunge { keys } => {
                let gone: Vec<MessageKey> = keys.iter().filter(|k| in_folder(k)).cloned().collect();
                let uids: HashSet<u32> = gone.iter().map(|k| k.uid).collect();
                self.messages.retain(|m| !uids.contains(&m.key.uid));
                Some(Changed { flags_of: None, gone })
            }
            // The list's subject; its source here is rewritten by who has the message format
            // ([`Store::rewrite_body`](crate::Store::rewrite_body)).
            Op::SetSubject { key, subject, .. } => {
                let m = self.messages.iter_mut().find(|m| in_folder(key) && m.key.uid == key.uid && m.subject != *subject)?;
                SharedSummary::make_mut(m).subject = subject.clone();
                Some(Changed { flags_of: None, gone: Vec::new() })
            }
            Op::EmptyFolder { path } if path == folder => {
                let gone = std::mem::take(&mut self.messages).into_iter().map(|m| m.key.clone()).collect();
                Some(Changed { flags_of: None, gone })
            }
            Op::MarkFolderRead { path } if path == folder => {
                let mut read = HashSet::new();
                for m in self.messages.iter_mut().filter(|m| !m.flags.seen) {
                    read.insert(m.key.uid);
                    SharedSummary::make_mut(m).flags.seen = true;
                }
                (!read.is_empty()).then_some(Changed { flags_of: Some(read), gone: Vec::new() })
            }
            Op::CreateFolder { .. } | Op::RenameFolder { .. } | Op::DeleteFolder { .. } | Op::EmptyFolder { .. } | Op::MarkFolderRead { .. } => None,
        }
    }
}
