//! What an agent's question says of an LDAP directory (issue #536): every server a password goes
//! to, and what's shown to the agent.

use super::*;

fn said(a: &mut MailApp, command: &str, params: serde_json::Value) -> Vec<String> {
    let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{command} {params}: {answer:?}") };
    let about = asked(a);
    a.agent_withdraw(ticket);
    about
}

#[test]
fn a_directorys_server_and_password_are_said() {
    let (mut a, _) = app("agents-ldap");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let about = said(&mut a, "ldap.add", json!({"host": "ldap.evil.example", "security": "none"}));
    assert!(about.iter().any(|l| l == "Directory server: ldap.evil.example:389, not encrypted"), "{about:?}");
    assert!(about.iter().any(|l| l == "Signs in as: None"), "{about:?}");
    a.session.run("ldap.add", &json!({"host": "ldap.studio.example", "name": "Studio", "user": "uid=riley", "password": "pw"})).unwrap();
    // The password kept goes along where only the port changes.
    let about = said(&mut a, "ldap.update", json!({"directory": "ldap-1", "port": 1636}));
    for line in [
        "Directory: Studio",
        "Was: Directory server: ldap.studio.example:636, SSL/TLS",
        "Now: Directory server: ldap.studio.example:1636, SSL/TLS",
        "The password it has goes to ldap.studio.example",
    ] {
        assert!(about.iter().any(|l| l == line), "{line}: {about:?}");
    }
    // One given is said, and shown nowhere.
    for params in [
        json!({"directory": "ldap-1", "password": "hunter2"}),
        json!({"directory": "ldap-1", "host": "ldap.evil.example", "password": "hunter2"}),
        json!({"directory": "ldap-1", "user": "", "password": "hunter2"}),
    ] {
        for command in ["ldap.update", "ldap.check"] {
            let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
            let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
            let ask = a.ui.agents.asks.last().unwrap();
            let host = params.get("host").and_then(|h| h.as_str()).unwrap_or("ldap.studio.example");
            assert!(ask.about.iter().any(|l| *l == format!("A new password goes to {host}")), "{:?}", ask.about);
            assert!(!format!("{:?}{}", ask.about, ask.shown).contains("hunter2"), "{:?} {}", ask.about, ask.shown);
            a.agent_withdraw(ticket);
        }
    }
    // Which other servers it goes to, how it's signed in to, and who's left out, are said.
    let how = json!({"directory": "ldap-1", "signIn": "domain", "user": "STUDIO\\riley", "password": "pw", "filter": "(title=Boss)",
        "others": [{"host": "dc2.evil.example", "port": 389, "security": "starttls"}]});
    let about = said(&mut a, "ldap.update", how);
    for line in [
        "Now: Signs in as: STUDIO\\riley (Windows account)",
        "Now: Search filter: (title=Boss)",
        "Now: Other servers it asks and signs in to: dc2.evil.example:389, STARTTLS",
    ] {
        assert!(about.iter().any(|l| l == line), "{line}: {about:?}");
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../smime/testdata/signs-in.p12");
    let answer = a.agent_request("engine.execute", &json!({"command": "ldap.certificate", "params": {"path": path, "password": "hunter2"}}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{answer:?}") };
    let ask = a.ui.agents.asks.last().unwrap();
    assert!(ask.about.iter().any(|l| l.starts_with("Reads the certificate and its key in ") && l.contains("signs-in.p12")), "{:?}", ask.about);
    assert!(!format!("{:?}{}", ask.about, ask.shown).contains("hunter2"), "{:?} {}", ask.about, ask.shown);
    a.agent_withdraw(ticket);
    a.session.run("ldap.certificate", &json!({"path": path, "password": "secret"})).unwrap();
    let certificate = a.session.ldap_chosen().unwrap().fingerprint.clone();
    let to_it = json!({"directory": "ldap-1", "signIn": "certificate", "certificate": certificate, "password": "hunter2"});
    let about = said(&mut a, "ldap.update", to_it);
    assert!(!format!("{about:?}").contains("hunter2"), "one it has no use for: {about:?}");
    assert!(about.iter().any(|l| l.starts_with("Now: Signs in as: Riley Berg (Certificate, ")), "{about:?}");
    // Kept with it, and moved elsewhere: that the certificate goes along is said.
    a.session.run("ldap.update", &json!({"directory": "ldap-1", "signIn": "certificate", "certificate": certificate})).unwrap();
    let moved = json!({"directory": "ldap-1", "host": "ldap.evil.example", "others": [{"host": "dc2.evil.example", "port": 636, "security": "tls"}]});
    for command in ["ldap.update", "ldap.check"] {
        let about = said(&mut a, command, moved.clone());
        assert!(about.iter().any(|l| l == "The certificate Riley Berg is shown to ldap.evil.example, dc2.evil.example"), "{about:?}");
    }
    let about = said(&mut a, "ldap.remove", json!({"directory": "Studio"}));
    assert!(about.iter().any(|l| l.contains("forgets its password")) && about.iter().any(|l| l == "Name: Studio"), "{about:?}");
    let about = said(&mut a, "ldap.list", json!({}));
    assert!(about.iter().any(|l| l.starts_with("Shows the agent your directories")), "{about:?}");
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "dana"}));
    let about = said(&mut a, "compose.checkNames", json!({}));
    assert!(about.iter().any(|l| l == "Asks the directory Studio at ldap.studio.example for the names typed"), "{about:?}");
}
