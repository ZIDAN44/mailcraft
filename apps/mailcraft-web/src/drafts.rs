//! How the browser answers a draft filed or kept: a keep as MailCraft closes, or one kept while
//! another save of the same message is on its way, is answered as a keep ([`Event::DraftKept`]),
//! as on the desktop; anything else as a save ([`Event::DraftSaved`]). Found in review: every
//! keep was answered as a save, so a message to be encrypted, kept while its save was on its way,
//! stayed waiting for its answer, and its encryption refused, the text was lost.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use mailcraft_engine::model::{Event, Job, MessageKey};

/// A draft filed (`error`: why not), answered as a keep when it was one (`keep`).
pub fn filed(account: &str, message_id: String, error: Option<String>, keep: bool) -> Event {
    let account = account.to_string();
    if keep { Event::DraftKept { account, message_id, error } } else { Event::DraftSaved { account, message_id, error } }
}

/// A draft of a message to be encrypted that couldn't be (`why`): answered as a save or keep that
/// didn't keep it, so the message stays open, or comes back; never filed as it is (in plain
/// text, on the server the user encrypts against).
pub fn unsealed(account: &str, raw: &[u8], why: &str, keep: bool) -> Event {
    log::warn!("{account}: a draft to be encrypted couldn't be, so it wasn't saved: {why}");
    let message_id = mailcraft_engine::mime::written_message_id(raw);
    filed(account, message_id, Some(mailcraft_engine::model::DRAFT_NOT_ENCRYPTED.into()), keep)
}

/// The draft, encrypted, to file: kept when it's to be (`keep`), else saved.
pub fn sealed(account: &str, raw: Vec<u8>, folder: String, replaces: Option<MessageKey>, keep: bool) -> Job {
    let account = account.to_string();
    if keep { Job::KeepDraft { account, raw, folder, replaces } } else { Job::SaveDraft { account, raw, folder, replaces } }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &[u8] = b"Message-ID: <plans@example.org>\r\nSubject: Plans\r\n\r\nfor Ann alone\r\n";

    #[test]
    fn a_keep_is_answered_as_a_keep() {
        assert!(matches!(filed("a", "m".into(), None, true), Event::DraftKept { error: None, .. }));
        assert!(matches!(filed("a", "m".into(), None, false), Event::DraftSaved { error: None, .. }));
        for keep in [true, false] {
            let e = unsealed("a", RAW, "no certificate", keep);
            let (Event::DraftKept { message_id, error, .. } | Event::DraftSaved { message_id, error, .. }) = &e else { panic!("{e:?}") };
            assert_eq!(matches!(e, Event::DraftKept { .. }), keep);
            assert_eq!(message_id, "plans@example.org");
            assert_eq!(error.as_deref(), Some(mailcraft_engine::model::DRAFT_NOT_ENCRYPTED));
            assert_eq!(matches!(sealed("a", RAW.to_vec(), "Drafts".into(), None, keep), Job::KeepDraft { .. }), keep);
        }
    }
}
