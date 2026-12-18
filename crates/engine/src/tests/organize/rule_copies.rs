//! Engine tests: rules that copy mail, and rules for every message (issue #494).

use mailcraft_model::{Flags, Folder, MessageKey, Summary, SyncStatus};

use super::*;

const FIRST: &[u8] =
    b"From: Ana <ana@x.example>\r\nTo: zoe@example.org\r\nSubject: First\r\nMessage-ID: <1@x.example>\r\nDate: Mon, 2 Nov 2026 10:00:00 +0000\r\n\r\nOne.\r\n";
const SECOND: &[u8] = b"From: Ben <ben@y.example>\r\nTo: zoe@example.org\r\nSubject: Second\r\nDate: Tue, 3 Nov 2026 10:00:00 +0000\r\n\r\nTwo.\r\n";

/// Two accounts on servers. The first's Inbox holds one message that's downloaded, with a
/// Message-ID, and one only listed, without.
fn two_servers(name: &str) -> (Session, String, String, [MessageKey; 2]) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let mut add = |email: &str| {
        let id = s.run("account.add", &json!({"email": email, "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
        let folder =
            |path: &str, role| Folder { account: id.clone(), path: path.into(), delimiter: Some('/'), role, selectable: true, ..Default::default() };
        let folders = vec![
            folder("INBOX", FolderRole::Inbox),
            folder("Kept", FolderRole::default()),
            folder("Other", FolderRole::default()),
            folder("Trash", FolderRole::Trash),
        ];
        s.apply(Event::Folders { account: id.clone(), folders });
        id
    };
    let (a, b) = (add("zoe@example.org"), add("ann@example.net"));
    let key = |uid| MessageKey { account: a.clone(), folder: "INBOX".into(), validity: 9, uid };
    let first: Summary = mailcraft_mime::summary_from_full(FIRST, key(1), Flags::default(), 0, NOW);
    let second: Summary = mailcraft_mime::summary_from_header(SECOND, key(2), Flags::default(), 0, NOW);
    let st = mailcraft_store::FolderState { validity: 9, uid_next: 3, highest_modseq: 0, messages: vec![second.into(), first.into()], window: 0 };
    let store = s.store.clone().unwrap();
    store.save_folder(&a, "INBOX", &st).unwrap();
    store.write_body(&key(1), FIRST).unwrap();
    s.apply(Event::FolderChanged { account: a.clone(), folder: "INBOX".into() });
    s.run("folder.open", &json!({"account": a, "folder": "INBOX"})).unwrap();
    s.take_jobs();
    let keys = [key(1), key(2)];
    (s, a, b, keys)
}

/// The copies asked for: where to, of which messages, and whether as a move.
fn copies(jobs: &[Job]) -> Vec<(String, String, Vec<u32>, bool)> {
    let one = |j: &Job| match j {
        Job::FileCopies { account, folder, mail, moved, .. } => {
            Some((account.clone(), folder.clone(), mail.iter().map(|(k, _)| k.uid).collect(), *moved))
        }
        _ => None,
    };
    jobs.iter().filter_map(one).collect()
}

/// The messages moved in their own account: which, and where to.
fn moves(jobs: &[Job]) -> Vec<(Vec<u32>, String)> {
    let one = |j: &Job| match j {
        Job::Apply { op: Op::Move { keys, to }, .. } => Some((keys.iter().map(|k| k.uid).collect(), to.clone())),
        _ => None,
    };
    jobs.iter().filter_map(one).collect()
}

/// Every message is copied into a folder of its own account and of another, as it's marked by
/// the rules; the one not downloaded yet once it is. Each stays where it was, and nothing is
/// said of it while all goes well.
#[test]
fn a_rule_copies_every_message() {
    let (mut s, a, b, [first, second]) = two_servers("rule-copies");
    let rule = json!({
        "name": "Keep", "account": a, "conditions": [{"if": "every"}],
        "actions": [{"do": "copyTo", "value": {"folder": "Kept"}}, {"do": "copyTo", "value": {"account": b, "folder": "Kept"}}, {"do": "flag"}],
    });
    s.run("rules.set", &json!({"rules": [rule]})).unwrap();
    assert_eq!(s.run("rules.run", &json!({"inbox": true})).unwrap()["matched"], 2);
    let jobs = s.take_jobs();
    let mut went = copies(&jobs);
    went.sort();
    let mut wanted = vec![(a.clone(), "Kept".to_string(), vec![1], false), (b.clone(), "Kept".to_string(), vec![1], false)];
    wanted.sort();
    assert_eq!(went, wanted, "{jobs:?}");
    assert!(jobs.iter().any(|j| matches!(j, Job::FileCopies { mail, .. } if mail[0].1.flagged)), "with what the rules marked: {jobs:?}");
    assert!(jobs.iter().any(|j| matches!(j, Job::FetchBody { key } if *key == second)));
    s.apply(Event::Body { key: second.clone(), raw: SECOND.to_vec() });
    assert_eq!(copies(&s.take_jobs()).len(), 2, "the other, once it's here");
    for (account, key) in [(&a, &first), (&b, &first), (&a, &second), (&b, &second)] {
        s.apply(Event::CopiesFiled { account: account.clone(), folder: "Kept".into(), done: vec![key.clone()], failed: vec![], moved: false });
    }
    assert!(moves(&s.take_jobs()).is_empty());
    assert_eq!(s.list.len(), 2, "both stay");
    let said: Vec<&str> = s.notices.iter().map(|n| n.text.as_str()).filter(|t| t.contains("cop")).collect();
    assert!(said.is_empty(), "{said:?}");
}

/// The accounts are connected.
fn online(s: &mut Session, accounts: &[&String]) {
    for a in accounts {
        s.apply(Event::Status { account: a.to_string(), status: SyncStatus::Online { at: NOW } });
    }
}

/// Copy `from` ana@ to a folder of each account, then do `away` with it.
fn keep_both(b: &str, away: &Value) -> Value {
    let copy = |v: Value| json!({"do": "copyTo", "value": v});
    json!({"rules": [{
        "name": "Keep", "conditions": [{"if": "from", "value": "ana@"}],
        "actions": [away, copy(json!({"folder": "Kept"})), copy(json!({"account": b, "folder": "Kept"}))],
    }]})
}

/// Copied and moved: the move waits until every copy is there (moved first, there was nothing
/// left to copy from), and isn't made when one couldn't be: a message copied to another mailbox
/// and deleted here would be in neither.
#[test]
fn a_rules_move_waits_for_its_copies() {
    for (to_other, refused) in [(false, false), (true, false), (false, true), (true, true)] {
        let (mut s, a, b, [first, _]) = two_servers(&format!("rule-copies-move-{to_other}-{refused}"));
        online(&mut s, &[&a, &b]);
        let away = if to_other { json!({"do": "moveToAccount", "value": {"account": b, "folder": "Other"}}) } else { json!({"do": "delete"}) };
        s.run("rules.set", &keep_both(&b, &away)).unwrap();
        s.take_jobs();
        s.run("rules.run", &json!({"inbox": true})).unwrap();
        let jobs = s.take_jobs();
        assert_eq!((copies(&jobs).len(), moves(&jobs).len()), (2, 0), "{jobs:?}");
        s.apply(Event::CopiesFiled { account: a.clone(), folder: "Kept".into(), done: vec![first.clone()], failed: vec![], moved: false });
        let jobs = s.take_jobs();
        assert!(moves(&jobs).is_empty() && copies(&jobs).is_empty(), "one copy on its way still: {jobs:?}");
        let failed = if refused { vec![(first.clone(), "the mailbox is full".to_string())] } else { vec![] };
        let done = if refused { vec![] } else { vec![first.clone()] };
        s.apply(Event::CopiesFiled { account: b.clone(), folder: "Kept".into(), done, failed, moved: false });
        let jobs = s.take_jobs();
        if refused {
            assert!(moves(&jobs).is_empty() && copies(&jobs).is_empty(), "it stays: {jobs:?}");
            assert!(s.notices.iter().any(|n| n.text.contains("couldn't be copied to Kept: the mailbox is full")), "{:?}", s.notices);
            online(&mut s, &[&b]);
            assert_eq!(copies(&s.take_jobs()), [], "nor asked for again at each sync");
        } else if to_other {
            assert_eq!(copies(&jobs), [(b.clone(), "Other".to_string(), vec![1], true)], "{jobs:?}");
        } else {
            assert_eq!(moves(&jobs), [(vec![1], "Trash".to_string())], "{jobs:?}");
        }
        assert!(s.rule_copies.is_empty());
    }
}

/// The other account not connected, or MailCraft closed, before the copies are made: they're made
/// once it's connected, and the message moved only then (rules look at mail once, as it arrives).
#[test]
fn a_rules_copies_wait_for_their_account() {
    for closed in [false, true] {
        let name = format!("rule-copies-wait-{closed}");
        let (mut s, a, b, [first, _]) = two_servers(&name);
        online(&mut s, &[&a]);
        s.run("rules.set", &keep_both(&b, &json!({"do": "delete"}))).unwrap();
        s.run("rules.run", &json!({"inbox": true})).unwrap();
        s.take_jobs();
        s.apply(Event::CopiesFiled { account: a.clone(), folder: "Kept".into(), done: vec![first.clone()], failed: vec![], moved: false });
        if closed {
            let store = s.store.clone().unwrap();
            // (As the network layer keeps them when it lists them.)
            for id in [&a, &b] {
                store.save_folders(id, &s.account(id).unwrap().folders).unwrap();
            }
            drop(s);
            s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW + 86_400, 0));
        } else {
            let failed = vec![(first.clone(), "no answer".to_string())];
            s.apply(Event::CopiesFiled { account: b.clone(), folder: "Kept".into(), done: vec![], failed, moved: false });
            assert!(!s.notices.iter().any(|n| n.text.contains("couldn't be copied")), "it waits: {:?}", s.notices);
        }
        let jobs = s.take_jobs();
        assert!(copies(&jobs).is_empty() && moves(&jobs).is_empty(), "{jobs:?}");
        online(&mut s, &[&a, &b]);
        let jobs = s.take_jobs();
        assert_eq!(
            (copies(&jobs), moves(&jobs)),
            (vec![(b.clone(), "Kept".to_string(), vec![1], false)], vec![]),
            "the one not made alone: {jobs:?}"
        );
        online(&mut s, &[&b]);
        assert_eq!(copies(&s.take_jobs()), [], "once");
        s.apply(Event::CopiesFiled { account: b.clone(), folder: "Kept".into(), done: vec![first.clone()], failed: vec![], moved: false });
        assert_eq!(moves(&s.take_jobs()), [(vec![1], "Trash".to_string())]);
    }
}

/// A folder a rule copies into is gone: said, and the message isn't deleted without its copy.
#[test]
fn a_rule_copying_into_a_folder_gone_moves_nothing() {
    let (mut s, a, b, _) = two_servers("rule-copies-gone");
    online(&mut s, &[&a, &b]);
    let rule = json!({"name": "Keep", "conditions": [{"if": "every"}], "actions": [{"do": "delete"}, {"do": "copyTo", "value": {"account": b, "folder": "Once"}}]});
    s.run("rules.set", &json!({"rules": [rule]})).unwrap();
    s.run("rules.run", &json!({"inbox": true})).unwrap();
    let jobs = s.take_jobs();
    assert!(copies(&jobs).is_empty() && moves(&jobs).is_empty(), "{jobs:?}");
    assert_eq!(s.notices.iter().filter(|n| n.text.contains("into Once: the folder is gone")).count(), 1, "{:?}", s.notices);
}

/// What another computer's MailCraft copied already, by the same rules, isn't copied again: two
/// rules copying into each other's Inbox went round between the two for ever. Where the rules
/// move that account's mail on is looked in too. The move after it is made.
#[test]
fn a_copy_made_by_another_computer_is_enough() {
    for place in ["INBOX", "Other"] {
        let (mut s, a, b, _) = two_servers(&format!("rule-copies-there-{place}"));
        online(&mut s, &[&a, &b]);
        let key = MessageKey { account: b.clone(), folder: place.into(), validity: 4, uid: 5 };
        let m = mailcraft_mime::summary_from_full(FIRST, key, Flags::default(), 0, NOW);
        let st = mailcraft_store::FolderState { validity: 4, uid_next: 6, highest_modseq: 0, messages: vec![m.into()], window: 0 };
        s.store.clone().unwrap().save_folder(&b, place, &st).unwrap();
        s.apply(Event::FolderChanged { account: b.clone(), folder: place.into() });
        let rules = json!([
            {"name": "To Ann", "account": a, "conditions": [{"if": "from", "value": "ana@"}],
             "actions": [{"do": "copyTo", "value": {"account": b, "folder": "INBOX"}}, {"do": "delete"}]},
            {"name": "On", "account": b, "conditions": [{"if": "subject", "value": "nothing"}], "actions": [{"do": "moveTo", "value": "Other"}]},
        ]);
        s.run("rules.set", &json!({"rules": rules})).unwrap();
        s.take_jobs();
        s.run("rules.run", &json!({"inbox": true})).unwrap();
        let jobs = s.take_jobs();
        assert_eq!((copies(&jobs), moves(&jobs)), (vec![], vec![(vec![1], "Trash".to_string())]), "{place}: {jobs:?}");
    }
}

/// No copy into the folder a message is in, and none into an Inbox of one that couldn't be told
/// from mail arriving there (no Message-ID): two rules copying into each other's Inbox would copy
/// it for ever. One with a Message-ID is told by it, and no rule runs on its copy.
#[test]
fn rules_copying_into_inboxes_dont_go_round() {
    let (mut s, a, b, [first, second]) = two_servers("rule-copies-round");
    let into = |account: &str| json!({"name": account, "conditions": [{"if": "every"}], "actions": [{"do": "copyTo", "value": {"account": account, "folder": "INBOX"}}]});
    s.run("rules.set", &json!({"rules": [into(&a), into(&b)]})).unwrap();
    s.store.clone().unwrap().write_body(&second, SECOND).unwrap();
    s.run("rules.run", &json!({"inbox": true})).unwrap();
    assert_eq!(copies(&s.take_jobs()), [(b.clone(), "INBOX".to_string(), vec![1], false)]);
    s.apply(Event::CopiesFiled { account: b.clone(), folder: "INBOX".into(), done: vec![first], failed: vec![], moved: false });
    // Its copy comes with the sync: not mail that arrived.
    let store = s.store.clone().unwrap();
    let st = |uids: &[u32]| {
        let key = |uid| MessageKey { account: b.clone(), folder: "INBOX".into(), validity: 4, uid };
        let messages = uids.iter().map(|u| mailcraft_mime::summary_from_full(FIRST, key(*u), Flags::default(), 0, NOW).into()).collect();
        mailcraft_store::FolderState { validity: 4, uid_next: 9, highest_modseq: 0, messages, window: 0 }
    };
    store.save_folder(&b, "INBOX", &st(&[])).unwrap();
    s.apply(Event::FolderChanged { account: b.clone(), folder: "INBOX".into() });
    s.take_jobs();
    store.save_folder(&b, "INBOX", &st(&[5])).unwrap();
    s.apply(Event::FolderChanged { account: b.clone(), folder: "INBOX".into() });
    assert_eq!(copies(&s.take_jobs()), []);
}

/// A folder renamed is followed by the rules that copy into it; a Quick Step copies nothing.
#[test]
fn copy_rules_follow_their_folder() {
    let (mut s, a, b, _) = two_servers("rule-copies-renamed");
    let copy = |account: Option<&str>| json!({"do": "copyTo", "value": {"account": account, "folder": "Kept"}});
    let rule =
        |account: Option<&str>, action: Value| json!({"name": "Keep", "account": account, "conditions": [{"if": "every"}], "actions": [action]});
    s.run(
        "rules.set",
        &json!({"rules": [rule(Some(&a), copy(None)), rule(None, copy(Some(&a))), rule(Some(&a), copy(Some(&b))), rule(None, copy(None))]}),
    )
    .unwrap();
    s.run("folder.rename", &json!({"account": a, "folder": "Kept", "name": "Studio"})).unwrap();
    let to: Vec<String> = s
        .rules
        .iter()
        .flat_map(|r| &r.actions)
        .map(|x| match x {
            mailcraft_model::organize::RuleAction::CopyTo { folder, .. } => folder.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    // (The last is for every account, and the other still has a Kept.)
    assert_eq!(to, ["Studio", "Studio", "Kept", "Kept"]);
    assert!(s.run("quickStep.create", &json!({"name": "Copy", "actions": [copy(None)]})).is_err());
}
