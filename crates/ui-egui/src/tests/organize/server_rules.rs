//! The Rules dialog with an Exchange account (issue #139): its rules on the server, asked for as
//! it opens, shown under MailCraft's own, and changed from it.

use mailcraft_engine::model::organize::{Condition, Rule, RuleAction, ServerRule, ServerRules};
use mailcraft_engine::model::{Event as MailEvent, Job};

use super::*;

fn drawn(ctx: &egui::Context, a: &mut MailApp) -> Vec<String> {
    a.ui.dialog.get_or_insert(Dialog::Rules);
    for _ in 0..3 {
        let _ = drawn_strings(ctx, a, egui::vec2(1280.0, 900.0));
    }
    drawn_strings(ctx, a, egui::vec2(1280.0, 900.0))
}

fn subject(word: &str) -> Rule {
    Rule {
        name: "Invoices".into(),
        enabled: true,
        account: None,
        conditions: vec![Condition::Subject(word.into())],
        match_all: true,
        actions: vec![RuleAction::MarkRead],
        stop: false,
        sent: false,
    }
}

#[test]
fn an_exchange_accounts_rules_on_the_server_are_shown_and_changed() {
    let (mut a, _) = app("rules-on-server");
    let ctx = egui::Context::default();
    let id = a
        .session
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    a.session.take_jobs();
    let texts = drawn(&ctx, &mut a);
    assert!(texts.iter().any(|t| t == "On the server: zoe@contoso.example"), "{texts:?}");
    assert_eq!(*a.session.server_rules(&id), mailcraft_engine::ServerRulesState::Loading, "asked for as the dialog opens");
    assert!(texts.iter().any(|t| t == "Reading the rules on the server…"), "{texts:?}");

    let mine = ServerRule {
        id: "R1".into(),
        name: "Invoices".into(),
        priority: 1,
        enabled: true,
        rule: Some(subject("invoice")),
        raw: "<a/>".into(),
        ..Default::default()
    };
    let theirs = ServerRule { id: "R2".into(), name: "To my phone".into(), priority: 2, enabled: true, raw: "<b/>".into(), ..Default::default() };
    a.session.apply(MailEvent::ServerRules {
        account: id.clone(),
        rules: Some(ServerRules { outlook_list: false, rules: vec![mine.clone(), theirs], ..Default::default() }),
        error: None,
    });
    let texts = drawn(&ctx, &mut a);
    assert!(texts.iter().any(|t| t.starts_with("Invoices") && t.contains("invoice")), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("To my phone") && t.contains("Made in another program")), "{texts:?}");
    assert!(texts.iter().any(|t| t == "New rule on the server…"));

    // Edited as MailCraft can say it: what it looks for changed, saved on the server.
    let target = crate::dialogs::ServerTarget { account: id.clone(), id: Some("R1".into()), drop_outlook_list: false };
    let mut f = crate::dialogs::RuleForm::for_server(target, Some(&mine));
    assert_eq!(f.text, "invoice");
    f.text = "bill".into();
    let rule = f.to_rule().unwrap();
    a.session.take_jobs();
    a.act(crate::Action::Submit("rules.serverSave", json!({"account": id, "id": "R1", "rule": rule})));
    let jobs = a.session.take_jobs();
    let Some(Job::SetServerRules { ops, .. }) = jobs.first() else { panic!("{jobs:?}") };
    assert!(matches!(&ops[..], [mailcraft_engine::model::organize::ServerRuleOp::Set { now, .. }]
        if now.rule.as_ref().is_some_and(|r| r.conditions == [Condition::Subject("bill".into())])));
    // A new one on the server offers only what a server rule can do.
    let target = crate::dialogs::ServerTarget { account: id.clone(), id: None, drop_outlook_list: false };
    let f = crate::dialogs::RuleForm::for_server(target, None);
    assert_eq!(f.account.as_deref(), Some(id.as_str()));
    assert!(f.server.is_some() && f.original.is_none());
}

/// A rule on the server opened with its Edit, changed and saved with Save, as the user does
/// (found in GHSA-j6hp-9m89-5m2c's twenty-ninth review: Save always said the rule had changed,
/// looking for it among MailCraft's own).
#[test]
fn a_rule_on_the_server_is_opened_changed_and_saved() {
    let store = scratch_store(Store::open(scratch("rules-server-save")).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let sent = Jobs::default();
    let mut a = MailApp::new(Session::open(Some(store), Clock::new(NOW, 0)), Box::new(sent.clone()), Box::new(crate::NullServices(NOW)));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let add = json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"});
    let id = a.session.run("account.add", &add).unwrap()["account"].as_str().unwrap().to_string();
    let mine = ServerRule {
        id: "R1".into(),
        name: "Invoices".into(),
        priority: 1,
        enabled: true,
        rule: Some(subject("invoice")),
        raw: "<a/>".into(),
        ..Default::default()
    };
    let rules = Some(ServerRules { outlook_list: false, rules: vec![mine], ..Default::default() });
    a.session.apply(MailEvent::ServerRules { account: id.clone(), rules: rules.clone(), error: None });
    a.session.take_jobs();
    let set = |sent: &Jobs| -> Vec<Rule> {
        let ops = sent.take().into_iter().filter_map(|j| if let Job::SetServerRules { ops, .. } = j { Some(ops) } else { None }).flatten();
        ops.filter_map(|op| if let mailcraft_engine::model::organize::ServerRuleOp::Set { now, .. } = op { now.rule } else { None }).collect()
    };
    let beside = |ctx: &egui::Context, a: &mut MailApp, row: &str, button: &str| {
        let size = windows::layout::SIZE.with(std::cell::Cell::get);
        let mut shown = Vec::new();
        for _ in 0..4 {
            shown = drawn_text(ctx, a, size);
        }
        let at = shown.iter().find(|d| d.text.starts_with(row)).unwrap_or_else(|| panic!("no {row}")).rect.center().y;
        let all = named(ctx, a, size);
        let b = all.iter().filter(|n| n.name() == Some(button) && !n.disabled).filter_map(|n| n.rect).find(|r| (r.center().y - at).abs() < 12.0);
        click(ctx, a, b.unwrap_or_else(|| panic!("no {button} by {row}")).center());
        frame(ctx, a, vec![]);
    };
    // Its text changed.
    a.ui.dialog = Some(Dialog::Rules);
    beside(&ctx, &mut a, "Invoices", "Edit");
    let Some(Dialog::EditRule(f)) = a.ui.dialog.as_mut() else { panic!("{:?}", a.ui.dialog) };
    f.text = "bill".into();
    frame(&ctx, &mut a, vec![]);
    sent.take();
    click_named(&ctx, &mut a, "Save");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(set(&sent).iter().map(|r| r.conditions.clone()).collect::<Vec<_>>(), [[Condition::Subject("bill".into())]], "{:?}", a.ui.dialog);
    // Saved as it was, and a new one: each goes too.
    a.session.apply(MailEvent::ServerRules { account: id, rules, error: None });
    a.ui.dialog = Some(Dialog::Rules);
    beside(&ctx, &mut a, "Invoices", "Edit");
    let Some(Dialog::EditRule(f)) = a.ui.dialog.as_mut() else { panic!("{:?}", a.ui.dialog) };
    f.name = "Bills".into();
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Save");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(set(&sent).iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Bills"]);
}

/// Issue #214: a rule made in another program, its note beside its name, is cut short before the
/// row's buttons (the whole of it on hover): the note ran under Move up, Move down and Delete,
/// and past the dialog's edge.
#[test]
fn a_rules_note_stays_clear_of_its_buttons() {
    let (mut a, _) = app("rules-note-width");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let id = a
        .session
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    a.session.take_jobs();
    let rule = |n: &str, p: u32| ServerRule {
        id: n.into(),
        name: format!("Forward the studio's invoices {n}"),
        priority: p,
        enabled: true,
        raw: "<b/>".into(),
        ..Default::default()
    };
    a.session.apply(MailEvent::ServerRules {
        account: id,
        rules: Some(ServerRules { outlook_list: false, rules: vec![rule("R1", 1), rule("R2", 2), rule("R3", 3)], ..Default::default() }),
        error: None,
    });
    a.ui.dialog.get_or_insert(Dialog::Rules);
    let size = egui::vec2(1280.0, 900.0);
    let mut shown = Vec::new();
    for _ in 0..4 {
        shown = drawn_text(&ctx, &mut a, size);
    }
    let note = shown.iter().find(|d| d.text.starts_with("Forward the studio's invoices R2")).expect("the rule's row");
    let up = named(&ctx, &mut a, size)
        .into_iter()
        .filter(|n| n.name() == Some("Move up"))
        .filter_map(|n| n.rect)
        .find(|r| (r.center().y - note.rect.center().y).abs() < 10.0)
        .expect("its Move up");
    assert!(note.rect.right() <= up.left(), "the note {:?} runs under Move up {:?}", note.rect, up);
}

/// Issue #214, as the tester met it: rules made in Outlook, which keeps its own copy of them. Each
/// said it could be turned on or off, moved or deleted here, and nothing could, nor could a rule
/// be made, until a box over them was ticked; and New rule on the server was under them all. Now
/// each works, a question first (removing Outlook's copy, and the rules it keeps turned off, can't
/// be undone), New rule on the server is by the heading, and the rules Outlook keeps turned off
/// are said not to be listed.
#[test]
fn rules_made_in_outlook_are_changed_after_one_question() {
    let store = scratch_store(Store::open(scratch("rules-outlook-copy")).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let sent = Jobs::default();
    let mut a = MailApp::new(Session::open(Some(store), Clock::new(NOW, 0)), Box::new(sent.clone()), Box::new(crate::NullServices(NOW)));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let id = a
        .session
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    a.session.take_jobs();
    let rule = |n: &str, p: u32| ServerRule {
        id: n.into(),
        name: format!("Studio {n}"),
        priority: p,
        enabled: true,
        raw: "<b/>".into(),
        ..Default::default()
    };
    a.session.apply(MailEvent::ServerRules {
        account: id.clone(),
        rules: Some(ServerRules { outlook_list: true, rules: vec![rule("R1", 1), rule("R2", 2)], ..Default::default() }),
        error: None,
    });
    a.ui.dialog = Some(Dialog::Rules);
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let mut shown = Vec::new();
    for _ in 0..4 {
        shown = drawn_text(&ctx, &mut a, size);
    }
    let texts: Vec<String> = shown.iter().map(|d| d.text.clone()).collect();
    assert!(texts.iter().any(|t| t.contains("turned off in Outlook")), "{texts:?}");
    let first = shown.iter().find(|d| d.text.starts_with("Studio R1")).expect("its first rule").rect;
    let all = named(&ctx, &mut a, size);
    let new = all.iter().find(|n| n.name() == Some("New rule on the server…")).expect("New rule on the server");
    assert!(!new.disabled, "New rule on the server is on");
    assert!(new.rect.is_some_and(|r| r.bottom() <= first.top()), "over the rules: {:?} {first:?}", new.rect);
    // R2 deleted: asked first, nothing sent yet.
    let row = shown.iter().find(|d| d.text.starts_with("Studio R2")).expect("its second rule").rect;
    let delete = all
        .iter()
        .filter(|n| n.name() == Some("Delete") && !n.disabled)
        .filter_map(|n| n.rect)
        .find(|r| (r.center().y - row.center().y).abs() < 10.0)
        .expect("R2's Delete, on");
    sent.take();
    click(&ctx, &mut a, delete.center());
    frame(&ctx, &mut a, vec![]);
    assert!(!sent.take().iter().any(|j| matches!(j, Job::SetServerRules { .. })), "asked first");
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(texts.iter().any(|t| t == "Change the rules on the server?"), "{texts:?}");
    click_named(&ctx, &mut a, "Change the rules");
    frame(&ctx, &mut a, vec![]);
    let jobs = sent.take();
    let set = jobs.iter().find_map(|j| match j {
        Job::SetServerRules { ops, drop_outlook_list, .. } => Some((ops.clone(), *drop_outlook_list)),
        _ => None,
    });
    let Some((ops, true)) = set else { panic!("sent with Outlook's copy dropped: {jobs:?}") };
    assert!(matches!(&ops[..], [mailcraft_engine::model::organize::ServerRuleOp::Delete { was }] if was.id == "R2"), "{ops:?}");
}

/// Issue #243: an IMAP account's rules on its server (Sieve): its section, with the user's other
/// filters named, and said when MailCraft's aren't running; none for an account whose server
/// keeps none.
#[test]
fn an_imap_accounts_rules_on_the_server_are_shown() {
    let (mut a, _) = app("rules-on-sieve");
    let ctx = egui::Context::default();
    let id = a.session.run("account.add", &json!({"email": "ann@st.test", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    let texts = drawn(&ctx, &mut a);
    assert!(texts.iter().any(|t| t == "On the server: ann@st.test"), "{texts:?}");
    let mine = ServerRule {
        id: "1-a".into(),
        name: "Invoices".into(),
        priority: 1,
        enabled: true,
        rule: Some(subject("invoice")),
        raw: "{}".into(),
        ..Default::default()
    };
    a.session.apply(MailEvent::ServerRules {
        account: id.clone(),
        rules: Some(ServerRules { rules: vec![mine], other_script: Some("roundcube".into()), not_running: true, ..Default::default() }),
        error: None,
    });
    let texts = drawn(&ctx, &mut a);
    assert!(texts.iter().any(|t| t.contains("(“roundcube”) run first")), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("These rules aren't running")), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("Invoices")), "{texts:?}");
    // A server without ManageSieve: no section.
    a.session.apply(MailEvent::ServerRules { account: id, rules: None, error: Some(mailcraft_engine::model::organize::NO_SERVER_RULES.into()) });
    let texts = drawn(&ctx, &mut a);
    assert!(!texts.iter().any(|t| t.starts_with("On the server")), "{texts:?}");
}

/// Issue #243, as the tester met it on Mailcow: the rules found from Home (it had no Rules) and
/// in File › Info, the server's beside MailCraft's; SOGo's filters running in their place said,
/// with a button that runs them again; and SOGo's automatic reply shown as SOGo's, not as off,
/// and not changed from here.
#[test]
fn rules_are_found_and_another_programs_filters_are_said() {
    let (mut a, _) = app("rules-found");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let id = a.session.run("account.add", &json!({"email": "ann@mc31.test", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    a.session.run("rules.add", &json!({"rule": subject("receipt")})).unwrap();
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    // Home › Rules › Manage rules.
    click_named(&ctx, &mut a, "Rules");
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Manage rules");
    assert!(matches!(a.ui.dialog, Some(Dialog::Rules)), "{:?}", a.ui.dialog);
    a.session.take_jobs();
    let mine = ServerRule {
        id: "1-a".into(),
        name: "Archive invoices".into(),
        priority: 1,
        enabled: true,
        rule: Some(subject("invoice")),
        raw: "{}".into(),
        ..Default::default()
    };
    let rules = ServerRules { rules: vec![mine], other_script: Some("sogo".into()), not_running: true, ..Default::default() };
    a.session.apply(MailEvent::ServerRules { account: id.clone(), rules: Some(rules.clone()), error: None });
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Run my rules again");
    assert_eq!(*a.session.server_rules(&id), mailcraft_engine::ServerRulesState::Loading, "sent to the server");

    // File › Info: both lists, the warning, and SOGo's reply as SOGo's.
    a.ui.dialog = None;
    a.session.apply(MailEvent::ServerRules { account: id.clone(), rules: Some(rules), error: None });
    a.act(crate::Action::Backstage(crate::backstage::Page::Info));
    if let Some(b) = a.ui.backstage.as_mut() {
        b.account = Some(id.clone());
    }
    let sogo = mailcraft_engine::model::job::Vacation {
        enabled: true,
        subject: "Away".into(),
        text: "Back on Monday.".into(),
        sent_by: Some("sogo".into()),
        instead: Some("sogo".into()),
        ..Default::default()
    };
    a.session.apply(MailEvent::Vacation { account: id.clone(), vacation: Some(sogo.clone()), error: None });
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 2400.0));
    for want in [
        "On, sent by your other filters on the server (“sogo”)",
        "Invoices",
        "On the server: ann@mc31.test",
        "Archive invoices",
        "Run my rules again",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    // The replies' dialog: said whose they are, and not saved from here.
    a.ui.backstage = None;
    a.ui.dialog = Some(Dialog::vacation(&id, &sogo, false, &a.session.clock));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    assert!(texts.iter().any(|t| t.starts_with("MailCraft's automatic replies and rules on the server aren't running")), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("These are the replies your other filters on the server (“sogo”) send")), "{texts:?}");
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    assert!(named(&ctx, &mut a, size).iter().any(|n| n.label.as_deref() == Some("Save") && n.disabled), "Save is off");
}

/// Issue #214: a rule made in Outlook from several people (any of them) opens with all of them in
/// the box, separated by ";": one added there is sent with the others, any of them still matching;
/// one taken out goes; the folder changed alone leaves them as they were.
#[test]
fn a_rule_from_several_people_is_edited_with_all_of_them() {
    let from = |people: &[&str]| people.iter().map(|p| Condition::From(p.to_string())).collect::<Vec<_>>();
    let rule = Rule {
        name: "From the team".into(),
        enabled: true,
        account: Some("a1".into()),
        conditions: from(&["ana@team.example", "Jun Park"]),
        match_all: false,
        actions: vec![RuleAction::MoveTo("Projects".into())],
        stop: true,
        sent: false,
    };
    let team = ServerRule {
        id: "R1".into(),
        name: rule.name.clone(),
        priority: 1,
        enabled: true,
        rule: Some(rule.clone()),
        raw: "<a/>".into(),
        ..Default::default()
    };
    let target = crate::dialogs::ServerTarget { account: "a1".into(), id: Some("R1".into()), drop_outlook_list: false };
    let mut f = crate::dialogs::RuleForm::for_server(target, Some(&team));
    assert_eq!((f.test, f.text.as_str()), (crate::dialogs::RuleTest::From, "ana@team.example; Jun Park"));
    let kept = f.clone();

    f.text = "ana@team.example; Jun Park;bo@team.example ; ".into();
    let saved = f.to_rule().unwrap();
    assert_eq!((saved.conditions, saved.match_all), (from(&["ana@team.example", "Jun Park", "bo@team.example"]), false));

    f.text = "Jun Park".into();
    assert_eq!(f.to_rule().unwrap().conditions, from(&["Jun Park"]));
    f.text = " ; ".into();
    assert!(f.to_rule().is_err(), "nothing to look for");

    let mut f = kept;
    f.target = "Archive".into();
    let saved = f.to_rule().unwrap();
    assert_eq!((&saved.conditions, saved.match_all), (&rule.conditions, false));
    assert_eq!(saved.actions, [RuleAction::MoveTo("Archive".into())]);
}
