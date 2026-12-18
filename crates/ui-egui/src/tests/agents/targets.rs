//! What an agent's question says it acts on (GHSA-j6hp-9m89-5m2c, found in the sixth review):
//! the invitation it answers, the attachment it saves and the file or folder it writes, the mail
//! folder it empties or deletes and whether for good, the rules on the server as they were and
//! Outlook's copy of them, and a new order of the rules; and what's open or shown as it's asked,
//! or nothing to ask about.

use super::*;

/// Agents let in and let ask.
fn asking(name: &str) -> MailApp {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a
}

/// What `command` with `params` asks, said in words; the question withdrawn.
fn said(a: &mut MailApp, command: &str, params: serde_json::Value) -> Vec<String> {
    let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{command} {params}: {answer:?}") };
    let about = asked(a);
    a.agent_withdraw(ticket);
    about
}

/// Found in the sixth review: an invitation answered, its proposal taken, its meeting forwarded,
/// were asked about naming no meeting, and acted on whichever message was open by then. The
/// question names the meeting, when it is and who sent it, and is tied to the message open; with
/// none open, a command on it is refused, as one on no selected message is.
#[test]
fn an_invitation_answered_is_named_and_tied_to_its_message() {
    let mut a = asking("agents-invite-said");
    let invite = a.session.list.iter().find(|m| m.subject == "Sound mix, version 3").map(|m| m.key.to_id()).unwrap();
    a.run("list.open", json!({"key": invite}));
    for (command, params) in [
        ("invite.respond", json!({"answer": "accepted"})),
        ("invite.forward", json!({"to": "jane@studio.example"})),
        ("invite.acceptProposal", json!({})),
    ] {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{command}: {answer:?}") };
        assert_eq!(a.ui.agents.asks[0].params["key"], json!(invite), "{command}");
        let about = asked(&a);
        assert!(about.iter().any(|l| l.starts_with("Invitation: “") && l.contains(", from Ana Lima <ana@soundlab.example>")), "{command}: {about:?}");
        a.agent_withdraw(ticket);
    }
    a.session.reading = None;
    for (command, params) in
        [("invite.respond", json!({"answer": "accepted"})), ("mail.editSubject", json!({"subject": "x"})), ("message.saveAs", json!({"path": "x"}))]
    {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("no message is open")), "{command}: {answer:?}");
    }
    // Run without asking, the same.
    a.run("options.agentsAlwaysAll", json!({"on": true}));
    let answer = a.agent_request("engine.execute", &json!({"command": "message.blockPictures", "params": {}}));
    assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("no message is open")), "{answer:?}");
}

/// Found in the thirty-second review: a meeting forwarded by its uid was asked about as the
/// calendar has it, and went as the newer invitation open; or the other way round, the
/// invitation's named and the calendar's sent. The question says the version that goes, and is
/// tied to it.
#[test]
fn a_meeting_passed_on_is_asked_about_as_the_version_that_goes() {
    let mut a = asking("agents-newest-meeting");
    let key = a.session.list.iter().find(|m| m.subject == "Sound mix, version 3").map(|m| m.key.clone()).unwrap();
    // The invitation as its organizer's third version.
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:mix-32\r\nSEQUENCE:3\r\nSUMMARY:Mix invited\r\n\
               DTSTART:20261201T090000Z\r\nDTEND:20261201T100000Z\r\nORGANIZER:mailto:ana@soundlab.example\r\n\
               ATTENDEE:mailto:riley@studio.example\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let raw = format!(
        "From: Ana Lima <ana@soundlab.example>\r\nTo: riley@studio.example\r\nSubject: Mix\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/calendar; method=REQUEST; charset=utf-8\r\n\r\n{ics}"
    );
    a.session.store.clone().unwrap().write_body(&key, raw.as_bytes()).unwrap();
    a.run("list.open", json!({"key": key.to_id()}));
    let open = a.session.invite().expect("the invitation").event;
    let kept = |a: &mut MailApp, summary: &str, sequence: u32| {
        let events = &mut a.session.pim.get_mut("sample").unwrap().events;
        events.retain(|e| e.event.uid != "mix-32");
        let event = mailcraft_engine::model::ical::CalEvent { summary: summary.into(), sequence, ..open.clone() };
        events.push(mailcraft_engine::model::pim::StoredEvent { event, ..Default::default() });
    };
    for (command, rest) in [
        ("invite.forward", json!({"to": "jane@studio.example"})),
        ("invite.delegate", json!({"to": "jane@studio.example"})),
        ("invite.propose", json!({"start": "2026-12-01T10:00"})),
    ] {
        let mut by_uid = rest.clone();
        by_uid["uid"] = json!("mix-32");
        for params in [rest, by_uid] {
            for (sequence, goes, not) in [(2, "Mix invited", "Mix kept"), (4, "Mix kept", "Mix invited")] {
                kept(&mut a, "Mix kept", sequence);
                let about = said(&mut a, command, params.clone());
                let named = |name: &str| about.iter().any(|l| l.contains(&format!("“{name}”")));
                assert!(named(goes) && !named(not), "{command} {params} {sequence}: {about:?}");
            }
        }
        // The invitation closed meanwhile, the calendar's would go: another question.
        kept(&mut a, "Mix kept", 2);
        let params = json!({"uid": "mix-32"});
        let open = a.agent_question(command, &params).1;
        let reading = a.session.reading.take();
        assert_ne!(a.agent_question(command, &params).1, open, "{command}");
        a.session.reading = reading;
    }
}

/// Found in the thirty-second review: `message.popOut` and `list.openItem` with no `key` were
/// asked about naming none, and opened whichever message had the focus by then.
#[test]
fn a_message_opened_in_its_window_is_the_one_asked_about() {
    for command in ["message.popOut", "list.openItem"] {
        let mut a = asking("agents-opened-named");
        let keys: Vec<String> = a.session.list.iter().take(2).map(|m| m.key.to_id()).collect();
        a.run("list.select", json!({"key": keys[0]}));
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": {}}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{command}: {answer:?}") };
        assert_eq!(a.ui.agents.asks[0].params["key"], json!(keys[0]), "{command}");
        assert!(!asked(&a).is_empty(), "{command}: named in words");
        a.run("list.select", json!({"key": keys[1]}));
        a.agent_decide(ticket, true, false);
        assert_eq!(a.session.windows.iter().map(|w| w.key.to_id()).collect::<Vec<_>>(), [keys[0].clone()], "{command}");
        // With nothing in focus there's nothing to name; nor does a key that's none name it.
        (a.session.focus, a.session.selection) = (None, Vec::new());
        for (params, why) in [(json!({}), "no message has the focus"), (json!({"key": 5}), "names no message")] {
            let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
            assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains(why)), "{command}: {answer:?}");
        }
    }
}

/// Found in the sixth review: where an attachment, a message or an Outlook data file is saved,
/// and which folder is emptied or deleted and whether for good, were only in the params, folded
/// away under Details once the question said anything else.
#[test]
fn where_it_saves_and_what_it_empties_is_said() {
    let mut a = asking("agents-targets-said");
    let key = a.session.list.iter().find(|m| m.subject == "Your proof for the festival poster is ready").map(|m| m.key.to_id()).unwrap();
    a.run("list.open", json!({"key": key}));
    let files = a.session.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.attachments.clone()).unwrap();
    let order = files.iter().find(|f| f.name == "order-4471.xlsx").unwrap();
    let about = said(&mut a, "attachment.save", json!({"index": order.index, "path": "C:/Users/someone/Documents/order.xlsx"}));
    assert!(about.iter().any(|l| l == "Attachment: order-4471.xlsx"), "{about:?}");
    assert!(about.iter().any(|l| l == "File: C:/Users/someone/Documents/order.xlsx"), "{about:?}");
    let about = said(&mut a, "attachment.saveAll", json!({"dir": "C:/Users/someone/Documents"}));
    assert!(
        about.iter().any(|l| l == "Every attachment") && about.iter().any(|l| l == "Folder on this computer: C:/Users/someone/Documents"),
        "{about:?}"
    );
    let about = said(&mut a, "account.exportPst", json!({"path": "C:/Users/someone/mail.pst"}));
    assert!(about.iter().any(|l| l == "File: C:/Users/someone/mail.pst"), "{about:?}");
    // Deleted Items is emptied for good; another folder's mail goes there.
    let trash = a.session.account("sample").and_then(|x| x.folder(mailcraft_engine::model::FolderRole::Trash)).map(|f| f.path.clone()).unwrap();
    let about = said(&mut a, "folder.empty", json!({"role": "trash"}));
    assert!(about.iter().any(|l| *l == format!("Folder: {trash}")), "{about:?}");
    assert!(about.iter().any(|l| l == "For good, not to Deleted Items"), "{about:?}");
    let about = said(&mut a, "folder.empty", json!({"folder": "INBOX"}));
    assert!(about.iter().any(|l| l == "Folder: INBOX") && !about.iter().any(|l| l.starts_with("For good")), "{about:?}");
    let about = said(&mut a, "folder.delete", json!({"folder": "INBOX", "permanent": true}));
    assert!(about.iter().any(|l| l == "For good, not to Deleted Items"), "{about:?}");
}

/// Found in the sixth review: files added to the folder shown went to whichever was shown by
/// the time it was allowed. They go to the one shown as asked; with none shown, it's refused.
#[test]
fn files_go_to_the_folder_shown_as_asked() {
    let mut a = asking("agents-files-folder");
    let params = json!({"paths": ["C:/Users/someone/a.eml"]});
    let answer = a.agent_request("engine.execute", &json!({"command": "file.addToFolder", "params": params}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
    assert_eq!((&a.ui.agents.asks[0].params["folder"], &a.ui.agents.asks[0].params["account"]), (&json!("INBOX"), &json!("sample")));
    a.agent_withdraw(ticket);
    a.session.view = mailcraft_engine::View::Empty;
    let answer = a.agent_request("engine.execute", &json!({"command": "file.addToFolder", "params": params}));
    assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("no folder is shown")), "{answer:?}");

    // Found in the ninth review: a folder named alone took the account shown by the time it was
    // allowed, and Mark all as read and Clean up, naming none, the folder shown by then. Each is
    // bound as asked.
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let bound = |a: &mut MailApp, command: &str, params: serde_json::Value| {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{command}: {answer:?}") };
        let ask = a.ui.agents.asks.iter().find(|x| x.ticket == ticket).unwrap();
        let got = (ask.params["folder"].clone(), ask.params["account"].clone());
        a.agent_withdraw(ticket);
        got
    };
    let named = json!({"paths": ["C:/Users/someone/a.eml"], "folder": "Archive"});
    assert_eq!(bound(&mut a, "file.addToFolder", named), (json!("Archive"), json!("sample")));
    for command in ["mail.markAllRead", "folder.cleanUp"] {
        assert_eq!(bound(&mut a, command, json!({})), (json!("INBOX"), json!("sample")), "{command}");
    }
}

/// Found in the sixth review: a rule changed on the server read as a new one, Outlook's own copy
/// of the rules taken away with it went unsaid, and rules as they are, put in another order,
/// said nothing.
#[test]
fn a_rule_changed_on_the_server_and_a_new_order_are_said() {
    use mailcraft_engine::model::organize::{ServerRule, ServerRules};
    let mut a = asking("agents-server-rule-said");
    let id = a
        .session
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    a.session.take_jobs();
    let rule = |name: &str, word: &str| json!({"name": name, "conditions": [{"if": "subject", "value": word}], "actions": [{"do": "markRead"}]});
    let was = ServerRule {
        id: "R1".into(),
        name: "Invoices".into(),
        priority: 1,
        enabled: true,
        rule: serde_json::from_value(rule("Invoices", "invoice")).ok(),
        raw: "<a/>".into(),
        ..Default::default()
    };
    a.session.apply(MailEvent::ServerRules {
        account: id.clone(),
        rules: Some(ServerRules { outlook_list: true, rules: vec![was], ..Default::default() }),
        error: None,
    });
    let about = said(&mut a, "rules.serverSave", json!({"account": id, "id": "R1", "rule": rule("Invoices", "bill"), "dropOutlookList": true}));
    assert!(about.iter().any(|l| l.starts_with("Was: Rule “Invoices”") && l.contains("invoice")), "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("Changed: Rule “Invoices”") && l.contains("bill")), "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("Outlook's own copy of these rules is removed")), "{about:?}");
    let about = said(&mut a, "rules.serverSave", json!({"account": id, "rule": rule("Bills", "bill")}));
    assert!(about.iter().any(|l| l.starts_with("New: Rule “Bills”")) && !about.iter().any(|l| l.starts_with("Outlook's")), "{about:?}");
    // The rules here, in another order.
    for (name, word) in [("First", "a"), ("Second", "b")] {
        a.session.run("rules.add", &json!({"rule": rule(name, word)})).unwrap();
    }
    let about = said(&mut a, "rules.set", json!({"rules": [rule("Second", "b"), rule("First", "a")]}));
    assert!(about.iter().any(|l| l == "The order of the rules changes"), "{about:?}");
    let about = said(&mut a, "rules.set", json!({"rules": [rule("First", "a"), rule("Second", "b")]}));
    assert!(!about.iter().any(|l| l == "The order of the rules changes"), "{about:?}");
}

/// Found in the seventh review: a message, messages, a folder or an account named as `null` or
/// `""` left it to what was open, selected or shown by the time it was allowed; and a `uid` given
/// to a command that takes none showed that event in the question, which answered the invitation
/// open. `null` is none given, and bound to what's there now; an empty or junk one, and a `uid`
/// a command doesn't take, are refused (one that asks first, as a param it doesn't take).
#[test]
fn what_an_agent_names_as_nothing_is_bound_or_refused() {
    let mut a = asking("agents-given-null");
    let invite = a.session.list.iter().find(|m| m.subject == "Sound mix, version 3").map(|m| m.key.to_id()).unwrap();
    a.run("list.open", json!({"key": invite}));
    a.session.selection.clear();
    let refused = |a: &mut MailApp, command: &str, params: serde_json::Value, said: &str| {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains(said)), "{command} {params}: {answer:?}");
    };
    refused(&mut a, "mail.flag", json!({"keys": null}), "no messages are selected");
    refused(&mut a, "mail.flag", json!({"keys": "x"}), "`keys` names no messages");
    refused(&mut a, "mail.flag", json!({"keys": []}), "`keys` names no messages");
    refused(&mut a, "message.showPictures", json!({"key": ""}), "`key`: \"\" isn't one");
    refused(&mut a, "file.addToFolder", json!({"paths": ["C:/x.eml"], "folder": ""}), "`folder`: \"\" isn't one");
    refused(&mut a, "folder.empty", json!({"role": "trash", "account": ""}), "`account`: \"\" isn't one");
    refused(&mut a, "invite.respond", json!({"answer": "accepted", "uid": "another-event"}), "`uid` isn't a param of invite.respond");
    // `null`: bound as none given.
    for (command, params, bound) in [
        ("message.showPictures", json!({"key": null}), ("key", json!(invite))),
        ("folder.empty", json!({"role": "trash", "account": null}), ("account", json!("sample"))),
        ("file.addToFolder", json!({"paths": ["C:/x.eml"], "folder": null, "account": null}), ("folder", json!("INBOX"))),
    ] {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{command}: {answer:?}") };
        assert_eq!(a.ui.agents.asks[0].params[bound.0], bound.1, "{command}");
        a.agent_withdraw(ticket);
    }
    // A meeting named by its own uid: no message bound, the meeting said.
    let made = a.session.run("event.create", &json!({"summary": "Mix review", "start": "2026-12-01T10:00"})).unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    // Zoe's meeting, the user her guest: one's own isn't forwarded.
    for e in a.session.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == uid) {
        let who = |email: &str, partstat: &str| mailcraft_engine::model::ical::Attendee {
            email: email.into(),
            partstat: partstat.into(),
            ..Default::default()
        };
        e.event.organizer = Some(who("zoe@studio.example", ""));
        e.event.attendees = vec![who("riley@studio.example", "ACCEPTED")];
    }
    let answer = a.agent_request("engine.execute", &json!({"command": "invite.forward", "params": {"uid": uid, "to": "jane@studio.example"}}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
    assert!(a.ui.agents.asks[0].params.get("key").is_none());
    assert!(
        asked(&a).iter().any(|l| l.starts_with("Event: “Mix review”")) && !asked(&a).iter().any(|l| l.starts_with("Invitation:")),
        "{:?}",
        asked(&a)
    );
    a.agent_withdraw(ticket);
}

/// Found in the seventh review: Export rules said neither where it wrote nor what, and an
/// agent's import of an attached key named neither the attachment nor whose key it is.
#[test]
fn an_export_and_a_key_imported_say_what() {
    let mut a = asking("agents-export-key-said");
    let rule = |name: &str| json!({"name": name, "conditions": [{"if": "subject", "value": "x"}], "actions": [{"do": "markRead"}]});
    a.session.run("rules.add", &json!({"rule": rule("Receipts")})).unwrap();
    let about = said(&mut a, "rules.export", json!({"path": "C:/Users/someone/rules.json"}));
    assert!(about.iter().any(|l| l == "File: C:/Users/someone/rules.json"), "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("Rule “Receipts”")), "{about:?}");
    let key = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata/ana.asc")).unwrap();
    let message = with_files(&mut a, 9901, vec![("ana.asc".into(), "application/pgp-keys", key)]);
    a.run("list.open", json!({"key": message.to_id()}));
    let index = a
        .session
        .reading
        .as_ref()
        .and_then(|r| r.parsed.as_ref())
        .and_then(|p| p.attachments.iter().find(|f| f.name == "ana.asc"))
        .map(|f| f.index)
        .unwrap();
    // What its question says, read directly: a build where agents can't import a key at all
    // never asks it.
    let about = a.described_targets("pgp.importAttached", &json!({"index": index, "key": message.to_id()}));
    assert!(about.iter().any(|l| l == "Attachment: ana.asc"), "{about:?}");
    assert!(about.iter().any(|l| l == "OpenPGP key for ana@posteo.example"), "{about:?}");
    // Five keys in one file: four said, and one more (found in the eighth review: not said).
    let five: Vec<u8> = ["ana.asc", "bo.asc", "riley.asc", "expired.asc", "sign-only.asc"]
        .iter()
        .flat_map(|f| std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata").join(f)).unwrap())
        .collect();
    let message = with_files(&mut a, 9902, vec![("keys.asc".into(), "application/pgp-keys", five)]);
    a.run("list.open", json!({"key": message.to_id()}));
    let index = a
        .session
        .reading
        .as_ref()
        .and_then(|r| r.parsed.as_ref())
        .and_then(|p| p.attachments.iter().find(|f| f.name == "keys.asc"))
        .map(|f| f.index)
        .unwrap();
    let about = a.described_targets("pgp.importAttached", &json!({"index": index, "key": message.to_id()}));
    assert_eq!(about.iter().filter(|l| l.starts_with("OpenPGP key for")).count(), 4, "{about:?}");
    assert!(about.iter().any(|l| l == "And 1 more"), "{about:?}");
}

/// Found in the eighth review: Delete with conversations on deleted each conversation whole,
/// though the question named only the rows selected, and as the conversation was when it was
/// allowed; and past five messages, it didn't say there were more. Every message is named as it
/// asks, the question says whole conversations and how many more there are.
#[test]
fn an_agents_delete_names_each_message_of_the_conversations() {
    let mut a = asking("agents-delete-conversations");
    a.session.prefs.conversations = true;
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let head = a
        .session
        .list
        .iter()
        .map(|m| m.key.clone())
        .find(|k| a.session.with_conversations(std::slice::from_ref(k)).len() > 1)
        .expect("a conversation");
    let whole: Vec<String> = a.session.with_conversations(std::slice::from_ref(&head)).iter().map(MessageKey::to_id).collect();
    a.session.selection = vec![head];
    let answer = a.agent_request("engine.execute", &json!({"command": "mail.delete"}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
    assert_eq!(a.ui.agents.asks[0].params["keys"], json!(whole));
    assert!(asked(&a).iter().any(|l| l == "Whole conversations, every message in each"), "{:?}", asked(&a));
    a.agent_withdraw(ticket);
    // Seven messages: five named, and two more.
    a.session.prefs.conversations = false;
    let seven: Vec<String> = a.session.list.iter().take(7).map(|m| m.key.to_id()).collect();
    assert_eq!(seven.len(), 7);
    let about = said(&mut a, "mail.flag", json!({"keys": seven}));
    assert_eq!(about.iter().filter(|l| l.starts_with("Message: ")).count(), 5, "{about:?}");
    assert!(about.iter().any(|l| l == "And 2 more"), "{about:?}");
    assert!(!about.iter().any(|l| l.starts_with("Whole conversations")), "{about:?}");
}

/// Found in the ninth review: a meeting's uid named with no account, its copy in an account kept
/// from agents (no guests) decided there was nothing to ask, and was the event the question named,
/// while the run acted on the copy agents see and mailed its guests. Asked, and named, as the
/// agent's run finds it: the copy it sees.
#[test]
fn an_event_kept_from_agents_neither_waives_nor_names_the_question() {
    let mut a = asking("agents-event-kept-copy");
    a.run("options.agentsAlwaysAll", json!({"on": true}));
    let other =
        a.session.run("account.add", &json!({"email": "riley@other.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let meeting = json!({"summary": "Review", "start": "2026-12-01T10:00", "attendees": "guest@example.org"});
    let uid = a.session.run("event.create", &meeting).unwrap()["uid"].as_str().unwrap().to_string();
    // The meeting with its guests in the account agents see; the sample's copy, kept from them,
    // first in the accounts' order, with none.
    let copy = a.session.pim["sample"].events.iter().find(|e| e.event.uid == uid).cloned().unwrap();
    a.session.pim_mut(&other).events.push(copy);
    for e in a.session.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == uid) {
        (e.event.summary, e.event.attendees) = ("Kept copy".into(), Vec::new());
    }
    a.run("options.agentsAccount", json!({"account": "sample", "on": false}));
    a.session.open_view(mailcraft_engine::View::Folder { account: other, folder: "INBOX".into() });
    let about = said(&mut a, "event.delete", json!({"uid": uid}));
    assert!(about.iter().any(|l| l.contains("“Review”")), "{about:?}");
    assert!(!about.iter().any(|l| l.contains("Kept copy")), "{about:?}");
    said(&mut a, "event.update", json!({"uid": uid, "summary": "Review moved"}));
}

/// Found in the eleventh review: an event named by its uid and an account was looked for in the
/// first account that has that uid, so a question named one account's Dentist while the run
/// deleted another's meeting, mailing its guests. The copy the run takes is named.
#[test]
fn the_event_named_is_the_accounts_given() {
    let mut a = asking("agents-event-account-named");
    let other =
        a.session.run("account.add", &json!({"email": "riley@other.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let meeting = json!({"summary": "Review", "start": "2026-12-01T10:00", "attendees": "guest@example.org"});
    let uid = a.session.run("event.create", &meeting).unwrap()["uid"].as_str().unwrap().to_string();
    let copy = a.session.pim["sample"].events.iter().find(|e| e.event.uid == uid).cloned().unwrap();
    a.session.pim_mut(&other).events.push(copy);
    for e in a.session.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == uid) {
        (e.event.summary, e.event.attendees) = ("Dentist".into(), Vec::new());
    }
    for (command, params) in [
        ("event.delete", json!({"uid": uid, "account": other})),
        ("event.update", json!({"uid": uid, "account": other, "summary": "Review moved"})),
        ("event.move", json!({"uid": uid, "account": other, "by": 3600})),
    ] {
        let about = said(&mut a, command, params);
        assert!(about.iter().any(|l| l.contains("“Review”")) && !about.iter().any(|l| l.contains("Dentist")), "{command}: {about:?}");
    }
}

/// Found in the ninth review: a Quick Step was asked about by whom it forwards to alone, so one
/// that moved the mail said nothing of it. Each of its actions is said.
#[test]
fn a_quick_steps_question_says_each_action() {
    let mut a = asking("agents-step-said");
    a.session.run("quickStep.create", &json!({"name": "Tidy", "actions": [{"do": "markRead"}, {"do": "moveToRole", "value": "archive"}]})).unwrap();
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    a.session.selection = vec![a.session.list[0].key.clone()];
    for (command, params) in [("quickStep.run", json!({"name": "Tidy"})), ("quickStep.1", json!({}))] {
        let about = said(&mut a, command, params);
        assert!(about.iter().any(|l| l.starts_with("Actions: ") && l.contains("mark read") && l.contains("move to Archive")), "{command}: {about:?}");
    }
    let about = said(&mut a, "quickStep.create", json!({"name": "Bin", "actions": [{"do": "delete"}]}));
    assert!(about.iter().any(|l| l.starts_with("Actions: ") && l.contains("delete")), "{about:?}");
}

/// Found in the ninth review: the files Add to folder takes weren't said, and a file or folder
/// said was cut short past 200 characters, where it was could be hidden past the cut. Each is
/// said, whole.
#[test]
fn each_file_added_is_said_whole() {
    let mut a = asking("agents-files-said");
    let long = format!("C:/Users/someone/{}/b.eml", "deep/".repeat(60));
    let about = said(&mut a, "file.addToFolder", json!({"paths": ["C:/Users/someone/a.eml", long, " "]}));
    let files: Vec<&String> = about.iter().filter(|l| l.starts_with("File: ")).collect();
    assert_eq!(files, [&"File: C:/Users/someone/a.eml".to_string(), &format!("File: {long}")], "{about:?}");
    let about = said(&mut a, "rules.export", json!({"path": long}));
    assert!(about.contains(&format!("File: {long}")), "{about:?}");
}

/// Found in the eleventh review: a rule's line and a Quick Step's actions were cut short past 200
/// characters, its conditions first: a long condition hid the rule's delete, many actions the
/// step's last. Each is said whole. Run rules now, no rule named, listed every rule, those an
/// agent's run leaves out too.
#[test]
fn a_rules_and_a_steps_actions_are_said_whole() {
    let mut a = asking("agents-rule-whole");
    let long = "x".repeat(300);
    let rule = json!({"name": "Tidy", "conditions": [{"if": "anyText", "value": long}], "actions": [{"do": "delete"}]});
    a.session.run("rules.set", &json!({"rules": [rule.clone()]})).unwrap();
    for (command, params) in [("rules.add", json!({"rule": rule})), ("rules.run", json!({"index": 0})), ("rules.run", json!({}))] {
        let about = said(&mut a, command, params.clone());
        assert!(about.iter().any(|l| l.starts_with("Rule “Tidy”") && l.contains(&long) && l.ends_with(": delete")), "{command} {params}: {about:?}");
    }
    let mut actions: Vec<_> = (0..5).map(|i| json!({"do": "categorize", "value": format!("{i}{}", "y".repeat(60))})).collect();
    actions.push(json!({"do": "delete"}));
    let about = said(&mut a, "quickStep.create", json!({"name": "Bin", "actions": actions}));
    assert!(about.iter().any(|l| l.starts_with("Actions: ") && l.ends_with("delete")), "{about:?}");
    // A rule for an account kept from agents isn't among those Run rules now lists.
    let other =
        a.session.run("account.add", &json!({"email": "riley@other.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let away = json!({"name": "Away", "account": other, "conditions": [{"if": "anyText", "value": "@"}], "actions": [{"do": "markRead"}]});
    a.session.run("rules.set", &json!({"rules": [away]})).unwrap();
    a.run("options.agentsAccount", json!({"account": other, "on": false}));
    let about = said(&mut a, "rules.run", json!({}));
    assert!(!about.iter().any(|l| l.contains("Away")), "{about:?}");
}

/// Found in the twelfth review: an account named with a space before it was trimmed for the
/// question, which named that account's copy of an event, while the run found no such account
/// and deleted the first account's, mailing its guests a cancellation. An id with spaces around it
/// is refused before anything is asked or done.
#[test]
fn an_id_with_spaces_around_it_is_refused() {
    let mut a = asking("agents-id-spaced");
    let other =
        a.session.run("account.add", &json!({"email": "riley@other.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let meeting = json!({"summary": "Review", "start": "2026-12-01T10:00", "attendees": "guest@example.org"});
    let uid = a.session.run("event.create", &meeting).unwrap()["uid"].as_str().unwrap().to_string();
    let copy = a.session.pim["sample"].events.iter().find(|e| e.event.uid == uid).cloned().unwrap();
    a.session.pim_mut(&other).events.push(copy);
    for e in a.session.pim_mut(&other).events.iter_mut().filter(|e| e.event.uid == uid) {
        (e.event.summary, e.event.attendees) = ("Newsletter webinar".into(), Vec::new());
    }
    for params in [json!({"uid": uid, "account": format!(" {other}")}), json!({"uid": format!("{uid} "), "account": other})] {
        let answer = a.agent_request("engine.execute", &json!({"command": "event.delete", "params": params}));
        assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("no spaces around it")), "{params}: {answer:?}");
    }
    assert!(a.session.pim["sample"].events.iter().any(|e| e.event.uid == uid), "the meeting stays");
}

/// Found in the thirteenth review: a folder was trimmed for the question, and an empty one left
/// to its role, while the run took it as given; a folder's name was cut at 200 characters; and a
/// task's uid an event had too named the event. A folder with spaces around it, or empty, is
/// refused, a folder's name is said whole, and a task's command names the task.
#[test]
fn a_folder_and_a_task_are_said_as_the_run_takes_them() {
    let mut a = asking("agents-folder-task-said");
    for (command, params) in [
        ("folder.empty", json!({"folder": " INBOX"})),
        ("folder.empty", json!({"folder": "", "role": "trash"})),
        ("folder.create", json!({"name": "New", "parent": "INBOX "})),
    ] {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("no spaces around it")), "{command} {params}: {answer:?}");
    }
    let long = format!("Projects/{}/Final", "p".repeat(240));
    let about = said(&mut a, "folder.empty", json!({"folder": long, "account": "sample"}));
    assert!(about.iter().any(|l| *l == format!("Folder: {long}")), "{about:?}");
    let meeting = json!({"summary": "Review", "start": "2026-12-01T10:00"});
    let uid = a.session.run("event.create", &meeting).unwrap()["uid"].as_str().unwrap().to_string();
    let task = a.session.run("task.create", &json!({"title": "Pay the invoice"})).unwrap()["uid"].as_str().unwrap().to_string();
    for t in a.session.pim_mut("sample").tasks.iter_mut().filter(|t| t.task.uid == task) {
        t.task.uid.clone_from(&uid);
    }
    let about = said(&mut a, "task.delete", json!({"uid": uid}));
    assert!(about.iter().any(|l| l == "Task: \u{201c}Pay the invoice\u{201d}"), "{about:?}");
    assert!(!about.iter().any(|l| l.starts_with("Event: ")), "{about:?}");
}
