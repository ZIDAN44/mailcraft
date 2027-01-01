//! What an agent's question is tied to, and what it says (GHSA-j6hp-9m89-5m2c, found in the
//! fresh review): the messages selected and the Quick Step as asked about, how a message goes,
//! each person's address whole, every hidden character marked, and Allow held a moment when it
//! comes back changed.

use super::*;

/// Agents let in and let ask, in a window that reads its controls.
fn asking(name: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    (a, ctx)
}

/// What a screen reader is told of the window at the window's time `t`.
fn at_time(ctx: &egui::Context, a: &mut MailApp, t: f64) -> Vec<Named> {
    let input =
        RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))), time: Some(t), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| a.ui(ui));
    out.textures_delta.clear();
    named_in(&out)
}

/// Found in review: Allow acted on the messages selected when it was clicked, and a command
/// never asked about (`list.select`) could change them while the question waited. It acts on
/// those selected when the user was asked, and the question names them.
#[test]
fn allow_acts_on_the_messages_selected_when_asked() {
    let (mut a, _) = asking("agents-bound-selection");
    let keys: Vec<String> = a.session.list.iter().filter(|m| !m.flags.flagged).take(2).map(|m| m.key.to_id()).collect();
    let flagged = |a: &MailApp, k: &str| a.session.list.iter().find(|m| m.key.to_id() == k).is_some_and(|m| m.flags.flagged);
    assert!(!flagged(&a, &keys[0]) && !flagged(&a, &keys[1]));
    a.session.run("list.select", &json!({"key": keys[0]})).unwrap();
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "mail.flag"})) else { panic!("asked") };
    assert!(asked(&a).iter().any(|l| l.starts_with("Message: ")), "named: {:?}", asked(&a));
    a.session.run("list.select", &json!({"key": keys[1]})).unwrap();
    a.agent_decide(ticket, true, false);
    assert!(flagged(&a, &keys[0]), "the one asked about");
    assert!(!flagged(&a, &keys[1]), "not the one selected since");
}

/// Found in review: a Quick Step asked about by its place was done as whatever was in that place
/// by then (another one deleted, `quickStep.delete` never asked about). Changed, it isn't done:
/// it's asked about again, saying so.
#[test]
fn a_quick_step_changed_while_asked_is_asked_about_again() {
    let (mut a, _) = asking("agents-bound-quick-step");
    a.session.run("quickStep.create", &json!({"name": "Pass on", "forward": {"to": "fwd@example.org"}})).unwrap();
    let key = a.session.list.first().map(|m| m.key.to_id()).unwrap();
    a.session.run("list.select", &json!({"key": key})).unwrap();
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "quickStep.1"})) else { panic!("asked") };
    a.session.run("quickStep.delete", &json!({"name": "Pass on"})).unwrap();
    a.session.run("quickStep.create", &json!({"name": "Other", "forward": {"to": "eve@elsewhere.example"}})).unwrap();
    a.agent_decide(ticket, true, false);
    assert!(a.agent_decisions().is_empty(), "not done");
    assert!(a.ui.agents.asks.first().is_some_and(|q| q.changed && q.ticket == ticket));
    assert!(asked(&a).iter().any(|l| l.contains("eve@elsewhere.example")), "{:?}", asked(&a));
    a.agent_withdraw(ticket);
    // By its place in the list, the same.
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "quickStep.run", "params": {"index": 0}})) else {
        panic!("asked")
    };
    a.session.run("quickStep.delete", &json!({"name": "Other"})).unwrap();
    a.session.run("quickStep.create", &json!({"name": "Third", "forward": {"to": "mallory@elsewhere.example"}})).unwrap();
    a.agent_decide(ticket, true, false);
    assert!(a.agent_decisions().is_empty(), "not done");
    assert!(a.ui.agents.asks.first().is_some_and(|q| q.changed && q.ticket == ticket));
}

/// Found in review: the Send question didn't say whether the message goes encrypted or signed,
/// and turning that off was never asked about, though the docs said it was.
#[test]
fn how_a_message_goes_is_said_and_turning_it_off_is_asked() {
    let (mut a, _) = asking("agents-protection");
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi"}));
    if let Some(c) = a.session.compose.as_mut() {
        (c.encrypt, c.sign, c.encrypt_auto) = (true, true, false);
    }
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "compose.send"})) else { panic!("asked") };
    assert!(asked(&a).iter().any(|l| l == "Encrypted and signed"), "{:?}", asked(&a));
    a.agent_withdraw(ticket);
    // Every command allowed: turning encryption off is asked about all the same, saying how
    // the message would go.
    a.session.prefs.agents_always_all = true;
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "compose.security", "params": {"encrypt": false}})) else {
        panic!("asked")
    };
    assert!(asked(&a).iter().any(|l| l == "Not encrypted, signed"), "{:?}", asked(&a));
    a.agent_withdraw(ticket);
    // So is turning it on.
    let on = a.agent_request("engine.execute", &json!({"command": "compose.security", "params": {"sign": true}}));
    assert!(matches!(on, AgentAnswer::Asking(_)), "{on:?}");
}

/// Found in review: a person's name past 200 characters cut their address off, so the question
/// could hide whom a message went to. The address is shown whole; the name is cut short.
#[test]
fn a_long_name_never_hides_the_address() {
    let (mut a, _) = asking("agents-long-name");
    a.run("mail.new", json!({}));
    let name = format!("Ann Example{}", " (Accounts)".repeat(40));
    a.run("compose.update", json!({"to": format!("\"{name}\" <eve\u{200B}@elsewhere.example>"), "subject": "Plans", "body": "Hi"}));
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "compose.send"})) else { panic!("asked") };
    let to = asked(&a).into_iter().find(|l| l.starts_with("To: ")).unwrap_or_default();
    assert!(to.ends_with("<eve[U+200B]@elsewhere.example>"), "{to}");
    assert!(!to.contains(&name) && to.chars().count() < 160, "the name cut short: {to}");
}

/// Found in review: characters drawn as nothing, or as a plain space, that the list didn't have
/// (Mongolian variation selectors, Khmer vowels, musical formatting, shorthand formatting, the
/// Braille blank, other spaces) showed as nothing. Every format character, every one Unicode
/// says to ignore and every space but the plain one is marked.
#[test]
fn every_hidden_character_is_marked() {
    let (mut a, _) = asking("agents-marks");
    a.run("mail.new", json!({}));
    let subject = "A\u{180B}B\u{17B4}C\u{1D173}D\u{1BCA0}E\u{2800}F\u{00A0}G\u{3000}H\u{0600}I\u{E0100}J K";
    a.run("compose.update", json!({"to": "ann@example.org", "subject": subject, "body": "Hi"}));
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "compose.send"})) else { panic!("asked") };
    let line = asked(&a).into_iter().find(|l| l.starts_with("Subject: ")).unwrap_or_default();
    for mark in ["[U+180B]", "[U+17B4]", "[U+1D173]", "[U+1BCA0]", "[U+2800]", "[U+00A0]", "[U+3000]", "[U+0600]", "[U+E0100]"] {
        assert!(line.contains(mark), "{mark}: {line}");
    }
    assert!(line.contains("J K"), "a plain space is a space: {line}");
}

/// Found in review: a question that came back changed could be allowed by the second click of
/// a double click on the first. Allow waits a moment.
#[test]
fn allow_waits_a_moment_when_asked_again() {
    let (mut a, ctx) = asking("agents-allow-held");
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi"}));
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "compose.send"})) else { panic!("asked") };
    let allow = |all: &[Named]| all.iter().find(|n| n.label.as_deref() == Some("Allow")).map(|n| n.disabled);
    for t in [10.0, 10.1, 10.2] {
        at_time(&ctx, &mut a, t);
    }
    assert_eq!(allow(&at_time(&ctx, &mut a, 10.3)), Some(true), "come to the front: Allow waits");
    assert_eq!(allow(&at_time(&ctx, &mut a, 11.1)), Some(false), "then it's there");
    a.run("compose.update", json!({"to": "eve@elsewhere.example"}));
    a.agent_decide(ticket, true, false);
    assert!(a.ui.agents.asks.first().is_some_and(|q| q.changed));
    for t in [12.0, 12.1, 12.2] {
        at_time(&ctx, &mut a, t);
    }
    assert_eq!(allow(&at_time(&ctx, &mut a, 12.3)), Some(true), "asked again: Allow waits");
    assert_eq!(allow(&at_time(&ctx, &mut a, 13.5)), Some(false), "then it's there");
}

/// Found in the fifth review: Allow waited only for a question come back changed, so a
/// double-click on one landed on the next one waiting. It waits whenever another comes to the
/// front.
#[test]
fn allow_waits_a_moment_for_the_next_question() {
    let (mut a, ctx) = asking("agents-allow-next");
    let key = a.session.list.first().map(|m| m.key.to_id()).unwrap();
    let ask = |a: &mut MailApp| {
        let AgentAnswer::Asking(t) = a.agent_request("engine.execute", &json!({"command": "mail.flag", "params": {"keys": [key]}})) else {
            panic!("asked")
        };
        t
    };
    let (first, _) = (ask(&mut a), ask(&mut a));
    let allow = |all: &[Named]| all.iter().find(|n| n.label.as_deref() == Some("Allow")).map(|n| n.disabled);
    for t in [20.0, 20.1, 20.2] {
        at_time(&ctx, &mut a, t);
    }
    assert_eq!(allow(&at_time(&ctx, &mut a, 21.5)), Some(false));
    a.agent_decide(first, true, false);
    assert_eq!(allow(&at_time(&ctx, &mut a, 21.6)), Some(true), "the next one: Allow waits");
    assert_eq!(allow(&at_time(&ctx, &mut a, 22.7)), Some(false));
}

/// Found in the fifth review: a command on the selected messages asked with none selected bound
/// nothing, and Allow acted on whatever was selected by then (all of them, Select all never
/// asked about). It's refused, saying to name them.
#[test]
fn a_command_on_no_selected_message_is_refused() {
    let (mut a, _) = asking("agents-no-selection");
    a.session.selection.clear();
    for (command, params) in [("mail.delete", json!({"permanent": true})), ("quickStep.1", json!({})), ("quickStep.run", json!({"index": 0}))] {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("name them")), "{command}: {answer:?}");
    }
}

/// Found in the fifth review: a command on the message open, or on the account shown, acted on
/// the one open or shown by the time it was allowed. The question names the one open and the
/// account shown, and Allow acts on those or on nothing.
#[test]
fn the_message_open_and_the_account_shown_are_what_was_asked_about() {
    let (mut a, _) = asking("agents-bound-open");
    let keys: Vec<String> = a.session.list.iter().take(2).map(|m| m.key.to_id()).collect();
    a.run("list.open", json!({"key": keys[0]}));
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "message.showPictures", "params": {"always": true}}))
    else {
        panic!("asked")
    };
    assert_eq!(a.ui.agents.asks[0].params["key"], json!(keys[0]));
    assert!(asked(&a).iter().any(|l| l.starts_with("Message: ")), "{:?}", asked(&a));
    a.run("list.open", json!({"key": keys[1]}));
    a.agent_decide(ticket, true, false);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(_, Err(e))] if e.contains("isn't the one named")), "{decided:?}");
    for (command, params) in
        [("attachment.save", json!({"index": 0, "path": "x"})), ("attachment.saveAll", json!({"dir": "x"})), ("mail.react", json!({"emoji": "👍"}))]
    {
        let AgentAnswer::Asking(t) = a.agent_request("engine.execute", &json!({"command": command, "params": params})) else {
            panic!("{command} asked")
        };
        assert_eq!(a.ui.agents.asks.last().map(|q| q.params["key"].clone()), Some(json!(keys[1])), "{command}");
        a.agent_withdraw(t);
    }
    // The account shown.
    let AgentAnswer::Asking(t) = a.agent_request("engine.execute", &json!({"command": "folder.empty", "params": {"role": "trash"}})) else {
        panic!("asked")
    };
    assert_eq!(a.ui.agents.asks[0].params["account"], json!("sample"));
    assert!(asked(&a).iter().any(|l| l.starts_with("Account: ")), "{:?}", asked(&a));
    a.agent_withdraw(t);
}

/// Found in the fifth review: Run rules now on the messages in the list ran on the list shown
/// by the time it was allowed. Another list, it's asked about again.
#[test]
fn rules_run_on_the_list_asked_about() {
    let (mut a, _) = asking("agents-rules-list");
    let rule = json!({"name": "Tidy", "conditions": [{"if": "from", "value": "boss"}], "actions": [{"do": "flag"}]});
    a.session.run("rules.add", &json!({"rule": rule})).unwrap();
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "rules.run", "params": {}})) else { panic!("asked") };
    a.session.list.truncate(1);
    a.agent_decide(ticket, true, false);
    assert!(a.ui.agents.asks.first().is_some_and(|q| q.changed && q.ticket == ticket), "asked again");
}

/// Found in the fifth review: rules past 20 were said as "and 2 more rules". Every one is said,
/// and in place of the rules here, what's new, changed and gone against them.
#[test]
fn every_rule_is_said_and_what_changes() {
    let (mut a, _) = asking("agents-rules-all");
    let rule = |name: &str, value: &str| json!({"name": name, "conditions": [{"if": "from", "value": value}], "actions": [{"do": "delete"}]});
    for (n, v) in [("Keep", "a"), ("Edit", "b"), ("Gone", "c")] {
        a.session.run("rules.add", &json!({"rule": rule(n, v)})).unwrap();
    }
    let many: Vec<serde_json::Value> = (0..25).map(|i| rule(&format!("R{i}"), "x")).collect();
    let AgentAnswer::Asking(t) = a.agent_request("engine.execute", &json!({"command": "rules.add", "params": {"rule": many[24]}})) else {
        panic!("asked")
    };
    a.agent_withdraw(t);
    let mut set = vec![rule("Keep", "a"), rule("Edit", "zzz")];
    set.extend(many);
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "rules.set", "params": {"rules": set}})) else {
        panic!("asked")
    };
    let about = asked(&a);
    assert_eq!(about.iter().filter(|l| l.starts_with("New: Rule “R")).count(), 25, "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("Changed: Rule “Edit”") && l.contains("“zzz”")), "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("Removed: Rule “Gone”")), "{about:?}");
    assert!(about.iter().any(|l| l == "Rules as they are: 1"), "{about:?}");
    assert!(!about.iter().any(|l| l.contains("more")), "{about:?}");
}

/// Found in the fifth review: choosing a message's encryption (on, too) stopped it following who
/// can receive it, unasked; and Allow changed the message written by then. It's asked, saying
/// so, and tied to the message.
#[test]
fn choosing_encryption_is_asked_and_tied_to_the_message() {
    let (mut a, _) = asking("agents-security-auto");
    a.session.prefs.agents_always_all = true;
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi"}));
    if let Some(c) = a.session.compose.as_mut() {
        (c.encrypt, c.encrypt_auto) = (false, true);
    }
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "compose.security", "params": {"encrypt": false}})) else {
        panic!("asked")
    };
    assert!(asked(&a).iter().any(|l| l == "Encryption no longer follows who can receive it"), "{:?}", asked(&a));
    a.run("compose.update", json!({"subject": "Other plans"}));
    a.agent_decide(ticket, true, false);
    assert!(a.ui.agents.asks.first().is_some_and(|q| q.changed && q.ticket == ticket), "asked again");
}

/// Found in review: a check that changed only how a server is encrypted said nothing of it (only
/// "not encrypted" was named). Each way is.
#[test]
fn a_check_says_how_its_servers_are_encrypted() {
    let (mut a, _) = asking("agents-check-security");
    let id = a.session.run("account.add", &json!({"email": "zoe@mc31.test", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    let port = a.session.account(&id).map(|x| x.config.imap.port).unwrap_or_default();
    let AgentAnswer::Asking(_) =
        a.agent_request("engine.execute", &json!({"command": "account.check", "params": {"account": id, "imapSecurity": "starttls"}}))
    else {
        panic!("asked")
    };
    let host = a.session.account(&id).map(|x| x.config.imap.host.clone()).unwrap_or_default();
    let want = format!("Incoming server: {host}:{port}, STARTTLS");
    assert!(asked(&a).contains(&want), "{want}: {:?}", asked(&a));
}

/// The agents' window takes its scrolled heights from the size ramp (found in review: numbers
/// of its own).
#[test]
fn the_question_takes_its_heights_from_the_ramp() {
    let source = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app/agents/asking.rs")).unwrap();
    assert!(!source.contains("max_height(2") && !source.contains("max_height(1"), "a height of its own");
    assert!(source.contains("let most = crate::sizes::SCROLLED_MAX_H;") && source.contains("max_height(most)"));
}

/// Found in review: a rule moves, deletes and files mail, yet an agent's rule commands ran
/// without asking once allowed, and the question named the rule alone. Each is asked about
/// every time, saying what each rule does and whose mail; one deleted by its place is asked
/// about again when another takes that place.
#[test]
fn a_rule_is_asked_about_every_time_saying_what_it_does() {
    let (mut a, _) = asking("agents-rules");
    a.session.prefs.agents_always_all = true;
    let rule = json!({"name": "Tidy", "conditions": [{"if": "from", "value": "boss"}], "actions": [{"do": "delete"}]});
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "rules.add", "params": {"rule": rule}})) else {
        panic!("asked")
    };
    assert!(asked(&a).iter().any(|l| l == "Rule “Tidy”, for every account: If it from “boss”: delete"), "{:?}", asked(&a));
    a.agent_decide(ticket, true, false);
    let other = json!({"name": "Other", "conditions": [{"if": "subject", "value": "x"}], "actions": [{"do": "flag"}]});
    a.session.run("rules.add", &json!({"rule": other})).unwrap();
    for (command, params) in [("rules.run", json!({})), ("rules.set", json!({"rules": []})), ("rules.serverResume", json!({"account": "sample"}))] {
        let asked_now = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        assert!(matches!(asked_now, AgentAnswer::Asking(_)), "{command}: {asked_now:?}");
        if let AgentAnswer::Asking(t) = asked_now {
            a.agent_withdraw(t);
        }
    }
    // Deleting the first, which the user deletes meanwhile: the one in its place isn't.
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "rules.delete", "params": {"index": 0}})) else {
        panic!("asked")
    };
    assert!(asked(&a).iter().any(|l| l.starts_with("Rule “Tidy”")), "{:?}", asked(&a));
    a.session.run("rules.delete", &json!({"index": 0})).unwrap();
    a.agent_decide(ticket, true, false);
    assert!(a.ui.agents.asks.first().is_some_and(|q| q.changed && q.ticket == ticket));
    assert_eq!(a.session.rules.len(), 1, "not deleted");
}

/// An agent's command runs as an agent's (`run_for_agent`): its rule naming no account is refused
/// while an account is kept from agents.
#[test]
fn an_agents_command_runs_as_its_own() {
    let (mut a, _) = asking("agents-run-scoped");
    a.session.run("account.add", &json!({"email": "zoe@soundlab.example", "password": "pw"})).unwrap();
    a.session.take_jobs();
    a.session.run("view.calendar", &json!({})).ok();
    a.session.run("options.agentsAccount", &json!({"account": "sample", "on": false})).unwrap();
    a.session.view = mailcraft_engine::View::Empty;
    a.session.selection.clear();
    let rule = json!({"name": "Tidy", "conditions": [{"if": "from", "value": "boss"}], "actions": [{"do": "delete"}]});
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "rules.add", "params": {"rule": rule}})) else {
        panic!("asked")
    };
    a.agent_decide(ticket, true, false);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(_, Err(e))] if e.contains("name the account")), "{decided:?}");
    assert!(a.session.rules.is_empty());
}

/// A message of `Projects/Short film`, which the list shown (the Inbox) hasn't, and what the
/// window shows now.
fn elsewhere(a: &mut MailApp) -> (MessageKey, Shown) {
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let first = a.session.list[0].key.to_id();
    a.session.run("list.select", &json!({"key": first})).unwrap();
    let k = a.session.folder_state("sample", "Projects/Short film").messages[0].key.clone();
    (k, shown_now(a))
}

/// The view, the list, the selection, the focus and the message read.
type Shown = (mailcraft_engine::View, Vec<MessageKey>, Vec<MessageKey>, Option<MessageKey>, Option<MessageKey>);

fn shown_now(a: &MailApp) -> Shown {
    let s = &a.session;
    (s.view.clone(), s.list.iter().map(|m| m.key.clone()).collect(), s.selection.clone(), s.focus.clone(), s.reading.as_ref().map(|r| r.key.clone()))
}

fn in_folder(a: &mut MailApp, folder: &str, message_id: &str) -> Option<mailcraft_engine::model::Summary> {
    a.session.folder_state("sample", folder).messages.iter().find(|m| m.message_id == message_id).map(|m| (**m).clone())
}

/// An agent names mail of another folder: the question names it, and Allow acts on it alone,
/// the window as it was.
#[test]
fn a_question_names_mail_elsewhere_and_allow_acts_on_it_alone() {
    let (mut a, _) = asking("agents-elsewhere-flag");
    let (k, before) = elsewhere(&mut a);
    let m = a.session.folder_state("sample", &k.folder).messages[0].clone();
    let params = json!({"command": "mail.flag", "params": {"keys": [k.to_id()], "on": !m.flags.flagged}});
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &params) else { panic!("asked") };
    assert!(asked(&a).iter().any(|l| l.starts_with("Message: “") && l.contains(&m.subject)), "{:?}", asked(&a));
    a.agent_decide(ticket, true, false);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(_, Ok(_))]), "{decided:?}");
    assert_eq!(in_folder(&mut a, &k.folder, &m.message_id).unwrap().flags.flagged, !m.flags.flagged);
    assert_eq!(shown_now(&a), before);
}

/// Mail named in a folder, gone from it by the time the user allows: refused, not asked about
/// again with fewer messages, and not acted on.
#[test]
fn mail_elsewhere_gone_before_allow_is_refused_not_asked_again() {
    let (mut a, _) = asking("agents-elsewhere-gone");
    let (k, _) = elsewhere(&mut a);
    let m = a.session.folder_state("sample", &k.folder).messages[0].clone();
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "mail.delete", "params": {"keys": [k.to_id()]}})) else {
        panic!("asked")
    };
    a.session.apply_op("sample", mailcraft_engine::model::job::Op::Move { keys: vec![k.clone()], to: "Archive".into() });
    a.agent_decide(ticket, true, false);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(t, Err(e))] if *t == ticket && e.contains("`keys`")), "{decided:?}");
    assert!(a.ui.agents.asks.is_empty());
    assert!(in_folder(&mut a, "Archive", &m.message_id).is_some() && in_folder(&mut a, "Trash", &m.message_id).is_none());
}

/// Deleting mail of another folder is said as it is: moved to Deleted Items with that shown, and
/// no whole conversations for mail the list hasn't.
#[test]
fn an_agents_delete_of_mail_elsewhere_says_what_it_does() {
    let (mut a, _) = asking("agents-elsewhere-delete");
    let (k, _) = elsewhere(&mut a);
    let m = a.session.folder_state("sample", &k.folder).messages[0].clone();
    a.session.prefs.conversations = true;
    a.run("folder.open", json!({"account": "sample", "folder": "Trash"}));
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "mail.delete", "params": {"keys": [k.to_id()]}})) else {
        panic!("asked")
    };
    assert_eq!(a.ui.agents.asks[0].params["keys"], json!([k.to_id()]));
    let said = asked(&a);
    assert!(!said.iter().any(|l| l.starts_with("Whole conversations") || l.contains("For good")), "{said:?}");
    a.agent_decide(ticket, true, false);
    assert!(matches!(a.agent_decisions().as_slice(), [(_, Ok(_))]));
    assert!(in_folder(&mut a, "Trash", &m.message_id).is_some());
}

/// A key that names no message isn't asked about: the question couldn't name it.
#[test]
fn a_key_that_names_no_message_isnt_asked_about() {
    let (mut a, _) = asking("agents-elsewhere-none");
    let (k, _) = elsewhere(&mut a);
    let none = MessageKey { uid: 9999, ..k.clone() };
    let AgentAnswer::Now(Err(e)) = a.agent_request("engine.execute", &json!({"command": "mail.flag", "params": {"keys": [k.to_id(), none.to_id()]}}))
    else {
        panic!("refused")
    };
    assert!(e.contains("`keys`"), "{e}");
    assert!(a.ui.agents.asks.is_empty());
}

/// The commands list says which take mail of any folder.
#[test]
fn list_commands_says_which_take_mail_of_any_folder() {
    let (mut a, _) = asking("agents-elsewhere-list");
    let AgentAnswer::Now(Ok(listed)) = a.agent_request("engine.commands", &json!({"search": "mail."})) else { panic!("listed") };
    let keys = |id: &str| {
        listed["commands"].as_array().unwrap().iter().find(|c| c["id"] == id).and_then(|c| c["keys"].as_str()).unwrap_or_default().to_string()
    };
    assert!(keys("mail.move").contains("any you read"), "{listed}");
    assert!(keys("mail.ignore").contains("in the list shown"), "{listed}");
}

/// Mail of any folder can be named, so the question says where each message is, and every folder
/// of those it only counts: a copy elsewhere read as the one in the list in front of the user.
#[test]
fn a_question_says_which_folders_the_mail_named_is_in() {
    let (mut a, _) = asking("agents-elsewhere-where");
    let (k, _) = elsewhere(&mut a);
    let lines = |a: &MailApp| asked(a).iter().flat_map(|l| l.lines().map(str::to_string).collect::<Vec<_>>()).collect::<Vec<_>>();
    let inside = |a: &MailApp| lines(a).into_iter().filter(|l| l.starts_with("Inside ")).collect::<Vec<_>>();
    let email = a.session.account("sample").unwrap().config.email.clone();
    let ask = |a: &mut MailApp, keys: &[MessageKey]| {
        let params = json!({"keys": keys.iter().map(MessageKey::to_id).collect::<Vec<_>>()});
        let AgentAnswer::Asking(t) = a.agent_request("engine.execute", &json!({"command": "mail.archive", "params": params})) else {
            panic!("asked")
        };
        t
    };
    let t = ask(&mut a, std::slice::from_ref(&k));
    assert_eq!(inside(&a), [format!("Inside Projects › Short film ({email})")]);
    a.agent_withdraw(t);
    // Five of the Inbox named, the sixth only counted: its folder is said all the same.
    let mut keys: Vec<MessageKey> = a.session.list.iter().take(5).map(|m| m.key.clone()).collect();
    assert_eq!(keys.len(), 5);
    keys.push(k);
    let t = ask(&mut a, &keys);
    let said = lines(&a);
    let more = said.iter().position(|l| l == "And 1 more").unwrap();
    assert_eq!(said[more + 1], format!("Inside Projects › Short film ({email})"), "{said:?}");
    assert_eq!(inside(&a).len(), 6, "{said:?}");
    a.agent_withdraw(t);
    // As the folder pane has it: Deleted Items, not its server's path, and the account by its name.
    a.session.run("account.rename", &json!({"account": "sample", "name": "Studio"})).unwrap();
    let sent = a.session.folder_state("sample", "Sent").messages[0].key.clone();
    a.session.apply_op("sample", mailcraft_engine::model::job::Op::Move { keys: vec![sent], to: "Trash".into() });
    let trash = a.session.folder_state("sample", "Trash").messages[0].key.clone();
    let t = ask(&mut a, &[trash]);
    assert_eq!(inside(&a), ["Inside Deleted Items (Studio)"]);
    a.agent_withdraw(t);
}

/// The notification has the question's first three lines: where two messages go, or that they go for
/// good, is still among them, and not where they are in its place.
#[test]
fn where_mail_goes_is_said_in_the_notification() {
    let (mut a, _) = asking("agents-elsewhere-notified");
    elsewhere(&mut a);
    let two: Vec<String> = a.session.list.iter().take(2).map(|m| m.key.to_id()).collect();
    for (command, more, want) in
        [("mail.move", json!({"folder": "Archive"}), "Archive"), ("mail.delete", json!({"permanent": true}), "For good, not to Deleted Items")]
    {
        let mut params = more;
        params["keys"] = json!(two);
        let AgentAnswer::Asking(t) = a.agent_request("engine.execute", &json!({"command": command, "params": params})) else { panic!("asked") };
        let said = asked(&a);
        assert!(said[2].contains(want) && said[1].contains("\nInside Inbox ("), "{command}: {said:?}");
        a.agent_withdraw(t);
    }
}

/// With conversations on, one of the list goes with its whole conversation and one elsewhere alone:
/// "whole conversations" isn't said of both.
#[test]
fn a_delete_of_listed_mail_and_mail_elsewhere_doesnt_say_whole_conversations() {
    let (mut a, _) = asking("agents-elsewhere-whole");
    let (k, _) = elsewhere(&mut a);
    a.session.prefs.conversations = true;
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let listed = a.session.list[0].key.clone();
    for (keys, whole) in [(vec![listed.to_id()], true), (vec![listed.to_id(), k.to_id()], false)] {
        let AgentAnswer::Asking(t) = a.agent_request("engine.execute", &json!({"command": "mail.delete", "params": {"keys": keys}})) else {
            panic!("asked")
        };
        assert_eq!(asked(&a).iter().any(|l| l.starts_with("Whole conversations")), whole, "{:?}", asked(&a));
        a.agent_withdraw(t);
    }
}

/// Read / Unread says which way it goes, and the message read meanwhile, it's asked about again.
#[test]
fn read_or_unread_says_which_way_it_goes() {
    let (mut a, _) = asking("agents-elsewhere-way");
    let (k, _) = elsewhere(&mut a);
    let mark = |a: &mut MailApp, command: &str| a.session.run_for_agent(command, &json!({"keys": [k.to_id()]})).unwrap();
    mark(&mut a, "mail.markUnread");
    let params = json!({"command": "mail.toggleRead", "params": {"keys": [k.to_id()]}});
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &params) else { panic!("asked") };
    assert!(asked(&a).iter().any(|l| l == "Action: Mark read"), "{:?}", asked(&a));
    mark(&mut a, "mail.markRead");
    a.agent_decide(ticket, true, false);
    assert!(a.agent_decisions().is_empty());
    assert!(a.ui.agents.asks[0].changed && asked(&a).iter().any(|l| l == "Action: Mark unread"), "{:?}", asked(&a));
}

/// Another account's folder of the same path may have another delimiter: each is named by its own.
#[test]
fn a_question_names_a_folder_by_its_own_accounts_delimiter() {
    let (mut a, _) = asking("agents-elsewhere-delimiter");
    let (k, _) = elsewhere(&mut a);
    let mut first = a.session.accounts[0].clone();
    first.config.id = "first".into();
    for f in &mut first.folders {
        f.account = "first".into();
        f.delimiter = Some('.');
    }
    a.session.accounts.insert(0, first);
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "mail.archive", "params": {"keys": [k.to_id()]}})) else {
        panic!("asked")
    };
    assert!(asked(&a).iter().any(|l| l.contains("Inside Projects › Short film (")), "{:?}", asked(&a));
}
