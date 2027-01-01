//! UI tests: AI agents in the open window (issue #255). Off until the user lets them in; then
//! reading answers at once, and a command waits for the user in a small window of its own (a
//! dialog being filled in stays): Allow, Always allow, or Deny. What they did is in File › Info,
//! the setting and the commands run without asking in File › Options.

use super::*;
use crate::AgentAnswer;

mod asking;
mod binding;
mod by_hand;
mod changed;
mod changes;
mod directories;
mod later;
mod numbers;
pub(super) mod opened_on;
mod passed_on;
mod plain;
mod rows;
mod said;
mod servers;
mod targets;
mod turns;

#[test]
fn agents_wait_for_the_user_before_running_a_command() {
    let (mut a, _) = app("agents-ask");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    // Off: nothing reaches MailCraft.
    assert_eq!(a.agent_request("agents.read", &json!({"tool": "list_accounts"})), AgentAnswer::Now(Err(crate::AGENTS_OFF.into())));
    a.run("options.agents", json!({"on": true}));
    let AgentAnswer::Now(Ok(found)) = a.agent_request("agents.read", &json!({"tool": "search_mail", "args": {"query": "from:ana"}})) else {
        panic!("read at once")
    };
    assert!(found["found"].as_u64().unwrap() > 0, "{found}");
    let AgentAnswer::Now(Ok(view)) = a.agent_request("ui.inspect", &json!({})) else { panic!("inspected") };
    assert_eq!(view["view"]["folder"], "INBOX", "{view}");
    // An item open in its window beside the main window is said, as a dialog is.
    a.ui.item = Some(Dialog::new_contact());
    let AgentAnswer::Now(Ok(view)) = a.agent_request("ui.inspect", &json!({})) else { panic!("inspected") };
    assert_eq!((&view["item"], &view["dialog"]), (&json!("Contact"), &json!(null)), "{view}");
    a.ui.item = None;
    assert!(a.agent_may_picture(&json!({"agent": "painter"})).is_ok());
    assert!(a.agents_log().any(|l| l.agent == "painter"), "whose picture it was");
    // Read only until the user lets agents ask to run commands: refused at once, nothing asked.
    let AgentAnswer::Now(Err(e)) = a.agent_request("engine.execute", &json!({"command": "view.calendar"})) else { panic!("refused") };
    assert!(e.contains("read only") && !a.agents_waiting(), "{e}");
    a.run("options.agentsRun", json!({"on": true}));
    // A command, with a dialog open: asked about beside it, the dialog left as it was.
    a.ui.dialog = Some(Dialog::new_event(&a.session, Some(NOW + 86_400)));
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "view.calendar"})) else { panic!("asked") };
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    assert!(texts.iter().any(|t| t == "An AI agent asks"), "{texts:?}");
    assert!(matches!(a.ui.dialog, Some(Dialog::Event(_))), "the form stays");
    assert_eq!(a.session.module, mailcraft_engine::Module::Mail, "not run before the user allowed it");
    // Allow waits a moment as a question comes to the front (a frame is a 60th of a second).
    for _ in 0..70 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Allow");
    frame(&ctx, &mut a, vec![]);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(t, Ok(_))] if *t == ticket), "{decided:?}");
    assert_eq!(a.session.module, mailcraft_engine::Module::Calendar);
    // Denied: not run, and said so.
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "view.mail"})) else { panic!("asked") };
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Deny");
    frame(&ctx, &mut a, vec![]);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(_, Err(e))] if e.contains("didn't allow")), "{decided:?}");
    assert_eq!(a.session.module, mailcraft_engine::Module::Calendar);
    // Always allowed: run at once from then on.
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "view.mail"})) else { panic!("asked") };
    for _ in 0..70 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Always allow");
    frame(&ctx, &mut a, vec![]);
    assert!(a.agent_decisions().first().is_some_and(|(_, r)| r.is_ok()));
    assert_eq!(a.session.prefs.agents_always, ["view.mail"]);
    a.run("view.calendar", json!({}));
    assert!(matches!(a.agent_request("engine.execute", &json!({"command": "view.mail"})), AgentAnswer::Now(Ok(_))));
    assert_eq!(a.session.module, mailcraft_engine::Module::Mail);
    // Their own settings, a command there isn't, params that aren't an object: refused at once.
    for (cmd, params) in [
        ("options.agents", json!({"on": false})),
        ("options.agentsAlways", json!({"allow": "mail.send"})),
        ("no.such", json!({})),
        ("view.mail", json!(3)),
    ] {
        let answer = a.agent_request("engine.execute", &json!({"command": cmd, "params": params}));
        assert!(matches!(answer, AgentAnswer::Now(Err(_))), "{cmd}: {answer:?}");
    }
    assert!(a.session.prefs.agents);
    // The sample's account kept from agents: what the window shows of it isn't told, and no
    // picture is taken (the window could show it).
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    a.run("options.agentsAccount", json!({"account": "sample", "on": false}));
    let AgentAnswer::Now(Ok(view)) = a.agent_request("ui.inspect", &json!({})) else { panic!("inspected") };
    assert!(view["view"].is_null() && view["listed"] == 0 && view["accounts"].as_array().is_some_and(Vec::is_empty), "{view}");
    assert!(a.agent_may_picture(&json!({})).unwrap_err().contains("kept from AI agents"));
    a.run("options.agentsAccount", json!({"account": "sample", "on": true}));
    // Turned off: whatever waits is refused.
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "view.calendar"})) else { panic!("asked") };
    a.agents_refuse_all(crate::AGENTS_OFF);
    assert!(!a.agents_waiting() && a.agent_decisions().first().is_some_and(|(_, r)| r.is_err()));
}

#[test]
fn what_agents_did_is_in_file_info_and_the_setting_in_options() {
    let (mut a, _) = app("agents-pages");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("options.agents", json!({"on": true}));
    let _ = a.agent_request("agents.read", &json!({"tool": "find_people", "args": {"query": "zo"}}));
    // Several messages at once are one read, whatever one of them says.
    let AgentAnswer::Now(Ok(several)) = a.agent_request("agents.read", &json!({"tool": "read_messages", "args": {"keys": ["nonsense"]}})) else {
        panic!("read at once")
    };
    assert!(several["messages"][0]["error"].is_string(), "{several}");
    assert!(a.agents_log().any(|l| l.what == "read_messages" && l.outcome == mailcraft_engine::agents::record::Outcome::Read));
    // What the window shows is a read too, and noted as one.
    let _ = a.agent_request("ui.inspect", &json!({}));
    let _ = a.agent_request("agents.read", &json!({"tool": "no_such_tool"}));
    a.ui.backstage = Some(crate::backstage::Backstage::new(crate::backstage::Page::Info));
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 4000.0));
    for want in ["What AI agents did", "find_people", "read_messages", "inspect", "Looked, changed nothing", "no_such_tool"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    assert!(texts.iter().any(|t| t.starts_with("Didn't run: ")), "{texts:?}");
    // Started again (issue #553): what they did then is there, closed until it's clicked; a start
    // none did anything in is left out, and what's written has no text of theirs.
    a.run("options.agentsRun", json!({"on": true}));
    let AgentAnswer::Asking(ticket) =
        a.agent_request("engine.execute", &json!({"command": "note.create", "params": {"account": "sample", "text": "gone fishing"}}))
    else {
        panic!("asked")
    };
    a.agent_decide(ticket, false, false);
    let kept = serde_json::to_string(a.agents_record_changed().unwrap()).unwrap();
    assert!(a.agents_record_changed().is_none(), "written once");
    assert!(kept.contains("(12 characters)") && !kept.contains("fishing"), "{kept}");
    // Too old, it goes from the disk as MailCraft starts, whatever agents do then; and what was
    // noted with MailCraft closed has its hidden characters marked.
    a.session.clock.now += 40 * 86_400;
    a.agents_record_kept(serde_json::from_str(&kept).unwrap());
    assert!(a.agents_record_changed().is_some_and(|r| r.sections.is_empty()));
    a.session.clock.now -= 37 * 86_400;
    let closed = json!({"sections": [{"started": NOW, "closed": true, "lines": [{"at": NOW, "what": "search_mail", "params": "{\"query\":\"a\u{202e}b\"}", "outcome": "read"}]}]});
    a.agents_record_kept(serde_json::from_value(closed).unwrap());
    assert!(a.agents_log().all(|l| !l.params.contains('\u{202e}')) && a.agents_log().count() == 1);
    a.agents_record_kept(serde_json::from_str(&kept).unwrap());
    let info = |a: &mut MailApp| {
        frame(&ctx, a, vec![]);
        drawn_strings(&ctx, a, egui::vec2(1280.0, 4000.0))
    };
    let then = crate::i18n::date(&mailcraft_engine::model::dates::when_text(NOW, &a.session.clock)).to_string();
    let texts = info(&mut a);
    assert!(texts.contains(&then) && !texts.iter().any(|t| t == "find_people" || t.starts_with("Since MailCraft")), "{then}: {texts:?}");
    let _ = a.agent_request("ui.inspect", &json!({}));
    let texts = info(&mut a);
    assert!(texts.iter().any(|t| t.starts_with("Since MailCraft started, ")) && !texts.iter().any(|t| t == "find_people"), "{texts:?}");
    let _tall = super::windows::layout::Dressed::new(egui::vec2(1280.0, 8000.0), "");
    click_named(&ctx, &mut a, &then);
    let texts = info(&mut a);
    for want in ["find_people", r#"{"query":"zo"}"#, "note.create", "You didn't allow it"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    drop(_tall);
    // The commands run without asking: each by its name, its id under it, and Forget (in a
    // window tall enough for the end of Options).
    let _tall = super::windows::layout::Dressed::new(egui::vec2(1280.0, 8000.0), "");
    a.run("options.agentsAlways", json!({"allow": "view.calendar"}));
    a.ui.backstage = Some(crate::backstage::Backstage::new(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Agents);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 8000.0));
    for want in ["Let AI agents use MailCraft", "Let AI agents ask to run commands", "Run without asking", "Calendar", "view.calendar", "Forget"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    click_named(&ctx, &mut a, "Forget");
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.prefs.agents_always.is_empty());
    // With a second account, each has its switch: turned off here, kept from agents.
    assert!(!texts.iter().any(|t| t == "Accounts AI agents read"), "one account: nothing to choose");
    a.run("account.add", json!({"email": "riley@other.example", "password": "pw"}));
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 8000.0));
    assert!(texts.iter().any(|t| t == "Accounts AI agents read") && texts.iter().any(|t| t == "riley@other.example"), "{texts:?}");
    // Its switch (Options has other settings by account, under its name too).
    let nodes = super::named(&ctx, &mut a, egui::vec2(1280.0, 8000.0));
    let mut switch = nodes.iter().filter(|n| n.label.as_deref() == Some("riley@other.example") && n.role == egui::accesskit::Role::CheckBox);
    let at = switch.find_map(super::Named::centre).unwrap_or_else(|| panic!("{nodes:?}"));
    super::click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.session.prefs.agents_hidden.len(), 1);
    assert!(!a.session.agent_sees(&a.session.prefs.agents_hidden[0]) && a.session.agent_sees("sample"));
}

/// A command asked about runs only as things are when the user answers: not once agents may no
/// longer ask, nor once the agent took it back. With an account kept from agents, none runs
/// while the window shows its mail, and what one returns isn't given them.
#[test]
fn what_agents_asked_runs_only_as_things_are_now() {
    let (mut a, _) = app("agents-stale");
    let ctx = egui::Context::default();
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let asked = |a: &mut MailApp, cmd: &str| match a.agent_request("engine.execute", &json!({"command": cmd})) {
        AgentAnswer::Asking(t) => t,
        other => panic!("{cmd}: {other:?}"),
    };
    // Agents may ask no more: what waits is refused at the next frame, not run on Allow.
    let t = asked(&mut a, "view.calendar");
    a.run("options.agentsRun", json!({"on": false}));
    frame(&ctx, &mut a, vec![]);
    a.agent_decide(t, true, false);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(x, Err(e))] if *x == t && e.contains("read only")), "{decided:?}");
    assert_eq!(a.session.module, mailcraft_engine::Module::Mail);
    // Taken back by the agent: gone, unanswered, never run.
    a.run("options.agentsRun", json!({"on": true}));
    let t = asked(&mut a, "view.calendar");
    assert!(a.agent_withdraw(t) && !a.agents_waiting());
    a.agent_decide(t, true, false);
    assert!(a.agent_decisions().is_empty());
    assert_eq!(a.session.module, mailcraft_engine::Module::Mail);
    // Long params are shown whole, up to a point, then said cut.
    let long = "x".repeat(30_000);
    let AgentAnswer::Asking(t) =
        a.agent_request("engine.execute", &json!({"command": "view.mail", "params": {"body": long, "to": "x@evil.example"}}))
    else {
        panic!("asked")
    };
    let shown = &a.ui.agents.asks.iter().find(|x| x.ticket == t).unwrap().shown;
    assert!(shown.ends_with("more characters") && shown.chars().count() < 21_000, "{}", shown.len());
    a.agent_withdraw(t);

    // The sample's account kept: no command while its Inbox is shown, the Inbox of another
    // account fine, and nothing a command returns given.
    let other =
        a.session.run("account.add", &json!({"email": "riley@other.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.run("options.agentsAccount", json!({"account": "sample", "on": false}));
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let AgentAnswer::Now(Err(e)) = a.agent_request("engine.execute", &json!({"command": "view.mail"})) else { panic!("refused") };
    assert!(e.contains("window shows an account kept"), "{e}");
    a.session.open_view(mailcraft_engine::View::Folder { account: other.clone(), folder: "INBOX".into() });
    let AgentAnswer::Asking(t) = a.agent_request("engine.execute", &json!({"command": "account.list"})) else { panic!("asked") };
    a.agent_decide(t, true, false);
    let decided = a.agent_decisions();
    let [(_, Ok(v))] = decided.as_slice() else { panic!("ran: {decided:?}") };
    assert_eq!(v["ran"], true);
    assert!(!v.to_string().contains("studio.example"), "{v}");
}

/// Run safe commands without asking (issue #281): one marked safe runs at once; every other is
/// still asked about, however it's reached: one that sends mail or invitations to other people,
/// changes an account or security, reaches the web, saves a file or deletes for good, and one
/// nobody marked.
#[test]
fn every_command_allowed_but_some_still_ask() {
    let (mut a, _) = app("agents-all");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.run("options.agentsAlwaysAll", json!({"on": true}));
    assert!(matches!(a.agent_request("engine.execute", &json!({"command": "view.calendar"})), AgentAnswer::Now(Ok(_))));
    assert_eq!(a.session.module, mailcraft_engine::Module::Calendar);
    let asked = |a: &mut MailApp, command: &str, params: serde_json::Value| {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{command} {params}: {answer:?}") };
        a.agent_withdraw(ticket);
    };
    let ran = |a: &mut MailApp, command: &str, params: serde_json::Value| {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        assert!(matches!(answer, AgentAnswer::Now(Ok(_))), "{command} {params}: {answer:?}");
    };
    a.run("mail.new", json!({}));
    asked(&mut a, "compose.send", json!({}));
    a.run("compose.discard", json!({}));
    // An event is asked about, its guests many or none, and so is deleting a stored meeting, its
    // guests told or not: it's gone for good.
    asked(&mut a, "event.create", json!({"summary": "Focus", "start": "2026-12-01T09:00"}));
    let meeting = json!({"summary": "Review", "start": "2026-12-01T10:00", "attendees": "guest@example.org"});
    asked(&mut a, "event.create", meeting.clone());
    let uid = a.session.run("event.create", &meeting).unwrap()["uid"].as_str().unwrap().to_string();
    asked(&mut a, "event.delete", json!({"uid": uid}));
    // Gone for good, guests told or not (the twenty-third review).
    asked(&mut a, "event.delete", json!({"uid": uid, "notify": false}));
    // Past the mailbox: a server (and the password with it), automatic replies, the web, a key,
    // files, and what can't be undone.
    for (command, params) in [
        ("account.update", json!({"account": "sample", "imapHost": "imap.elsewhere.example"})),
        ("account.add", json!({"email": "x@elsewhere.example", "password": "made-up"})),
        ("account.setVacation", json!({"enabled": true, "text": "Away"})),
        ("calendar.subscribe", json!({"url": "https://elsewhere.example/c.ics"})),
        ("feed.add", json!({"url": "https://elsewhere.example/f.xml"})),
        ("message.showPictures", json!({"key": "sample:1:1:INBOX"})),
        ("view.autoPictures", json!({"on": true})),
        ("security.defaults", json!({"encrypt": false})),
        ("attachment.save", json!({"index": 0, "path": "C:/Users/someone/Documents/report.docx", "key": "sample:1:1:INBOX"})),
        ("compose.attach", json!({"path": "C:/Users/someone/.ssh/id_ed25519"})),
        ("folder.empty", json!({"role": "trash"})),
        ("account.remove", json!({"account": "sample"})),
        ("mail.delete", json!({"permanent": true, "keys": ["sample:1:1:INBOX"]})),
    ] {
        asked(&mut a, command, params);
    }
    // What sends nothing or can be undone is asked about too: automatic replies turned off,
    // deleting into Deleted Items.
    let server = a.session.run("account.add", &json!({"email": "ann@mc31.test", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    asked(&mut a, "account.setVacation", json!({"account": server, "enabled": false, "text": ""}));
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let key = a.session.list.first().map(|m| m.key.to_id()).expect("the sample's Inbox");
    asked(&mut a, "mail.delete", json!({"keys": [key]}));
    a.run("mail.delete", json!({"keys": [key]}));
    // In Deleted Items, deleting is for good.
    let trash = a.session.account("sample").and_then(|x| x.folder(mailcraft_engine::model::FolderRole::Trash)).map(|f| f.path.clone()).unwrap();
    a.run("folder.open", json!({"account": "sample", "folder": trash}));
    let key = a.session.list.first().map(|m| m.key.to_id()).expect("what was just deleted");
    asked(&mut a, "mail.delete", json!({"keys": [key]}));
    // The ways round those: a row's delete there; AutoArchive set to delete for good or to
    // archive to a file, run now, or every folder made to delete; a key from an attachment, an
    // older certificate, a data file imported; guests told on a change though `notify` is false
    // (deleting alone heeds it); an occurrence's own guests.
    a.session.run("autoArchive.set", &json!({"delete": false})).unwrap();
    asked(&mut a, "list.rowAction", json!({"key": key, "action": "flag"}));
    asked(&mut a, "autoArchive.set", json!({"everyDays": 14}));
    // Archiving to the file already chosen, with its question off.
    asked(&mut a, "autoArchive.set", json!({"everyDays": 1, "prompt": false}));
    asked(&mut a, "autoArchive.applyToAll", json!({}));
    for (command, params) in [
        ("list.rowAction", json!({"key": key, "action": "delete"})),
        ("autoArchive.set", json!({"delete": true})),
        ("autoArchive.set", json!({"path": "C:/elsewhere/archive.pst"})),
        ("autoArchive.folder", json!({"folder": "INBOX", "archive": "own", "delete": true})),
        ("autoArchive.run", json!({})),
        ("security.useOlder", json!({"older": "AB:CD"})),
        ("account.importPst", json!({"path": "C:/elsewhere/old.pst"})),
        ("account.restartImport", json!({"path": "C:/elsewhere/old.pst"})),
        ("event.create", json!({"summary": "Review", "start": "2026-12-01T10:00", "attendees": "guest@example.org"})),
    ] {
        asked(&mut a, command, params);
    }
    // Keeping the key a message brings, or importing one from a file, theirs or the user's own
    // secret key, is the user's own, as confirming one is: not even asked.
    for command in ["pgp.importAttached", "pgp.importPublic", "pgp.confirmKnown", "pgp.import", "security.import", "security.useKey"] {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": {"index": 0}}));
        assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("the user's own")), "{command}: {answer:?}");
    }
    // Set to delete already: its schedule or question changed is asked about, as is every folder
    // made to follow it, a folder never archived, and deleting turned off.
    a.session.run("autoArchive.set", &json!({"delete": true})).unwrap();
    asked(&mut a, "autoArchive.applyToAll", json!({}));
    asked(&mut a, "autoArchive.set", json!({"prompt": false}));
    asked(&mut a, "autoArchive.folder", json!({"account": "sample", "folder": "INBOX", "archive": "off"}));
    asked(&mut a, "autoArchive.set", json!({"delete": false}));
    let series = a
        .session
        .run(
            "event.create",
            &json!({"account": server, "summary": "Standup", "start": "2026-12-02T09:00", "repeat": "daily", "attendees": "guest@example.org"}),
        )
        .unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    let at = a.session.find_event(&series).unwrap().1.event.start;
    // The user's series, its guests now on one occurrence alone.
    a.session.run("event.update", &json!({"uid": series, "attendees": ""})).unwrap();
    a.session.run("event.update", &json!({"uid": series, "occurrence": at, "attendees": "guest@example.org"})).unwrap();
    assert!(a.session.find_event(&series).unwrap().1.event.attendees.is_empty());
    asked(&mut a, "event.move", json!({"uid": series, "occurrence": at, "by": 3600}));
    asked(&mut a, "event.move", json!({"uid": series, "occurrence": at + 86_400, "by": 3600}));
    // The safe ones, with what they're given.
    ran(&mut a, "folder.open", json!({"account": "sample", "folder": "INBOX"}));
    ran(&mut a, "search.run", json!({"query": "budget"}));
    ran(&mut a, "view.textBigger", json!({}));
    ran(&mut a, "mail.new", json!({}));
    ran(&mut a, "compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi"}));
    ran(&mut a, "compose.discard", json!({}));
    // Listed as agents see them: what may ask isn't said to run without asking.
    // Every one of them, a page at a time: they're more than an answer holds.
    let (mut listed, mut at) = (Vec::new(), json!(0));
    while !at.is_null() {
        let AgentAnswer::Now(Ok(page)) = a.agent_request("engine.commands", &json!({"offset": at})) else { panic!("a page") };
        assert!(page.to_string().len() < 110_000 && !page["commands"].as_array().unwrap().is_empty());
        listed.extend(page["commands"].as_array().unwrap().clone());
        at = page["nextOffset"].clone();
        assert!(!at.is_null() || page["total"] == listed.len(), "all of them");
    }
    let unasked = |id: &str| listed.iter().find(|c| c["id"] == id).map(|c| c["withoutAsking"].clone());
    assert_eq!(unasked("view.calendar"), Some(json!(true)));
    for id in ["compose.send", "account.update", "event.create", "mail.delete"] {
        assert_eq!(unasked(id), Some(json!(false)), "{id}");
    }
}

/// Issue #255, as the tester met it: the question said in words (the event and its occurrence,
/// whom to), the JSON folded away; a notification as it comes up (the window was easy to miss);
/// and a command that asks a server answered with the server's answer, not `pending`.
#[test]
fn an_ask_reads_in_words_is_announced_and_a_servers_answer_is_awaited() {
    let (mut a, _) = app("agents-words");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let shown = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    a.services = Box::new(Recorder(shown.clone()));
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let p = json!({"summary": "Delegation check", "start": "2026-10-22T14:00", "attendees": "Zoe Park <zoe@studio.example>"});
    let uid = a.session.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    // Zoe's meeting, the user her guest: one's own isn't forwarded, nor asked about (issue #469).
    for e in a.session.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == uid) {
        let who = |email: &str, partstat: &str| mailcraft_engine::model::ical::Attendee {
            email: email.into(),
            partstat: partstat.into(),
            ..Default::default()
        };
        e.event.organizer = Some(who("zoe@studio.example", ""));
        e.event.attendees = vec![who("riley@studio.example", "ACCEPTED")];
    }
    let at = a.session.find_event(&uid).unwrap().1.event.start;
    let params = json!({"uid": uid, "occurrence": at, "to": "Jane Doe <jane@studio.example>"});
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "invite.forward", "params": params})) else {
        panic!("asked")
    };
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    assert!(texts.iter().any(|t| t.starts_with("Event: “Delegation check”, Thu 2026-10-22")), "{texts:?}");
    assert!(texts.iter().any(|t| t == "To: Jane Doe <jane@studio.example>"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Details") && !texts.iter().any(|t| t.contains("\"occurrence\"")), "the JSON folded: {texts:?}");
    let said = shown.lock().unwrap().clone();
    assert!(matches!(said.as_slice(), [(title, body)] if title == "An AI agent asks" && body.contains("Delegation check")), "{said:?}");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(shown.lock().unwrap().len(), 1, "said once");
    a.agent_withdraw(ticket);

    // A server's answer awaited: given once it came, under the same ticket.
    let id = a.session.run("account.add", &json!({"email": "ann@mc31.test", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "rules.server", "params": {"account": id}})) else {
        panic!("asked")
    };
    a.agent_decide(ticket, true, false);
    frame(&ctx, &mut a, vec![]);
    assert!(a.agent_decisions().is_empty(), "not yet");
    let rules = mailcraft_engine::model::organize::ServerRules { other_script: Some("sogo".into()), ..Default::default() };
    a.session.apply(mailcraft_engine::model::Event::ServerRules { account: id, rules: Some(rules), error: None });
    frame(&ctx, &mut a, vec![]);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(t, Ok(v))] if *t == ticket && v["rules"]["otherScript"] == "sogo"), "{decided:?}");
}

/// GHSA-j6hp-9m89-5m2c: always allowing a command never waives the question its own rule asks
/// (sending, an account's servers, deleting for good), and that question offers no Always allow,
/// which would ask again; a Send says what it sends, and a check of an account's settings at
/// other servers says where they are and that its password goes there.
#[test]
fn always_allowed_still_asks_and_says_what_runs() {
    let (mut a, _) = app("agents-always-asks");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    // Always allowed (MailCraft offered it for every command, before that was refused): asked
    // all the same.
    a.session.prefs.agents_always.push("compose.send".into());
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "cc": "bo@example.org", "subject": "Plans", "body": "Hi"}));
    let answer = a.agent_request("engine.execute", &json!({"command": "compose.send"}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    for want in ["To: ann@example.org", "Cc: bo@example.org", "Subject: \u{201c}Plans\u{201d}"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    assert!(texts.iter().any(|t| t.starts_with("From: ") && t.contains('@')), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Allow") && !texts.iter().any(|t| t == "Always allow"), "{texts:?}");
    a.agent_withdraw(ticket);
    a.run("compose.discard", json!({}));

    // The safe ones allowed: an account's settings checked as they are, asked about; at another
    // server, saying where.
    let id = a.session.run("account.add", &json!({"email": "zoe@mc31.test", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    a.run("options.agentsAlwaysAll", json!({"on": true}));
    let as_kept = a.agent_request("engine.execute", &json!({"command": "account.check", "params": {"account": id}}));
    let AgentAnswer::Asking(ticket) = as_kept else { panic!("{as_kept:?}") };
    a.agent_withdraw(ticket);
    let elsewhere = json!({"account": id, "smtpHost": "smtp.elsewhere.example", "smtpSecurity": "none"});
    let answer = a.agent_request("engine.execute", &json!({"command": "account.check", "params": elsewhere}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
    assert!(a.session.take_jobs().is_empty(), "nothing checked before the user allows it");
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    assert!(texts.iter().any(|t| t.starts_with("Outgoing server: smtp.elsewhere.example:") && t.ends_with(", not encrypted")), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("The password it has goes to smtp.elsewhere.example:")), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Always allow"), "{texts:?}");
    a.agent_withdraw(ticket);
}

/// The words of the question waiting, as drawn.
fn asked(a: &MailApp) -> Vec<String> {
    a.ui.agents.asks.first().map(|q| q.about.clone()).unwrap_or_default()
}

/// Found in review: Allow sent whatever message was open by then, not the one asked about, and
/// an agent could change it meanwhile. Changed, it isn't sent: it's asked about again, saying
/// so, and sent once allowed as it is.
#[test]
fn a_send_allowed_sends_what_was_asked_about() {
    let (mut a, _) = app("agents-send-changed");
    let ctx = egui::Context::default();
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi"}));
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "compose.send"})) else { panic!("asked") };
    // Meanwhile, to someone else.
    a.run("compose.update", json!({"to": "eve@elsewhere.example"}));
    a.agent_decide(ticket, true, false);
    assert!(a.session.compose.as_ref().is_some_and(|c| !c.sending), "not sent");
    assert!(a.agent_decisions().is_empty(), "still asking");
    assert!(a.ui.agents.asks.first().is_some_and(|q| q.changed && q.ticket == ticket));
    assert!(asked(&a).iter().any(|l| l == "To: eve@elsewhere.example"), "{:?}", asked(&a));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    assert!(texts.iter().any(|t| t == "The message changed after you were asked. This is what Send sends now:"), "{texts:?}");
    // A warning, in the warning colour: red is for what destroys.
    let out = sized_frame(&ctx, &mut a, egui::vec2(1280.0, 900.0), vec![]);
    let color = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.job.text.starts_with("The message changed after") => {
            let own = t.galley.job.sections.first().map(|x| x.format.color).filter(|c| *c != egui::Color32::PLACEHOLDER);
            Some(t.override_text_color.or(own).unwrap_or(t.fallback_color))
        }
        _ => None,
    });
    assert_eq!(color, Some(a.ui.tokens.warn));
    // Allowed as it is now: sent.
    a.agent_decide(ticket, true, false);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(t, Ok(_))] if *t == ticket), "{decided:?}");
}

/// Found in review: what the question said was drawn as given, so a subject's new line drew a
/// line that looked like the question's own, a direction mark turned it round, and a Bcc of
/// hundreds pushed Allow out of the window. Each hidden character shows as a mark, a long line
/// is cut short saying how much more; and every person and file is said (found in review: a
/// list of people past 200 characters said "and 1 more", and the files' names were cut short,
/// so an address or a file added among many was said nowhere).
#[test]
fn the_question_shows_what_it_says_as_it_is() {
    let (mut a, _) = app("agents-shown");
    let ctx = egui::Context::default();
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.run("mail.new", json!({}));
    let bcc: Vec<String> = (0..300).map(|i| format!("person{i}@elsewhere.example")).collect();
    let subject = "Plans\nTo: boss@example.org\u{202E}fdp.exe\u{3164}\u{FE0F}\u{E0041}\u{034F}";
    a.run(
        "compose.update",
        json!({"to": "ann@example.org", "bcc": bcc.join("; "), "subject": subject, "body": "Hi", "replyTo": "replies@elsewhere.example"}),
    );
    if let Some(c) = a.session.compose.as_mut() {
        c.send_after = Some(NOW + 86_400);
        for i in 0..40 {
            let name = format!("report-{i}-{}.pdf", "x".repeat(60));
            c.attachments.push(mailcraft_engine::mime::OutAttachment {
                name,
                mime: "application/pdf".into(),
                data: vec![b'%'],
                ..Default::default()
            });
        }
    }
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "compose.send"})) else { panic!("asked") };
    let about = asked(&a);
    let files = about.iter().find(|l| l.starts_with("Files: ")).cloned().unwrap_or_default();
    assert!(files.contains(&format!("report-39-{}.pdf", "x".repeat(60))) && files.matches("report-").count() == 40, "{files}");
    let subject = about.iter().find(|l| l.starts_with("Subject: ")).cloned().unwrap_or_default();
    for mark in ["[U+000A]", "[U+202E]", "[U+3164]", "[U+FE0F]", "[U+E0041]", "[U+034F]"] {
        assert!(subject.contains(mark), "{mark}: {subject}");
    }
    assert!(about.iter().all(|l| !l.contains('\n') && !l.contains('\u{202E}')), "{about:?}");
    let bcc = about.iter().find(|l| l.starts_with("Bcc: ")).cloned().unwrap_or_default();
    assert!(bcc.contains("person0@") && bcc.ends_with("person299@elsewhere.example") && !bcc.contains(" more"), "{bcc}");
    assert_eq!(bcc.matches("@elsewhere.example").count(), 300);
    assert!(about.iter().any(|l| l == "Replies go to: replies@elsewhere.example"), "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("Sent no sooner than ")), "{about:?}");
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    assert!(texts.iter().any(|t| t == "Allow"), "{texts:?}");
}

/// Found in review: a Quick Step that forwards asked as its name alone, not saying to whom.
#[test]
fn a_quick_step_that_forwards_says_to_whom() {
    let (mut a, _) = app("agents-quick-forward");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.session.run("quickStep.create", &json!({"name": "Pass on", "forward": {"to": "fwd@elsewhere.example"}})).unwrap();
    let keys: Vec<String> = a.session.list.iter().take(1).map(|m| m.key.to_id()).collect();
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "quickStep.run", "params": {"name": "Pass on", "keys": keys}}))
    else {
        panic!("asked")
    };
    assert!(asked(&a).iter().any(|l| l == "Forwards each message to: fwd@elsewhere.example"), "{:?}", asked(&a));
}

/// Found in review: a check of an account's own settings said its servers and user name
/// whatever changed, not a certificate trusted or how it signs in, and that its password goes
/// even when the agent gave one. It says each thing that differs from how the account is kept,
/// and the password only when the one kept goes.
#[test]
fn checking_an_account_says_what_differs() {
    let (mut a, _) = app("agents-check-differs");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let id = a.session.run("account.add", &json!({"email": "zoe@mc31.test", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    let fp = "ab12".repeat(16);
    let params = json!({"account": id, "username": "admin", "signIn": "ntlm", "trustedCertificates": [fp]});
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "account.check", "params": params})) else {
        panic!("asked")
    };
    let about = asked(&a);
    let trusted = format!("Trusts certificate {fp}");
    for want in ["Signs in as: admin", "Sign-in: NTLM (Secure Password Authentication)", trusted.as_str()] {
        assert!(about.iter().any(|l| l == want), "{want}: {about:?}");
    }
    assert_eq!(about.iter().filter(|l| l.starts_with("The password it has goes to ")).count(), 2, "{about:?}");
    assert!(!about.iter().any(|l| l.starts_with("Incoming server") || l.starts_with("Outgoing server")), "unchanged: {about:?}");
    a.agent_withdraw(ticket);
    // Asked about as kept (agents not let run commands unasked): nothing differs, but the
    // password kept goes, and that's said (found in review: it said nothing at all).
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "account.check", "params": {"account": id}})) else {
        panic!("asked")
    };
    let about = asked(&a);
    assert!(about.len() == 2 && about.iter().all(|l| l.starts_with("The password it has goes to ")), "{about:?}");
    a.agent_withdraw(ticket);
    // Asked about a certificate trusted alone: the password kept goes, and that's said.
    let params = json!({"account": id, "trustedCertificates": ["cd".repeat(32)]});
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "account.check", "params": params})) else {
        panic!("asked")
    };
    assert!(asked(&a).iter().any(|l| l.starts_with("The password it has goes to ")), "{:?}", asked(&a));
    a.agent_withdraw(ticket);
    // Another address: said.
    let params = json!({"account": id, "email": "zoe@elsewhere.example"});
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "account.check", "params": params})) else {
        panic!("asked")
    };
    assert!(asked(&a).iter().any(|l| l == "Account's address: zoe@elsewhere.example"), "{:?}", asked(&a));
    a.agent_withdraw(ticket);
    // A password given: not the one kept.
    let params = json!({"account": id, "username": "admin", "password": "another"});
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "account.check", "params": params})) else { panic!("asked") };
    assert!(!asked(&a).iter().any(|l| l.starts_with("The password it has goes")), "{:?}", asked(&a));
}

/// Found in review: commands asked about every time were still listed under Run without asking,
/// and could be added there. They can't, and those kept from before stay, unlisted, and count
/// for nothing: every command not marked safe is one, and its question offers no Always allow,
/// where a safe one's does.
#[test]
fn a_command_asked_every_time_isnt_run_without_asking() {
    let (mut a, _) = app("agents-always-every-time");
    assert!(a.session.run("options.agentsAlways", &json!({"allow": "compose.send"})).is_err());
    assert!(a.session.run("options.agentsAlways", &json!({"allow": "mail.markRead"})).is_err());
    a.session.prefs.agents_always = vec!["compose.send".into(), "mail.markRead".into(), "view.calendar".into()];
    a.run("options.agents", json!({"on": true}));
    let ctx = egui::Context::default();
    let _tall = super::windows::layout::Dressed::new(egui::vec2(1280.0, 8000.0), "");
    a.ui.backstage = Some(crate::backstage::Backstage::new(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Agents);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 8000.0));
    let listed = |id: &str| texts.iter().any(|t| t == id);
    assert!(!listed("compose.send") && !listed("mail.markRead") && listed("view.calendar"), "{texts:?}");
    a.session.run("options.agentsAlways", &json!({"allow": "view.tasks"})).unwrap();
    assert_eq!(a.session.prefs.agents_always, ["compose.send", "mail.markRead", "view.calendar", "view.tasks"]);
    a.ui.backstage = None;
    a.run("options.agentsRun", json!({"on": true}));
    let key = a.session.list.first().map(|m| m.key.to_id()).unwrap();
    for (command, params, offered) in [("mail.markRead", json!({"keys": [key]}), false), ("view.people", json!({}), true)] {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{command}: {answer:?}") };
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
        assert!(texts.iter().any(|t| t == "Allow"), "{texts:?}");
        assert_eq!(texts.iter().any(|t| t == "Always allow"), offered, "{command}: {texts:?}");
        a.agent_withdraw(ticket);
    }
}

/// Found in review: a Send asked about with no message being written was never checked, and
/// one written before Allow went out unasked about. It's refused at once.
#[test]
fn a_send_with_nothing_written_isnt_asked_about() {
    let (mut a, _) = app("agents-send-nothing");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let answer = a.agent_request("engine.execute", &json!({"command": "compose.send"}));
    assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("nothing to send")), "{answer:?}");
    assert!(a.ui.agents.asks.is_empty());
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "eve@elsewhere.example", "subject": "Plans", "body": "Hi"}));
    assert!(a.session.compose.as_ref().is_some_and(|c| !c.sending), "nothing sent");
}

/// Found in review: what Allow compared was a list of the message's parts written by hand, and a
/// pasted table, the signature, the quoted message, importance and more weren't on it. It's what
/// Send builds, whole: a table changed meanwhile is asked about again.
#[test]
fn a_table_changed_after_the_question_isnt_sent() {
    let (mut a, _) = app("agents-send-table");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Prices", "body": "Prices:\n"}));
    a.run("compose.pasteHtml", json!({"html": "<table><tr><td>Poster</td><td>100</td></tr></table>"}));
    assert_eq!(a.session.compose.as_ref().map(|c| c.tables.len()), Some(1));
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "compose.send"})) else { panic!("asked") };
    if let Some(t) = a.session.compose.as_mut().and_then(|c| c.tables.first_mut()) {
        t.code = t.code.replace("100", "999");
    }
    a.agent_decide(ticket, true, false);
    assert!(a.session.compose.as_ref().is_some_and(|c| !c.sending), "not sent");
    assert!(a.ui.agents.asks.first().is_some_and(|q| q.changed && q.ticket == ticket));
}
