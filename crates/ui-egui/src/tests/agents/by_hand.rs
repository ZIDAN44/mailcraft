//! The dialogs tied to what they opened on, worked by the user alone: each opened, changed and
//! answered by a click (GHSA-j6hp-9m89-5m2c, found in the twenty-ninth review: a rule on the
//! server couldn't be saved any more, which no test of an agent's noticed).

use super::opened_on::answer;
use super::*;
use mailcraft_engine::model::FolderRole;

fn window(name: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    a.session.prefs.animations = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    (a, ctx)
}

fn type_in(ctx: &egui::Context, a: &mut MailApp, text: &str) {
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
    frame(ctx, a, vec![Event::Text(text.into())]);
    frame(ctx, a, vec![]);
}

fn subjects(a: &mut MailApp, role: FolderRole) -> Vec<String> {
    let folder = a.session.account("sample").and_then(|x| x.folder(role)).map(|f| f.path.clone()).expect("the folder");
    a.session.folder_state("sample", &folder).messages.iter().map(|m| m.subject.clone()).collect()
}

/// Move to, by its folder typed and by one clicked; Copy; and Delete for good.
#[test]
fn messages_are_moved_and_deleted() {
    let (mut a, ctx) = window("by-hand-move");
    let first = |a: &MailApp| a.session.list[0].clone();
    let m = first(&a);
    a.run("list.select", json!({"key": m.key.to_id()}));
    a.act(crate::Action::Dialog(Dialog::move_to()));
    type_in(&ctx, &mut a, "Archive");
    let place = ctx.memory(|x| x.area_rect(egui::Id::unique(("dialog", std::mem::discriminant(a.ui.dialog.as_ref().unwrap()))))).unwrap();
    let row = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0)).into_iter().rev().find(|d| d.text == "Archive" && place.contains(d.rect.center()));
    let row = row.expect("the folder").rect.center();
    // The box says Archive as well: the row is under it.
    click(&ctx, &mut a, row);
    answer(&ctx, &mut a, "Move");
    assert!(a.ui.dialog.is_none());
    assert!(subjects(&mut a, FolderRole::Archive).contains(&m.subject) && first(&a).key != m.key);

    let m = first(&a);
    a.run("list.select", json!({"key": m.key.to_id()}));
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    a.act(crate::Action::Dialog(Dialog::copy_to()));
    type_in(&ctx, &mut a, "Archive");
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none() && subjects(&mut a, FolderRole::Archive).contains(&m.subject));
    assert_eq!(first(&a).key, m.key, "copied");

    a.run("list.select", json!({"key": m.key.to_id()}));
    a.act(crate::Action::Run("mail.delete", json!({})));
    assert!(subjects(&mut a, FolderRole::Trash).contains(&m.subject) && a.ui.dialog.is_none());
    // In Deleted Items, for good: by the key, and by a row's button.
    let trash = a.session.account("sample").and_then(|x| x.folder(FolderRole::Trash)).map(|f| f.path.clone()).unwrap();
    a.run("folder.open", json!({"account": "sample", "folder": trash}));
    let all = a.session.list.len();
    a.run("list.select", json!({"key": first(&a).key.to_id()}));
    frame(&ctx, &mut a, vec![key(Key::Delete, Modifiers::NONE)]);
    answer(&ctx, &mut a, "Delete");
    assert_eq!(a.session.list.len(), all - 1);
    if let Some(next) = a.session.list.first().map(|m| m.key.to_id()) {
        a.act(crate::Action::Run("list.rowAction", json!({"action": "delete", "key": next})));
        answer(&ctx, &mut a, "Delete");
        assert_eq!(a.session.list.len(), all - 2);
    }
}

/// A rule of MailCraft's own, made and then changed.
#[test]
fn a_rule_is_made_and_changed() {
    let (mut a, ctx) = window("by-hand-rule");
    a.ui.dialog = Some(Dialog::Rules);
    frame(&ctx, &mut a, vec![]);
    let before = a.session.rules.len();
    answer(&ctx, &mut a, "New rule…");
    let Some(Dialog::EditRule(f)) = a.ui.dialog.as_mut() else { panic!("{:?}", a.ui.dialog) };
    (f.name, f.text) = ("Invoices".into(), "invoice".into());
    f.action = crate::dialogs::RuleDo::MarkRead;
    answer(&ctx, &mut a, "Save");
    assert_eq!(a.session.rules.len(), before + 1, "{:?}", a.ui.dialog);
    let at = a.session.rules.iter().position(|r| r.name == "Invoices").expect("made");
    for name in ["Bills", "Bills, all"] {
        a.ui.dialog = Some(Dialog::EditRule(Box::new(crate::dialogs::RuleForm::from_rule(at, &a.session.rules[at]))));
        frame(&ctx, &mut a, vec![]);
        let Some(Dialog::EditRule(f)) = a.ui.dialog.as_mut() else { panic!("{:?}", a.ui.dialog) };
        f.name = name.into();
        answer(&ctx, &mut a, "Save");
        assert_eq!((a.session.rules[at].name.as_str(), a.session.rules.len()), (name, before + 1), "{:?}", a.ui.dialog);
    }
}

/// A task list and a subscribed calendar, from their own buttons.
#[test]
fn a_list_and_a_calendar_are_added() {
    let (mut a, ctx) = window("by-hand-adding");
    a.act(crate::Action::Dialog(Dialog::NewTaskList { name: String::new(), account: None, error: None }));
    type_in(&ctx, &mut a, "Errands");
    answer(&ctx, &mut a, "Create");
    let made = a.session.pim.values().any(|p| p.task_lists.iter().any(|l| l.name == "Errands"));
    let said = matches!(&a.ui.dialog, Some(Dialog::NewTaskList { error: Some(_), .. }));
    assert!(made || said, "made, or why not: {:?}", a.ui.dialog);
    a.act(crate::Action::Dialog(Dialog::SubscribeCalendar { url: String::new(), name: String::new(), google: None, account: None, error: None }));
    type_in(&ctx, &mut a, "webcal://holidays.example/all.ics");
    answer(&ctx, &mut a, "Subscribe");
    assert!(a.ui.dialog.is_none(), "{:?}", a.ui.dialog);
    assert!(a.session.pim["sample"].calendars.iter().any(|c| c.id.contains("holidays.example")));
}

/// One occurrence deleted from its form, and then the series; a meeting called off.
#[test]
fn events_are_deleted_from_their_forms() {
    let (mut a, ctx) = window("by-hand-events");
    let (start, day) = (NOW + 86_400, 86_400);
    let p = json!({"account": "sample", "summary": "Stretch", "start": start, "end": start + 900, "repeat": "FREQ=DAILY"});
    let uid = a.session.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    let there = |a: &MailApp, n: i64| a.session.occurrence_event(&uid, start + n * day).is_some();
    assert!(there(&a, 1) && there(&a, 2), "it repeats");
    a.ui.dialog = Dialog::open_occurrence(&a.session, None, &uid, start + day);
    click_named(&ctx, &mut a, "Delete");
    answer(&ctx, &mut a, "Delete this occurrence");
    assert!(!there(&a, 1) && there(&a, 0) && there(&a, 2), "{:?}", a.ui.dialog);
    a.ui.dialog = Dialog::open_event_in(&a.session, None, &uid, start);
    click_named(&ctx, &mut a, "Delete");
    answer(&ctx, &mut a, "Delete the series");
    assert!(a.session.find_event(&uid).is_none());

    let p = json!({"account": "sample", "summary": "Mix", "start": start, "attendees": "sam@studio.example"});
    let uid = a.session.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    a.ui.dialog = Some(Dialog::CancelMeeting(crate::pim_dialogs::CancelForm::new("sample", None, &uid, "Mix", None)));
    answer(&ctx, &mut a, "Send cancellation");
    assert!(a.ui.dialog.is_none() && a.session.find_event(&uid).is_none(), "{:?}", a.ui.dialog);
}

/// A flagged message of the To-Do Bar given another day.
#[test]
fn a_flagged_messages_day_is_changed() {
    let (mut a, ctx) = window("by-hand-follow-up");
    let m = a.session.list[0].key.clone();
    a.run("mail.flag", json!({"keys": [m.to_id()], "due": "today"}));
    a.run("view.todoBar", json!({"on": true}));
    let waited = std::time::Instant::now();
    while a.session.todo_message(&m).is_none() && waited.elapsed().as_secs() < 20 {
        frame(&ctx, &mut a, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let due = |a: &MailApp| a.session.summary(&m).and_then(|x| a.session.follow_up_due(x));
    let was = due(&a).expect("due today");
    let mut f = crate::pim_dialogs::FollowUpForm::new(&a.session, &m).unwrap();
    f.due = mailcraft_engine::model::dates::day_string(was + 3);
    a.act(crate::Action::Dialog(Dialog::FollowUp(Box::new(f))));
    answer(&ctx, &mut a, "OK");
    assert_eq!(due(&a), Some(was + 3), "{:?}", a.ui.dialog);

    // Those selected, their ids made as it's answered: each frame, a whole folder's were.
    a.session.selection = a.session.list.iter().take(3).map(|m| m.key.clone()).collect();
    let mut f = crate::pim_dialogs::FollowUpForm::for_selection(&a.session, false).unwrap();
    f.due = mailcraft_engine::model::dates::day_string(was + 5);
    a.act(crate::Action::Dialog(Dialog::FollowUp(Box::new(f))));
    crate::dialogs::IDS_MADE.with(|n| n.set(0));
    for _ in 0..5 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(crate::dialogs::IDS_MADE.with(std::cell::Cell::get), 0, "as it's drawn");
    answer(&ctx, &mut a, "OK");
    assert_eq!(due(&a), Some(was + 5));
}
