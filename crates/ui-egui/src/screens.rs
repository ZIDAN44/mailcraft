//! Every dialog, one at a time, filled in as a user would see it, for screenshots of the whole
//! interface before and after a change (the `mailcraft-ui` skill's `shots.ps1`). Opened with
//! `--cmd 'screens.dialog={"i":7}'` in a build with the `screens` feature
//! (`cargo build -p mailcraft --features screens`); never in a release, which turns on no feature.
//! The interface's own tests build it too, so it keeps up with the dialogs: one added is on the
//! list or the test below fails.

use crate::*;

/// Dialog `i` of the list (`None` past its end, or for one that needs what the window hasn't:
/// a message open, the sample's Projects folder or its events). The first 54 keep the numbers
/// the audit's shots had (`d00` to `d53`).
pub fn dialog(a: &mut MailApp, i: usize) -> Option<Dialog> {
    let all = all(a);
    let Some(k) = i.checked_sub(all.len()) else { return all.into_iter().nth(i).flatten() };
    match k.checked_sub(CHECKED) {
        Some(j) => {
            let later = later(a);
            let rest = j.checked_sub(later.len());
            later.into_iter().nth(j).or_else(|| feeds(a, rest?)).or_else(|| last(rest?.checked_sub(FEEDS)?))
        }
        None => checked(a, k),
    }
}

/// How many there are.
pub fn count(a: &mut MailApp) -> usize {
    all(a).len() + CHECKED + later(a).len() + FEEDS + LAST
}

/// How many [`last`] has.
const LAST: usize = 1;

/// Those added after the feeds' ones, for the same reason.
fn last(k: usize) -> Option<Dialog> {
    // A folder into another account (issue #583).
    (k == 0).then(|| Dialog::copy_folder("sample", Some("Projects")))
}

/// Those added after the checked ones, so the numbers before them stay.
fn later(a: &MailApp) -> Vec<Dialog> {
    let mut out = vec![
        // Sending over SMTP turned off by the organisation (issue #403).
        Dialog::MailboxClosed {
            account: "sample".into(),
            email: "riley@studio.example".into(),
            error: mailcraft_engine::model::MICROSOFT_SMTP_CLOSED.into(),
            sending: true,
        },
        Dialog::keys(&mailcraft_engine::cmd::registry(), &Default::default()),
        // A calendar that can't be read as its account is connected (issue #420).
        Dialog::GraphCalendar { account: "sample".into(), email: "zoe@hotmail.com".into() },
        Dialog::SubscribeCalendar { url: String::new(), name: "zoe@gmail.com".into(), google: Some("sample".into()), account: None, error: None },
    ];
    // A meeting someone else organised, as it opens: to read (issue #429).
    let review = "review@sample.mailcraft";
    out.extend(a.session.find_event(review).and_then(|(_, e)| Dialog::open_event(&a.session, review, e.event.start)));
    // An opened calendar file, one of its events in a calendar already (issue #506).
    let event = |uid: &str, title: &str, days: i64| mailcraft_engine::model::ical::CalEvent {
        uid: uid.into(),
        summary: title.into(),
        start: 1_792_400_400 + days * 86_400,
        end: 1_792_407_600 + days * 86_400,
        ..Default::default()
    };
    let cal = mailcraft_engine::model::ical::ICalendar {
        events: vec![event("1@rail.example", "Train to Lyon, coach 7, seat 41", 0), event(review, "Storyboard review", 3)],
        ..Default::default()
    };
    let file = crate::dialogs::CalendarFileForm::holding(&a.session, "booking.ics", None, &cal);
    out.extend(file.map(|f| Dialog::CalendarFile(Box::new(f))));
    // Which calendars are listed (issue #496).
    out.push(Dialog::ChooseCalendars { account: "sample".into() });
    // A meeting's Scheduling Assistant (issue #525).
    let ten = a.session.clock.midnight(a.session.clock.local_day(a.session.clock.now) + 1) + 10 * 3600;
    let mut assistant = Dialog::new_event(&a.session, Some(ten));
    if let Dialog::Event(f) = &mut assistant {
        f.summary = "Storyboard review".into();
        f.guests = "Zoe Park <zoe@studio.example>, Sam Okafor <sam@studio.example>; ".into();
        f.assist = true;
    }
    out.push(assistant);
    // An account's name (issue #450).
    out.push(Dialog::RenameAccount { account: "sample".into(), name: "Studio".into(), error: None });
    // A portable copy's sign-in in the browser (issue #549).
    out.push(Dialog::Password {
        account: "sample".into(),
        email: "riley@studio.example".into(),
        user: String::new(),
        password: String::new(),
        remember: false,
        browser: true,
    });
    // An LDAP directory (issue #536): a new one, one signed in to that was refused, and removed.
    out.push(Dialog::Directory(Box::new(crate::dialogs::LdapForm::of(None))));
    let mut directory = crate::dialogs::LdapForm::of(Some(&mailcraft_engine::model::LdapDirectory {
        id: "ldap-1".into(),
        name: "Studio Lantern".into(),
        server: mailcraft_engine::model::ServerConfig {
            host: "ldap.studio.example".into(),
            port: 389,
            security: mailcraft_engine::model::Security::None,
        },
        base: "ou=people,dc=studio,dc=example".into(),
        user: "uid=riley,ou=people,dc=studio,dc=example".into(),
        ..Default::default()
    }));
    directory.error = Some("give the server's name alone, such as ldap.example.org".into());
    out.push(Dialog::Directory(Box::new(directory)));
    out.push(Dialog::RemoveDirectory { id: "ldap-1".into(), name: "Studio Lantern".into() });
    // A news feed followed, and left (issue #543).
    out.push(Dialog::AddFeed {
        url: "https://news.example/feed.xml".into(),
        name: String::new(),
        group: None,
        error: Some("you follow that feed already".into()),
    });
    out.push(Dialog::RemoveFeeds { feed: Some("1".into()), name: "Harbour News".into() });
    // One signed in to with a certificate, kept on two servers, one of them allowed; and one
    // signed in to with a Windows account.
    let mut directory = mailcraft_engine::model::LdapDirectory {
        id: "ldap-2".into(),
        name: "Studio Lantern".into(),
        server: mailcraft_engine::model::ServerConfig { host: "ldap.studio.example".into(), port: 636, ..Default::default() },
        filter: "(department=Sound)".into(),
        sign_in: mailcraft_engine::model::LdapSignIn::Certificate,
        certificate: Some(mailcraft_engine::model::LdapCertificate { name: "Riley Berg".into(), fingerprint: "3f".into() }),
        others: vec![mailcraft_engine::model::ServerConfig { host: "ldap2.studio.example".into(), port: 636, ..Default::default() }],
        ..Default::default()
    };
    let mut form = crate::dialogs::LdapForm::of(Some(&directory));
    form.others.push((mailcraft_engine::model::ServerConfig { host: "ldap3.studio.example".into(), port: 636, ..Default::default() }, false));
    out.push(Dialog::Directory(Box::new(form)));
    (directory.sign_in, directory.certificate, directory.user) = (mailcraft_engine::model::LdapSignIn::Domain, None, "STUDIO\\riley".into());
    out.push(Dialog::Directory(Box::new(crate::dialogs::LdapForm::of(Some(&directory)))));
    out
}

/// How many [`feeds`] has: the last on the list.
const FEEDS: usize = 5;

/// What a news feed asks, and its groups (issue #543), which need one followed: it's added as its
/// dialog is asked for, its server's answer made up here.
fn feeds(a: &mut MailApp, k: usize) -> Option<Dialog> {
    use mailcraft_engine::model::feed::{FeedRead, FoundFeed};
    use mailcraft_engine::model::{Event, Job};
    let gave = match k {
        0 => FeedRead::Page {
            found: ["Harbour News", "Harbour News: sport", ""]
                .iter()
                .enumerate()
                .map(|(i, t)| FoundFeed { url: format!("https://news.example/{i}.xml"), title: (*t).into() })
                .collect(),
        },
        1 | 2 => FeedRead::SignIn { refused: k == 2 },
        3 | 4 => {
            let account = a.session.feeds_account().map(str::to_string);
            if account.as_ref().is_none_or(|x| a.session.folder(x, "Town").is_none()) {
                a.session.run("feed.add", &json!({"url": "http://news.example/feed.xml", "open": false})).ok()?;
                let account = a.session.feeds_account()?.to_string();
                a.session.run("folder.create", &json!({"account": account, "name": "Town"})).ok()?;
            }
            let account = a.session.feeds_account()?.to_string();
            let town = a.session.folder(&account, "Town")?.clone();
            return Some(if k == 3 { Dialog::new_folder(&account, Some("Town")) } else { Dialog::delete_folder(&town) });
        }
        _ => return None,
    };
    a.session.run("feed.add", &json!({"url": format!("http://news{k}.example/"), "open": false})).ok()?;
    let id = a.session.feeds().last()?.id.clone();
    for job in a.session.take_jobs() {
        match job {
            Job::FetchFeed { account, feed, asked, .. } if feed.id == id => {
                a.session.apply(Event::FeedFetched { account, feed: feed.id, asked, read: gave.clone() });
            }
            Job::FetchFeed { .. } => {}
            job => a.session.push_job(job),
        }
    }
    let f = a.session.feeds().iter().find(|f| f.id == id)?.clone();
    Dialog::for_waiting_feed(&a.session, &f)
}

/// How many [`checked`] has: they come before the later ones.
const CHECKED: usize = 4;

/// Add account as its settings were checked, after the rest: the session keeps only its latest
/// check, so each is made as it's asked for. A server that didn't answer (added anyway, if
/// wanted), its certificate asked about, and the check still running.
fn checked(a: &mut MailApp, k: usize) -> Option<Dialog> {
    use mailcraft_engine::model::{Checked, CheckedAt, Event, Job};
    if k >= CHECKED {
        return None;
    }
    let mut d = Dialog::add_account_with("zoe@studio.example", true);
    let Dialog::AddAccount(f) = &mut d else { return None };
    f.name = "Zoe Park".into();
    f.password = "pw".into();
    let params = f.params();
    f.check.ask(&a.session, params.clone(), &mut Vec::new());
    let check = a.session.run("account.check", &params).ok()?["check"].as_u64()?;
    // Its job dropped: the shot shows the answer below, never what the real servers said.
    for job in a.session.take_jobs() {
        if !matches!(job, Job::CheckAccount { .. }) {
            a.session.push_job(job);
        }
    }
    let failed = |at, error: &str, certificate| Checked::Failed { error: error.into(), at, certificate };
    let incoming = match k {
        0 => failed(CheckedAt::Port, "Nothing answered at mail.studio.example on port 993: check the port.", None),
        1 => {
            let shown = mailcraft_engine::model::UntrustedCertificate {
                host: "mail.studio.example".into(),
                fingerprint: "0a1b2c3d".repeat(8),
                remote: true,
                subject: "mail.studio.example".into(),
                issuer: "Studio Lantern CA".into(),
                names: vec!["mail.studio.example".into()],
                not_before: 1_700_000_000,
                not_after: 1_900_000_000,
                other_names: false,
                ..Default::default()
            };
            failed(CheckedAt::Certificate, &shown.refusal(), Some(Box::new(shown)))
        }
        // Made out to other names, and the mail service's own servers found (issue #402).
        3 => {
            let shown = mailcraft_engine::model::UntrustedCertificate {
                host: "mail.studio.example".into(),
                fingerprint: "0a1b2c3d".repeat(8),
                remote: true,
                subject: "*.mailhost.example".into(),
                issuer: "Lantern Public CA".into(),
                names: vec!["*.mailhost.example".into(), "mailhost.example".into()],
                not_before: 1_700_000_000,
                not_after: 1_900_000_000,
                other_names: true,
                ..Default::default()
            };
            failed(CheckedAt::Certificate, &shown.refusal(), Some(Box::new(shown)))
        }
        _ => return Some(d),
    };
    a.session.apply(Event::AccountChecked { check, incoming, outgoing: Checked::Ok });
    // The mail service's servers, as if found: never looked for on the network.
    for job in a.session.take_jobs() {
        match job {
            Job::FindProviderServers { account, host, .. } => {
                use mailcraft_engine::model::{Security, ServerConfig};
                let server = |host: &str, port| Some(ServerConfig { host: host.into(), port, security: Security::Tls });
                let (imap, smtp) = (server("imap.mailhost.example", 993), server("smtp.mailhost.example", 465));
                a.session.apply(Event::ProviderServers { account, host, imap, pop: None, smtp });
            }
            job => a.session.push_job(job),
        }
    }
    Some(d)
}

fn all(a: &mut MailApp) -> Vec<Option<Dialog>> {
    // The sample's, as the window has them: a message open (for Snooze, Follow up and a
    // picture), one of its events, and Gmail's sign-in offered (Add account's button for it).
    if a.session.reading.is_none()
        && let Some(first) = a.session.list.first().map(|m| m.key.to_id())
    {
        a.run("list.open", serde_json::json!({"key": first}));
    }
    a.session.oauth_available = vec!["google".into()];
    let key = a.session.reading.as_ref().map(|r| r.key.clone());
    let event = a.session.pim.get("sample").and_then(|p| p.events.first()).map(|e| e.event.clone());
    let projects = a.session.folder("sample", "Projects").cloned();
    let account = a.session.accounts.first().map(|x| x.config.clone());
    vec![
        Some(Dialog::add_account()),
        Some(Dialog::move_to()),
        Some(Dialog::ConfirmDelete { count: 2, keys: Vec::new(), one: None, window: false }),
        Some(Dialog::ConfirmDeleteContact { uid: "zoe".into(), name: "Zoe Park".into() }),
        Some(Dialog::EmptySubject),
        Some(Dialog::SendCheck(vec![
            mailcraft_engine::SendCheck::Lookalike { address: "orders@printsh0p.example".into(), like: "printshop.example".into() },
            mailcraft_engine::SendCheck::Exposed { count: 12 },
            mailcraft_engine::SendCheck::NoAttachment { word: "attached".into() },
        ])),
        Some(Dialog::CheckNames(Box::new(crate::dialogs::CheckNamesForm {
            asks: vec![crate::dialogs::NameChoice {
                field: "to".into(),
                typed: "ana".into(),
                people: vec![("Ana Lima".into(), "ana@soundlab.example".into()), (String::new(), "ana.r@studio.example".into())],
            }],
            picked: Some(1),
        }))),
        (|| Some(Dialog::edit_account(&account?)))(),
        Some(Dialog::vacation(
            "sample",
            &mailcraft_engine::model::job::Vacation {
                enabled: true,
                subject: "Away".into(),
                text: "Back soon".into(),
                from: Some("2026-10-15".into()),
                until: Some("2026-10-19".into()),
                // A time of day on the first, the whole of the last (issue #330).
                starts: Some("2026-10-15T07:30:00Z".into()),
                ends: Some("2026-10-20T00:00:00Z".into()),
                ..Default::default()
            },
            false,
            &a.session.clock,
        )),
        Some(Dialog::vacation(
            "sample",
            &mailcraft_engine::model::job::Vacation {
                enabled: true,
                text: "Back soon".into(),
                external: Some("Out of office".into()),
                outside: "known".into(),
                formatted: true,
                ..Default::default()
            },
            true,
            &a.session.clock,
        )),
        Some(Dialog::ConfirmEmpty { account: "sample".into(), folder: "Trash".into(), name: "Deleted Items".into() }),
        Some(Dialog::ConfirmEmpty { account: "sample".into(), folder: "Junk".into(), name: "Junk Email".into() }),
        Some(Dialog::FolderProperties {
            name: "Inbox".into(),
            account: "riley@studio.example".into(),
            location: "INBOX".into(),
            total: 7,
            unread: 3,
            size: 20_480,
            count: Default::default(),
            archive: None,
        }),
        // A folder's own AutoArchive setting (issue #180), deleting its old mail.
        Some(Dialog::FolderProperties {
            name: "Projects".into(),
            account: "riley@studio.example".into(),
            location: "Projects".into(),
            total: 2,
            unread: 0,
            size: 4_096,
            count: Default::default(),
            archive: crate::dialogs::FolderArchiveForm::new(&a.session, "sample", "Projects", "")
                .map(|f| Box::new(crate::dialogs::FolderArchiveForm { mode: crate::dialogs::FolderMode::Own, ..f })),
        }),
        Some(Dialog::OpenSharedCalendar { email: "ana@contoso.example".into(), error: Some("no access".into()) }),
        Some(Dialog::SubscribeCalendar {
            url: "webcal://holidays.example/de.ics".into(),
            name: String::new(),
            google: None,
            account: None,
            error: Some("HTTP 404".into()),
        }),
        Some(Dialog::AddSharedMailbox { account: "sample".into(), address: "sales@contoso.example".into(), error: Some("already open".into()) }),
        Some(Dialog::Address(crate::dialogs::AddressForm {
            account: "sample".into(),
            address: "shop@studio.example".into(),
            name: "The Shop".into(),
            reply_to: "help@studio.example".into(),
            error: Some("that's the account's own address".into()),
            ..Default::default()
        })),
        Some(Dialog::Dav(crate::dialogs::DavForm {
            account: "sample".into(),
            caldav: "https://dav.example.com/calendars/riley/default".into(),
            own: true,
            username: "riley@studio.example".into(),
            kept: Some("riley@studio.example".into()),
            error: Some("no calendars were found".into()),
            ..Default::default()
        })),
        Some(Dialog::RemoveAccount { account: "sample".into(), email: "x".into() }),
        Some(Dialog::MailboxClosed {
            account: "sample".into(),
            email: "zoe@hotmail.com".into(),
            error: format!("{}. Turn on IMAP on Outlook.com.", mailcraft_engine::model::MICROSOFT_IMAP_CLOSED),
            sending: false,
        }),
        Some(Dialog::TrustCertificate {
            account: "sample".into(),
            shown: Box::new(mailcraft_engine::model::UntrustedCertificate {
                host: "127.0.0.1".into(),
                fingerprint: "0a1b2c3d".repeat(8),
                ..Default::default()
            }),
        }),
        Some(Dialog::TrustCertificate {
            account: "sample".into(),
            shown: Box::new(mailcraft_engine::model::UntrustedCertificate {
                host: "mail.corp.test".into(),
                fingerprint: "0a1b2c3d".repeat(8),
                remote: true,
                subject: "mail.corp.test".into(),
                issuer: "Corp Internal CA".into(),
                names: vec!["mail.corp.test".into(), "imap.corp.test".into()],
                not_before: 1_700_000_000,
                not_after: 1_900_000_000,
                other_names: false,
                ..Default::default()
            }),
        }),
        Some(Dialog::add_account_with("zoe@hotmail.com", true)),
        Some(Dialog::Signature(Box::new(crate::dialogs::SignatureForm::new(&a.session, "sample", false)))),
        Some(Dialog::Signature(Box::new(crate::dialogs::SignatureForm::new(&a.session, "sample", true)))),
        Some(Dialog::Password {
            account: "sample".into(),
            email: "x".into(),
            user: "riley".into(),
            password: String::new(),
            remember: false,
            browser: false,
        }),
        Some(Dialog::Certificate { account: "sample".into(), path: "riley.p12".into(), data: None, password: String::new() }),
        Some(Dialog::Certificate { account: "sample".into(), path: String::new(), data: None, password: String::new() }),
        Some(Dialog::Backup(Default::default())),
        Some(Dialog::Archive(Box::new(crate::dialogs::ArchiveForm::new(&a.session, "sample")))),
        Some(Dialog::Archive(Box::new(crate::dialogs::ArchiveForm {
            folder: Some("Projects".into()),
            path: r"C:\Users\riley\Documents\archive.pst".into(),
            error: Some("Old mail is being archived already: wait until that's done.".into()),
            ..crate::dialogs::ArchiveForm::new(&a.session, "sample")
        }))),
        Some(Dialog::AutoArchive(Box::new(crate::dialogs::AutoArchiveForm::new(
            &a.session,
            r"C:\Users\riley\Documents\MailCraft Files\archive.pst",
        )))),
        Some(Dialog::AutoArchiveDue),
        Some(Dialog::Restore(crate::dialogs::RestoreForm { name: "MailCraft backup 2026-11-13.mailcraft-backup".into(), ..Default::default() })),
        Some(Dialog::PgpKey { account: "sample".into(), path: "ana-secret.asc".into(), passphrase: String::new() }),
        Some(Dialog::SmartCard { account: "sample".into(), module: "/usr/lib/opensc-pkcs11.so".into(), pin: "1234".into(), system: false }),
        Some(Dialog::SmartCard { account: "sample".into(), module: String::new(), pin: String::new(), system: true }),
        Some(Dialog::new_folder("sample", Some("Projects"))),
        Some(Dialog::new_folder("sample", None)),
        (|| Some(Dialog::rename_folder(projects.as_ref()?)))(),
        (|| Some(Dialog::move_folder(projects.as_ref()?)))(),
        (|| Some(Dialog::delete_folder(projects.as_ref()?)))(),
        Some(Dialog::NewCategory { name: "Clients".into(), color: 3, keyword: String::new(), editing: None, error: Some("taken".into()) }),
        Some(Dialog::NewCategory { name: "Work".into(), color: 1, keyword: "bad word".into(), editing: Some("Work".into()), error: None }),
        Some(Dialog::name_keyword("r=c3=bcckfrage")),
        Some(Dialog::Categories),
        Some(Dialog::Rules),
        Some(Dialog::rule_from("zoe@studio.example", None)),
        Some(Dialog::add_account_with("zoe@gmail.com", true)),
        Some(Dialog::person(&mut a.session, "zoe@studio.example")),
        Some(Dialog::person(&mut a.session, "nobody@nowhere.example")),
        Some(Dialog::Preview {
            title: "notes.txt".into(),
            header: vec![("From".into(), "Zoe".into())],
            text: "line one\nline two".into(),
            warning: Some(mailcraft_engine::model::lookalike::SenderWarning::Lookalike {
                domain: "printsh0p.example".into(),
                like: "printshop.example".into(),
            }),
            open: None,
        }),
        Some(Dialog::Preview {
            title: "favour.eml".into(),
            header: vec![("From".into(), "Zoe Park".into())],
            text: "Are you at your desk?".into(),
            warning: Some(mailcraft_engine::model::lookalike::SenderWarning::NameOfKnownPerson {
                name: "Zoe Park".into(),
                known: "zoe@studio.example".into(),
                real: "zoe.park.director@gmail.com".into(),
            }),
            open: None,
        }),
        // Shown with nothing open behind them (their own views' shots have the event, task and
        // contact forms filled in the window).
        Some(Dialog::SaveChanges),
        Some(Dialog::CtrlEnter { remember: false, agents: false }),
        Some(Dialog::SaveOnClose(2)),
        Some(Dialog::LostOnClose { unsent: 1, changes: 2, sending: 1, kept: 0 }),
        Some(Dialog::UpdateOnClose(crate::UpdateState::Ready { version: "0.44.0".into(), asks: Default::default() })),
        Some(Dialog::ImportOnClose { file: r"C:\Users\riley\Documents\Outlook Files\riley.pst".into(), permille: Some(420) }),
        Some(Dialog::Compacting { account: "sample".into(), closing: false, since: None }),
        Some(Dialog::CompactOnClose { account: "sample".into(), seconds: 40 }),
        Some(Dialog::OpenDataFile { path: r"C:\Users\riley\Documents\Outlook Files\riley.pst".into() }),
        Some(Dialog::StopImport { account: "sample".into(), file: "riley.pst".into() }),
        Some(Dialog::ImportDone {
            account: "sample".into(),
            report: Box::new(mailcraft_engine::model::job::ImportReport {
                file: "riley.pst".into(),
                data_file: "riley.mailcraft".into(),
                ..Default::default()
            }),
        }),
        Some(Dialog::AddRoom {
            name: "Studio Room".into(),
            url: "https://meet.example/studio".into(),
            code: String::new(),
            details: String::new(),
            error: None,
        }),
        Some(Dialog::WordCount(crate::rich_edit::Counts { words: 248, chars: 1_412, chars_no_spaces: 1_170, paragraphs: 6, lines: 21 }, false)),
        Some(Dialog::new_event(&a.session, None)),
        Some(Dialog::new_task(&a.session, None)),
        Some(Dialog::Contact(Box::default())),
        crate::pim_dialogs::FollowUpForm::for_selection(&a.session, true).map(|f| Dialog::FollowUp(Box::new(f))),
        crate::pim_dialogs::SnoozeForm::for_selection(&a.session).map(|f| Dialog::Snooze(Box::new(f))),
        event.as_ref().map(|e| Dialog::Propose(Box::new(crate::pim_dialogs::ProposeForm::new(&a.session, None, e)))),
        Some(Dialog::WaitingInvites(Box::default())),
        event.as_ref().map(|e| Dialog::OpenRecurring { account: String::new(), uid: e.uid.clone(), occurrence: e.start, summary: e.summary.clone() }),
        event
            .as_ref()
            .map(|e| Dialog::PassMeeting(crate::pim_dialogs::PassForm::new(crate::pim_dialogs::Passing::Forward, None, &e.uid, &e.summary, None))),
        event.as_ref().map(|e| Dialog::CancelMeeting(crate::pim_dialogs::CancelForm::new("", None, &e.uid, &e.summary, None))),
        Some(Dialog::names_for(crate::dialogs::NamesFor::Calendars, "")),
        Some(Dialog::NewTaskList { name: "Errands".into(), account: None, error: None }),
        Some(Dialog::SearchFolder(Box::new(crate::dialogs::SearchFolderForm::new()))),
        Some(Dialog::QuickStep(Box::new(crate::dialogs::QuickStepForm {
            name: "To the tracker".into(),
            forward_to: "jobs@studio.example".into(),
            add_to_subject: "[job]".into(),
            ..crate::dialogs::QuickStepForm::new(&a.session)
        }))),
        key.map(|key| Dialog::PicturePreview { key, index: 0, name: "colour-key.png".into() }),
        Some(Dialog::copy_to()),
        Some(Dialog::Templates(Box::new(crate::dialogs::TemplatesForm::new(
            &a.session,
            true,
            Some(("Our bank: Studio Lantern, IBAN on request.".into(), mailcraft_engine::mime::rich::Styles::default())),
        )))),
        Some(Dialog::customize_toolbar(mailcraft_engine::Module::Mail)),
        // Made out to other names (issue #402), the mail service's servers not found.
        Some(Dialog::TrustCertificate {
            account: "sample".into(),
            shown: Box::new(mailcraft_engine::model::UntrustedCertificate {
                host: "imap.studio.example".into(),
                fingerprint: "0a1b2c3d".repeat(8),
                remote: true,
                subject: "mailhost.example".into(),
                issuer: "R11".into(),
                names: vec!["*.mailhost.example".into(), "mailhost.example".into()],
                not_before: 1_700_000_000,
                not_after: 1_900_000_000,
                other_names: true,
                ..Default::default()
            }),
        }),
        // Two folders' read marks being saved as it opened.
        Some(Dialog::Person(Box::new({
            let mut f = crate::dialogs::PersonForm::new(&mut a.session, "nobody@nowhere.example");
            f.all.unread = ["INBOX", "Projects"].map(|folder| ("sample".to_string(), folder.to_string())).to_vec();
            f
        }))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind of dialog is on the list (the audit's tour missed 28 of 66, and one added later
    /// would be missed too), and each on it opens on the sample.
    #[test]
    fn every_dialog_is_on_the_list() {
        let (mut a, _) = crate::tests::app("screens-list");
        let n = count(&mut a);
        let mut shown = std::collections::BTreeSet::new();
        for i in 0..n {
            let d = dialog(&mut a, i).unwrap_or_else(|| panic!("dialog {i} isn't built on the sample"));
            let name: String = format!("{d:?}").chars().take_while(char::is_ascii_alphanumeric).collect();
            shown.insert(name);
        }
        let source = include_str!("dialogs.rs");
        let body = source.split("pub enum Dialog {").nth(1).and_then(|b| b.split("\n}").next()).unwrap_or_default();
        let kinds: Vec<String> = body
            .lines()
            .filter_map(|l| l.strip_prefix("    "))
            .filter(|l| l.starts_with(|c: char| c.is_ascii_uppercase()))
            .map(|l| l.chars().take_while(char::is_ascii_alphanumeric).collect())
            .collect();
        assert!(kinds.len() > 60, "the dialogs read: {kinds:?}");
        let missing: Vec<&String> = kinds.iter().filter(|k| !shown.contains(*k)).collect();
        assert!(missing.is_empty(), "dialogs not on the list: {missing:?}");
    }
}
