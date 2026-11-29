//! Engine tests: a message flagged to follow up while it's written (issue #297) is flagged in
//! Sent once its copy is there, due and reminding as chosen; a reply from someone else marks it
//! complete.

use mailcraft_model::{Folder, MessageKey, Summary};

use super::*;

/// An IMAP account with an Inbox, Sent and Archive, its Inbox's first look done, and Undo Send
/// off (what's sent goes at once).
fn account(name: &str) -> (Session, String) {
    let (mut s, id) = server_account(
        name,
        json!({"email": "riley@studio.example", "password": "pw"}),
        &[("INBOX", FolderRole::Inbox), ("Sent", FolderRole::Sent), ("Archive", FolderRole::Archive)],
    );
    s.prefs.undo_send_secs = 0;
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    s.take_jobs();
    (s, id)
}

/// Write to Sam with this follow-up, send it, and say it went: its Message-ID.
fn send(s: &mut Session, id: &str, follow_up: Value) -> String {
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "sam@example.org", "subject": "Budget", "body": "Figures?", "followUp": follow_up})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    let jobs = s.take_jobs();
    let Some(Job::Send { id: sent, raw, .. }) = jobs.iter().find(|j| matches!(j, Job::Send { .. })) else { panic!("{jobs:?}") };
    s.apply(Event::Sent { account: id.into(), id: *sent });
    mailcraft_mime::written_message_id(raw).trim().to_string()
}

/// A message in `folder` at `uid` from `from`, answering `answers` (a Message-ID; empty: none).
fn mail(id: &str, folder: &str, uid: u32, from: &str, message_id: &str, answers: &str) -> Summary {
    Summary {
        key: MessageKey { account: id.into(), folder: folder.into(), validity: 7, uid },
        message_id: message_id.into(),
        from: mailcraft_model::EmailAddress::new("", from),
        to: vec![mailcraft_model::EmailAddress::new("", "riley@studio.example")],
        in_reply_to: answers.into(),
        references: if answers.is_empty() { Vec::new() } else { vec![answers.into()] },
        subject: "Budget".into(),
        date: NOW,
        ..Default::default()
    }
}

/// The message as its folder keeps it.
fn kept(s: &mut Session, key: &MessageKey) -> Summary {
    s.folder_state(&key.account, &key.folder).messages.iter().find(|m| m.key == *key).map(|m| Summary::clone(m)).unwrap()
}

fn flag_ops(s: &mut Session) -> Vec<Op> {
    s.take_jobs().into_iter().filter_map(|j| if let Job::Apply { op, .. } = j { Some(op) } else { None }).collect()
}

/// Flagged while written, due tomorrow with a reminder: nothing is flagged until its copy is in
/// Sent, and then the copy is, on the server too, due tomorrow and reminding then, not on Undo.
/// After a restart it's still watched: mail of the user's own naming it changes nothing, and a
/// reply from Sam marks it complete, its reminder gone, and it's watched no more.
#[test]
fn a_message_flagged_while_written_is_flagged_in_sent_until_a_reply() {
    let (mut s, id) = account("follow-up-sent");
    let today = mailcraft_model::dates::today(&s.clock);
    let tomorrow = mailcraft_model::dates::day_string(today + 1);
    let mid = send(&mut s, &id, json!({"due": "tomorrow", "reminder": format!("{tomorrow}T10:00")}));
    assert!(!mid.is_empty());
    assert!(s.compose.is_none(), "sent");
    let at = s.clock.utc((today + 1) * 86_400 + 10 * 3600);

    // Its copy comes into Sent (after a restart): flagged, due tomorrow, reminding at ten.
    let mut s = Session::open(s.store.clone(), mailcraft_model::dates::Clock::new(NOW, 0));
    let f = |p: &str, role| Folder { account: id.clone(), path: p.into(), role, selectable: true, ..Default::default() };
    s.apply(Event::Folders {
        account: id.clone(),
        folders: vec![f("INBOX", FolderRole::Inbox), f("Sent", FolderRole::Sent), f("Archive", FolderRole::Archive)],
    });
    s.take_jobs();
    let copy = file_in(&mut s, mail(&id, "Sent", 1, "riley@studio.example", &mid, ""), None);
    let m = kept(&mut s, &copy);
    assert!(m.flags.flagged);
    assert_eq!((s.follow_up_due(&m), s.message_reminder(&m)), (Some(today + 1), Some(at)));
    assert!(flag_ops(&mut s).contains(&Op::SetFlag { keys: vec![copy.clone()], flag: Flag::Flagged, on: true }), "on the server too");
    assert!(s.run("edit.undo", &json!({})).is_err(), "MailCraft flagged it: nothing to undo");

    // The user's own mail naming it (another copy, a note to self) isn't a reply.
    file_in(&mut s, mail(&id, "INBOX", 1, "Riley@Studio.example", "<note@studio.example>", &mid), None);
    assert!(kept(&mut s, &copy).flags.flagged);
    // Sam's out-of-office answer (Auto-Submitted) isn't one either.
    let away = Summary { bulk: true, ..mail(&id, "INBOX", 2, "sam@example.org", "<away@example.org>", &mid) };
    file_in(&mut s, away, None);
    assert!(kept(&mut s, &copy).flags.flagged, "an automatic answer");

    // Sam's reply, in the Archive (a rule filed it there): complete, no longer reminding.
    file_in(&mut s, mail(&id, "Archive", 1, "sam@example.org", "<re@example.org>", &mid), None);
    let m = kept(&mut s, &copy);
    assert!(!m.flags.flagged && m.flags.follow_up_complete(), "{:?}", m.flags);
    assert_eq!(s.message_reminder(&m), None);
    assert_eq!(s.follow_up_done(&m), Some(today));
    assert!(s.reply_watches.is_empty());
    let ops = flag_ops(&mut s);
    assert!(ops.contains(&Op::SetFlag { keys: vec![copy.clone()], flag: Flag::Flagged, on: false }), "{ops:?}");

    // Flagged again by hand, then another reply: left as it is (no longer watched).
    s.run("folder.open", &json!({"account": id, "folder": "Sent"})).unwrap();
    s.selection = vec![copy.clone()];
    s.run("mail.flag", &json!({"due": "nextWeek"})).unwrap();
    file_in(&mut s, mail(&id, "INBOX", 2, "ana@example.org", "<re2@example.org>", &mid), None);
    assert!(kept(&mut s, &copy).flags.flagged);
}

/// No follow-up: the copy isn't flagged. A reply that comes before the copy (or after the flag
/// was cleared) ends the watch, and nothing is flagged or completed. A copy that never comes is
/// let go two months on.
#[test]
fn only_mail_flagged_while_written_is_followed_up() {
    let (mut s, id) = account("follow-up-sent-not");
    let plain = send(&mut s, &id, json!(false));
    let copy = file_in(&mut s, mail(&id, "Sent", 1, "riley@studio.example", &plain, ""), None);
    assert!(!kept(&mut s, &copy).flags.flagged);
    assert!(s.reply_watches.is_empty());

    // Answered before its copy came: never flagged.
    let early = send(&mut s, &id, json!({"due": "none"}));
    file_in(&mut s, mail(&id, "INBOX", 1, "sam@example.org", "<re@example.org>", &early), None);
    assert!(s.reply_watches.is_empty());
    let copy = file_in(&mut s, mail(&id, "Sent", 2, "riley@studio.example", &early, ""), None);
    assert!(!kept(&mut s, &copy).flags.flagged);

    // Flag cleared by hand, then answered: neither flagged nor complete.
    let cleared = send(&mut s, &id, json!({"due": "today"}));
    let copy = file_in(&mut s, mail(&id, "Sent", 3, "riley@studio.example", &cleared, ""), None);
    assert!(kept(&mut s, &copy).flags.flagged);
    s.run("folder.open", &json!({"account": id, "folder": "Sent"})).unwrap();
    s.selection = vec![copy.clone()];
    s.run("mail.flag", &json!({"on": false})).unwrap();
    file_in(&mut s, mail(&id, "INBOX", 2, "sam@example.org", "<re2@example.org>", &cleared), None);
    let m = kept(&mut s, &copy);
    assert!(!m.flags.flagged && !m.flags.follow_up_complete());

    // Never filed: let go once two months have gone by.
    send(&mut s, &id, json!({"due": "tomorrow"}));
    assert_eq!(s.reply_watches.len(), 1);
    s.clock.now = NOW + 62 * 86_400;
    file_in(&mut s, mail(&id, "INBOX", 3, "ana@example.org", "<other@example.org>", ""), None);
    assert!(s.reply_watches.is_empty());
}

/// The sample mailbox files what's sent itself: the copy is flagged at once.
#[test]
fn the_samples_copy_is_flagged_as_its_sent() {
    let mut s = sample_session("follow-up-sent-sample");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "sam@example.org", "subject": "Storyboard", "body": "Notes?", "followUp": {"due": "nextWeek"}})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Sent"})).unwrap();
    let m = s.list.iter().find(|m| m.subject == "Storyboard").cloned().unwrap();
    assert!(m.flags.flagged);
    let next_week = mailcraft_model::dates::FollowUp::NextWeek.due(&s.clock);
    assert_eq!(s.follow_up_due(&m), Some(next_week));
}

/// What `followUp` takes, and refuses before changing anything.
#[test]
fn compose_takes_a_follow_up() {
    let mut s = sample_session("follow-up-compose");
    s.run("mail.new", &json!({})).unwrap();
    let today = mailcraft_model::dates::today(&s.clock);
    s.run("compose.update", &json!({"followUp": {"due": "2026-12-24", "reminder": "2026-12-23"}})).unwrap();
    let f = s.compose.as_ref().and_then(|c| c.follow_up).unwrap();
    assert_eq!(f.due, Some(mailcraft_model::dates::days_from_civil(2026, 12, 24)));
    assert_eq!(f.reminder, Some(s.clock.utc(mailcraft_model::dates::days_from_civil(2026, 12, 23) * 86_400 + 9 * 3600)));
    s.run("compose.update", &json!({"followUp": {"due": "tomorrow"}})).unwrap();
    assert_eq!(s.compose.as_ref().and_then(|c| c.follow_up), Some(crate::SentFollowUp { due: Some(today + 1), reminder: None }));
    for bad in [json!({"followUp": {"due": "soon"}}), json!({"followUp": "tomorrow"}), json!({"followUp": {"reminder": "later"}, "subject": "x"})] {
        assert!(s.run("compose.update", &bad).is_err(), "{bad}");
    }
    assert!(s.compose.as_ref().unwrap().follow_up.is_some() && s.compose.as_ref().unwrap().subject.is_empty(), "refused whole");
    s.run("compose.update", &json!({"followUp": false})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().follow_up, None);
}

/// What's watched comes from the disk: what can't be one is left out as it's read.
#[test]
fn the_watches_read_from_disk_are_sound() {
    let long = "x".repeat(mailcraft_model::organize::MAX_FOLLOW_UP_ID + 1);
    let read: Vec<crate::session::ReplyWatch> = serde_json::from_value(json!([
        {"account": "a", "messageId": "<ok@x>", "followUp": {"due": 20_400}, "since": NOW},
        {"account": "a", "messageId": "<far@x>", "followUp": {"due": i64::MAX}, "since": NOW},
        {"account": "a", "messageId": "<late@x>", "followUp": {"reminder": i64::MIN}, "since": NOW},
        {"account": "a", "messageId": long, "since": NOW},
        {"account": "", "messageId": "<who@x>", "since": NOW},
        {"account": "a", "messageId": "  ", "since": NOW},
    ]))
    .unwrap();
    let kept = crate::session::sound_watches(read);
    assert_eq!(kept.iter().map(|w| w.message_id.as_str()).collect::<Vec<_>>(), ["<ok@x>"]);
}

/// On Exchange the copy's flag, its day and its reminder are the server's, as Outlook sets them
/// on the sent item: they're sent there.
#[test]
fn on_exchange_the_sent_items_flag_is_the_servers() {
    let (mut s, id) = server_account(
        "follow-up-sent-ews",
        json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}),
        &[("INBOX", FolderRole::Inbox), ("Sent Items", FolderRole::Sent)],
    );
    s.prefs.undo_send_secs = 0;
    s.take_jobs();
    let today = mailcraft_model::dates::today(&s.clock);
    let tomorrow = mailcraft_model::dates::day_string(today + 1);
    let mid = send(&mut s, &id, json!({"due": "tomorrow", "reminder": format!("{tomorrow}T10:00")}));
    let copy = file_in(&mut s, mail(&id, "Sent Items", 1, "zoe@contoso.example", &mid, ""), None);
    let ops = flag_ops(&mut s);
    let day = mailcraft_model::FollowUpDay { day: today + 1, at: s.clock.midnight(today + 1) };
    let at = s.clock.utc((today + 1) * 86_400 + 10 * 3600);
    for want in [
        Op::SetFlag { keys: vec![copy.clone()], flag: Flag::Flagged, on: true },
        Op::SetFollowUp { keys: vec![copy.clone()], due: Some(day) },
        Op::SetReminder { keys: vec![copy.clone()], at: Some(at) },
    ] {
        assert!(ops.contains(&want), "{want:?} in {ops:?}");
    }
    assert!(s.prefs.mail_reminders.is_empty(), "the reminder is the server's alone");
}
