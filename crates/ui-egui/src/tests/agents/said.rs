//! Every param of every command that asks is said in its question (GHSA-j6hp-9m89-5m2c, found
//! in the fifteenth review: round after round, a param a run used was left out of the question's
//! words, in the JSON alone and past its cut when it was long).

use super::later::{all_allowed, ask};
use super::*;

/// Each param a command that asks names, given alone, and a field inside one, is said: on a line
/// of its own (`name: value`, `name.inside: value`), or by the words, which say something else
/// without it. Those refused aren't asked about, and run nothing.
#[test]
fn every_param_of_every_command_that_asks_is_said() {
    let (mut a, _) = app("agents-every-param");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let first = a.session.list.first().map(|m| m.key.to_id()).unwrap();
    a.run("list.open", json!({"key": first}));
    let question = |a: &mut MailApp, command: &str, params: serde_json::Value| {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { return None };
        let about = a.ui.agents.asks.iter().find(|q| q.ticket == ticket).map(|q| q.about.clone());
        a.agent_withdraw(ticket);
        about
    };
    let asking: Vec<(&'static str, &'static str)> =
        a.session.registry().all().iter().filter(|c| !c.agents_always_free()).map(|c| (c.id, c.params)).collect();
    let (mut asked, mut unsaid) = (0, Vec::new());
    for (command, doc) in asking {
        let none = question(&mut a, command, json!({}));
        let mut names = mailcraft_engine::agents::params_named(doc);
        names.sort_unstable();
        names.dedup();
        for name in names {
            // Alone, and inside an object and a list (found in the sixteenth review: a field
            // inside one, a rule's `stop`, went unsaid).
            let value = format!("{name} \u{202E}given");
            let marked = format!("{name} [U+202E]given");
            for given in [json!(value), json!({ "inside": value }), json!([{ "inside": value }])] {
                let Some(about) = question(&mut a, command, json!({ name: given })) else { continue };
                asked += 1;
                let own_line = about.iter().any(|l| l.starts_with(name) && l.contains(&marked));
                if !own_line && none.as_ref() == Some(&about) {
                    unsaid.push(format!("{command} {name} {given}: {about:?}"));
                }
            }
        }
    }
    // Inside params the words say: a field added to each object in them, a value to each list,
    // one at a time, is said on a line of its own, or with what holds it (found in the sixteenth
    // review: a rule's `stop`, inside a rule its question described, went unsaid).
    let rule = json!({"name": "Tidy", "conditions": [{"if": "from", "value": "boss"}], "actions": [{"do": "flag"}]});
    let examples = [
        ("rules.add", json!({"rule": rule})),
        ("rules.set", json!({"rules": [rule]})),
        ("quickStep.create", json!({"name": "Pass on", "forward": {"to": "zoe@studio.example"}, "actions": [{"do": "flag"}]})),
        ("event.create", json!({"summary": "Review", "start": "2026-12-01T10:00", "attendees": "guest@example.org", "reminders": [15]})),
    ];
    for (command, params) in examples {
        let Some(plain) = question(&mut a, command, params.clone()) else { panic!("{command} asked") };
        for (at, shown) in places(&params) {
            let mut given = params.clone();
            let Some(inside) = given.pointer_mut(&at) else { continue };
            let name = match inside {
                serde_json::Value::Object(o) => {
                    o.insert("extra".into(), json!("\u{202E}added"));
                    format!("{shown}.extra")
                }
                serde_json::Value::Array(list) => {
                    list.push(json!("\u{202E}added"));
                    format!("{shown}[{}]", list.len() - 1)
                }
                _ => continue,
            };
            let Some(about) = question(&mut a, command, given) else { continue };
            asked += 1;
            // On its own line, or in the line of what holds it, where what it holds is unreadable
            // with it, whole.
            let said = |l: &String| l.split_once(": ").is_some_and(|(at, v)| name.starts_with(at) && v.contains("[U+202E]added"));
            if about == plain || !about.iter().any(said) {
                unsaid.push(format!("{command} {name}: {about:?}"));
            }
        }
    }
    assert!(unsaid.is_empty(), "{unsaid:#?}");
    assert!(asked > 200, "{asked}");
}

/// Each object and list inside `params` (not `params` itself): where it is (a JSON pointer), and
/// its name as a question's line has it (`rule.conditions[0]`).
fn places(params: &serde_json::Value) -> Vec<(String, String)> {
    fn walk(v: &serde_json::Value, at: String, shown: String, out: &mut Vec<(String, String)>) {
        let inner: Vec<(String, String, &serde_json::Value)> = match v {
            serde_json::Value::Object(o) => {
                o.iter().map(|(k, x)| (format!("{at}/{k}"), if shown.is_empty() { k.clone() } else { format!("{shown}.{k}") }, x)).collect()
            }
            serde_json::Value::Array(l) => l.iter().enumerate().map(|(i, x)| (format!("{at}/{i}"), format!("{shown}[{i}]"), x)).collect(),
            _ => return,
        };
        if !at.is_empty() {
            out.push((at, shown));
        }
        for (at, shown, x) in inner {
            walk(x, at, shown, out);
        }
    }
    let mut out = Vec::new();
    walk(params, String::new(), String::new(), &mut out);
    out
}

/// Agents let in and let ask.
fn asking(name: &str) -> MailApp {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a
}

/// Found in the fifteenth review: a list row's Delete, an agent's, deleted the row's whole
/// conversation with conversations shown, asked about as that message, saying nothing of what it
/// did or whether for good; and one for good wasn't asked about where every command was let run.
/// It deletes that message alone, the question saying Delete, and for good where it is.
#[test]
fn a_rows_delete_is_that_message_alone_and_says_so() {
    let mut a = asking("agents-row-delete");
    a.session.prefs.conversations = true;
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let listed: Vec<MessageKey> = a.session.list.iter().map(|m| m.key.clone()).collect();
    let head = listed.iter().find(|k| a.session.with_conversations(std::slice::from_ref(k)).iter().filter(|c| listed.contains(c)).count() > 1);
    let head = head.cloned().expect("a conversation of two in the Inbox");
    let rest: Vec<MessageKey> =
        a.session.with_conversations(std::slice::from_ref(&head)).into_iter().filter(|k| *k != head && listed.contains(k)).collect();
    let answer = a.agent_request("engine.execute", &json!({"command": "list.rowAction", "params": {"key": head.to_id(), "action": "delete"}}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
    let about = a.ui.agents.asks[0].about.clone();
    assert!(about.iter().any(|l| l == "Action: Delete"), "{about:?}");
    assert!(!about.iter().any(|l| l.starts_with("For good")), "{about:?}");
    a.agent_decide(ticket, true, false);
    assert!(!a.session.list.iter().any(|m| m.key == head), "deleted");
    for k in &rest {
        assert!(a.session.list.iter().any(|m| m.key == *k), "the rest of its conversation stays: {k:?}");
    }
    // For good: said, and asked about where every command is let run.
    a.run("options.agentsAlwaysAll", json!({"on": true}));
    let answer = a.agent_request(
        "engine.execute",
        &json!({"command": "list.rowAction", "params": {"key": rest[0].to_id(), "action": "delete", "permanent": true}}),
    );
    let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
    let about = a.ui.agents.asks[0].about.clone();
    assert!(about.iter().any(|l| l == "For good, not to Deleted Items"), "{about:?}");
    a.agent_withdraw(ticket);
}

/// Found in the fifteenth review: Delete, an agent's, never said it was for good. It does, where
/// the run deletes for good.
#[test]
fn a_delete_for_good_says_so() {
    let mut a = asking("agents-delete-for-good");
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let key = a.session.list[0].key.to_id();
    let ask = |a: &mut MailApp, params: serde_json::Value| {
        let answer = a.agent_request("engine.execute", &json!({"command": "mail.delete", "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
        let about = a.ui.agents.asks[0].about.clone();
        a.agent_withdraw(ticket);
        about
    };
    let about = ask(&mut a, json!({"keys": [key], "permanent": true}));
    assert!(about.iter().any(|l| l == "For good, not to Deleted Items"), "{about:?}");
    let about = ask(&mut a, json!({"keys": [key]}));
    assert!(!about.iter().any(|l| l.starts_with("For good")), "{about:?}");
}

/// Found in the sixteenth review: what a rule does after acting (`stop`), what a Quick Step adds
/// to each forward's subject, and a field inside a param no words say, went unsaid; and a change
/// of the details in the organisation's signature wasn't asked about. Each is said.
#[test]
fn what_is_inside_a_param_is_said() {
    let mut a = asking("agents-inside");
    let ask = |a: &mut MailApp, command: &str, params: serde_json::Value| {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{command}: {answer:?}") };
        let about = a.ui.agents.asks.iter().find(|q| q.ticket == ticket).map(|q| q.about.clone()).unwrap_or_default();
        a.agent_withdraw(ticket);
        about
    };
    let rule =
        json!({"name": "Tidy", "conditions": [{"if": "from", "value": "boss"}], "actions": [{"do": "flag"}], "stop": true, "extra": "\u{202E}x"});
    let about = ask(&mut a, "rules.add", json!({"rule": rule}));
    assert!(about.iter().any(|l| l.starts_with("Rule “Tidy”") && l.ends_with("; then stop processing more rules")), "{about:?}");
    assert!(about.iter().any(|l| l == "rule.extra: [U+202E]x"), "{about:?}");
    let step = json!({"name": "Pass on", "forward": {"to": "zoe@studio.example", "addToSubject": "[seen]"}, "actions": []});
    let about = ask(&mut a, "quickStep.create", step);
    assert!(about.iter().any(|l| l == "Added to each forward's subject: [seen]"), "{about:?}");
    // Asked where every command is let run.
    a.run("options.agentsAlwaysAll", json!({"on": true}));
    let about = ask(&mut a, "account.details", json!({"account": "sample", "title": "Head of sound", "company": ""}));
    assert!(about.iter().any(|l| l == "Job title: Head of sound"), "{about:?}");
    assert!(about.iter().any(|l| l == "Company: None"), "{about:?}");
}

/// Found in the twenty-ninth review: a recipient who can't be encrypted to turned encryption off
/// with nothing said; and with an encrypted message read, the agent's own text went into Drafts
/// in clear unasked. Both are said.
#[test]
fn what_is_no_longer_encrypted_is_said() {
    let mut a = all_allowed("agents-said-encrypted");
    a.session.prefs.new_mail_window = false;
    // The user's OpenPGP key and Ana's, each message encrypted when everyone can read it.
    let file = |name: &str| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata").join(name);
    let k = mailcraft_engine::pgp::read_secret_key(&std::fs::read(file("riley-secret.asc")).unwrap(), "").unwrap();
    let (keys, imported) = (vec![k.public], Some(k.info.fingerprint));
    a.session.apply(mailcraft_engine::model::Event::PgpKeys { account: "sample".into(), keys, imported, error: None });
    a.run("pgp.importPublic", json!({"path": file("ana.asc").display().to_string()}));
    a.run("security.defaults", json!({"autoEncrypt": true}));
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ana@posteo.example"}));
    a.session.encryption_reach();
    assert!(a.session.compose.as_ref().is_some_and(|c| c.encrypt && c.encrypt_auto), "encrypted by itself");
    let lost = "Not encrypted any more";
    let about = ask(&mut a, "compose.update", json!({"to": "ana@posteo.example; zoe@posteo.example"}));
    let said = format!("{lost}: there's no certificate or OpenPGP key for zoe@posteo.example");
    assert!(about.contains(&said), "{about:?}");
    let about = ask(&mut a, "compose.update", json!({"to": ""}));
    assert!(about.iter().any(|l| l == lost), "{about:?}");
    let about = ask(&mut a, "compose.update", json!({"subject": "Plans"}));
    assert!(!about.iter().any(|l| l.starts_with(lost)), "{about:?}");
    a.run("compose.discard", json!({}));

    let key = a.session.list[0].key.to_id();
    a.run("list.open", json!({"key": key}));
    if let Some(r) = a.session.reading.as_mut() {
        r.security = Some(mailcraft_engine::Security { lock: Some(mailcraft_engine::Lock::Open { authenticated: true }), ..Default::default() });
    }
    let AgentAnswer::Now(Ok(_)) = a.agent_request("engine.execute", &json!({"command": "message.read", "params": {}})) else { panic!("free") };
    a.run("folder.open", json!({"account": "sample", "folder": "Sent"}));
    let AgentAnswer::Now(Ok(_)) = a.agent_request("engine.execute", &json!({"command": "mail.new", "params": {}})) else { panic!("free") };
    let about = ask(&mut a, "compose.update", json!({"body": "What it says"}));
    let seen = "An AI agent has seen an encrypted message, and this one isn't encrypted";
    assert!(about.iter().any(|l| l == seen), "{about:?}");
    // One begun with text in it (found in the thirtieth review), the text said.
    let about = ask(&mut a, "mail.mailto", json!({"url": "mailto:ana@posteo.example?body=What%20it%20says"}));
    assert!(about.iter().any(|l| l == seen) && about.iter().any(|l| l.contains("What%20it%20says")), "{about:?}");
}

/// Found in the twenty-ninth review: one day of a series made of dates alone was asked about and
/// the whole series deleted; and an occurrence changed was named as the series is.
#[test]
fn the_occurrence_deleted_is_said_as_it_is() {
    let mut a = all_allowed("agents-said-occurrence");
    let start = NOW + 86_400;
    let made = a
        .session
        .run("event.create", &json!({"account": "sample", "summary": "Stand-up", "start": start, "end": start + 900, "repeat": "FREQ=WEEKLY"}));
    let uid = made.unwrap()["uid"].as_str().unwrap().to_string();
    let week = start + 7 * 86_400;
    a.run("event.update", json!({"uid": uid, "occurrence": week, "summary": "Stand-up, outside", "start": week + 3600, "end": week + 4500}));
    let about = ask(&mut a, "event.delete", json!({"uid": uid, "occurrence": week}));
    let one = about.iter().find(|l| l.starts_with("This occurrence: ")).unwrap_or_else(|| panic!("{about:?}"));
    assert!(one.contains("“Stand-up, outside”") && one.ends_with("13:00"), "{one}");
    let answer = a.agent_request("engine.execute", &json!({"command": "event.delete", "params": {"uid": uid, "occurrence": start + 86_400}}));
    assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("no occurrence")), "{answer:?}");
    let whole = ask(&mut a, "event.delete", json!({"uid": uid}));
    assert!(!whole.iter().any(|l| l.starts_with("This occurrence")), "{whole:?}");
}

/// Found in the twenty-ninth review: closing a message to be encrypted was said to keep it in
/// Drafts, where one with nothing to encrypt it with never goes.
#[test]
fn where_a_closed_message_is_kept_is_said() {
    let mut a = all_allowed("agents-said-kept");
    a.session.prefs.new_mail_window = false;
    let id = a.session.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].clone();
    a.run("mail.new", json!({"account": id}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "for Ann"}));
    let about = ask(&mut a, "compose.close", json!({"save": true}));
    assert!(about.iter().any(|l| l == "Closed, and kept in Drafts"), "{about:?}");
    if let Some(c) = a.session.compose.as_mut() {
        (c.encrypt, c.encrypt_auto) = (true, false);
    }
    let about = ask(&mut a, "compose.close", json!({"save": true}));
    assert!(about.iter().any(|l| l.contains("it isn't saved in Drafts: it's kept on this computer")), "{about:?}");
    assert!(!about.iter().any(|l| l == "Closed, and kept in Drafts"), "{about:?}");
}

/// A password an agent gives for an account, its outgoing server or its calendar's was in the
/// question in full, where only a directory's and a news feed's were covered. That one is given is
/// said, never what it is, whichever command takes it.
#[test]
fn no_secret_given_is_shown() {
    let (mut a, _) = app("agents-secrets");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let own = json!({"email": "riley@own.example", "password": "pw", "smtpUsername": "relay", "smtpPassword": "pw2"});
    let own = a.session.run("account.add", &own).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    let docs: Vec<(&'static str, &'static str)> = a.session.registry().all().iter().map(|c| (c.id, c.params)).collect();
    let mut ask = |command: &str, params: serde_json::Value| {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { return None };
        let q = a.ui.agents.asks.last().unwrap().clone();
        a.agent_withdraw(ticket);
        assert!(!format!("{:?}{}", q.about, q.shown).contains("hunter2"), "{command}: {:?} {}", q.about, q.shown);
        Some(q)
    };
    for (command, params) in [
        ("account.add", json!({"email": "zoe@own.example", "password": "hunter2", "smtpUsername": "relay", "smtpPassword": "hunter2"})),
        ("account.check", json!({"email": "zoe@own.example", "password": "hunter2", "smtpUsername": "relay", "smtpPassword": "hunter2"})),
        ("account.update", json!({"account": "sample", "smtpUsername": "relay", "smtpPassword": "hunter2"})),
        ("account.setPassword", json!({"account": "sample", "password": "hunter2"})),
        ("account.dav", json!({"account": "sample", "caldav": "https://dav.example.org/", "username": "zoe", "password": "hunter2"})),
    ] {
        let q = ask(command, params.clone()).unwrap_or_else(|| panic!("{command} isn't asked about"));
        for secret in ["password", "smtpPassword"].iter().filter(|s| params.get(**s).is_some()) {
            assert!(q.shown.contains(&format!("\"{secret}\": \"•••\"")), "{command} {secret}: {}", q.shown);
            let line = format!("{secret}: •••");
            let said = q.about.iter().any(|l| *l == line || l.starts_with("A new password goes to "));
            assert!(said, "{command} {secret}: {:?}", q.about);
        }
    }
    // Each server a password goes to; one left empty isn't said to be given; one further in is
    // covered too.
    let check = json!({"email": "zoe@own.example", "password": "hunter2", "smtpUsername": "relay", "smtpPassword": "hunter2"});
    let about = ask("account.check", check).unwrap().about;
    for server in ["mail.own.example:993, SSL/TLS", "mail.own.example:465, SSL/TLS"] {
        assert!(about.contains(&format!("A new password goes to {server}")), "{server}: {about:?}");
    }
    let q = ask("account.add", json!({"email": "zoe@own.example", "password": "", "deferSignIn": true})).unwrap();
    assert!(!format!("{:?}{}", q.about, q.shown).contains("•••"), "{:?} {}", q.about, q.shown);
    let others = json!([{"host": "dc2.own.example", "port": 636, "security": "tls", "password": "hunter2"}]);
    ask("ldap.add", json!({"host": "ldap.own.example", "others": others})).unwrap();
    // A change of an account that is kept says it as a check does.
    let about = ask("account.update", json!({"account": own, "smtpPassword": "hunter2"})).unwrap().about;
    assert!(about.iter().any(|l| l == "A new password goes to mail.own.example:465, SSL/TLS"), "{about:?}");
    // One that no server is sent is said to be given, and to go nowhere.
    let unsent = [
        (json!({"account": own, "smtpPassword": "hunter2", "smtpSignIn": "none"}), "smtpPassword: •••"),
        (json!({"email": "zoe@own.example", "graph": true, "password": "hunter2"}), "password: •••"),
        (json!({"email": "zoe@own.example", "dav": "https://dav.own.example/", "password": "hunter2"}), "password: •••"),
    ];
    for (params, line) in unsent {
        let about = ask("account.check", params).unwrap().about;
        assert!(about.iter().any(|l| l == line) && !about.iter().any(|l| l.starts_with("A new password goes to ")), "{line}: {about:?}");
    }
    let about = ask("account.check", json!({"email": "zoe@own.example", "password": "hunter2", "smtpSignIn": "none"})).unwrap().about;
    assert_eq!(about.iter().filter(|l| l.contains("password")).collect::<Vec<_>>(), ["A new password goes to mail.own.example:993, SSL/TLS"]);
    let about = ask("account.check", json!({"email": "zoe@own.example", "ews": true, "password": "hunter2"})).unwrap().about;
    assert!(about.iter().any(|l| l == "A new password goes to own.example (Autodiscover)"), "{about:?}");
    // Whatever command names one of these among its params.
    let mut taken = 0;
    for (command, doc) in docs {
        for name in mailcraft_engine::agents::params_named(doc) {
            let low = name.to_lowercase();
            if ["password", "passphrase", "secret"].iter().any(|s| low.ends_with(s)) || low == "pin" {
                taken += 1;
                ask(command, json!({name: "hunter2"}));
            }
        }
    }
    assert!(taken >= 10, "{taken}: the commands' own account of their params isn't read as it's written");
}

/// A password inside an address was shown whole, in the question and, where the address was
/// refused, in what agents asked lately. The address still is, but for that, and is run as given.
#[test]
fn no_password_in_an_address_is_shown() {
    let (mut a, _) = app("agents-address-secrets");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let link = "https://zoe:hunter2@own.example/x";
    let mut refused = 0;
    for (command, params) in [
        ("account.dav", json!({"account": "sample", "caldav": link, "carddav": "zoe:hunter2@own.example"})),
        ("account.check", json!({"email": "zoe@own.example", "password": "pw", "dav": link})),
        ("account.add", json!({"email": "zoe@own.example", "password": "pw", "imapHost": "zoe:hunter2@own.example"})),
        ("account.add", json!({"email": "zoe@own.example", "password": "pw", "jmap": link})),
        ("account.add", json!({"email": "zoe@own.example", "password": "pw", "ews": link})),
        ("account.add", json!({"email": "zoe@own.example", "graph": link})),
        ("feed.add", json!({"url": link})),
        ("calendar.subscribe", json!({"url": link})),
        ("meetings.addRoom", json!({"name": "Mine", "url": link})),
        ("ldap.add", json!({"host": "ldap.own.example", "others": [{"host": "zoe:hunter2@own.example", "port": 636, "security": "tls"}]})),
    ] {
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{command} isn't asked about") };
        let q = a.ui.agents.asks.last().unwrap().clone();
        let said = format!("{:?}{}", q.about, q.shown);
        assert!(!said.contains("hunter2") && said.contains("zoe:•••@own.example"), "{command}: {said}");
        assert!(q.params.to_string().contains("hunter2"), "{command}: run as given");
        a.agent_decide(ticket, true, false);
        let log = format!("{:?}", a.agents_log().last().unwrap());
        assert!(!log.contains("hunter2"), "{command}: {log}");
        refused += usize::from(log.contains("•••"));
    }
    assert!(refused >= 2, "a refusal quotes the address: {refused}");
    // One kept from before is covered as well.
    let own = a.session.run("account.add", &json!({"email": "riley@own.example", "password": "pw"})).unwrap()["account"].clone();
    a.session.run("account.dav", &json!({"account": own, "caldav": link})).unwrap();
    let answer = a.agent_request("engine.execute", &json!({"command": "account.dav", "params": {"account": own, "username": "zoe"}}));
    assert!(matches!(answer, AgentAnswer::Asking(_)));
    let about = a.ui.agents.asks.last().unwrap().about.clone();
    assert!(about.iter().any(|l| l == "Calendar server: https://zoe:•••@own.example/x"), "{about:?}");
    let kept = json!({"email": "ana@own.example", "password": "pw", "jmap": link});
    let kept = a.session.run("account.add", &kept).unwrap()["account"].clone();
    let answer = a.agent_request("engine.execute", &json!({"command": "account.check", "params": {"account": kept}}));
    assert!(matches!(answer, AgentAnswer::Asking(_)));
    let about = a.ui.agents.asks.last().unwrap().about.clone();
    assert!(about.iter().any(|l| l == "The password it has goes to https://zoe:•••@own.example/x"), "{about:?}");
    // Whom a mail goes to isn't one.
    let to = "mailto:boss@a.example,zoe@b.example";
    let answer = a.agent_request("engine.execute", &json!({"command": "mail.mailto", "params": {"url": to}}));
    assert!(matches!(answer, AgentAnswer::Asking(_)));
    assert!(a.ui.agents.asks.last().unwrap().shown.contains(to));
}

/// An account that signs in in the browser has no password to send: a check of it sends nothing,
/// and a change of its servers sends them that sign-in, said as what it is.
#[test]
fn a_sign_in_from_the_browser_isnt_called_a_password() {
    let (mut a, _) = app("agents-browser-sign-in");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let id = a.session.run("account.add", &json!({"email": "riley@own.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    a.session.accounts.iter_mut().find(|x| x.config.id == id).unwrap().config.oauth = Some("google".into());
    let mut about = |command: &str, params: serde_json::Value| {
        let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": command, "params": params})) else {
            panic!("{command}")
        };
        let about = a.ui.agents.asks.last().unwrap().about.clone();
        a.agent_withdraw(ticket);
        about
    };
    let check = about("account.check", json!({"account": id}));
    assert!(!check.iter().any(|l| l.contains(" goes to ")), "{check:?}");
    let change = about("account.update", json!({"account": id, "imapHost": "imap.elsewhere.example"}));
    assert!(change.iter().any(|l| l.starts_with("Its sign-in from the browser goes to imap.elsewhere.example")), "{change:?}");
    assert!(!change.iter().any(|l| l.contains("password")), "{change:?}");
}
