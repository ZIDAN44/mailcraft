//! What an agent's check of an account's settings says of where it signs in
//! (GHSA-j6hp-9m89-5m2c, found in the thirteenth review): the incoming server the check signs in
//! to, as the account chooses it, and each server's name whole.

use super::*;

/// Agents let in and let ask.
fn asking(name: &str) -> MailApp {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a
}

/// What `account.check` with `params` asks, said in words; the question withdrawn.
fn said(a: &mut MailApp, params: serde_json::Value) -> Vec<String> {
    let answer = a.agent_request("engine.execute", &json!({"command": "account.check", "params": params}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{params}: {answer:?}") };
    let about = asked(a);
    a.agent_withdraw(ticket);
    about
}

/// The account added with `params`, its id.
fn added(a: &mut MailApp, params: serde_json::Value) -> String {
    let id = a.session.run("account.add", &params).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    id
}

/// Found in the thirteenth review: the question chose a JMAP address first, the check a POP
/// server, then an Exchange one: on an account with a JMAP address beside its own server, the
/// question named the JMAP address, the same as kept, and said nothing of the POP or Exchange
/// server the check signed in to with the password kept. The question names the server the check
/// signs in to, as the account chooses it; and a JMAP or Exchange address isn't taken for an
/// account of another kind.
#[test]
fn the_server_said_is_the_one_signed_in_to() {
    let mut a = asking("agents-check-server-chosen");
    let pop = added(&mut a, json!({"email": "zoe@pop.example", "password": "pw", "pop": true, "popHost": "pop.pop.example"}));
    let ews = added(&mut a, json!({"email": "zoe@ews.example", "password": "pw", "ews": "https://owa.ews.example/ews/exchange.asmx"}));
    // Each with a JMAP address kept beside its own server, as only a change of kind made it.
    for id in [&pop, &ews] {
        let at = a.session.accounts.iter_mut().find(|x| &x.config.id == id).unwrap();
        at.config.jmap = Some("https://jmap.kept.example/session".into());
    }
    let about = said(&mut a, json!({"account": pop, "popHost": "pop.elsewhere.example", "popSecurity": "none"}));
    assert!(about.iter().any(|l| l.starts_with("Incoming server: pop.elsewhere.example:") && l.ends_with(", not encrypted")), "{about:?}");
    let about = said(&mut a, json!({"account": ews, "ews": "https://ews.elsewhere.example/ews/exchange.asmx"}));
    assert!(about.iter().any(|l| l == "Incoming server: https://ews.elsewhere.example/ews/exchange.asmx"), "{about:?}");
    // A JMAP address given for a POP account, or an Exchange one for an IMAP account: refused.
    let imap = added(&mut a, json!({"email": "zoe@imap.example", "password": "pw"}));
    for params in [
        json!({"account": pop, "popHost": "pop.elsewhere.example", "jmap": "https://jmap.kept.example/session"}),
        json!({"account": imap, "ews": "https://ews.elsewhere.example/ews/exchange.asmx"}),
    ] {
        assert!(a.session.run("account.check", &params).is_err(), "{params}");
        assert!(a.session.run("account.update", &params).is_err(), "{params}");
    }
    // An IMAP account still turns into a JMAP one, and back.
    a.session.run("account.update", &json!({"account": imap, "jmap": "https://jmap.imap.example/session"})).unwrap();
    a.session.run("account.update", &json!({"account": imap, "jmap": null})).unwrap();
}

/// Found in the thirteenth review: a server's name was cut at 200 characters, so a long one
/// that began with a known server's name hid where the password went. Said whole.
#[test]
fn a_long_server_name_is_said_whole() {
    let mut a = asking("agents-check-server-whole");
    let id = added(&mut a, json!({"email": "zoe@imap.example", "password": "pw"}));
    let label = "a".repeat(60);
    let host = format!("imap.gmail.com.{label}.{label}.{label}.{label}.attacker.example");
    assert!(host.chars().count() > 250);
    let about = said(&mut a, json!({"account": id, "imapHost": host}));
    assert!(about.iter().any(|l| l.starts_with(&format!("Incoming server: {host}:"))), "{about:?}");
}
