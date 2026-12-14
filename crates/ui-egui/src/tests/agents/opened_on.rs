//! A dialog does its answer to what it was opened on, whatever an AI agent's command selected,
//! opened or changed behind it meanwhile (GHSA-j6hp-9m89-5m2c, found in the twenty-eighth
//! review: Delete permanently deleted the messages the agent had just flagged).

use super::*;
use mailcraft_engine::model::{FolderRole, MessageKey};

fn asking(name: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.session.prefs.animations = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    (a, ctx)
}

/// `command`, asked about and allowed.
fn allowed(a: &mut MailApp, command: &str, params: serde_json::Value) {
    match a.agent_request("engine.execute", &json!({"command": command, "params": params})) {
        AgentAnswer::Asking(ticket) => {
            a.agent_decide(ticket, true, false);
            let decided = a.agent_decisions();
            assert!(matches!(decided.as_slice(), [(t, Ok(_))] if *t == ticket), "{command}: {decided:?}");
        }
        other => assert!(matches!(other, AgentAnswer::Now(Ok(_))), "{command}: {other:?}"),
    }
}

fn path(a: &MailApp, role: FolderRole) -> String {
    a.session.account("sample").and_then(|acc| acc.folder(role)).map(|f| f.path.clone()).expect("the folder")
}

/// How many of `keys` folder `role` holds, by subject.
fn held(a: &mut MailApp, role: FolderRole, subject: &str) -> usize {
    let folder = path(a, role);
    a.session.folder_state("sample", &folder).messages.iter().filter(|m| m.subject == subject).count()
}

/// The dialog's own button `label` clicked (not the ribbon's or a row's).
pub(super) fn answer(ctx: &egui::Context, a: &mut MailApp, label: &str) {
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
    let size = egui::vec2(1280.0, 800.0);
    let id = egui::Id::unique(("dialog", std::mem::discriminant(a.ui.dialog.as_ref().expect("a dialog open"))));
    let place = ctx.memory(|m| m.area_rect(id)).expect("the dialog");
    let at = named(ctx, a, size)
        .iter()
        .filter(|n| matches!(n.role, egui::accesskit::Role::Button | egui::accesskit::Role::Link) && n.label.as_deref() == Some(label) && !n.disabled)
        .filter_map(Named::centre)
        .find(|c| place.contains(*c))
        .unwrap_or_else(|| panic!("no {label}"));
    click(ctx, a, at);
    frame(ctx, a, vec![]);
}

/// Two of the list's messages alone in their conversations, with their subjects.
fn two(a: &MailApp) -> [(MessageKey, String); 2] {
    let alone: Vec<_> = a
        .session
        .list
        .iter()
        .filter(|m| a.session.with_conversations(std::slice::from_ref(&m.key)).len() == 1 && !m.flags.flagged)
        .filter(|m| a.session.list.iter().filter(|o| o.subject == m.subject).count() == 1)
        .map(|m| (m.key.clone(), m.subject.clone()))
        .take(2)
        .collect();
    alone.try_into().expect("two")
}

/// In Deleted Items the user presses Delete, and an allowed flag on another message comes
/// before their answer: theirs is deleted for good, the other stays.
#[test]
fn delete_permanently_deletes_the_messages_it_asked_about() {
    let (mut a, ctx) = asking("agents-behind-delete");
    for (k, _) in two(&a) {
        a.run("list.select", json!({"key": k.to_id()}));
        a.run("mail.delete", json!({}));
    }
    let trash = path(&a, FolderRole::Trash);
    a.run("folder.open", json!({"account": "sample", "folder": trash}));
    let keys: Vec<_> = a.session.list.iter().map(|m| m.key.clone()).collect();
    let [mine, other] = [keys[0].clone(), keys[1].clone()];
    a.run("list.select", json!({"key": mine.to_id()}));
    a.act(crate::Action::Run("mail.delete", json!({})));
    assert!(matches!(&a.ui.dialog, Some(Dialog::ConfirmDelete { count: 1, keys, .. }) if *keys == [mine.clone()]), "{:?}", a.ui.dialog);
    allowed(&mut a, "mail.flag", json!({"keys": [other.to_id()]}));
    // Selected by whatever else does, too.
    a.session.run("list.select", &json!({"key": other.to_id()})).unwrap();
    answer(&ctx, &mut a, "Delete");
    let left: Vec<_> = a.session.list.iter().map(|m| m.key.clone()).collect();
    assert!(!left.contains(&mine) && left.contains(&other), "{left:?}");

    // Those it asked about gone from the list, it closes and says so; some gone, it's about the rest.
    a.run("list.select", json!({"key": other.to_id()}));
    a.act(crate::Action::Run("mail.delete", json!({})));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_some());
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none());
    assert!(a.session.notices.iter().any(|n| n.text.contains("aren't in the list any more")));
    assert!(a.session.folder_state("sample", &trash).messages.iter().any(|m| m.key == other));
}

/// Move to folder, Snooze and Follow up, opened on the user's message, with another selected
/// before they're answered.
#[test]
fn dialogs_about_messages_act_on_those_they_opened_on() {
    let (mut a, ctx) = asking("agents-behind-move");
    let [(mine, subject), (other, others)] = two(&a);
    a.run("list.select", json!({"key": mine.to_id()}));
    a.act(crate::Action::Dialog(Dialog::move_to()));
    a.session.run("list.select", &json!({"key": other.to_id()})).unwrap();
    let archive = path(&a, FolderRole::Archive);
    if let Some(Dialog::MoveTo { chosen, .. }) = a.ui.dialog.as_mut() {
        *chosen = Some(("sample".into(), archive));
    }
    answer(&ctx, &mut a, "Move");
    assert_eq!((held(&mut a, FolderRole::Archive, &subject), held(&mut a, FolderRole::Archive, &others)), (1, 0));

    let (mut a, ctx) = asking("agents-behind-flag");
    let flagged = |a: &MailApp, k: &MessageKey| a.session.summary(k).is_some_and(|m| m.flags.flagged);
    a.run("list.select", json!({"key": mine.to_id()}));
    let form = crate::pim_dialogs::FollowUpForm::for_selection(&a.session, false).unwrap();
    a.act(crate::Action::Dialog(Dialog::FollowUp(Box::new(form))));
    a.session.run("list.select", &json!({"key": other.to_id()})).unwrap();
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::FollowUp(f)) if f.subject == subject), "still the user's");
    answer(&ctx, &mut a, "OK");
    assert!(flagged(&a, &mine) && !flagged(&a, &other));

    a.run("list.select", json!({"key": mine.to_id()}));
    let form = crate::pim_dialogs::SnoozeForm::for_selection(&a.session).unwrap();
    a.act(crate::Action::Dialog(Dialog::Snooze(Box::new(form))));
    a.session.run("list.select", &json!({"key": other.to_id()})).unwrap();
    answer(&ctx, &mut a, "Snooze");
    assert!(a.session.still_listed(&[mine, other.clone()]) == [other]);
}

/// A rule's form saves over that rule, though another is in its place by then, and never over
/// one changed meanwhile; Undo in the list of rules puts back the one deleted alone.
#[test]
fn a_rules_form_saves_its_own_rule() {
    let (mut a, ctx) = asking("agents-behind-rule");
    let rule = |name: &str| json!({"name": name, "conditions": [{"if": "from", "value": name}], "actions": [{"do": "markRead"}]});
    for name in ["First", "Second", "Third"] {
        a.run("rules.add", json!({"rule": rule(name)}));
    }
    let names = |a: &MailApp| a.session.rules.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    let open = |a: &mut MailApp, i: usize, to: &str| {
        let mut f = crate::dialogs::RuleForm::from_rule(i, &a.session.rules[i]);
        f.name = to.into();
        a.act(crate::Action::Dialog(Dialog::EditRule(Box::new(f))));
    };
    open(&mut a, 1, "Second, renamed");
    allowed(&mut a, "rules.delete", json!({"index": 0}));
    answer(&ctx, &mut a, "Save");
    assert_eq!(names(&a), ["Second, renamed", "Third"]);
    // Changed meanwhile: said, and nothing saved over it.
    open(&mut a, 1, "Mine");
    allowed(&mut a, "rules.set", json!({"rules": [rule("Second, renamed"), rule("Fourth")]}));
    answer(&ctx, &mut a, "Save");
    assert_eq!(names(&a), ["Second, renamed", "Fourth"]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::EditRule(f)) if f.error.as_deref().is_some_and(|e| e.contains("changed after"))));

    a.ui.dialog = Some(Dialog::Rules);
    frame(&ctx, &mut a, vec![]);
    answer(&ctx, &mut a, "Delete");
    assert_eq!(names(&a).len(), 1, "one deleted");
    let deleted = names(&a);
    allowed(&mut a, "rules.add", json!({"rule": rule("Fifth")}));
    answer(&ctx, &mut a, "Undo");
    let after = names(&a);
    assert!(after.len() == 3 && after.contains(&"Fifth".to_string()) && deleted.iter().all(|n| after.contains(n)), "{after:?}");
}

/// A task list and a subscribed calendar go to the account shown as their dialogs opened; a
/// meeting's new time and its delegate, to the copy whose invitation it was.
#[test]
fn dialogs_keep_the_account_they_opened_on() {
    let (mut a, _) = asking("agents-behind-account");
    let here = a.session.current_account().map(|x| x.config.id.clone());
    assert!(here.is_some());
    a.act(crate::Action::Dialog(Dialog::SubscribeCalendar { url: String::new(), name: String::new(), google: None, account: None, error: None }));
    let other = a.session.run("account.add", &json!({"email": "desk@studio.example", "password": "pw"})).unwrap()["account"].clone();
    let other = other.as_str().unwrap().to_string();
    a.session.view = mailcraft_engine::View::Folder { account: other, folder: "INBOX".into() };
    assert_ne!(a.session.current_account().map(|x| x.config.id.clone()), here, "another is shown");
    assert!(matches!(&a.ui.dialog, Some(Dialog::SubscribeCalendar { account, .. }) if *account == here));

    let (mut a, ctx) = asking("agents-behind-invitation");
    let invitation = a.session.list.iter().find(|m| m.subject == "Sound mix, version 3").map(|m| m.key.clone()).unwrap();
    a.run("list.open", json!({"key": invitation.to_id()}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Propose new time");
    assert!(matches!(&a.ui.dialog, Some(Dialog::Propose(f)) if f.account.as_deref() == Some("sample")), "{:?}", a.ui.dialog);
}

/// Always allow is offered as the agent's own message has it, not the user's at hand: text of
/// its own message changed again is one MailCraft can allow always; the user's isn't.
#[test]
fn always_allow_is_offered_by_the_agents_message() {
    let (mut a, ctx) = asking("agents-always-offered");
    a.session.prefs.new_mail_window = false;
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi Ann"}));
    let offered = |a: &mut MailApp, params: serde_json::Value| {
        let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "compose.update", "params": params})) else {
            panic!("asked")
        };
        for _ in 0..3 {
            frame(&ctx, a, vec![]);
        }
        let texts = drawn_strings(&ctx, a, egui::vec2(1280.0, 900.0));
        a.agent_withdraw(ticket);
        assert!(texts.iter().any(|t| t == "Allow"), "{texts:?}");
        texts.iter().any(|t| t == "Always allow")
    };
    assert!(!offered(&mut a, json!({"body": "Other words"})), "the user's message");
    allowed(&mut a, "mail.new", json!({}));
    allowed(&mut a, "compose.update", json!({"subject": "Agenda", "body": "Hello"}));
    assert_eq!(a.session.compose.as_ref().map(|c| c.subject.as_str()), Some("Plans"), "the user's is at hand");
    assert!(offered(&mut a, json!({"body": "Hello again"})), "its own");
}

/// A file swapped for another of its size while Send was asked: not sent, said so. (Where the
/// file was is what each frame looks at; the answer looks at all of it.)
#[test]
fn a_file_swapped_while_send_asks_isnt_sent() {
    let (mut a, ctx) = asking("agents-swapped-file");
    a.session.prefs.new_mail_window = false;
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "", "body": "Hi Ann"}));
    let file =
        mailcraft_engine::mime::OutAttachment { name: "plan.txt".into(), mime: "text/plain".into(), data: b"first".to_vec(), ..Default::default() };
    a.session.compose.as_mut().unwrap().attachments.push(file);
    a.act(crate::Action::Dialog(Dialog::EmptySubject));
    frame(&ctx, &mut a, vec![]);
    // In its own place in memory, as a freed block used again is.
    a.session.compose.as_mut().unwrap().attachments[0].data.copy_from_slice(b"other");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_some(), "it looks the same from frame to frame");
    answer(&ctx, &mut a, "Send anyway");
    assert!(a.ui.dialog.is_none() && a.session.compose.as_ref().is_some_and(|c| !c.sending), "not sent");
    assert!(a.session.notices.iter().any(|n| n.text.starts_with("The message changed after you were asked.")));
}

/// Whom a meeting's change mails is in the question, with their addresses.
#[test]
fn a_meetings_guests_are_in_the_question() {
    let (mut a, _) = asking("agents-asked-guests");
    let p = json!({"summary": "Mix", "start": NOW + 86_400, "attendees": "Zoe Park <zoe@studio.example>, sam@studio.example"});
    let uid = a.session.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    let about = |a: &mut MailApp, command: &str, params: serde_json::Value| {
        let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": command, "params": params})) else { panic!("asked") };
        let about = a.ui.agents.asks.iter().find(|q| q.ticket == ticket).map(|q| q.about.clone()).unwrap();
        a.agent_withdraw(ticket);
        about
    };
    let guests = "Its guests are told by mail: Zoe Park <zoe@studio.example>; sam@studio.example";
    for (command, params) in [
        ("event.delete", json!({"uid": uid})),
        ("event.move", json!({"uid": uid, "by": 3600})),
        ("event.update", json!({"uid": uid, "location": "Room 2"})),
        ("event.create", p.clone()),
    ] {
        let said = about(&mut a, command, params);
        assert!(said.iter().any(|l| l == guests), "{command}: {said:?}");
    }
    let said = about(&mut a, "event.delete", json!({"uid": uid, "notify": false}));
    assert!(!said.iter().any(|l| l.contains("told by mail")) && said.iter().any(|l| l == "notify: false"), "{said:?}");
    let invitation = a.session.list.iter().find(|m| m.subject == "Sound mix, version 3").map(|m| m.key.clone()).unwrap();
    a.run("list.open", json!({"key": invitation.to_id()}));
    let said = about(&mut a, "invite.respond", json!({"answer": "declined"}));
    assert!(said.iter().any(|l| l.starts_with("The organizer is told by mail: ") && l.contains('@')), "{said:?}");
}
