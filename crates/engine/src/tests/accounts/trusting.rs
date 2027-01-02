//! A mail server's certificate no authority vouches for: on this computer (issue #77), or a
//! company's or home server's elsewhere (issue #105), trusted when asked or from a file.

use super::*;
use mailcraft_model::UntrustedCertificate;

/// A refusal of this certificate, from this server.
fn shown(host: &str, fingerprint: &str) -> UntrustedCertificate {
    UntrustedCertificate { host: host.into(), fingerprint: fingerprint.into(), ..UntrustedCertificate::default() }
}

/// The refusal names the certificate: it's asked about once, trusting it is kept with the
/// account and starts the account again, and what isn't a fingerprint is refused.
#[test]
fn a_local_server_s_certificate_is_asked_about_once_then_trusted() {
    let mut s = Session::open(Some(temp("trust-certificate")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let print = "ab".repeat(32);
    let said = format!("secure connection: {}", shown("127.0.0.1", &print).refusal());
    let kind = FailureKind::UntrustedCertificate(Box::new(shown(" 127.0.0.1 ", &print.to_ascii_uppercase())));
    let refused = SyncStatus::Error { error: said.clone(), kind: kind.clone() };
    s.apply(Event::Status { account: id.clone(), status: refused.clone() });
    assert_eq!(s.ask_certificate, [(id.clone(), shown("127.0.0.1", &print))]);
    // Refused again as it tries again, or as it sends: asked once.
    s.ask_certificate.clear();
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Connecting });
    s.apply(Event::Status { account: id.clone(), status: refused });
    s.apply(Event::Queued { account: id.clone(), id: 9, error: said.clone(), kind });
    assert!(s.ask_certificate.is_empty());
    // Another refusal isn't one to ask about, nor one that only has its words, nor one whose
    // fingerprint isn't one.
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::error("secure connection: invalid peer certificate: UnknownIssuer") });
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::error(said.replace(&print, &"cd".repeat(32))) });
    let odd = FailureKind::UntrustedCertificate(Box::new(shown("127.0.0.1", "zz")));
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Error { error: said, kind: odd } });
    assert!(s.ask_certificate.is_empty());

    // Trusted (typed in capitals, with room around it): kept, and the account starts again with it.
    s.run("account.trustCertificate", &json!({"account": id, "fingerprint": format!(" {} ", print.to_ascii_uppercase())})).unwrap();
    let trusted = |s: &Session| s.account(&id).map(|a| a.config.trusted_certificates.clone()).unwrap_or_default();
    assert_eq!(trusted(&s), std::slice::from_ref(&print));
    let jobs = s.take_jobs();
    assert!(
        jobs.iter().any(|j| matches!(j, Job::Start { account, .. } if account.id == id && account.trusted_certificates == [print.clone()])),
        "{jobs:?}"
    );
    let saved: Vec<mailcraft_model::AccountConfig> = s.store.as_ref().unwrap().load_accounts().unwrap();
    assert_eq!(saved.iter().find(|c| c.id == id).map(|c| c.trusted_certificates.clone()), Some(vec![print.clone()]), "kept for next time");
    // Trusted twice, it's there once; the newest few are kept.
    s.run("account.trustCertificate", &json!({"account": id, "fingerprint": print})).unwrap();
    assert_eq!(trusted(&s).len(), 1);
    for n in 0..12u8 {
        s.run("account.trustCertificate", &json!({"account": id, "fingerprint": format!("{n:02x}").repeat(32)})).unwrap();
    }
    let kept = trusted(&s);
    assert_eq!(kept.len(), mailcraft_model::MAX_TRUSTED_CERTIFICATES);
    assert_eq!(kept.last().map(String::as_str), Some("0b".repeat(32).as_str()));
    assert!(!kept.contains(&print), "the oldest gave way");

    for bad in [
        json!({"account": id}),
        json!({"account": id, "fingerprint": "abc"}),
        json!({"account": id, "fingerprint": "zz".repeat(32)}),
        json!({"account": "nobody", "fingerprint": print}),
        json!({"account": "sample", "fingerprint": print}),
        json!({"fingerprint": print}),
    ] {
        assert!(matches!(s.run("account.trustCertificate", &bad), Err(CmdError::Params(_))), "{bad}");
    }
}

#[test]
fn a_dav_certificate_is_asked_about_and_kept_for_its_host_only() {
    let mut s = Session::open(Some(temp("trust-dav-certificate")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let mut config = s.account(&id).unwrap().config.clone();
    config.dav = Some(mailcraft_model::DavSettings {
        caldav: "https://calendar.home.lan/".into(),
        carddav: "https://contacts.home.lan/".into(),
        username: None,
    });
    s.update_account(config, None).unwrap();
    s.take_jobs();

    let print = "ab".repeat(32);
    let mut certificate = shown("calendar.home.lan", &print);
    certificate.dav = true;
    certificate.remote = true;
    s.apply(Event::CertificateRefused { account: id.clone(), certificate: Box::new(certificate.clone()) });
    assert_eq!(s.ask_certificate, [(id.clone(), certificate.clone())]);

    let pim = s.pim_mut(&id);
    pim.caldav_home = Some(String::new());
    pim.carddav_home = Some(String::new());
    pim.dav_checked = Some(NOW);
    s.apply(Event::DavSynced {
        account: id.clone(),
        sync: Box::new(mailcraft_model::pim::DavSync { checked: NOW, certificate_refused: vec![certificate.clone()], ..Default::default() }),
    });
    assert_eq!(s.pim.get(&id).and_then(|p| p.dav_checked), None, "a certificate refusal isn't a completed lookup");

    let mut mail_certificate = shown("Calendar.Home.Lan.", &print);
    mail_certificate.dav = false;
    mail_certificate.remote = true;
    s.apply(Event::CertificateRefused { account: id.clone(), certificate: Box::new(mail_certificate.clone()) });
    assert_eq!(s.ask_certificate.len(), 2, "mail and DAV refusals keep distinct prompt identities");

    let pim = s.pim_mut(&id);
    pim.caldav_home = Some("https://calendar.home.lan/calendar/".into());
    pim.carddav_home = Some("https://contacts.home.lan/addressbook/".into());
    pim.caldav_found_at = Some("https://calendar.home.lan/".into());
    pim.carddav_found_at = Some("https://contacts.home.lan/".into());
    pim.dav_checked = Some(NOW);
    s.save_pim(&id);
    s.run("account.trustCertificate", &json!({"account": id, "fingerprint": print, "dav": true, "host": "Calendar.Home.Lan."})).unwrap();
    let account = &s.account(&id).unwrap().config;
    assert!(account.trusted_certificates.is_empty());
    assert_eq!(
        account.trusted_dav_certificates,
        [mailcraft_model::TrustedDavCertificate { host: "calendar.home.lan".into(), fingerprint: print.clone() }]
    );
    let pim = s.pim.get(&id).unwrap();
    assert_eq!(pim.caldav_home, None);
    assert_eq!(pim.carddav_home.as_deref(), Some("https://contacts.home.lan/addressbook/"));
    assert_eq!(pim.caldav_found_at, None);
    assert_eq!(pim.carddav_found_at.as_deref(), Some("https://contacts.home.lan/"));
    assert_eq!(pim.dav_checked, None);
    assert!(s.take_jobs().iter().any(|job| matches!(job, Job::Start { account, .. }
            if account.id == id
                && account.trusted_dav_certificates == [mailcraft_model::TrustedDavCertificate {
                    host: "calendar.home.lan".into(),
                    fingerprint: print.clone()
                }]
                && s.pim.get(&id).is_some_and(|p| p.dav_checked.is_none()))));

    s.run("account.forgetCertificate", &json!({"account": id, "fingerprint": print, "dav": true, "host": "calendar.home.lan"})).unwrap();
    assert!(s.account(&id).unwrap().config.trusted_dav_certificates.is_empty());
    assert_eq!(s.ask_certificate.len(), 1, "forgetting a DAV pin clears only the DAV prompt");
}

/// A company's own authority, as its IT hands it out (MailCraft's test one; its key was thrown
/// away), and a server's certificate made by hand for `home.lan`.
const AUTHORITY: &str = "-----BEGIN CERTIFICATE-----
MIIBsDCCAVegAwIBAgIUWtdF1YzkvG0MciS3AbXMuleseWcwCgYIKoZIzj0EAwIw
JTEjMCEGA1UEAwwaTWFpbENyYWZ0IFRlc3QgSW50ZXJuYWwgQ0EwIBcNMjYxMTA0
MjAwNjU3WhgPMjEyNjEwMTEyMDA2NTdaMCUxIzAhBgNVBAMMGk1haWxDcmFmdCBU
ZXN0IEludGVybmFsIENBMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE51BeS15b
1cjK0hRCAhWrVfTQ5VZLW5tmZ7fP+cyQMuuflHYb2Wxl+JYlmFNV1JwVVBrSi/3/
rOSlYQNQLzpO7KNjMGEwHQYDVR0OBBYEFIP4fiWnxPcuij9xrsQhdlpxi/ABMB8G
A1UdIwQYMBaAFIP4fiWnxPcuij9xrsQhdlpxi/ABMA8GA1UdEwEB/wQFMAMBAf8w
DgYDVR0PAQH/BAQDAgIEMAoGCCqGSM49BAMCA0cAMEQCIHrpZf/NDu6lDDEpmWrd
lE4owBPA/KRXrV5IK/KDrNYSAiAfXXrCofoIUXVYSb3XOrQALvtYyCn5BAs6gtaJ
V78zWQ==
-----END CERTIFICATE-----";

const HAND_MADE: &str = "-----BEGIN CERTIFICATE-----
MIIBfTCCASOgAwIBAgIUPU1r+e+KwYCaKp01AKtQukNtuT0wCgYIKoZIzj0EAwIw
EzERMA8GA1UEAwwIaG9tZS5sYW4wIBcNMjYxMTE1MjExNTM5WhgPMjEyNjEwMjIy
MTE1MzlaMBMxETAPBgNVBAMMCGhvbWUubGFuMFkwEwYHKoZIzj0CAQYIKoZIzj0D
AQcDQgAEjb5bZifajgwQzypNdk/R5yVNilawdn8VkEVHLTVtmYVWWkg/mOPfdwBW
/+QN300tNlW6m28zmjSy6FtG+yPMlqNTMFEwHQYDVR0OBBYEFJOK5+J1UnapI8C2
txuPEFIP8yVOMB8GA1UdIwQYMBaAFJOK5+J1UnapI8C2txuPEFIP8yVOMA8GA1Ud
EwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDSAAwRQIhAO8WcO4D8DmWac9XDvbS+IhX
LIYgYnSA4eRWoFxUcL+sAiAMpfW2k21IPyQJY/wKLkIZzIJnZdDt00jrpFpKUPaR
hA==
-----END CERTIFICATE-----";

/// Issue #105: certificates imported from a file (PEM, one or several, or DER) are kept with the
/// account, which starts again with them; shown by whom they're for; each once; forgotten by
/// fingerprint, as one trusted when asked is. What isn't a certificate, or an account with no
/// mail servers of its own, is refused.
#[test]
fn certificates_from_a_file_are_trusted_and_forgotten() {
    let mut s = Session::open(Some(temp("trust-file")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let both = format!("issued by IT\r\n{AUTHORITY}\r\n{HAND_MADE}\n");
    let told = s.run("account.trustCertificateFile", &json!({"account": id, "data": both.as_bytes()})).unwrap();
    assert_eq!(told["trusted"][0]["name"], "MailCraft Test Internal CA");
    assert_eq!(told["trusted"][1]["name"], "home.lan");
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::Start { account, .. } if account.id == id && account.trusted_authorities.len() == 2)), "{jobs:?}");
    let shown = s.trusted_certificates(&id);
    let names: Vec<_> = shown.iter().map(|c| c.name.clone()).collect();
    assert_eq!(
        names,
        [
            Some(("MailCraft Test Internal CA".to_string(), "MailCraft Test Internal CA".to_string())),
            Some(("home.lan".to_string(), "home.lan".to_string()))
        ]
    );
    let saved: Vec<mailcraft_model::AccountConfig> = s.store.as_ref().unwrap().load_accounts().unwrap();
    assert_eq!(saved.iter().find(|c| c.id == id).map(|c| c.trusted_authorities.len()), Some(2), "kept for next time");

    // The same file again, or the authority alone as DER: each kept once.
    s.run("account.trustCertificateFile", &json!({"account": id, "data": both.as_bytes()})).unwrap();
    let der = mailcraft_mime::decode_base64(AUTHORITY.lines().filter(|l| !l.starts_with("-----")).collect::<String>().as_str()).unwrap();
    s.run("account.trustCertificateFile", &json!({"account": id, "data": der})).unwrap();
    assert_eq!(s.trusted_certificates(&id).len(), 2);

    // Forgotten by fingerprint, in any case, as one trusted when asked is.
    let authority = shown[0].fingerprint.clone();
    s.run("account.trustCertificate", &json!({"account": id, "fingerprint": "cd".repeat(32)})).unwrap();
    assert_eq!(s.trusted_certificates(&id).len(), 3);
    s.take_jobs();
    s.run("account.forgetCertificate", &json!({"account": id, "fingerprint": authority.to_ascii_uppercase()})).unwrap();
    s.run("account.forgetCertificate", &json!({"account": id, "fingerprint": "cd".repeat(32)})).unwrap();
    let left: Vec<String> = s.trusted_certificates(&id).into_iter().map(|c| c.fingerprint).collect();
    assert_eq!(left, [shown[1].fingerprint.clone()]);
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::Start { account, .. } if account.id == id)), "starts again without them");
    assert!(matches!(s.run("account.forgetCertificate", &json!({"account": id, "fingerprint": authority})), Err(CmdError::Params(_))));
    // One kept that can't be read (the accounts' file changed by hand): not shown, and taken
    // back by its bytes' fingerprint.
    let mut config = s.account(&id).map(|a| a.config.clone()).unwrap();
    config.trusted_authorities.push(mailcraft_model::base64::encode(b"not a certificate"));
    s.update_account(config, None).unwrap();
    assert_eq!(s.trusted_certificates(&id).len(), 1);
    let junk = mailcraft_smime::cert::fingerprint(b"not a certificate");
    s.run("account.forgetCertificate", &json!({"account": id, "fingerprint": junk})).unwrap();
    assert_eq!(s.account(&id).map(|a| a.config.trusted_authorities.len()), Some(1));

    for bad in [
        json!({"account": id, "data": b"no certificate here".to_vec()}),
        json!({"account": id, "data": b"-----BEGIN CERTIFICATE-----\nnot base64!\n-----END CERTIFICATE-----".to_vec()}),
        json!({"account": id, "data": Vec::<u8>::new()}),
        json!({"account": id, "data": "-----BEGIN CERTIFICATE-----
MIIB".repeat(10_000).into_bytes()}),
        json!({"account": id, "data": format!("-----BEGIN CERTIFICATE-----
{}
-----END CERTIFICATE-----", "A".repeat(40_000)).into_bytes()}),
        json!({"account": "sample", "data": AUTHORITY.as_bytes()}),
        json!({"account": "nobody", "data": AUTHORITY.as_bytes()}),
        json!({"account": id}),
    ] {
        assert!(s.run("account.trustCertificateFile", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.trusted_certificates(&id).len(), 1);
}

/// A JMAP account connects to web addresses alone, checked as every web address is: nothing to
/// trust by hand there.
#[test]
fn an_account_on_web_addresses_trusts_nothing_by_hand() {
    let mut s = Session::open(Some(temp("trust-web")), mailcraft_model::dates::Clock::new(NOW, 0));
    let added = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw", "jmap": "https://jmap.studio.example/session"}));
    let id = added.unwrap()["account"].as_str().unwrap().to_string();
    assert!(matches!(s.run("account.trustCertificate", &json!({"account": id, "fingerprint": "ab".repeat(32)})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("account.trustCertificateFile", &json!({"account": id, "data": AUTHORITY.as_bytes()})), Err(CmdError::Params(_))));
}

/// A certificate made out to other names than the server's (a domain's own name for its mail
/// service's server, issue #402): the mail service's servers are looked for once, and when its
/// certificate is for them, the account's servers of that name change to them, checked in full.
#[test]
fn a_certificate_for_other_names_finds_the_mail_service_s_servers() {
    use mailcraft_model::{Security, ServerConfig};
    let mut s = Session::open(Some(temp("trust-other-names")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let mut config = s.account(&id).unwrap().config.clone();
    config.imap = ServerConfig { host: "imap.studio.example.".into(), port: 143, security: Security::StartTls };
    config.smtp = ServerConfig { host: "smtp.studio.example".into(), port: 587, security: Security::StartTls };
    s.update_account(config, None).unwrap();
    s.take_jobs();
    let print = "ab".repeat(32);
    let other =
        UntrustedCertificate { remote: true, other_names: true, names: vec!["*.mailhost.example".into()], ..shown("imap.studio.example", &print) };
    let kind = FailureKind::UntrustedCertificate(Box::new(other.clone()));
    let refused = SyncStatus::Error { error: other.refusal(), kind };
    s.apply(Event::Status { account: id.clone(), status: refused.clone() });
    let jobs = s.take_jobs();
    let asked: Vec<_> = jobs.iter().filter(|j| matches!(j, Job::FindProviderServers { .. })).collect();
    assert!(
        matches!(asked.as_slice(), [Job::FindProviderServers { account, email, host, names, .. }]
            if *account == id && email == "riley@studio.example" && host == "imap.studio.example" && names == &["*.mailhost.example"]),
        "{jobs:?}"
    );
    assert!(s.looking_for_provider_servers(&id, "imap.studio.example"));
    // Refused again: not looked for again.
    s.apply(Event::Status { account: id.clone(), status: refused });
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FindProviderServers { .. })));
    // Nothing to change to yet: refused.
    assert!(matches!(s.run("account.useProviderServers", &json!({"account": id, "host": "imap.studio.example"})), Err(CmdError::Params(_))));

    // An answer not asked for is let be; the one asked for is kept.
    let imap = ServerConfig { host: "imap.mailhost.example".into(), port: 993, security: Security::Tls };
    s.apply(Event::ProviderServers { account: id.clone(), host: "smtp.studio.example".into(), imap: Some(imap.clone()), pop: None, smtp: None });
    assert_eq!(s.provider_servers(&id, "smtp.studio.example"), None);
    s.apply(Event::ProviderServers { account: id.clone(), host: "imap.studio.example".into(), imap: Some(imap.clone()), pop: None, smtp: None });
    assert!(!s.looking_for_provider_servers(&id, "imap.studio.example"));
    s.run("account.useProviderServers", &json!({"account": id, "host": "IMAP.studio.example"})).unwrap();
    let a = s.account(&id).unwrap();
    assert_eq!(a.config.imap, imap);
    assert_eq!(a.config.smtp.host, "smtp.studio.example", "a server of another name stays");
    assert!(a.config.trusted_certificates.is_empty(), "nothing trusted by hand");
    assert!(
        s.take_jobs().iter().any(|j| matches!(j, Job::Start { account, .. } if account.id == id && account.imap.host == "imap.mailhost.example"))
    );
    // Junk: refused.
    for bad in [json!({"account": id}), json!({"account": "nobody", "host": "x"}), json!({"account": id, "host": "smtp.studio.example"})] {
        assert!(matches!(s.run("account.useProviderServers", &bad), Err(CmdError::Params(_))), "{bad}");
    }
}
