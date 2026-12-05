//! An account's settings checked before it's added or its servers are saved (Connect and Save
//! in its windows): the account as it would be, checked by the network layer, nothing added.

use super::*;
use mailcraft_model::{Checked, CheckedAt};

fn session(name: &str) -> Session {
    Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0))
}

/// The check is of the account `account.add` would add, with the password typed, and adds
/// nothing; its answer is kept when it's the latest, and an older one isn't heard.
#[test]
fn a_new_account_is_checked_as_it_would_be_added() {
    let mut s = session("check-new");
    let params = json!({
        "email": "riley@studio.example", "password": "pw", "imapHost": "mail.studio.example", "imapPort": 993, "imapSecurity": "tls",
        "smtpHost": "mail.studio.example", "smtpPort": 465, "smtpSecurity": "tls", "smtpUsername": "sender", "smtpPassword": "its-own",
    });
    let first = s.run("account.check", &params).unwrap()["check"].as_u64().unwrap();
    assert!(s.accounts.is_empty(), "nothing added");
    let jobs = s.take_jobs();
    let checked = jobs.iter().find_map(|j| match j {
        Job::CheckAccount { check, account, password, smtp_password } => Some((*check, account.clone(), password.clone(), smtp_password.clone())),
        _ => None,
    });
    let Some((check, account, password, smtp_password)) = checked else { panic!("{jobs:?}") };
    assert_eq!(check, first);
    assert_eq!((account.email.as_str(), account.imap.host.as_str(), account.smtp.port), ("riley@studio.example", "mail.studio.example", 465));
    assert_eq!(account.smtp_username.as_deref(), Some("sender"));
    assert_eq!((password.map(|p| p.0), smtp_password.map(|p| p.0)), (Some("pw".to_string()), Some("its-own".to_string())));
    assert_eq!(s.account_check().map(|c| (c.check, c.done())), Some((first, false)));

    // Asked again: the first answer is no longer heard.
    let second = s.run("account.check", &params).unwrap()["check"].as_u64().unwrap();
    s.apply(Event::AccountChecked { check: first, incoming: Checked::Ok, outgoing: Checked::Ok });
    assert!(!s.account_check().unwrap().done());
    let refused = Checked::Failed { error: "sign-in failed: no".into(), at: CheckedAt::Password, certificate: None };
    s.apply(Event::AccountChecked { check: second, incoming: refused, outgoing: Checked::Ok });
    let c = s.account_check().unwrap();
    assert!(c.done() && !c.passed() && !c.may_add_anyway(), "a refused password is never added anyway");
    s.forget_account_check();
    assert!(s.account_check().is_none());

    // What add would refuse, the check refuses: no password.
    assert!(s.run("account.check", &json!({"email": "riley@studio.example"})).is_err());
}

/// A server that may only be down for now can be added anyway; one checked fine passes.
#[test]
fn what_may_not_be_the_settings_can_be_added_anyway() {
    let mut s = session("check-anyway");
    let check = s.run("account.check", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["check"].as_u64().unwrap();
    let down = Checked::Failed { error: "network: nothing answered".into(), at: CheckedAt::Port, certificate: None };
    s.apply(Event::AccountChecked { check, incoming: down, outgoing: Checked::Ok });
    assert!(s.account_check().unwrap().may_add_anyway());
    let check = s.run("account.check", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["check"].as_u64().unwrap();
    s.apply(Event::AccountChecked { check, incoming: Checked::Ok, outgoing: Checked::Skipped });
    assert!(s.account_check().unwrap().passed() && !s.account_check().unwrap().may_add_anyway());
}

/// A certificate trusted as the settings were checked goes with the account added; what isn't
/// a fingerprint is refused, and an organisation that allows no exceptions refuses it.
#[test]
fn a_certificate_trusted_while_checking_goes_with_the_account() {
    let mut s = session("check-trusted");
    let print = "ab".repeat(32);
    let params = json!({"email": "riley@studio.example", "password": "pw", "trustedCertificates": [print.to_ascii_uppercase(), print]});
    s.run("account.check", &params).unwrap();
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::CheckAccount { account, .. } if account.trusted_certificates == [print.clone()])), "{jobs:?}");
    let id = s.run("account.add", &params).unwrap()["account"].as_str().unwrap().to_string();
    assert_eq!(s.account(&id).unwrap().config.trusted_certificates, std::slice::from_ref(&print));
    let odd = json!({"email": "kim@studio.example", "password": "pw", "trustedCertificates": ["zz"]});
    assert!(s.run("account.add", &odd).is_err());
    s.org.no_certificate_exceptions = true;
    let other = json!({"email": "kim@studio.example", "password": "pw", "trustedCertificates": [print]});
    assert!(matches!(s.run("account.check", &other), Err(CmdError::Disabled(_))));
}

/// An account's changed servers are checked before they're saved: with the password kept for
/// it (none given), or a new one; nothing's saved.
#[test]
fn changed_servers_are_checked_before_they_are_saved() {
    let mut s = session("check-changed");
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    s.run("account.check", &json!({"account": id, "imapHost": "imap.other.example", "imapPort": 143, "imapSecurity": "starttls"})).unwrap();
    let jobs = s.take_jobs();
    assert!(
        jobs.iter()
            .any(|j| matches!(j, Job::CheckAccount { account, password: None, .. } if account.id == id && account.imap.host == "imap.other.example")),
        "{jobs:?}"
    );
    assert_ne!(s.account(&id).unwrap().config.imap.host, "imap.other.example", "not saved");
    s.run("account.check", &json!({"account": id, "password": "new"})).unwrap();
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::CheckAccount { password: Some(p), .. } if p.0 == "new")), "{jobs:?}");
}

/// A certificate trusted as changed servers were checked is saved with them, beside those
/// trusted before, once.
#[test]
fn a_certificate_trusted_while_checking_is_saved_with_the_changes() {
    let mut s = session("check-trusted-saved");
    let before = "cd".repeat(32);
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw", "trustedCertificates": [before]})).unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    let print = "ab".repeat(32);
    let changes = json!({"account": id, "imapHost": "imap.other.example", "trustedCertificates": [print]});
    s.run("account.check", &changes).unwrap();
    let jobs = s.take_jobs();
    assert!(
        jobs.iter().any(|j| matches!(j, Job::CheckAccount { account, .. } if account.trusted_certificates == [before.clone(), print.clone()])),
        "{jobs:?}"
    );
    s.run("account.update", &changes).unwrap();
    s.run("account.update", &changes).unwrap();
    assert_eq!(s.account(&id).unwrap().config.trusted_certificates, [before, print]);
}

/// A server elsewhere whose certificate is made out to other names (issue #402): the checked
/// address's mail service's servers are looked for, once, as an account's are, for the window to
/// offer before trusting it; one that only no authority vouches for, or on this computer, isn't.
#[test]
fn a_certificate_for_other_names_has_the_mail_service_s_servers_looked_for() {
    use mailcraft_model::{Security, ServerConfig, UntrustedCertificate};
    let mut s = session("check-other-names");
    let params =
        json!({"email": "Riley@Studio.example", "password": "pw", "imapHost": "imap.studio.example", "imapPort": 993, "imapSecurity": "tls"});
    let shown = |other_names: bool, remote: bool| UntrustedCertificate {
        host: "imap.studio.example".into(),
        fingerprint: "ab".repeat(32),
        names: vec!["*.mailhost.example".into()],
        remote,
        other_names,
        ..UntrustedCertificate::default()
    };
    let refused = |c: UntrustedCertificate| Checked::Failed { error: c.refusal(), at: CheckedAt::Certificate, certificate: Some(Box::new(c)) };
    let looked_for = |s: &mut Session| s.take_jobs().into_iter().filter(|j| matches!(j, Job::FindProviderServers { .. })).collect::<Vec<_>>();
    for (other_names, remote) in [(false, true), (true, false)] {
        let check = s.run("account.check", &params).unwrap()["check"].as_u64().unwrap();
        s.apply(Event::AccountChecked { check, incoming: refused(shown(other_names, remote)), outgoing: Checked::Ok });
        assert!(looked_for(&mut s).is_empty(), "{other_names} {remote}");
    }
    let check = s.run("account.check", &params).unwrap()["check"].as_u64().unwrap();
    s.apply(Event::AccountChecked { check, incoming: refused(shown(true, true)), outgoing: Checked::Ok });
    let jobs = looked_for(&mut s);
    let Some(Job::FindProviderServers { account, email, host, names, .. }) = jobs.first() else { panic!("{jobs:?}") };
    assert_eq!(
        (email.as_str(), host.as_str(), names.as_slice()),
        ("Riley@Studio.example", "imap.studio.example", &["*.mailhost.example".to_string()][..])
    );
    assert!(s.account(account).is_none(), "kept apart from the accounts: {account}");
    assert!(s.looking_for_checked_provider_servers("IMAP.studio.example"));
    // Checked again: not looked for again.
    let check = s.run("account.check", &params).unwrap()["check"].as_u64().unwrap();
    s.apply(Event::AccountChecked { check, incoming: refused(shown(true, true)), outgoing: Checked::Ok });
    assert!(looked_for(&mut s).is_empty());
    let imap = ServerConfig { host: "imap.mailhost.example".into(), port: 993, security: Security::Tls };
    s.apply(Event::ProviderServers { account: account.clone(), host: "imap.studio.example".into(), imap: Some(imap.clone()), pop: None, smtp: None });
    assert!(!s.looking_for_checked_provider_servers("imap.studio.example"));
    assert_eq!(s.checked_provider_servers("imap.studio.example").and_then(|p| p.imap.clone()), Some(imap));
    assert!(s.accounts.is_empty(), "nothing added");
}
