//! A draft of a message to be encrypted, when the account's own certificate or key can't be
//! used: never filed as it is, on the server or on this computer to go there (GHSA-8cfv-w723-3rmf).

use super::*;
use mailcraft_model::{DRAFT_NOT_ENCRYPTED, PgpWork, Private};

const DRAFT: &[u8] = b"From: me@studio.example\r\nSubject: Plans\r\nMessage-ID: <sealed@studio.example>\r\n\r\nnot for the server's eyes\r\n";

/// What became of a draft handed over to be encrypted (`job`), the account having no certificate
/// and no key: how it was said not saved (as a save, or as a keep as MailCraft closes), and the
/// drafts kept to be filed.
fn handed(name: &str, job: impl Fn(AccountConfig) -> Job) -> (Option<&'static str>, Vec<Vec<u8>>) {
    let store = crate::fake::store(name);
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let account = AccountConfig { id: "a1".into(), email: "me@studio.example".into(), ..Default::default() };
    pool.submit(job(account));
    let refused = pool.poll().into_iter().find_map(|e| match e {
        Event::DraftSaved { message_id, error: Some(why), .. } if message_id == "sealed@studio.example" && why == DRAFT_NOT_ENCRYPTED => Some("save"),
        Event::DraftKept { message_id, error: Some(why), .. } if message_id == "sealed@studio.example" && why == DRAFT_NOT_ENCRYPTED => Some("keep"),
        _ => None,
    });
    (refused, kept_raws(&store, "a1").unwrap_or_default())
}

/// Found in a report: with no certificate to encrypt it to, the draft was saved as it is, and the
/// server had in plain text what the message's encryption was for.
#[test]
fn a_draft_with_no_certificate_to_encrypt_it_isnt_filed() {
    for keep in [false, true] {
        let (refused, kept) = handed(&format!("unsealed-smime-{keep}"), |account| Job::SealDraft {
            account,
            raw: Private(DRAFT.to_vec()),
            folder: "Drafts".into(),
            replaces: None,
            keep,
        });
        assert!(kept.is_empty(), "kept to be filed as it is (keep {keep})");
        // A keep's refusal as a keep's (found in the sixth review: as a save's, it was taken for
        // a save of the same draft still on its way).
        assert_eq!(refused, Some(if keep { "keep" } else { "save" }), "said not saved (keep {keep})");
    }
}

/// The same with OpenPGP: no key of the account's own, nothing filed, and the save said not done.
#[test]
fn a_draft_with_no_key_to_encrypt_it_isnt_filed() {
    for keep in [false, true] {
        let (refused, kept) = handed(&format!("unsealed-pgp-{keep}"), |account| Job::Pgp {
            account,
            work: PgpWork::SealDraft { raw: Private(DRAFT.to_vec()), folder: "Drafts".into(), replaces: None, keep },
        });
        assert!(kept.is_empty(), "kept to be filed as it is (keep {keep})");
        assert_eq!(refused, Some(if keep { "keep" } else { "save" }), "said not saved (keep {keep})");
    }
}
