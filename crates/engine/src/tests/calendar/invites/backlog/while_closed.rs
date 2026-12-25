//! Engine tests: invitations that arrived while MailCraft was closed, or whose text wasn't
//! downloaded with them, reach the calendar without being asked for (issue #20).

use mailcraft_model::MessageKey;
use mailcraft_model::pim::{DavSync, Pim, StoredEvent};

use super::super::invite_placing::imap_session;
use super::super::*;
use super::super::{ZOE, invitation};

/// An invitation's message: its key as message `n` of account `id`'s Inbox, and its source.
fn invite(id: &str, n: u32, uid: &str) -> (MessageKey, Vec<u8>) {
    let ics = mailcraft_model::ical::write(&[invitation(uid, "Crit", 0)], Some("REQUEST"), NOW).into_bytes();
    let raw = calendar_mail(ZOE, &format!("Invitation {n}"), "text/calendar; method=REQUEST", ics, &format!("<w{n}@x>"));
    (MessageKey { account: id.into(), folder: "INBOX".into(), validity: 7, uid: n }, raw)
}

/// [`invite`]'s message listed as IMAP lists one, by its header alone.
fn listed(key: &MessageKey, raw: &[u8]) -> mailcraft_model::Summary {
    mailcraft_mime::summary_from_header(raw, key.clone(), mailcraft_model::Flags::default(), u32::try_from(raw.len()).unwrap(), NOW)
}

/// A session whose account's calendars were looked for (none on a server), so nothing is held.
fn ready(name: &str) -> (Session, String) {
    let (mut s, id) = imap_session(name);
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(DavSync { checked: NOW, ..Default::default() }) });
    // Kept on the disk, as the sync keeps the folders it listed.
    s.store.as_ref().unwrap().save_folders(&id, &s.account(&id).unwrap().folders).unwrap();
    s.take_jobs();
    (s, id)
}

/// What account `id`'s calendar has of the meeting `uid`.
fn events<'a>(s: &'a Session, id: &str, uid: &str) -> Vec<&'a StoredEvent> {
    s.pim.get(id).map(|p| p.events.iter().filter(|e| e.event.uid == uid).collect()).unwrap_or_default()
}

fn online(s: &mut Session, id: &str) {
    s.apply(Event::Status { account: id.into(), status: SyncStatus::Online { at: NOW } });
}

/// The messages asked for since the jobs were last taken.
fn asked(s: &mut Session) -> Vec<u32> {
    s.take_jobs().into_iter().filter_map(|j| if let Job::FetchBody { key } = j { Some(key.uid) } else { None }).collect()
}

/// MailCraft closed, and started again on the same data.
fn restart(s: Session) -> Session {
    let store = s.store.clone();
    drop(s);
    let mut s = Session::open(store, mailcraft_model::dates::Clock::new(NOW, 0));
    s.take_jobs();
    s
}

/// The sync keeps the text of the newest messages alone: an invitation further down (away for a
/// week, or an account kept online only) waited for a text nothing asked for. It's asked for once
/// the sync is done, once; big mail isn't.
#[test]
fn an_invitation_whose_text_isnt_downloaded_is_asked_for() {
    let (mut s, id) = ready("closed-asked");
    let (key, raw) = invite(&id, 1000, "far@studio.example");
    file_in(&mut s, listed(&key, &raw), None);
    let big = MessageKey { uid: 1001, ..key.clone() };
    file_in(&mut s, mailcraft_model::Summary { size: 20 << 20, meeting: mailcraft_model::Meeting::None, ..listed(&big, &raw) }, None);
    assert_eq!(asked(&mut s), [] as [u32; 0], "the sync may still bring them");
    online(&mut s, &id);
    assert_eq!(asked(&mut s), [1000]);
    online(&mut s, &id);
    assert_eq!(asked(&mut s), [] as [u32; 0], "asked once");
    s.store.as_ref().unwrap().write_body(&key, &raw).unwrap();
    s.apply(Event::Body { key, raw });
    assert_eq!(events(&s, &id, "far@studio.example").len(), 1);
}

/// A rule that files the mail away moved it before its text came, and it was never looked at: its
/// text is asked for ahead of the move.
#[test]
fn an_invitation_a_rule_moves_is_asked_for_before_it_goes() {
    let (mut s, id) = ready("closed-rule");
    let rule = json!({"name": "Zoe's", "conditions": [{"if": "from", "value": ZOE.1}], "actions": [{"do": "moveTo", "value": "Trash"}]});
    s.run("rules.add", &json!({"rule": rule})).unwrap();
    s.take_jobs();
    let (key, raw) = invite(&id, 1000, "ruled@studio.example");
    file_in(&mut s, listed(&key, &raw), None);
    let jobs = s.take_jobs();
    let fetch = jobs.iter().position(|j| matches!(j, Job::FetchBody { key: k } if *k == key));
    let moved = jobs.iter().position(|j| matches!(j, Job::Apply { .. }));
    assert!(fetch.is_some() && moved.is_some() && fetch < moved, "{jobs:?}");
    s.apply(Event::Body { key, raw });
    assert_eq!(events(&s, &id, "ruled@studio.example").len(), 1);
}

/// MailCraft closed after an invitation was listed and before its text came: the next start had
/// forgotten it was waiting.
#[test]
fn one_waiting_for_its_text_as_mailcraft_closes_is_taken_at_the_next_start() {
    let (mut s, id) = ready("closed-waiting");
    let (key, raw) = invite(&id, 1000, "waiting@studio.example");
    file_in(&mut s, listed(&key, &raw), None);
    let mut s = restart(s);
    assert!(events(&s, &id, "waiting@studio.example").is_empty());
    online(&mut s, &id);
    assert_eq!(asked(&mut s), [1000]);
    s.store.as_ref().unwrap().write_body(&key, &raw).unwrap();
    s.apply(Event::Body { key: key.clone(), raw });
    assert_eq!(events(&s, &id, "waiting@studio.example").len(), 1);
    // Taken once: deleted by the user, it doesn't come back at a later start.
    s.pim_mut(&id).events.clear();
    s.save_pim(&id);
    let mut s = restart(s);
    online(&mut s, &id);
    assert!(asked(&mut s).is_empty() && events(&s, &id, "waiting@studio.example").is_empty());
}

/// MailCraft closed after the sync saved the Inbox and before the window heard of it: that mail
/// was in the list at the next start, and so taken for seen.
#[test]
fn mail_saved_as_mailcraft_closed_is_still_new_at_the_next_start() {
    let (mut s, id) = ready("closed-saved");
    let (first, raw) = invite(&id, 1000, "first@studio.example");
    file_whole(&mut s, first, &raw);
    let (key, raw) = invite(&id, 1001, "saved@studio.example");
    let store = s.store.clone().unwrap();
    let mut st = store.load_folder(&id, "INBOX").unwrap();
    st.messages.insert(0, mailcraft_mime::summary_from_full(&raw, key.clone(), mailcraft_model::Flags::default(), 0, NOW).into());
    store.save_folder(&id, "INBOX", &st).unwrap();
    store.write_body(&key, &raw).unwrap();
    let mut s = restart(s);
    s.take_new_mail();
    let calendar = store.load_account_doc::<Pim>(&id, mailcraft_model::pim::PIM_DOC).unwrap();
    assert_eq!(calendar.events.len(), 1, "opening changes nothing by itself: only a MailCraft that syncs does");
    online(&mut s, &id);
    assert_eq!(events(&s, &id, "saved@studio.example").len(), 1);
    assert_eq!(s.take_new_mail().iter().map(|m| m.key.uid).collect::<Vec<_>>(), [1001], "announced, once");
    online(&mut s, &id);
    assert!(s.take_new_mail().is_empty());
}

/// An account kept online only has no list on the disk to start from: its whole Inbox isn't taken
/// for new at each start, and what came since is.
#[test]
fn an_online_only_accounts_inbox_isnt_new_at_each_start() {
    let (mut s, id) = ready("closed-online");
    s.run("account.onlineOnly", &json!({"account": id, "on": true})).unwrap();
    s.take_jobs();
    let (old, old_raw) = invite(&id, 1000, "old@studio.example");
    file_whole(&mut s, old.clone(), &old_raw);
    online(&mut s, &id);
    s.pim_mut(&id).events.clear();
    s.save_pim(&id);
    let mut s = restart(s);
    s.take_new_mail();
    // Its first sync lists the Inbox again: what was there, and one come while it was closed.
    let (new, new_raw) = invite(&id, 1001, "new@studio.example");
    let store = s.store.clone().unwrap();
    let mut st = store.load_folder(&id, "INBOX").unwrap();
    st.validity = 7;
    for (k, raw) in [(&old, &old_raw), (&new, &new_raw)] {
        st.messages.insert(0, mailcraft_mime::summary_from_full(raw, k.clone(), mailcraft_model::Flags::default(), 0, NOW).into());
        store.write_body(k, raw).unwrap();
    }
    store.save_folder(&id, "INBOX", &st).unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert_eq!(s.take_new_mail().iter().map(|m| m.key.uid).collect::<Vec<_>>(), [1001]);
    assert!(events(&s, &id, "old@studio.example").is_empty() && events(&s, &id, "new@studio.example").len() == 1);
}

/// Back after a long absence, to more mail than is waited for at once: the oldest are let go of,
/// not the newest, and never another account's.
#[test]
fn the_newest_of_many_arrivals_are_the_ones_waited_for() {
    let (mut s, id) = ready("closed-many");
    let (key, raw) = invite(&id, 1000, "many@studio.example");
    let other = MessageKey { account: "another".into(), ..key.clone() };
    s.arrived_invites.push(other.clone());
    // A list has its newest first.
    let many: Vec<_> = (1000..1300).rev().map(|uid| listed(&MessageKey { uid, ..key.clone() }, &raw)).collect();
    s.invitations_arrived(&many);
    let mut waiting: Vec<u32> = s.arrived_invites.iter().filter(|k| k.account == id).map(|k| k.uid).collect();
    assert_eq!((waiting.len(), waiting.first(), waiting.last()), (200, Some(&1100), Some(&1299)));
    s.invitations_arrived(&many[..1]);
    waiting.sort_unstable();
    assert_eq!(waiting.len(), 200, "once");
    assert!(s.arrived_invites.contains(&other));
}

/// The connection went before the text came: it's asked for again the next time the account is
/// online, and not without end.
#[test]
fn a_text_that_failed_to_come_is_asked_for_again() {
    let (mut s, id) = ready("closed-failed");
    let (key, raw) = invite(&id, 1000, "failed@studio.example");
    file_in(&mut s, listed(&key, &raw), None);
    for want in [vec![1000], vec![1000], vec![1000], vec![], vec![]] {
        online(&mut s, &id);
        assert_eq!(asked(&mut s), want);
        s.apply(Event::BodyFailed { key: key.clone(), error: "connection lost".into() });
    }
}

/// Made online only and back, the account's number goes where it's kept then, and an old one is
/// left in neither place; gone, nothing of the account is.
#[test]
fn how_far_the_inbox_was_looked_through_follows_the_account() {
    let (mut s, id) = ready("closed-switched");
    let store = s.store.clone().unwrap();
    let apart = || store.load_doc::<Value>("arrived.json").unwrap_or_default();
    let with_mail = || store.load_account_doc::<Value>(&id, "arrived.json").unwrap_or_default();
    let on = |s: &mut Session, on: bool| drop(s.run("account.onlineOnly", &json!({"account": id, "on": on})).unwrap());
    let come = |s: &mut Session, n: u32| {
        let (key, raw) = invite(&id, n, &format!("m{n}@studio.example"));
        file_whole(s, key, &raw);
        online(s, &id);
    };
    come(&mut s, 1000);
    on(&mut s, true);
    assert_eq!(apart()[&id]["uid"], 1000, "at once: closed now, what comes next is new");
    on(&mut s, false);
    assert!(apart().get(&id).is_none(), "{}", apart());
    assert_eq!(with_mail()["uid"], 1000);
    come(&mut s, 1500);
    assert_eq!(with_mail()["uid"], 1500);
    on(&mut s, true);
    assert_eq!(apart()[&id]["uid"], 1500);
    s.run("account.remove", &json!({"account": id})).unwrap();
    assert!(apart().get(&id).is_none(), "{}", apart());
}
