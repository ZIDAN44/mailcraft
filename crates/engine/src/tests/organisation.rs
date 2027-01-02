//! Issue #245: an organisation's profile in the session. Its defaults go in once and stay as the
//! person leaves them, its locks hold through anything, a command that would change a locked
//! setting is refused, and its rules for accounts hold whichever way an account comes. Without a
//! profile, nothing changes.

use mailcraft_model::{Job, Security};

use super::*;
use crate::policy::Organisation;

fn org(v: Value) -> Organisation {
    Organisation::from_sources(vec![("test".into(), v, true)])
}

#[test]
fn defaults_go_in_once_and_locks_hold() {
    let mut s = sample_session("org-settings");
    let profile = json!({
        "settings": {"compact": true, "plainTopBar": {"value": true, "locked": true},
                     "noSuchSetting": 1, "lastOpen": {"value": null, "locked": true}, "undoSendSecs": "soon"}
    });
    s.set_organisation(org(profile.clone()));
    assert!(s.prefs.compact && s.prefs.plain_top_bar);
    let notes = s.org.notes.join("\n");
    for bit in ["noSuchSetting", "lastOpen", "undoSendSecs"] {
        assert!(notes.contains(bit), "{bit}: {notes}");
    }
    // A default is the person's to change, and stays changed when MailCraft starts again.
    s.run("view.compact", &json!({"on": false})).unwrap();
    s.set_organisation(org(profile.clone()));
    assert!(!s.prefs.compact);
    // A new default from the organisation is put in once more.
    let mut changed = profile.clone();
    changed["settings"]["compact"] = json!({"value": false});
    s.set_organisation(org(changed));
    s.run("view.compact", &json!({"on": true})).unwrap();
    assert!(s.prefs.compact);
    // A locked setting's command is refused, said; changed any other way, it's put back.
    let refused = s.run("view.plainTopBar", &json!({"on": false})).unwrap_err().to_string();
    assert!(refused.contains("Set by your organisation"), "{refused}");
    assert_eq!(s.command_locked("view.plainTopBar"), Some("Set by your organisation"));
    assert_eq!(s.command_locked("view.compact"), None);
    s.prefs.plain_top_bar = false;
    s.run("view.compact", &json!({})).unwrap();
    assert!(s.prefs.plain_top_bar, "held after the next command");
}

#[test]
fn no_profile_changes_nothing() {
    let mut s = sample_session("org-none");
    let before = s.prefs.clone();
    s.set_organisation(Organisation::default());
    assert_eq!(s.prefs, before);
    assert!(s.org.held.is_empty() && s.command_locked("view.plainTopBar").is_none());
    s.run("account.add", &json!({"email": "riley@anywhere.example", "password": "pw", "imapSecurity": "none", "smtpSecurity": "none"})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { .. }]), "jobs leave as they are");
    s.run("account.discover", &json!({"email": "zoe@else.example"})).unwrap();
    let jobs = s.take_jobs();
    let [Job::Discover { rules, .. }] = jobs.as_slice() else { panic!("{jobs:?}") };
    assert_eq!(*rules, mailcraft_model::DiscoverRules::default());
}

#[test]
fn the_organisations_servers_and_domains() {
    let mut s = sample_session("org-accounts");
    s.set_organisation(org(json!({
        "accounts": {
            "onlyOrganisationDomains": true,
            "servers": {"contoso.example": {"imap": "mail.contoso.example:993:tls", "smtp": "mail.contoso.example:587:starttls",
                                            "caldav": "https://dav.contoso.example/cal/"}},
            "lookups": {"thunderbird": false},
            "autoconfig": "https://config.contoso.example/mail.xml"
        }
    })));
    // Found at once, from the profile: nothing asked of the network.
    let found = s.run("account.discover", &json!({"email": "Riley@Contoso.example"})).unwrap();
    assert_eq!((found["found"].as_bool(), found["source"].as_str()), (Some(true), Some("your organisation")));
    assert_eq!(found["smtp"]["port"], 587);
    assert!(s.take_jobs().is_empty());
    // An address only its servers name: an address and a password.
    let id = s.run("account.add", &json!({"email": "riley@contoso.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let c = &s.account(&id).unwrap().config;
    assert_eq!((c.imap.host.as_str(), c.smtp.port, c.smtp.security), ("mail.contoso.example", 587, Security::StartTls));
    assert_eq!(c.dav.as_ref().map(|d| d.caldav.as_str()), Some("https://dav.contoso.example/cal/"));
    // Servers given by hand win.
    let id2 =
        s.run("account.add", &json!({"email": "ops@contoso.example", "password": "pw", "imapHost": "other.contoso.example"})).unwrap()["account"]
            .as_str()
            .unwrap()
            .to_string();
    assert_eq!(s.account(&id2).unwrap().config.imap.host, "other.contoso.example");
    // Another domain's account isn't allowed; its look-up goes the ways allowed.
    let refused = s.run("account.add", &json!({"email": "me@gmail.example", "password": "pw"})).unwrap_err().to_string();
    assert!(refused.contains("contoso.example"), "{refused}");
    // Nor can one of its accounts be moved to another domain.
    let moved = s.run("account.update", &json!({"account": id, "email": "riley@gmail.example"})).unwrap_err().to_string();
    assert!(moved.contains("contoso.example"), "{moved}");
    assert_eq!(s.account(&id).unwrap().config.email, "riley@contoso.example");
    s.take_jobs();
    s.run("account.discover", &json!({"email": "zoe@else.example"})).unwrap();
    let jobs = s.take_jobs();
    let [Job::Discover { rules, .. }] = jobs.as_slice() else { panic!("{jobs:?}") };
    assert!(!rules.thunderbird && rules.domain && rules.autoconfig.as_deref() == Some("https://config.contoso.example/mail.xml"));
}

#[test]
fn encrypted_connections_only_and_no_certificate_exceptions() {
    let mut s = sample_session("org-security");
    // Added before the organisation's profile: its server takes passwords in the clear.
    let id = s
        .run("account.add", &json!({"email": "riley@lab.example", "password": "pw", "imapSecurity": "none", "smtpSecurity": "starttls"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    s.take_jobs();
    s.run("account.trustCertificate", &json!({"account": id, "fingerprint": "ab".repeat(32)})).unwrap();
    s.take_jobs();
    let mut config = s.account(&id).unwrap().config.clone();
    config.trusted_dav_certificates =
        vec![mailcraft_model::TrustedDavCertificate { host: "calendar.lab.example".into(), fingerprint: "ab".repeat(32) }];
    s.update_account(config.clone(), None).unwrap();
    s.take_jobs();
    s.set_organisation(org(json!({"requireEncryption": true, "certificateExceptions": false})));
    // Now: held back, its status saying why; no change to it that keeps it unencrypted.
    s.push_job(Job::Start { account: config.clone(), password: None });
    assert!(s.take_jobs().is_empty());
    let status = format!("{:?}", s.account(&id).unwrap().status);
    assert!(status.contains("encrypted"), "{status}");
    assert!(s.run("account.update", &json!({"account": id, "imapPort": 144})).is_err());
    assert!(s.run("account.add", &json!({"email": "zoe@lab.example", "password": "pw", "imapSecurity": "none"})).is_err());
    assert!(
        s.run("account.add", &json!({"email": "ews@lab.example", "password": "pw", "ews": "http://exchange.lab.example/EWS/Exchange.asmx"})).is_err()
    );
    // Encrypted again, it starts, without the certificate trusted by hand.
    s.run("account.update", &json!({"account": id, "imapSecurity": "tls", "imapPort": 993})).unwrap();
    let jobs = s.take_jobs();
    let [Job::Start { account, .. }] = jobs.as_slice() else { panic!("{jobs:?}") };
    assert!(
        account.trusted_certificates.is_empty()
            && account.trusted_dav_certificates.is_empty()
            && !s.account(&id).unwrap().config.trusted_certificates.is_empty()
            && s.account(&id).unwrap().config.trusted_dav_certificates == config.trusted_dav_certificates,
        "saved mail and DAV exceptions are excluded from outgoing jobs"
    );
    let refused = s.run("account.trustCertificate", &json!({"account": id, "fingerprint": "cd".repeat(32)})).unwrap_err().to_string();
    assert!(refused.contains("certificate"), "{refused}");
    // A calendar server in the clear is refused, the account left as it was.
    s.take_jobs();
    if let Some(a) = s.accounts.iter_mut().find(|a| a.config.id == id) {
        a.status = mailcraft_model::SyncStatus::default();
    }
    let dav = json!({"account": id, "caldav": "http://dav.lab.example/", "username": "riley", "password": "pw"});
    assert!(s.run("account.dav", &dav).is_err());
    assert!(s.take_jobs().is_empty());
    assert_eq!(s.account(&id).unwrap().status, mailcraft_model::SyncStatus::default());
    assert!(s.run("calendar.subscribe", &json!({"url": "http://lab.example/holidays.ics"})).is_err());
    assert!(s.run("feed.add", &json!({"url": "http://lab.example/feed.xml"})).is_err());
}

#[test]
fn pictures_locked_off_load_for_no_sender() {
    let mut s = sample_session("org-pictures");
    let key = "sample:1:4:INBOX";
    s.prefs.trusted_senders.insert("ana@soundlab.example".into());
    s.prefs.safe_senders.insert("ana@soundlab.example".into());
    s.run("list.open", &json!({"key": key})).unwrap();
    assert!(s.pictures_allowed(), "a trusted sender's load by themselves");
    s.set_organisation(org(json!({"settings": {"autoPictures": {"value": false, "locked": true}}})));
    s.run("list.open", &json!({"key": key})).unwrap();
    assert!(!s.pictures_allowed(), "no sender's, trusted or safe");
    // Asked for this message, they load; never for the sender from then on.
    s.run("message.showPictures", &json!({"always": true})).unwrap();
    assert!(s.pictures_allowed());
    s.prefs.trusted_senders.clear();
    s.run("message.showPictures", &json!({"always": true})).unwrap();
    assert!(s.prefs.trusted_senders.is_empty());
    assert!(s.run("view.trustSender", &json!({"address": "zoe@studio.example"})).is_err());
    assert!(s.run("view.webPictures", &json!({"load": "always"})).is_err(), "issue #276: nor every message's");
}

/// Issue #276: an organisation that locks every message's pictures off leaves the choice
/// between asking and loading those that don't look suspicious.
#[test]
fn every_messages_pictures_locked_off_leaves_the_rest() {
    let mut s = sample_session("org-all-pictures");
    s.set_organisation(org(json!({"settings": {"allPictures": {"value": false, "locked": true}}})));
    s.run("view.webPictures", &json!({"load": "safe"})).unwrap();
    assert!(s.prefs.auto_pictures && !s.prefs.all_pictures);
    s.run("view.webPictures", &json!({"load": "always"})).unwrap();
    s.run("view.compact", &json!({})).unwrap();
    assert!(s.prefs.auto_pictures && !s.prefs.all_pictures, "held: unless suspicious");
    s.run("view.webPictures", &json!({"load": "ask"})).unwrap();
    assert!(!s.prefs.auto_pictures);
}

#[test]
fn the_organisations_signature_and_disclaimer() {
    let add = json!({"email": "riley@studio.example", "password": "pw", "name": "Riley Moreno", "imapHost": "mail.studio.example", "smtpHost": "mail.studio.example"});
    let (mut s, id) = server_account("org-signature", add, &[("INBOX", FolderRole::Inbox), ("Sent", FolderRole::Sent)]);
    s.take_jobs();
    s.set_organisation(org(json!({"profiles": [{"domains": ["studio.example"],
        "signature": {"name": "Studio", "text": "{name}\n{title}\nPhone: {phone}", "html": "<p><b>{name}</b> · {title}</p>", "locked": true},
        "disclaimer": {"text": "This message is confidential."}}]})));
    let c = s.account(&id).unwrap().config.clone();
    // Filled from what's known: the account's name; lines whose details are missing go.
    assert_eq!(c.signature_named("Studio").map(|g| g.text.as_str()), Some("Riley Moreno"));
    assert_eq!((c.signature_new.as_deref(), c.signature_reply.as_deref()), (Some("Studio"), Some("Studio")));
    // The person's details fill the rest.
    s.run("account.details", &json!({"account": id, "title": "Editor", "phone": "+44 20 7946 0000", "office": 3})).unwrap_err();
    s.run("account.details", &json!({"account": id, "title": "Editor", "phone": "+44 20 7946 0000"})).unwrap();
    let c = s.account(&id).unwrap().config.clone();
    let sig = c.signature_named("Studio").unwrap();
    assert_eq!(sig.text, "Riley Moreno\nEditor\nPhone: +44 20 7946 0000");
    assert!(sig.code.contains("<b>Riley Moreno</b>") && sig.code.contains("Editor"), "{}", sig.code);
    // Locked: as the organisation wrote it.
    for (cmd, params) in [
        ("account.setSignature", json!({"account": id, "name": "Studio", "signature": "mine"})),
        ("account.removeSignature", json!({"account": id, "name": "Studio"})),
        ("account.signatureDefaults", json!({"account": id, "new": null})),
    ] {
        let why = s.run(cmd, &params).unwrap_err().to_string();
        assert!(why.contains("Set by your organisation"), "{cmd}: {why}");
    }
    s.run("account.setSignature", &json!({"account": id, "name": "Mine", "signature": "R."})).unwrap();
    // A new message has it, and what's sent has the disclaimer under it.
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ana@soundlab.example", "subject": "Mix notes"})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    let jobs = s.take_jobs();
    let Some(Job::Send { raw, .. }) = jobs.iter().find(|j| matches!(j, Job::Send { .. })) else { panic!("{jobs:?}") };
    let sent = String::from_utf8_lossy(raw);
    assert!(sent.contains("Editor") && sent.contains("This message is confidential."), "{sent}");
}

#[test]
fn an_unlocked_signature_is_the_persons_once_put_in() {
    let add =
        json!({"email": "zoe@studio.example", "password": "pw", "name": "Zoe", "imapHost": "mail.studio.example", "smtpHost": "mail.studio.example"});
    let (mut s, id) = server_account("org-signature-free", add, &[("INBOX", FolderRole::Inbox)]);
    let profile = json!({"signature": {"name": "Studio", "text": "{name}, Studio"}});
    s.set_organisation(org(profile.clone()));
    s.run("account.signatureDefaults", &json!({"account": id, "new": null})).unwrap();
    s.run("account.removeSignature", &json!({"account": id, "name": "Studio"})).unwrap();
    // MailCraft starting again: as the person left it.
    s.set_organisation(org(profile));
    let c = s.account(&id).unwrap().config.clone();
    assert!(c.signature_named("Studio").is_none() && c.signature_new.is_none());
    // The organisation's new one is put in once more.
    s.set_organisation(org(json!({"signature": {"name": "Studio", "text": "{name}, Studio Ltd"}})));
    assert_eq!(s.account(&id).unwrap().config.signature_named("Studio").map(|g| g.text.as_str()), Some("Zoe, Studio Ltd"));
}

/// How many lines of a message's text are the disclaimer.
fn disclaimers(raw: &[u8], disclaimer: &str) -> usize {
    mailcraft_mime::parse(raw).map(|p| p.text.lines().filter(|l| l.trim() == disclaimer).count()).unwrap_or(0)
}

#[test]
fn the_disclaimer_goes_once_under_everything_sent() {
    const DISCLAIMER: &str = "Confidential to Studio Example.";
    let add =
        json!({"email": "ana@studio.example", "password": "pw", "name": "Ana", "imapHost": "mail.studio.example", "smtpHost": "mail.studio.example"});
    let (mut s, id) = server_account("org-disclaimer", add, &[("INBOX", FolderRole::Inbox), ("Sent", FolderRole::Sent)]);
    s.set_organisation(org(json!({"disclaimer": {"text": DISCLAIMER}})));
    s.take_jobs();
    let send = |s: &mut Session| {
        s.take_jobs().into_iter().find_map(|j| match j {
            Job::Send { id, raw, from, recipients, .. } => Some((id, raw, from, recipients)),
            _ => None,
        })
    };
    // Under a message whose quote has it already: theirs quoted, and ours.
    s.run("mail.new", &json!({})).unwrap();
    s.run(
        "compose.update",
        &json!({"to": "ann@soundlab.example", "subject": "Plans", "body": "See you\n\n> Earlier\n> Confidential to Studio Example."}),
    )
    .unwrap();
    // Printed before it goes, it has it too (issue #323; found in review).
    let printed = crate::tests::writing::files::pdf_text(&s.compose_pdf().unwrap());
    assert_eq!(printed.matches(DISCLAIMER).count(), 2, "{printed}");
    s.run("compose.send", &json!({})).unwrap();
    let (send_id, raw, from, recipients) = send(&mut s).unwrap();
    assert_eq!(disclaimers(&raw, DISCLAIMER), 1, "{}", String::from_utf8_lossy(&raw));
    // Held in the Outbox, opened again and sent: once.
    let store = s.store.clone().unwrap();
    let item = mailcraft_store::OutboxItem { id: send_id, from, recipients, queued: NOW, error: Some("offline".into()), ..Default::default() };
    store.outbox_add(&id, &item, &raw).unwrap();
    s.apply(Event::Queued { account: id.clone(), id: send_id, error: "offline".into(), kind: Default::default() });
    s.run("folder.outbox", &json!({})).unwrap();
    let key = s.list[0].key.clone();
    s.run("outbox.edit", &json!({"key": key.to_id()})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().body, "See you\n\n> Earlier\n> Confidential to Studio Example.", "as it was written");
    s.run("compose.send", &json!({})).unwrap();
    let (_, again, ..) = send(&mut s).unwrap();
    assert_eq!(disclaimers(&again, DISCLAIMER), 1, "{}", String::from_utf8_lossy(&again));
    // A meeting's invitation has it too.
    s.run("event.create", &json!({"account": id, "summary": "Planning", "start": "2026-11-10T10:00", "attendees": "Ann <ann@soundlab.example>"}))
        .unwrap();
    let (_, invite, ..) = send(&mut s).expect("the invitation");
    assert_eq!(disclaimers(&invite, DISCLAIMER), 1, "{}", String::from_utf8_lossy(&invite));
}

#[test]
fn an_unlocked_signature_follows_the_details_until_changed() {
    let add =
        json!({"email": "ana@studio.example", "password": "pw", "name": "Ana", "imapHost": "mail.studio.example", "smtpHost": "mail.studio.example"});
    let (mut s, id) = server_account("org-signature-details", add, &[("INBOX", FolderRole::Inbox)]);
    let profile = json!({"signature": {"name": "Studio", "text": "{name}\n{title}"}});
    s.set_organisation(org(profile.clone()));
    let text = |s: &Session| s.account(&id).and_then(|a| a.config.signature_named("Studio")).map(|g| g.text.clone());
    assert_eq!(text(&s).as_deref(), Some("Ana"));
    // Still as it was filled in: their new details fill it again.
    s.run("account.details", &json!({"account": id, "title": "Producer"})).unwrap();
    assert_eq!(text(&s).as_deref(), Some("Ana\nProducer"));
    // Changed by them: theirs, whatever their details or name become, MailCraft starting again too.
    s.run("account.setSignature", &json!({"account": id, "name": "Studio", "signature": "Ana, Studio sound"})).unwrap();
    s.run("account.details", &json!({"account": id, "title": "Head of Sound"})).unwrap();
    s.run("account.update", &json!({"account": id, "name": "Ana Silva"})).unwrap();
    s.set_organisation(org(profile));
    assert_eq!(text(&s).as_deref(), Some("Ana, Studio sound"));
}

/// The profile `docs/organisations.md` shows is taken whole: nothing of it left out.
#[test]
fn the_documented_profile_is_taken_whole() {
    // As checked out: with Windows line endings too.
    let doc = include_str!("../../../../docs/organisations.md").replace("\r\n", "\n");
    let json = doc.split("```json\n").nth(1).and_then(|r| r.split("\n```").next()).expect("the docs' example");
    let v: Value = serde_json::from_str(json).expect("the docs' example is JSON");
    let mut s = sample_session("org-docs");
    s.set_organisation(org(v));
    assert!(s.organisation.ignored.is_empty() && s.org.notes.is_empty(), "{:?} {:?}", s.organisation.ignored, s.org.notes);
    assert!(s.org.require_encryption && s.org.no_certificate_exceptions && s.setting_locked("plainTopBar"));
    assert_eq!(s.organisation.profiles.len(), 1);
}

/// The directory (Exchange) fills the details an organisation's signature names (issue #245),
/// asked once the account is online: as it's added, and as MailCraft starts, it isn't yet, and
/// a directory asked then only answers that it's offline (found on a real grommunio).
#[test]
fn the_directory_fills_the_details_once_online() {
    let add = json!({"email": "ana@studio.example", "password": "pw", "name": "Ana", "ews": "https://mail.studio.example/EWS/Exchange.asmx"});
    let (mut s, id) = server_account("org-directory-details", add, &[("INBOX", FolderRole::Inbox)]);
    s.take_jobs();
    s.set_organisation(org(json!({"signature": {"name": "Studio", "text": "{name}\n{title}, {department}"}})));
    let asked = |s: &mut Session| s.take_jobs().into_iter().filter(|j| matches!(j, Job::SearchDirectory { .. })).count();
    assert_eq!(asked(&mut s), 0, "not asked offline");
    let online = |s: &mut Session| s.apply(Event::Status { account: id.clone(), status: mailcraft_model::SyncStatus::Online { at: NOW } });
    online(&mut s);
    assert_eq!(asked(&mut s), 1, "asked once online");
    // A failure is asked again as it comes online next; an answer isn't.
    s.apply(Event::Directory {
        account: id.clone(),
        query: "ana@studio.example".into(),
        people: vec![],
        error: Some("refused".into()),
        consent: false,
    });
    online(&mut s);
    assert_eq!(asked(&mut s), 1, "asked again after a failure");
    let ana = mailcraft_model::DirectoryPerson {
        name: "Ana Silva".into(),
        email: "Ana@studio.example".into(),
        title: "Sound editor".into(),
        department: "Post production".into(),
        ..Default::default()
    };
    s.apply(Event::Directory { account: id.clone(), query: "ana@studio.example".into(), people: vec![ana], error: None, consent: false });
    let text = s.account(&id).and_then(|a| a.config.signature_named("Studio")).map(|g| g.text.clone());
    // None of them given in File › Info: the directory's name, title and department.
    assert_eq!(text.as_deref(), Some("Ana Silva\nSound editor, Post production"));
    online(&mut s);
    assert_eq!(asked(&mut s), 0, "answered: not asked again");
}

/// A locked setting's command still reads it, and sets it to what it's locked to (the CLI and
/// AI agents ask what it is so); only a change is refused (found on real Linux and macOS).
#[test]
fn a_locked_setting_is_read_not_changed() {
    let mut s = sample_session("org-read-locked");
    s.set_organisation(org(json!({"updates": {"value": "off", "locked": true}, "settings": {"undoSendSecs": {"value": 10, "locked": true}}})));
    assert_eq!(s.run("options.undoSend", &json!({})).unwrap()["seconds"], 10);
    assert_eq!(s.run("options.updates", &json!({"value": "off"})).unwrap()["value"], "off");
    let refused = s.run("options.undoSend", &json!({"seconds": 30})).unwrap_err().to_string();
    assert!(refused.contains("Set by your organisation"), "{refused}");
    assert_eq!(s.prefs.undo_send_secs, 10);
    assert!(s.run("options.updates", &json!({"value": "on"})).is_err());
    assert!(s.command_locked("options.undoSend").is_some(), "its control is still held");
}

/// Issue #345: an organisation sets the single-line list's columns as it sets the list's other
/// settings: a default the person changes, or locked, a change refused.
#[test]
fn an_organisation_sets_the_list_columns() {
    use crate::ListColumn;
    let mut s = sample_session("org-list-columns");
    s.set_organisation(org(json!({"settings": {"listColumns": {"hidden": ["size", "categories"], "widths": {"from": 200}}}})));
    let c = &s.prefs.list_columns;
    assert!(!c.shown(ListColumn::Size) && !c.shown(ListColumn::Categories) && c.widths.get(&ListColumn::From) == Some(&200), "{c:?}");
    s.run("view.listColumns", &json!({"column": "size", "shown": true})).unwrap();
    assert!(s.prefs.list_columns.shown(ListColumn::Size), "a default, changed");

    let mut s = sample_session("org-list-columns-locked");
    s.set_organisation(org(json!({"settings": {"listColumns": {"value": {"hidden": ["size"]}, "locked": true}}})));
    assert!(!s.prefs.list_columns.shown(ListColumn::Size));
    let refused = s.run("view.listColumns", &json!({"column": "size", "shown": true})).unwrap_err().to_string();
    assert!(refused.contains("Set by your organisation"), "{refused}");
    assert!(s.command_locked("view.listColumns").is_some(), "the header's menu is held");
}

/// Every setting a command changes is one an organisation can set and lock (the Reminders
/// window's, issue #299, came without being one: a profile's was said not to be a setting).
#[test]
fn every_setting_a_command_changes_an_organisation_sets() {
    let missing: Vec<String> = crate::cmd::registry()
        .all()
        .iter()
        .flat_map(|c| c.setting.split(',').map(str::trim).filter(|k| !k.is_empty()).map(|k| (c.id, crate::session::camel(k))))
        .filter(|(_, k)| !crate::ORG_SETTINGS.contains(&k.as_str()))
        .map(|(id, k)| format!("{id}: {k}"))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

/// An organisation keeps every message offline as `account.keepMail` says it (`"all"`), and a
/// size limit past what it takes is taken as its most (64 MB). `"all"` was refused as not a
/// value the setting takes, and 500 kept as it was, which no choice in Options is.
#[test]
fn an_organisation_keeps_every_message_offline() {
    let mut s = sample_session("org-offline");
    s.set_organisation(org(json!({"settings": {"keepOffline": "all", "keepOfflineMb": 500, "compact": true}})));
    assert!(s.org.notes.is_empty(), "{:?}", s.org.notes);
    assert_eq!((s.prefs.keep_offline, s.prefs.keep_offline_mb, s.prefs.compact), (mailcraft_model::OFFLINE_ALL, 64, true));
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::SetSync { offline: mailcraft_model::OFFLINE_ALL, offline_mb: 64, .. })), "{jobs:?}");
    // Kept as a number, read back as All.
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(serde_json::from_value::<crate::Prefs>(saved).unwrap().keep_offline, mailcraft_model::OFFLINE_ALL);
    // Not a count: refused, said.
    s.set_organisation(org(json!({"settings": {"keepOfflineMb": -1, "keepOffline": "lots"}})));
    assert_eq!(s.org.notes.len(), 2, "{:?}", s.org.notes);
    // Nor a part of one: half a megabyte was taken as 0, no limit.
    s.set_organisation(org(json!({"settings": {"keepOfflineMb": 0.5, "keepOffline": 40.5}})));
    assert_eq!(s.org.notes.len(), 2, "{:?}", s.org.notes);
    assert_eq!(s.prefs.keep_offline_mb, 64, "left as it was");
    s.set_organisation(org(json!({"settings": {"keepOfflineMb": 5.0}})));
    assert_eq!(s.prefs.keep_offline_mb, 5, "a whole number written with a point");
}

/// Found in review: a profile that locks how much mail is kept, and not the size limit that came
/// after, leaves the size limit the person's, and how much is kept still read. In one command,
/// both were refused.
#[test]
fn a_lock_on_the_mail_kept_leaves_the_size_limit() {
    let mut s = sample_session("org-keep-locked");
    s.set_organisation(org(json!({"settings": {"keepMessages": {"value": 5000, "locked": true}, "keepOffline": {"value": 200, "locked": true}}})));
    assert_eq!(s.run("account.keepMail", &json!({})).unwrap()["messages"], 5000);
    assert!(s.run("account.keepMail", &json!({"offline": "all"})).is_err());
    assert!(s.command_locked("account.offlineSizeLimit").is_none(), "its control isn't held");
    assert_eq!(s.run("account.offlineSizeLimit", &json!({"mb": 5})).unwrap()["mb"], 5);
    assert_eq!(s.prefs.keep_offline_mb, 5);
}

/// Found in review: a change refused leaves what was queued before it, though how much mail is
/// kept goes ahead of the queue (cut back to its length, the sync asked before was lost).
#[test]
fn a_change_refused_keeps_what_was_queued() {
    let mut s = sample_session("org-refused-queue");
    s.set_organisation(org(json!({"settings": {"keepOfflineMb": {"value": 2, "locked": true}}})));
    s.take_jobs();
    s.jobs_push_for_test(Job::SyncAll { account: "sample".into() });
    assert!(s.run("account.offlineSizeLimit", &json!({"mb": 0})).is_err());
    assert_eq!(s.prefs.keep_offline_mb, 2);
    assert_eq!(s.take_jobs(), vec![Job::SyncAll { account: "sample".into() }]);
}

/// Issue #479: what the organisation knows of the person fills its signature where they gave
/// nothing, and over theirs where it's locked; changed, the signature follows.
#[test]
fn the_organisations_details_fill_its_signature() {
    let mut s = sample_session("org-known-details");
    let text = |s: &Session| s.account("sample").unwrap().config.signature_named("Contoso").map(|g| g.text.clone()).unwrap_or_default();
    let profile = |title: &str, locked: bool| {
        org(
            json!({"signature": {"name": "Contoso", "text": "{title}\n{phone}\n{office}", "locked": locked}, "details": {"title": title, "phone": "555"}}),
        )
    };
    s.set_organisation(profile("Editor", false));
    assert_eq!(text(&s), "Editor\n555");
    s.run("account.details", &json!({"account": "sample", "title": "Producer"})).unwrap();
    assert_eq!(text(&s), "Producer\n555", "the person's own first");
    let c = s.account("sample").unwrap().config.clone();
    assert_eq!((s.org_detail(&c, "title"), s.org_detail(&c, "office")), (Some(("Editor", false)), None));
    s.set_organisation(profile("Editor", true));
    assert_eq!(text(&s), "Editor\n555", "locked, the organisation's");
    s.set_organisation(profile("Chief editor", false));
    s.run("account.details", &json!({"account": "sample", "title": ""})).unwrap();
    assert_eq!(text(&s), "Chief editor\n555");
    // One the person changed is theirs until the organisation's changes.
    let mine = json!({"account": "sample", "name": "Contoso", "signature": "Mine"});
    s.run("account.setSignature", &mine).unwrap();
    s.set_organisation(profile("Chief editor", false));
    assert_eq!(text(&s), "Mine");
    s.set_organisation(profile("Publisher", false));
    assert_eq!(text(&s), "Publisher\n555");
}

/// Issue #478: the person's account is offered once, while its domain has none; locked, it
/// stays, at its address.
#[test]
fn the_persons_account_is_offered_once_and_a_locked_one_stays() {
    let mut s = sample_session("org-preset");
    let profile = |address: &str| {
        org(
            json!({"accounts": {"preset": {"address": address, "name": "Zoe Park", "locked": true}, "servers": {"contoso.example": {"imap": "mail.contoso.example"}}}}),
        )
    };
    s.set_organisation(profile("zoe@contoso.example"));
    assert_eq!(s.offer_preset().map(|p| p.address).as_deref(), Some("zoe@contoso.example"));
    s.set_organisation(profile("zoe@contoso.example"));
    assert!(s.offer_preset().is_none() && s.preset_account().is_some(), "not again by itself, and still there for the form");
    let id = s.run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    assert!(s.preset_account().is_none());
    for (command, params) in [("account.remove", json!({"account": id})), ("account.update", json!({"account": id, "email": "sam@contoso.example"}))]
    {
        let refused = s.run(command, &params).unwrap_err().to_string();
        assert!(refused.contains("Set by your organisation"), "{command}: {refused}");
    }
    s.run("account.update", &json!({"account": id, "name": "Zoe P."})).unwrap();
    // Any account of the domain will do, and another address is offered anew.
    s.set_organisation(profile("sam@contoso.example"));
    assert!(s.offer_preset().is_none());
    s.run("account.remove", &json!({"account": id})).unwrap();
    assert_eq!(s.offer_preset().map(|p| p.address).as_deref(), Some("sam@contoso.example"));
    // Nothing left to fill in by whoever is here (the browser): never offered.
    s.set_organisation(profile("{user}@contoso.example"));
    assert!(s.offer_preset().is_none());
}
