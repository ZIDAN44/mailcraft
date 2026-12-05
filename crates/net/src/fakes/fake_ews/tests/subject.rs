//! A message's subject changed on Exchange (issue #392): in place, as Outlook changes it, the
//! message keeping its key; 255 characters at most, written as text however it's spelt.

use std::sync::Arc;

use mailcraft_model::job::Secret;
use mailcraft_model::{Event, Job, Op, SyncStatus};
use mailcraft_store::Store;

use super::*;
use crate::waiting::{eventually, until};

#[test]
fn a_subject_changes_in_place() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let id = d.deliver(&inbox, &super::mail("Invoice", "m1"), true, "2026-11-18T09:00:00Z");
    let server = serve(d);
    let data = server.data.clone();
    let store = Store::open(crate::data_files::scratch::scratch("ews-subject")).unwrap();
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: super::account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let key = store.load_folder("a1", "INBOX").unwrap().messages[0].key.clone();
    let on_server = || mailcraft_mime::parse(&data.lock().unwrap().items.iter().find(|i| i.id == id).unwrap().raw).unwrap().subject;
    let subject = "[Paid] Invoice & <receipt>";
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetSubject { key: key.clone(), subject: subject.into(), was: "Invoice".into() } });
    eventually("changed on the server", || on_server() == subject);
    eventually("every change sent", || store.load_ops("a1").is_ok_and(|ops| ops.is_empty()));
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().find(key.uid).map(|m| m.subject.clone()).as_deref(), Some(subject), "the same key");
    // Its source kept here says it too (opened, replied to, it's read here).
    let here = || store.read_body(&key).and_then(|raw| mailcraft_mime::parse(&raw)).map(|p| p.subject);
    eventually("its source here says it", || here().as_deref() == Some(subject));
    // Longer than Exchange keeps: cut there.
    let long = "y".repeat(300);
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetSubject { key: key.clone(), subject: long.clone(), was: subject.into() } });
    eventually("cut at 255", || on_server() == long[..255]);
    let mut replaced = false;
    while let Some(e) = pool.wait(std::time::Duration::from_millis(200)) {
        replaced |= matches!(e, Event::Replaced { .. });
    }
    assert!(!replaced, "changed in place: no new key");
    pool.submit(Job::Remove { account: "a1".into() });
}
