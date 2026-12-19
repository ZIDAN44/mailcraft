//! The Outbox's rows, whose keys count them: what's chosen, open in a window or asked about stays
//! the message it was as rows above it go (GHSA-j6hp-9m89-5m2c, found in the twenty-ninth
//! review).

use super::*;

/// An Outbox of `subjects`, held for an hour unless it's "Due", shown.
fn outbox(name: &str, subjects: &[&str]) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let store = s.store.clone().unwrap();
    for (n, subject) in (1u32..).zip(subjects) {
        let raw = format!("From: zoe@example.org\r\nTo: Ann <ann@example.org>\r\nCc: ben@example.org\r\nSubject: {subject}\r\n\r\nhi\r\n");
        let item = mailcraft_store::OutboxItem {
            id: u64::from(n) + 10,
            recipients: vec!["ann@example.org".into(), "ben@example.org".into(), "boss@example.org".into()],
            queued: NOW + i64::from(n),
            not_before: if *subject == "Due" { 0 } else { NOW + 3600 },
            ..Default::default()
        };
        store.outbox_add(&id, &item, raw.as_bytes()).unwrap();
    }
    s.run("folder.outbox", &json!({})).unwrap();
    (s, id)
}

fn row(s: &Session, subject: &str) -> mailcraft_model::MessageKey {
    s.outbox_summaries().into_iter().find(|m| m.subject == subject).unwrap().key
}

/// What's selected, focused, anchored and open now, by subject.
fn chosen(s: &Session) -> (Vec<String>, [Option<String>; 3]) {
    let named = |k: &mailcraft_model::MessageKey| s.outbox_summary(k).unwrap().subject;
    let reading = s.reading.as_ref().map(|r| named(&r.key));
    (s.selection.iter().map(named).collect(), [s.focus.as_ref().map(named), s.anchor.as_ref().map(named), reading])
}

fn left(s: &Session) -> Vec<String> {
    s.outbox_summaries().into_iter().map(|m| m.subject).collect()
}

/// An agent's allowed delete of the row above, and the user's own by the row's button: theirs
/// stays the one selected and open, and their Delete takes that one.
#[test]
fn a_row_deleted_leaves_the_users_the_one_chosen() {
    for agent in [true, false] {
        let (mut s, _) = outbox(&format!("outbox-chosen-{agent}"), &["First", "Second", "Third"]);
        s.open_message(&row(&s, "Second"));
        let first = row(&s, "First").to_id();
        if agent {
            s.run_for_agent("mail.delete", &json!({"keys": [first]})).unwrap();
        } else {
            s.run("list.rowAction", &json!({"action": "delete", "key": first})).unwrap();
        }
        let second = || Some("Second".to_string());
        assert_eq!(chosen(&s), (vec!["Second".to_string()], [second(), second(), second()]), "{agent}");
        s.run("mail.delete", &json!({})).unwrap();
        assert_eq!(left(&s), ["Third"], "{agent}");
    }
    // The row's button on the one open: it goes, nothing open in its place.
    let (mut s, _) = outbox("outbox-chosen-itself", &["First", "Second"]);
    s.open_message(&row(&s, "First"));
    s.run("list.rowAction", &json!({"action": "delete", "key": row(&s, "First").to_id()})).unwrap();
    assert_eq!(chosen(&s), (vec![], [None, None, None]));
    assert_eq!(left(&s), ["Second"]);
}

/// Found in the thirtieth review: naming one for an agent's question read every message in the
/// Outbox. It's read alone, and reads as its row does.
#[test]
fn naming_one_row_reads_it_alone() {
    use crate::session::ROWS_READ;
    let (s, _) = outbox("outbox-one-row", &["First", "Second", "Third"]);
    let rows = s.outbox_summaries();
    ROWS_READ.with(|n| n.set(0));
    assert_eq!(s.outbox_summary(&rows[1].key).as_ref(), Some(&rows[1]));
    assert_eq!(ROWS_READ.with(std::cell::Cell::get), 1);
    let gone = mailcraft_model::MessageKey { uid: 9, ..rows[1].key.clone() };
    assert!(s.outbox_summary(&gone).is_none());
}

/// A message's window, and what the window keeps by key, go on with it; one gone closes.
#[test]
fn a_rows_window_stays_on_its_message() {
    let (mut s, id) = outbox("outbox-windows", &["First", "Second", "Third"]);
    for subject in ["First", "Third"] {
        s.pop_out(&row(&s, subject)).unwrap();
    }
    let was = [row(&s, "First"), row(&s, "Second"), row(&s, "Third")];
    s.take_replaced();
    // From another folder: the Outbox needn't be the one shown.
    s.open_view(crate::session::View::Empty);
    s.store.clone().unwrap().outbox_remove(&id, 11).unwrap();
    s.apply(Event::Sent { account: id, id: 11 });
    assert_eq!(s.windows.iter().map(|w| w.key.clone()).collect::<Vec<_>>(), [row(&s, "Third")]);
    assert_eq!(s.windows[0].parsed.as_ref().map(|p| p.subject.as_str()), Some("Third"));
    let [first, second, third] = was;
    assert_eq!(s.take_replaced(), [vec![(first.clone(), None), (second.clone(), Some(first)), (third, Some(second))]]);
}

/// Send now says each message that goes, and is tied to them whatever their rows become.
#[test]
fn what_send_now_sends_is_known() {
    let (mut s, id) = outbox("outbox-going", &["First", "Due", "Third"]);
    let going = |s: &Session, key: Option<&str>| -> Vec<(String, Option<i64>)> {
        s.outbox_going(key.map(|k| row(s, k)).as_ref()).into_iter().map(|g| (g.subject, g.held_until)).collect()
    };
    assert_eq!(going(&s, None), [("Due".to_string(), None)]);
    assert_eq!(going(&s, Some("Third")), [("Third".to_string(), Some(NOW + 3600)), ("Due".to_string(), None)], "those due go along");
    let g = s.outbox_going(Some(&row(&s, "Third"))).remove(0);
    assert_eq!((g.to.as_str(), g.cc.as_str(), g.bcc.as_str()), ("Ann <ann@example.org>; ", "ben@example.org; ", "boss@example.org"));
    // Another message at the same key: tied to what was asked about.
    let key = json!({"key": row(&s, "Third").to_id()});
    let commands = ["outbox.send", "outbox.edit", "message.source", "message.popOut"];
    let before = commands.map(|c| s.acted_on_digest(c, &key));
    let all = s.acted_on_digest("outbox.send", &json!({}));
    let store = s.store.clone().unwrap();
    let mut other = s.outbox_entry(&row(&s, "Third")).unwrap().1;
    store.outbox_remove(&id, other.id).unwrap();
    other.id = 99;
    store.outbox_add(&id, &other, b"From: zoe@example.org\r\nTo: eve@example.org\r\nSubject: Third\r\n\r\nno\r\n").unwrap();
    s.refresh_outbox();
    assert_eq!(key["key"], row(&s, "Third").to_id());
    for (c, was) in commands.iter().zip(before) {
        assert_ne!(s.acted_on_digest(c, &key), was, "{c}");
    }
    assert_eq!(s.acted_on_digest("outbox.send", &json!({})), all, "none of those changed");
    // One due in another's place, read alike.
    let (due, raw) = (s.outbox_entry(&row(&s, "Due")).unwrap().1, b"From: zoe@example.org\r\nSubject: Due\r\n\r\nhi\r\n");
    store.outbox_remove(&id, due.id).unwrap();
    store.outbox_add(&id, &mailcraft_store::OutboxItem { id: 100, ..due }, raw).unwrap();
    s.refresh_outbox();
    assert_ne!(s.acted_on_digest("outbox.send", &json!({})), all);
    // One taken out to be changed leaves the user's, an agent's as well.
    s.open_message(&row(&s, "Third"));
    s.run_for_agent("outbox.edit", &json!({"key": row(&s, "First").to_id()})).unwrap();
    assert_eq!(chosen(&s).0, ["Third"]);
    assert_eq!(chosen(&s).1[2].as_deref(), Some("Third"));
}

/// Moving others' mail between Focused and Other closed the message the user was reading.
#[test]
fn focus_moved_by_an_agent_leaves_the_message_open() {
    let mut s = sample_session("agents-focus-others");
    let all: Vec<_> = s.list.iter().map(|m| m.key.clone()).collect();
    let mine = s.list[0].from.email.clone();
    let other = s.list.iter().find(|m| m.from.email != mine).map(|m| m.key.clone()).unwrap();
    s.run("list.open", &json!({"key": all[0].to_id()})).unwrap();
    let (id, params) = ("mail.moveToOther", json!({"keys": [other.to_id()]}));
    s.run_for_agent(id, &params).unwrap();
    assert_eq!(s.reading.as_ref().map(|r| &r.key), Some(&all[0]));
    assert_eq!(s.selection, all[..1]);
    // The user's own still closes what it moves.
    s.run(id, &json!({"keys": [all[0].to_id()]})).unwrap();
    assert!(s.reading.is_none());
}
