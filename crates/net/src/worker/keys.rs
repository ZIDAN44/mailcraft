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
