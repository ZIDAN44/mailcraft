//! Engine tests: a Quick Step's forward (issue #405) refused on its way after others went. The
//! sample account encrypts everything it sends, and has no certificate for the tracker, so its
//! message's forward is refused as it's sent, after a server account's went.

use super::*;

/// The rest of the step is done to those that went, and the answer says how many: run again on
/// what's left, it forwards only the others.
#[test]
fn a_forward_refused_after_others_went_finishes_the_step_for_those() {
    let mut s = with_certificate("quick-forward-refused");
    s.run("security.defaults", &json!({"encrypt": true})).unwrap();
    let id = s.run("account.add", &json!({"email": "kim@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let inbox =
        mailcraft_model::Folder { account: id.clone(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
    s.apply(Event::Folders { account: id.clone(), folders: vec![inbox] });
    let theirs = mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 9, uid: 1 };
    let summary = |key: &mailcraft_model::MessageKey, subject: &str| mailcraft_model::Summary {
        key: key.clone(),
        subject: subject.into(),
        date: s.clock.now - 60,
        ..Default::default()
    };
    let st = mailcraft_store::FolderState {
        validity: 9,
        uid_next: 2,
        highest_modseq: 0,
        messages: vec![summary(&theirs, "Invoice 12").into()],
        window: 0,
    };
    let store = s.store.clone().unwrap();
    store.save_folder(&id, "INBOX", &st).unwrap();
    store.write_body(&theirs, b"From: Ana <ana@vendor.example>\r\nSubject: Invoice 12\r\nMessage-ID: <i12@vendor>\r\n\r\nPaid.\r\n").unwrap();
    let ours = open_raw(&mut s, 9341, b"From: Ana <ana@vendor.example>\r\nSubject: Invoice 13\r\nMessage-ID: <i13@vendor>\r\n\r\nDue.\r\n");
    s.take_jobs();
    s.run("quickStep.create", &json!({"name": "To the tracker", "forward": {"to": "jobs@tracker.example"}, "actions": [{"do": "flag"}]})).unwrap();
    // Both accounts' Inboxes shown together, both selected.
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    s.run("folder.unified", &json!({"role": "inbox"})).unwrap();
    s.selection = vec![theirs.clone(), ours.clone()];

    let e = s.run("quickStep.1", &json!({})).unwrap_err().to_string();
    assert!(e.contains("1 of 2 forwarded") && e.contains("jobs@tracker.example"), "says how many went, and why the next didn't: {e}");
    let jobs = s.take_jobs();
    let sent: Vec<&str> = jobs.iter().filter_map(|j| if let Job::Send { account, .. } = j { Some(account.as_str()) } else { None }).collect();
    assert_eq!(sent, [id.as_str()], "the first went: {jobs:?}");
    let flagged = |key: &mailcraft_model::MessageKey| s.summary(key).is_some_and(|m| m.flags.flagged);
    assert!(flagged(&theirs) && !flagged(&ours), "the rest of the step done to the one that went alone");
    assert_eq!(s.selection, [theirs], "it stays selected");
}
