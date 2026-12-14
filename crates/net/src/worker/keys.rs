//! The pool's work with an account's own keys, each job on a thread of its own: OpenPGP and
//! S/MIME.

use super::*;

pub(super) mod pgp;
pub(super) mod smime;

/// A draft of a message to be encrypted that couldn't be (`why`): its save answered as one that
/// didn't keep it, so the message stays open, or comes back; never filed as it is. One to be
/// kept as MailCraft closes (`keep`) is answered as a keep is ([`Event::DraftKept`]): found in
/// review, answered as a save, it was taken for a save of the same draft still on its way.
fn unsealed(account: &str, raw: &[u8], why: &str, keep: bool) -> Event {
    log::warn!("{account}: a draft to be encrypted couldn't be, so it wasn't saved: {why}");
    let (account, message_id, error) =
        (account.to_string(), mailcraft_mime::written_message_id(raw), Some(mailcraft_model::DRAFT_NOT_ENCRYPTED.into()));
    if keep { Event::DraftKept { account, message_id, error } } else { Event::DraftSaved { account, message_id, error } }
}

/// How many times each account was removed here. Shared with the threads of the jobs for an
/// account's own keys: one that ends after its account was removed keeps nothing in the
/// keychain, where an account added later under that id would have it (GHSA-h8qq-2hj9-h9vg,
/// found in review).
#[derive(Default)]
pub(super) struct Removed(Mutex<HashMap<String, u64>>);

impl Removed {
    /// `account` is being removed: before its entries are taken out of the keychain, so a job
    /// waiting for that to end sees it.
    pub(super) fn add(&self, account: &str) {
        let mut times = lock(&self.0);
        let n = times.entry(account.to_string()).or_default();
        *n = n.saturating_add(1);
    }

    fn times(&self, account: &str) -> u64 {
        lock(&self.0).get(account).copied().unwrap_or(0)
    }
}

/// Whether the account a job was given for is still the one it was ([`Removed`]).
pub(super) struct Still {
    removed: Arc<Removed>,
    account: String,
    seen: u64,
}

impl Still {
    /// Asked with the entries held still, so a removal comes wholly before or after.
    fn here(&self) -> bool {
        self.removed.times(&self.account) == self.seen
    }
}

impl Pool {
    /// For a job about `account`'s own keys, as it's handed over.
    fn still(&self, account: &str) -> Still {
        Still { removed: self.removed.clone(), account: account.to_string(), seen: self.removed.times(account) }
    }
}

/// Wait for `done`, a job's thread ending.
#[cfg(test)]
fn until(done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it never ended");
}
