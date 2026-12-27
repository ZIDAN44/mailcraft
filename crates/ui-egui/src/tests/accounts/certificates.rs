//! A mail server's certificate made out to other names than the server's (a domain's own name
//! for its mail service's server, issue #402): the mail service's own servers offered where its
//! certificate is for them, else trusting it, asked as made out to other names.

use mailcraft_engine::model::{FailureKind, Security, ServerConfig, UntrustedCertificate};

use super::*;

/// An account on a domain's own server name, refused for a certificate made out to its mail
/// service's names: the account and the certificate's fingerprint.
fn refused(a: &mut crate::MailApp, ctx: &egui::Context) -> (String, String) {
    a.act(crate::Action::Submit("account.add", json!({"email": "zoe@studio.example", "password": "pw", "imapHost": "imap.studio.example"})));
    let id = a.session.accounts.iter().find(|x| x.config.email == "zoe@studio.example").map(|x| x.config.id.clone()).unwrap();
    let print = "0a1b2c3d".repeat(8);
    let shown = UntrustedCertificate {
        host: "imap.studio.example".into(),
        fingerprint: print.clone(),
        remote: true,
        subject: "mailhost.example".into(),
        issuer: "R11".into(),
        names: vec!["*.mailhost.example".into(), "mailhost.example".into()],
        not_before: 1_700_000_000,
        not_after: 1_900_000_000,
        other_names: true,
        ..Default::default()
    };
    let status = SyncStatus::Error { error: shown.refusal(), kind: FailureKind::UntrustedCertificate(Box::new(shown)) };
    a.session.apply(MailEvent::Status { account: id.clone(), status });
    a.ui.dialog = None;
    a.announce(ctx);
    assert!(matches!(&a.ui.dialog, Some(Dialog::TrustCertificate { shown, .. }) if shown.other_names), "asked at once");
    (id, print)
}

#[test]
fn a_long_account_address_wraps_without_clipping_in_the_trust_dialog() {
    let (mut a, _) = app("trust-long-address");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let (id, _) = refused(&mut a, &ctx);
    let mut config = a.session.account(&id).map(|a| a.config.clone()).unwrap();
    let email_address = format!("{}@example.test", "long.mailbox.segment.".repeat(3));
    config.email = email_address.clone();
    a.session.update_account(config, None).unwrap();

    let size = egui::vec2(580.0, 800.0);
    let mut email = None;
    for _ in 0..3 {
        email = drawn_text(&ctx, &mut a, size).into_iter().find(|d| d.text == email_address);
    }
    let email = email.expect("the full account address is drawn");
    assert!(email.rect.height() > crate::sizes::BODY, "{email:?}");
    assert!(email.ink.left() >= email.clip.left() && email.ink.right() <= email.clip.right(), "{email:?}");
}

/// What the dialog draws once it has faded in, and its buttons that can be clicked.
fn settled(ctx: &egui::Context, a: &mut crate::MailApp) -> (Vec<String>, Vec<String>) {
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
    let texts = drawn_strings(ctx, a, size);
    let buttons =
        named(ctx, a, size).into_iter().filter(|n| n.role == egui::accesskit::Role::Button && !n.disabled).filter_map(|n| n.label).collect();
    (texts, buttons)
}

/// While the mail service's servers are looked for, the certificate is shown as made out to
/// other names and can't be trusted yet; found, and its certificate for them, using them is
/// offered instead of trusting it, and changes the account's server, trusting nothing.
#[test]
fn the_mail_service_s_server_is_offered_before_trusting() {
    let (mut a, _) = app("trust-other-names");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let (id, _) = refused(&mut a, &ctx);
    let (texts, buttons) = settled(&ctx, &mut a);
    for said in
        ["Trust a certificate made out to other names?", "*.mailhost.example, mailhost.example", "Looking for your mail service's own servers…"]
    {
        assert!(texts.iter().any(|t| t.contains(said)), "{said}: {texts:?}");
    }

    assert!(!buttons.iter().any(|b| b == "Trust this certificate"), "not while looking: {buttons:?}");

    let imap = ServerConfig { host: "imap.mailhost.example".into(), port: 993, security: Security::Tls };
    a.session.apply(MailEvent::ProviderServers {
        account: id.clone(),
        host: "imap.studio.example".into(),
        imap: Some(imap.clone()),
        pop: None,
        smtp: None,
    });
    let (texts, buttons) = settled(&ctx, &mut a);
    for said in ["Use your mail service's server?", "imap.mailhost.example", "nothing needs trusting"] {
        assert!(texts.iter().any(|t| t.contains(said)), "{said}: {texts:?}");
    }
    assert!(buttons.iter().any(|b| b == "Use your mail service's server"), "{buttons:?}");
    assert!(!buttons.iter().any(|b| b == "Trust this certificate"), "the safer way alone: {buttons:?}");
    click_named(&ctx, &mut a, "Use your mail service's server");
    let config = a.session.account(&id).map(|x| x.config.clone()).unwrap();
    assert_eq!(config.imap, imap);
    assert!(config.trusted_certificates.is_empty());
    assert!(a.ui.dialog.is_none());
}

#[test]
fn calendar_trust_dialog_shows_other_names_and_old_certificate_warning() {
    let (mut a, _) = app("calendar-certificate-dialog");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let (id, _) = refused(&mut a, &ctx);

    let cases = [
        (
            UntrustedCertificate {
                host: "dav.studio.example".into(),
                fingerprint: "0a1b2c3d".repeat(8),
                remote: true,
                subject: "calendar.example.test".into(),
                issuer: "Example CA".into(),
                names: vec!["calendar.example.test".into()],
                not_before: 1_700_000_000,
                not_after: 1_900_000_000,
                other_names: true,
                dav: true,
                ..Default::default()
            },
            "Trust a certificate made out to other names?",
            None,
        ),
        (
            UntrustedCertificate {
                host: "dav.studio.example".into(),
                fingerprint: "0a1b2c3d".repeat(8),
                remote: true,
                subject: "dav.studio.example".into(),
                issuer: "Example CA".into(),
                names: vec!["dav.studio.example".into()],
                not_before: 1_700_000_000,
                not_after: 1_900_000_000,
                dav: true,
                unsupported_version: true,
                ..Default::default()
            },
            "Trust this calendar or address book server's certificate?",
            Some("This certificate uses a version this TLS client cannot verify."),
        ),
    ];

    for (shown, title, warning) in cases {
        a.ui.dialog = Some(Dialog::TrustCertificate { account: id.clone(), shown: Box::new(shown) });

        let (texts, _) = settled(&ctx, &mut a);
        assert!(texts.iter().any(|text| text.contains(title)), "{title}: {texts:?}");
        assert!(texts.iter().any(|text| text.contains("dav.studio.example")), "{texts:?}");
        assert!(!texts.iter().any(|text| text.contains("No authority this computer trusts vouches")), "{texts:?}");
        assert!(!texts.iter().any(|text| text.contains("Trust a certificate file")), "{texts:?}");
        if let Some(warning) = warning {
            assert!(texts.iter().any(|text| text.contains(warning)), "{warning}: {texts:?}");
        }
    }
}

/// Where the mail service gives no server its certificate is for, trusting it is offered, as
/// made out to other names, and kept by its fingerprint.
#[test]
fn a_certificate_for_other_names_is_trusted_when_nothing_safer_is_found() {
    let (mut a, _) = app("trust-other-names-none");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let (id, print) = refused(&mut a, &ctx);
    a.session.apply(MailEvent::ProviderServers { account: id.clone(), host: "imap.studio.example".into(), imap: None, pop: None, smtp: None });
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(!texts.iter().any(|t| t.contains("Looking for")), "{texts:?}");
    for said in ["Trust a certificate made out to other names?", "Trust it only if your mail service confirms", "0A1B 2C3D 0A1B 2C3D"] {
        assert!(texts.iter().any(|t| t.contains(said)), "{said}: {texts:?}");
    }
    assert!(!buttons.iter().any(|b| b == "Use your mail service's server"), "{buttons:?}");
    click_named(&ctx, &mut a, "Trust this certificate");
    let config = a.session.account(&id).map(|x| x.config.clone()).unwrap();
    assert_eq!(config.trusted_certificates, [print]);
    assert_eq!(config.imap.host, "imap.studio.example");
}
