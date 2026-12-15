//! Engine tests: Undo Send (issue #135). A message sent waits in the Outbox for the seconds set,
//! and can be taken back into the form as it was written; then it goes as Delay Delivery's do.

use super::*;

fn session(name: &str, wait: u64) -> Session {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap();
    s.run("options.undoSend", &json!({"seconds": wait})).unwrap();
    s.take_jobs();
    s
}

fn write(s: &mut Session, subject: &str) {
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@example.org", "subject": subject, "body": "Hello Ann"})).unwrap();
}

#[test]
fn a_message_sent_waits_and_can_be_taken_back() {
    let mut s = session("undo-send", 10);
    write(&mut s, "Quote");
    let sent = s.run("compose.send", &json!({})).unwrap();
    assert_eq!(sent["undo"], true);
    assert!(s.compose.is_none(), "the form closes as it's sent");
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::Send { .. })), "not sent yet");
    assert_eq!(s.outbox.first().map(|(_, i)| i.not_before), Some(NOW + 10), "waiting in the Outbox");
    assert_eq!(s.undo_holds().count(), 1);
    assert!(!s.notices.iter().any(|n| n.text.starts_with("It will be sent")), "said by the Undo bar, not a notice");

    // Undo: back in the form as it was written, out of the Outbox.
    s.run("outbox.undoSend", &json!({})).unwrap();
    let c = s.compose.as_ref().expect("open again");
    assert_eq!(c.subject, "Quote");
    assert!(c.to.contains("ann@example.org"), "{}", c.to);
    assert!(c.body.contains("Hello Ann") && !c.sending);
    assert!(s.outbox.is_empty() && s.undo_holds().count() == 0);
    assert!(s.run("outbox.undoSend", &json!({})).is_err(), "nothing left to undo");

    // Sent again and left alone: it goes once its time comes, and can't be undone then.
    s.run("compose.send", &json!({})).unwrap();
    s.set_clock(NOW + 5, 0);
    s.tick();
    assert!(s.take_jobs().is_empty(), "still waiting");
    s.set_clock(NOW + 11, 0);
    s.tick();
    assert_eq!(s.take_jobs().iter().filter(|j| matches!(j, Job::FlushOutbox { .. })).count(), 1);
    assert_eq!(s.undo_holds().count(), 0);
    assert!(s.run("outbox.undoSend", &json!({})).is_err(), "it has gone");
    assert_eq!(s.outbox.len(), 1, "left to go");
}

/// Found in GHSA-j6hp-9m89-5m2c's thirty-sixth review: with none named, the newest was the one to be
/// undone, gone or not, and the question to an AI agent's user named it.
#[test]
fn the_newest_that_can_be_undone_is_named() {
    let mut s = session("undo-send-named", 30);
    write(&mut s, "First");
    s.run("compose.send", &json!({})).unwrap();
    s.run("options.undoSend", &json!({"seconds": 5})).unwrap();
    write(&mut s, "Second");
    s.run("compose.send", &json!({})).unwrap();
    let named = |s: &Session| s.undo_hold(None).map(|h| h.compose.subject.clone());
    assert_eq!(named(&s).as_deref(), Some("Second"));
    s.set_clock(NOW + 6, 0);
    assert_eq!(named(&s).as_deref(), Some("First"));
    s.run("outbox.undoSend", &json!({})).unwrap();
    assert_eq!(s.compose.as_ref().map(|c| c.subject.as_str()), Some("First"));
}

/// Found in GHSA-j6hp-9m89-5m2c's twenty-seventh review: a message saved as a draft, sent
/// unchanged and taken back with Undo counted as one nothing was written in, its draft gone as
/// it was sent: the next New mail dropped it, with no copy left. So did one whose account was
/// removed, and a reply sent as it was made that the server refused.
#[test]
fn a_message_taken_back_is_never_dropped_by_the_next() {
    let mut s = session("undo-send-kept", 10);
    write(&mut s, "Quote");
    s.run("compose.saveDraft", &json!({})).unwrap();
    let mid = s.compose.as_ref().unwrap().draft_id.clone();
    s.apply(Event::DraftSaved { account: s.accounts[0].config.id.clone(), message_id: mid, error: None });
    assert!(!s.compose_written(), "as Drafts has it");
    s.run("compose.send", &json!({})).unwrap();
    let id = s.run("outbox.undoSend", &json!({})).unwrap()["compose"].as_u64().unwrap();
    assert!(s.compose_written() && s.compose.as_ref().is_some_and(|c| c.saved_at.is_none()), "no copy has it");
    s.run("mail.new", &json!({})).unwrap();
    assert!(s.composes.iter().any(|c| c.id == id && c.subject == "Quote"), "set aside, not lost");

    // Saved on its way as it's sent: the save said done later isn't of this one.
    let mut s = session("undo-send-kept-saving", 10);
    write(&mut s, "Quote");
    s.run("compose.saveDraft", &json!({})).unwrap();
    let mid = s.compose.as_ref().unwrap().draft_id.clone();
    s.run("compose.send", &json!({})).unwrap();
    s.run("outbox.undoSend", &json!({})).unwrap();
    s.apply(Event::DraftSaved { account: s.accounts[0].config.id.clone(), message_id: mid, error: None });
    assert!(s.compose_written());

    // Edited from the Outbox: kept as well.
    s.run("compose.send", &json!({})).unwrap();
    s.run("folder.outbox", &json!({})).unwrap();
    let key = s.list.first().map(|m| m.key.to_id()).unwrap();
    s.run("outbox.edit", &json!({"key": key})).unwrap();
    assert!(s.compose_written());

    // Its account removed, and Drafts with it.
    let mut s = session("undo-send-kept-removed", 0);
    write(&mut s, "Quote");
    s.run("compose.saveDraft", &json!({})).unwrap();
    let c = s.compose.clone().unwrap();
    s.apply(Event::DraftSaved { account: c.account.clone(), message_id: c.draft_id.clone(), error: None });
    assert!(!s.compose_written());
    s.run("account.remove", &json!({"account": c.account})).unwrap();
    assert!(s.compose_written(), "nothing has it now");

    // Sent as it was made (a reply with nothing added), and refused: back, and kept.
    let mut s = session("undo-send-kept-refused", 0);
    write(&mut s, "Quote");
    let id = s.compose.as_ref().unwrap().id;
    s.compose.as_mut().unwrap().mark_made();
    s.run("compose.send", &json!({})).unwrap();
    s.run("compose.close", &json!({})).unwrap();
    let account = s.accounts[0].config.id.clone();
    s.apply(Event::SendFailed { account, id, error: "refused".into() });
    s.run("mail.new", &json!({})).unwrap();
    assert!(s.composes.iter().any(|c| c.id == id && c.subject == "Quote"), "not lost");
}

/// Off (as it starts), mail goes at once; a message given its own later time (Delay Delivery)
/// waits for that, with no Undo; the wait is 0 to 60 seconds.
#[test]
fn off_and_delay_delivery_are_as_they_were() {
    let mut s = session("undo-send-off", 0);
    write(&mut s, "Now");
    s.run("compose.send", &json!({})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::Send { .. })), "sent at once");
    assert!(s.outbox.is_empty());

    s.run("options.undoSend", &json!({"seconds": 20})).unwrap();
    write(&mut s, "Tomorrow");
    s.run("compose.update", &json!({"sendAfter": NOW + 86_400})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    assert_eq!(s.outbox.first().map(|(_, i)| i.not_before), Some(NOW + 86_400));
    assert_eq!(s.undo_holds().count(), 0, "Delay Delivery's own time, no Undo");
    assert!(s.run("options.undoSend", &json!({"seconds": 61})).is_err());
    assert!(s.run("options.undoSend", &json!({"seconds": -1})).is_err());
    assert_eq!(s.prefs.undo_send_secs, 20);
}

/// Closing while a message waits to be undone: it goes now rather than at the next start.
#[test]
fn closing_lets_a_waiting_message_go() {
    let mut s = session("undo-send-close", 30);
    write(&mut s, "Before closing");
    s.run("compose.send", &json!({})).unwrap();
    s.take_jobs();
    assert!(s.release_undo_holds());
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::FlushOutbox { .. })), "asked to go");
    assert_eq!(s.outbox.first().map(|(_, i)| i.not_before), Some(NOW));
    assert_eq!(s.undo_holds().count(), 0);
    assert!(!s.release_undo_holds(), "nothing more to let go");
}

/// Found in GHSA-h8qq-2hj9-h9vg's thirty-fifth review: sent with Send now while it waited, a message could
/// still be taken back, on its way or gone.
#[test]
fn a_message_sent_now_cant_be_taken_back() {
    for went in [false, true] {
        let mut s = session("undo-send-now", 30);
        write(&mut s, "Quote");
        s.run("compose.send", &json!({})).unwrap();
        let (account, id) = s.outbox.first().map(|(a, i)| (a.clone(), i.id)).unwrap();
        let key = s.outbox_summaries()[0].key.clone();
        s.run("outbox.send", &json!({"key": key.to_id()})).unwrap();
        if went {
            s.apply(Event::Sent { account, id });
        }
        assert_eq!(s.undo_holds().count(), 0);
        let refused = s.run("outbox.undoSend", &json!({"id": id})).unwrap_err().to_string();
        assert!(refused.contains("already gone"), "{refused}");
        assert!(s.compose.is_none());
        assert_eq!(s.outbox.len(), usize::from(!went), "left to go");
    }
}

/// Taken back, corrected and sent again, it's a message of its own: how the first went, were it
/// on its way after all, isn't said of it.
#[test]
fn a_message_taken_back_goes_as_corrected() {
    let mut s = session("undo-send-corrected", 10);
    write(&mut s, "Quote");
    s.run("compose.send", &json!({})).unwrap();
    let (account, first) = s.outbox.first().map(|(a, i)| (a.clone(), i.id)).unwrap();
    let again = s.run("outbox.undoSend", &json!({})).unwrap()["compose"].as_u64().unwrap();
    s.apply(Event::Sent { account: account.clone(), id: first });
    assert_eq!(s.compose.as_ref().map(|c| c.id), Some(again), "still open");
    s.run("compose.update", &json!({"subject": "Quote, corrected"})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    s.apply(Event::Sent { account, id: first });
    assert_eq!(s.outbox_summaries().iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["Quote, corrected"]);
    assert!(s.outbox[0].1.id != first);
}

/// Found in GHSA-h8qq-2hj9-h9vg's thirty-sixth review: with none named, the newest was taken even once
/// it had been sent with Send now, and the one before it lost its Undo.
#[test]
fn undo_takes_the_newest_that_can_be() {
    let mut s = session("undo-send-newest", 30);
    for subject in ["First", "Second"] {
        write(&mut s, subject);
        s.run("compose.send", &json!({})).unwrap();
    }
    let second = s.outbox_summaries().into_iter().find(|m| m.subject == "Second").unwrap().key;
    s.run("outbox.send", &json!({"key": second.to_id()})).unwrap();
    s.run("outbox.undoSend", &json!({})).unwrap();
    assert_eq!(s.compose.as_ref().map(|c| c.subject.as_str()), Some("First"));
    let gone = s.run("outbox.undoSend", &json!({})).unwrap_err().to_string();
    assert!(gone.contains("already gone"), "{gone}");
    let none = s.run("outbox.undoSend", &json!({})).unwrap_err().to_string();
    assert!(none.contains("no message to undo"), "{none}");
}

/// Sent while its draft was still being saved, and taken back: that save, said done, is of no
/// message any more, and the one taken back is saved on its own as any other, what comes of it
/// said (found in the thirty-sixth review).
#[test]
fn a_message_taken_back_is_saved_again() {
    let drafts = [("Drafts", mailcraft_model::FolderRole::Drafts)];
    let (mut s, account) = server_account("undo-send-saving", json!({"email": "zoe@example.org", "password": "pw"}), &drafts);
    s.run("options.undoSend", &json!({"seconds": 10})).unwrap();
    write(&mut s, "Quote");
    s.run("compose.saveDraft", &json!({})).unwrap();
    let saved = |s: &mut Session| s.take_jobs().iter().any(|j| matches!(j, Job::SaveDraft { .. }));
    assert!(saved(&mut s));
    let mid = s.compose.as_ref().unwrap().draft_id.clone();
    s.compose.as_mut().unwrap().autosave.failed = true;
    s.run("compose.send", &json!({})).unwrap();
    s.run("outbox.undoSend", &json!({})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert_eq!((&c.on_its_way, c.saves, &c.saved_as, c.saved_at, c.autosave.failed), (&None, 0, &None, None, false));
    s.apply(Event::DraftSaved { account: account.clone(), message_id: mid, error: None });
    s.run("compose.update", &json!({"body": "Hello again"})).unwrap();
    s.tick();
    assert!(!saved(&mut s), "not yet");
    s.set_clock(NOW + 181, 0);
    s.tick();
    assert!(saved(&mut s), "saved on its own");
    // Closed with that save on its way, and both it and the one closing it made failing: it's
    // open again.
    let mid = s.compose.as_ref().unwrap().draft_id.clone();
    s.run("compose.close", &json!({"save": true})).unwrap();
    assert!(s.compose.is_none());
    s.apply(Event::DraftSaved { account: account.clone(), message_id: mid.clone(), error: Some("no room".into()) });
    s.apply(Event::DraftSaved { account, message_id: mid, error: Some("no room".into()) });
    assert!(s.all_composes().any(|c| c.subject == "Quote"), "nothing lost: {:?}", s.notices.last());
}

/// Taken out of the Outbox to be changed, or deleted there, a message has no Undo left: it opened
/// a second copy, to be sent as well (found in the thirty-sixth review).
#[test]
fn a_message_out_of_the_outbox_has_no_undo() {
    for delete in [false, true] {
        let mut s = session("undo-send-out", 30);
        write(&mut s, "Quote");
        s.run("compose.send", &json!({})).unwrap();
        s.run("folder.outbox", &json!({})).unwrap();
        let key = s.list[0].key.to_id();
        if delete {
            s.run("list.select", &json!({"key": key})).unwrap();
            s.run("mail.delete", &json!({})).unwrap();
        } else {
            s.run("outbox.edit", &json!({"key": key})).unwrap();
        }
        assert!(s.outbox.is_empty());
        assert_eq!(s.undo_holds().count(), 0, "{delete}");
        assert!(s.run("outbox.undoSend", &json!({})).is_err());
        assert_eq!(s.all_composes().count(), usize::from(!delete));
    }
}

/// One that can't be taken out of the Outbox still goes: it keeps its Undo, and is watched for a
/// reply, as it was (found in the thirty-sixth review).
#[test]
fn a_message_that_stays_in_the_outbox_keeps_its_undo() {
    let mut s = Session::open(Some(mailcraft_store::Store::failing()), mailcraft_model::dates::Clock::new(NOW, 0));
    s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap();
    s.run("options.undoSend", &json!({"seconds": 30})).unwrap();
    write(&mut s, "Quote");
    s.run("compose.update", &json!({"followUp": {"due": "tomorrow"}})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    let stays = |s: &Session| (s.undo_holds().count(), s.reply_watches.len(), s.outbox.len(), s.compose.is_none());
    assert_eq!(stays(&s), (1, 1, 1, true));
    s.run("folder.outbox", &json!({})).unwrap();
    let key = s.list[0].key.to_id();
    let id = s.outbox[0].1.id;
    s.store.as_ref().unwrap().fail(None, Some(&format!("outbox/{id}.json|outbox/{id}.eml|outbox/{id}.gone")));
    for (command, params) in [("outbox.undoSend", json!({})), ("outbox.edit", json!({"key": key}))] {
        let r = s.run(command, &params);
        assert!(matches!(r, Err(CmdError::Failed(_))), "{command}: {r:?}");
        assert_eq!(stays(&s), (1, 1, 1, true), "{command}");
    }
    s.store.as_ref().unwrap().fail(None, None);
    s.run("outbox.undoSend", &json!({})).unwrap();
    assert_eq!(stays(&s), (0, 0, 0, false));
}
