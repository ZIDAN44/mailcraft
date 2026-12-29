//! What an account moved to Microsoft Graph takes along, and the moves refused as it couldn't.

use serde_json::json;

use super::*;

const NOW: i64 = 1_792_000_000;
const ID: &str = "a1";

/// A Microsoft account over IMAP, on a cache whose files can be made to fail.
fn with_account() -> (Session, Store) {
    with_account_in(Store::failing())
}

fn with_account_in(store: Store) -> (Session, Store) {
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    s.oauth_available = vec!["microsoft".into()];
    let id = s.run("account.add", &json!({"email": "zoe@hotmail.com", "oauth": "microsoft", "name": "Zoe"})).unwrap()["account"].clone();
    assert_eq!(id, ID);
    s.take_jobs();
    (s, store)
}

fn message(n: u32) -> Vec<u8> {
    format!("From: zoe@hotmail.com\r\nSubject: Frames {n}\r\nMessage-ID: <d{n}@hotmail.com>\r\n\r\nFrame {n}.\r\n").into_bytes()
}

/// Two drafts kept here, the second held; and one an earlier version kept, its source in its list.
fn keep_drafts(store: &Store) {
    let replaces = json!({"account": ID, "folder": "Drafts", "validity": 3, "uid": 41});
    let list = json!([
        {"id": 5, "folder": "INBOX.Drafts", "replaces": replaces, "message_id": "d5@hotmail.com", "sha256": "ab", "len": 9},
        {"id": 6, "folder": "INBOX.Drafts", "replaces": null, "message_id": "d6@hotmail.com", "sha256": "cd", "len": 9, "held": true},
    ]);
    store.save_account_doc(ID, KEPT_DRAFTS, &list).unwrap();
    store.kept_draft_add(ID, 5, &message(5)).unwrap();
    store.kept_draft_add(ID, 6, &message(6)).unwrap();
    store.save_account_doc(ID, PENDING_DRAFTS, &json!([{"folder": "INBOX.Drafts", "replaces": replaces, "raw": message(4), "held": true}])).unwrap();
}

fn doc(store: &Store, name: &str) -> Value {
    store.load_account_doc(ID, name).unwrap()
}

/// Found in review: the drafts kept on this computer until they could go to the server went with
/// the old account's files, and mail IMAP wouldn't take is what such an account has.
#[test]
fn the_drafts_kept_here_go_along() {
    let (mut s, store) = with_account();
    keep_drafts(&store);
    store
        .save_account_doc(
            ID,
            EDITED,
            &json!([{"message": "m1@x", "subject": "Reel", "before": "Re: Re"}, {"message": "\0INBOX\u{0}1:9", "subject": "a", "before": "b"}]),
        )
        .unwrap();
    s.run("account.useGraph", &json!({"account": ID})).unwrap();
    assert_eq!(
        doc(&store, KEPT_DRAFTS),
        json!([
            {"id": 5, "folder": "Drafts", "message_id": "d5@hotmail.com", "sha256": "ab", "len": 9},
            {"id": 6, "folder": "Drafts", "message_id": "d6@hotmail.com", "sha256": "cd", "len": 9, "held": true},
        ]),
        "the server's copies left alone, the one held still held"
    );
    assert_eq!((store.kept_draft_raw(ID, 5).unwrap(), store.kept_draft_raw(ID, 6).unwrap()), (Some(message(5)), Some(message(6))));
    assert_eq!(doc(&store, PENDING_DRAFTS), json!([{"folder": "Drafts", "raw": message(4), "held": true}]));
    assert_eq!(doc(&store, EDITED), json!([{"message": "m1@x", "subject": "Reel", "before": "Re: Re"}]), "by Message-ID, not by number");
}

/// A list set aside as damaged goes along as it is, with the sources no list names; one moved
/// already isn't read again.
#[test]
fn drafts_whose_list_is_damaged_go_along_too() {
    let (mut s, store) = with_account();
    keep_drafts(&store);
    store.save_account_doc_bytes(ID, KEPT_DRAFTS, b"[{").unwrap();
    store.save_account_doc(ID, PENDING_MOVED, &json!({"sha256": "ef", "len": 2})).unwrap();
    s.run("account.useGraph", &json!({"account": ID})).unwrap();
    assert_eq!(store.load_account_doc_bytes(ID, SET_ASIDE).unwrap().as_deref(), Some(&b"[{"[..]));
    let mut ids = store.kept_draft_ids(ID);
    ids.sort_unstable();
    assert_eq!(ids, [5, 6]);
    assert!(store.load_account_doc_bytes(ID, PENDING_DRAFTS).unwrap().is_none());
}

/// Found in the thirty-second review: one draft that couldn't be written took the others with
/// it: no list was, and the worker takes out the sources no list names. Each goes along on its
/// own, and how many didn't is said.
#[test]
fn one_draft_that_cannot_be_kept_loses_no_other() {
    let moved = |damaged: bool, unwritten: &str| {
        let (mut s, store) = with_account();
        keep_drafts(&store);
        store.save_account_doc_bytes(ID, OLD_SET_ASIDE, b"[{").unwrap();
        if damaged {
            store.save_account_doc(ID, KEPT_DRAFTS, &json!([])).unwrap();
            store.save_account_doc_bytes(ID, SET_ASIDE, b"[{").unwrap();
        }
        store.fail(None, Some(unwritten));
        s.run("account.useGraph", &json!({"account": ID})).unwrap();
        store.fail(None, None);
        let ids = |name: &str| -> Vec<Value> { store.load_account_doc::<Vec<Value>>(ID, name).unwrap().iter().map(|d| d["id"].clone()).collect() };
        let there =
            (ids(KEPT_DRAFTS), ids(PENDING_DRAFTS).len(), [SET_ASIDE, OLD_SET_ASIDE].map(|n| store.load_account_doc_bytes(ID, n).unwrap().is_some()));
        let said: Vec<String> = s.notices.iter().filter(|n| n.text.contains("couldn't be kept")).map(|n| n.text.clone()).collect();
        (there, said.first().and_then(|n| n.split(' ').next()).map(str::to_string))
    };
    let lost = |n: &str| Some(n.to_string());
    let (one, two) = (vec![json!(6)], vec![json!(5), json!(6)]);
    assert_eq!(moved(false, "/nothing"), ((two.clone(), 1, [false, true]), None));
    assert_eq!(moved(false, "/5.eml"), ((one, 1, [false, true]), lost("1")));
    assert_eq!(moved(false, "drafts-kept.json"), ((vec![], 1, [false, true]), lost("2")));
    assert_eq!(moved(false, "drafts-pending.json"), ((two.clone(), 0, [false, true]), lost("1")));
    assert_eq!(moved(false, "drafts-pending.json.bad"), ((two, 1, [false, false]), lost("1")));
    assert_eq!(moved(true, "drafts-kept.json.bad"), ((vec![], 1, [false, true]), lost("2")), "the sources no list names");
}

/// Found in the thirty-second review: a list larger than the worker reads was read whole. It
/// refuses the move.
#[test]
fn a_list_too_large_refuses_the_move() {
    for name in [KEPT_DRAFTS, PENDING_MOVED, SET_ASIDE] {
        let (mut s, store) = with_account();
        keep_drafts(&store);
        let spaces = usize::try_from(KEPT_MAX).unwrap();
        store.save_account_doc_bytes(ID, name, &[&vec![b' '; spaces][..], b"[]"].concat()).unwrap();
        let e = s.run("account.useGraph", &json!({"account": ID})).unwrap_err().to_string();
        assert!(e.contains("couldn't be read") && e.contains("more than"), "{name}: {e}");
        assert_eq!(store.kept_draft_ids(ID).len(), 2, "{name}");
    }
}

/// What can't be read would be lost: the account stays as it is, everything of it with it.
#[test]
fn what_cannot_be_read_refuses_the_move() {
    let (mut s, store) = with_account();
    keep_drafts(&store);
    let item = OutboxItem {
        id: 7,
        from: "zoe@hotmail.com".into(),
        recipients: vec!["bo@x.example".into()],
        sent_folder: Some("INBOX.Sent".into()),
        ..Default::default()
    };
    store.outbox_add(ID, &item, &message(7)).unwrap();
    s.refresh_outbox();
    let config = s.account(ID).unwrap().config.clone();
    for unread in [KEPT_DRAFTS, PENDING_DRAFTS, PENDING_MOVED, SET_ASIDE, "6.eml", "7.eml", "7.json", EDITED, SMIME_DOC, PGP_DOC] {
        store.fail(Some(unread), None);
        let e = s.run("account.useGraph", &json!({"account": ID})).unwrap_err().to_string();
        store.fail(None, None);
        assert!(e.contains("couldn't be read") && s.account(ID).unwrap().config == config, "{unread}: {e}");
        assert!(s.take_jobs().is_empty(), "{unread}");
        assert_eq!((store.kept_draft_ids(ID).len(), store.outbox(ID).len()), (2, 1), "{unread}");
    }
    s.pim_unread.insert(ID.into());
    s.run("account.useGraph", &json!({"account": ID})).unwrap_err();
    s.pim_unread.clear();
    s.run("account.useGraph", &json!({"account": ID})).unwrap();
    assert_eq!(store.outbox_raw(ID, 7), Some(message(7)));
    assert_eq!(store.outbox(ID)[0].sent_folder, None, "Graph's own, whatever it's named");
}

/// A message closed as its draft was on its way to the IMAP server is saved again through Graph,
/// as the same draft, replacing nothing by the old server's number; and one open stays that draft.
#[test]
fn a_message_closed_as_it_was_saved_is_saved_again() {
    let (mut s, _store) = with_account();
    let draft = |s: &mut Session, body: &str| {
        s.run("mail.new", &json!({"account": ID})).unwrap();
        s.compose.as_mut().unwrap().body = body.into();
        s.save_draft().unwrap();
        s.compose.as_ref().unwrap().draft_id.clone()
    };
    let closed = draft(&mut s, "Storyboard");
    s.run("compose.close", &json!({})).unwrap();
    let open = draft(&mut s, "Frames");
    s.take_jobs();
    assert_eq!(s.saving.len(), 1);
    s.run("account.useGraph", &json!({"account": ID})).unwrap();
    let jobs = s.take_jobs();
    assert!(matches!(&jobs[..], [Job::Categories { .. }, Job::StartOver { .. }, ..]), "{jobs:?}");
    let saved: Vec<_> = jobs
        .iter()
        .filter_map(|j| if let Job::SaveDraft { account, raw, replaces, .. } = j { Some((account, raw, replaces)) } else { None })
        .collect();
    let [(account, raw, None)] = saved[..] else { panic!("{jobs:?}") };
    assert_eq!((account.as_str(), mime::written_message_id(raw)), (ID, closed.trim_matches(['<', '>']).to_string()));
    assert!(String::from_utf8_lossy(raw).contains("Storyboard"));
    let c = s.compose.as_ref().unwrap();
    assert_eq!((c.account.as_str(), c.body.trim(), &c.draft_id), (ID, "Frames", &open));
    s.apply(Event::DraftSaved { account: ID.into(), message_id: closed, error: None });
    assert!(s.saving.is_empty());
}

/// Found in the thirty-second review: a message closed while it was being sent was shown nowhere
/// once its account moved or was removed, and lost. Not sent, it's open again, from an account
/// that sends: the same draft, with none of the old server's copies.
#[test]
fn a_message_closed_as_it_was_sent_comes_back() {
    for leave in ["account.useGraph", "account.remove"] {
        let (mut s, _store) = with_account();
        let other = s.run("account.add", &json!({"email": "bo@x.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
        s.run("mail.new", &json!({"account": ID})).unwrap();
        s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Reel", "body": "Frames"})).unwrap();
        s.run("compose.send", &json!({})).unwrap();
        let id = s.compose.as_ref().unwrap().id;
        s.run("compose.close", &json!({})).unwrap();
        assert!(s.all_composes().next().is_none() && s.sent_away.len() == 1, "{leave}");
        s.sent_away[0].draft_id = "reel@hotmail.com".into();
        s.sent_away[0].draft = Some(MessageKey { account: ID.into(), folder: "Drafts".into(), validity: 3, uid: 41 });
        s.sent_away[0].from = "zoe@studio.example".into();
        s.run(leave, &json!({"account": ID})).unwrap();
        s.apply(Event::SendFailed { account: ID.into(), id, error: "stopped".into() });
        let back = s.all_composes().next().unwrap_or_else(|| panic!("{leave}: open again"));
        assert_eq!((back.id, back.sending, back.subject.as_str(), back.body.trim()), (id, false, "Reel", "Frames"), "{leave}");
        assert_eq!(back.account, if leave == "account.remove" { other } else { ID.into() }, "{leave}");
        if leave == "account.useGraph" {
            assert_eq!((back.from.as_str(), back.draft_id.as_str()), ("zoe@studio.example", "reel@hotmail.com"));
        }
        assert!(back.error.is_some() && back.draft.is_none() && s.sent_away.is_empty(), "{leave}");
    }
}

/// Found in the thirty-third review: a message open as it was being sent looked unsent once its
/// account moved, and could be sent again; the first one's answer then closed it with what was
/// changed in it. It's still being sent, till that's answered.
#[test]
fn a_message_open_as_it_is_sent_is_still_being_sent() {
    for went in [true, false] {
        let (mut s, _store) = with_account();
        s.run("mail.new", &json!({"account": ID})).unwrap();
        s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Reel", "body": "Frames"})).unwrap();
        s.run("compose.send", &json!({})).unwrap();
        let id = s.compose.as_ref().unwrap().id;
        s.run("account.useGraph", &json!({"account": ID})).unwrap();
        assert!(s.compose.as_ref().is_some_and(|c| c.sending));
        s.run("compose.send", &json!({})).unwrap_err();
        s.run("compose.update", &json!({"body": "Other frames"})).unwrap_err();
        let account = ID.to_string();
        s.apply(if went { Event::Sent { account, id } } else { Event::SendFailed { account, id, error: "stopped".into() } });
        let open = s.compose.as_ref().map(|c| (c.sending, c.account.as_str(), c.body.trim()));
        assert_eq!(open, (!went).then_some((false, ID, "Frames")));
    }
}

/// Found in the thirty-fourth review: the same of an account removed. It's still being sent, and
/// comes back, from an account that can send, if it didn't go.
#[test]
fn a_message_open_as_it_is_sent_is_still_being_sent_once_its_account_is_removed() {
    for went in [true, false] {
        let (mut s, _store) = with_account();
        let other = s.run("account.add", &json!({"email": "bo@x.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
        s.run("mail.new", &json!({"account": ID})).unwrap();
        s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Reel", "body": "Frames"})).unwrap();
        s.run("compose.send", &json!({})).unwrap();
        let id = s.compose.as_ref().unwrap().id;
        s.run("account.remove", &json!({"account": ID})).unwrap();
        assert!(s.compose.as_ref().is_some_and(|c| c.sending));
        s.run("compose.send", &json!({})).unwrap_err();
        let account = ID.to_string();
        s.apply(if went { Event::Sent { account, id } } else { Event::SendFailed { account, id, error: "stopped".into() } });
        let open = s.compose.as_ref().map(|c| (c.sending, c.account.as_str(), c.body.trim()));
        assert_eq!(open, (!went).then_some((false, other.as_str(), "Frames")));
    }
}

/// Found in the thirty-fourth review: a message of the Outbox sent as its account moved was put
/// back there by the move, to be sent again.
#[test]
fn a_message_sent_as_its_account_moves_leaves_the_outbox() {
    let (mut s, store) = with_account();
    for id in [7, 8] {
        store.outbox_add(ID, &OutboxItem { id, ..Default::default() }, b"Subject: kept\r\n\r\n").unwrap();
    }
    s.run("account.useGraph", &json!({"account": ID})).unwrap();
    assert_eq!(store.outbox(ID).len(), 2);
    s.apply(Event::Sent { account: ID.into(), id: 7 });
    assert_eq!(store.outbox(ID).iter().map(|i| i.id).collect::<Vec<_>>(), [8]);
    assert_eq!(s.outbox.iter().map(|(_, i)| i.id).collect::<Vec<_>>(), [8], "nor is it shown");
}

/// A draft still to be handed over as the account moves is kept for it as it is after: the old
/// server's number would be another message's. Another account's is left as it was.
#[test]
fn a_draft_still_to_be_saved_replaces_nothing_of_the_old_server() {
    let (mut s, _store) = with_account();
    let other = s.run("account.add", &json!({"email": "bo@x.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let config = s.account(ID).unwrap().config.clone();
    s.take_jobs();
    let replaces = || Some(MessageKey { account: ID.into(), folder: "Drafts".into(), validity: 3, uid: 41 });
    let (folder, raw) = (String::from("Drafts"), message(1));
    let private = || mailcraft_model::Private(message(1));
    let pgp = mailcraft_model::PgpWork::SealDraft { raw: private(), folder: folder.clone(), replaces: replaces(), keep: true };
    s.jobs = vec![
        Job::SaveDraft { account: ID.into(), raw: raw.clone(), folder: folder.clone(), replaces: replaces() },
        Job::KeepDraft { account: ID.into(), raw: raw.clone(), folder: folder.clone(), replaces: replaces() },
        Job::SealDraft { account: config.clone(), raw: private(), folder: folder.clone(), replaces: replaces(), keep: true },
        Job::Pgp { account: config, work: pgp },
        Job::KeepDraft { account: other, raw, folder, replaces: replaces() },
    ];
    s.run("account.useGraph", &json!({"account": ID})).unwrap();
    // Graph is told the categories first.
    let left: Vec<bool> = s.take_jobs().iter().skip(1).take(5).map(|j| format!("{j:?}").contains("uid: 41")).collect();
    assert_eq!(left, [false, false, false, false, true]);
}

/// Found in review: an account kept online only wrote its mail to the disk once moved, and one
/// that looks for mail when asked, or at its own times, looked at everyone's.
#[test]
fn its_settings_go_along() {
    let (mut s, store) = with_account_in(Store::memory());
    let c = &mut s.account_mut(ID).unwrap().config;
    (c.online_only, c.check_every, c.check_by_hand, c.shared_mailboxes) = (true, Some(45), true, vec!["sales@contoso.example".into()]);
    c.details.insert("phone".into(), "555 0100".into());
    let before = c.clone();
    store.set_online_only(ID, true).unwrap();
    keep_drafts(&store);
    s.run("account.useGraph", &json!({"account": ID})).unwrap();
    let c = &s.account(ID).unwrap().config;
    assert_eq!((c.online_only, c.check_every, c.check_by_hand), (true, Some(45), true));
    assert_eq!((&c.details, &c.shared_mailboxes), (&before.details, &before.shared_mailboxes));
    assert!(c.imap.host.is_empty() && c.smtp.host.is_empty() && c.username == c.email);
    assert!(store.is_online_only(ID), "before anything was written back");
    assert_eq!(store.kept_draft_ids(ID).len(), 2);
    let on_disk = |s: &Store| s.snapshot(|p| p.starts_with("a1/")).into_iter().map(|(p, _)| p).collect::<Vec<_>>();
    assert!(on_disk(&store).is_empty(), "{:?}", on_disk(&store));
    store.set_online_only(ID, false).unwrap();
    assert!(!on_disk(&store).is_empty(), "held in memory until then");
}
