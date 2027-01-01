//! Issue #617: a sent message's copy that didn't get to Sent Items at once gets there later, and
//! once.

use super::sent::{copy_in, online, send};
use super::*;

/// The account started again on `store`, as MailCraft opened again starts it.
fn again(st: &Arc<Mutex<State>>, store: &Store) -> crate::worker::Pool {
    let port = serve_tcp(st);
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool
}

fn copies(st: &Arc<Mutex<State>>) -> usize {
    st.lock().unwrap().mailbox("Sent").map_or(0, |b| b.msgs.len())
}

fn appends(st: &Arc<Mutex<State>>) -> usize {
    st.lock().unwrap().log.iter().filter(|c| c.starts_with("APPEND ")).count()
}

/// The connection lost as the copy goes: it's in Sent Items all the same, put there over another.
#[test]
fn a_copy_whose_connection_is_lost_gets_there() {
    let st = State::new();
    st.lock().unwrap().hang_up_on = Some(("APPEND ", 1));
    let (mut pool, store, _log) = online(&st, "sent-lost");
    send(&mut pool);
    copy_in(&st, "Sent");
    eventually("kept no more", || store.sent_copies("a1").is_empty());
    assert_eq!(copies(&st), 1);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// The server has the copy, and its answer never comes: it isn't put there twice.
#[test]
fn a_copy_whose_answer_is_lost_is_there_once() {
    let st = State::new();
    let (hold, held) = Hold::on("APPEND ");
    st.lock().unwrap().hold_on = Some(hold);
    let (mut pool, store, _log) = online(&st, "sent-unanswered");
    send(&mut pool);
    held.came();
    st.lock().unwrap().hang_up();
    held.go(LetGo::Answer);
    copy_in(&st, "Sent");
    eventually("kept no more", || store.sent_copies("a1").is_empty());
    assert_eq!((copies(&st), appends(&st)), (1, 1), "looked for first");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Refused (a mailbox that's full): said, once, and the copy kept, over a start of MailCraft too,
/// until the server takes it.
#[test]
fn a_refused_copy_is_kept_until_the_server_takes_it() {
    let st = State::new();
    st.lock().unwrap().refuse_appends = Some("Sent");
    let (mut pool, store, _log) = online(&st, "sent-refused");
    send(&mut pool);
    let mut said = String::new();
    until(&pool, "word that it isn't there yet", |e| match e {
        Event::SentCopyNotKept { error, .. } => {
            said = error.clone();
            true
        }
        _ => false,
    });
    assert!(said.contains("kept on this computer") && said.contains("won't keep it"), "{said}");
    eventually("kept", || store.sent_copies("a1").iter().any(|c| c.said));
    pool.shutdown();
    drop(pool);
    let mut pool = again(&st, &store);
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("tried again", || store.sent_copies("a1").first().is_some_and(|c| c.tries >= 2));
    assert_eq!(copies(&st), 0);
    st.lock().unwrap().refuse_appends = None;
    // Not before its time by itself; Send / Receive asks for it now.
    pool.submit(Job::SyncAll { account: "a1".into() });
    copy_in(&st, "Sent");
    eventually("kept no more", || store.sent_copies("a1").is_empty());
    assert_eq!(copies(&st), 1);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// A server that ends the connection at each copy put there doesn't keep the mail from being
/// read, and isn't asked over and over.
#[test]
fn a_copy_that_ends_each_connection_holds_up_nothing() {
    let st = State::new();
    st.lock().unwrap().hang_up_on = Some(("APPEND ", usize::MAX));
    let (mut pool, store, _log) = online(&st, "sent-hang-ups");
    send(&mut pool);
    eventually("three tries", || store.sent_copies("a1").first().is_some_and(|c| c.tries == 3 && c.said && c.not_before > crate::worker::now()));
    let port = {
        pool.shutdown();
        serve_tcp(&st)
    };
    drop(pool);
    st.lock().unwrap().add("INBOX", "New since", &[]);
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    eventually("the new message", || store.load_folder("a1", "INBOX").is_ok_and(|f| f.messages.iter().any(|m| m.subject == "New since")));
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    assert_eq!(store.sent_copies("a1").first().map(|c| c.tries), Some(3), "not before its time");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// No Sent Items there, and none can be made: the copy is kept until one can.
#[test]
fn a_copy_waits_for_a_sent_folder_to_be_made() {
    let st = State::new();
    {
        let mut s = st.lock().unwrap();
        s.boxes.retain(|b| b.name == "INBOX");
        s.create_under = Some("Elsewhere/".into());
    }
    let (mut pool, store, _log) = online(&st, "sent-no-folder");
    send(&mut pool);
    eventually("kept", || store.sent_copies("a1").first().is_some_and(|c| c.said));
    st.lock().unwrap().create_under = None;
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("kept no more", || store.sent_copies("a1").is_empty());
    let sent: usize = st.lock().unwrap().boxes.iter().filter(|b| b.name != "INBOX").map(|b| b.msgs.len()).sum();
    assert_eq!(sent, 1);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// The server stores the first try's copy only once the second has looked for it: one stays.
#[test]
fn a_copy_stored_late_is_there_once() {
    let st = State::new();
    st.lock().unwrap().hang_up_on = Some(("APPEND ", 1));
    let (mut pool, store, _log) = online(&st, "sent-late");
    let (hold, held) = Hold::on("APPEND ");
    st.lock().unwrap().hold_on = Some(hold);
    send(&mut pool);
    held.came();
    let first = store.sent_copies("a1").first().map(|c| c.id).unwrap();
    if store.sent_copies("a1").first().is_some_and(|c| c.tries == 0) {
        // The first try itself was held: let go, it hangs up, and the next is held.
        let (hold, next) = Hold::on("APPEND ");
        st.lock().unwrap().hold_on = Some(hold);
        held.go(LetGo::Answer);
        next.came();
        st.lock().unwrap().add_raw("Sent", store.sent_copy_raw("a1", first).unwrap());
        next.go(LetGo::Answer);
    } else {
        st.lock().unwrap().add_raw("Sent", store.sent_copy_raw("a1", first).unwrap());
        held.go(LetGo::Answer);
    }
    eventually("kept no more", || store.sent_copies("a1").is_empty());
    assert_eq!((appends(&st) > 0, copies(&st)), (true, 1));
    pool.submit(Job::Remove { account: "a1".into() });
}
