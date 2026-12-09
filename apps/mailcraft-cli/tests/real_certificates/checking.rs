//! An account's settings checked before it's added, on the same servers as the certificate
//! tests (its run line and servers in `real_certificates.rs`): right ones pass, and each
//! mistake says where its fix is; a server's own certificate is asked about in the check and,
//! trusted, goes with the account added.

use mailcraft_engine::model::{Checked, CheckedAt, Event};
use serde_json::{Value, json};

use crate::servers::App;
use crate::{Setup, fingerprint, setup};

/// The account's params on `a` (its IMAP on `imap_port` as `security`, its submissions), with
/// `more` over them.
fn params(s: &Setup, imap_port: u16, security: &str, more: Value) -> Value {
    let mut p = json!({
        "email": "riley.check@home.test", "password": "pw",
        "imapHost": s.host, "imapPort": imap_port, "imapSecurity": security,
        "smtpHost": s.host, "smtpPort": 31465, "smtpSecurity": "tls",
    });
    if let (Some(p), Value::Object(more)) = (p.as_object_mut(), more) {
        p.extend(more);
    }
    p
}

/// How the incoming and outgoing servers checked.
fn check(app: &mut App, params: &Value) -> (Checked, Checked) {
    let n = app.s.run("account.check", params).unwrap()["check"].as_u64().unwrap();
    app.pump(60, "checked", |_, e| matches!(e, Event::AccountChecked { check, .. } if *check == n));
    let c = app.s.account_check().unwrap();
    (c.incoming.clone().unwrap(), c.outgoing.clone().unwrap())
}

fn at(c: &Checked) -> Option<CheckedAt> {
    match c {
        Checked::Failed { at, .. } => Some(*at),
        _ => None,
    }
}

#[test]
#[ignore = "needs servers elsewhere than loopback in MAILCRAFT_REAL_CERTIFICATES"]
fn real_settings_are_checked_before_the_account_is_added() {
    let Some(s) = setup() else { return };
    let mut app = App::open("certificates-check", "pw");
    let print = fingerprint(&s.folder.join("a").join("tls.crt"));
    let trusted = json!({"trustedCertificates": [print]});

    // `a`'s certificate is the test's authority's: asked about in the check, as a server elsewhere.
    let (incoming, outgoing) = check(&mut app, &params(&s, 31993, "tls", json!({})));
    let Checked::Failed { at: CheckedAt::Certificate, certificate: Some(shown), .. } = &incoming else { panic!("{incoming:?}") };
    assert_eq!((shown.fingerprint.as_str(), shown.remote), (print.as_str(), true));
    assert_eq!(at(&outgoing), Some(CheckedAt::Certificate), "{outgoing:?}");

    // Trusted, it passes, both servers: over TLS and by STARTTLS.
    for (port, security) in [(31993, "tls"), (31143, "starttls")] {
        let (incoming, outgoing) = check(&mut app, &params(&s, port, security, trusted.clone()));
        assert_eq!((&incoming, &outgoing), (&Checked::Ok, &Checked::Ok), "{security}");
    }
    assert!(app.s.accounts.is_empty(), "a check adds nothing");

    // Each mistake, where its fix is.
    let wrong = |more: Value| {
        let mut p = trusted.clone();
        if let (Some(p), Value::Object(more)) = (p.as_object_mut(), more) {
            p.extend(more);
        }
        p
    };
    let (incoming, _) = check(&mut app, &params(&s, 31993, "tls", wrong(json!({"password": "nope"}))));
    assert_eq!(at(&incoming), Some(CheckedAt::Password), "{incoming:?}");
    let (incoming, _) = check(&mut app, &params(&s, 31999, "tls", trusted.clone()));
    assert_eq!(at(&incoming), Some(CheckedAt::Port), "{incoming:?}");
    let (incoming, _) = check(&mut app, &params(&s, 31143, "tls", trusted.clone()));
    assert_eq!(at(&incoming), Some(CheckedAt::Security), "TLS from the start on the STARTTLS port: {incoming:?}");
    let (incoming, _) = check(&mut app, &params(&s, 31993, "tls", wrong(json!({"imapHost": "mail.no-such-host.invalid"}))));
    assert_eq!(at(&incoming), Some(CheckedAt::Server), "{incoming:?}");

    // Added with what was trusted: it connects, asking nothing.
    let id = app.add(params(&s, 31993, "tls", trusted));
    app.pump(
        60,
        "online",
        |_, e| matches!(e, Event::Status { account, status: mailcraft_engine::model::SyncStatus::Online { .. } } if *account == id),
    );
    assert!(app.s.ask_certificate.is_empty());
}

/// Issue #402: `svc`'s certificate is made out to OVH's names, as a domain's own name for its
/// mail service's server shows it. Checked, it's asked about as made out to other names, and
/// the servers the ISP database gives OVH are looked for, for the window to offer before trusting
/// it; nothing is added or changed.
#[test]
#[ignore = "needs servers elsewhere than loopback in MAILCRAFT_REAL_CERTIFICATES"]
fn real_a_check_finds_the_mail_service_s_servers_for_a_certificate_for_other_names() {
    let Some(s) = setup() else { return };
    let mut app = App::open("certificates-check-svc", "pw");
    let p = json!({
        "email": "riley.check@ovh.net", "password": "pw",
        "imapHost": s.host, "imapPort": 35993, "imapSecurity": "tls",
        "smtpHost": s.host, "smtpPort": 31465, "smtpSecurity": "tls",
    });
    let (incoming, _) = check(&mut app, &p);
    let Checked::Failed { at: CheckedAt::Certificate, certificate: Some(shown), .. } = &incoming else { panic!("{incoming:?}") };
    assert!(shown.other_names && shown.names.contains(&"*.ovh.net".to_string()), "{shown:?}");
    app.pump(60, "the mail service's servers", |_, e| matches!(e, Event::ProviderServers { .. }));
    let found = app.s.checked_provider_servers(&s.host).cloned().unwrap_or_default();
    let server = |s: Option<mailcraft_engine::model::ServerConfig>| s.map(|s| (s.host, s.port));
    assert_eq!(server(found.imap), Some(("ssl0.ovh.net".to_string(), 993)), "the ISP database's IMAP server for OVH");
    assert!(app.s.accounts.is_empty(), "a check adds nothing");
}
