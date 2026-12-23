//! LDAP directories (issue #536): the window that adds, tests and changes one, their card in File
//! › Options › Mail, and Select Names listing them.

use mailcraft_engine::model::{Checked, CheckedAt, DirectoryPerson, LdapDirectory, LdapSignIn, Security};

use super::*;
use crate::dialogs::LdapForm;

mod sign_ins;

/// What's drawn once it has settled, and the buttons that can be clicked.
fn settled(ctx: &egui::Context, a: &mut crate::MailApp) -> (Vec<String>, Vec<String>) {
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
    let texts = drawn_text(ctx, a, size).into_iter().map(|d| d.text).collect();
    let buttons =
        named(ctx, a, size).into_iter().filter(|n| n.role == egui::accesskit::Role::Button && !n.disabled).filter_map(|n| n.label).collect();
    (texts, buttons)
}

fn has(texts: &[String], said: &str) -> bool {
    texts.iter().any(|t| t.contains(said))
}

fn opened(name: &str, d: Option<&LdapDirectory>) -> (egui::Context, crate::MailApp) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.ui.dialog = Some(Dialog::Directory(Box::new(LdapForm::of(d))));
    (ctx, a)
}

fn form(a: &mut crate::MailApp) -> &mut LdapForm {
    match a.ui.dialog.as_mut() {
        Some(Dialog::Directory(f)) => f,
        d => panic!("the window stays open: {d:?}"),
    }
}

fn answer(a: &mut crate::MailApp, result: Checked, found: bool) {
    let check = a.session.ldap_check().unwrap().check;
    a.session.apply(MailEvent::LdapChecked { check, result, found, others: Vec::new() });
}

fn failed(at: CheckedAt, error: &str) -> Checked {
    Checked::Failed { error: error.into(), at, certificate: None }
}

/// Save tries it first and adds it once it answers; Test tries it and adds nothing.
#[test]
fn a_directory_is_tried_before_it_is_added() {
    let (ctx, mut a) = opened("ldap-add", None);
    let (_, buttons) = settled(&ctx, &mut a);
    assert!(!buttons.iter().any(|b| b == "Save" || b == "Test"), "no server yet: {buttons:?}");
    form(&mut a).host = "ldap.studio.example".into();
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Test");
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "Checking the settings…") && !buttons.iter().any(|b| b == "Save"), "not twice at once: {buttons:?}");
    answer(&mut a, Checked::Ok, true);
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "people were found in it"), "{texts:?}");
    assert!(a.session.ldap_directories().is_empty(), "only tried");
    // Changed since: what was said was of another server.
    form(&mut a).base = "dc=studio".into();
    let (texts, _) = settled(&ctx, &mut a);
    assert!(!has(&texts, "people were found in it"), "{texts:?}");
    // Changed while it's checked: neither what was checked nor what's typed since is saved.
    click_named(&ctx, &mut a, "Save");
    settled(&ctx, &mut a);
    form(&mut a).host = "elsewhere.example".into();
    answer(&mut a, Checked::Ok, true);
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(a.session.ldap_directories().is_empty() && !has(&texts, "people were found in it"), "{texts:?}");
    assert!(buttons.iter().any(|b| b == "Save"), "to be saved again: {buttons:?}");
    // Another check in its place (an agent's): not its answer.
    form(&mut a).host = "ldap.studio.example".into();
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Save");
    settled(&ctx, &mut a);
    a.session.run("ldap.check", &json!({"host": "another.example"})).unwrap();
    answer(&mut a, Checked::Ok, true);
    settled(&ctx, &mut a);
    assert!(a.session.ldap_directories().is_empty());
    click_named(&ctx, &mut a, "Save");
    settled(&ctx, &mut a);
    answer(&mut a, Checked::Ok, false);
    settled(&ctx, &mut a);
    assert!(a.ui.dialog.is_none());
    let d = &a.session.ldap_directories()[0];
    assert_eq!((d.server.host.as_str(), d.server.port, d.server.security), ("ldap.studio.example", 636, Security::Tls));
}

/// Each failure is said, and only one that may pass is saved anyway.
#[test]
fn a_directory_that_fails_says_why_and_is_not_added() {
    let (ctx, mut a) = opened("ldap-fails", None);
    let f = form(&mut a);
    (f.host, f.sign_in, f.user, f.password) = ("ldap.studio.example".into(), Some(LdapSignIn::Password), "uid=riley".into(), " pw ".into());
    assert_eq!(f.params()["password"], " pw ", "as it was typed");
    settled(&ctx, &mut a);
    for (at, error, anyway) in [
        (CheckedAt::Password, "it refused the password", false),
        (CheckedAt::SearchBase, "nothing at that base", false),
        (CheckedAt::Certificate, "a certificate no one vouches for", false),
        (CheckedAt::Port, "no answer there", true),
    ] {
        click_named(&ctx, &mut a, "Save");
        answer(&mut a, failed(at, error), false);
        let (texts, buttons) = settled(&ctx, &mut a);
        assert!(has(&texts, error.get(1..).unwrap()), "{at:?}: {texts:?}");
        assert_eq!(buttons.iter().any(|b| b == "Save anyway"), anyway, "{at:?}: {buttons:?}");
        assert_eq!(has(&texts, "or go on anyway"), anyway, "{at:?}: {texts:?}");
        assert!(a.session.ldap_directories().is_empty(), "{at:?}");
    }
    // Not once it's changed: that wasn't tried.
    form(&mut a).host = "ldap2.studio.example".into();
    let (_, buttons) = settled(&ctx, &mut a);
    assert!(!buttons.iter().any(|b| b == "Save anyway"), "{buttons:?}");
    click_named(&ctx, &mut a, "Save");
    settled(&ctx, &mut a);
    answer(&mut a, failed(CheckedAt::Port, "no answer there"), false);
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Save anyway");
    settled(&ctx, &mut a);
    assert!(a.ui.dialog.is_none() && a.session.ldap_directories()[0].server.host == "ldap2.studio.example");
}

/// What's still to be filled in is said, and each field has its name for a screen reader.
#[test]
fn what_it_needs_is_said_and_its_fields_named() {
    let (ctx, mut a) = opened("ldap-needs", None);
    let f = form(&mut a);
    (f.host, f.port, f.sign_in) = ("ldap.studio.example".into(), "99999".into(), Some(LdapSignIn::Password));
    let (texts, buttons) = settled(&ctx, &mut a);
    assert!(has(&texts, "Give a port from 1 to 65535") && has(&texts, "Type the user name the directory asks for"), "{texts:?}");
    assert!(!has(&texts, "Type the directory's password"), "one thing at a time: {texts:?}");
    assert!(!buttons.iter().any(|b| b == "Save"));
    let f = form(&mut a);
    (f.port, f.user) = ("636".into(), "uid=riley".into());
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "Type the directory's password") && !has(&texts, "Give a port"), "{texts:?}");
    assert_eq!(super::access::unnamed_text_boxes(&ctx, &mut a), [""; 0]);
}

/// Without encryption, what crosses the network readable is said: the password when there's one,
/// else whom is looked up. An organisation that requires encryption offers no such choice.
#[test]
fn a_directory_without_encryption_is_warned_of() {
    let (ctx, mut a) = opened("ldap-clear", None);
    form(&mut a).security = Security::None;
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "others on the network can see whom you look up") && !has(&texts, "your password travels in the clear"), "{texts:?}");
    form(&mut a).sign_in = Some(LdapSignIn::Password);
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "your password travels in the clear"), "{texts:?}");
    let choices = |a: &mut crate::MailApp| {
        let size = windows::layout::SIZE.with(std::cell::Cell::get);
        let n = named(&ctx, a, size).into_iter().find(|n| n.label.as_deref() == Some("Security")).unwrap();
        click(&ctx, a, n.rect.unwrap().center());
        settled(&ctx, a).0
    };
    form(&mut a).security = Security::Tls;
    settled(&ctx, &mut a);
    assert!(has(&choices(&mut a), "None (unsafe)"));
    let (ctx, mut a) = opened("ldap-clear-org", None);
    a.session.org.require_encryption = true;
    settled(&ctx, &mut a);
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let n = named(&ctx, &mut a, size).into_iter().find(|n| n.label.as_deref() == Some("Security")).unwrap();
    click(&ctx, &mut a, n.rect.unwrap().center());
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "STARTTLS") && !has(&texts, "None (unsafe)"), "{texts:?}");
}

/// A name alone changed is saved without a check; the server changed needs its password again.
#[test]
fn a_changed_directory_asks_only_for_what_it_needs() {
    let (mut a, _) = app("ldap-change");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.run("ldap.add", &json!({"host": "ldap.studio.example", "user": "uid=riley", "password": "pw"})).unwrap();
    let d = a.session.ldap_directories()[0].clone();
    a.ui.dialog = Some(Dialog::Directory(Box::new(LdapForm::of(Some(&d)))));
    form(&mut a).name = "Studio".into();
    settled(&ctx, &mut a);
    click_named(&ctx, &mut a, "Save");
    settled(&ctx, &mut a);
    assert!(a.ui.dialog.is_none() && a.session.ldap_check().is_none());
    assert_eq!(a.session.ldap_directories()[0].name, "Studio");
    let d = a.session.ldap_directories()[0].clone();
    a.ui.dialog = Some(Dialog::Directory(Box::new(LdapForm::of(Some(&d)))));
    form(&mut a).host = "elsewhere.example".into();
    let (_, buttons) = settled(&ctx, &mut a);
    assert!(!buttons.iter().any(|b| b == "Save"), "its password isn't sent elsewhere: {buttons:?}");
    form(&mut a).password = "pw".into();
    let (_, buttons) = settled(&ctx, &mut a);
    assert!(buttons.iter().any(|b| b == "Save"), "{buttons:?}");
}

/// The card lists them, each changed and (asked first) removed; none in a browser.
#[test]
fn options_lists_the_directories() {
    const TALL: egui::Vec2 = egui::vec2(1280.0, 4000.0);
    let (mut a, _) = app("ldap-options");
    let ctx = egui::Context::default();
    a.session.run("ldap.add", &json!({"host": "ldap.studio.example", "name": "Studio"})).unwrap();
    frame(&ctx, &mut a, vec![]);
    a.act(crate::Action::Backstage(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Mail);
    let drawn = |a: &mut crate::MailApp| (0..3).map(|_| drawn_strings(&ctx, a, TALL)).last().unwrap();
    let texts = drawn(&mut a);
    for said in ["Directories", "Studio", "ldap.studio.example:636 · SSL/TLS", "Change…", "Remove directory…", "Add directory…"] {
        assert!(texts.iter().any(|t| t == said), "{said}: {texts:?}");
    }
    // Found by what it's called elsewhere, from any part of the page.
    a.ui.backstage.as_mut().unwrap().find = "ldap".into();
    let texts = drawn(&mut a);
    assert!(texts.iter().any(|t| t == "Add directory…"), "{texts:?}");
    a.ui.backstage.as_mut().unwrap().find.clear();
    // One the organisation doesn't let be asked says so.
    a.session.run("ldap.update", &json!({"directory": "ldap-1", "security": "none"})).unwrap();
    a.session.org.require_encryption = true;
    let texts = drawn(&mut a);
    assert!(texts.iter().any(|t| t.contains("not encrypted · not searched")), "{texts:?}");
    a.session.jmap_only = true;
    let texts = drawn(&mut a);
    assert!(!texts.iter().any(|t| t == "Directories"), "{texts:?}");
}

/// Removing one asks first (its password goes too), and removes it.
#[test]
fn removing_a_directory_asks_first() {
    let (mut a, _) = app("ldap-remove");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.run("ldap.add", &json!({"host": "ldap.studio.example", "name": "Studio"})).unwrap();
    a.ui.dialog = Some(Dialog::RemoveDirectory { id: "ldap-1".into(), name: "Studio".into() });
    let (texts, _) = settled(&ctx, &mut a);
    assert!(has(&texts, "People in “Studio” are no longer found") && a.session.ldap_directories().len() == 1, "{texts:?}");
    click_named(&ctx, &mut a, "Remove");
    assert!(a.session.ldap_directories().is_empty() && a.ui.dialog.is_none());
}

/// Select Names offers each by its name, and lists whom it found alone.
#[test]
fn select_names_offers_each_directory() {
    let (mut a, _) = app("ldap-names");
    let ctx = egui::Context::default();
    a.session.run("ldap.add", &json!({"host": "ldap.studio.example", "name": "Studio"})).unwrap();
    a.session.run("contact.defaultBook", &json!({"source": "directory:ldap-1"})).unwrap();
    a.session.prefs.new_mail_window = false;
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    frame(&ctx, &mut a, vec![]);
    let c = a.session.compose.clone().unwrap();
    a.ui.dialog = Some(Dialog::select_names(&c, crate::dialogs::Recipients::To));
    frame(&ctx, &mut a, vec![]);
    let names = |a: &crate::MailApp| match &a.ui.dialog {
        Some(Dialog::SelectNames(f)) => (**f).clone(),
        d => panic!("{d:?}"),
    };
    let f = names(&a);
    assert_eq!((f.source.as_str(), f.directory, f.organisation), ("directory:ldap-1", true, false));
    assert_eq!(f.ldap, [("directory:ldap-1".to_string(), "Studio".to_string())]);
    if let Some(Dialog::SelectNames(f)) = &mut a.ui.dialog {
        (f.query, f.stale) = ("dana".into(), true);
    }
    frame(&ctx, &mut a, vec![]);
    assert!(names(&a).searching);
    let dana = DirectoryPerson { name: "Dana".into(), email: "dana@studio.example".into(), ..Default::default() };
    a.session.apply(MailEvent::Directory { account: "ldap-1".into(), query: "dana".into(), people: vec![dana], error: None, consent: false });
    frame(&ctx, &mut a, vec![]);
    let f = names(&a);
    assert_eq!((f.list.len(), f.searching), (1, false));
}
