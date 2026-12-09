//! Issue #405: a Quick Step that forwards each message it's done to, then does the rest.

use super::*;

/// Forwarded to the people it names, its words after the subject, its files along, then moved;
/// marked forwarded. Every message is checked first: one not on this computer yet stops the
/// step before anything goes.
#[test]
fn a_quick_step_forwards_each_message_then_moves_it() {
    let (mut s, id) = server_account(
        "quick-forward",
        json!({"email": "riley@studio.example", "password": "pw"}),
        &[("INBOX", FolderRole::Inbox), ("Archive", FolderRole::Archive)],
    );
    s.take_jobs();
    let key = |uid| mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 9, uid };
    let mail = |uid, subject: &str| mailcraft_model::Summary { key: key(uid), subject: subject.into(), date: NOW - 60, ..Default::default() }.into();
    let st = mailcraft_store::FolderState {
        validity: 9,
        uid_next: 3,
        highest_modseq: 0,
        messages: vec![mail(1, "Invoice 12"), mail(2, "Invoice 13")],
        window: 0,
    };
    let store = s.store.clone().unwrap();
    store.save_folder(&id, "INBOX", &st).unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    s.run(
        "quickStep.create",
        &json!({"name": "To accounts", "forward": {"to": "ap@books.example; Lee <lee@books.example>", "addToSubject": " [paid] "}, "actions": [{"do": "moveToRole", "value": "archive"}]}),
    )
    .unwrap();
    assert_eq!(
        s.prefs.quick_steps[0].forward.as_ref().map(|f| (f.to.as_str(), f.add_to_subject.as_str())),
        Some(("ap@books.example; Lee <lee@books.example>", "[paid]"))
    );
    store
        .write_body(
            &key(1),
            b"From: Ana <ana@vendor.example>\r\nTo: riley@studio.example\r\nSubject: Invoice 12\r\nMessage-ID: <i12@vendor>\r\n\r\nAttached.\r\n",
        )
        .unwrap();
    s.selection = vec![key(1), key(2)];

    // The second isn't here yet: nothing goes, nothing moves.
    let r = s.run("quickStep.1", &json!({}));
    assert!(r.is_err(), "{r:?}");
    assert!(s.take_jobs().iter().all(|j| !matches!(j, Job::Send { .. } | Job::Apply { .. })));

    let invoice = b"From: Ana <ana@vendor.example>\r\nTo: riley@studio.example\r\nSubject: Invoice 13\r\nMessage-ID: <i13@vendor>\r\n\
MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nThe invoice.\r\n\
--b\r\nContent-Type: application/pdf; name=invoice.pdf\r\nContent-Disposition: attachment; filename=invoice.pdf\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0x\r\n--b--\r\n";
    store.write_body(&key(2), invoice).unwrap();
    let r = s.run("quickStep.1", &json!({})).unwrap();
    assert_eq!(r["forwarded"], 2);
    let jobs = s.take_jobs();
    let sent: Vec<(&Vec<String>, String)> = jobs
        .iter()
        .filter_map(|j| match j {
            Job::Send { recipients, raw, .. } => Some((recipients, String::from_utf8_lossy(raw).into_owned())),
            _ => None,
        })
        .collect();
    assert_eq!(sent.len(), 2, "{jobs:?}");
    for ((to, raw), subject) in sent.iter().zip(["Invoice 12", "Invoice 13"]) {
        assert_eq!(*to, &vec!["ap@books.example".to_string(), "lee@books.example".to_string()]);
        assert!(raw.lines().any(|l| l.starts_with("Subject: ") && l.ends_with(&format!("{subject} [paid]"))), "{raw}");
    }
    assert!(sent[1].1.contains("filename=invoice.pdf") || sent[1].1.contains("filename=\"invoice.pdf\""), "its files go along: {}", sent[1].1);
    assert!(sent[0].1.contains("Attached."), "its text goes along: {}", sent[0].1);
    let forwarded = jobs.iter().filter(|j| matches!(j, Job::Apply { op: Op::SetFlag { flag: Flag::Forwarded, on: true, .. }, .. })).count();
    assert_eq!(forwarded, 2, "{jobs:?}");
    let moved = jobs.iter().position(|j| matches!(j, Job::Apply { op: Op::Move { .. }, .. }));
    let last_sent = jobs.iter().rposition(|j| matches!(j, Job::Send { .. }));
    assert!(moved.is_some() && moved > last_sent, "sent, then moved: {jobs:?}");
}

/// Checked as made and edited: someone to forward to, each an address; the words added one
/// short line. Taken away again with `null`, and kept between runs.
#[test]
fn a_quick_steps_forward_is_checked() {
    let mut s = sample_session("quick-forward-checked");
    for bad in [
        json!({"name": "A", "forward": {"to": ""}}),
        json!({"name": "A", "forward": {"to": "not an address"}}),
        json!({"name": "A", "forward": {"to": "a@b.example", "addToSubject": "x".repeat(101)}}),
        json!({"name": "A", "forward": {"to": "a@b.example", "addToSubject": "two\nlines"}}),
        json!({"name": "A", "forward": {"to": vec!["a@b.example"; 21].join("; ")}}),
        json!({"name": "A", "forward": {"addToSubject": "x"}}),
        json!({"name": "A", "forward": {"to": "a@b.example"}, "actions": vec![json!({"do": "flag"}); 10]}),
    ] {
        assert!(s.run("quickStep.create", &bad).is_err(), "{bad}");
    }
    s.run("quickStep.create", &json!({"name": "Pass on", "forward": {"to": "a@b.example"}})).unwrap();
    assert!(s.prefs.quick_steps[0].actions.is_empty(), "a forward alone is a step");
    s.run("quickStep.edit", &json!({"name": "Pass on", "actions": [{"do": "markRead"}]})).unwrap();
    assert!(s.prefs.quick_steps[0].forward.is_some(), "left as it was");
    let back: crate::session::Prefs = serde_json::from_value(serde_json::to_value(&s.prefs).unwrap()).unwrap();
    assert_eq!(back.quick_steps, s.prefs.quick_steps);
    s.run("quickStep.edit", &json!({"name": "Pass on", "forward": null})).unwrap();
    assert_eq!(s.prefs.quick_steps[0].forward, None);
    assert!(s.run("quickStep.edit", &json!({"name": "Pass on", "actions": []})).is_err(), "nothing left to do");
}

/// From the sample mailbox (no server), the forward is filed in Sent at once.
#[test]
fn a_quick_step_forward_from_the_sample_is_in_sent() {
    let mut s = sample_session("quick-forward-sample");
    let sent = s.account("sample").and_then(|a| a.folder(FolderRole::Sent)).map(|f| f.path.clone()).unwrap();
    s.run("quickStep.create", &json!({"name": "To Lee", "forward": {"to": "lee@studio.example", "addToSubject": "(for you)"}})).unwrap();
    let k = key_of(&s, "Sound mix, version 3");
    s.run("list.select", &k).unwrap();
    s.run("quickStep.1", &json!({})).unwrap();
    let there = s.folder_state("sample", &sent).messages.iter().any(|m| m.subject.ends_with("Sound mix, version 3 (for you)"));
    assert!(there, "{:?}", s.folder_state("sample", &sent).messages.iter().map(|m| m.subject.clone()).collect::<Vec<_>>());
    let m = s.folder_state("sample", "INBOX").messages.iter().find(|m| m.subject == "Sound mix, version 3").cloned().unwrap();
    assert!(m.flags.forwarded);
}

/// A message named twice in `keys` is forwarded once, as it's marked and moved once.
#[test]
fn a_message_named_twice_is_forwarded_once() {
    let mut s = sample_session("quick-forward-twice");
    let sent = s.account("sample").and_then(|a| a.folder(FolderRole::Sent)).map(|f| f.path.clone()).unwrap();
    s.run("quickStep.create", &json!({"name": "To Lee", "forward": {"to": "lee@studio.example"}})).unwrap();
    let k = key_of(&s, "Sound mix, version 3")["key"].clone();
    let r = s.run("quickStep.run", &json!({"name": "To Lee", "keys": [k, k]})).unwrap();
    assert_eq!(r["forwarded"], 1);
    let copies = s.folder_state("sample", &sent).messages.iter().filter(|m| m.subject.ends_with("Sound mix, version 3")).count();
    assert_eq!(copies, 1);
}

/// Everything a forwarding step needs is checked before any message goes: not too many at once,
/// the move after there to be done, the forward still fit as saved. One refused on its way comes
/// back in a window, to be fixed and sent again. Agents are asked each time.
#[test]
fn a_forwarding_quick_step_is_checked_before_anything_goes() {
    let (mut s, id) = server_account(
        "quick-forward-ready",
        json!({"email": "riley@studio.example", "password": "pw"}),
        &[("INBOX", FolderRole::Inbox), ("Archive", FolderRole::Archive)],
    );
    s.take_jobs();
    let n = crate::session::quick_steps::FORWARD_MAX + 1;
    let key = |uid| mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 9, uid };
    let messages = (1..=n as u32)
        .map(|uid| mailcraft_model::Summary { key: key(uid), subject: format!("Note {uid}"), date: NOW - 60, ..Default::default() }.into())
        .collect();
    let st = mailcraft_store::FolderState { validity: 9, uid_next: n as u32 + 1, highest_modseq: 0, messages, window: 0 };
    let store = s.store.clone().unwrap();
    store.save_folder(&id, "INBOX", &st).unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    for uid in 1..=n as u32 {
        let raw = format!("From: Ana <ana@vendor.example>\r\nSubject: Note {uid}\r\nMessage-ID: <n{uid}@vendor>\r\n\r\nHi.\r\n");
        store.write_body(&key(uid), raw.as_bytes()).unwrap();
    }
    let none_sent = |s: &mut Session| s.take_jobs().iter().all(|j| !matches!(j, Job::Send { .. } | Job::Apply { .. }));
    s.run("quickStep.create", &json!({"name": "Pass on", "forward": {"to": "ap@books.example"}})).unwrap();
    // Too many at once.
    s.selection = (1..=n as u32).map(key).collect();
    assert!(matches!(s.run("quickStep.1", &json!({})), Err(CmdError::Params(_))));
    assert!(none_sent(&mut s));
    // A move to a folder the account no longer has: refused before anything is forwarded.
    s.run("quickStep.edit", &json!({"name": "Pass on", "actions": [{"do": "moveToRole", "value": "archive"}]})).unwrap();
    let inbox =
        mailcraft_model::Folder { account: id.clone(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
    s.apply(Event::Folders { account: id.clone(), folders: vec![inbox] });
    s.take_jobs();
    s.selection = vec![key(1)];
    assert!(s.run("quickStep.1", &json!({})).is_err());
    assert!(none_sent(&mut s), "nothing forwarded");
    // A forward saved unfit (the settings file, the organisation's): checked again.
    s.prefs.quick_steps[0].actions.clear();
    s.prefs.quick_steps[0].forward = Some(crate::QuickForward { to: "nobody".into(), ..Default::default() });
    assert!(matches!(s.run("quickStep.1", &json!({})), Err(CmdError::Params(_))));
    assert!(none_sent(&mut s));
    // Refused by the server: back in a window of its own.
    s.prefs.quick_steps[0].forward = Some(crate::QuickForward { to: "ap@books.example".into(), ..Default::default() });
    s.run("quickStep.1", &json!({})).unwrap();
    let sent = s.take_jobs().into_iter().find_map(|j| if let Job::Send { id, .. } = j { Some(id) } else { None }).unwrap();
    s.apply(Event::SendFailed { account: id.clone(), id: sent, error: "550 no such user".into() });
    let back = s.all_composes().find(|c| c.id == sent).cloned();
    assert!(back.is_some_and(|c| c.to.contains("ap@books.example") && c.subject.ends_with("Note 1")), "to be fixed and sent again");
    // Agents are asked before a step that forwards, and before one is set to.
    let asks = |s: &Session, id: &str, v: Value| crate::cmd::registry().get(id).and_then(|c| c.asks).is_some_and(|f| f(s, &v));
    assert!(asks(&s, "quickStep.1", json!({})) && asks(&s, "quickStep.run", json!({"name": "pass on"})));
    assert!(asks(&s, "quickStep.create", json!({"name": "B", "forward": {"to": "x@y.example"}})));
    assert!(!asks(&s, "quickStep.create", json!({"name": "B", "actions": [{"do": "flag"}]})));
    s.prefs.quick_steps[0].forward = None;
    assert!(!asks(&s, "quickStep.1", json!({})), "one that only marks and moves isn't");
}
