use std::sync::Arc;

use mailcraft_model::job::Secret;
use mailcraft_model::{AccountConfig, Checked, CheckedAt, Event, Job, Security, ServerConfig};

use crate::fakes::fake::{State, serve_tcp};
use crate::waiting::until;

/// An account on the fake IMAP server at `imap_port` (any user, password `pw`), sending through
/// `smtp_port`, both without TLS.
fn account(imap_port: u16, smtp_port: u16) -> AccountConfig {
    let at = |port| ServerConfig { host: "127.0.0.1".into(), port, security: Security::None };
    AccountConfig {
        email: "me@studio.example".into(),
        username: "me@studio.example".into(),
        imap: at(imap_port),
        smtp: at(smtp_port),
        ..Default::default()
    }
}

fn at(c: &Checked) -> Option<CheckedAt> {
    match c {
        Checked::Failed { at, .. } => Some(*at),
        _ => None,
    }
}

/// Right settings: both servers signed in to, and nothing sent (no `MAIL`, `RCPT` or `DATA`).
#[test]
fn right_settings_sign_in_to_both_and_send_nothing() {
    let imap = serve_tcp(&State::new());
    let (smtp, said) = crate::smtp::tests::serve_once();
    let (incoming, outgoing) = super::settings(&account(imap, smtp), "pw", None);
    assert_eq!((incoming, outgoing), (Checked::Ok, Checked::Ok));
    let said = said.join().unwrap();
    assert!(said.contains("AUTH") && said.contains("QUIT"), "{said}");
    assert!(!said.contains("MAIL") && !said.contains("RCPT") && !said.contains("DATA"), "{said}");
}

/// Each failure says where its fix is: the password, the server's name, its port, the security
/// chosen.
#[test]
fn each_failure_says_where_its_fix_is() {
    let imap = serve_tcp(&State::new());
    let (incoming, _) = super::settings(&account(imap, 1), "wrong", None);
    assert_eq!(at(&incoming), Some(CheckedAt::Password), "{incoming:?}");

    let mut nowhere = account(imap, 1);
    nowhere.imap.host = "mail.no-such-host.invalid".into();
    let (incoming, _) = super::settings(&nowhere, "pw", None);
    assert_eq!(at(&incoming), Some(CheckedAt::Server), "{incoming:?}");

    // A port nothing listens on.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let (incoming, outgoing) = super::settings(&account(closed, closed), "pw", None);
    assert_eq!((at(&incoming), at(&outgoing)), (Some(CheckedAt::Port), Some(CheckedAt::Port)), "{incoming:?} {outgoing:?}");

    // TLS from the start, to a server that speaks plain IMAP.
    let mut tls = account(imap, 1);
    tls.imap.security = Security::Tls;
    let (incoming, _) = super::settings(&tls, "pw", None);
    assert_eq!(at(&incoming), Some(CheckedAt::Security), "{incoming:?}");
    assert!(incoming.may_be_passing() && !super::settings(&account(imap, 1), "wrong", None).0.may_be_passing());
}

/// The outgoing server's own user name signs in with its own password.
#[test]
fn the_outgoing_server_s_own_sign_in_is_used() {
    let imap = serve_tcp(&State::new());
    let (smtp, said) = crate::smtp::tests::serve_once();
    let mut a = account(imap, smtp);
    a.smtp_username = Some("sender@studio.example".into());
    let (incoming, outgoing) = super::settings(&a, "pw", Some("its-own"));
    assert_eq!((incoming, outgoing), (Checked::Ok, Checked::Ok));
    let said = said.join().unwrap();
    // PLAIN carries the user and password in base64: its own.
    let plain = mailcraft_model::base64::encode(b"\0sender@studio.example\0its-own");
    assert!(said.contains(&plain), "{said}");
}

/// One that signs in in the browser, through Graph, or has no server isn't checked here.
#[test]
fn browser_sign_ins_and_local_accounts_are_not_checked() {
    let oauth = AccountConfig { oauth: Some("google".into()), ..account(1, 1) };
    let graph = AccountConfig { graph: Some(mailcraft_model::GRAPH_URL.into()), ..account(1, 1) };
    let local = AccountConfig { email: "me@studio.example".into(), ..Default::default() };
    for a in [oauth, graph, local] {
        assert_eq!(super::settings(&a, "pw", None), (Checked::Skipped, Checked::Skipped));
    }
}

/// Through the pool: the answer carries the check's number; offline, both say so.
#[test]
fn the_pool_answers_each_check_by_its_number() {
    let imap = serve_tcp(&State::new());
    let store = crate::fakes::fake::store("account-check");
    let mut pool = crate::worker::Pool::new(store, Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::CheckAccount { check: 7, account: account(imap, 1), password: Some(Secret("pw".into())), smtp_password: None });
    let seen = until(&pool, "checked", |e| matches!(e, Event::AccountChecked { check: 7, .. }));
    let Some(Event::AccountChecked { incoming, outgoing, .. }) = seen.last() else { panic!("{seen:?}") };
    assert_eq!(incoming, &Checked::Ok);
    assert_eq!(at(outgoing), Some(CheckedAt::Port), "{outgoing:?}");

    pool.submit(Job::WorkOffline { on: true });
    pool.submit(Job::CheckAccount { check: 8, account: account(imap, 1), password: Some(Secret("pw".into())), smtp_password: None });
    let seen = until(&pool, "checked offline", |e| matches!(e, Event::AccountChecked { check: 8, .. }));
    let Some(Event::AccountChecked { incoming, .. }) = seen.last() else { panic!("{seen:?}") };
    assert!(matches!(incoming, Checked::Failed { at: CheckedAt::Other, error, .. } if error.contains("offline")), "{incoming:?}");
}
