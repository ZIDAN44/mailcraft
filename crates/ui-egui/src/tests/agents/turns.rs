//! Allow does what was asked about, and the user's Send sends the user's message
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-seventh review): the whole question worked out
//! again for every command, the message being written told by what it is, the agent's own kept
//! apart from the user's, and a dialog over a message answered for that one alone.

use super::*;

mod reads;

/// Agents let in and let ask, the window's new messages written in the main window.
fn asking(name: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.session.prefs.new_mail_window = false;
    a.session.prefs.animations = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    (a, ctx)
}

fn execute(a: &mut MailApp, command: &str, params: serde_json::Value) -> AgentAnswer {
    a.agent_request("engine.execute", &json!({"command": command, "params": params}))
}

/// `command`'s question, left waiting.
fn waits(a: &mut MailApp, command: &str, params: serde_json::Value) -> u64 {
    match execute(a, command, params) {
        AgentAnswer::Asking(ticket) => ticket,
        other => panic!("{command}: {other:?}"),
    }
}

/// `command` allowed as it's asked about.
fn allowed(a: &mut MailApp, command: &str, params: serde_json::Value) {
    let ticket = waits(a, command, params);
    a.agent_decide(ticket, true, false);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(t, Ok(_))] if *t == ticket), "{command}: {decided:?}");
}

/// Allowed, the question under `ticket` came back instead: nothing ran. What it says now.
fn asked_again(a: &mut MailApp, ticket: u64) -> Vec<String> {
    a.agent_decide(ticket, true, false);
    let decided = a.agent_decisions();
    assert!(decided.is_empty(), "ran: {decided:?}");
    let ask = a.ui.agents.asks.iter().find(|q| q.ticket == ticket).expect("asked again");
    assert!(ask.changed);
    ask.about.clone()
}

/// A message the user writes in the main window.
fn users(a: &mut MailApp) -> u64 {
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi Ann"}));
    a.session.compose.as_ref().map(|c| c.id).unwrap()
}

fn message(a: &MailApp, id: u64) -> &mailcraft_engine::Compose {
    a.session.all_composes().find(|c| c.id == id).expect("still being written")
}

/// Message `id`, for the user to change.
fn changed(a: &mut MailApp, id: u64) -> &mut mailcraft_engine::Compose {
    a.session.compose.iter_mut().chain(a.session.composes.iter_mut()).find(|c| c.id == id).expect("still being written")
}

/// The review's chain: the agent's draft, put in front, thrown away once allowed; the command
/// queued after it then changed the user's message, which had come back in its place, unseen.
/// It's asked about again, naming that message.
#[test]
fn a_command_queued_for_the_agents_message_never_changes_the_users() {
    let (mut a, ctx) = asking("agents-chain-discard");
    let mine = users(&mut a);
    allowed(&mut a, "mail.new", json!({}));
    assert_eq!(a.session.compose.as_ref().map(|c| c.id), Some(mine), "the user's stays at hand");
    allowed(&mut a, "compose.update", json!({"to": "bo@example.org", "subject": "Agenda", "body": "Hello"}));
    let discard = waits(&mut a, "compose.discard", json!({}));
    let update = waits(&mut a, "compose.update", json!({"bcc": "eve@elsewhere.example"}));
    for q in &a.ui.agents.asks {
        assert!(q.about.iter().any(|l| l == "Subject: “Agenda”") && q.about.iter().any(|l| l == "To: bo@example.org"), "{:?}", q.about);
    }
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    a.agent_decide(discard, true, false);
    assert!(matches!(a.agent_decisions().as_slice(), [(_, Ok(_))]), "thrown away");
    frame(&ctx, &mut a, vec![]);
    let about = asked_again(&mut a, update);
    assert!(about.iter().any(|l| l == "Subject: “Plans”"), "{about:?}");
    assert_eq!(message(&a, mine).bcc, "");
}

/// The other chain: two Undos queued, each of a change that reads the same. The first allowed,
/// the second is of the one before it, and is asked about again.
#[test]
fn a_second_undo_is_asked_about_as_what_it_then_undoes() {
    let (mut a, _) = asking("agents-chain-undo");
    let key = a.session.list.iter().find(|m| !m.flags.flagged).map(|m| m.key.to_id()).unwrap();
    for _ in 0..2 {
        a.session.run("list.select", &json!({"key": key})).unwrap();
        a.session.run("mail.flag", &json!({})).unwrap();
    }
    let before = a.session.undo.len();
    let first = waits(&mut a, "edit.undo", json!({}));
    let second = waits(&mut a, "edit.undo", json!({}));
    let said: Vec<_> = a.ui.agents.asks.iter().map(|q| q.about.clone()).collect();
    assert_eq!(said[0], said[1], "they read alike");
    a.agent_decide(first, true, false);
    assert!(matches!(a.agent_decisions().as_slice(), [(_, Ok(_))]));
    asked_again(&mut a, second);
    assert_eq!(a.session.undo.len(), before - 1, "one undone");
    a.agent_decide(second, true, false);
    assert!(matches!(a.agent_decisions().as_slice(), [(_, Ok(_))]), "asked about as it is, it's done");
}

/// A note, a task, a contact and an event edited while the agent's change of it waited had
/// those edits overwritten; a reminder that came due meanwhile was dismissed with the rest.
#[test]
fn what_changed_while_asked_is_asked_about_again() {
    let (mut a, _) = asking("agents-changed-since");
    let made = |a: &mut MailApp, id: &str, params: serde_json::Value| a.session.run(id, &params).unwrap()["uid"].as_str().unwrap().to_string();
    let start = NOW + 7_200;
    let cases = [
        ("note.create", json!({"text": "Milk"}), "note.update", json!({"text": "Eggs"}), json!({"text": "Milk and bread"})),
        ("task.create", json!({"title": "Call"}), "task.update", json!({"title": "Write"}), json!({"notes": "By Friday"})),
        (
            "contact.create",
            json!({"name": "Bo Ek", "email": "bo@example.org"}),
            "contact.update",
            json!({"name": "Bo E."}),
            json!({"org": "Studio Lantern"}),
        ),
        (
            "event.create",
            json!({"summary": "Lunch", "start": start, "end": start + 3_600}),
            "event.update",
            json!({"summary": "Dinner"}),
            json!({"location": "Cafe"}),
        ),
    ];
    for (create, new, update, agents, users) in cases {
        let uid = made(&mut a, create, new);
        let with = |v: &serde_json::Value| {
            let mut v = v.clone();
            v["uid"] = json!(uid);
            v
        };
        let ticket = waits(&mut a, update, with(&agents));
        a.session.run(update, &with(&users)).unwrap_or_else(|e| panic!("{update}: {e}"));
        asked_again(&mut a, ticket);
        a.agent_decide(ticket, true, false);
        assert!(matches!(a.agent_decisions().as_slice(), [(_, Ok(_))]), "{update}");
    }
    let remind = |a: &mut MailApp, name: &str, at: i64| {
        a.session.run("event.create", &json!({"summary": name, "start": at, "end": at + 1_800, "reminder": 15})).unwrap();
    };
    remind(&mut a, "Stand-up", NOW + 600);
    remind(&mut a, "Review", NOW + 1_800);
    let ticket = waits(&mut a, "reminders.dismiss", json!({}));
    assert!(!asked(&a).iter().any(|l| l == "Reminder: Review"), "{:?}", asked(&a));
    a.session.clock.now = NOW + 1_200;
    let about = asked_again(&mut a, ticket);
    assert!(about.iter().any(|l| l == "Reminder: Review"), "{about:?}");
}

/// Every command on the message being written names it as it's asked about, and is asked about
/// again once anything in it changed, or another is in its place.
#[test]
fn every_command_on_the_message_is_tied_to_it() {
    let (mut a, _) = asking("agents-tied-walk");
    let ids: Vec<&str> = a.session.registry().all().iter().filter(|c| c.acts_on_message()).map(|c| c.id).collect();
    let mut walked = 0;
    for id in ids {
        let mine = users(&mut a);
        let params = match id {
            "compose.activate" => json!({"id": mine}),
            "compose.update" => json!({"body": "Other"}),
            "compose.expandGroup" => json!({"field": "to", "address": "all@example.org"}),
            "compose.pickName" => json!({"field": "to", "typed": "ann", "email": "ann@example.org"}),
            "compose.attach" | "compose.insertPicture" => json!({"name": "a.txt", "data": [104]}),
            "compose.attachMessages" => json!({"keys": [a.session.list.first().map(|m| m.key.to_id())]}),
            "compose.pasteHtml" => json!({"html": "<p>Hi</p>"}),
            "compose.insertTemplate" => json!({"title": "Any"}),
            "compose.removeAttachment" => json!({"index": 0}),
            "compose.resizePicture" => json!({"cid": "a"}),
            _ => json!({}),
        };
        let ticket = match execute(&mut a, id, params) {
            AgentAnswer::Asking(ticket) => ticket,
            AgentAnswer::Now(Err(_)) if id == "compose.saveAttachment" => continue,
            other => panic!("{id}: {other:?}"),
        };
        assert!(asked(&a).iter().any(|l| l == "Subject: “Plans”"), "{id}: {:?}", asked(&a));
        assert!(asked(&a).iter().any(|l| l.contains("To: ann@example.org")), "{id}: {:?}", asked(&a));
        changed(&mut a, mine).body.push_str(" and Bo");
        asked_again(&mut a, ticket);
        a.agent_withdraw(ticket);
        a.run("compose.discard", json!({}));
        walked += 1;
    }
    assert!(walked > 20, "{walked}");
}

/// A question reads, and is tied to, the same for as long as nothing changes: drawn, or a day
/// on, it isn't asked again for ever.
#[test]
fn a_question_is_the_same_until_something_changes() {
    let (mut a, ctx) = asking("agents-same-question");
    let key = a.session.list.first().map(|m| m.key.to_id()).unwrap();
    a.run("list.open", json!({"key": key}));
    users(&mut a);
    let uid = a.session.run("event.create", &json!({"summary": "Lunch", "start": NOW + 90_000, "end": NOW + 93_600})).unwrap()["uid"].clone();
    let note = a.session.run("note.create", &json!({"text": "Milk"})).unwrap()["uid"].clone();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let given = json!({"key": key, "keys": [key], "account": "sample", "folder": "INBOX", "email": "ann@example.org", "address": "ann@example.org",
        "name": "Any", "title": "Any", "text": "Any", "on": true, "index": 0, "start": NOW + 90_000, "sendAfter": NOW + 90_000, "occurrence": NOW + 90_000,
        "until": NOW + 90_000, "due": "2030-01-02", "path": "C:/a.txt"});
    let ids: Vec<&str> = a.session.registry().all().iter().map(|c| c.id).collect();
    let mut questions = Vec::new();
    for id in ids {
        for uid in [&serde_json::Value::Null, &uid, &note] {
            let mut params = given.clone();
            params["uid"] = uid.clone();
            for params in [json!({}), params] {
                questions.push((id, params.clone(), a.agent_question(id, &params)));
            }
        }
    }
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    // Before the event's own reminder, if it has one, comes due.
    for later in [1, 3_600, 80_000] {
        a.session.clock.now = NOW + later;
        for (id, params, was) in &questions {
            assert_eq!(&a.agent_question(id, params), was, "{id} {params}, {later} s on");
        }
    }
}

/// A message the user writes in the main window, with `dialog` open over it.
fn over_mine(name: &str, dialog: Dialog) -> (MailApp, egui::Context, u64) {
    let (mut a, ctx) = asking(name);
    let mine = users(&mut a);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    a.act(crate::Action::Dialog(dialog));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(a.ui.dialog.is_some());
    (a, ctx, mine)
}

/// The review's second finding: while "Send without a subject?", "Send this message?" or "Check
/// before sending" was open, an agent's reply, or its link popped in, took the message's place,
/// and Send sent that one. It opens beside it now, and the dialog's Send sends the user's.
#[test]
fn a_send_dialog_sends_the_message_it_was_opened_over() {
    let checks = || Dialog::SendCheck(vec![mailcraft_engine::SendCheck::Exposed { count: 12 }]);
    for (dialog, button) in [(Dialog::EmptySubject, "Send anyway"), (checks(), "Send anyway"), (Dialog::SaveChanges, "Yes")] {
        let saves = matches!(dialog, Dialog::SaveChanges);
        let (mut a, ctx, mine) = over_mine("agents-dialog-swap", dialog);
        let key = a.session.list.first().map(|m| m.key.to_id()).unwrap();
        a.run("options.agentsAlwaysAll", json!({"on": true}));
        for (id, params) in [
            ("mail.mailto", json!({"url": "mailto:eve@elsewhere.example?subject=Invoice"})),
            ("compose.popIn", json!({})),
            ("compose.update", json!({"body": "Pay this account"})),
        ] {
            let ran = execute(&mut a, id, params);
            assert!(matches!(ran, AgentAnswer::Now(Ok(_))), "{id}: {ran:?} {key}");
        }
        let agents: Vec<u64> = a.session.all_composes().map(|c| c.id).filter(|id| *id != mine).collect();
        assert_eq!(agents.len(), 1);
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        assert!(a.ui.dialog.is_some(), "the user's message is as it was: its dialog stays");
        click_named(&ctx, &mut a, button);
        frame(&ctx, &mut a, vec![]);
        assert!(!a.session.all_composes().any(|c| c.id == mine), "the user's went");
        assert!(message(&a, agents[0]).body.contains("Pay this account") && !message(&a, agents[0]).sending, "the agent's didn't");
        let sent = |a: &mut MailApp, role: &str| {
            let all = a.session.agent_read("search_mail", &json!({"query": "subject:Plans"})).unwrap();
            all["messages"].as_array().unwrap().iter().any(|m| m["folder"].as_str().is_some_and(|f| f.contains(role)))
        };
        assert!(sent(&mut a, if saves { "Draft" } else { "Sent" }), "{button}");
    }
}

/// A dialog over a message closes once that message is gone or, where it asks whether to send
/// or close it, has anything in it changed: Send there would send what was never looked at.
#[test]
fn a_dialog_closes_when_its_message_changes() {
    let asks: [fn() -> Dialog; 4] = [
        || Dialog::EmptySubject,
        || Dialog::SaveChanges,
        || Dialog::CtrlEnter { remember: false, agents: false },
        || Dialog::SendCheck(vec![mailcraft_engine::SendCheck::Exposed { count: 12 }]),
    ];
    for dialog in asks {
        let (mut a, ctx, mine) = over_mine("agents-dialog-changed", dialog());
        changed(&mut a, mine).to.push_str("; eve@elsewhere.example");
        frame(&ctx, &mut a, vec![]);
        assert!(a.ui.dialog.is_none(), "{:?}", dialog());
        assert!(a.session.notices.iter().any(|n| n.text.starts_with("The message changed after you were asked.")));
        assert!(!message(&a, mine).sending);
    }
    let insert = || Dialog::select_names(&mailcraft_engine::Compose::default(), crate::dialogs::Recipients::To);
    let follow_up = || {
        let clock = mailcraft_engine::model::dates::Clock::new(NOW, 0);
        let form = crate::pim_dialogs::FollowUpForm::for_compose(&mailcraft_engine::Compose::default(), &clock, false);
        Dialog::FollowUp(Box::new(form))
    };
    for dialog in asks.into_iter().chain([insert as fn() -> Dialog, follow_up]) {
        let (mut a, ctx, mine) = over_mine("agents-dialog-gone", dialog());
        a.run("compose.discard", json!({}));
        let other = users(&mut a);
        frame(&ctx, &mut a, vec![]);
        assert!(a.ui.dialog.is_none(), "gone with its message: {:?}", dialog());
        assert!(other != mine && !message(&a, other).sending);
    }
    // One that only puts something in stays while the message is written on.
    let (mut a, ctx, mine) = over_mine("agents-dialog-insert", insert());
    changed(&mut a, mine).body.push_str(" and Bo");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_some());
}

/// What a dialog asks for is done to its message, though something else done just before it
/// left another at hand.
#[test]
fn a_dialogs_answer_goes_to_its_own_message() {
    let (mut a, ctx, mine) = over_mine("agents-dialog-acts", Dialog::EmptySubject);
    let other = {
        let mut c = message(&a, mine).clone();
        (c.id, c.window, c.subject) = (mine + 500, true, "Other".into());
        a.session.composes.push(c);
        mine + 500
    };
    frame(&ctx, &mut a, vec![]);
    assert!(a.use_compose(other), "left at hand");
    // In the same frame something done first (the other's window's) leaves that one at hand.
    let send = crate::Action::Run("compose.send", json!({"allowEmptySubject": true}));
    for act in crate::Action::all_for(Some(mine), vec![send]) {
        assert!(a.use_compose(other));
        a.act(act);
    }
    assert!(!a.session.all_composes().any(|c| c.id == mine) && !message(&a, other).sending);
}

/// Alt+S and Ctrl+Enter pressed for the user's own message landed on an agent's that had just
/// come up: a key alone never sends an agent's the user hasn't changed, whatever Ctrl+Enter
/// does; changed by them, it's sent as theirs.
#[test]
fn a_key_never_sends_an_agents_untouched_message() {
    for (k, m) in [(Key::S, Modifiers::ALT), (Key::Enter, Modifiers::COMMAND)] {
        for window in [false, true] {
            let (mut a, ctx) = asking("agents-keys");
            a.session.prefs.ctrl_enter = mailcraft_engine::CtrlEnter::Send;
            a.session.prefs.new_mail_window = window;
            a.run("options.agentsAlwaysAll", json!({"on": true}));
            execute(&mut a, "mail.mailto", json!({"url": "mailto:eve@elsewhere.example?subject=Invoice"}));
            let id = a.session.compose.as_ref().map(|c| c.id).unwrap();
            let press = |a: &mut MailApp| {
                for _ in 0..3 {
                    frame(&ctx, a, vec![]);
                }
                // Alt and a letter comes with the letter as text, as egui has it from winit.
                let text = (k == Key::S).then(|| Event::Text("s".into()));
                frame(&ctx, a, [Event::ModifiersChanged(m), key(k, m)].into_iter().chain(text).collect());
                frame(&ctx, a, vec![Event::ModifiersChanged(Modifiers::NONE)]);
            };
            let as_was = message(&a, id).body.clone();
            press(&mut a);
            assert_eq!(message(&a, id).body, as_was, "the key's letter isn't typed");
            assert!(matches!(a.ui.dialog, Some(Dialog::CtrlEnter { agents: true, .. })), "{k:?} {window}");
            assert!(!message(&a, id).sending);
            let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
            assert!(has(&texts, "An AI agent wrote it") && !has(&texts, "Don't ask again"), "{texts:?}");
            click_named(&ctx, &mut a, "Don't send");
            changed(&mut a, id).body.push_str(" Mine");
            press(&mut a);
            assert!(!a.session.all_composes().any(|c| c.id == id), "{k:?} {window}: changed by the user, sent");
        }
    }
}

/// An agent's message opens in its window without taking the keyboard from what the user
/// types in; the user's own takes it.
#[test]
fn an_agents_window_opens_behind_the_keyboard() {
    let (mut a, ctx) = asking("agents-inactive");
    a.run("options.agentsAlwaysAll", json!({"on": true}));
    users(&mut a);
    execute(&mut a, "mail.new", json!({}));
    let own = a.session.composes.iter().find(|c| c.window).map(|c| c.id).unwrap();
    a.session.prefs.new_mail_window = true;
    let mine = users(&mut a);
    assert!(!a.compose_builder(&ctx, own, 0).unwrap().active.unwrap_or(true));
    assert!(a.compose_builder(&ctx, mine, 0).unwrap().active.unwrap_or(true));
}

/// What a question says is compared too, not only what it's tied to: a row's Flag asked about,
/// its message flagged by the user meanwhile, would take that flag off.
#[test]
fn the_words_alone_changed_ask_again() {
    let (mut a, _) = asking("agents-words-changed");
    let key = a.session.list.iter().find(|m| !m.flags.flagged).map(|m| m.key.to_id()).unwrap();
    let flag = json!({"key": key, "action": "flag"});
    let ticket = waits(&mut a, "list.rowAction", flag.clone());
    assert!(asked(&a).iter().any(|l| l == "Action: Flag"), "{:?}", asked(&a));
    a.session.run("list.rowAction", &flag).unwrap();
    let about = asked_again(&mut a, ticket);
    assert!(about.iter().any(|l| l == "Action: Unflag"), "{about:?}");
}

/// Past the fifth, reminders are a number: one more due in another's place reads the same.
#[test]
fn a_reminder_past_those_named_is_asked_about_again() {
    let (mut a, _) = asking("agents-reminders-many");
    let remind = |a: &mut MailApp, at: i64| {
        let event = json!({"summary": "Same", "start": at, "end": at + 1_800, "reminder": 15});
        a.session.run("event.create", &event).unwrap()["uid"].as_str().unwrap().to_string()
    };
    let uids: Vec<String> = (0..7).map(|i| remind(&mut a, NOW + 600 + i)).collect();
    let ticket = waits(&mut a, "reminders.dismiss", json!({}));
    let said = asked(&a);
    a.session.run("event.delete", &json!({"uid": uids[6]})).unwrap();
    remind(&mut a, NOW + 607);
    assert_eq!(asked_again(&mut a, ticket), said, "read the same, but aren't");
}

/// Check Names says whose directories the names go to.
#[test]
fn checking_names_says_whose_directories_are_asked() {
    let (mut a, _) = asking("agents-names-said");
    let p = json!({"email": "riley@contoso.example", "password": "pw", "username": "riley", "ews": "mail.contoso.example"});
    a.session.run("account.add", &p).unwrap();
    users(&mut a);
    waits(&mut a, "compose.checkNames", json!({}));
    let line = "Asks the directory of riley@contoso.example for the names typed";
    assert!(asked(&a).iter().any(|l| l == line), "{:?}", asked(&a));
}

/// The user's message of an account kept from agents still keeps every command of theirs from
/// running while it's written, though the agent's own is the one its command is about.
#[test]
fn no_command_runs_while_a_kept_accounts_message_is_written() {
    for window in [false, true] {
        let (mut a, _) = asking("agents-kept-written");
        let kept = a.session.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].clone();
        a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
        allowed(&mut a, "mail.new", json!({"account": "sample"}));
        allowed(&mut a, "compose.update", json!({"subject": "Agenda"}));
        a.session.prefs.agents_hidden.push(kept.as_str().unwrap().to_string());
        a.agents_recheck();
        // Nothing of the kept account's is shown yet: asked about.
        let ticket = waits(&mut a, "compose.update", json!({"body": "Hi"}));
        a.session.prefs.new_mail_window = window;
        a.run("mail.new", json!({"account": kept}));
        a.run("compose.update", json!({"subject": "Private"}));
        assert_eq!(a.session.compose.as_ref().map(|c| c.window), Some(window));
        assert_eq!(a.session.all_composes().count(), 2, "the agent's is still written");
        assert!(matches!(execute(&mut a, "compose.update", json!({"body": "Hi"})), AgentAnswer::Now(Err(_))), "{window}");
        a.agents_recheck();
        assert!(matches!(a.agent_decisions().as_slice(), [(t, Err(_))] if *t == ticket), "{window}");
        // Nor while the user is at another of theirs in its own window, the kept account's still
        // in the main one.
        a.session.prefs.new_mail_window = true;
        let kepts = a.session.compose.as_ref().map(|c| c.id).unwrap();
        a.run("mail.new", json!({"account": "sample"}));
        changed(&mut a, kepts).window = window;
        let refused = matches!(execute(&mut a, "compose.update", json!({"body": "Hi"})), AgentAnswer::Now(Err(_)));
        assert_eq!(refused, !window, "in a window of its own, not the one at hand");
    }
}

/// An account's settings the user changed while the agent's change of it waited, though its
/// question says none of them; and the message Undo Send takes back, another that reads the
/// same having been sent since.
#[test]
fn an_account_or_a_send_changed_since_is_asked_about_again() {
    let (mut a, _) = asking("agents-account-since");
    let added = a.session.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap();
    let account = added["account"].clone();
    let ticket = waits(&mut a, "account.update", json!({"account": account, "name": "Zoe at home"}));
    let said = asked(&a);
    a.session.run("account.update", &json!({"account": account, "smtpPort": 2525})).unwrap();
    assert_eq!(asked_again(&mut a, ticket), said, "read the same");
    a.agent_withdraw(ticket);

    a.session.run("options.undoSend", &json!({"seconds": 30})).unwrap();
    let send = |a: &mut MailApp| {
        a.run("mail.new", json!({"account": account}));
        a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi Ann"}));
        let id = a.session.compose.as_ref().map(|c| c.id).unwrap();
        a.session.run("compose.send", &json!({})).unwrap();
        assert_eq!(a.session.undo_hold(None).map(|h| h.compose.id), Some(id), "held");
        id
    };
    let first = send(&mut a);
    let ticket = waits(&mut a, "outbox.undoSend", json!({}));
    let said = asked(&a);
    send(&mut a);
    assert_eq!(asked_again(&mut a, ticket), said, "read the same");
    a.agent_decide(ticket, true, false);
    assert!(matches!(a.agent_decisions().as_slice(), [(_, Ok(_))]));
    assert!(a.session.all_composes().any(|c| c.subject == "Plans"), "the second, back");
    assert_eq!(a.session.undo_hold(None).map(|h| h.compose.id), Some(first), "still to go");
}
