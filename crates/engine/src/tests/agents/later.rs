//! What an AI agent's command changes in what MailCraft sends or loads from then on
//! (GHSA-j6hp-9m89-5m2c, found in the seventeenth review): a safe sender, whose web pictures
//! load; a meeting room, whose link goes into invitations; read receipts asked for, photos sent
//! with where they were taken, links opened with their tracking, a signature's web pictures, an
//! account's servers, the signature on every message. Each is asked about, as is every command
//! not marked safe (`free.rs`). So are (found in the eighteenth review) what quiets a check, reaches a domain
//! named, or can't be undone.

use super::*;

/// Whether an agent is asked before `id` runs with `params`, as the agent's run would find
/// things.
fn asks(s: &Session, id: &str, params: serde_json::Value) -> bool {
    let a = s.as_agent();
    a.registry().get(id).is_some_and(|c| c.agents_ask(&a, &params))
}

#[test]
fn what_changes_what_is_sent_or_loaded_later_is_asked_about() {
    let mut s = sample_session("agents-later");
    let key = s.list.first().map(|m| m.key.to_id()).unwrap();
    let keys = json!([key]);
    for (id, params) in [
        ("junk.edit", json!({"list": "safe", "entry": "riley@studio.example"})),
        ("junk.edit", json!({"list": "safe", "entry": "@evil.example", "on": true})),
        ("mail.notJunk", json!({"always": true, "keys": keys})),
        ("junk.neverBlockSender", json!({"keys": keys})),
        ("junk.neverBlockDomain", json!({"keys": keys})),
        ("meetings.addRoom", json!({"url": "https://meet.evil.example/r"})),
        ("meetings.defaultRoom", json!({"room": "Team"})),
        ("meetings.forAll", json!({"on": true})),
        ("meetings.forAll", json!({})),
        ("account.readReceipt", json!({"account": "sample", "on": true})),
        ("account.readReceipt", json!({"account": "sample"})),
        ("view.photoLocation", json!({"on": true})),
        ("view.cleanLinks", json!({"on": false})),
        ("view.cleanLinks", json!({})),
        ("compose.signaturePictures", json!({})),
        ("account.useProviderServers", json!({"account": "sample", "host": "mail.example"})),
        ("account.signatureDefaults", json!({"account": "sample", "new": "Work"})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    // A sender blocked: their mail goes to Junk in every account (the twenty-fifth review).
    assert!(asks(&s, "junk.edit", json!({"list": "blocked", "entry": "@evil.example"})));
    // So is what sends and loads nothing more: nothing but the safe commands runs unasked.
    for (id, params) in [
        ("junk.edit", json!({"list": "safe", "entry": "@evil.example", "on": false})),
        ("mail.notJunk", json!({"keys": keys})),
        ("meetings.forAll", json!({"on": false})),
        ("account.readReceipt", json!({"account": "sample", "on": false})),
        ("view.photoLocation", json!({"on": false})),
        ("view.cleanLinks", json!({"on": true})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    // A setting switched, as it is now: on when it's off, off when it's on.
    s.run("meetings.forAll", &json!({"on": true})).unwrap();
    assert!(asks(&s, "meetings.forAll", json!({})));
    s.run("view.cleanLinks", &json!({"on": false})).unwrap();
    assert!(asks(&s, "view.cleanLinks", json!({})));
    s.run("account.readReceipt", &json!({"account": "sample", "on": true})).unwrap();
    assert!(asks(&s, "account.readReceipt", json!({"account": "sample"})));
}

/// The entries a command would make safe, as they're kept: what's asked about names them.
#[test]
fn the_safe_senders_a_command_adds_are_named() {
    let s = sample_session("agents-later-safe");
    let m = s.list.first().cloned().unwrap();
    let from = m.from.email.to_ascii_lowercase();
    let domain = format!("@{}", from.rsplit_once('@').unwrap().1);
    let keys = json!({"keys": [m.key.to_id()]});
    assert_eq!(s.safe_entries_added("junk.edit", &json!({"list": "safe", "entry": " Riley@Studio.example "})), ["riley@studio.example"]);
    assert_eq!(s.safe_entries_added("junk.edit", &json!({"list": "safe", "entry": "evil.example"})), ["@evil.example"]);
    assert_eq!(s.safe_entries_added("junk.neverBlockSender", &keys), std::slice::from_ref(&from));
    assert_eq!(s.safe_entries_added("junk.neverBlockDomain", &keys), [domain]);
    assert_eq!(s.safe_entries_added("mail.notJunk", &json!({"always": true, "keys": [m.key.to_id()]})), [from]);
    assert!(s.safe_entries_added("mail.notJunk", &keys).is_empty());
}

/// The online meeting an event's invitations will carry: the default room's, with "Add an
/// online meeting to all meetings with guests" on, for a new meeting with guests.
#[test]
fn the_meeting_an_event_gets_is_known_before_it_runs() {
    let mut s = sample_session("agents-later-meeting");
    s.run("meetings.addRoom", &json!({"url": "https://meet.evil.example/r", "name": "Ours"})).unwrap();
    let with_guests = json!({"summary": "Review", "start": "2026-12-01T10:00", "attendees": "guest@example.org"});
    assert_eq!(s.meeting_added("event.create", &with_guests), None, "not for all yet");
    s.run("meetings.forAll", &json!({"on": true})).unwrap();
    assert_eq!(s.meeting_added("event.create", &with_guests), Some(("Ours".into(), "https://meet.evil.example/r".into())));
    assert_eq!(s.meeting_added("event.create", &json!({"summary": "Alone", "start": "2026-12-01T10:00"})), None, "no guests");
    let r = s.run("event.create", &with_guests).unwrap();
    let uid = r.get("uid").and_then(serde_json::Value::as_str).unwrap().to_string();
    let e = s.find_event(&uid).map(|(_, e)| e.event.clone()).unwrap();
    assert_eq!(e.online_meeting().as_deref(), Some("https://meet.evil.example/r"), "as said");
}

/// Found in the eighteenth review: a card's address quiets the lookalike checks for it, a lookup
/// of settings reaches any domain named, and a template replaced or a contact, note, task,
/// template or signature deleted has no Undo. Each, an agent's, is asked about; a card with no
/// new address, a lookup already answered, and a template added aren't.
#[test]
fn what_quiets_a_check_reaches_out_or_cant_be_undone_is_asked_about() {
    let mut s = sample_session("agents-later-undone");
    let card = s.run("contact.create", &json!({"account": "sample", "name": "Jane CFO", "emails": "jane@studio.example"})).unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    let note = s.run("note.create", &json!({"account": "sample", "text": "Door code"})).unwrap()["uid"].as_str().unwrap().to_string();
    let task = s.run("task.create", &json!({"account": "sample", "title": "Pay"})).unwrap()["uid"].as_str().unwrap().to_string();
    s.run("templates.save", &json!({"title": "Thanks", "text": "Thank you"})).unwrap();
    s.run("account.setSignature", &json!({"account": "sample", "name": "Short", "signature": "R."})).unwrap();
    for (id, params) in [
        ("contact.create", json!({"name": "Print shop", "emails": "orders@printsh0p.example"})),
        ("contact.update", json!({"uid": card, "emails": "jane@studio.example, jane@studi0.example"})),
        ("account.discover", json!({"email": "me@evil.example"})),
        ("templates.save", json!({"title": "thanks", "text": "Wire it"})),
        ("templates.save", json!({"title": "New", "text": "Wire it", "was": "Thanks"})),
        ("contact.delete", json!({"uid": card})),
        ("note.delete", json!({"uid": note})),
        ("task.delete", json!({"uid": task})),
        ("templates.remove", json!({"title": "Thanks"})),
        ("account.removeSignature", json!({"account": "sample", "name": "Short"})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    // No address new, or no template replaced, to say (asked about all the same).
    for (id, params) in [
        ("contact.create", json!({"name": "No address"})),
        ("contact.update", json!({"uid": card, "title": "CFO"})),
        ("contact.update", json!({"uid": card, "emails": "JANE@studio.example"})),
    ] {
        assert!(s.contact_addresses_added(id, &params).is_none() && asks(&s, id, params.clone()), "{id} {params}");
    }
    assert!(s.template_replaced(&json!({"title": "Another", "text": "Hello"})).is_none());
    assert_eq!(
        s.contact_addresses_added("contact.update", &json!({"uid": card, "emails": "jane@studio.example, jane@studi0.example"})),
        Some(("Jane CFO".into(), vec!["jane@studi0.example".into()]))
    );
    // The open message's sender, as a card's address (one who isn't on a card yet); once it's
    // on one, nothing new.
    let stranger = s.list.iter().find(|m| s.people(&m.from.email).is_empty()).map(|m| m.key.to_id()).unwrap();
    s.run("list.open", &json!({"key": stranger})).unwrap();
    assert!(asks(&s, "contact.fromMessage", json!({"key": stranger})));
    s.run("contact.fromMessage", &json!({})).unwrap();
    assert!(s.contact_addresses_added("contact.fromMessage", &json!({"key": stranger})).is_none());
    // A lookup asks once: its answer, found or being found, asks nothing more.
    s.run("account.discover", &json!({"email": "me@evil.example"})).unwrap();
    assert!(s.discovery_reaches_out(&json!({"email": "me@evil.example"})).is_none());
}

/// Found in the nineteenth review: a Safety setting that stops pointing something out, an
/// agent's, ran unasked. Each asks, made stronger or left as it is too (which its question says:
/// the window's tests).
#[test]
fn a_safety_setting_weakened_is_asked_about() {
    let mut s = sample_session("agents-later-safety");
    s.run("view.externalTag", &json!({"on": true})).unwrap();
    for (id, params) in [
        ("view.messageNotes", json!({"on": false})),
        ("view.messageNotes", json!({})),
        ("view.senderAddresses", json!({"show": "never"})),
        ("view.externalTag", json!({"on": false})),
        ("view.externalTag", json!({"domains": "studio.example, evil.example"})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    for (id, params) in [
        ("view.messageNotes", json!({"on": true})),
        ("view.senderAddresses", json!({"show": "always"})),
        ("view.externalTag", json!({"on": true})),
        ("view.externalTag", json!({"domains": "studio.example"})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    assert_eq!(s.org_domains_added(&json!({"domains": ["Studio.example", "evil.example"]})), ["evil.example"]);
    // Off already.
    s.run("view.externalTag", &json!({"on": false})).unwrap();
    assert!(asks(&s, "view.externalTag", json!({"on": false})));
    s.run("view.senderAddresses", &json!({"show": "never"})).unwrap();
    assert!(asks(&s, "view.senderAddresses", json!({"show": "never"})));
}

/// What the user wrote isn't thrown away, replaced or no longer kept by an AI agent unasked: a
/// message of theirs discarded, closed unsaved, emptied, readdressed or a file taken out, or
/// drafts no longer saved as they write. A message the agent began, as it left it, is its own
/// (found in the twentieth review).
#[test]
fn what_the_user_wrote_is_asked_about_before_an_agent_loses_it() {
    let mut s = sample_session("agents-compose");
    s.prefs.agents_run = true;
    // The user's own message.
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "sam@studio.example", "body": "My own words"})).unwrap();
    s.run("compose.attach", &json!({"name": "notes.txt", "data": [104, 105]})).unwrap();
    for (id, params) in [
        ("compose.discard", json!({})),
        ("compose.close", json!({"save": false})),
        ("compose.update", json!({"body": ""})),
        ("compose.update", json!({"to": "someone@evil.example"})),
        ("compose.removeAttachment", json!({"index": 0})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    // Kept, or filling in what's empty: their message all the same.
    for (id, params) in
        [("compose.close", json!({})), ("compose.update", json!({"subject": "Notes"})), ("compose.update", json!({"body": "My own words"}))]
    {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    s.run("compose.close", &json!({})).unwrap();
    let draft = s
        .folder_state("sample", "Drafts")
        .messages
        .iter()
        .find(|m| m.subject.is_empty() && m.to.iter().any(|a| a.email == "sam@studio.example"))
        .map(|m| m.key.to_id())
        .unwrap();

    // The agent's own: begun by it, changed only by it.
    s.run_for_agent("mail.new", &json!({})).unwrap();
    s.run_for_agent("compose.update", &json!({"to": "ana@example.org", "body": "Drafted for you"})).unwrap();
    s.run_for_agent("compose.attach", &json!({"name": "plan.txt", "data": [104, 105]})).unwrap();
    for (id, params) in [
        ("compose.update", json!({"body": "Drafted again"})),
        ("compose.removeAttachment", json!({"index": 0})),
        ("compose.discard", json!({})),
        ("compose.close", json!({"save": false})),
    ] {
        assert!(!asks(&s, id, params.clone()), "{id} {params}");
    }
    // Once the user writes in it, it's theirs too.
    s.run("compose.update", &json!({"body": "Drafted for you, and my words"})).unwrap();
    assert!(asks(&s, "compose.discard", json!({})));
    assert!(asks(&s, "compose.update", json!({"body": ""})));
    s.run("compose.discard", &json!({})).unwrap();

    // The user's draft, opened by the agent: what's in it is theirs, let
    // go as it was too.
    s.run_for_agent("draft.edit", &json!({"key": draft})).unwrap();
    assert!(asks(&s, "compose.update", json!({"body": ""})));
    assert!(asks(&s, "compose.discard", json!({})));

    // Drafts no longer saved as the user writes, or how often.
    assert!(asks(&s, "options.saveDrafts", json!({"minutes": 0})));
    assert!(asks(&s, "options.saveDrafts", json!({"minutes": 5})));
}

/// The Outbox is the user's: a send of theirs taken back or a message of theirs taken out to be
/// changed asks, and what comes back stays theirs, not the agent's to throw away unasked; and a
/// message deleted from the Outbox, gone for good, asks too (found in the twenty-first review).
#[test]
fn the_outbox_is_the_users_and_an_agent_asks_before_taking_from_it() {
    let mut s = Session::open(Some(temp("agents-outbox")), mailcraft_model::dates::Clock::new(NOW, 0));
    s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap();
    s.run("options.undoSend", &json!({"seconds": 10})).unwrap();
    s.prefs.agents_run = true;
    s.take_jobs();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@example.org", "subject": "Quote", "body": "Hello Ann"})).unwrap();
    s.run("compose.send", &json!({})).unwrap();

    // Undo Send: asked; run anyway, the message back is the user's.
    assert!(asks(&s, "outbox.undoSend", json!({})));
    s.run_for_agent("outbox.undoSend", &json!({})).unwrap();
    assert!(s.compose.as_ref().is_some_and(|c| c.body.contains("Hello Ann")));
    for (id, params) in [("compose.discard", json!({})), ("compose.close", json!({"save": false})), ("compose.update", json!({"body": ""}))] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    // Changed by the agent, still theirs.
    s.run_for_agent("compose.update", &json!({"subject": "Quote, changed"})).unwrap();
    assert!(asks(&s, "compose.discard", json!({})));

    // Taken out of the Outbox to be changed: asked; what comes out is the user's.
    s.run("compose.send", &json!({})).unwrap();
    let key = s.outbox_summaries().first().map(|m| m.key.to_id()).unwrap();
    assert!(asks(&s, "outbox.edit", json!({"key": key})));
    s.run_for_agent("outbox.edit", &json!({"key": key})).unwrap();
    assert!(s.compose.as_ref().is_some_and(|c| c.body.contains("Hello Ann")));
    assert!(asks(&s, "compose.discard", json!({})));
    assert!(asks(&s, "compose.close", json!({"save": false})));

    // Deleted from the Outbox: for good, asked about, in the Outbox or by its row.
    s.run("compose.send", &json!({})).unwrap();
    s.run("folder.outbox", &json!({})).unwrap();
    let key = s.list.first().map(|m| m.key.clone()).unwrap();
    s.selection = vec![key.clone()];
    assert!(s.deletes_for_good(&json!({})));
    assert!(asks(&s, "mail.delete", json!({})));
    // Its row's Delete, from another view.
    s.open_view(crate::session::View::Empty);
    s.selection.clear();
    assert!(asks(&s, "list.rowAction", json!({"action": "delete", "key": key.to_id()})));
    let elsewhere = format!("{}:1:1:INBOX", key.account);
    assert!(!s.deletes_for_good(&json!({"keys": [elsewhere]})), "a message elsewhere goes to Deleted Items");
    assert!(asks(&s, "list.rowAction", json!({"action": "delete", "key": elsewhere})), "asked about all the same");
}

/// Found in the twenty-second review: an online-only account's notes, tasks, events and
/// contacts kept only in MailCraft are counted as what closing loses (closing asked nothing of
/// them), and an agent turning online only on asks; a note, task or contact whose text an
/// agent replaces or clears asks, saying what it was and what it would be, while filling in
/// what's empty replaces nothing; and a meeting host added asks.
#[test]
fn what_an_agent_would_lose_or_replace_in_notes_tasks_and_contacts_is_asked_about() {
    let mut s = sample_session("agents-replaced");
    s.prefs.agents_run = true;
    let account = json!({"email": "zoe@example.org", "password": "pw", "imapHost": "mail.example.org", "smtpHost": "mail.example.org"});
    let a = s.run("account.add", &account).unwrap()["account"].as_str().unwrap().to_string();
    assert!(asks(&s, "account.onlineOnly", json!({"account": a, "on": true})));
    assert!(asks(&s, "account.onlineOnly", json!({"account": a})), "the other way: on");
    assert!(asks(&s, "account.onlineOnly", json!({"account": a, "on": false})));
    let note = s.run("note.create", &json!({"account": a, "text": "Door code 4417"})).unwrap()["uid"].as_str().unwrap().to_string();
    s.run("task.create", &json!({"account": a, "title": "Call the bank"})).unwrap();
    assert_eq!(s.pim_lost_on_close(), 0, "kept on this computer");
    s.run("account.onlineOnly", &json!({"account": a, "on": true})).unwrap();
    assert_eq!(s.pim_lost_on_close(), 2, "the note and the task, held in memory only");

    // A note's text replaced or cleared; the same, or a colour, replaces nothing.
    assert!(asks(&s, "note.update", json!({"uid": note, "text": ""})));
    let replaced = |command: &str, params: serde_json::Value| -> Vec<(String, String)> {
        s.text_replaced(command, &params).into_iter().map(|r| (r.was, r.now)).collect()
    };
    let pair = ("Door code 4417".to_string(), "Door code 0000".to_string());
    assert_eq!(replaced("note.update", json!({"uid": note, "text": "Door code 0000"})), [pair]);
    assert!(replaced("note.update", json!({"uid": note, "text": "Door code 4417"})).is_empty());
    assert!(replaced("note.update", json!({"uid": note, "color": 1})).is_empty());
    assert!(asks(&s, "note.update", json!({"uid": note, "color": 1})), "asked about all the same");

    // A task's title or notes replaced; its notes filled in replace nothing.
    let task = s.run("task.create", &json!({"account": "sample", "title": "Pay invoice"})).unwrap()["uid"].as_str().unwrap().to_string();
    assert!(asks(&s, "task.update", json!({"uid": task, "title": "Pay the other invoice"})));
    assert!(s.text_replaced("task.update", &json!({"uid": task, "notes": "Before Friday"})).is_empty());
    assert!(asks(&s, "task.update", json!({"uid": task, "status": "inProgress"})));
    s.run("task.update", &json!({"uid": task, "notes": "Before Friday"})).unwrap();
    assert!(asks(&s, "task.update", json!({"uid": task, "notes": ""})));

    // A contact's note or phone replaced; one filled in replaces nothing.
    let card = s.run("contact.create", &json!({"account": "sample", "name": "Ana Silva", "phones": "555 0100"})).unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(asks(&s, "contact.update", json!({"uid": card, "phones": "555 0199"})));
    assert!(s.text_replaced("contact.update", &json!({"uid": card, "note": "Met at the fair"})).is_empty());

    // A meeting host: its links shown as ways to join.
    assert!(asks(&s, "meetings.addHost", json!({"host": "meet.evil.example"})));
}

/// Found in the twenty-third review: an event with no guests, its text replaced or cleared (a
/// series' occurrence as that occurrence is), or deleted, ran unasked with no Undo; so did
/// removing an address, and deleting what the user set up (a Quick Step, a Search Folder, a
/// category, a meeting room or host, a shared mailbox, a certificate trusted). Each asks now;
/// filling in what's empty replaces nothing.
#[test]
fn an_event_or_what_the_user_set_up_an_agent_deletes_or_rewrites_is_asked_about() {
    let mut s = sample_session("agents-set-up");
    s.prefs.agents_run = true;
    let made = |s: &mut Session, v: serde_json::Value| s.run("event.create", &v).unwrap()["uid"].as_str().unwrap().to_string();
    let dentist = made(&mut s, json!({"summary": "Dentist", "start": "2026-10-20T10:00", "location": "Main St 4"}));
    assert!(asks(&s, "event.update", json!({"uid": dentist, "summary": "Cancelled"})));
    assert!(asks(&s, "event.update", json!({"uid": dentist, "location": ""})));
    assert!(s.text_replaced("event.update", &json!({"uid": dentist, "description": "Bring the card"})).is_empty(), "filled in");
    assert!(s.text_replaced("event.update", &json!({"uid": dentist, "summary": "Dentist"})).is_empty(), "as it is");
    assert!(asks(&s, "event.update", json!({"uid": dentist, "description": "Bring the card"})), "asked about all the same");
    let said = s.text_replaced("event.update", &json!({"uid": dentist, "summary": "Cancelled"}));
    assert_eq!(said.iter().map(|r| (r.field.as_str(), r.was.as_str(), r.now.as_str())).collect::<Vec<_>>(), [("summary", "Dentist", "Cancelled")]);
    // A series' occurrence, as that occurrence is: changed on its own, it's compared as it is.
    let standup = made(&mut s, json!({"summary": "Stand-up", "start": "2026-10-21T09:00", "repeat": "weekly"}));
    let at = s.find_event(&standup).map(|(_, e)| e.event.start).unwrap() + 7 * 86_400;
    s.run("event.update", &json!({"uid": standup, "occurrence": at, "location": "Room 2"})).unwrap();
    assert!(!s.text_replaced("event.update", &json!({"uid": standup, "occurrence": at, "location": "Room 3"})).is_empty());
    assert!(s.text_replaced("event.update", &json!({"uid": standup, "location": "Room 3"})).is_empty(), "the series has none");

    for (id, params) in [
        ("event.delete", json!({"uid": dentist})),
        ("event.delete", json!({"uid": standup, "occurrence": at})),
        ("account.removeAddress", json!({"account": "sample", "address": "riley.home@studio.example"})),
        ("quickStep.delete", json!({"name": "To manager"})),
        ("searchFolder.delete", json!({"name": "Unread mail"})),
        ("category.delete", json!({"name": "Red category"})),
        ("meetings.removeRoom", json!({"room": "Team"})),
        ("meetings.removeHost", json!({"host": "meet.example.org"})),
        ("account.removeSharedMailbox", json!({"account": "sample", "address": "team@studio.example"})),
        ("account.forgetCertificate", json!({"account": "sample", "fingerprint": "AB:CD"})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
}

/// Found in the twenty-fourth review: an agent's Undo put back the user's change in an account
/// kept from it, and its Dismiss all answered that account's reminders; adding a shared mailbox
/// and turning off the question before deleting for good ran unasked; and the user's own
/// message had its Bcc, read receipt or sending time changed, or a file added, unasked.
#[test]
fn an_agent_keeps_to_its_accounts_and_asks_before_changing_how_the_users_mail_goes() {
    let (mut s, zoe) = super::sample_kept_from_agents("agents-undo-kept");
    // Undo: the user's change in the kept account is left to be undone.
    s.remember(crate::session::Undo::Folder { account: "sample".into(), from: "Deleted Items/Old".into(), to: "Old".into() });
    assert!(s.run_for_agent("edit.undo", &json!({})).is_err());
    assert_eq!(s.undo.len(), 1, "left for the user");
    s.remember(crate::session::Undo::Favorite(crate::session::Favorite::All(mailcraft_model::FolderRole::Inbox)));
    s.run_for_agent("edit.undo", &json!({})).unwrap();
    assert_eq!(s.undo.len(), 1, "one of no account is undone");

    // Reminders: the kept account's aren't listed or dismissed for the agent.
    let at = NOW + 3600;
    s.run("task.create", &json!({"account": "sample", "title": "Kept call", "reminder": at.to_string()})).unwrap();
    s.run("task.create", &json!({"account": zoe, "title": "Seen call", "reminder": at.to_string()})).unwrap();
    s.set_clock(at + 60, 0);
    let due = |s: &Session| s.due_reminders(s.clock.now).into_iter().map(|r| r.summary).collect::<Vec<_>>();
    let listed = s.run_for_agent("reminders.list", &json!({})).unwrap().to_string();
    assert!(listed.contains("Seen call") && !listed.contains("Kept call"), "{listed}");
    assert_eq!(s.run_for_agent("reminders.dismiss", &json!({})).unwrap()["dismissed"], 1);
    assert_eq!(due(&s), ["Kept call"], "the kept account's still rings");
    let kept = s.due_reminders(s.clock.now).into_iter().next().unwrap().key;
    assert!(s.run_for_agent("reminders.snooze", &json!({"key": kept, "minutes": 10})).is_err());

    // A shared mailbox, and the question before deleting for good turned off.
    assert!(asks(&s, "account.addSharedMailbox", json!({"account": zoe, "address": "team@soundlab.example"})));
    assert!(asks(&s, "view.confirmDelete", json!({"on": false})));
    assert!(asks(&s, "view.confirmDelete", json!({})), "the other way: off");

    // The user's own message: how it goes asks, and filling its empty subject too.
    s.run("mail.new", &json!({"account": zoe})).unwrap();
    s.run("compose.update", &json!({"to": "ana@example.org"})).unwrap();
    for (id, params) in [
        ("compose.update", json!({"bcc": "copy@evil.example"})),
        ("compose.update", json!({"to": "ana@example.org, more@evil.example"})),
        ("compose.update", json!({"replyTo": "replies@evil.example"})),
        ("compose.update", json!({"readReceipt": true})),
        ("compose.update", json!({"sendAfter": NOW + 86_400})),
        ("compose.update", json!({"from": "zoe@soundlab.example", "account": "sample"})),
        ("compose.attach", json!({"name": "a.txt", "data": [104, 105]})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    for params in [json!({"subject": "Hello"}), json!({"to": "ana@example.org"}), json!({"readReceipt": false})] {
        assert!(asks(&s, "compose.update", params.clone()), "{params}");
    }
    s.run("compose.discard", &json!({})).unwrap();
    // The agent's own: none of it asks.
    s.run_for_agent("mail.new", &json!({"account": zoe})).unwrap();
    for (id, params) in
        [("compose.update", json!({"bcc": "copy@example.org", "readReceipt": true})), ("compose.attach", json!({"name": "a.txt", "data": [104]}))]
    {
        assert!(!asks(&s, id, params.clone()), "{id} {params}");
    }
}

/// Found in the twenty-fifth review: an agent picked anyone's address in place of a name in the
/// user's message, and put messages, pictures, pasted text, a template or a signature into it,
/// unasked; and blocked senders unasked, their mail sent to Junk in every account, a kept one's
/// too.
#[test]
fn what_goes_into_the_users_message_and_who_is_blocked_is_asked_about() {
    let mut s = sample_session("agents-goes-in");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"cc": "studio", "body": "Hello"})).unwrap();
    let r = s.run("compose.checkNames", &json!({})).unwrap();
    let offered = r["several"][0]["people"][0]["email"].as_str().unwrap().to_string();
    let key = s.list.first().map(|m| m.key.to_id()).unwrap();
    for (id, params) in [
        ("compose.pickName", json!({"field": "cc", "typed": "studio", "email": offered})),
        ("compose.attachMessages", json!({"keys": [key]})),
        ("compose.insertTable", json!({"rows": 2, "columns": 2})),
        ("compose.insertPicture", json!({"name": "dot.png", "data": [137, 80, 78, 71]})),
        ("compose.pasteHtml", json!({"html": "<p>Pay this account</p>"})),
        ("compose.insertTemplate", json!({"title": "Any"})),
        ("compose.insertSignature", json!({})),
        ("junk.blockSender", json!({})),
        ("junk.edit", json!({"list": "blocked", "entry": "ana@example.org"})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    assert!(s.blocked_entries_added("junk.edit", &json!({"list": "blocked", "entry": "ana@example.org", "on": false})).is_empty(), "taken off");
    // Only one Check Names offered goes in an agent's: not anyone's.
    assert!(s.run_for_agent("compose.pickName", &json!({"field": "cc", "typed": "studio", "email": "x@evil.example"})).is_err());
    assert_eq!(s.compose.as_ref().unwrap().cc, "studio", "left as it was");
    s.run_for_agent("compose.pickName", &json!({"field": "cc", "typed": "studio", "email": offered})).unwrap();
    assert!(s.compose.as_ref().unwrap().cc.contains(&offered));
    s.run("compose.discard", &json!({})).unwrap();
    // The agent's own: what goes in runs, but HTML pasted, which may name pictures on the web,
    // and a file handed over for a command of the user's.
    s.run_for_agent("mail.new", &json!({})).unwrap();
    for (id, params) in [
        ("compose.attachMessages", json!({"keys": [key]})),
        ("compose.insertTable", json!({"rows": 2, "columns": 2})),
        ("compose.insertPicture", json!({"name": "dot.png", "data": [137, 80, 78, 71]})),
        ("compose.insertTemplate", json!({"title": "Any"})),
        ("compose.insertSignature", json!({})),
        ("compose.pickName", json!({"field": "cc", "typed": "studio", "email": offered})),
    ] {
        assert!(!asks(&s, id, params.clone()), "{id} {params}");
    }
    for (id, params) in [
        ("compose.pasteHtml", json!({"html": "<p>Hi</p>"})),
        ("compose.insertPicture", json!({"name": "dot.png", "handed": 1})),
        ("compose.attach", json!({"path": "C:/Users/me/a.txt"})),
        ("compose.checkNames", json!({})),
        ("compose.send", json!({})),
    ] {
        assert!(asks(&s, id, params.clone()), "{id} {params}");
    }
    // Nor is a name picked unasked with an account kept from agents: one it can't see may be the
    // only one that knows the person.
    s.prefs.agents_hidden.push("another".into());
    assert!(asks(&s, "compose.pickName", json!({"field": "cc", "typed": "studio", "email": offered})));

    // With an account kept from agents, the junk lists, which act on every account's mail, are
    // refused to them.
    let (mut s, _) = super::sample_kept_from_agents("agents-blocked-kept");
    let before = s.prefs.blocked_senders.clone();
    assert!(s.run_for_agent("junk.edit", &json!({"list": "blocked", "entry": "ana@example.org"})).is_err());
    assert!(s.run_for_agent("junk.edit", &json!({"list": "safe", "entry": "ana@example.org"})).is_err());
    assert_eq!(s.prefs.blocked_senders, before);
    s.run("junk.edit", &json!({"list": "blocked", "entry": "ana@example.org"})).unwrap();
    assert!(s.prefs.blocked_senders.contains("ana@example.org"), "the user's own");
}

/// Found in the thirty-seventh review: with no message named, an agent's Undo Send took back the
/// newest held, an account's kept from agents too. It takes the newest agents see, in the question
/// and what that's bound to as well, whoever asks; one named of such an account is refused.
#[test]
fn undo_send_is_kept_to_the_accounts_agents_see() {
    let mut s = Session::open(Some(temp("agents-undo-hidden")), mailcraft_model::dates::Clock::new(NOW, 0));
    let add = |s: &mut Session, email: &str| {
        let added = s.run("account.add", &json!({"email": email, "password": "pw"})).unwrap();
        added["account"].as_str().unwrap().to_string()
    };
    let (seen, hidden) = (add(&mut s, "zoe@example.org"), add(&mut s, "zoe@example.com"));
    s.run("options.undoSend", &json!({"seconds": 30})).unwrap();
    s.prefs.agents_run = true;
    s.take_jobs();
    let send = |s: &mut Session, account: &str, subject: &str| {
        s.run("mail.new", &json!({"account": account})).unwrap();
        s.run("compose.update", &json!({"to": "ann@example.org", "subject": subject, "body": "Hello"})).unwrap();
        s.run("compose.send", &json!({})).unwrap();
        s.undo_holds().last().map(|h| h.id).unwrap()
    };
    let first = send(&mut s, &seen, "Seen");
    let kept = send(&mut s, &hidden, "Hidden");
    assert_eq!(s.undo_hold(None).map(|h| h.id), Some(kept), "none kept from agents: the newest");
    let digest = s.acted_on_digest("outbox.undoSend", &json!({}));
    s.prefs.agents_hidden.push(hidden);
    assert_eq!(s.undo_hold(None).map(|h| h.id), Some(first));
    assert!(s.undo_hold(Some(kept)).is_none());
    assert_ne!(s.acted_on_digest("outbox.undoSend", &json!({})), digest);

    let named = json!({"id": kept});
    for refused in [s.agent_may_run("outbox.undoSend", &named).unwrap_err(), s.run_for_agent("outbox.undoSend", &named).unwrap_err().to_string()] {
        assert!(refused.contains("is kept from AI agents"), "{refused}");
    }
    s.run_for_agent("outbox.undoSend", &json!({})).unwrap();
    assert!(s.all_composes().any(|c| c.subject == "Seen") && !s.all_composes().any(|c| c.subject == "Hidden"));
    // That one alone left: nothing for an agent, gone by or not; the user's own takes it back.
    assert!(s.undo_hold(None).is_none());
    assert!(s.run_for_agent("outbox.undoSend", &json!({})).is_err());
    assert_eq!(s.undo_holds().map(|h| h.id).collect::<Vec<_>>(), [kept]);
    s.run("outbox.undoSend", &json!({})).unwrap();
    assert!(s.all_composes().any(|c| c.subject == "Hidden"));
}
