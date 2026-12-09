//! A draft saved again before the server has a copy of it that's known: kept on this computer
//! (offline, or the server out of reach), or filed and not listed yet.

use super::*;

/// The draft a save handed out: its Message-ID and the copy it replaces.
fn saved(s: &mut Session) -> (String, Option<mailcraft_model::MessageKey>) {
    let saved = s.take_jobs().into_iter().find_map(|j| match j {
        Job::SaveDraft { raw, replaces, .. } | Job::KeepDraft { raw, replaces, .. } => Some((raw, replaces)),
        _ => None,
    });
    let (raw, replaces) = saved.expect("a draft saved");
    (mailcraft_mime::written_message_id(&raw), replaces)
}

/// Found with #327: saved twice while the account was offline (or its server out of reach), a
/// message became two drafts. Each save after the first, kept on this computer as the first was,
/// had a Message-ID of its own and replaced nothing, so this computer kept both, and the next
/// connection filed both in Drafts. Until a copy of it is known on the server, each save is the
/// same draft; once one is listed, the next replaces it, as before.
#[test]
fn a_draft_saved_again_before_the_server_lists_it_stays_one_draft() {
    let (mut s, id) = server_account("draft-offline-twice", json!({"email": "zoe@example.org", "password": "pw"}), &[("Drafts", FolderRole::Drafts)]);
    s.take_jobs();
    s.run("mail.new", &json!({"account": id})).unwrap();
    s.run("compose.update", &json!({"to": "ann@example.org", "subject": "Plans", "body": "One"})).unwrap();
    s.save_draft().unwrap();
    let (first, replaces) = saved(&mut s);
    assert_eq!(replaces, None);
    // Kept on this computer (the account offline): said saved, and Drafts lists nothing.
    s.apply(Event::DraftSaved { account: id.clone(), message_id: first.clone(), error: None });
    s.run("compose.update", &json!({"body": "One two"})).unwrap();
    s.save_draft().unwrap();
    assert_eq!(saved(&mut s), (first.clone(), None), "the same draft, replacing the one kept");
    s.apply(Event::DraftSaved { account: id.clone(), message_id: first.clone(), error: None });
    // Kept as MailCraft closes: the same draft too.
    s.run("compose.update", &json!({"body": "One two three"})).unwrap();
    assert_eq!(s.keep_drafts(), 1);
    assert_eq!(saved(&mut s), (first.clone(), None), "kept as MailCraft closes, the same draft");

    // Online again, the server filed it and Drafts lists it: the next save replaces that copy.
    let raw = format!("From: zoe@example.org\r\nTo: ann@example.org\r\nSubject: Plans\r\nMessage-ID: <{first}>\r\n\r\nOne two three\r\n");
    let key = mailcraft_model::MessageKey { account: id.clone(), folder: "Drafts".into(), validity: 7, uid: 1 };
    let flags = mailcraft_model::Flags { draft: true, ..Default::default() };
    file_in(&mut s, mailcraft_mime::summary_from_full(raw.as_bytes(), key.clone(), flags, 0, NOW), Some(raw.as_bytes()));
    s.run("compose.update", &json!({"body": "One two three four"})).unwrap();
    s.save_draft().unwrap();
    let (next, replaces) = saved(&mut s);
    assert_eq!(replaces, Some(key), "the copy listed");
    assert_ne!(next, first, "a copy of its own, as each save on the server has");
}

/// Found with #327 on Dovecot, a draft saved on its own each time its save was done: saved again
/// before Drafts was listed after a save, it replaced the copy the list still showed (one that
/// save replaced, under the same Message-ID), and the copy that save filed stayed too: two drafts.
/// A draft saved is found by its Message-ID until Drafts is listed after its last save.
#[test]
fn a_draft_saved_again_before_drafts_is_listed_replaces_the_newest_copy() {
    let (mut s, id) = server_account("draft-unlisted", json!({"email": "zoe@example.org", "password": "pw"}), &[("Drafts", FolderRole::Drafts)]);
    s.take_jobs();
    s.run("mail.new", &json!({"account": id})).unwrap();
    s.run("compose.update", &json!({"to": "ann@example.org", "subject": "Plans", "body": "One"})).unwrap();
    s.save_draft().unwrap();
    let (first, _) = saved(&mut s);
    s.apply(Event::DraftSaved { account: id.clone(), message_id: first.clone(), error: None });
    // Saved again before Drafts is listed: the same draft.
    s.run("compose.update", &json!({"body": "One two"})).unwrap();
    s.save_draft().unwrap();
    assert_eq!(saved(&mut s), (first.clone(), None));
    // Drafts listed meanwhile, as it was after the first save: that copy, which this save replaces.
    let raw = format!("From: zoe@example.org\r\nSubject: Plans\r\nMessage-ID: <{first}>\r\n\r\nOne\r\n");
    let key = mailcraft_model::MessageKey { account: id.clone(), folder: "Drafts".into(), validity: 7, uid: 1 };
    let flags = mailcraft_model::Flags { draft: true, ..Default::default() };
    file_in(&mut s, mailcraft_mime::summary_from_full(raw.as_bytes(), key.clone(), flags, 0, NOW), Some(raw.as_bytes()));
    s.apply(Event::DraftSaved { account: id.clone(), message_id: first.clone(), error: None });
    // Saved again at once: not that copy, gone already, but the newest, found by its Message-ID.
    s.run("compose.update", &json!({"body": "One two three"})).unwrap();
    s.save_draft().unwrap();
    assert_eq!(saved(&mut s), (first.clone(), None), "found by its Message-ID, not the copy listed before");
    s.apply(Event::DraftSaved { account: id.clone(), message_id: first, error: None });
    // Listed after it: the copy listed is the newest, and the next save replaces it.
    s.apply(Event::FolderChanged { account: id.clone(), folder: "Drafts".into() });
    s.run("compose.update", &json!({"body": "One two three four"})).unwrap();
    s.save_draft().unwrap();
    assert_eq!(saved(&mut s).1, Some(key));
}
