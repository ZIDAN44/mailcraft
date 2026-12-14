//! An account removed leaves nothing to one added later under its id (GHSA-h8qq-2hj9-h9vg,
//! found in review).

use super::*;
use mailcraft_pgp as pgp;

fn pgpdata(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata").join(name)).unwrap()
}

/// An account added to the sample session, with Riley's certificate and OpenPGP key, Ana's key
/// confirmed, and Bo's being checked.
fn sealed_account(s: &mut Session, email: &str) -> String {
    let id = added(s, email);
    s.apply(Event::Identity { account: id.clone(), chain: riley().chain, older: Vec::new(), for_reading: false, error: None });
    let k = pgp::read_secret_key(&pgpdata("riley-secret.asc"), "").unwrap();
    s.apply(Event::PgpKeys { account: id.clone(), keys: vec![k.public], imported: Some(k.info.fingerprint), error: None });
    s.run("pgp.importPublic", &json!({"account": id, "data": pgpdata("ana.asc")})).unwrap();
    s.run("pgp.import", &json!({"account": id, "data": pgpdata("riley-secret.asc")})).unwrap();
    s.run("security.defaults", &json!({"account": id, "encrypt": true})).unwrap();
    assert!(s.identity(&id).is_some() && s.pgp_key(&id).is_some() && s.pgp_settings(&id).known["ana@posteo.example"].trusted());
    id
}

/// `email` added under `id`, an account's removed before: MailCraft opened again since, but with
/// all this session still has in memory of the one removed.
fn added_as(s: &mut Session, email: &str, id: &str) {
    s.gone_ids.clear();
    assert_eq!(added(s, email), id, "the same id");
}

fn added(s: &mut Session, email: &str) -> String {
    s.run("account.add", &json!({"email": email, "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string()
}

#[test]
fn an_account_added_later_gets_none_of_a_removed_ones_keys() {
    let mut s = sample_session("leaving-keys");
    s.clock.now = LATER;
    let id = sealed_account(&mut s, "zoe@example.org");
    s.run("account.remove", &json!({"account": id})).unwrap();
    added_as(&mut s, "bo@example.net", &id);
    assert!(s.identity(&id).is_none() && s.pgp_key(&id).is_none());
    assert!(s.smime_settings(&id).known.is_empty() && s.pgp_settings(&id).known.is_empty(), "nor the people it knew");
    assert!(!s.smime_settings(&id).encrypt && !s.smime_settings(&id).sign);
    assert!(!s.pgp_work_now().1, "no key of its own is being imported");
    // A check the one removed asked for answers nothing to this one.
    let ana = pgp::public_keys(&pgpdata("ana.asc")).unwrap();
    s.apply(Event::PgpChecked { account: id.clone(), keys: ana, keys_for: mailcraft_model::KeysFor::Imported, error: None });
    assert!(s.pgp_settings(&id).known.is_empty());
    // Kept on disk for neither.
    let kept: crate::PgpSettings = s.store.as_ref().unwrap().load_account_doc(&id, crate::PGP_DOC).unwrap_or_default();
    assert!(kept.known.is_empty());
}

/// Found in review: its own key and certificate, asked for before it was removed and answered
/// after one was added in its place, became the new one's (its id was the first one free). An
/// account added while MailCraft runs has an id of its own, and what's answered for one gone is
/// kept for no one, nor made its settings again.
#[test]
fn a_key_imported_for_an_account_removed_is_no_ones() {
    let mut s = sample_session("leaving-importing");
    s.clock.now = LATER;
    let id = added(&mut s, "zoe@example.org");
    s.run("pgp.import", &json!({"account": id, "data": pgpdata("riley-secret.asc")})).unwrap();
    s.run("account.remove", &json!({"account": id})).unwrap();
    let k = pgp::read_secret_key(&pgpdata("riley-secret.asc"), "").unwrap();
    let answers = [
        Event::PgpKeys { account: id.clone(), keys: vec![k.public], imported: Some(k.info.fingerprint), error: None },
        Event::Identity { account: id.clone(), chain: riley().chain, older: Vec::new(), for_reading: false, error: None },
    ];
    s.apply(answers[0].clone());
    s.apply(answers[1].clone());
    assert!(s.identity(&id).is_none() && s.pgp_settings(&id).keys.is_empty(), "kept for an account gone");
    let new = added(&mut s, "bo@example.net");
    for e in answers {
        s.apply(e);
    }
    assert!(s.identity(&new).is_none() && s.pgp_key(&new).is_none(), "the one added since has it");
    let kept: crate::PgpSettings = s.store.as_ref().unwrap().load_account_doc(&new, crate::PGP_DOC).unwrap_or_default();
    assert!(kept.keys.is_empty());
}

/// What was asked and seen of it goes too: its password asked again, its mail announced, its
/// changes not undone in the other's mailbox.
#[test]
fn an_account_added_later_starts_afresh() {
    let mut s = sample_session("leaving-rest");
    let id = added(&mut s, "zoe@example.org");
    let key = mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 5 };
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::NeedsPassword { error: "no".into() } });
    let asked = s.ask_password.iter().filter(|a| **a == id).count();
    s.seen_uid.insert((id.clone(), "INBOX".into()), (1, 900));
    s.arrived_invites.push(key.clone());
    let op = mailcraft_model::Op::SetFlag { keys: vec![key], flag: mailcraft_model::Flag::Seen, on: false };
    let mine = ("sample".to_string(), vec![op.clone()]);
    s.undo = vec![
        crate::session::Undo::Ops { ops: vec![(id.clone(), vec![op.clone()])] },
        crate::session::Undo::Ops { ops: vec![(id.clone(), vec![op]), mine] },
    ];
    s.run("account.remove", &json!({"account": id})).unwrap();
    added_as(&mut s, "bo@example.net", &id);
    assert!(!s.ask_password.contains(&id) && s.seen_uid.keys().all(|(a, _)| *a != id) && s.arrived_invites.is_empty());
    assert!(matches!(s.undo.as_slice(), [crate::session::Undo::Ops { ops }] if ops.len() == 1 && ops[0].0 == "sample"), "{:?}", s.undo);
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::NeedsPassword { error: "no".into() } });
    assert_eq!(s.ask_password.iter().filter(|a| **a == id).count(), asked, "asked for this one as it was for that one");
}

/// Moved to Microsoft Graph, it starts again as a new account, still with its certificates, its
/// choice to encrypt and the people's keys it knows.
#[test]
fn an_account_moved_to_graph_keeps_its_keys() {
    let mut s = sample_session("leaving-graph");
    s.clock.now = LATER;
    s.oauth_available = vec!["microsoft".into()];
    let first = added(&mut s, "first@example.org");
    let id = sealed_account(&mut s, "zoe@hotmail.com");
    // Its old id is the first one free after: not the new one's.
    s.run("account.remove", &json!({"account": first})).unwrap();
    let new = s.run("account.useGraph", &json!({"account": id})).unwrap()["account"].as_str().unwrap().to_string();
    assert!(s.identity(&new).is_some() && s.pgp_key(&new).is_some() && s.smime_settings(&new).encrypt);
    assert!(s.pgp_settings(&new).known["ana@posteo.example"].trusted());
    let kept: crate::PgpSettings = s.store.as_ref().unwrap().load_account_doc(&new, crate::PGP_DOC).unwrap();
    assert!(kept.known.contains_key("ana@posteo.example"), "on disk too");
}
