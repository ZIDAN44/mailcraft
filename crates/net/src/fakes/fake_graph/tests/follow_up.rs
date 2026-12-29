//! Gap 9: a message's follow-up on Microsoft 365, as Outlook keeps it: a flag's day and reminder
//! set in Outlook come over with the flag, and with each sync after when changed there; a day
//! and a reminder set here go to the message, and a reminder dismissed here is no longer set.

use mailcraft_model::{FOLLOW_UP_COMPLETE, FollowUpDay, Op};
use mailcraft_store::Store;

use super::*;

mod categories;

const SET: &str = "Boolean {00062008-0000-0000-C000-000000000046} Id 0x8503";
const SIGNAL: &str = "SystemTime {00062008-0000-0000-C000-000000000046} Id 0x8560";

fn day(y: i64, m: u32, d: u32) -> i64 {
    mailcraft_model::dates::days_from_civil(y, m, d)
}

#[test]
fn a_flags_day_and_reminder_go_both_ways() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    let id = d.deliver(&inbox, &mail("Call Ben", "m1"), false, "2026-11-18T09:00:00Z");
    // Outlook flagged it, due the 20th (its midnight an hour east of UTC), to remind at 08:30.
    for m in d.messages.iter_mut().filter(|m| m.id == id) {
        m.flagged = true;
        m.due = Some("2026-11-19T23:00:00.0000000".into());
        m.props = vec![(SET.into(), "true".into()), (SIGNAL.into(), "2026-11-20T08:30:00Z".into())];
    }
    let server = serve(d);
    let store = Store::open(crate::data_files::scratch::scratch("graph-follow-up")).unwrap();
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let sync = |st: &mut crate::jmap::State| crate::graph::sync_folder(&c, st, &store, "a1", "INBOX", &crate::sync::SyncOptions::default()).unwrap();
    let kept =
        |store: &Store| store.load_folder("a1", "INBOX").unwrap().messages.iter().find(|m| m.subject == "Call Ben").map(|m| (**m).clone()).unwrap();
    let at = |d: i64, h: i64, m: i64| d * 86_400 + h * 3600 + m * 60;
    sync(&mut st);
    let m = kept(&store);
    assert!(m.flags.flagged, "{:?}", m.flags);
    assert_eq!((m.flags.follow_up_due, m.flags.reminder), (Some(day(2026, 11, 20)), Some(at(day(2026, 11, 20), 8, 30))));

    // Set here: a day and a reminder; then the reminder dismissed.
    let next = FollowUpDay { day: day(2026, 11, 25), at: day(2026, 11, 25) * 86_400 - 3600 };
    crate::graph::apply_remote(&c, &st, &Op::SetFollowUp { keys: vec![m.key.clone()], due: Some(next) }).unwrap();
    crate::graph::apply_remote(&c, &st, &Op::SetReminder { keys: vec![m.key.clone()], at: Some(at(day(2026, 11, 25), 9, 0)) }).unwrap();
    let on_server = || server.data.lock().unwrap().message(&id).cloned().unwrap();
    let s = on_server();
    assert_eq!(s.due.as_deref(), Some("2026-11-25T00:00:00"));
    assert!(s.props.contains(&(SET.into(), "true".into())) && s.props.contains(&(SIGNAL.into(), "2026-11-25T09:00:00Z".into())), "{:?}", s.props);
    sync(&mut st);
    assert_eq!(kept(&store).flags.reminder, Some(at(day(2026, 11, 25), 9, 0)), "read back");
    crate::graph::apply_remote(&c, &st, &Op::SetReminder { keys: vec![m.key.clone()], at: None }).unwrap();
    assert!(on_server().props.contains(&(SET.into(), "false".into())));
    sync(&mut st);
    assert_eq!(kept(&store).flags.reminder, None, "dismissed");

    // Changed in Outlook since: snoozed to the 26th, then marked complete.
    for m in server.data.lock().unwrap().messages.iter_mut().filter(|m| m.id == id) {
        m.props = vec![(SET.into(), "true".into()), (SIGNAL.into(), "2026-11-26T07:00:00Z".into())];
    }
    sync(&mut st);
    let m = kept(&store);
    assert_eq!((m.flags.follow_up_due, m.flags.reminder), (Some(day(2026, 11, 25)), Some(at(day(2026, 11, 26), 7, 0))));
    for m in server.data.lock().unwrap().messages.iter_mut().filter(|m| m.id == id) {
        (m.flagged, m.complete) = (false, true);
        m.props = vec![(SET.into(), "false".into())];
    }
    sync(&mut st);
    let m = kept(&store);
    assert!(!m.flags.flagged && m.flags.has(FOLLOW_UP_COMPLETE) && m.flags.reminder.is_none(), "{:?}", m.flags);
    // All of it through delta queries, which Microsoft 365 takes only without the reminders'
    // `$expand`: asked of the flagged apart.
    assert!(!st.delta_refused && st.deltas.len() == 1, "{:?}", st.deltas);
}

/// An Inbox of `n` messages, the first flagged with a reminder at 08:30 on the 20th; signed in.
struct Flagged {
    server: Server,
    c: crate::graph::Client,
    st: crate::jmap::State,
    store: Store,
    inbox: String,
}

impl Flagged {
    fn new(name: &str, n: u32) -> Flagged {
        let mut d = Data::default();
        let inbox = d.folder("Inbox", None, Some("inbox"));
        for i in 0..n {
            d.deliver(&inbox, &mail(&format!("Call {i}"), &format!("c{i}")), false, &format!("2026-11-18T09:{i:02}:00Z"));
        }
        let server = serve(d);
        let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
        let mut st = crate::jmap::State::default();
        crate::graph::list_folders(&c, &mut st, "a1").unwrap();
        let f = Flagged { server, c, st, store: crate::fake::store(name), inbox };
        f.remind("Call 0", "2026-11-20T08:30:00Z");
        f
    }

    /// Outlook flags `subject`, to remind at `at`.
    fn remind(&self, subject: &str, at: &str) {
        for m in self
            .server
            .data
            .lock()
            .unwrap()
            .messages
            .iter_mut()
            .filter(|m| String::from_utf8_lossy(&m.raw).contains(&format!("Subject: {subject}\r\n")))
        {
            m.flagged = true;
            m.props = vec![(SET.into(), "true".into()), (SIGNAL.into(), at.into())];
        }
    }

    /// The Inbox synced, keeping `window`: the requests it made.
    fn sync(&mut self, window: usize) -> Vec<String> {
        self.server.data.lock().unwrap().calls.clear();
        let opts = crate::sync::SyncOptions { window, prefetch: 0, ..Default::default() };
        crate::graph::sync_folder(&self.c, &mut self.st, &self.store, "a1", "INBOX", &opts).unwrap();
        assert!(!self.st.delta_refused, "by delta queries");
        self.server.data.lock().unwrap().calls.clone()
    }

    /// `subject`'s reminder as kept here, in hours and minutes of November 2026's days.
    fn reminder(&self, subject: &str) -> Option<(i64, i64, i64)> {
        let fs = self.store.load_folder("a1", "INBOX").unwrap();
        let at = fs.messages.iter().find(|m| m.subject == subject).unwrap().flags.reminder?;
        Some((at.div_euclid(86_400) - day(2026, 11, 1) + 1, at.rem_euclid(86_400) / 3600, at % 3600 / 60))
    }
}

/// More new messages than are asked for one at a time come as the round said them, which says no
/// reminder: a flagged one's is there all the same, from the first round (of a window, or of the
/// whole folder) and from a later one.
#[test]
fn many_new_messages_come_with_their_reminders() {
    for window in [1000, usize::MAX] {
        let mut f = Flagged::new(&format!("graph-reminders-many-{window}"), 25);
        f.sync(window);
        assert_eq!(f.reminder("Call 0"), Some((20, 8, 30)), "the first round, {window}");
        {
            let mut d = f.server.data.lock().unwrap();
            for i in 0..25 {
                d.deliver(&f.inbox, &mail(&format!("Later {i}"), &format!("l{i}")), false, &format!("2026-11-19T09:{i:02}:00Z"));
            }
        }
        f.remind("Later 3", "2026-11-21T10:00:00Z");
        f.sync(window);
        assert_eq!(f.reminder("Later 3"), Some((21, 10, 0)), "a later one, {window}");
    }
}

/// The server too busy to say a changed message's reminder: the one kept here stays, and it's
/// asked again at the next sync, though no round says the message again; then no more.
#[test]
fn a_reminder_the_server_was_too_busy_to_say_is_asked_again() {
    let mut f = Flagged::new("graph-reminders-busy", 3);
    f.sync(1000);
    f.remind("Call 0", "2026-11-26T07:00:00Z");
    f.server.data.lock().unwrap().at_once = Some(0);
    f.sync(1000);
    assert_eq!(f.reminder("Call 0"), Some((20, 8, 30)), "not taken off");
    f.st.save(&f.store, "a1").unwrap();
    f.st.reminders_left = crate::jmap::State::load(&f.store, "a1").reminders_left;
    f.server.data.lock().unwrap().at_once = None;
    f.sync(1000);
    assert_eq!(f.reminder("Call 0"), Some((26, 7, 0)), "snoozed");
    assert_eq!(f.sync(1000).len(), 2, "what changed, and the counts");
}

/// A reminder asked again isn't lost when the sync then fails before the list is saved: it's
/// asked at the one after.
#[test]
fn a_reminder_asked_again_outlives_a_sync_that_fails() {
    let mut f = Flagged::new("graph-reminders-failed-sync", 3);
    f.sync(1000);
    f.remind("Call 0", "2026-11-26T07:00:00Z");
    f.server.data.lock().unwrap().at_once = Some(0);
    f.sync(1000);
    {
        // The reminder is had this time; the new message's headers, asked after, fail.
        let mut d = f.server.data.lock().unwrap();
        d.at_once = None;
        let fresh = d.deliver(&f.inbox, &mail("Fresh", "fresh"), false, "2026-11-19T09:00:00Z");
        d.batch_down = Some(fresh);
    }
    let opts = crate::sync::SyncOptions { prefetch: 0, ..Default::default() };
    assert!(crate::graph::sync_folder(&f.c, &mut f.st, &f.store, "a1", "INBOX", &opts).is_err());
    f.server.data.lock().unwrap().batch_down = None;
    f.sync(1000);
    assert_eq!(f.reminder("Call 0"), Some((26, 7, 0)));
}

/// A server that refuses to say a message's reminder (not that the message is gone) doesn't
/// take off the one kept here.
#[test]
fn a_reminder_the_server_refuses_to_say_stays() {
    let mut f = Flagged::new("graph-reminders-refused", 3);
    f.sync(1000);
    f.remind("Call 0", "2026-11-26T07:00:00Z");
    let id = f.server.data.lock().unwrap().messages.iter().find(|m| m.flagged).map(|m| m.id.clone()).unwrap();
    f.server.data.lock().unwrap().refused_in_batch = Some(id);
    f.sync(1000);
    assert_eq!(f.reminder("Call 0"), Some((20, 8, 30)), "not taken off");
    f.server.data.lock().unwrap().refused_in_batch = None;
    f.sync(1000);
    assert_eq!(f.reminder("Call 0"), Some((26, 7, 0)), "asked again");
}

/// One missed in an early part of a whole folder's round is asked again as the round ends.
#[test]
fn a_reminder_missed_early_in_a_whole_round_comes_at_its_end() {
    struct Stop;
    impl crate::sync::Midway for Stop {
        fn waiting(&mut self, _: &mut mailcraft_store::FolderState) {}
        fn saved(&mut self) {}
        fn shown(&mut self) {}
        fn going_on(&self) -> bool {
            false
        }
    }
    // Pages of 50, the newest first: the flagged one is in the first, the round stopped there.
    let mut f = Flagged::new("graph-reminders-whole-paused", 60);
    f.remind("Call 59", "2026-11-26T07:00:00Z");
    f.server.data.lock().unwrap().at_once = Some(0);
    let opts = crate::sync::SyncOptions { window: usize::MAX, prefetch: 0, ..Default::default() };
    crate::graph::sync_folder_as(&f.c, &mut f.st, &f.store, "a1", "INBOX", &opts, 0, &mut Stop).unwrap();
    assert_eq!(f.reminder("Call 59"), None, "not had yet");
    f.server.data.lock().unwrap().at_once = None;
    let calls = f.sync(usize::MAX);
    assert!(!calls.iter().any(|c| c.contains("/messages/delta?$select=")), "gone on with: {calls:?}");
    assert_eq!(f.reminder("Call 59"), Some((26, 7, 0)));
}

/// A message being changed on the server just as its follow-up day is sent (HTTP 412): the day
/// is sent again, not said to have failed (#481).
#[test]
fn a_flags_change_key_conflict_is_retried() {
    let mut d = Data { patch_conflicts: 1, ..Default::default() };
    let inbox = d.folder("Inbox", None, Some("inbox"));
    let id = d.deliver(&inbox, &mail("Call Ben", "m-conflict"), false, "2026-11-18T09:00:00Z");
    let server = serve(d);
    let store = Store::open(crate::data_files::scratch::scratch("graph-follow-up-conflict")).unwrap();
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    crate::graph::sync_folder(&c, &mut st, &store, "a1", "INBOX", &crate::sync::SyncOptions::default()).unwrap();
    let key = store.load_folder("a1", "INBOX").unwrap().messages[0].key.clone();
    let due = FollowUpDay { day: day(2026, 11, 25), at: day(2026, 11, 25) * 86_400 - 3600 };
    crate::graph::apply_remote(&c, &st, &Op::SetFollowUp { keys: vec![key], due: Some(due) }).unwrap();
    let data = server.data.lock().unwrap();
    assert_eq!(data.message(&id).and_then(|m| m.due.as_deref()), Some("2026-11-25T00:00:00"));
    assert_eq!(data.calls.iter().filter(|call| call.starts_with("PATCH /me/messages/")).count(), 2);
    assert_eq!(data.patch_conflicts, 0);
}

/// One message refused in a change of several: the others, in a conflict at the same time, are
/// tried again all the same, and the refusal is said.
#[test]
fn a_conflict_is_tried_again_beside_a_message_refused() {
    let mut f = Flagged::new("graph-conflict-beside-refused", 3);
    f.sync(1000);
    let keys: Vec<_> = f.store.load_folder("a1", "INBOX").unwrap().messages.iter().map(|m| m.key.clone()).collect();
    // The first one asked for is refused, the two after it in a conflict.
    let first = crate::exchange::window::server_ids(&f.st, &keys[..1])[0].0.clone();
    {
        let mut d = f.server.data.lock().unwrap();
        d.refused_in_batch = Some(first.clone());
        d.patch_conflicts = 2;
    }
    let due = FollowUpDay { day: day(2026, 11, 25), at: day(2026, 11, 25) * 86_400 - 3600 };
    let said = crate::graph::apply_remote(&f.c, &f.st, &Op::SetFollowUp { keys, due: Some(due) });
    assert!(matches!(&said, Err(crate::NetError::No(m)) if m.starts_with("HTTP 403")), "{said:?}");
    let d = f.server.data.lock().unwrap();
    let given = d.messages.iter().filter(|m| m.id != first).filter(|m| m.due.as_deref() == Some("2026-11-25T00:00:00")).count();
    assert_eq!(given, 2, "the others have their day");
}

/// A conflict that doesn't pass is said after three tries, not taken as done.
#[test]
fn a_conflict_that_stays_is_said() {
    let mut f = Flagged::new("graph-conflict-stays", 1);
    f.sync(1000);
    let keys = vec![f.store.load_folder("a1", "INBOX").unwrap().messages[0].key.clone()];
    f.server.data.lock().unwrap().patch_conflicts = 100;
    let said = crate::graph::apply_remote(&f.c, &f.st, &Op::SetFollowUp { keys, due: None });
    assert!(matches!(&said, Err(crate::NetError::No(m)) if m.starts_with("HTTP 412")), "{said:?}");
    assert_eq!(f.server.data.lock().unwrap().patch_conflicts, 97);
}
