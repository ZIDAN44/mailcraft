//! A number sent as a float is asked about as the number it runs as (GHSA-j6hp-9m89-5m2c, found
//! in the twenty-eighth review): `"index": 1.0` was asked about as no index, every rule, and ran
//! the second.

use super::*;

/// What's asked of `command` with `params`: its words, its params and what it's tied to. `None`:
/// not asked (refused, or run).
fn question(a: &mut MailApp, command: &str, params: &serde_json::Value) -> Option<(Vec<String>, serde_json::Value, String)> {
    let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
    let AgentAnswer::Asking(ticket) = answer else { return None };
    let asked = a.ui.agents.asks.iter().find(|q| q.ticket == ticket).map(|q| (q.about.clone(), q.params.clone(), q.binds.clone()));
    a.agent_withdraw(ticket);
    asked
}

/// `v` with its whole numbers written as floats.
fn floats(v: &serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::Number(n) => json!(n.as_f64()),
        serde_json::Value::Array(l) => l.iter().map(floats).collect(),
        serde_json::Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), floats(v))).collect(),
        other => other.clone(),
    }
}

/// Rules, Quick Steps, a series and a message being written: something for a number to name.
fn filled(name: &str) -> (MailApp, String, i64) {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.session.prefs.new_mail_window = false;
    for (name, on) in [("First", false), ("Second", true), ("Third", true)] {
        let rule = json!({"name": name, "enabled": on, "conditions": [{"if": "from", "value": name}], "actions": [{"do": "markRead"}]});
        a.run("rules.add", json!({"rule": rule}));
    }
    let p = json!({"summary": "Weekly", "start": NOW + 86_400, "repeat": "weekly", "attendees": "zoe@studio.example"});
    let uid = a.session.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    let start = a.session.find_event(&uid).unwrap().1.event.start;
    let first = a.session.list.first().map(|m| m.key.to_id()).unwrap();
    a.run("list.open", json!({"key": first}));
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi Ann"}));
    (a, uid, start)
}

/// Each param of every command that asks, given as 0 and 0.0, and 1 and 1.0, is asked about in
/// the same words, with the same params, tied to the same thing (but a column's width, a fraction).
#[test]
fn a_float_is_asked_about_as_the_number_it_runs_as() {
    let (mut a, uid, start) = filled("agents-numbers");
    let asking: Vec<(&'static str, &'static str)> =
        a.session.registry().all().iter().filter(|c| !c.agents_always_free()).map(|c| (c.id, c.params)).collect();
    let mut cases: Vec<(&str, serde_json::Value)> = Vec::new();
    for (command, doc) in asking {
        let mut names = mailcraft_engine::agents::params_named(doc);
        names.sort_unstable();
        names.dedup();
        for name in names.into_iter().filter(|name| (command, *name) != ("view.listColumns", "width")) {
            cases.extend([0, 1].map(|n| (command, json!({ name: n }))));
        }
    }
    let week = start + 7 * 86_400;
    cases.extend([
        ("rules.run", json!({"index": 1, "inbox": true})),
        ("rules.delete", json!({"index": 2})),
        ("quickStep.run", json!({"index": 1})),
        ("event.delete", json!({"uid": uid, "occurrence": week})),
        ("event.update", json!({"uid": uid, "occurrence": week, "location": "Room 2"})),
        ("event.move", json!({"uid": uid, "occurrence": week, "by": 3600})),
        ("compose.update", json!({"body": "Later", "sendAfter": week})),
        ("event.create", json!({"summary": "Review", "start": week, "end": week + 3600, "reminders": [15, 30]})),
    ]);
    let (mut asked, mut differ) = (0, Vec::new());
    for (command, params) in cases {
        let free = a.session.registry().get(command).is_some_and(|c| !c.agents_ask(&a.session, &params));
        let Some(whole) = (if free { None } else { question(&mut a, command, &params) }) else { continue };
        asked += 1;
        let float = question(&mut a, command, &floats(&params));
        if float.as_ref() != Some(&whole) {
            differ.push(format!("{command} {params}: {whole:?}, as a float {float:?}"));
        }
    }
    assert!(asked > 200, "{asked} asked about");
    assert!(differ.is_empty(), "{} of {asked}:\n{}", differ.len(), differ.join("\n"));
}

/// The review's case, allowed: the rule named runs, as the question said, and a fraction is
/// refused before anything's asked.
#[test]
fn the_rule_asked_about_is_the_one_run() {
    let (mut a, ..) = filled("agents-numbers-rule");
    let (about, params, _) = question(&mut a, "rules.delete", &json!({"index": 1.0})).expect("asked");
    assert!(about.iter().any(|l| l.contains("Second")) && !about.iter().any(|l| l.contains("Third")), "{about:?}");
    assert_eq!(params["index"], json!(1));
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "rules.delete", "params": {"index": 1.0}})) else {
        panic!("asked")
    };
    a.agent_decide(ticket, true, false);
    assert_eq!(a.session.rules.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["First", "Third"]);
    let refused = a.agent_request("engine.execute", &json!({"command": "rules.delete", "params": {"index": 0.9}}));
    assert!(matches!(&refused, AgentAnswer::Now(Err(e)) if e.contains("whole number")), "{refused:?}");
    assert_eq!(a.session.rules.len(), 2);
}
