//! An account's settings checked in its window: Connect (and Save, once its servers changed)
//! checks first, adds or saves once they pass, says what failed under its field, offers to go on
//! anyway only where the settings may be right, and asks about a server's own certificate there.

use mailcraft_engine::model::{Checked, CheckedAt, UntrustedCertificate};

use super::*;

/// What the window draws once it has faded in (each text and where), and its buttons that can
/// be clicked.
fn settled(ctx: &egui::Context, a: &mut crate::MailApp) -> (Vec<crate::tests::Drawn>, Vec<String>) {
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
    let texts = drawn_text(ctx, a, size);
    let buttons =
        named(ctx, a, size).into_iter().filter(|n| n.role == egui::accesskit::Role::Button && !n.disabled).filter_map(|n| n.label).collect();
    (texts, buttons)
}

fn has(texts: &[crate::tests::Drawn], said: &str) -> bool {
    texts.iter().any(|d| d.text.contains(said))
}

/// The add window, its address and password typed, Connect clicked: the check it started.
fn connected(ctx: &egui::Context, a: &mut crate::MailApp) -> u64 {
    let mut d = Dialog::add_account_with("zoe@studio.example", false);
    if let Dialog::AddAccount(f) = &mut d {
        f.password = "pw".into();
    }
    a.ui.dialog = Some(d);
    settled(ctx, a);
    click_named(ctx, a, "Connect");
    a.session.account_check().map(|c| c.check).unwrap()
}

fn answer(a: &mut crate::MailApp, check: u64, incoming: Checked, outgoing: Checked) {
    a.session.apply(MailEvent::AccountChecked { check, incoming, outgoing });
}

fn failed(at: CheckedAt, error: &str) -> Checked {
    Checked::Failed { error: error.into(), at, certificate: None }
}

fn added(a: &crate::MailApp) -> Option<mailcraft_engine::model::AccountConfig> {
    a.session.accounts.iter().find(|x| x.config.email == "zoe@studio.example").map(|x| x.config.clone())
}

/// Connect checks the settings and leaves the window open, saying so, with nothing added; once
/// they pass, the account is added as it was checked and the window closes. Its Inbox opens, and
/// a notice says it was added (issue #466: the window just closed, saying nothing).
#[test]
fn connect_checks_first_and_adds_once_it_passes() {
    let (mut a, _) = app("check-connect");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let check = connected(&ctx, &mut a);
    assert!(added(&a).is_none(), "nothing added before the check");
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(matches!(a.ui.dialog, Some(Dialog::AddAccount(_))), "the window stays open");
    // Beside the buttons, in sight however far the form scrolls.
    let row = |said: &str| texts.iter().find(|d| d.text == said).map(|d| d.rect.center().y).unwrap_or_else(|| panic!("no {said}"));
    assert!((row("Checking the settings…") - row("Cancel")).abs() < 1.0);
    assert!(!buttons.iter().any(|b| b == "Connect"), "not twice at once: {buttons:?}");

    answer(&mut a, check, Checked::Ok, Checked::Ok);
    settled(&ctx, &mut a);
    let c = added(&a).expect("added once it passed");
    assert_eq!(c.imap.host, "mail.studio.example");
    assert!(a.ui.dialog.is_none());
    assert_eq!(a.session.view, mailcraft_engine::View::Folder { account: c.id.clone(), folder: "INBOX".into() }, "its Inbox open");
    assert_eq!(a.session.notices.last().map(|n| (n.text.as_str(), n.error)), Some(("Account added: zoe@studio.example", false)));
}

/// Added from the File page (its Add account…), the page shows the account added, its Inbox open
/// behind it (issue #466).
#[test]
fn an_account_added_from_the_file_page_is_shown_there() {
    let (mut a, _) = app("check-file-page");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Backstage(crate::backstage::Page::Info));
    let check = connected(&ctx, &mut a);
    answer(&mut a, check, Checked::Ok, Checked::Ok);
    settled(&ctx, &mut a);
    let c = added(&a).expect("added once it passed");
    assert_eq!(a.ui.backstage.as_ref().and_then(|p| p.account.clone()), Some(c.id.clone()), "the File page shows it");
    assert_eq!(a.session.view, mailcraft_engine::View::Folder { account: c.id, folder: "INBOX".into() });
}

/// A server that didn't answer: said under its row, Server settings opened for it, and the
/// account can be added anyway; a refused password is said under the password, with no way
/// round it.
#[test]
fn failures_are_said_under_their_fields() {
    let (mut a, _) = app("check-failed");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let check = connected(&ctx, &mut a);
    answer(&mut a, check, failed(CheckedAt::Port, "Nothing answered on port 993."), Checked::Ok);
    let (texts, buttons) = settled(&ctx, &mut a);
    let at = |said: &str| texts.iter().filter(|d| d.text.contains(said)).map(|d| d.rect.top()).next_back().unwrap_or_else(|| panic!("no {said}"));
    let error = at("Nothing answered on port 993.");
    assert!(at("Incoming mail (IMAP)") < error && error < at("Outgoing mail (SMTP)"), "under the incoming server's row");
    let note = at("go on anyway");
    assert!(error < note && note < at("Outgoing mail (SMTP)"), "why, under it");
    assert!(buttons.iter().any(|b| b == "Add anyway"), "{buttons:?}");
    click_named(&ctx, &mut a, "Add anyway");
    assert!(added(&a).is_some() && a.ui.dialog.is_none(), "added anyway");

    let (mut a, _) = app("check-refused");
    let check = connected(&ctx, &mut a);
    answer(&mut a, check, failed(CheckedAt::Password, "The server refused the user name or password."), Checked::Ok);
    let (texts, buttons) = settled(&ctx, &mut a);
    let at = |said: &str| texts.iter().filter(|d| d.text == said).map(|d| d.rect.top()).next_back().unwrap_or_else(|| panic!("no {said}"));
    assert!(at("Password") < at("The server refused the user name or password."));
    assert!(!has(&texts, "go on anyway") && !buttons.iter().any(|b| b == "Add anyway"), "{buttons:?}");
    assert!(added(&a).is_none());
}

/// A server's own certificate is asked about in the window: trusted, the settings are checked
/// again with it, and it goes with the account added.
#[test]
fn a_certificate_is_trusted_in_the_window() {
    let (mut a, _) = app("check-certificate");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let check = connected(&ctx, &mut a);
    let print = "0a1b2c3d".repeat(8);
    let shown = UntrustedCertificate {
        host: "imap.studio.example".into(),
        fingerprint: print.clone(),
        remote: true,
        subject: "imap.studio.example".into(),
        issuer: "Studio CA".into(),
        names: vec!["imap.studio.example".into()],
        not_before: 1_700_000_000,
        not_after: 1_900_000_000,
        other_names: false,
        ..Default::default()
    };
    let refused = Checked::Failed { error: shown.refusal(), at: CheckedAt::Certificate, certificate: Some(Box::new(shown)) };
    answer(&mut a, check, refused, Checked::Ok);
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "0A1B 2C3D 0A1B 2C3D"), "its fingerprint is shown: {:?}", texts.iter().map(|d| &d.text).collect::<Vec<_>>());
    assert!(!buttons.iter().any(|b| b == "Add anyway"), "never round a certificate: {buttons:?}");
    click_named(&ctx, &mut a, "Trust this certificate");
    let again = a.session.account_check().map(|c| c.check).unwrap();
    assert!(again > check, "checked again");
    answer(&mut a, again, Checked::Ok, Checked::Ok);
    settled(&ctx, &mut a);
    assert_eq!(added(&a).expect("added").trusted_certificates, [print]);
}

/// Account settings: saved at once when how it signs in is unchanged; its server changed, it's
/// checked first and saved once that passes.
#[test]
fn changed_servers_are_checked_before_they_are_saved() {
    let (mut a, _) = app("check-save");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Submit("account.add", json!({"email": "zoe@studio.example", "password": "pw"})));
    let open = |a: &mut crate::MailApp, host: &str, name: &str| {
        let mut d = Dialog::edit_account(&added(a).unwrap());
        if let Dialog::EditAccount(f) = &mut d {
            f.imap_host = host.into();
            f.name = name.into();
        }
        a.ui.dialog = Some(d);
    };
    open(&mut a, "mail.studio.example", "Studio");
    settled(&ctx, &mut a);
    let before = a.session.account_check().map(|c| c.check);
    click_named(&ctx, &mut a, "Save");
    assert_eq!(a.session.account_check().map(|c| c.check), before, "nothing to check");
    assert_eq!(added(&a).unwrap().name, "Studio");
    assert!(a.ui.dialog.is_none());

    open(&mut a, "imap.studio.example", "Studio");
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Save");
    let check = a.session.account_check().map(|c| c.check).unwrap();
    assert_eq!(added(&a).unwrap().imap.host, "mail.studio.example", "not saved before it passes");
    assert!(matches!(a.ui.dialog, Some(Dialog::EditAccount(_))));
    answer(&mut a, check, Checked::Ok, Checked::Ok);
    settled(&ctx, &mut a);
    assert_eq!(added(&a).unwrap().imap.host, "imap.studio.example");
    assert!(a.ui.dialog.is_none());
}

/// A certificate made out to other names (issue #402): not trusted while the mail service's own
/// servers are looked for; where they're found, using them is offered instead, puts them in and
/// checks again, and the account is added with them and nothing trusted.
#[test]
fn a_certificate_for_other_names_offers_the_mail_service_s_server_first() {
    use mailcraft_engine::model::{Job, Security, ServerConfig};
    let (mut a, _) = app("check-other-names");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let check = connected(&ctx, &mut a);
    a.session.take_jobs();
    let shown = UntrustedCertificate {
        host: "mail.studio.example".into(),
        fingerprint: "0a1b2c3d".repeat(8),
        remote: true,
        subject: "*.mailhost.example".into(),
        issuer: "Public CA".into(),
        names: vec!["*.mailhost.example".into(), "mailhost.example".into()],
        not_before: 1_700_000_000,
        not_after: 1_900_000_000,
        other_names: true,
        ..Default::default()
    };
    let refused = Checked::Failed { error: shown.refusal(), at: CheckedAt::Certificate, certificate: Some(Box::new(shown)) };
    answer(&mut a, check, refused, Checked::Ok);
    let looked_for = a.session.take_jobs().into_iter().find_map(|j| match j {
        Job::FindProviderServers { account, host, .. } => Some((account, host)),
        _ => None,
    });
    let Some((key, host)) = looked_for else { panic!("the mail service's servers aren't looked for") };
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "Looking for your mail service's own servers"));
    assert!(!buttons.iter().any(|b| b == "Trust this certificate"), "not while they're looked for: {buttons:?}");

    let imap = ServerConfig { host: "imap.mailhost.example".into(), port: 993, security: Security::Tls };
    let smtp = ServerConfig { host: "smtp.mailhost.example".into(), port: 465, security: Security::Tls };
    a.session.apply(MailEvent::ProviderServers { account: key, host, imap: Some(imap.clone()), pop: None, smtp: Some(smtp.clone()) });
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "imap.mailhost.example, smtp.mailhost.example"), "{:?}", texts.iter().map(|d| &d.text).collect::<Vec<_>>());
    assert!(!buttons.iter().any(|b| b == "Trust this certificate"), "nothing to trust: {buttons:?}");
    click_named(&ctx, &mut a, "Use your mail service's server");
    let again = a.session.account_check().map(|c| c.check).unwrap();
    assert!(again > check, "checked again");
    answer(&mut a, again, Checked::Ok, Checked::Ok);
    settled(&ctx, &mut a);
    let c = added(&a).expect("added");
    assert_eq!((c.imap, c.smtp), (imap, smtp));
    assert!(c.trusted_certificates.is_empty(), "nothing trusted by hand");
}

/// Account settings likewise: a changed server whose certificate is made out to other names has
/// the mail service's own put in when that's chosen, and saved once they pass.
#[test]
fn saving_offers_the_mail_service_s_server_for_a_certificate_for_other_names() {
    use mailcraft_engine::model::{Job, Security, ServerConfig};
    let (mut a, _) = app("check-save-other-names");
    // The window scrolls to the offer at once.
    a.session.prefs.animations = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Submit("account.add", json!({"email": "zoe@studio.example", "password": "pw"})));
    let mut d = Dialog::edit_account(&added(&a).unwrap());
    if let Dialog::EditAccount(f) = &mut d {
        f.imap_host = "imap.studio.example".into();
    }
    a.ui.dialog = Some(d);
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Save");
    let check = a.session.account_check().map(|c| c.check).unwrap();
    a.session.take_jobs();
    let shown = UntrustedCertificate {
        host: "imap.studio.example".into(),
        fingerprint: "0a1b2c3d".repeat(8),
        remote: true,
        names: vec!["*.mailhost.example".into()],
        other_names: true,
        ..UntrustedCertificate::default()
    };
    let refused = Checked::Failed { error: shown.refusal(), at: CheckedAt::Certificate, certificate: Some(Box::new(shown)) };
    answer(&mut a, check, refused, Checked::Ok);
    let Some((key, host)) = a.session.take_jobs().into_iter().find_map(|j| match j {
        Job::FindProviderServers { account, host, .. } => Some((account, host)),
        _ => None,
    }) else {
        panic!("the mail service's servers aren't looked for")
    };
    let imap = ServerConfig { host: "imap.mailhost.example".into(), port: 993, security: Security::Tls };
    a.session.apply(MailEvent::ProviderServers { account: key, host, imap: Some(imap.clone()), pop: None, smtp: None });
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Use your mail service's server");
    let again = a.session.account_check().map(|c| c.check).unwrap();
    assert!(again > check, "checked again");
    answer(&mut a, again, Checked::Ok, Checked::Ok);
    settled(&ctx, &mut a);
    let c = added(&a).unwrap();
    assert_eq!(c.imap, imap);
    assert!(c.trusted_certificates.is_empty() && a.ui.dialog.is_none());
}
