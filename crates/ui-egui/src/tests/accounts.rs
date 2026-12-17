//! UI tests: the account forms, the File page and its options.

use super::*;

mod archiving;
mod automatic_replies;
mod certificates;
mod checking;
pub(super) mod compacting;
mod fields_look;
mod forms;
mod held_keys;
pub(super) mod importing;
mod offers;
mod options_look;
mod send_receive;
mod shared_mailboxes;

pub(super) fn jmap_form() -> Dialog {
    let mut d = Dialog::add_account_with("zoe@fastmail.example", true);
    if let Dialog::AddAccount(f) = &mut d {
        f.kind = crate::dialogs::AccountKind::Jmap;
        f.jmap_url = " https://api.fastmail.example/jmap/session".into();
        f.password = "pw".into();
    }
    d
}

pub(super) fn pop_form() -> Dialog {
    let mut d = Dialog::add_account_with("ana@example.org", true);
    if let Dialog::AddAccount(f) = &mut d {
        f.imap_host = "imap.example.org".into();
        f.smtp_host = "smtp.example.org".into();
        f.kind = crate::dialogs::AccountKind::Pop;
        f.pop_host = "pop.example.org".into();
        f.pop_port = "995".into();
        f.pop_security = mailcraft_engine::model::Security::Tls;
        f.pst = "C:/Mail/old.pst".into();
        f.password = "pw".into();
    }
    d
}

pub(super) fn calendar_form() -> Dialog {
    let mut d = Dialog::add_account();
    if let Dialog::AddAccount(f) = &mut d {
        f.calendar_only = true;
        f.dav_url = " https://cloud.example.org/remote.php/dav ".into();
        f.email = "zoe@example.org".into();
        f.password = "app-pw".into();
    }
    d
}

pub(super) fn graph_form() -> Dialog {
    let mut d = Dialog::add_account_with("ana@contoso.example", true);
    if let Dialog::AddAccount(f) = &mut d {
        f.kind = crate::dialogs::AccountKind::Graph;
    }
    d
}

#[test]
fn the_account_form_adds_exchange_accounts() {
    let (mut a, _) = app("graph-form");
    let p = match graph_form() {
        Dialog::AddAccount(f) => f.params(),
        _ => serde_json::Value::Null,
    };
    assert_eq!((p["graph"].clone(), p.get("password")), (serde_json::json!(true), None), "Microsoft sign-in, no password");
    a.session.oauth_available = vec!["microsoft".into()];
    let mut p = p;
    p["oauth"] = serde_json::json!("microsoft");
    a.act(crate::Action::Submit("account.add", p));
    let added = a.session.accounts.iter().find(|x| x.config.email == "ana@contoso.example").unwrap();
    assert!(added.config.graph.is_some() && added.config.oauth.is_some());
}

/// The first shared mailbox added to a Microsoft 365 account signs in at once, so Microsoft's
/// permissions for other people's mail are approved (the mailbox was refused until then, said
/// only in the log); the next one added doesn't.
#[test]
fn adding_the_first_shared_mailbox_on_microsoft_365_signs_in() {
    let (mut a, _) = app("shared-mailbox-sign-in");
    a.session.oauth_available = vec!["microsoft".into()];
    let id =
        a.session.run("account.add", &json!({"email": "riley@contoso.example", "graph": true})).unwrap()["account"].as_str().unwrap().to_string();
    let signs_in = |a: &mut MailApp| a.session.take_jobs().iter().any(|j| matches!(j, mailcraft_engine::model::Job::SignIn { .. }));
    signs_in(&mut a);
    for (address, asked) in [("sales@contoso.example", true), ("help@contoso.example", false)] {
        a.ui.dialog = Some(Dialog::AddSharedMailbox { account: id.clone(), address: address.into(), error: None });
        a.act(crate::Action::Submit("account.addSharedMailbox", json!({"account": id, "address": address})));
        assert!(a.ui.dialog.is_none(), "{address}: added");
        assert_eq!(signs_in(&mut a), asked, "{address}");
    }
}

#[test]
fn the_file_page_shows_accounts_replies_space_and_options() {
    let (mut a, _) = app("backstage");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    backstage_tour(&mut a, &ctx);
    // A server account: its automatic replies are asked for once, and shown when they arrive.
    let id = a.session.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    a.act(crate::Action::Backstage(crate::backstage::Page::Info));
    if let Some(b) = a.ui.backstage.as_mut() {
        b.account = Some(id.clone());
    }
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(a.session.account(&id).unwrap().vacation, mailcraft_engine::VacationState::Loading), "asked the server");
    a.session.apply(mailcraft_engine::model::Event::Vacation {
        account: id.clone(),
        vacation: Some(mailcraft_engine::model::job::Vacation {
            enabled: true,
            text: "Away".into(),
            until: Some("2026-10-20".into()),
            ..Default::default()
        }),
        error: None,
    });
    a.session.apply(mailcraft_engine::model::Event::Quota { account: id.clone(), used: 3 << 30, limit: 15 << 30 });
    frame(&ctx, &mut a, vec![]);
    // The replies dialog saves through the command; bad dates are reported in it.
    let mut d = Dialog::vacation(&id, &Default::default(), false, &a.session.clock);
    if let Dialog::Vacation(f) = &mut d {
        f.enabled = true;
        f.text = "Back Monday".into();
        f.dated = true;
        f.until = "20 October".into();
    }
    a.ui.dialog = Some(d);
    let p = match &a.ui.dialog {
        Some(Dialog::Vacation(f)) => f.params(),
        _ => serde_json::Value::Null,
    };
    a.act(crate::Action::Submit("account.setVacation", p));
    assert!(matches!(&a.ui.dialog, Some(Dialog::Vacation(f)) if f.error.as_deref().is_some_and(|e| e.contains("not a date"))));
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    // Escape leaves the File page too.
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(a.ui.backstage.is_none() && a.ui.dialog.is_none());
}

/// An Exchange account's automatic replies: who outside the organisation gets one is shown as the
/// server keeps it and saved as `account.setVacation` takes it; a reply of their own goes only to
/// someone.
#[test]
fn automatic_replies_keep_who_outside_gets_one() {
    use crate::dialogs::Outside;
    for (kept, shown, sent) in [("", Outside::Anyone, "all"), ("known", Outside::Known, "known"), ("none", Outside::NoOne, "none")] {
        let v = mailcraft_engine::model::job::Vacation {
            enabled: true,
            text: "Away".into(),
            external: Some("Out".into()),
            outside: kept.into(),
            ..Default::default()
        };
        let Dialog::Vacation(f) = Dialog::vacation("sample", &v, true, &Clock::new(NOW, 0)) else { panic!("not the replies dialog") };
        assert_eq!(f.outside, shown, "{kept:?}");
        let p = f.params();
        assert_eq!(p["outside"], sent, "{kept:?}");
        assert_eq!(p.get("external").is_some(), sent != "none", "{kept:?}");
    }
}

/// Issue #61: calendars and contacts only, from a Nextcloud or Radicale address, with no email.
#[test]
fn the_account_form_adds_calendar_only_accounts() {
    let (mut a, _) = app("calendar-form");
    let p = match calendar_form() {
        Dialog::AddAccount(f) => f.calendar_params(),
        _ => serde_json::Value::Null,
    };
    assert_eq!(
        (p["dav"].clone(), p["email"].clone(), p["username"].clone()),
        (json!("https://cloud.example.org/remote.php/dav"), json!("zoe@example.org"), json!(""))
    );
    a.act(crate::Action::Submit("account.add", p));
    let added = a.session.accounts.iter().find(|x| x.config.email == "zoe@example.org").unwrap();
    assert!(added.config.is_calendar_only());
    assert_eq!(added.config.username, "zoe@example.org", "signs in with the address when no user name is given");
    let id = added.config.id.clone();
    // Issue #86: it has no mailbox, so the folder pane doesn't list it; File › Info does. (The
    // notice that it was added, which names it, put aside.)
    assert!(a.session.notices.iter().any(|n| n.text == "Account added: zoe@example.org"));
    a.session.notices.clear();
    a.run("view.module", json!({"name": "mail"}));
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    drawn_text(&ctx, &mut a, size);
    let pane: Vec<String> = drawn_strings(&ctx, &mut a, size);
    assert!(pane.iter().any(|t| t.contains("(sample)")), "{pane:?}");
    assert!(!pane.iter().any(|t| t.contains("zoe@example.org") || t == "Calendars and contacts"), "{pane:?}");
    assert!(!pane.iter().any(|t| t == "All Inboxes"), "one mailbox: nothing to gather, {pane:?}");
    a.act(crate::Action::Backstage(crate::backstage::Page::Info));
    // (Picked in the page's list of accounts.)
    if let Some(page) = a.ui.backstage.as_mut() {
        page.account = Some(id);
    }
    drawn_text(&ctx, &mut a, size);
    let info: Vec<String> = drawn_strings(&ctx, &mut a, size);
    assert!(info.iter().any(|t| t.contains("zoe@example.org")), "{info:?}");
    // With no mailbox at all, the pane says where what there is can be found.
    a.ui.backstage = None;
    a.session.accounts.retain(|x| x.config.is_calendar_only());
    drawn_text(&ctx, &mut a, size);
    let pane: Vec<String> = drawn_strings(&ctx, &mut a, size);
    assert!(pane.iter().any(|t| t == "Calendars and contacts") && !pane.iter().any(|t| t.contains("zoe@example.org")), "{pane:?}");
}

#[test]
fn the_account_form_adds_jmap_accounts() {
    let (mut a, _) = app("jmap-form");
    let p = match jmap_form() {
        Dialog::AddAccount(f) => f.params(),
        _ => serde_json::Value::Null,
    };
    assert_eq!(p["jmap"], "https://api.fastmail.example/jmap/session");
    assert!(p.get("imapHost").is_none(), "no IMAP servers for a JMAP account");
    a.act(crate::Action::Submit("account.add", p));
    let added = a.session.accounts.iter().find(|x| x.config.email == "zoe@fastmail.example").unwrap();
    assert!(added.config.jmap.is_some() && !added.is_local());
}

#[test]
fn the_account_form_adds_pop_accounts_with_their_old_data_file() {
    let (mut a, _) = app("pop-form");
    let p = match pop_form() {
        Dialog::AddAccount(f) => f.params(),
        _ => serde_json::Value::Null,
    };
    assert_eq!((p["pop"].clone(), p["popHost"].clone(), p["popPort"].clone()), (json!(true), json!("pop.example.org"), json!(995)));
    assert_eq!((p["popDelete"].clone(), p["pst"].clone()), (json!(false), json!("C:/Mail/old.pst")), "a copy stays on the server");
    assert_eq!((p["popKeepDays"].clone(), p["popDeleteWithTrash"].clone()), (json!(14), json!(false)), "for 14 days, as Outlook's default");
    assert!(p.get("imapHost").is_none(), "no IMAP server for a POP account");
    a.act(crate::Action::Submit("account.add", p));
    let added = a.session.accounts.iter().find(|x| x.config.email == "ana@example.org").unwrap();
    assert!(added.config.pop.is_some() && !added.is_local());
    assert_eq!(added.config.pop_keep_days, Some(14));
    // Its server settings edit the POP server, and when the server's copy goes.
    let Dialog::EditAccount(mut e) = Dialog::edit_account(&added.config) else { panic!() };
    assert_eq!(e.params()["popHost"], "pop.example.org");
    (e.pop_keep.for_days, e.pop_keep.until_deleted) = (false, true);
    assert_eq!((e.params()["popKeepDays"].clone(), e.params()["popDeleteWithTrash"].clone()), (json!(0), json!(true)));
    e.pop_keep.keep = false;
    assert_eq!((e.params()["popDelete"].clone(), e.params()["popDeleteWithTrash"].clone()), (json!(true), json!(false)));
}

/// Issue #1: a shared mailbox is a mailbox of its own in the folder pane, after the account's
/// folders, open or collapsed (its unread mail then beside its name); a special folder under the
/// server's own name draws as it is.
#[test]
fn a_shared_mailbox_draws_as_a_mailbox_of_its_own() {
    use mailcraft_engine::model::{Folder, FolderRole};
    let (mut a, _) = app("shared-mailbox");
    let mut folders = a.session.account("sample").unwrap().folders.clone();
    if let Some(inbox) = folders.iter_mut().find(|f| f.role == FolderRole::Inbox) {
        inbox.name = Some("Postvak IN".into());
    }
    let shared = |path: &str, role: FolderRole, unread: u32| Folder {
        account: "sample".into(),
        path: path.into(),
        delimiter: Some('/'),
        selectable: true,
        unread,
        mailbox: Some("test@studio.example".into()),
        mailbox_role: role,
        ..Default::default()
    };
    folders.push(shared("Test Grommunio/Postvak IN", FolderRole::Inbox, 3));
    folders.push(shared("Test Grommunio", FolderRole::Other, 0));
    folders.push(shared("Test Grommunio/Postvak IN/Orders", FolderRole::Other, 0));
    a.session.apply(MailEvent::Folders { account: "sample".into(), folders });
    let paths: Vec<String> = a.session.account("sample").unwrap().folders.iter().map(|f| f.path.clone()).collect();
    assert_eq!(&paths[paths.len() - 3..], ["Test Grommunio", "Test Grommunio/Postvak IN", "Test Grommunio/Postvak IN/Orders"]);
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("folder.open", json!({"account": "sample", "folder": "Test Grommunio/Postvak IN"}));
    frame(&ctx, &mut a, vec![]);
    // In Favorites it says whose Inbox it is.
    a.run("folder.favorite", json!({"account": "sample", "folder": "Test Grommunio/Postvak IN", "on": true}));
    a.run("view.collapse", json!({"key": "folder:sample/Test Grommunio"}));
    frame(&ctx, &mut a, vec![]);
    let e = a.session.run("folder.rename", &json!({"account": "sample", "folder": "Test Grommunio/Postvak IN", "name": "X"})).unwrap_err();
    assert!(e.to_string().contains("can't be renamed"), "{e}");
}

/// Issue #3: Server settings show the outgoing server's own sign-in; left alone, its kept
/// password stays (none is sent), and turned off it goes back to the incoming server's.
#[test]
fn server_settings_keep_the_outgoing_servers_own_sign_in() {
    let mut c = mailcraft_engine::model::AccountConfig::guess("zoe@example.org");
    c.id = "a1".into();
    c.smtp_username = Some("relay-user".into());
    let Dialog::EditAccount(mut f) = Dialog::edit_account(&c) else { panic!("the server settings") };
    assert!(f.smtp_sign_in.own && f.smtp_sign_in.kept);
    let p = f.params();
    assert_eq!(p["smtpUsername"], "relay-user");
    assert!(p.get("smtpPassword").is_none(), "the kept password stays");
    f.smtp_sign_in.password = "new".into();
    assert_eq!(f.params()["smtpPassword"], "new");
    f.smtp_sign_in.own = false;
    assert!(f.params()["smtpUsername"].is_null());
}

/// Issue #4: online only, from the account forms and File › Options. Added with it ticked (on
/// from the start when portable), the account's mail is kept in memory; Options lists a switch
/// for each account that can be online only (not the sample mailbox), and Account settings keeps it.
#[test]
fn an_account_is_kept_online_only_from_the_forms() {
    let (mut a, _) = app("online-only");
    let ctx = egui::Context::default();
    a.session.portable = true;
    a.ui.dialog = Some(Dialog::add_account_with("zoe@example.org", false));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let mut p = match &mut a.ui.dialog {
        Some(Dialog::AddAccount(f)) => {
            assert_eq!(f.online_only, Some(true), "ticked when portable");
            f.password = "pw".into();
            f.params()
        }
        _ => serde_json::Value::Null,
    };
    assert_eq!(p["onlineOnly"], json!(true));
    p["imapHost"] = json!("mail.example.org");
    a.act(crate::Action::Submit("account.add", p));
    let id = a.session.accounts.iter().find(|x| x.config.email == "zoe@example.org").map(|x| x.config.id.clone()).unwrap();
    assert!(a.session.store.as_ref().unwrap().is_online_only(&id));

    // File › Options and Info draw it; the switch turns it off.
    crate::tests::backstage_tour(&mut a, &ctx);
    a.act(crate::Action::Run("account.onlineOnly", json!({"account": id, "on": false})));
    assert!(!a.session.store.as_ref().unwrap().is_online_only(&id));

    // Account settings: the box is as the account is; ticked and saved, it's online only again.
    let config = a.session.account(&id).unwrap().config.clone();
    let mut d = Dialog::edit_account(&config);
    let p = match &mut d {
        Dialog::EditAccount(f) => {
            assert!(!f.online_only);
            f.online_only = true;
            f.params()
        }
        _ => serde_json::Value::Null,
    };
    a.ui.dialog = Some(d);
    frame(&ctx, &mut a, vec![]);
    a.act(crate::Action::Submit("account.update", p));
    assert!(a.session.store.as_ref().unwrap().is_online_only(&id));
    // Not portable: a new account isn't, unless asked.
    a.session.portable = false;
    a.ui.dialog = Some(Dialog::add_account_with("ana@example.org", false));
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::AddAccount(f)) if f.online_only == Some(false) && f.params().get("onlineOnly").is_none()));
}

/// A dozen accounts waiting for their password: the bar over the panes says the first and how
/// many more, and the Activity panel lists them all, none past the window's edge (in the status
/// bar they ran over what was beside them).
#[test]
fn many_accounts_waiting_fit_the_status() {
    let (mut a, _) = app("status-many");
    let ctx = egui::Context::default();
    for n in 0..12 {
        let c = mailcraft_engine::model::AccountConfig::guess(&format!("waiting{n}@studio.example"));
        a.session.add_account(c, None).unwrap();
    }
    let ids: Vec<String> = a.session.accounts.iter().filter(|x| x.config.email.starts_with("waiting")).map(|x| x.config.id.clone()).collect();
    assert_eq!(ids.len(), 12);
    for id in &ids {
        a.session.apply(MailEvent::Status { account: id.clone(), status: SyncStatus::NeedsPassword { error: String::new() } });
    }
    let size = egui::vec2(1000.0, 1400.0);
    let texts: Vec<String> = (0..3).map(|_| drawn_strings(&ctx, &mut a, size)).last().unwrap_or_default();
    // The sample's mailbox counts too: it's offline, and that waits on you as well.
    let more = texts.iter().find(|t| t.ends_with(" more")).cloned().unwrap_or_default();
    assert!(more == "12 more" || more == "11 more", "the first, and how many more: {texts:?}");
    a.ui.activity.open = true;
    let mut drawn = Vec::new();
    for _ in 0..4 {
        drawn = drawn_text(&ctx, &mut a, size);
    }
    // Where their letters are (a right-to-left row lays a text out from its end).
    // The panel's, at the window's end (the folder pane lists the accounts too).
    let listed: Vec<_> = drawn
        .iter()
        .filter(|d| d.text.starts_with("waiting") && d.text.ends_with("@studio.example") && d.rect.left() > 500.0)
        .map(|d| (d.text.clone(), d.ink.min.x, d.ink.max.x))
        .collect();
    assert_eq!(listed.len(), 12, "each in the panel: {listed:?}");
    assert!(listed.iter().all(|(_, l, r)| *l >= 0.0 && *r <= 1000.0), "inside the window: {listed:?}");
}

/// An account's trouble that needs you is told apart from one that only waits to be tried again:
/// the status bar says which (and no other), links to what helps, and Sign in again opens it.
#[test]
fn an_account_s_trouble_is_said_and_offers_what_helps() {
    use mailcraft_engine::model::{FailureKind, MICROSOFT_IMAP_CLOSED, MICROSOFT_NO_PASSWORDS, UntrustedCertificate};
    let (mut a, _) = app("troubles");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    a.act(crate::Action::Submit("account.add", json!({"email": "zoe@example.org", "password": "pw", "imapHost": "mail.example.org"})));
    let id = a.session.accounts.iter().find(|x| x.config.email == "zoe@example.org").map(|x| x.config.id.clone()).unwrap();
    let print = "ab".repeat(32);
    let closed = format!("{MICROSOFT_IMAP_CLOSED}. Turn on IMAP on Outlook.com.");
    let words = ["Sign in with Microsoft", "Mailbox won't open", "Certificate not trusted yet"];
    let no_passwords = format!("{MICROSOFT_NO_PASSWORDS} (Basic authentication is disabled)");
    let shown = UntrustedCertificate { host: "mail.example.org".into(), fingerprint: print.clone(), remote: true, ..Default::default() };
    let certificate = format!("secure connection: {}", shown.refusal());
    let local = FailureKind::UntrustedCertificate(Box::new(shown));
    let cases = [
        (SyncStatus::Error { error: no_passwords.clone(), kind: FailureKind::MicrosoftNoPasswords }, Some(words[0])),
        (SyncStatus::Error { error: closed.clone(), kind: FailureKind::MicrosoftImapClosed }, Some(words[1])),
        (SyncStatus::Error { error: certificate.clone(), kind: local }, Some(words[2])),
        (SyncStatus::error("the server closed the connection: bye"), None),
        // Told by its kind, not its words: these only wait to be tried again.
        (SyncStatus::error(no_passwords), None),
        (SyncStatus::error(closed.clone()), None),
        (SyncStatus::error(certificate), None),
    ];
    for (status, said) in cases {
        a.session.apply(MailEvent::Status { account: id.clone(), status });
        a.ui.dialog = None;
        // The sample's offline mailbox would come first: it isn't what's tried here.
        a.session.prefs.work_offline = false;
        drawn_text(&ctx, &mut a, size);
        let texts = drawn_strings(&ctx, &mut a, size);
        // Waiting for you: the bar over the panes says what. Otherwise, why it's disconnected,
        // and trying again.
        assert!(texts.iter().any(|t| t == "zoe@example.org"), "{said:?}: {texts:?}");
        assert_eq!(texts.iter().any(|t| Some(t.as_str()) == said), said.is_some(), "{said:?}: {texts:?}");
        assert_eq!(texts.iter().any(|t| t == "Try again"), said.is_none(), "{said:?}: {texts:?}");
        assert!(words.iter().filter(|w| Some(**w) != said).all(|w| !texts.iter().any(|t| t.ends_with(w))), "{said:?}: {texts:?}");
        a.act(crate::Action::SignInAgain(id.clone()));
        match (said, &a.ui.dialog) {
            (Some("Mailbox won't open"), Some(Dialog::MailboxClosed { error, .. })) => assert_eq!(error, &closed),
            (Some("Certificate not trusted yet"), Some(Dialog::TrustCertificate { shown, .. })) => {
                assert_eq!((shown.host.as_str(), shown.fingerprint.as_str(), shown.remote), ("mail.example.org", print.as_str(), true));
            }
            (Some("Sign in with Microsoft") | None, Some(Dialog::Password { .. })) => {}
            (said, d) => panic!("{said:?}: {:?}", d.as_ref().map(std::mem::discriminant)),
        }
    }
}

/// Issue #164: Google asking for an app password is said in the interface's language, Google's
/// English text gone: as the notice, in the password asked for next (with the page that makes
/// one a click away), and when a message isn't sent for it.
#[test]
fn googles_app_password_is_asked_for_in_your_language() {
    use mailcraft_engine::model::GOOGLE_APP_PASSWORD_NEEDED;
    let (mut a, _) = app("google-app-password");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 900.0);
    a.act(crate::Action::Submit("account.add", json!({"email": "zoe@gmail.com", "password": "pw"})));
    let id = a.session.accounts.iter().find(|x| x.config.email == "zoe@gmail.com").map(|x| x.config.id.clone()).unwrap();
    a.ui.dialog = None;
    a.ui.language = "de".into();
    crate::i18n::set_current(crate::i18n::Lang::from_code("de").unwrap());
    let german = crate::i18n::t(GOOGLE_APP_PASSWORD_NEEDED).to_string();
    let link = crate::i18n::t("Make an app password").to_string();
    assert_ne!(german, GOOGLE_APP_PASSWORD_NEEDED, "translated");
    a.session.apply(MailEvent::Status { account: id.clone(), status: SyncStatus::NeedsPassword { error: GOOGLE_APP_PASSWORD_NEEDED.into() } });
    drawn_text(&ctx, &mut a, size);
    drawn_text(&ctx, &mut a, size);
    let texts = drawn_strings(&ctx, &mut a, size);
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(matches!(&a.ui.dialog, Some(Dialog::Password { account, .. }) if *account == id), "the password asked for");
    assert_eq!(texts.iter().filter(|t| **t == german).count(), 2, "the notice and the prompt: {texts:?}");
    assert!(texts.contains(&link), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("Application-specific") || t.contains("needs its password")), "{texts:?}");

    // Not sent for it (Gmail's outgoing server refusing the same way).
    a.ui.dialog = None;
    crate::i18n::set_current(crate::i18n::Lang::from_code("de").unwrap());
    a.session.apply(MailEvent::SendFailed { account: id, id: 7, error: format!("sign-in failed: {GOOGLE_APP_PASSWORD_NEEDED}") });
    drawn_text(&ctx, &mut a, size);
    let texts = drawn_strings(&ctx, &mut a, size);
    let not_sent = crate::i18n::tfmt("Not sent: {error}", &[("error", &german)]);
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(texts.contains(&not_sent), "{not_sent}: {texts:?}");
}

/// Issue #260: a portable copy's password prompt has a box to keep the password on this
/// computer, off at first. Ticked, Sign in asks for it kept, and the prompt for that account
/// starts ticked after; unticked, it isn't kept. An installed copy keeps every password in the
/// keychain: its prompt has no box, and asks nothing of the kind.
#[test]
fn a_portable_copy_s_prompt_asks_whether_to_keep_the_password_here() {
    let (mut a, _) = app("remember-box");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    a.session.portable = true;
    let id = a.session.add_account(mailcraft_engine::model::AccountConfig::guess("zoe@studio.example"), None).unwrap();
    a.session.apply(MailEvent::Status { account: id.clone(), status: SyncStatus::NeedsPassword { error: String::new() } });
    let boxes = |ctx: &egui::Context, a: &mut MailApp| {
        named(ctx, a, size)
            .into_iter()
            .filter(|n| n.role == egui::accesskit::Role::CheckBox && n.label.as_deref() == Some("Remember on this computer"))
            .count()
    };
    let remember = |a: &MailApp| match &a.ui.dialog {
        Some(Dialog::Password { remember, .. }) => Some(*remember),
        _ => None,
    };
    // The prompt's own Sign in (the bar over the panes has one too, higher up), once it's typed.
    let sign_in = |ctx: &egui::Context, a: &mut MailApp| {
        if let Some(Dialog::Password { password, .. }) = &mut a.ui.dialog {
            *password = "pw".into();
        }
        let at = named(ctx, a, size)
            .into_iter()
            .filter(|n| n.label.as_deref() == Some("Sign in") && !n.disabled)
            .filter_map(|n| n.centre())
            .max_by(|x, y| x.y.total_cmp(&y.y));
        click(ctx, a, at.expect("the prompt's Sign in"));
        frame(ctx, a, vec![]);
    };
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(remember(&a), Some(false), "asked, the box off");
    assert_eq!(boxes(&ctx, &mut a), 1, "a box to keep it here");
    click_named(&ctx, &mut a, "Remember on this computer");
    assert_eq!(remember(&a), Some(true));
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(texts.iter().any(|t| t.starts_with("Kept in this computer's system keychain")), "what that means: {texts:?}");
    sign_in(&ctx, &mut a);
    assert!(a.ui.dialog.is_none());
    assert!(a.session.remembered.contains(&id), "kept on this computer");

    // Turned down by the server and asked again: ticked, as it's kept. Unticked: not kept.
    a.session.apply(MailEvent::Status { account: id.clone(), status: SyncStatus::NeedsPassword { error: "refused".into() } });
    a.sign_in_again(&id);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(remember(&a), Some(true), "it was kept");
    click_named(&ctx, &mut a, "Remember on this computer");
    assert_eq!(remember(&a), Some(false));
    sign_in(&ctx, &mut a);
    assert!(!a.session.remembered.contains(&id), "held in memory only");

    // Installed: no box, and the password goes as it always did.
    a.session.portable = false;
    a.sign_in_again(&id);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(remember(&a).is_some(), "asked");
    assert_eq!(boxes(&ctx, &mut a), 0, "nothing to choose");
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(!texts.iter().any(|t| t.contains("Remember on this computer")), "{texts:?}");
    sign_in(&ctx, &mut a);
    assert!(a.ui.dialog.is_none() && a.session.remembered.is_empty());
}

/// Issue #58: File › Options gives each account with a server a time of its own to look for mail.
#[test]
fn options_gives_each_account_its_time_to_look_for_mail() {
    let (mut a, _) = app("check-every");
    let ctx = egui::Context::default();
    a.act(crate::Action::Submit("account.add", json!({"email": "zoe@example.org", "password": "pw", "imapHost": "mail.example.org"})));
    let id = a.session.accounts.iter().find(|x| x.config.email == "zoe@example.org").map(|x| x.config.id.clone()).unwrap();
    a.act(crate::Action::Backstage(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Mail);
    let tall = egui::vec2(1280.0, 3000.0);
    drawn_text(&ctx, &mut a, tall);
    let texts = drawn_strings(&ctx, &mut a, tall);
    assert!(has(&texts, "Checking for new mail") && has(&texts, "zoe@example.org") && has(&texts, "Automatically"), "{texts:?}");
    a.act(crate::Action::Run("account.checkEvery", json!({"account": id, "minutes": 30})));
    drawn_text(&ctx, &mut a, tall);
    let texts = drawn_strings(&ctx, &mut a, tall);
    assert!(has(&texts, "Every 30 minutes"), "{texts:?}");
}

/// File › Info for a mailbox kept on this computer that isn't the sample: its automatic replies
/// aren't available, and it isn't called the sample mailbox.
#[test]
fn a_local_mailbox_isnt_called_the_sample() {
    let (mut a, _) = app("local-no-server");
    let ctx = egui::Context::default();
    a.act(crate::Action::Submit("account.add", json!({"email": "me@home.example", "local": true})));
    let id = a.session.accounts.iter().find(|x| x.config.email == "me@home.example").map(|x| x.config.id.clone()).unwrap();
    a.act(crate::Action::Backstage(crate::backstage::Page::Info));
    if let Some(page) = a.ui.backstage.as_mut() {
        page.account = Some(id);
    }
    let tall = egui::vec2(1280.0, 3000.0);
    drawn_text(&ctx, &mut a, tall);
    let texts = drawn_strings(&ctx, &mut a, tall);
    assert!(texts.iter().any(|t| t == "Not available: this mailbox has no server."), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("sample mailbox")), "{texts:?}");
}

/// What working out the Activity and drawing its bar over the panes cost a frame with 100,000
/// messages in the list, then with a dozen accounts more waiting for their password; and a
/// fingerprint of what's drawn (the same before and after a change that only makes it faster).
/// Run in release under the machine's lock:
/// `cargo test --release -p mailcraft-ui-egui --lib measure_activity -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_activity() {
    use std::hash::{Hash, Hasher};
    let (mut a, _) = app("measure-activity");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let first = a.session.list.first().map(|m| (**m).clone()).unwrap();
    a.session.list = (0..100_000u32)
        .map(|n| {
            let mut m = first.clone();
            m.key.uid = n + 1;
            m.flags.seen = n % 3 != 0;
            std::sync::Arc::new(m)
        })
        .collect();
    a.session.revision = a.session.revision.wrapping_add(1);
    let bar = |a: &mut MailApp| {
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 40.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            a.note_activity(ui.ctx());
            a.info_bar(ui);
        });
        out.textures_delta.clear();
        texts_in(&out.shapes)
    };
    for case in ["100,000 messages listed", "and 12 accounts more"] {
        if case == "and 12 accounts more" {
            for n in 0..12 {
                let c = mailcraft_engine::model::AccountConfig::guess(&format!("more{n}@studio.example"));
                let id = a.session.add_account(c, None).unwrap();
                a.session.apply(MailEvent::Status { account: id, status: SyncStatus::NeedsPassword { error: String::new() } });
            }
        }
        let drawn = bar(&mut a);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for d in &drawn {
            (&d.text, d.rect.min.x.to_bits(), d.rect.min.y.to_bits()).hash(&mut h);
        }
        let t = std::time::Instant::now();
        for _ in 0..200 {
            let _ = bar(&mut a);
        }
        let each = t.elapsed().as_secs_f64() * 1000.0 / 200.0;
        println!("MEASURE activity, {case}: {each:.3} ms a frame; drawn {} texts, {:016x}", drawn.len(), h.finish());
    }
}

/// Saved settings with one a later (or earlier) version wrote otherwise: that one starts as it does
/// for everyone, the others are kept; and settings that aren't settings at all change nothing.
#[test]
fn saved_settings_keep_what_can_be_read() {
    let (mut a, _) = app("kept-settings");
    let mut saved = a.saved_state();
    saved["prefs"]["conversations"] = json!(true);
    saved["prefs"]["keepMessages"] = json!(250);
    saved["prefs"]["readingPane"] = json!(42);
    saved["prefs"]["compact"] = json!("very");
    a.restore_state(&saved);
    let p = &a.session.prefs;
    assert!(p.conversations, "kept");
    assert_eq!(p.keep_messages, 250, "kept");
    let d = mailcraft_engine::Prefs::default();
    assert_eq!((p.reading_pane, p.compact), (d.reading_pane, d.compact), "as they start");
    let before = a.session.prefs.clone();
    a.restore_state(&json!({"prefs": "not settings"}));
    assert_eq!(a.session.prefs, before);
}

/// Issue #105: a mail server elsewhere showing a certificate no authority vouches for is asked
/// about with what the certificate says of itself; trusting it keeps it with the account, and
/// Account settings lists it with Stop trusting, next to Trust a certificate file….
#[test]
fn a_server_elsewhere_s_certificate_is_asked_about_and_listed() {
    use mailcraft_engine::model::{FailureKind, UntrustedCertificate};
    let (mut a, _) = app("trust-elsewhere");
    let ctx = egui::Context::default();
    // Tall enough for Account settings whole, its certificates at its end.
    let size = egui::vec2(1280.0, 1000.0);
    a.act(crate::Action::Submit("account.add", json!({"email": "zoe@corp.test", "password": "pw", "imapHost": "mail.corp.test"})));
    let id = a.session.accounts.iter().find(|x| x.config.email == "zoe@corp.test").map(|x| x.config.id.clone()).unwrap();
    let print = "0a1b2c3d".repeat(8);
    let shown = UntrustedCertificate {
        host: "mail.corp.test".into(),
        fingerprint: print.clone(),
        remote: true,
        subject: "mail.corp.test".into(),
        issuer: "Corp Internal CA".into(),
        names: vec!["mail.corp.test".into()],
        not_before: 1_700_000_000,
        not_after: 1_900_000_000,
        other_names: false,
    };
    let status = SyncStatus::Error { error: shown.refusal(), kind: FailureKind::UntrustedCertificate(Box::new(shown)) };
    a.session.apply(MailEvent::Status { account: id.clone(), status });
    a.ui.dialog = None;
    a.announce(&ctx);
    assert!(matches!(&a.ui.dialog, Some(Dialog::TrustCertificate { shown, .. }) if shown.remote), "asked at once");
    // A dialog fades in over a few frames.
    let settled = |a: &mut crate::MailApp| {
        for _ in 0..3 {
            frame(&ctx, a, vec![]);
        }
        drawn_strings(&ctx, a, size)
    };
    let texts = settled(&mut a);
    for said in
        ["Trust this mail server's certificate?", "Corp Internal CA", "mail.corp.test", "Issued by", "0A1B 2C3D 0A1B 2C3D 0A1B 2C3D 0A1B 2C3D"]
    {
        assert!(texts.iter().any(|t| t.contains(said)), "{said}: {texts:?}");
    }
    assert!(!texts.iter().any(|t| t.contains("is on this computer")), "{texts:?}");
    // Trusted: kept, and listed in Server settings as one trusted when asked.
    a.act(crate::Action::Run("account.trustCertificate", json!({"account": id, "fingerprint": print})));
    let config = a.session.account(&id).map(|x| x.config.clone()).unwrap();
    assert_eq!(config.trusted_certificates, std::slice::from_ref(&print));
    a.ui.dialog = Some(Dialog::edit_account(&config));
    let texts = settled(&mut a);
    for said in ["Certificates", "Trusted when asked", "0A1B 2C3D 0A1B 2C3D …", "Stop trusting", "Trust a certificate file…"] {
        assert!(texts.iter().any(|t| t == said), "{said}: {texts:?}");
    }
    // Stop trusting forgets it.
    a.act(crate::Action::Run("account.forgetCertificate", json!({"account": id, "fingerprint": print})));
    assert!(a.session.account(&id).is_some_and(|x| x.config.trusted_certificates.is_empty()));
    let texts = settled(&mut a);
    assert!(has(&texts, "Trust a certificate file…"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Trusted when asked"), "{texts:?}");
}

/// The status says something only when there's something to say: with all well, no bar (one
/// along the bottom said "Items: 7  Unread: 2" and the accounts' state all the time); an account
/// that needs its password, said over the panes, under the ribbon.
#[test]
fn the_status_shows_only_problems_and_work() {
    let (mut a, _) = app("status-quiet");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..3 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    let quiet = drawn_strings(&ctx, &mut a, size);
    assert!(!quiet.iter().any(|t| t.starts_with("Items: ") || t.starts_with("Unread: ")), "no counts: {quiet:?}");
    let status = ["All folders are up to date", "Offline", "Sample mailbox (offline)", "Updating…", "Connecting…"];
    assert!(!quiet.iter().any(|t| status.contains(&t.as_str())), "nothing to say: {quiet:?}");
    let c = mailcraft_engine::model::AccountConfig::guess("zoe@studio.example");
    let id = a.session.add_account(c, None).unwrap();
    a.session.apply(MailEvent::Status { account: id, status: SyncStatus::NeedsPassword { error: String::new() } });
    let mut said = Vec::new();
    for _ in 0..3 {
        said = drawn_text(&ctx, &mut a, size);
    }
    let ribbon = a.ui.ribbon_rect.expect("the ribbon").bottom();
    let password = said.iter().find(|d| d.text.contains("Password needed")).expect("said");
    assert!(password.rect.top() > ribbon && password.rect.top() < ribbon + 40.0, "under the ribbon: {:?}", password.rect);
}

/// Audit D20: automatic replies' days are picked from a month or typed in the user's own order,
/// as an event's are (they were typed as YYYY-MM-DD).
#[test]
fn automatic_replies_days_are_picked() {
    let (mut a, _) = app("vacation-days");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut d = Dialog::vacation("sample", &Default::default(), false, &Clock::new(NOW, 0));
    if let Dialog::Vacation(f) = &mut d {
        f.enabled = true;
        f.dated = true;
        f.from = "2026-12-21".into();
    }
    a.ui.dialog = Some(d);
    let size = egui::vec2(1280.0, 900.0);
    for _ in 0..3 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    let picks = named(&ctx, &mut a, size).into_iter().filter(|n| n.label.as_deref() == Some("Pick a date")).count();
    assert_eq!(picks, 2, "From and Until each picked from a month");
}

/// A sign-in asking for the address its page ends on waits while a dialog is open, so what's
/// being filled in there stays; each account waiting is then asked in turn, and a newer page for
/// an account takes the place of the prompt that asked for the one before it.
#[test]
fn a_sign_in_prompt_waits_for_the_open_dialog() {
    let (mut a, _) = app("paste-sign-in-waits");
    let other = a.session.run("account.add", &json!({"email": "zoe@pop.example", "password": "pw", "pop": true})).unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    let asked = |a: &MailApp| match &a.ui.dialog {
        Some(Dialog::PasteSignIn { account, url, .. }) => Some((account.clone(), url.clone())),
        _ => None,
    };
    a.ui.dialog = Some(Dialog::Signature(Box::new(crate::dialogs::SignatureForm::new(&a.session, "sample", false))));
    a.session.apply(MailEvent::PasteSignIn { account: "sample".into(), url: "https://login.example/a".into() });
    a.session.apply(MailEvent::PasteSignIn { account: other.clone(), url: "https://login.example/b".into() });
    a.pump();
    assert!(matches!(a.ui.dialog, Some(Dialog::Signature(_))), "the signature being edited stays open");
    a.ui.dialog = None;
    a.pump();
    assert_eq!(asked(&a), Some(("sample".into(), "https://login.example/a".into())));
    a.session.apply(MailEvent::PasteSignIn { account: "sample".into(), url: "https://login.example/again".into() });
    a.pump();
    assert_eq!(asked(&a), Some((other.clone(), "https://login.example/b".into())), "the stale prompt goes, the next account is asked");
    a.ui.dialog = None;
    a.pump();
    assert_eq!(asked(&a), Some(("sample".into(), "https://login.example/again".into())));
    assert!(a.session.paste_sign_in.is_empty());
}

/// Found in review: a prompt for the address whose sign-in ended (not finished in time while
/// another dialog was open, its account removed…) stayed, or opened later, for a page nothing
/// would finish. Its end closes it, or drops it unopened; another account's still waits.
#[test]
fn a_sign_in_prompt_goes_with_its_sign_in() {
    let (mut a, _) = app("paste-sign-in-ended");
    let other = a.session.run("account.add", &json!({"email": "zoe@pop.example", "password": "pw", "pop": true})).unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    a.session.apply(MailEvent::PasteSignIn { account: "sample".into(), url: "https://login.example/a".into() });
    a.pump();
    assert!(matches!(&a.ui.dialog, Some(Dialog::PasteSignIn { account, .. }) if account == "sample"));
    a.session.apply(MailEvent::SignInEnded { account: "sample".into() });
    a.pump();
    assert!(a.ui.dialog.is_none(), "the open prompt closed");
    a.ui.dialog = Some(Dialog::Signature(Box::new(crate::dialogs::SignatureForm::new(&a.session, "sample", false))));
    a.session.apply(MailEvent::PasteSignIn { account: "sample".into(), url: "https://login.example/b".into() });
    a.session.apply(MailEvent::PasteSignIn { account: other.clone(), url: "https://login.example/c".into() });
    a.session.apply(MailEvent::SignInEnded { account: "sample".into() });
    a.pump();
    assert!(matches!(a.ui.dialog, Some(Dialog::Signature(_))));
    a.ui.dialog = None;
    a.pump();
    assert!(matches!(&a.ui.dialog, Some(Dialog::PasteSignIn { account, .. }) if *account == other), "only the live one asks");
    assert!(a.session.paste_sign_in.is_empty());
}
