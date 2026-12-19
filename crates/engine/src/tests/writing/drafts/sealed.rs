//! A message to be encrypted, its account's own certificate or key not there to encrypt its
//! draft to: never handed out to be filed as it is (GHSA-8cfv-w723-3rmf), and never lost.

use super::*;
use mailcraft_model::{DRAFT_NO_KEY, DRAFT_NOT_ENCRYPTED};
use mailcraft_store::Store;

/// A server account's message, to be encrypted, with something written in it; the account has no
/// certificate and no OpenPGP key (one forgotten, or a smart card taken out, since it was chosen).
fn to_encrypt(name: &str) -> Session {
    let (mut s, id) =
        server_account(name, json!({"email": "zoe@example.org", "password": "pw"}), &[("INBOX", FolderRole::Inbox), ("Drafts", FolderRole::Drafts)]);
    writing(&mut s, &id);
    s
}

/// [`to_encrypt`] in a cache whose files can be made to fail.
fn to_encrypt_failing() -> Session {
    let mut s = Session::open(Some(Store::failing()), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let folders = [("INBOX", FolderRole::Inbox), ("Drafts", FolderRole::Drafts)]
        .iter()
        .map(|&(path, role)| mailcraft_model::Folder { account: id.clone(), path: path.into(), role, selectable: true, ..Default::default() })
        .collect();
    s.apply(Event::Folders { account: id.clone(), folders });
    writing(&mut s, &id);
    s
}

/// The message to be encrypted, written from `account`.
fn writing(s: &mut Session, account: &str) {
    s.run("mail.new", &json!({"account": account})).unwrap();
    s.run("compose.update", &json!({"to": "ann@example.org", "subject": "Plans", "body": "for Ann alone"})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        (c.encrypt, c.encrypt_auto) = (true, false);
    }
    s.take_jobs();
}

/// The account given a certificate to encrypt its drafts to (the network layer's answer played).
fn with_certificate(s: &mut Session) {
    let account = s.compose.as_ref().map(|c| c.account.clone()).unwrap_or_default();
    let p12 = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../smime/testdata/riley-aes.p12")).unwrap();
    let chain = mailcraft_smime::read_p12(&p12, "secret").unwrap().chain;
    s.apply(Event::Identity { account: account.clone(), chain, older: Vec::new(), for_reading: false, error: None });
    assert!(s.identity(&account).is_some());
}

/// What `unsent.json` keeps: the subjects.
fn kept_here(s: &Session) -> Vec<String> {
    let kept: Vec<crate::Compose> = s.store.as_ref().unwrap().load_doc("unsent.json").unwrap();
    kept.into_iter().map(|c| c.subject).collect()
}

/// The session MailCraft opens on the same cache, as after a crash: nothing kept as it closed.
fn opened_again(s: &Session) -> Session {
    Session::open(s.store.clone(), mailcraft_model::dates::Clock::new(NOW, 0))
}

fn plans(s: &Session) -> Vec<&crate::Compose> {
    s.all_composes().filter(|c| c.subject == "Plans").collect()
}

/// A draft filed as it is, or kept on this computer to be filed: what was handed out.
fn filed(s: &mut Session) -> Vec<Job> {
    s.take_jobs().into_iter().filter(|j| matches!(j, Job::SaveDraft { .. } | Job::KeepDraft { .. })).collect()
}

/// Found in a report: with nothing to encrypt it with, the draft was saved as it is, and the
/// server had in plain text what the message's encryption was for. Saved with Save, on its own
/// or as it's closed, it isn't: the message stays open, saying why.
#[test]
fn a_draft_with_nothing_to_encrypt_it_isnt_saved_as_it_is() {
    let mut s = to_encrypt("unsealed-save");
    let e = s.run("compose.saveDraft", &json!({}));
    assert!(matches!(&e, Err(CmdError::Failed(m)) if m == DRAFT_NO_KEY), "{e:?}");
    assert!(filed(&mut s).is_empty());
    assert!(s.compose.as_ref().is_some_and(|c| c.on_its_way.is_none() && c.saves == 0), "not on its way");
    // On its own, every few minutes: nothing either.
    s.clock.now += 3600;
    s.tick();
    assert!(filed(&mut s).is_empty());
    // Closed: it isn't, saying why, as when its draft can't be saved anywhere.
    let e = s.run("compose.close", &json!({}));
    assert!(matches!(&e, Err(CmdError::Failed(m)) if m == DRAFT_NO_KEY), "{e:?}");
    assert!(filed(&mut s).is_empty());
    assert!(s.saving.is_empty(), "nothing held for a save");
    assert!(s.compose.as_ref().is_some_and(|c| c.subject == "Plans" && c.encrypt), "still open");
}

/// As MailCraft closes, the message is kept on this computer as it is, never handed out to be
/// filed, and is being written again, still to be encrypted, when MailCraft opens.
#[test]
fn a_message_to_be_encrypted_open_as_mailcraft_closes_comes_back() {
    let mut s = to_encrypt("unsealed-close");
    assert_eq!(s.keep_drafts(), 1, "kept");
    assert!(filed(&mut s).is_empty());
    let again = Session::open(s.store.clone(), mailcraft_model::dates::Clock::new(NOW, 0));
    let back: Vec<_> = again.all_composes().filter(|c| c.subject == "Plans").collect();
    assert_eq!(back.len(), 1, "back once");
    assert!(back[0].encrypt && back[0].body.contains("for Ann alone"), "{:?}", back[0]);
    // Found in review: never saved, it was kept by its number here, and its first save, which
    // gave it a Message-ID, left it kept: back at every start. Kept with its Message-ID, it goes.
    let mut again = again;
    let open = plans(&again)[0].id;
    again.run("compose.activate", &json!({"id": open})).unwrap();
    with_certificate(&mut again);
    again.run("compose.saveDraft", &json!({})).unwrap();
    let (account, id) = again.compose.as_ref().map(|c| (c.account.clone(), c.draft_id.clone())).unwrap_or_default();
    again.apply(Event::DraftSaved { account, message_id: id, error: None });
    assert!(kept_here(&again).is_empty());
    assert!(plans(&opened_again(&again)).is_empty(), "not back");
}

/// Found in review: closing with a message to be encrypted whose save was still on its way, its
/// copy filed encrypted was that save's: what was written since was lost.
#[test]
fn what_was_written_after_a_save_is_kept_as_mailcraft_closes() {
    let mut s = to_encrypt("unsealed-written-since");
    with_certificate(&mut s);
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.take_jobs();
    assert!(s.compose.as_ref().is_some_and(|c| c.on_its_way.is_some()));
    s.run("compose.update", &json!({"body": "for Ann alone, and Bo"})).unwrap();
    s.take_jobs();
    assert_eq!(s.keep_drafts(), 1);
    let jobs = s.take_jobs();
    let sealed: Vec<String> = jobs
        .iter()
        .filter_map(|j| if let Job::SealDraft { raw, keep: true, .. } = j { Some(String::from_utf8_lossy(&raw.0).into_owned()) } else { None })
        .collect();
    assert_eq!(sealed.len(), 1, "{jobs:?}");
    assert!(sealed[0].contains("and Bo"), "{}", sealed[0]);
}

/// Found in review: a message to be encrypted kept here as it was refused, then filed encrypted
/// as MailCraft closed, stayed kept here too, and opened at every start beside its copy in
/// Drafts; and a draft that couldn't be kept as MailCraft closed was lost, the window closing
/// whatever. Kept encrypted, it's kept here no more; not kept, the window stays open with it.
#[test]
fn a_draft_kept_as_mailcraft_closes_is_said_kept_or_not() {
    let mut s = to_encrypt("unsealed-then-kept");
    assert!(s.run("compose.saveDraft", &json!({})).is_err());
    assert_eq!(kept_here(&s), ["Plans"]);
    with_certificate(&mut s);
    assert_eq!(s.keep_drafts(), 1);
    let (account, id) = s.compose.as_ref().map(|c| (c.account.clone(), c.draft_id.clone())).unwrap_or_default();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SealDraft { keep: true, .. })));
    s.apply(Event::DraftKept { account: account.clone(), message_id: id.clone(), error: None });
    assert!(kept_here(&s).is_empty(), "its copy kept encrypted");
    assert!(!s.take_unkept_on_close());
    // Not kept: kept here as it is, as a refusal is, and the window closes.
    s.apply(Event::DraftKept { account: account.clone(), message_id: id, error: Some("the disk is full".into()) });
    assert_eq!(kept_here(&s), ["Plans"]);
    assert!(!s.take_unkept_on_close());
    // A draft not to be encrypted that couldn't be kept: the window stays open, the message in it.
    if let Some(c) = s.compose.as_mut() {
        c.encrypt = false;
    }
    assert_eq!(s.keep_drafts(), 1);
    let id = s.compose.as_ref().map(|c| c.draft_id.clone()).unwrap_or_default();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::KeepDraft { .. })));
    s.apply(Event::DraftKept { account, message_id: id, error: Some("the disk is full".into()) });
    assert!(s.take_unkept_on_close(), "the window stays open");
    assert!(s.compose.as_ref().is_some_and(|c| c.subject == "Plans"));
}

/// Found in review: a draft refused was kept nowhere until MailCraft closed cleanly, and the
/// file it was kept in was emptied as it opened again: a crash, a kill or a power cut lost it.
/// It's kept at once, once however often it's refused, and stays kept as it opens again, until
/// it's thrown away (or saved encrypted, or sent).
#[test]
fn a_refused_draft_is_kept_here_at_once_until_it_goes() {
    let mut s = to_encrypt("unsealed-crash");
    assert!(s.run("compose.saveDraft", &json!({})).is_err());
    s.run("compose.update", &json!({"body": "for Ann alone, and soon"})).unwrap();
    assert!(s.run("compose.saveDraft", &json!({})).is_err());
    assert_eq!(kept_here(&s), ["Plans"], "kept once, as it was last");
    assert!(s.unsealed_open());
    // Crashed: nothing kept as it closed. Back, written on as it was last.
    let again = opened_again(&s);
    assert_eq!(plans(&again).len(), 1, "back once");
    assert!(plans(&again)[0].encrypt && plans(&again)[0].body.contains("and soon") && plans(&again)[0].unsealed_here);
    // Crashed again: still kept.
    let mut again = opened_again(&again);
    assert_eq!(plans(&again).len(), 1, "kept as it opened");
    // Thrown away: gone for good.
    let id = plans(&again)[0].id;
    again.run("compose.activate", &json!({"id": id})).unwrap();
    again.run("compose.discard", &json!({})).unwrap();
    assert!(kept_here(&again).is_empty());
    assert!(plans(&opened_again(&again)).is_empty());
}

/// Found in review: as MailCraft closed, a message to be encrypted was kept on this computer
/// alone even when its certificate was there, and Drafts never had its last version. It's
/// filed in Drafts encrypted, as the same draft (its Message-ID), and kept here as it is only
/// when that's refused (found in review: kept here in plain text at every quit too); saved
/// encrypted, this computer keeps it no more.
#[test]
fn with_its_certificate_a_message_to_be_encrypted_goes_to_drafts_encrypted_too() {
    let mut s = to_encrypt("unsealed-certificate");
    with_certificate(&mut s);
    assert_eq!(s.keep_drafts(), 1);
    let id = s.all_composes().find(|c| c.subject == "Plans").map(|c| c.draft_id.clone()).unwrap_or_default();
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::SealDraft { raw, keep: true, .. } if String::from_utf8_lossy(&raw.0).contains(&id))), "{jobs:?}");
    assert!(!jobs.iter().any(|j| matches!(j, Job::SaveDraft { .. } | Job::KeepDraft { .. })));
    assert!(kept_here(&s).is_empty(), "not in plain text");
    // Its encryption refused (the card taken out as it closed): kept here then.
    let account = s.compose.as_ref().map(|c| c.account.clone()).unwrap_or_default();
    s.apply(Event::DraftSaved { account, message_id: id.clone(), error: Some(DRAFT_NOT_ENCRYPTED.into()) });
    assert_eq!(kept_here(&s), ["Plans"]);
    // Opened again, and saved encrypted: kept here no more.
    let mut again = opened_again(&s);
    let open = plans(&again)[0].id;
    again.run("compose.activate", &json!({"id": open})).unwrap();
    with_certificate(&mut again);
    again.run("compose.saveDraft", &json!({})).unwrap();
    let account = again.compose.as_ref().map(|c| c.account.clone()).unwrap_or_default();
    again.apply(Event::DraftSaved { account, message_id: id.clone(), error: None });
    assert!(kept_here(&again).is_empty());
    assert!(!again.unsealed_open());
}

/// Found in review: keeping on this computer cut off the newest beyond its 20 and still counted
/// them kept, took a file it couldn't read for an empty one and wrote over it, and the window
/// closed whatever happened. Now the same message is kept once, and none is lost: what can't be
/// kept is an error, and nothing in the file changes.
#[test]
fn keeping_here_cuts_off_and_writes_over_nothing() {
    let mut s = to_encrypt_failing();
    let store = s.store.clone().unwrap();
    let others: Vec<crate::Compose> = (0..20).map(|i| crate::Compose { id: 1000 + i, subject: format!("Other {i}"), ..Default::default() }).collect();
    store.save_doc("unsent.json", &others).unwrap();
    let full = s.run("compose.keepAll", &json!({}));
    assert!(full.is_err(), "{full:?}");
    assert_eq!(kept_here(&s).len(), 20);
    assert!(!kept_here(&s).contains(&"Plans".to_string()));
    // Room for it: kept, and once however often.
    store.save_doc("unsent.json", &others[..2]).unwrap();
    s.run("compose.keepAll", &json!({})).unwrap();
    s.run("compose.keepAll", &json!({})).unwrap();
    assert_eq!(kept_here(&s), ["Other 0", "Other 1", "Plans"]);
    // Unreadable: an error, and what it holds is as it was.
    store.fail(Some("unsent.json"), None);
    assert!(s.run("compose.keepAll", &json!({})).is_err());
    assert!(s.run("compose.saveDraft", &json!({})).is_err());
    store.fail(None, None);
    assert_eq!(kept_here(&s), ["Other 0", "Other 1", "Plans"]);
    // Not written: an error.
    store.fail(None, Some("unsent.json"));
    assert!(s.run("compose.keepAll", &json!({})).is_err());
    store.fail(None, None);
}

/// Found in review: an account moved to Microsoft Graph took what this computer kept of its
/// messages with it, one still open with its draft refused included: a crash then lost it.
#[test]
fn a_refused_message_is_kept_as_its_account_moves_to_graph() {
    let mut s = Session::open(Some(temp("unsealed-graph")), mailcraft_model::dates::Clock::new(NOW, 0));
    s.oauth_available = vec!["microsoft".into()];
    let id = s.run("account.add", &json!({"email": "zoe@hotmail.com", "oauth": "microsoft"})).unwrap()["account"].as_str().unwrap().to_string();
    writing(&mut s, &id);
    assert!(s.run("compose.saveDraft", &json!({})).is_err(), "refused, and kept here");
    let new = s.run("account.useGraph", &json!({"account": id})).unwrap()["account"].as_str().unwrap().to_string();
    let kept: Vec<crate::Compose> = s.store.as_ref().unwrap().load_doc("unsent.json").unwrap();
    assert_eq!(kept.iter().map(|c| (c.subject.as_str(), c.account.as_str())).collect::<Vec<_>>(), [("Plans", new.as_str())]);
    let again = opened_again(&s);
    assert_eq!(plans(&again).len(), 1);
    assert!(plans(&again)[0].unsealed_here);
}

/// Found in review: a POP account's draft never leaves this computer, yet one to be encrypted
/// was refused like a server's. Kept as any draft.
#[test]
fn a_pop_accounts_draft_to_be_encrypted_is_kept_as_any() {
    let mut s = Session::open(Some(temp("unsealed-pop")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id =
        s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw", "pop": true})).unwrap()["account"].as_str().unwrap().to_string();
    writing(&mut s, &id);
    s.run("compose.saveDraft", &json!({})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SaveDraft { .. })));
    assert!(s.compose.as_ref().is_some_and(|c| !s.kept_here(c)));
}

/// Found in review, untested: a message to be encrypted whose draft is on its way as MailCraft
/// closes is kept here, and filed encrypted as the very draft on the way; one whose encrypted
/// save the network layer refused comes back, kept here.
#[test]
fn a_held_message_to_be_encrypted_is_kept_and_comes_back_refused() {
    let mut s = to_encrypt("unsealed-held");
    with_certificate(&mut s);
    s.run("compose.close", &json!({})).unwrap();
    let jobs = s.take_jobs();
    let Some(Job::SealDraft { raw, keep: false, .. }) = jobs.iter().find(|j| matches!(j, Job::SealDraft { .. })) else { panic!("{jobs:?}") };
    let on_its_way = raw.0.clone();
    assert_eq!(s.saving.len(), 1, "held");
    assert_eq!(s.keep_held().unwrap(), 1);
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::SealDraft { raw, keep: true, .. } if raw.0 == on_its_way)), "{jobs:?}");
    assert!(kept_here(&s).is_empty(), "not in plain text");
    // Refused as it closes: kept here then, though it's open nowhere.
    let (account, id) = (s.accounts[0].config.id.clone(), mailcraft_mime::written_message_id(&on_its_way));
    s.apply(Event::DraftKept { account, message_id: id, error: Some(DRAFT_NOT_ENCRYPTED.into()) });
    assert_eq!(kept_here(&s), ["Plans"]);
    assert!(!s.take_unkept_on_close());

    let mut s = to_encrypt("unsealed-held-refused");
    with_certificate(&mut s);
    s.run("compose.close", &json!({})).unwrap();
    let (account, id) = s.saving.first().map(|c| (c.account.clone(), c.draft_id.clone())).unwrap();
    s.apply(Event::DraftSaved { account, message_id: id, error: Some(DRAFT_NOT_ENCRYPTED.into()) });
    assert!(s.saving.is_empty());
    assert!(plans(&s).first().is_some_and(|c| c.window && c.unsealed_here), "back");
    assert_eq!(kept_here(&s), ["Plans"]);
}

/// Found in review: a message held for its encrypted save, which this computer couldn't keep
/// (`unsent.json` full, its certificate forgotten since), was lost while the close went on.
/// Still held, and an error.
#[test]
fn a_held_message_this_computer_couldnt_keep_stays_held() {
    let mut s = to_encrypt_failing();
    with_certificate(&mut s);
    s.run("compose.close", &json!({})).unwrap();
    s.take_jobs();
    assert_eq!(s.saving.len(), 1, "held");
    let account = s.accounts[0].config.id.clone();
    s.forget_identity(&account).unwrap();
    let others: Vec<crate::Compose> = (0..20).map(|i| crate::Compose { id: 1000 + i, subject: format!("Other {i}"), ..Default::default() }).collect();
    s.store.clone().unwrap().save_doc("unsent.json", &others).unwrap();
    assert!(s.keep_held().is_err());
    assert_eq!(s.saving.len(), 1, "still held");
    assert!(s.run("compose.keepAll", &json!({})).is_err(), "the close doesn't go on");
}

/// Found in review: when this computer couldn't keep a refused draft, the refusal saying it was
/// kept here was all that was said. It says it wasn't.
#[test]
fn a_refused_draft_not_kept_here_says_so() {
    let mut s = to_encrypt_failing();
    s.store.clone().unwrap().fail(None, Some("unsent.json"));
    let e = s.run("compose.saveDraft", &json!({})).unwrap_err().to_string();
    assert!(e.contains(mailcraft_model::DRAFT_NOT_KEPT), "{e}");
    assert!(!e.contains("it's kept on this computer"), "{e}");
    // Kept nowhere: the browser still asks before its page goes.
    assert!(s.unsealed_open(), "the server has no copy of it either");
    // The same from the network layer's refusal.
    s.store.clone().unwrap().fail(None, None);
    with_certificate(&mut s);
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.take_jobs();
    s.store.clone().unwrap().fail(None, Some("unsent.json"));
    let (account, id) = s.compose.as_ref().map(|c| (c.account.clone(), c.draft_id.clone())).unwrap();
    s.apply(Event::DraftSaved { account, message_id: id, error: Some(DRAFT_NOT_ENCRYPTED.into()) });
    let said = s.notices.last().map(|n| n.text.clone()).unwrap_or_default();
    assert!(said.contains(mailcraft_model::DRAFT_NOT_KEPT), "{said}");
}

/// Found in review: an encrypted save on its way, the certificate forgotten, Save pressed: the
/// newer version was refused and kept here, then the older save said done took it away. It
/// stays until a save made after it is done.
#[test]
fn an_older_save_done_leaves_the_newer_version_kept() {
    let mut s = to_encrypt("unsealed-race");
    with_certificate(&mut s);
    s.run("compose.saveDraft", &json!({})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SealDraft { .. })));
    let account = s.compose.as_ref().map(|c| c.account.clone()).unwrap();
    s.forget_identity(&account).unwrap();
    s.run("compose.update", &json!({"body": "for Ann alone, and newer"})).unwrap();
    assert!(s.run("compose.saveDraft", &json!({})).is_err());
    let kept_body = |s: &Session| -> Vec<String> {
        let kept: Vec<crate::Compose> = s.store.as_ref().unwrap().load_doc("unsent.json").unwrap();
        kept.into_iter().map(|c| c.body).collect()
    };
    assert_eq!(kept_body(&s), ["for Ann alone, and newer"]);
    let id = s.compose.as_ref().map(|c| c.draft_id.clone()).unwrap();
    s.apply(Event::DraftSaved { account: account.clone(), message_id: id.clone(), error: None });
    assert_eq!(kept_body(&s), ["for Ann alone, and newer"], "the older save leaves it");
    assert!(s.compose.as_ref().is_some_and(|c| c.unsealed_here));
    // Saved encrypted again, after it: no longer kept here.
    with_certificate(&mut s);
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.take_jobs();
    s.apply(Event::DraftSaved { account, message_id: id, error: None });
    assert!(kept_body(&s).is_empty());
}

/// Found in review: removing an account left what was kept here of its messages, to be
/// encrypted or not, in `unsent.json` (in the browser too, whose storage keeps it). It goes.
#[test]
fn a_removed_accounts_messages_kept_here_go() {
    let mut s = to_encrypt("unsealed-removed");
    assert!(s.run("compose.saveDraft", &json!({})).is_err());
    assert_eq!(kept_here(&s), ["Plans"]);
    let account = s.compose.as_ref().map(|c| c.account.clone()).unwrap();
    s.run("account.remove", &json!({"account": account})).unwrap();
    assert!(kept_here(&s).is_empty());
}

/// Found in review: when `unsent.json` couldn't be written as MailCraft opened, the messages
/// kept for want of an account opened then, and again at the next start. They wait for a start
/// that can write it.
#[test]
fn messages_kept_for_want_of_an_account_open_once() {
    let s = to_encrypt_failing();
    let store = s.store.clone().unwrap();
    let homeless = crate::Compose { id: 7, account: "gone".into(), subject: "Homeless".into(), ..Default::default() };
    store.save_doc("unsent.json", &[homeless]).unwrap();
    store.fail(None, Some("unsent.json"));
    let first = opened_again(&s);
    assert!(!first.all_composes().any(|c| c.subject == "Homeless"), "not opened");
    store.fail(None, None);
    let second = opened_again(&s);
    assert!(second.all_composes().any(|c| c.subject == "Homeless"), "opened");
    assert!(!opened_again(&s).all_composes().any(|c| c.subject == "Homeless"), "once");
}

/// The bodies `unsent.json` keeps.
fn kept_bodies(s: &Session) -> Vec<String> {
    let kept: Vec<crate::Compose> = s.store.as_ref().unwrap().load_doc("unsent.json").unwrap();
    kept.into_iter().map(|c| c.body).collect()
}

/// Found in review: an encrypted save refused (as the network layer encrypted it) before an
/// earlier save of the message was done: the newer version wasn't kept here, and the earlier
/// save's end said it was saved, so closing let it go. Kept, and still to be saved.
#[test]
fn a_refusal_before_an_earlier_save_is_done_keeps_the_newer_version() {
    let mut s = to_encrypt("unsealed-out-of-order");
    with_certificate(&mut s);
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.run("compose.update", &json!({"body": "for Ann alone, and newer"})).unwrap();
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.take_jobs();
    let (account, id) = s.compose.as_ref().map(|c| (c.account.clone(), c.draft_id.clone())).unwrap();
    // The second's encryption refused, before the first is said done.
    s.apply(Event::DraftSaved { account: account.clone(), message_id: id.clone(), error: Some(DRAFT_NOT_ENCRYPTED.into()) });
    assert_eq!(kept_bodies(&s), ["for Ann alone, and newer"]);
    s.apply(Event::DraftSaved { account, message_id: id, error: None });
    assert_eq!(kept_bodies(&s), ["for Ann alone, and newer"], "still kept");
    let c = s.compose.as_ref().unwrap();
    assert!(c.unsealed_here && c.saved_as.is_none() && c.made.is_none(), "not taken for saved");
}

/// Found in review: what was kept here of a message stayed once its encryption was turned off
/// (as the refusal suggests) or it was saved as any other: it opened at every start, over the
/// newer draft, and filled the file. It goes.
#[test]
fn a_message_no_longer_to_be_encrypted_isnt_kept_here() {
    let mut s = to_encrypt("unsealed-turned-off");
    assert!(s.run("compose.saveDraft", &json!({})).is_err());
    assert_eq!(kept_here(&s), ["Plans"]);
    s.run("compose.security", &json!({"encrypt": false})).unwrap();
    assert!(kept_here(&s).is_empty());
    assert!(!s.unsealed_open());
    // Kept from before, and saved now as it is: it goes once saved.
    let c = s.compose.clone().unwrap();
    s.store.clone().unwrap().save_doc("unsent.json", &[c]).unwrap();
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.take_jobs();
    let (account, id) = s.compose.as_ref().map(|c| (c.account.clone(), c.draft_id.clone())).unwrap();
    s.apply(Event::DraftSaved { account, message_id: id, error: None });
    assert!(kept_here(&s).is_empty());
}

/// Found in review: a message held for its encrypted save, whose encryption is refused as
/// MailCraft closes, kept nowhere (`unsent.json` full): it comes back open, and the window
/// doesn't close.
#[test]
fn a_refusal_as_mailcraft_closes_that_cant_be_kept_opens_again() {
    let mut s = to_encrypt_failing();
    with_certificate(&mut s);
    s.run("compose.close", &json!({})).unwrap();
    s.take_jobs();
    assert_eq!(s.keep_held().unwrap(), 1);
    let jobs = s.take_jobs();
    let Some(Job::SealDraft { raw, .. }) = jobs.iter().find(|j| matches!(j, Job::SealDraft { keep: true, .. })) else { panic!("{jobs:?}") };
    let id = mailcraft_mime::written_message_id(&raw.0);
    let others: Vec<crate::Compose> = (0..20).map(|i| crate::Compose { id: 1000 + i, subject: format!("Other {i}"), ..Default::default() }).collect();
    s.store.clone().unwrap().save_doc("unsent.json", &others).unwrap();
    let account = s.accounts[0].config.id.clone();
    s.apply(Event::DraftKept { account, message_id: id, error: Some(DRAFT_NOT_ENCRYPTED.into()) });
    assert!(s.take_unkept_on_close());
    assert!(plans(&s).first().is_some_and(|c| c.window && c.unsealed_here), "open again");
}

/// Found in review: a close that couldn't keep everything, tried again, kept each message as a
/// draft of its own once more (another Message-ID), and Drafts had two. The same draft.
#[test]
fn keeping_again_after_a_close_that_failed_keeps_the_same_draft() {
    let mut s = to_encrypt_failing();
    if let Some(c) = s.compose.as_mut() {
        c.encrypt = false;
    }
    let homeless =
        crate::Compose { id: 77, account: "gone".into(), subject: "Homeless".into(), body: "x".into(), window: true, ..Default::default() };
    s.composes.push(homeless);
    let others: Vec<crate::Compose> = (0..20).map(|i| crate::Compose { id: 1000 + i, subject: format!("Other {i}"), ..Default::default() }).collect();
    s.store.clone().unwrap().save_doc("unsent.json", &others).unwrap();
    let kept = |s: &mut Session| -> Vec<String> {
        s.take_jobs()
            .into_iter()
            .filter_map(|j| match j {
                Job::KeepDraft { raw, .. } => Some(mailcraft_mime::written_message_id(&raw)),
                _ => None,
            })
            .collect()
    };
    assert!(s.run("compose.keepAll", &json!({})).is_err());
    let first = kept(&mut s);
    assert!(s.run("compose.keepAll", &json!({})).is_err());
    let again = kept(&mut s);
    assert_eq!(first.len(), 1);
    assert_eq!(first, again);
}

/// Found in review: a save while the account's key was being imported was told there's none.
/// While an import is on its way it's said to wait for it; once that ends, as before.
#[test]
fn a_save_while_the_key_is_imported_waits_for_it() {
    let mut s = to_encrypt("unsealed-key-coming");
    let account = s.compose.as_ref().map(|c| c.account.clone()).unwrap();
    s.import_pgp_key_data(&account, b"a key".to_vec(), "").unwrap();
    let e = s.run("compose.saveDraft", &json!({}));
    assert!(matches!(&e, Err(CmdError::Failed(m)) if m == mailcraft_model::DRAFT_KEY_NOT_READY), "{e:?}");
    assert!(filed(&mut s).is_empty());
    s.apply(Event::PgpKeys { account: account.clone(), keys: Vec::new(), imported: None, error: Some("not a key".into()) });
    let e = s.run("compose.saveDraft", &json!({}));
    assert!(matches!(&e, Err(CmdError::Failed(m)) if m == DRAFT_NO_KEY), "{e:?}");
    // A certificate's import the same.
    s.import_identity_data(&account, b"a certificate".to_vec(), "").unwrap();
    let e = s.run("compose.saveDraft", &json!({}));
    assert!(matches!(&e, Err(CmdError::Failed(m)) if m == mailcraft_model::DRAFT_KEY_NOT_READY), "{e:?}");
    s.apply(Event::Identity {
        account: account.clone(),
        chain: Vec::new(),
        older: Vec::new(),
        for_reading: false,
        error: Some("not a certificate".into()),
    });
    let e = s.run("compose.saveDraft", &json!({}));
    assert!(matches!(&e, Err(CmdError::Failed(m)) if m == DRAFT_NO_KEY), "{e:?}");
    // Answered without an error, none to use: as before too.
    s.import_identity_data(&account, b"a certificate".to_vec(), "").unwrap();
    s.apply(Event::Identity { account: account.clone(), chain: Vec::new(), older: Vec::new(), for_reading: false, error: None });
    let e = s.run("compose.saveDraft", &json!({}));
    assert!(matches!(&e, Err(CmdError::Failed(m)) if m == DRAFT_NO_KEY), "{e:?}");
    // Its account removed as one is imported: another added under its id waits for none.
    s.import_identity_data(&account, b"a certificate".to_vec(), "").unwrap();
    s.run("account.remove", &json!({"account": account})).unwrap();
    assert!(!s.keys_coming.contains(&account));
}

/// Found in the sixth review: a POP account's message to be encrypted, open as MailCraft closed,
/// was handed out to be filed encrypted; refused (its certificate unreadable), it wasn't kept
/// anywhere, and the window closed. Kept on this computer as it is, as a POP account's drafts
/// always are.
#[test]
fn a_pop_accounts_draft_refused_as_mailcraft_closes_is_kept() {
    let mut s = Session::open(Some(temp("unsealed-pop-close")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id =
        s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw", "pop": true})).unwrap()["account"].as_str().unwrap().to_string();
    writing(&mut s, &id);
    with_certificate(&mut s);
    assert_eq!(s.keep_drafts(), 1);
    let jobs = s.take_jobs();
    let Some(Job::SealDraft { raw, keep: true, .. }) = jobs.iter().find(|j| matches!(j, Job::SealDraft { .. })) else { panic!("{jobs:?}") };
    let message_id = mailcraft_mime::written_message_id(&raw.0);
    s.apply(Event::DraftKept { account: id, message_id, error: Some("the certificate can't be read".into()) });
    assert_eq!(kept_here(&s), ["Plans"], "kept here");
    assert!(!s.take_unkept_on_close());
    assert_eq!(plans(&opened_again(&s)).len(), 1, "back as it opens");
}

/// Found in the sixth review: refused and kept here, then saved and closed, then kept encrypted
/// as MailCraft closed before that save was said done: the older version kept here stayed, and
/// opened at the next start, its save replacing the newer draft. Kept, it goes.
#[test]
fn a_draft_kept_encrypted_as_mailcraft_closes_isnt_kept_here_too() {
    let mut s = to_encrypt("unsealed-stale");
    assert!(s.run("compose.saveDraft", &json!({})).is_err());
    assert_eq!(kept_here(&s), ["Plans"]);
    with_certificate(&mut s);
    s.run("compose.close", &json!({})).unwrap();
    s.take_jobs();
    assert_eq!(s.saving.len(), 1, "held");
    assert_eq!(s.keep_held().unwrap(), 1);
    let jobs = s.take_jobs();
    let Some(Job::SealDraft { raw, keep: true, .. }) = jobs.iter().find(|j| matches!(j, Job::SealDraft { .. })) else { panic!("{jobs:?}") };
    let (account, message_id) = (s.accounts[0].config.id.clone(), mailcraft_mime::written_message_id(&raw.0));
    s.apply(Event::DraftKept { account, message_id, error: None });
    assert!(kept_here(&s).is_empty(), "not kept here too");
    assert!(plans(&opened_again(&s)).is_empty());
}

/// Found in the sixth review: a message held for its save, not to be encrypted, kept as
/// MailCraft closed and not kept after all, was gone: the window stayed open, empty. It's open
/// again, the window staying open with it.
#[test]
fn a_held_message_not_kept_as_mailcraft_closes_comes_back() {
    let mut s = to_encrypt("held-not-kept");
    if let Some(c) = s.compose.as_mut() {
        c.encrypt = false;
    }
    s.run("compose.close", &json!({})).unwrap();
    s.take_jobs();
    assert_eq!(s.keep_held().unwrap(), 1);
    let jobs = s.take_jobs();
    let Some(Job::KeepDraft { raw, .. }) = jobs.iter().find(|j| matches!(j, Job::KeepDraft { .. })) else { panic!("{jobs:?}") };
    let (account, message_id) = (s.accounts[0].config.id.clone(), mailcraft_mime::written_message_id(raw));
    s.apply(Event::DraftKept { account, message_id, error: Some("the disk is full".into()) });
    assert!(s.take_unkept_on_close(), "the window stays open");
    assert!(plans(&s).first().is_some_and(|c| c.window), "open again");
}

/// Found in the sixth review: a draft kept because too many saves went unanswered, while
/// MailCraft was in use, held the next close once when it wasn't kept. It's open again, and the
/// close isn't held.
#[test]
fn a_draft_kept_while_in_use_holds_no_close() {
    let mut s = to_encrypt("held-overflow");
    if let Some(c) = s.compose.as_mut() {
        c.encrypt = false;
    }
    let first = s.compose.clone().unwrap();
    s.saving = (0..64).map(|i| crate::Compose { id: 5000 + i, on_its_way: None, ..first.clone() }).collect();
    s.saving[0] = crate::Compose { id: 4999, subject: "Oldest".into(), draft_id: String::new(), ..first.clone() };
    s.run("compose.close", &json!({})).unwrap();
    let jobs = s.take_jobs();
    let Some(Job::KeepDraft { raw, .. }) = jobs.iter().find(|j| matches!(j, Job::KeepDraft { .. })) else { panic!("{jobs:?}") };
    let (account, message_id) = (s.accounts[0].config.id.clone(), mailcraft_mime::written_message_id(raw));
    s.apply(Event::DraftKept { account, message_id, error: Some("the disk is full".into()) });
    assert!(!s.take_unkept_on_close(), "no close held");
    assert!(s.all_composes().any(|c| c.subject == "Oldest" && c.window), "open again");
}

/// Found in the seventh review: a draft with a copy in Drafts already, its saves refused, was
/// kept on this computer under a new Message-ID each time: every autosave another copy, past 20
/// the newest not kept, and each opened again at every start. It's kept once, as it was last,
/// and opens again once.
#[test]
fn a_saved_drafts_refused_saves_are_kept_once() {
    let mut s = to_encrypt("unsealed-saved-copy");
    let account = s.compose.as_ref().map(|c| c.account.clone()).unwrap();
    // Its copy in Drafts, from before the encryption was chosen.
    let copy = mailcraft_model::MessageKey { account, validity: 1, uid: 7, folder: "Drafts".into() };
    if let Some(c) = s.compose.as_mut() {
        (c.draft, c.draft_id) = (Some(copy), "<plans@example.org>".into());
    }
    for body in ["for Ann alone, and soon", "for Ann alone, and sooner", "for Ann alone, today"] {
        s.run("compose.update", &json!({"body": body})).unwrap();
        assert!(s.run("compose.saveDraft", &json!({})).is_err());
    }
    assert_eq!(kept_here(&s), ["Plans"], "kept once");
    let again = opened_again(&s);
    assert_eq!(plans(&again).len(), 1, "back once");
    assert!(plans(&again)[0].body.contains("today"));
}

/// A message held for its encrypted save, a message of no account beside it, and `unsent.json`
/// full: what a close finds when this computer can't keep everything.
fn held_and_homeless() -> Session {
    let mut s = to_encrypt_failing();
    with_certificate(&mut s);
    s.run("compose.close", &json!({})).unwrap();
    s.take_jobs();
    assert_eq!(s.saving.len(), 1, "held");
    s.composes.push(crate::Compose {
        id: 77,
        account: "gone".into(),
        subject: "Homeless".into(),
        body: "x".into(),
        window: true,
        ..Default::default()
    });
    let others: Vec<crate::Compose> = (0..20).map(|i| crate::Compose { id: 1000 + i, subject: format!("Other {i}"), ..Default::default() }).collect();
    s.store.clone().unwrap().save_doc("unsent.json", &others).unwrap();
    s
}

/// Found in the ninth review: when `unsent.json` couldn't take a message of no account, the
/// close stopped before keeping those held for their save: at the last panic, they were lost.
/// They're handed out to be kept all the same, and the error said.
#[test]
fn a_close_that_cant_keep_one_still_keeps_those_held() {
    let mut s = held_and_homeless();
    assert!(s.keep_all().is_err());
    assert!(s.saving.is_empty(), "handed out");
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::SealDraft { keep: true, .. })), "{jobs:?}");
}

/// Found in the ninth review: a close that failed left what it had handed out to be kept as the
/// close's: its refusal, later, cancelled the next close once for nothing. It's no close's.
#[test]
fn a_failed_closes_keeps_hold_no_later_close() {
    let mut s = held_and_homeless();
    assert!(s.run("compose.keepAll", &json!({})).is_err());
    let jobs = s.take_jobs();
    let Some(Job::SealDraft { raw, .. }) = jobs.iter().find(|j| matches!(j, Job::SealDraft { keep: true, .. })) else { panic!("{jobs:?}") };
    let (account, id) = (s.accounts[0].config.id.clone(), mailcraft_mime::written_message_id(&raw.0));
    s.apply(Event::DraftKept { account, message_id: id, error: Some(DRAFT_NOT_ENCRYPTED.into()) });
    assert!(!s.take_unkept_on_close());
    assert!(plans(&s).first().is_some_and(|c| c.window), "open again, the window open anyway");
}

/// Found in the thirty-sixth review: refused with a save still on its way, then sent and taken
/// back with Undo, a message counted as kept on this computer alone, and still did once it was
/// saved encrypted again.
#[test]
fn a_message_taken_back_isnt_kept_here_any_more() {
    let mut s = to_encrypt("unsealed-undone");
    let mut c = s.compose.take().unwrap();
    (c.unsealed_here, c.refused_with, c.saves) = (true, 1, 0);
    let until = NOW + 10;
    s.undo_holds.push(crate::session::UndoHold { account: c.account.clone(), id: c.id, until, compose: c });
    s.run("outbox.undoSend", &json!({})).unwrap();
    assert_eq!(plans(&s).len(), 1);
    assert!(!s.unsealed_open() && plans(&s)[0].refused_with == 0, "not kept here");
    // Refused now, it's kept here; saved encrypted, it's the server's.
    assert!(s.run("compose.saveDraft", &json!({})).is_err());
    assert!(s.unsealed_open());
    with_certificate(&mut s);
    s.run("compose.saveDraft", &json!({})).unwrap();
    let (account, id) = s.compose.as_ref().map(|c| (c.account.clone(), c.draft_id.clone())).unwrap();
    s.apply(Event::DraftSaved { account, message_id: id, error: None });
    assert!(!s.unsealed_open() && kept_here(&s).is_empty());
}

/// Found in the thirty-seventh review: a message handed out to be kept as a close that didn't go
/// through began, then sent, was written to `unsent.json` as it is when it couldn't be kept, or
/// came back open when it wasn't to be encrypted. Sent, there's nothing to keep; one whose send
/// failed is kept as before.
#[test]
fn a_message_sent_since_a_close_isnt_kept() {
    for (encrypt, went) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut s = to_encrypt("unsealed-sent-since");
        with_certificate(&mut s);
        s.compose.as_mut().unwrap().encrypt = encrypt;
        assert_eq!(s.keep_all().unwrap(), 1);
        let jobs = s.take_jobs();
        let raw = jobs.iter().find_map(|j| match j {
            Job::SealDraft { raw, .. } => Some(raw.0.clone()),
            Job::KeepDraft { raw, .. } => Some(raw.clone()),
            _ => None,
        });
        let message_id = mailcraft_mime::written_message_id(&raw.unwrap_or_else(|| panic!("{jobs:?}")));
        // Sent, as it's written to go (signing and encrypting it has tests of its own).
        let c = s.compose.as_mut().unwrap();
        (c.encrypt, c.encrypt_auto) = (false, false);
        s.run("compose.send", &json!({})).unwrap();
        let (account, id) = (s.accounts[0].config.id.clone(), s.compose.as_ref().or(s.composes.first()).map(|c| c.id));
        let id = id.unwrap_or_else(|| panic!("still being sent"));
        if went {
            s.apply(Event::Sent { account: account.clone(), id });
        } else {
            s.apply(Event::SendFailed { account: account.clone(), id, error: "no such person".into() });
            s.compose.iter_mut().chain(s.composes.iter_mut()).for_each(|c| c.encrypt = encrypt);
        }
        assert_eq!(plans(&s).len(), usize::from(!went));
        s.take_unkept_on_close();
        let said = s.notices.len();
        s.apply(Event::DraftKept { account, message_id, error: Some("the disk is full".into()) });
        assert_eq!(plans(&s).len(), usize::from(!went), "{encrypt} {went}");
        assert_eq!(
            (kept_here(&s).is_empty(), s.notices.len() == said, s.take_unkept_on_close()),
            (went || !encrypt, went, !went && !encrypt),
            "{encrypt} {went}"
        );
        assert!(s.sealing.is_empty());
    }
}

/// Found in the thirty-eighth review: one thrown away since such a close, or whose account was
/// removed, came back the same way (an account removed while a data file is read into it, or
/// whose file couldn't be opened, too: the fortieth). One closed into Drafts isn't gone: it's
/// kept, as before.
#[test]
fn a_message_gone_since_a_close_isnt_kept() {
    for encrypt in [true, false] {
        for way in ["discard", "close", "remove", "importing", "unopened", "save"] {
            let mut s = to_encrypt("unsealed-gone-since");
            with_certificate(&mut s);
            s.compose.as_mut().unwrap().encrypt = encrypt;
            assert_eq!(s.keep_all().unwrap(), 1);
            let raw = s.take_jobs().into_iter().find_map(|j| match j {
                Job::SealDraft { raw, .. } => Some(raw.0.clone()),
                Job::KeepDraft { raw, .. } => Some(raw),
                _ => None,
            });
            let message_id = mailcraft_mime::written_message_id(&raw.unwrap());
            let account = s.accounts[0].config.id.clone();
            match way {
                "discard" => s.run("compose.discard", &json!({})).map(drop).unwrap(),
                "close" => s.run("compose.close", &json!({"save": false})).map(drop).unwrap(),
                "remove" => s.run("account.remove", &json!({"account": account})).map(drop).unwrap(),
                "importing" | "unopened" => {
                    s.apply(Event::ImportProgress { account: account.clone(), progress: Default::default() });
                    if way == "importing" {
                        s.run("account.remove", &json!({"account": account})).unwrap();
                    }
                    let error = (way == "unopened").then(|| "no such file".to_string());
                    s.apply(Event::Imported { account: account.clone(), messages: 0, skipped: 0, done: true, error, report: None });
                    assert!(s.accounts.is_empty(), "{way}");
                }
                _ => s.run("compose.close", &json!({})).map(drop).unwrap(),
            }
            let name = format!("{encrypt} {way}");
            let open = plans(&s).len();
            assert_eq!(open, usize::from(matches!(way, "remove" | "importing" | "unopened")), "{name}");
            s.take_unkept_on_close();
            let said = s.notices.len();
            s.apply(Event::DraftKept { account, message_id, error: Some("the disk is full".into()) });
            let kept = (kept_here(&s).len(), plans(&s).len() - open, s.notices.len() - said, s.take_unkept_on_close());
            if way == "save" {
                assert!(kept.0 + kept.1 > 0, "{name}: {kept:?}");
            } else {
                assert_eq!(kept, (0, 0, 0, false), "{name}");
            }
            assert!(s.sealing.is_empty(), "{name}");
        }
    }
}

/// Found in the thirty-ninth review: an account moved to Microsoft Graph isn't gone. A message
/// closed into Drafts, handed out by a close that didn't go through, isn't lost when it couldn't be
/// kept; kept, its copy here goes. Open again, its old draft and source on the server are no
/// more, nor the save on its way (found in the fortieth: it wasn't saved on its own again).
#[test]
fn a_closed_message_is_kept_as_its_account_moves_to_graph() {
    for (encrypt, refused) in [(true, true), (false, true), (true, false), (false, false)] {
        let name = format!("{encrypt} {refused}");
        let mut s = Session::open(Some(temp("unsealed-graph-closed")), mailcraft_model::dates::Clock::new(NOW, 0));
        s.oauth_available = vec!["microsoft".into()];
        let added = s.run("account.add", &json!({"email": "zoe@hotmail.com", "oauth": "microsoft"})).unwrap();
        let id = added["account"].as_str().unwrap().to_string();
        let folder =
            |path: &str, role| mailcraft_model::Folder { account: id.clone(), path: path.into(), role, selectable: true, ..Default::default() };
        s.apply(Event::Folders { account: id.clone(), folders: vec![folder("INBOX", FolderRole::Inbox), folder("Drafts", FolderRole::Drafts)] });
        writing(&mut s, &id);
        with_certificate(&mut s);
        s.compose.as_mut().unwrap().encrypt = encrypt;
        let old = mailcraft_model::MessageKey { account: id.clone(), folder: "Drafts".into(), validity: 1, uid: 7 };
        let c = s.compose.as_mut().unwrap();
        (c.draft, c.source) = (Some(old.clone()), Some(old));
        s.run("compose.close", &json!({})).unwrap();
        s.take_jobs();
        assert_eq!(s.keep_held().unwrap(), 1, "{name}");
        let raw = s.take_jobs().into_iter().find_map(|j| match j {
            Job::SealDraft { raw, .. } => Some(raw.0.clone()),
            Job::KeepDraft { raw, .. } => Some(raw),
            _ => None,
        });
        let message_id = mailcraft_mime::written_message_id(&raw.unwrap());
        let drafted = message_id.clone();
        s.run("account.useGraph", &json!({"account": id})).unwrap();
        s.apply(Event::DraftKept { account: id.clone(), message_id, error: refused.then(|| "the disk is full".into()) });
        assert_eq!(kept_here(&s).len() + plans(&s).len(), usize::from(refused), "{name}: {:?} {}", kept_here(&s), plans(&s).len());
        let kept: Vec<crate::Compose> = s.store.as_ref().unwrap().load_doc("unsent.json").unwrap();
        for c in kept.iter().chain(plans(&s)) {
            assert!(c.draft.is_none() && c.source.is_none() && c.on_its_way.is_none() && c.saves == 0, "{name}: {c:?}");
            assert_eq!(mailcraft_model::thread::norm_id(&c.draft_id), mailcraft_model::thread::norm_id(&drafted), "{name}");
        }
        assert!(s.sealing.is_empty(), "{name}");
    }
}
