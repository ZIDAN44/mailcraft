//! How a directory is signed in to, its filter, its other servers, a portable copy's password, and
//! one the organisation gave (issue #536).

use mailcraft_engine::model::{LdapCertificate, ServerConfig};

use super::*;

/// The Windows account's password isn't sent, so no warning says it's readable; the user name it
/// asks for is another.
#[test]
fn a_windows_account_says_its_password_is_not_sent() {
    let (ctx, mut a) = opened("ldap-domain", None);
    let f = form(&mut a);
    (f.host, f.security, f.sign_in) = ("dc.studio.example".into(), Security::None, Some(LdapSignIn::Domain));
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "never sent") && !has(&texts, "travels in the clear"), "{texts:?}");
    assert!(has(&texts, "Type the user name of your Windows account"), "{texts:?}");
    let f = form(&mut a);
    (f.user, f.password) = ("STUDIO\\riley".into(), "pw".into());
    let p = f.params();
    assert_eq!((p["signIn"].as_str(), p["user"].as_str()), (Some("domain"), Some("STUDIO\\riley")));
    let (_, buttons) = settled(&ctx, &mut a);
    assert!(buttons.iter().any(|b| b == "Save"), "{buttons:?}");
}

/// The drop-down offers each way, by its own name to a screen reader.
#[test]
fn each_way_to_sign_in_is_offered() {
    let (ctx, mut a) = opened("ldap-ways", None);
    settled(&ctx, &mut a);
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let n = named(&ctx, &mut a, size).into_iter().find(|n| n.label.as_deref() == Some("Sign-in")).unwrap();
    click(&ctx, &mut a, n.rect.unwrap().center());
    let (texts, _) = settled(&ctx, &mut a);
    for way in ["No sign-in", "User name and password", "Windows account", "Certificate"] {
        assert!(has(&texts, way), "{way}: {texts:?}");
    }
}

/// A certificate is chosen in the window, from a file with its password; it needs encryption.
#[test]
fn a_certificate_is_chosen_from_a_file() {
    let (ctx, mut a) = opened("ldap-certificate", None);
    let f = form(&mut a);
    (f.host, f.sign_in) = ("ldap.studio.example".into(), Some(LdapSignIn::Certificate));
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "Choose the certificate the directory is signed in to with"), "{texts:?}");
    assert!(!buttons.iter().any(|b| b == "Save"), "{buttons:?}");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../smime/testdata/signs-in.p12");
    form(&mut a).picked(path.into());
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "Enter the password for signs-in.p12."), "{texts:?}");
    assert_eq!(crate::tests::access::unnamed_text_boxes(&ctx, &mut a), [""; 0]);
    a.act(crate::Action::Submit("ldap.certificate", json!({"path": path, "password": "wrong"})));
    settled(&ctx, &mut a);
    assert!(form(&mut a).error.is_some() && form(&mut a).certificate.is_none(), "still open, and says why");
    a.act(crate::Action::Submit("ldap.certificate", json!({"path": path, "password": "secret"})));
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "Riley Berg") && !has(&texts, "Enter the password for"), "{texts:?}");
    assert!(form(&mut a).error.is_none() && buttons.iter().any(|b| b == "Save"), "{buttons:?}");
    form(&mut a).security = Security::None;
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "only over an encrypted connection") && !buttons.iter().any(|b| b == "Save"), "{texts:?}");
    form(&mut a).security = Security::Tls;
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Save");
    answer(&mut a, Checked::Ok, true);
    settled(&ctx, &mut a);
    let d = &a.session.ldap_directories()[0];
    assert_eq!((d.sign_in, d.certificate.as_ref().map(|c| c.name.as_str())), (LdapSignIn::Certificate, Some("Riley Berg")));
}

/// The system's certificates for signing in are listed, each to choose.
#[test]
fn a_certificate_on_this_computer_is_chosen() {
    if !(cfg!(windows) || cfg!(target_os = "macos")) {
        return;
    }
    let (ctx, mut a) = opened("ldap-held", None);
    let f = form(&mut a);
    (f.host, f.sign_in) = ("ldap.studio.example".into(), Some(LdapSignIn::Certificate));
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, if cfg!(windows) { "Look in Windows" } else { "Look in the Keychain" });
    a.session.apply(MailEvent::HeldKeys { keys: Vec::new(), error: None });
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "No certificate for signing in was found on this computer."), "{texts:?}");
    let cert = include_bytes!("../../../../../smime/testdata/signs-in.der").to_vec();
    click_named(&ctx, &mut a, if cfg!(windows) { "Look in Windows" } else { "Look in the Keychain" });
    let keys = vec![mailcraft_engine::model::HeldKey { label: String::new(), cert, at: "0".into() }];
    a.session.apply(MailEvent::HeldKeys { keys, error: None });
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "Riley Berg"), "{texts:?}");
    // Not offered for mail, in the account's own window.
    a.ui.dialog = Some(Dialog::SmartCard { account: "sample".into(), module: "card".into(), pin: String::new(), system: false });
    let (texts, _) = settled(&ctx, &mut a);
    assert!(!has(&texts, "Riley Berg"), "{texts:?}");
}

/// Those reached without encryption aren't asked, nor shown, once the directory itself is; and no
/// more can be ticked than are ever asked.
#[test]
fn only_other_servers_that_can_be_asked_are_offered() {
    let (ctx, mut a) = opened("ldap-others-fit", None);
    let server = |i: u16, security| ServerConfig { host: format!("dc{i}.studio.example"), port: 389, security };
    let f = form(&mut a);
    (f.host, f.security) = ("ldap.studio.example".into(), Security::None);
    settled(&ctx, &mut a);
    form(&mut a).others = vec![(server(0, Security::None), true)];
    assert_eq!(form(&mut a).params()["others"].as_array().unwrap().len(), 1);
    form(&mut a).security = Security::Tls;
    let (texts, _) = settled(&ctx, &mut a);
    assert!(!has(&texts, "Other servers") && form(&mut a).params()["others"] == json!([]), "{texts:?}");
    form(&mut a).others = (1..=9).map(|i| (server(i, Security::StartTls), i < 9)).collect();
    let ninth = "dc9.studio.example:389 · STARTTLS";
    let offered = |a: &mut crate::MailApp| {
        settled(&ctx, a);
        let size = windows::layout::SIZE.with(std::cell::Cell::get);
        named(&ctx, a, size).iter().any(|n| n.label.as_deref() == Some(ninth) && n.role == egui::accesskit::Role::CheckBox && !n.disabled)
    };
    assert!(!offered(&mut a), "eight are ticked");
    form(&mut a).others[0].1 = false;
    assert!(offered(&mut a));
}

/// What can't be read of a filter is said under it, and keeps it from being saved.
#[test]
fn a_filter_that_cannot_be_read_is_not_saved() {
    let (ctx, mut a) = opened("ldap-filter", None);
    let f = form(&mut a);
    (f.host, f.filter) = ("ldap.studio.example".into(), "(department=Sales".into());
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "brackets don't match") && !buttons.iter().any(|b| b == "Save"), "{texts:?}");
    form(&mut a).filter = "(department=Sales)".into();
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "Only the people it fits are found") && buttons.iter().any(|b| b == "Save"), "{texts:?}");
    assert_eq!(form(&mut a).params()["filter"], "(department=Sales)");
}

/// The servers a directory names are asked only once ticked: one named as it's saved waits for
/// the user to see it.
#[test]
fn another_server_is_asked_only_once_ticked() {
    let (ctx, mut a) = opened("ldap-others", None);
    form(&mut a).host = "ldap.studio.example".into();
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Save");
    let other = ServerConfig { host: "ldap2.studio.example".into(), port: 636, security: Security::Tls };
    let check = a.session.ldap_check().unwrap().check;
    a.session.apply(MailEvent::LdapChecked { check, result: Checked::Ok, found: true, others: vec![other.clone()] });
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "Other servers") && has(&texts, "ldap2.studio.example:636 · SSL/TLS"), "{texts:?}");
    assert!(a.session.ldap_directories().is_empty(), "the user hasn't seen it yet");
    assert_eq!(form(&mut a).params()["others"], json!([]), "not unless ticked");
    click_named(&ctx, &mut a, "ldap2.studio.example:636 · SSL/TLS");
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Save");
    settled(&ctx, &mut a);
    answer(&mut a, Checked::Ok, true);
    settled(&ctx, &mut a);
    assert_eq!(a.session.ldap_directories()[0].others, std::slice::from_ref(&other));
    // Another server in its place: what the last one named isn't its.
    let d = a.session.ldap_directories()[0].clone();
    a.ui.dialog = Some(Dialog::Directory(Box::new(LdapForm::of(Some(&d)))));
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "ldap2.studio.example"), "{texts:?}");
    form(&mut a).host = "elsewhere.example".into();
    let (texts, _) = settled(&ctx, &mut a);
    assert!(!has(&texts, "ldap2.studio.example") && form(&mut a).params()["others"] == json!([]), "{texts:?}");
}

/// A portable copy offers to keep the password on this computer, and says where.
#[test]
fn a_portable_copy_asks_whether_to_keep_the_password() {
    let (ctx, mut a) = opened("ldap-portable", None);
    let f = form(&mut a);
    (f.host, f.sign_in, f.user, f.password) = ("ldap.studio.example".into(), Some(LdapSignIn::Password), "uid=riley".into(), "pw".into());
    let (texts, _) = settled(&ctx, &mut a);
    assert!(!has(&texts, "Remember on this computer"), "an installed copy keeps it: {texts:?}");
    a.session.portable = true;
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "Remember on this computer") && !has(&texts, "system keychain"), "{texts:?}");
    assert!(form(&mut a).params().get("remember").is_none(), "as it was until it's changed");
    click_named(&ctx, &mut a, "Remember on this computer");
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "system keychain") && form(&mut a).params()["remember"] == json!(true), "{texts:?}");
}

/// One the organisation gave says so: signed in to here, and nothing else of it changed.
#[test]
fn an_organisations_directory_is_only_signed_in_to() {
    const TALL: egui::Vec2 = egui::vec2(1280.0, 4000.0);
    let (mut a, _) = app("ldap-given");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let profile = json!({"directories": [{"name": "Lantern staff", "server": "ldap.studio.example", "signIn": "password"}]});
    a.session.set_organisation(mailcraft_engine::policy::Organisation::from_sources(vec![("policies.json".into(), profile, true)]));
    let given = a.session.ldap_given().first().cloned().expect("the profile's directory");
    frame(&ctx, &mut a, vec![]);
    a.act(crate::Action::Backstage(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Mail);
    let drawn = |a: &mut crate::MailApp| (0..3).map(|_| drawn_strings(&ctx, a, TALL)).last().unwrap();
    let texts = drawn(&mut a);
    for said in ["Lantern staff", "Set by your organisation · not searched until you sign in", "Sign in…"] {
        assert!(texts.iter().any(|t| t == said), "{said}: {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "Remove directory…"), "{texts:?}");
    a.ui.backstage = None;
    a.ui.dialog = Some(Dialog::Directory(Box::new(LdapForm::of(Some(&given)))));
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "Set by your organisation") && !has(&texts, "Search base"), "{texts:?}");
    assert!(!buttons.iter().any(|b| b == "Sign in"), "{buttons:?}");
    let f = form(&mut a);
    (f.user, f.password) = ("uid=riley".into(), "pw".into());
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Sign in");
    // It names others, as Active Directory does: which are asked is the organisation's to say.
    let check = a.session.ldap_check().unwrap().check;
    let others = vec![ServerConfig { host: "ldap2.studio.example".into(), port: 636, security: Security::Tls }];
    a.session.apply(MailEvent::LdapChecked { check, result: Checked::Ok, found: true, others });
    settled(&ctx, &mut a);
    assert!(a.ui.dialog.is_none() && a.session.ldap_signed_in(&given.id));
    a.act(crate::Action::Backstage(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Mail);
    let texts = drawn(&mut a);
    assert!(texts.iter().any(|t| t == "Set by your organisation · searched") && texts.iter().any(|t| t == "Sign out"), "{texts:?}");
}

/// Select Names says there are more, and asks for them; past what it can show, to type more.
#[test]
fn select_names_asks_for_more_people() {
    let (mut a, _) = app("ldap-more");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.run("ldap.add", &json!({"host": "ldap.studio.example", "name": "Studio"})).unwrap();
    a.session.run("contact.defaultBook", &json!({"source": "directory:ldap-1"})).unwrap();
    a.session.prefs.new_mail_window = false;
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    frame(&ctx, &mut a, vec![]);
    let c = a.session.compose.clone().unwrap();
    a.ui.dialog = Some(Dialog::select_names(&c, crate::dialogs::Recipients::To));
    frame(&ctx, &mut a, vec![]);
    if let Some(Dialog::SelectNames(f)) = &mut a.ui.dialog {
        (f.query, f.stale) = ("dana".into(), true);
    }
    let found = |n: usize| -> Vec<DirectoryPerson> {
        (0..n).map(|i| DirectoryPerson { name: format!("Dana {i}"), email: format!("dana{i}@studio.example"), ..Default::default() }).collect()
    };
    settled(&ctx, &mut a);
    let say = |a: &mut crate::MailApp, n: usize| {
        let (id, query) = ("ldap-1".to_string(), "dana".to_string());
        a.session.apply(MailEvent::Directory { account: id.clone(), query: query.clone(), people: found(n), error: None, consent: false });
        a.session.apply(MailEvent::LdapFound { directory: id, query, more: true, others: Vec::new(), unreached: Vec::new() });
        settled(&ctx, a)
    };
    let (texts, _) = say(&mut a, 100);
    assert!(has(&texts, "The directory has more people for this."), "{texts:?}");
    click_named(&ctx, &mut a, "Show all");
    let (texts, _) = say(&mut a, 1_000);
    assert!(has(&texts, "more people than can be shown") && !has(&texts, "Show all"), "{texts:?}");
    let Some(Dialog::SelectNames(f)) = &a.ui.dialog else { panic!() };
    assert_eq!(f.list.len(), 1_000);
}

/// A certificate's name is what a directory kept with one shows.
#[test]
fn a_kept_certificate_is_named() {
    let d = LdapDirectory {
        id: "ldap-1".into(),
        name: "Studio".into(),
        server: ServerConfig { host: "ldap.studio.example".into(), port: 636, security: Security::Tls },
        sign_in: LdapSignIn::Certificate,
        certificate: Some(LdapCertificate { name: "Riley Berg".into(), fingerprint: "ab".into() }),
        ..Default::default()
    };
    let (ctx, mut a) = opened("ldap-kept", Some(&d));
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "Riley Berg"), "{texts:?}");
}
