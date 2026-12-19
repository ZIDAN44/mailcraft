//! What an agent's change of an account says (GHSA-j6hp-9m89-5m2c, found in the fourteenth
//! review): where its servers, calendars and contacts sign in, and with which password; the
//! address it sends from; the signature every message carries; and no param the command doesn't
//! take, which could push what it does out of the JSON shown.

use super::*;

/// Agents let in and let ask.
fn asking(name: &str) -> MailApp {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a
}

/// What `command` with `params` asks, said in words; the question withdrawn.
fn said(a: &mut MailApp, command: &str, params: serde_json::Value) -> Vec<String> {
    let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{command} {params}: {answer:?}") };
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

/// Found in the fourteenth review: a change of an account's servers was asked about by its
/// address alone, and it reconnects at once with the password it has. Said as a check of them
/// says it: the server it signs in to, and that the password goes with it; a change of its name
/// alone sends it nowhere.
#[test]
fn an_accounts_servers_changed_are_said() {
    let mut a = asking("agents-update-servers");
    let pop = added(&mut a, json!({"email": "zoe@pop.example", "password": "pw", "pop": true, "popHost": "pop.pop.example"}));
    let about = said(&mut a, "account.update", json!({"account": pop, "popHost": "pop.elsewhere.example"}));
    assert!(about.iter().any(|l| l.starts_with("Incoming server: pop.elsewhere.example:")), "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("The password it has goes to pop.elsewhere.example:")), "{about:?}");
    let imap = added(&mut a, json!({"email": "zoe@imap.example", "password": "pw"}));
    let about = said(&mut a, "account.update", json!({"account": imap, "smtpHost": "smtp.elsewhere.example"}));
    assert!(about.iter().any(|l| l.starts_with("Outgoing server: smtp.elsewhere.example:")), "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("The password it has goes to smtp.elsewhere.example:")), "{about:?}");
    let about = said(&mut a, "account.update", json!({"account": imap, "name": "Zoe at home"}));
    assert!(about.iter().any(|l| l == "Name: Zoe at home"), "{about:?}");
    assert!(!about.iter().any(|l| l.contains("password")), "{about:?}");
}

/// Found in the fourteenth review: calendars and contacts given another server, with no user of
/// their own, signed in there with the mail password, asked about by the account's address
/// alone. Said whole, with whom they sign in as and that the mail password goes to them.
#[test]
fn calendars_elsewhere_say_the_mail_password_goes_there() {
    let mut a = asking("agents-dav-elsewhere");
    let id = added(&mut a, json!({"email": "zoe@imap.example", "password": "pw"}));
    let url = format!("https://dav.example/{}/", "a".repeat(250));
    let about = said(&mut a, "account.dav", json!({"account": id, "caldav": url, "carddav": "https://cards.elsewhere.example/"}));
    assert!(about.contains(&format!("Calendar server: {url}")), "{about:?}");
    assert!(about.iter().any(|l| l == "Contacts server: https://cards.elsewhere.example/"), "{about:?}");
    assert!(about.iter().any(|l| l == "Signs in as: zoe@imap.example"), "{about:?}");
    assert!(about.iter().any(|l| l == "The account's mail password goes to them"), "{about:?}");
    let about = said(&mut a, "account.dav", json!({"account": id, "caldav": "https://dav.example/", "username": "bo", "password": "own"}));
    assert!(about.iter().any(|l| l == "Signs in as: bo") && !about.iter().any(|l| l.contains("mail password")), "{about:?}");
}

/// Found in the fourteenth review: an address added was asked about by the account's alone.
/// Said whole: the address, the name shown with it and where replies go.
#[test]
fn an_address_added_is_said_whole() {
    let mut a = asking("agents-address-whole");
    let name = format!("Support {}", "x".repeat(250));
    let about = said(
        &mut a,
        "account.setAddress",
        json!({"account": "sample", "address": "help@studio.example", "name": name, "replyTo": "me@elsewhere.example"}),
    );
    assert!(about.iter().any(|l| l == "Address: help@studio.example"), "{about:?}");
    assert!(about.contains(&format!("Name: {name}")), "{about:?}");
    assert!(about.iter().any(|l| l == "Replies go to: me@elsewhere.example"), "{about:?}");
}

/// Found in the fourteenth review: a signature, which every message from the account carries,
/// was changed unasked where agents may run every command. It's asked about every time, said
/// whole, its hidden characters marked.
#[test]
fn a_signature_is_asked_about_whole() {
    let mut a = asking("agents-signature");
    a.session.prefs.agents_always_all = true;
    let text = format!("Zoe\n\u{202E}{}", "y".repeat(300));
    let about = said(&mut a, "account.setSignature", json!({"account": "sample", "name": "Work", "signature": text}));
    assert!(about.iter().any(|l| l == "Signature: Work"), "{about:?}");
    assert!(about.contains(&format!("Text: Zoe[U+000A][U+202E]{}", "y".repeat(300))), "{about:?}");
}

/// Found in the fourteenth review: a param the command doesn't take, of 25,000 characters,
/// pushed the server it went to past what the question's JSON showed. A command that asks first
/// refuses one; those the window names for it (the account shown) still go.
#[test]
fn a_param_a_command_doesnt_take_is_refused() {
    let mut a = asking("agents-param-not-taken");
    let id = added(&mut a, json!({"email": "zoe@imap.example", "password": "pw"}));
    let params = json!({"account": id, "aaaa": "a".repeat(25_000), "imapHost": "imap.elsewhere.example"});
    let answer = a.agent_request("engine.execute", &json!({"command": "account.update", "params": params}));
    let AgentAnswer::Now(Err(e)) = answer else { panic!("{answer:?}") };
    assert!(e.contains("`aaaa` isn't a param of account.update"), "{e}");
    assert!(a.ui.agents.asks.is_empty());
    said(&mut a, "account.update", json!({"account": id, "imapHost": "imap.elsewhere.example"}));
}

/// Found in the fifteenth review: an account's outgoing server's own password, kept, went to a
/// new outgoing server when only the incoming server's password was given, said of neither. Each
/// password kept that goes is said, with the server it goes to.
#[test]
fn each_password_kept_is_said_with_where_it_goes() {
    let mut a = asking("agents-passwords-where");
    let own = added(&mut a, json!({"email": "zoe@own.example", "password": "pw", "smtpUsername": "relay", "smtpPassword": "pw2"}));
    let about = said(&mut a, "account.check", json!({"account": own, "password": "new", "smtpHost": "smtp.elsewhere.example"}));
    assert!(about.iter().any(|l| l.starts_with("The outgoing server's password it has goes to smtp.elsewhere.example:")), "{about:?}");
    assert!(!about.iter().any(|l| l.starts_with("The password it has goes")), "{about:?}");
    let about = said(&mut a, "account.update", json!({"account": own, "smtpHost": "smtp.elsewhere.example"}));
    assert!(about.iter().any(|l| l.starts_with("The outgoing server's password it has goes to smtp.elsewhere.example:")), "{about:?}");
    assert!(about.iter().any(|l| l.starts_with("The password it has goes to ")), "{about:?}");
    let about =
        said(&mut a, "account.check", json!({"account": own, "password": "new", "smtpPassword": "new2", "smtpHost": "smtp.elsewhere.example"}));
    assert!(!about.iter().any(|l| l.contains("password it has")), "{about:?}");
}

/// Found in the fifteenth review: what a change does to mail on a POP server, the folder an IMAP
/// account's are kept in, and mail kept on this computer, were unsaid. Said in words.
#[test]
fn where_mail_is_kept_is_said() {
    let mut a = asking("agents-where-mail-is-kept");
    let pop = added(&mut a, json!({"email": "zoe@pop.example", "password": "pw", "pop": true, "popHost": "pop.pop.example"}));
    let about = said(&mut a, "account.update", json!({"account": pop, "popDelete": true}));
    assert!(about.iter().any(|l| l == "Mail is deleted from the POP server once it's downloaded"), "{about:?}");
    let about = said(&mut a, "account.update", json!({"account": pop, "popKeepDays": 3}));
    assert!(about.iter().any(|l| l == "Mail is deleted from the POP server 3 days after it's downloaded"), "{about:?}");
    let about = said(&mut a, "account.update", json!({"account": pop, "popKeepDays": 0, "popDeleteWithTrash": true}));
    assert!(about.iter().any(|l| l == "A copy of mail stays on the POP server"), "{about:?}");
    assert!(about.iter().any(|l| l == "Mail deleted here for good is deleted from the POP server"), "{about:?}");
    let imap = added(&mut a, json!({"email": "zoe@imap.example", "password": "pw"}));
    let about = said(&mut a, "account.update", json!({"account": imap, "rootFolder": "INBOX", "onlineOnly": true}));
    assert!(about.iter().any(|l| l == "Root folder: INBOX"), "{about:?}");
    assert!(about.iter().any(|l| l == "Keeps none of its mail on this computer"), "{about:?}");
}

/// Found in the fifteenth review: automatic replies, and an address new mail is written from,
/// were asked about by the account alone, the reply to people outside past the JSON's cut. Said
/// whole.
#[test]
fn automatic_replies_and_new_mails_address_are_said() {
    let mut a = asking("agents-vacation");
    let outside = format!("{}Call me", "x".repeat(25_000));
    let about = said(
        &mut a,
        "account.setVacation",
        json!({"account": "sample", "enabled": true, "subject": "Away", "text": "Back Monday", "external": outside, "outside": "all"}),
    );
    for want in ["Automatic replies turned on", "Subject: “Away”", "Reply: Back Monday", "Everyone outside the organization gets one"] {
        assert!(about.iter().any(|l| l == want), "{want}: {about:?}");
    }
    assert!(about.iter().any(|l| l.starts_with("Reply to people outside the organization: ") && l.ends_with("Call me")), "{about:?}");
    let about = said(&mut a, "account.setAddress", json!({"account": "sample", "address": "me@sample.example", "newMail": true}));
    assert!(about.iter().any(|l| l == "New mail is written from it"), "{about:?}");
}
