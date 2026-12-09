//! A message being written saved in Drafts on its own every few minutes while it changes (issue
//! #327), as Outlook saves items not sent yet, by the session's clock.

use super::*;

/// The drafts in a local account's Drafts, as kept.
fn drafts_kept(s: &Session) -> usize {
    s.store.as_ref().unwrap().load_folder("sample", "Drafts").unwrap().messages.len()
}

/// The clock `secs` on, and the session's work for it done.
fn later(s: &mut Session, secs: i64) {
    s.clock.now += secs;
    s.tick();
}

/// The drafts handed out to be saved: each one's Message-ID.
fn saves(s: &mut Session) -> Vec<String> {
    s.take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            Job::SaveDraft { raw, .. } => Some(mailcraft_mime::written_message_id(&raw)),
            _ => None,
        })
        .collect()
}

fn said(s: &Session) -> Vec<String> {
    s.notices.iter().map(|n| n.text.clone()).collect()
}

/// On this computer: saved every three minutes (Outlook's default) while it changed since, the
/// copy before replaced, nothing said but when it was saved; not when nothing changed, never with
/// the setting off, and at once in step with the setting shortened.
#[test]
fn a_message_being_written_is_saved_on_its_own_every_few_minutes() {
    let mut s = sample_session("autosave-local");
    assert_eq!(s.prefs.save_drafts_minutes, 3, "on, every 3 minutes, as Outlook's");
    let before = drafts_kept(&s);
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ana@soundlab.example", "subject": "Plans", "body": "First"})).unwrap();
    s.tick();
    later(&mut s, 179);
    assert_eq!(drafts_kept(&s), before, "not yet");
    later(&mut s, 1);
    assert_eq!(drafts_kept(&s), before + 1, "saved after three minutes");
    let c = s.compose.clone().unwrap();
    let first = c.draft.clone().expect("its copy");
    assert_eq!(c.saved_at, Some(NOW + 180), "when, for the message to say");
    assert!(!said(&s).iter().any(|n| n == "Draft saved"), "quietly: {:?}", said(&s));
    // Nothing changed since: nothing saved.
    later(&mut s, 180);
    assert_eq!(s.compose.as_ref().and_then(|c| c.draft.clone()), Some(first.clone()), "not saved again");
    // Changed: saved again, in the place of the copy before.
    s.run("compose.update", &json!({"body": "First, then second"})).unwrap();
    later(&mut s, 180);
    let second = s.compose.as_ref().and_then(|c| c.draft.clone()).unwrap();
    assert_ne!(second, first);
    assert_eq!(drafts_kept(&s), before + 1, "replaced, not added");
    assert_eq!(s.compose.as_ref().and_then(|c| c.saved_at), Some(NOW + 540));
    // Off: never.
    s.run("options.saveDrafts", &json!({"minutes": 0})).unwrap();
    s.run("compose.update", &json!({"body": "Third"})).unwrap();
    later(&mut s, 3600);
    assert_eq!(s.compose.as_ref().and_then(|c| c.draft.clone()), Some(second.clone()), "off");
    // Every ten minutes, then every minute: a minute on, it's saved.
    s.run("options.saveDrafts", &json!({"minutes": 10})).unwrap();
    later(&mut s, 1);
    s.run("options.saveDrafts", &json!({"minutes": 1})).unwrap();
    later(&mut s, 1);
    assert_eq!(s.compose.as_ref().and_then(|c| c.draft.clone()), Some(second.clone()), "a minute isn't up yet");
    later(&mut s, 60);
    assert_ne!(s.compose.as_ref().and_then(|c| c.draft.clone()), Some(second), "saved a minute on");
    assert!(matches!(s.run("options.saveDrafts", &json!({"minutes": 100})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("options.saveDrafts", &json!({"minutes": -1})), Err(CmdError::Params(_))));
    s.run("compose.discard", &json!({})).unwrap();

    // A reply as MailCraft made it, nothing written in it: not saved.
    let kept = drafts_kept(&s);
    let k = key_of(&s, "Your proof for the festival poster is ready");
    s.run("list.open", &k).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    later(&mut s, 120);
    later(&mut s, 120);
    assert_eq!(drafts_kept(&s), kept, "nothing written: nothing saved");
    assert!(s.compose.as_ref().is_some_and(|c| c.saved_at.is_none()));
}

/// On a server: saved there quietly (no notice of the save, nor of where it went when the server
/// couldn't be reached); never while a save of it is still on its way, so it stays one draft; not
/// while it's being sent; each message being written in its turn; a failure said once.
#[test]
fn a_message_saved_on_its_own_says_so_in_the_message_alone() {
    let (mut s, id) = server_account("autosave-server", json!({"email": "zoe@example.org", "password": "pw"}), &[("Drafts", FolderRole::Drafts)]);
    s.take_jobs();
    s.run("mail.new", &json!({"account": id})).unwrap();
    s.run("compose.update", &json!({"to": "ann@example.org", "subject": "Plans", "body": "One"})).unwrap();
    s.tick();
    later(&mut s, 180);
    let first = saves(&mut s);
    assert_eq!(first.len(), 1, "saved");
    // Changed while that save is on its way: not saved again until it's done.
    s.run("compose.update", &json!({"body": "One two"})).unwrap();
    later(&mut s, 180);
    assert!(saves(&mut s).is_empty(), "one save at a time");
    s.apply(Event::DraftSaved { account: id.clone(), message_id: first[0].clone(), error: None });
    s.apply(Event::DraftNotice {
        account: id.clone(),
        message: "the draft is kept on this computer; it goes to Drafts when the account connects".into(),
    });
    assert!(said(&s).is_empty(), "nothing said: {:?}", said(&s));
    assert_eq!(s.compose.as_ref().and_then(|c| c.saved_at), Some(NOW + 360));
    // Its next look saves what changed, as the same draft (none of it listed on the server).
    later(&mut s, 180);
    assert_eq!(saves(&mut s), first, "the same draft");
    s.apply(Event::DraftSaved { account: id.clone(), message_id: first[0].clone(), error: None });
    // Save draft is said, and so is where the draft went.
    s.run("compose.update", &json!({"body": "One two three"})).unwrap();
    s.save_draft().unwrap();
    assert_eq!(saves(&mut s), first);
    s.apply(Event::DraftSaved { account: id.clone(), message_id: first[0].clone(), error: None });
    s.apply(Event::DraftNotice {
        account: id.clone(),
        message: "the draft is kept on this computer; it goes to Drafts when the account connects".into(),
    });
    assert_eq!(said(&s), ["Draft saved", "zoe@example.org: the draft is kept on this computer; it goes to Drafts when the account connects"]);
    s.notices.clear();

    // Kept nowhere: said, once.
    for n in 0..3 {
        s.run("compose.update", &json!({"body": format!("Four {n}")})).unwrap();
        later(&mut s, 180);
        let mid = saves(&mut s);
        assert_eq!(mid.len(), 1);
        s.apply(Event::DraftSaved { account: id.clone(), message_id: mid[0].clone(), error: Some("disk full".into()) });
    }
    assert_eq!(said(&s), ["The draft couldn't be kept: disk full"], "once");
    s.notices.clear();
    // Kept again: a failure after that is said again.
    s.run("compose.update", &json!({"body": "Five"})).unwrap();
    later(&mut s, 180);
    let mid = saves(&mut s);
    s.apply(Event::DraftSaved { account: id.clone(), message_id: mid[0].clone(), error: None });
    s.run("compose.update", &json!({"body": "Six"})).unwrap();
    later(&mut s, 180);
    let mid = saves(&mut s);
    s.apply(Event::DraftSaved { account: id.clone(), message_id: mid[0].clone(), error: Some("disk full".into()) });
    assert_eq!(said(&s), ["The draft couldn't be kept: disk full"]);

    // Two being written: each saved.
    s.run("compose.update", &json!({"body": "Seven"})).unwrap();
    s.run("mail.new", &json!({"account": id})).unwrap();
    s.run("compose.update", &json!({"to": "bo@example.org", "subject": "Other", "body": "Another"})).unwrap();
    assert_eq!(s.composes.len(), 1, "the first set aside");
    later(&mut s, 180);
    later(&mut s, 180);
    assert_eq!(saves(&mut s).len(), 2, "both");

    // Being sent: not saved.
    s.run("compose.update", &json!({"body": "Another, and more"})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    s.take_jobs();
    assert!(s.compose.is_none() || s.compose.as_ref().is_some_and(|c| c.sending));
    if let Some(c) = s.composes.first_mut() {
        c.sending = true;
        c.body.push_str(" changed");
    }
    later(&mut s, 180);
    later(&mut s, 180);
    assert!(saves(&mut s).is_empty(), "nothing being sent is saved");
}
