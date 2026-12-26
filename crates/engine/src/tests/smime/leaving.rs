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
/// choice to encrypt and the people's keys it knows, under its id (what its keys' secret parts
/// are kept by; the worker's own test is in `mailcraft-cli`, which has both).
#[test]
fn an_account_moved_to_graph_keeps_its_keys() {
    let mut s = sample_session("leaving-graph");
    s.clock.now = LATER;
    s.oauth_available = vec!["microsoft".into()];
    let first = added(&mut s, "first@example.org");
    let id = sealed_account(&mut s, "zoe@hotmail.com");
    s.run("account.remove", &json!({"account": first})).unwrap();
    s.take_jobs();
    // Refused, nothing of it goes: it went, its keys with it, before it was found refused.
    s.org.allowed_domains = Some(vec!["studio.example".into()]);
    s.run("account.useGraph", &json!({"account": id})).unwrap_err();
    assert!(s.pgp_key(&id).is_some() && s.take_jobs().is_empty());
    s.org.allowed_domains = None;
    let new = s.run("account.useGraph", &json!({"account": id})).unwrap()["account"].as_str().unwrap().to_string();
    assert_eq!(new, id, "though another is free before it");
    let jobs = s.take_jobs();
    assert!(matches!(&jobs[..], [Job::Categories { .. }, Job::StartOver { account }, .., Job::SignIn { .. }] if *account == id), "{jobs:?}");
    assert!(s.identity(&new).is_some() && s.pgp_key(&new).is_some() && s.smime_settings(&new).encrypt);
    assert!(s.pgp_settings(&new).known["ana@posteo.example"].trusted());
    let kept: crate::PgpSettings = s.store.as_ref().unwrap().load_account_doc(&new, crate::PGP_DOC).unwrap();
    assert!(kept.known.contains_key("ana@posteo.example"), "on disk too");
}

/// Found in the thirty-second review: a message closed while it was being signed was let go as
/// its account was removed or moved, and shown nowhere. It wasn't sent: it's open again.
#[test]
fn a_message_being_signed_as_its_account_leaves_comes_back() {
    for leave in ["account.remove", "account.useGraph"] {
        let mut s = sample_session("leaving-signing");
        s.clock.now = LATER;
        s.oauth_available = vec!["microsoft".into()];
        let id = s.run("account.add", &json!({"email": "riley@hotmail.com", "oauth": "microsoft"})).unwrap()["account"].as_str().unwrap().to_string();
        s.apply(Event::Identity { account: id.clone(), chain: riley().chain, older: Vec::new(), for_reading: false, error: None });
        for closed in [true, false] {
            s.run("mail.new", &json!({"account": id})).unwrap();
            s.run("compose.update", &json!({"to": "ana@posteo.example", "subject": "Reel", "body": "Frames"})).unwrap();
            s.run("compose.security", &json!({"sign": true})).unwrap();
            assert!(s.run("compose.send", &json!({})).unwrap().get("protecting").is_some(), "{leave}");
            if closed {
                s.run("compose.close", &json!({})).unwrap();
            }
        }
        s.run(leave, &json!({"account": id})).unwrap();
        let back: Vec<_> = s.all_composes().map(|c| (c.sending, c.error.is_some(), c.subject.as_str(), c.body.starts_with("Frames"))).collect();
        assert_eq!(back, [(false, true, "Reel", true); 2], "{leave}");
        // Moved, as it was written: the sample account, which sends meanwhile, has a signature.
        if leave == "account.useGraph" {
            assert!(s.all_composes().all(|c| c.account == id && c.body == "Frames"), "{:?}", s.all_composes().collect::<Vec<_>>());
        }
    }
}

/// Found in the thirty-third review: a message being signed as its account moved, open again,
/// changed and sent anew, was answered by the first time's answer: the old text, signed, went to
/// the new recipients. Each answer is for what was asked then.
#[test]
fn a_late_signature_is_not_for_the_message_sent_since() {
    let mut s = sample_session("leaving-signed-late");
    s.clock.now = LATER;
    s.oauth_available = vec!["microsoft".into()];
    let id = s.run("account.add", &json!({"email": "riley@hotmail.com", "oauth": "microsoft"})).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::Identity { account: id.clone(), chain: riley().chain, older: Vec::new(), for_reading: false, error: None });
    let k = pgp::read_secret_key(&pgpdata("riley-secret.asc"), "").unwrap();
    s.apply(Event::PgpKeys { account: id.clone(), keys: vec![k.public], imported: Some(k.info.fingerprint), error: None });
    let asked = |s: &mut Session| {
        let request = s.run("compose.send", &json!({})).unwrap()["request"].as_u64();
        let of = |j: &Job| match j {
            Job::Protect { id, .. } | Job::Pgp { work: mailcraft_model::PgpWork::Protect { id, .. }, .. } => Some(*id),
            _ => None,
        };
        assert_eq!(s.take_jobs().iter().find_map(of), request, "named by what was asked");
        request.unwrap()
    };
    let answer = |id: u64, text: &str| {
        let raw = format!("From: riley@hotmail.com\r\nSubject: Reel\r\n\r\n{text}\r\n").into_bytes();
        Event::Protected { account: String::new(), id, raw: Some(mailcraft_model::Private(raw)), error: None }
    };
    for scheme in ["smime", "pgp"] {
        if scheme == "pgp" {
            s.clock.now = super::pgp::PGP_NOW;
        }
        s.run("mail.new", &json!({"account": id})).unwrap();
        s.run("compose.update", &json!({"to": "ana@posteo.example", "subject": "Reel", "body": "For Ana alone"})).unwrap();
        s.run("compose.security", &json!({"sign": true, "scheme": scheme})).unwrap();
        let first = asked(&mut s);
        if scheme == "smime" {
            s.run("account.useGraph", &json!({"account": id})).unwrap();
        } else {
            s.forget_protecting(&id);
        }
        s.run("compose.update", &json!({"to": "bo@x.example", "body": "For Bo"})).unwrap();
        let second = asked(&mut s);
        s.apply(answer(first, "For Ana alone"));
        assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::Send { .. })), "{scheme}: the old text sent");
        assert!(s.compose.as_ref().is_some_and(|c| c.sending), "{scheme}: still being signed");
        s.apply(answer(second, "For Bo"));
        let sent = s.take_jobs().into_iter().find_map(|j| if let Job::Send { raw, recipients, .. } = j { Some((raw, recipients)) } else { None });
        let (raw, to) = sent.unwrap_or_else(|| panic!("{scheme}: not sent"));
        assert!(String::from_utf8_lossy(&raw).contains("For Bo") && to == ["bo@x.example"], "{scheme}");
        let written = s.compose.as_ref().unwrap().id;
        s.apply(Event::Sent { account: id.clone(), id: written });
    }
}
