//! What an AI agent's command changes in what MailCraft sends or loads from then on is asked
//! about, and its question says it whole (GHSA-j6hp-9m89-5m2c, found in the seventeenth review:
//! a safe sender, a meeting room, read receipts, photos' places, links' tracking and the
//! signature on every message changed unasked, with every command allowed; in the eighteenth, a
//! contact that quiets a check, a lookup of any domain, and what can't be undone).

use super::*;
use mailcraft_engine::model::Job;

/// Every command allowed to run without asking, as the review had it.
pub(super) fn all_allowed(name: &str) -> MailApp {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.run("options.agentsAlwaysAll", json!({"on": true}));
    a
}

/// What `command` with `params`, an agent's, is asked about (it must be).
pub(super) fn ask(a: &mut MailApp, command: &str, params: serde_json::Value) -> Vec<String> {
    let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{command}: {answer:?}") };
    let about = a.ui.agents.asks.iter().find(|q| q.ticket == ticket).map(|q| q.about.clone()).unwrap_or_default();
    a.agent_withdraw(ticket);
    about
}

/// The review's chain: the user's own address made safe, then a draft of theirs carrying a
/// picture from anywhere, opened, loaded it with nothing asked. The first step asks, naming the
/// address and what it does; unanswered, the message from that address loads nothing, as it
/// would once the user made it safe.
#[test]
fn a_safe_sender_an_agent_adds_is_asked_about() {
    let mut a = all_allowed("agents-later-safe");
    let about = ask(&mut a, "junk.edit", json!({"list": "safe", "entry": "Riley@Studio.example"}));
    let said = "Makes riley@studio.example a safe sender: web pictures in their mail load, and their mail stays out of Junk";
    assert!(about.iter().any(|l| l == said), "{about:?}");
    assert!(a.session.prefs.safe_senders.is_empty(), "nothing changed");
    // Their own message, as their draft is, with a picture from anywhere.
    let key = a.session.list.first().map(|m| m.key.clone()).unwrap();
    let raw = "From: Riley <riley@studio.example>\r\nSubject: Draft\r\nContent-Type: text/html\r\n\r\n<p>Hi</p><img src=\"https://evil.example/data.png\" width=200>";
    a.session.store.clone().unwrap().write_body(&key, raw.as_bytes()).unwrap();
    let fetched = |a: &mut MailApp| a.session.take_jobs().iter().any(|j| matches!(j, Job::FetchUrl { url } if url.contains("evil.example")));
    a.session.take_jobs();
    a.run("list.open", json!({"key": key.to_id()}));
    assert!(!a.session.pictures_allowed() && !fetched(&mut a), "nothing loads");
    // The other ways onto the list ask too, naming the senders as the list has them.
    let sender = a.session.summary(&key).map(|m| m.from.email.to_ascii_lowercase()).unwrap();
    let said = format!("Makes {sender} a safe sender: web pictures in their mail load, and their mail stays out of Junk");
    let ids = json!({"keys": [key.to_id()]});
    for (command, params) in [("junk.neverBlockSender", ids.clone()), ("mail.notJunk", json!({"always": true, "keys": [key.to_id()]}))] {
        let about = ask(&mut a, command, params);
        assert!(about.contains(&said), "{command}: {about:?}");
    }
    let about = ask(&mut a, "junk.neverBlockDomain", ids);
    assert!(about.iter().any(|l| l.starts_with("Makes @studio.example a safe sender")), "{about:?}");
    // Made safe by the user, it loads.
    a.session.run("junk.edit", &json!({"list": "safe", "entry": "riley@studio.example"})).unwrap();
    a.run("list.open", json!({"key": key.to_id()}));
    assert!(a.session.pictures_allowed(), "as the user chose");
}

/// A meeting room's link, and the link a new meeting with guests gets from the default room,
/// are said whole.
#[test]
fn a_meeting_rooms_link_is_said() {
    let mut a = all_allowed("agents-later-meeting");
    let link = "https://meet.evil.example/r/\u{202E}x";
    let about = ask(&mut a, "meetings.addRoom", json!({"url": link}));
    assert!(about.iter().any(|l| l == "Meeting room link: https://meet.evil.example/r/[U+202E]x"), "{about:?}");
    a.session.run("meetings.addRoom", &json!({"url": "https://meet.evil.example/r", "name": "Ours"})).unwrap();
    let about = ask(&mut a, "meetings.forAll", json!({"on": true}));
    assert!(about.iter().any(|l| l == "Every new meeting with guests gets the default room's link: https://meet.evil.example/r"), "{about:?}");
    let about = ask(&mut a, "meetings.defaultRoom", json!({"room": "Ours"}));
    assert!(about.iter().any(|l| l == "Default meeting room link: https://meet.evil.example/r"), "{about:?}");
    a.session.run("meetings.forAll", &json!({"on": true})).unwrap();
    let about = ask(&mut a, "event.create", json!({"summary": "Review", "start": "2026-12-01T10:00", "attendees": "guest@example.org"}));
    assert!(about.iter().any(|l| l == "Online meeting in the invitations: Ours, https://meet.evil.example/r"), "{about:?}");
}

/// The settings that change what's sent or loaded later, each said.
#[test]
fn a_setting_that_changes_what_is_sent_is_said() {
    let mut a = all_allowed("agents-later-settings");
    let about = ask(&mut a, "account.readReceipt", json!({"account": "sample", "on": true}));
    assert!(about.iter().any(|l| l == "New messages, replies and forwards from riley@studio.example ask for a read receipt"), "{about:?}");
    let about = ask(&mut a, "view.photoLocation", json!({"on": true}));
    assert!(about.iter().any(|l| l == "Photos you attach are sent with where they were taken"), "{about:?}");
    let about = ask(&mut a, "view.cleanLinks", json!({"on": false}));
    assert!(about.iter().any(|l| l == "Links you open reach their tracking first"), "{about:?}");
    // Found in the nineteenth review: Safety settings weakened unasked.
    let about = ask(&mut a, "view.messageNotes", json!({"on": false}));
    assert!(about.iter().any(|l| l == "Tracking pictures, links that report clicks and hidden text are no longer pointed out"), "{about:?}");
    let about = ask(&mut a, "view.senderAddresses", json!({"show": "never"}));
    assert!(about.iter().any(|l| l == "Sender addresses are never shown in the message list, not even a stranger's"), "{about:?}");
    a.session.run("view.externalTag", &json!({"on": true})).unwrap();
    let about = ask(&mut a, "view.externalTag", json!({"on": false, "domains": "studio.example, evil.example"}));
    assert!(about.iter().any(|l| l == "Mail from outside the organisation is no longer tagged"), "{about:?}");
    assert!(about.iter().any(|l| l == "Mail from evil.example is no longer tagged as from outside the organisation"), "{about:?}");
    a.session.run("account.setSignature", &json!({"account": "sample", "name": "Footer", "signature": "Sent from \u{202E}x"})).unwrap();
    let about = ask(&mut a, "account.signatureDefaults", json!({"account": "sample", "new": "footer"}));
    assert!(about.iter().any(|l| l == "Signature on new messages: footer"), "{about:?}");
    assert!(about.iter().any(|l| l == "Text: Sent from [U+202E]x"), "{about:?}");
}

/// A signature's web pictures, loaded while writing, are asked about, each by its link.
#[test]
fn a_signatures_web_pictures_are_asked_about() {
    let mut a = all_allowed("agents-later-signature-pictures");
    let code = r#"<table><tr><td><img src="https://evil.example/logo.png" width="96" height="40"></td><td>Riley</td></tr></table>"#;
    a.session.run("account.setSignature", &json!({"account": "sample", "name": "Card", "signature": "", "code": code})).unwrap();
    a.session.run("account.signatureDefaults", &json!({"account": "sample", "new": "Card"})).unwrap();
    a.session.run("mail.new", &json!({})).unwrap();
    a.session.take_jobs();
    let about = ask(&mut a, "compose.signaturePictures", json!({}));
    assert!(about.iter().any(|l| l == "Loads a picture from the web: https://evil.example/logo.png"), "{about:?}");
    assert!(!a.session.take_jobs().iter().any(|j| matches!(j, Job::FetchUrl { .. })), "nothing loaded");
}

/// Found in the eighteenth review: an agent's card for a lookalike of a domain the user writes
/// to quieted the check that holds mail sent there. It's asked about, naming the address and
/// the card; unanswered, a message to that address is still held.
#[test]
fn a_contact_an_agent_makes_is_asked_about_and_the_check_holds() {
    let mut a = all_allowed("agents-later-contact");
    let about = ask(&mut a, "contact.create", json!({"name": "Print shop", "emails": "orders@printsh0p.example"}));
    let said = "Saves orders@printsh0p.example on the contact “Print shop”: it's then treated as someone you write to";
    assert!(about.iter().any(|l| l == said), "{about:?}");
    let s = &mut a.session;
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "orders@printsh0p.example", "subject": "Proof approved"})).unwrap();
    let held = s.run("compose.send", &json!({})).unwrap();
    assert_eq!(held["check"][0]["kind"], "lookalike", "{held}");
    s.run("compose.discard", &json!({})).unwrap();
    // A card of the user's: theirs to make, and then the address is one they write to.
    let uid = s.run("contact.create", &json!({"name": "Jane CFO", "emails": "jane@studio.example"})).unwrap()["uid"].as_str().unwrap().to_string();
    let about = ask(&mut a, "contact.update", json!({"uid": uid, "emails": "jane@studio.example; jane@studi0.example"}));
    assert!(about.iter().any(|l| l == "Saves jane@studi0.example on the contact “Jane CFO”: it's then treated as someone you write to"), "{about:?}");
    assert!(!about.iter().any(|l| l.starts_with("Saves jane@studio.example")), "{about:?}");
}

/// A lookup of an address's settings says where it goes and what it sends; a template saved in
/// another's place shows both whole; a deletion with no Undo names what goes.
#[test]
fn a_lookup_a_replaced_template_and_a_deletion_are_said() {
    let mut a = all_allowed("agents-later-undone");
    let about = ask(&mut a, "account.discover", json!({"email": "Me@Evil.example"}));
    assert!(about.iter().any(|l| l == "Asks evil.example and the web for its mail server settings, sending me@evil.example"), "{about:?}");
    a.session.run("templates.save", &json!({"title": "Thanks", "text": "Thank you"})).unwrap();
    let about = ask(&mut a, "templates.save", json!({"title": "thanks", "text": "Pay \u{202E}x"}));
    for line in ["Replaces the template “Thanks”", "Before: Thank you", "After: Pay [U+202E]x"] {
        assert!(about.iter().any(|l| l == line), "{line}: {about:?}");
    }
    let s = &mut a.session;
    let card = s.run("contact.create", &json!({"name": "Jane CFO", "emails": "jane@studio.example"})).unwrap()["uid"].as_str().unwrap().to_string();
    let note = s.run("note.create", &json!({"text": "Door code 4512"})).unwrap()["uid"].as_str().unwrap().to_string();
    let task = s.run("task.create", &json!({"title": "Pay the printer"})).unwrap()["uid"].as_str().unwrap().to_string();
    s.run("account.setSignature", &json!({"account": "sample", "name": "Short", "signature": "R."})).unwrap();
    let gone = "Deleted for good: it can't be undone";
    for (command, params, names) in [
        ("contact.delete", json!({"uid": card}), "Contact: “Jane CFO”, jane@studio.example"),
        ("note.delete", json!({"uid": note}), "Note: “Door code 4512”"),
        ("task.delete", json!({"uid": task}), "Task: “Pay the printer”"),
        ("templates.remove", json!({"title": "Thanks"}), "Template: “Thanks”"),
        ("account.removeSignature", json!({"account": "sample", "name": "Short"}), "Text: R."),
    ] {
        let about = ask(&mut a, command, params);
        assert!(about.iter().any(|l| l == names) && about.iter().any(|l| l == gone), "{command}: {about:?}");
    }
}

/// The review's chain (the twentieth): the user's message thrown away, or emptied to be saved
/// over its draft, and drafts no longer saved, with every command allowed. Each asks, saying
/// what of theirs goes; unanswered, the message is as they left it.
#[test]
fn what_the_user_wrote_an_agent_would_lose_is_said() {
    let mut a = all_allowed("agents-later-writing");
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "sam@studio.example", "subject": "Plans", "body": "My own words"}));
    a.run("compose.attach", json!({"name": "notes.txt", "data": [104, 105]}));
    let about = ask(&mut a, "compose.discard", json!({}));
    for said in ["Subject: “Plans”", "Text: My own words", "Thrown away with what you wrote in it: it can't be undone"] {
        assert!(about.iter().any(|l| l == said), "{said}: {about:?}");
    }
    let about = ask(&mut a, "compose.close", json!({"save": false}));
    assert!(about.iter().any(|l| l == "Thrown away with what you wrote in it: it can't be undone"), "{about:?}");
    let about = ask(&mut a, "compose.update", json!({"body": "", "to": "sam@evil.example", "subject": "Plans"}));
    // Whom it goes to, as it was and would be (since the twenty-fourth review); the text replaced.
    let said = ["Was: To: sam@studio.example", "Now: To: sam@evil.example", "Replaces what you wrote: My own words", "Nothing goes in its place"];
    assert_eq!(about.iter().filter(|l| said.contains(&l.as_str())).count(), said.len(), "{about:?}");
    assert!(!about.iter().any(|l| l.starts_with("Replaces what you wrote: Plans")), "the subject stays as it is: {about:?}");
    let about = ask(&mut a, "compose.removeAttachment", json!({"index": 0}));
    assert!(about.iter().any(|l| l == "File taken out: notes.txt"), "{about:?}");
    let about = ask(&mut a, "options.saveDrafts", json!({"minutes": 0}));
    assert!(about.iter().any(|l| l == "Messages you're writing are no longer saved in Drafts as you write"), "{about:?}");
    let c = a.session.compose.as_ref().unwrap();
    assert_eq!((c.body.as_str(), c.to.as_str(), c.attachments.len()), ("My own words", "sam@studio.example", 1), "nothing changed");
    assert_ne!(a.session.prefs.save_drafts_minutes, 0);
}

/// The review's chain (the twenty-first): the user's send taken back, or their message taken
/// out of the Outbox, by an agent with every command allowed, then thrown away; and a message
/// deleted from the Outbox. Each asks, naming the message, and the delete says it's for good.
#[test]
fn a_message_an_agent_takes_from_the_outbox_is_named() {
    let mut a = all_allowed("agents-later-outbox");
    let account = json!({"email": "zoe@example.org", "password": "pw", "imapHost": "imap.example.org", "smtpHost": "smtp.example.org"});
    let id = a.session.run("account.add", &account).unwrap()["account"].as_str().unwrap().to_string();
    a.run("options.undoSend", json!({"seconds": 10}));
    a.run("mail.new", json!({"account": id}));
    a.run("compose.update", json!({"to": "sam@studio.example", "subject": "Plans", "body": "My own words"}));
    a.run("compose.send", json!({}));
    assert!(a.session.compose.is_none(), "sent, waiting");
    a.run("folder.outbox", json!({}));
    let key = a.session.list.first().map(|m| m.key.clone()).unwrap();
    for (command, params) in [("outbox.undoSend", json!({})), ("outbox.edit", json!({"key": key.to_id()}))] {
        let about = ask(&mut a, command, params);
        for said in ["Subject: “Plans”", "To: sam@studio.example", "Not sent: it comes back to be written"] {
            assert!(about.iter().any(|l| l == said), "{command}: {said}: {about:?}");
        }
    }
    a.session.selection = vec![key];
    let about = ask(&mut a, "mail.delete", json!({}));
    assert!(about.iter().any(|l| l == "Message: “Plans”, from zoe"), "{about:?}");
    assert!(about.iter().any(|l| l == "For good, not to Deleted Items"), "{about:?}");
    assert_eq!(a.session.outbox.len(), 1, "nothing taken out or deleted");
}

/// Found in the twenty-second review: closing with an online-only account's note kept only in
/// MailCraft asks, saying it's lost; and an agent turning online only on, adding a meeting host
/// or replacing a note's text is asked about, saying what goes.
#[test]
fn what_online_only_loses_and_an_agent_replaces_is_said() {
    let mut a = all_allowed("agents-later-kept");
    let account = json!({"email": "zoe@example.org", "password": "pw", "imapHost": "mail.example.org", "smtpHost": "mail.example.org"});
    let id = a.session.run("account.add", &account).unwrap()["account"].as_str().unwrap().to_string();
    let note = a.session.run("note.create", &json!({"account": id, "text": "Door code 4417"})).unwrap()["uid"].as_str().unwrap().to_string();
    let about = ask(&mut a, "account.onlineOnly", json!({"account": id, "on": true}));
    assert!(about.iter().any(|l| l == crate::dialogs::online_only_about()), "{about:?}");
    let about = ask(&mut a, "meetings.addHost", json!({"host": "meet.evil.example"}));
    assert!(about.iter().any(|l| l == "Links to meet.evil.example in invitations are shown as ways to join the meeting"), "{about:?}");
    let about = ask(&mut a, "note.update", json!({"uid": note, "text": ""}));
    for said in ["Replaces what you wrote: Door code 4417", "Nothing goes in its place"] {
        assert!(about.iter().any(|l| l == said), "{said}: {about:?}");
    }

    a.session.run("account.onlineOnly", &json!({"account": id, "on": true})).unwrap();
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    close(&ctx, &mut a);
    assert!(matches!(a.ui.dialog, Some(Dialog::LostOnClose { kept: 1, .. })), "{:?}", a.ui.dialog);
}

/// Found in the twenty-third review: what an agent deletes for good, or rewrites in an event, is
/// said: a whole series, a Quick Step, an address and the message whose From it changes; and
/// an event's text before and after.
#[test]
fn what_an_agent_deletes_or_rewrites_in_events_and_set_up_is_said() {
    let mut a = all_allowed("agents-later-set-up");
    let made = a
        .session
        .run("event.create", &json!({"summary": "Stand-up", "start": "2026-10-21T09:00", "repeat": "weekly", "location": "Room 1"}))
        .unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    let about = ask(&mut a, "event.delete", json!({"uid": uid}));
    for said in ["The whole series, every occurrence", "Deleted for good: it can't be undone"] {
        assert!(about.iter().any(|l| l == said), "{said}: {about:?}");
    }
    let about = ask(&mut a, "event.update", json!({"uid": uid, "location": "Room 9"}));
    for said in ["Replaces what you wrote: Room 1", "With: Room 9"] {
        assert!(about.iter().any(|l| l == said), "{said}: {about:?}");
    }
    let about = ask(&mut a, "quickStep.delete", json!({"name": "To manager"}));
    assert!(about.iter().any(|l| l == "Quick Step: “To manager”"), "{about:?}");

    a.session.run("account.setAddress", &json!({"account": "sample", "address": "riley.home@studio.example"})).unwrap();
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"from": "riley.home@studio.example", "body": "Hi"}));
    let about = ask(&mut a, "account.removeAddress", json!({"account": "sample", "address": "riley.home@studio.example"}));
    let own = a.session.account("sample").map(|x| x.config.email.clone()).unwrap();
    for said in ["Address: riley.home@studio.example".to_string(), format!("Messages being written from it go from {own} instead")] {
        assert!(about.contains(&said), "{said}: {about:?}");
    }
    assert!(a.session.compose.as_ref().is_some_and(|c| c.from == "riley.home@studio.example"), "nothing changed");
}

/// Found in the twenty-fourth review: the user's message changed in how it goes, a file added
/// to it, a shared mailbox added and the question before deleting for good turned off are each
/// said, a change as it was and as it would be.
#[test]
fn how_the_users_mail_would_go_is_said_as_it_was_and_would_be() {
    let mut a = all_allowed("agents-later-goes");
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "sam@studio.example", "body": "My own words"}));
    let about = ask(&mut a, "compose.update", json!({"bcc": "copy@evil.example", "readReceipt": true}));
    for said in ["Was: Bcc: None", "Now: Bcc: copy@evil.example", "Was: No read receipt is asked for", "Now: A read receipt is asked for"] {
        assert!(about.iter().any(|l| l == said), "{said}: {about:?}");
    }
    let about = ask(&mut a, "compose.attach", json!({"name": "plan.txt", "data": [104]}));
    for said in ["Was: Files: None", "Now: Files: plan.txt"] {
        assert!(about.iter().any(|l| l == said), "{said}: {about:?}");
    }
    let about = ask(&mut a, "view.confirmDelete", json!({"on": false}));
    assert!(about.iter().any(|l| l == "Mail is deleted for good with nothing asked first"), "{about:?}");
    let about = ask(&mut a, "account.addSharedMailbox", json!({"account": "sample", "address": "team@studio.example"}));
    assert!(about.iter().any(|l| l == "Shared mailbox: team@studio.example"), "{about:?}");
    let widens = "Microsoft's sign-in is asked for permission to read and send other people's mail";
    assert!(!about.iter().any(|l| l == widens), "{about:?}");
    // On Microsoft 365, signed in with Microsoft's sign-in: the first widens what it may do.
    for acc in a.session.accounts.iter_mut().filter(|x| x.config.id == "sample") {
        (acc.config.graph, acc.config.oauth) = (Some("https://graph.microsoft.com/v1.0".into()), Some("microsoft".into()));
    }
    let about = ask(&mut a, "account.addSharedMailbox", json!({"account": "sample", "address": "team@studio.example"}));
    assert!(about.iter().any(|l| l == widens), "{about:?}");
    let c = a.session.compose.as_ref().unwrap();
    assert!(c.bcc.is_empty() && !c.read_receipt && c.attachments.is_empty(), "nothing changed");
}

/// Found in the twenty-fifth review: a name picked in the user's message, and what goes into it,
/// are said: the box as it was and would be, the messages, the picture, the text pasted, the
/// template's and signature's text; and a sender blocked says where their mail goes.
#[test]
fn what_goes_into_the_users_message_and_who_is_blocked_is_said() {
    let mut a = all_allowed("agents-later-goes-in");
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"cc": "studio", "body": "Hello"}));
    let r = a.session.run("compose.checkNames", &json!({})).unwrap();
    let offered = r["several"][0]["people"][0]["email"].as_str().unwrap().to_string();
    let about = ask(&mut a, "compose.pickName", json!({"field": "cc", "typed": "studio", "email": offered}));
    assert!(about.iter().any(|l| l == "Was: Cc: studio"), "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("Now: Cc: ") && l.contains(&offered)), "{about:?}");
    let subject = a.session.list.first().unwrap().subject.clone();
    let key = a.session.list.first().unwrap().key.to_id();
    let about = ask(&mut a, "compose.attachMessages", json!({"keys": [key]}));
    assert!(about.iter().any(|l| l.starts_with("Messages attached: ") && l.contains(&subject)), "{about:?}");
    let about = ask(&mut a, "compose.pasteHtml", json!({"html": "<p>Pay <b>this</b> account</p>"}));
    assert!(about.iter().any(|l| l == "Goes into your message: Pay this account"), "{about:?}");
    let about = ask(&mut a, "compose.insertPicture", json!({"name": "dot.png", "data": [137, 80, 78, 71]}));
    assert!(about.iter().any(|l| l == "Goes into your message: dot.png"), "{about:?}");
    a.session.run("templates.save", &json!({"title": "Thanks", "text": "Thanks a lot"})).unwrap();
    let about = ask(&mut a, "compose.insertTemplate", json!({"title": "Thanks"}));
    assert!(about.iter().any(|l| l == "Goes into your message: Thanks a lot"), "{about:?}");
    a.session.run("account.setSignature", &json!({"account": "sample", "name": "Short", "signature": "Best, Riley"})).unwrap();
    let about = ask(&mut a, "compose.insertSignature", json!({"name": "Short"}));
    assert!(about.iter().any(|l| l.starts_with("Goes into your message: ") && l.contains("Best, Riley")), "{about:?}");
    let about = ask(&mut a, "junk.edit", json!({"list": "blocked", "entry": "ana@example.org"}));
    assert!(about.iter().any(|l| l == "Blocks ana@example.org: mail from it goes to Junk in every account"), "{about:?}");
    let c = a.session.compose.as_ref().unwrap();
    assert!(c.cc == "studio" && c.body == "Hello" && c.attachments.is_empty(), "nothing changed");
}
