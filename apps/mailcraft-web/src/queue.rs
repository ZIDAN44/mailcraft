//! The browser's queue of changes for the server: what's done to it once the server has made one
//! or refused it. Kept apart from the backend (which runs only in a browser) so it's tested here.

use mailcraft_engine::model::{Event, Job, MessageKey, Op};
use mailcraft_engine::store::Store;

/// Change `made`, the first of those alike queued, made on the server; `to`: the key the server
/// gave the message it named (its subject changed, issue #392). Taken off the queue, and the
/// changes after it naming the message so, in one write, as the desktop's thread does
/// ([`Store::op_made_rekeyed`]): one alike queued after it (changed back and again offline) is
/// made on the copy too.
pub fn made(store: &Store, account: &str, made: &Op, to: Option<&MessageKey>) -> Result<(), String> {
    let from = made.keys().first().cloned();
    let result = match (from, to) {
        (Some(from), Some(to)) => store.remove_op_then(account, made, |op| op.rekey(&from, to)),
        _ => store.remove_op(account, made),
    };
    result.map_err(|e| e.to_string())
}

/// Change `refused`, the first of those alike queued, refused by the server: taken off the queue,
/// a subject changed again after it changed from the one the server has (in the same write), and
/// the subject the message had put back in the list here, unless another change to it waits
/// (that one is shown until it's made).
pub fn refused(store: &Store, account: &str, refused: &Op) -> Result<(), String> {
    store.remove_op_then(account, refused, |later| later.after_refused(refused)).map_err(|e| e.to_string())?;
    if let Op::SetSubject { key, subject, was } = refused {
        let waits = store.load_ops(account).unwrap_or_default().iter().any(|o| matches!(o, Op::SetSubject { key: k, .. } if k == key));
        if !waits {
            let back = Op::SetSubject { key: key.clone(), subject: was.clone(), was: subject.clone() };
            if let Err(e) = store.apply_op(account, &back) {
                log::warn!("{account}: the subject it had isn't back in the list: {e}");
            }
        }
    }
    Ok(())
}

/// What's said of the `jobs` still queued as their account goes: each message to be sent didn't
/// go (found in the thirty-fourth review: unanswered, it was being sent for good, or lost when it
/// was closed).
pub fn unsent(jobs: impl Iterator<Item = Job>) -> Vec<Event> {
    jobs.filter_map(|j| match j {
        Job::Send { account, id, .. } => Some(Event::SendFailed { account, id, error: "its account was removed or started again first".into() }),
        _ => None,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mailcraft_engine::model::Summary;
    use mailcraft_engine::store::FolderState;

    #[test]
    fn mail_still_to_be_sent_is_answered_as_its_account_goes() {
        let account = || "a1".to_string();
        let send = |id| Job::Send { account: account(), id, raw: Vec::new(), from: String::new(), recipients: Vec::new(), sent_folder: None };
        let said = unsent([send(7), Job::SyncAll { account: account() }, send(8)].into_iter());
        let ids = said.iter().map(|e| if let Event::SendFailed { account, id, .. } = e { (account.as_str(), *id) } else { ("", 0) });
        assert_eq!(ids.collect::<Vec<_>>(), [("a1", 7), ("a1", 8)]);
    }

    fn key(uid: u32) -> MessageKey {
        MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid }
    }

    fn subject(key: &MessageKey, subject: &str, was: &str) -> Op {
        Op::SetSubject { key: key.clone(), subject: subject.into(), was: was.into() }
    }

    /// A store whose Inbox lists message 1 with subject `listed`, and `ops` queued.
    fn queued(listed: &str, ops: &[Op]) -> Store {
        let store = Store::memory();
        let m = Summary { key: key(1), subject: listed.into(), ..Default::default() };
        store.save_folder("a1", "INBOX", &FolderState { validity: 1, uid_next: 2, messages: vec![m.into()], ..Default::default() }).unwrap();
        for op in ops {
            store.add_op("a1", op.clone()).unwrap();
        }
        store
    }

    fn listed(store: &Store) -> String {
        store.load_folder("a1", "INBOX").unwrap().find(1).map(|m| m.subject.clone()).unwrap_or_default()
    }

    /// Changed, put back and changed again offline: once the first is made on a copy (key 2), the
    /// two after it, the last alike the first, are the copy's, and the first is off the queue.
    #[test]
    fn a_change_alike_the_one_made_follows_the_copy_too() {
        let (ab, ba) = (subject(&key(1), "B", "A"), subject(&key(1), "A", "B"));
        let store = queued("B", &[ab.clone(), ba, ab.clone()]);
        made(&store, "a1", &ab, Some(&key(2))).unwrap();
        assert_eq!(store.load_ops("a1").unwrap(), [subject(&key(2), "A", "B"), subject(&key(2), "B", "A")]);
    }

    /// A to B then B to C, both refused: the second is made from A once the first is refused,
    /// and the list ends on A, the subject the server has; C is shown while the second waits.
    #[test]
    fn two_refused_leave_the_servers_subject() {
        let (ab, bc) = (subject(&key(1), "B", "A"), subject(&key(1), "C", "B"));
        let store = queued("C", &[ab.clone(), bc]);
        refused(&store, "a1", &ab).unwrap();
        let after = subject(&key(1), "C", "A");
        assert_eq!(store.load_ops("a1").unwrap(), std::slice::from_ref(&after));
        assert_eq!(listed(&store), "C", "the one waiting");
        refused(&store, "a1", &after).unwrap();
        assert!(store.load_ops("a1").unwrap().is_empty());
        assert_eq!(listed(&store), "A");
    }
}
