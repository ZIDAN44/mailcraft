//! Issue #202: rules for mail the user sends, as Outlook's rules can be for messages sent: run
//! as each sent message's copy reaches Sent, never on mail arriving; and the Inbox's rules never
//! on mail sent.

use super::*;

/// A message the user sent, its copy new in Sent.
fn sent_copy(s: &mut Session, uid: u32, to: (&str, &str), subject: &str) {
    let mut m = mailcraft_model::Summary::clone(&s.store.as_ref().unwrap().load_folder("sample", "INBOX").unwrap().messages[0]);
    m.key.folder = "Sent".into();
    m.key.uid = uid;
    m.subject = subject.into();
    m.message_id = format!("<{uid}@sent.example>");
    m.from = mailcraft_model::EmailAddress::new("Riley Moreno", "riley@studio.example");
    m.to = vec![mailcraft_model::EmailAddress::new(to.0, to.1)];
    m.cc.clear();
    m.flags.seen = true;
    m.date = NOW;
    file_in(s, m, None);
}

fn subjects(s: &mut Session, folder: &str) -> Vec<String> {
    s.folder_state("sample", folder).messages.iter().map(|m| m.subject.clone()).collect()
}

#[test]
fn a_rule_for_mail_sent_files_the_sent_copy() {
    let mut s = sample_session("sent-rules");
    // Sent looked at once: what's there already isn't new.
    s.apply(Event::FolderChanged { account: "sample".into(), folder: "Sent".into() });
    let sent = json!({"rule": {"name": "Zoe's", "sent": true, "conditions": [{"if": "to", "value": "zoe@"}],
        "actions": [{"do": "categorize", "value": "Work"}, {"do": "moveTo", "value": "Projects"}]}});
    s.run("rules.add", &sent).unwrap();
    // An Inbox rule from Zoe: never on mail sent to her.
    s.run("rules.add", &json!({"rule": {"name": "From Zoe", "conditions": [{"if": "anyText", "value": "zoe@"}], "actions": [{"do": "flag"}]}}))
        .unwrap();
    s.take_new_mail();
    sent_copy(&mut s, 900, ("Zoe Park", "zoe@studio.example"), "Cut list for Zoe");
    sent_copy(&mut s, 901, ("Sam Okafor", "sam@studio.example"), "Lunch, Sam?");
    assert!(!subjects(&mut s, "Sent").contains(&"Cut list for Zoe".to_string()), "filed away");
    assert!(subjects(&mut s, "Sent").contains(&"Lunch, Sam?".to_string()), "not to Zoe: stays");
    let filed = s.folder_state("sample", "Projects").messages.iter().find(|m| m.subject == "Cut list for Zoe").cloned().expect("in Projects");
    assert!(filed.flags.has("$label2") && !filed.flags.flagged, "the sent rule's category, not the Inbox rule's flag");
    assert!(s.take_new_mail().is_empty(), "mail sent isn't announced");

    // Mail from Zoe arriving: the Inbox's rule, not the one for mail sent.
    let mut m = mailcraft_model::Summary::clone(&s.store.as_ref().unwrap().load_folder("sample", "INBOX").unwrap().messages[0]);
    m.key.uid = 950;
    m.subject = "Notes from Zoe".into();
    m.from = mailcraft_model::EmailAddress::new("Zoe Park", "zoe@studio.example");
    m.to = vec![
        mailcraft_model::EmailAddress::new("Riley Moreno", "riley@studio.example"),
        mailcraft_model::EmailAddress::new("Zoe", "zoe@studio.example"),
    ];
    m.date = NOW;
    file_in(&mut s, m, None);
    let notes = s.folder_state("sample", "INBOX").messages.iter().find(|m| m.subject == "Notes from Zoe").cloned().expect("stays in the Inbox");
    assert!(notes.flags.flagged && !notes.flags.has("$label2"));
}

/// Mail put in Sent by hand wasn't sent: its rules leave it alone when the server shows it there.
/// Run now, a rule for mail sent runs on what's in Sent already.
#[test]
fn mail_moved_into_sent_is_left_and_run_now_looks_in_sent() {
    let mut s = Session::open(Some(temp("sent-rules-moved")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let folder = |path: &str, role| mailcraft_model::Folder { account: id.clone(), path: path.into(), role, selectable: true, ..Default::default() };
    s.apply(Event::Folders {
        account: id.clone(),
        folders: vec![folder("INBOX", FolderRole::Inbox), folder("Archive", FolderRole::Archive), folder("Sent", FolderRole::Sent)],
    });
    let store = s.store.clone().unwrap();
    let mail = |folder: &str, uid: u32| -> mailcraft_model::SharedSummary {
        mailcraft_model::Summary {
            key: mailcraft_model::MessageKey { account: id.clone(), folder: folder.into(), validity: 9, uid },
            subject: "Budget, dragged in".into(),
            message_id: "dragged@x.example".into(),
            to: vec![mailcraft_model::EmailAddress::new("Zoe", "zoe@x.example")],
            date: NOW - 3600,
            ..Default::default()
        }
        .into()
    };
    let save = |folder: &str, messages: Vec<mailcraft_model::SharedSummary>| {
        store.save_folder(&id, folder, &mailcraft_store::FolderState { validity: 9, uid_next: 10, messages, ..Default::default() }).unwrap();
    };
    save("Archive", vec![mail("Archive", 1)]);
    save("Sent", Vec::new());
    for f in ["INBOX", "Archive", "Sent"] {
        s.apply(Event::FolderChanged { account: id.clone(), folder: f.into() });
    }
    let rule = json!({"rule": {"name": "Away", "sent": true, "conditions": [{"if": "subject", "value": "budget"}], "actions": [{"do": "moveToRole", "value": "archive"}]}});
    s.run("rules.add", &rule).unwrap();
    s.run("folder.open", &json!({"account": id, "folder": "Archive"})).unwrap();
    s.selection = vec![mailcraft_model::MessageKey { account: id.clone(), folder: "Archive".into(), validity: 9, uid: 1 }];
    s.run("mail.move", &json!({"folder": "Sent"})).unwrap();
    s.take_jobs();
    // The server shows it in Sent under a number of its own.
    save("Archive", Vec::new());
    save("Sent", vec![mail("Sent", 7)]);
    for f in ["Archive", "Sent"] {
        s.apply(Event::FolderChanged { account: id.clone(), folder: f.into() });
    }
    let moves = |s: &mut Session| s.take_jobs().into_iter().filter(|j| matches!(j, Job::Apply { op: Op::Move { .. }, .. })).count();
    assert_eq!(moves(&mut s), 0, "not taken for mail sent");
    // Asked to run now: it does, in Sent.
    let r = s.run("rules.run", &json!({"index": 0, "inbox": true})).unwrap();
    assert_eq!(r["matched"], 1, "{r}");
    assert_eq!(moves(&mut s), 1);
}

/// A new mailbox has no Sent until its first copy makes one: what's in a folder at its first
/// look isn't new, yet the copy of a message sent from here is, and its rules run (GreenMail
/// showed both copies left in Sent).
#[test]
fn the_first_copy_in_a_new_sent_folder_has_its_rules() {
    let mut s = Session::open(Some(temp("sent-rules-first")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let folder = |path: &str, role| mailcraft_model::Folder { account: id.clone(), path: path.into(), role, selectable: true, ..Default::default() };
    s.apply(Event::Folders { account: id.clone(), folders: vec![folder("INBOX", FolderRole::Inbox), folder("Archive", FolderRole::Archive)] });
    let rule = json!({"rule": {"name": "Zoe's", "sent": true, "conditions": [{"if": "to", "value": "zoe@"}], "actions": [{"do": "moveToRole", "value": "archive"}]}});
    s.run("rules.add", &rule).unwrap();
    s.take_jobs();
    let mut sent_ids = Vec::new();
    for to in ["zoe@x.example", "sam@x.example"] {
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.update", &json!({"to": to, "subject": "Cut list", "body": "Hi"})).unwrap();
        s.run("compose.send", &json!({"allowEmptySubject": true, "checked": true})).unwrap();
        let raw = s.take_jobs().into_iter().find_map(|j| if let Job::Send { raw, .. } = j { Some(raw) } else { None }).expect("sent");
        sent_ids.push((to, mailcraft_mime::written_message_id(&raw)));
    }
    // Sent made by the first copy, both copies there at its first look.
    let copies: Vec<mailcraft_model::SharedSummary> = sent_ids
        .iter()
        .zip(1u32..)
        .map(|((to, mid), uid)| {
            mailcraft_model::Summary {
                key: mailcraft_model::MessageKey { account: id.clone(), folder: "Sent".into(), validity: 9, uid },
                subject: "Cut list".into(),
                message_id: mid.clone(),
                to: vec![mailcraft_model::EmailAddress::new("", *to)],
                date: NOW,
                ..Default::default()
            }
            .into()
        })
        .collect();
    s.store
        .as_ref()
        .unwrap()
        .save_folder(&id, "Sent", &mailcraft_store::FolderState { validity: 9, uid_next: 3, messages: copies, ..Default::default() })
        .unwrap();
    s.apply(Event::Folders {
        account: id.clone(),
        folders: vec![folder("INBOX", FolderRole::Inbox), folder("Archive", FolderRole::Archive), folder("Sent", FolderRole::Sent)],
    });
    s.apply(Event::FolderChanged { account: id.clone(), folder: "Sent".into() });
    let moved: Vec<Vec<u32>> = s
        .take_jobs()
        .into_iter()
        .filter_map(|j| if let Job::Apply { op: Op::Move { keys, .. }, .. } = j { Some(keys.iter().map(|k| k.uid).collect()) } else { None })
        .collect();
    assert_eq!(moved, [vec![1]], "Zoe's copy moved, Sam's left");
    // Looked at again: not moved twice.
    s.apply(Event::FolderChanged { account: id.clone(), folder: "Sent".into() });
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::Apply { op: Op::Move { .. }, .. })));
}

/// Discussion 565: a reply sent goes where the message it answers is, when that's a folder of
/// the user's own; one to mail in the Inbox, and a message that answers nothing, stay in Sent.
#[test]
fn a_reply_is_kept_with_the_message_it_answers() {
    let mut s = sample_session("replies-in-folder");
    s.apply(Event::FolderChanged { account: "sample".into(), folder: "Sent".into() });
    let base =
        |s: &Session, folder: &str| mailcraft_model::Summary::clone(&s.store.as_ref().unwrap().load_folder("sample", folder).unwrap().messages[0]);
    let mut m = base(&s, "INBOX");
    (m.key.folder, m.key.uid, m.message_id) = ("Projects".into(), 700, "kept@project.example".into());
    file_in(&mut s, m, None);
    let (inbox, project) = (base(&s, "INBOX"), base(&s, "Projects"));
    assert!(!inbox.message_id.is_empty() && !project.message_id.is_empty());
    let reply = |s: &mut Session, uid: u32, subject: &str, answers: &str| {
        let mut m = base(s, "INBOX");
        m.key.folder = "Sent".into();
        m.key.uid = uid;
        m.subject = subject.into();
        m.message_id = format!("{uid}@sent.example");
        m.in_reply_to = answers.into();
        m.flags.seen = true;
        m.date = NOW;
        file_in(s, m, None);
    };
    reply(&mut s, 910, "Before it's on", &project.message_id);
    assert!(subjects(&mut s, "Sent").contains(&"Before it's on".to_string()));
    s.run("options.repliesInFolder", &json!({"on": true})).unwrap();
    s.take_new_mail();
    reply(&mut s, 911, "To a project", &project.message_id);
    reply(&mut s, 912, "To the Inbox", &inbox.message_id);
    reply(&mut s, 913, "To nothing", "");
    reply(&mut s, 914, "To mail not here", "gone@nowhere.example");
    let left = subjects(&mut s, "Sent");
    for kept in ["Before it's on", "To the Inbox", "To nothing", "To mail not here"] {
        assert!(left.contains(&kept.to_string()), "{kept}: {left:?}");
    }
    assert!(!left.contains(&"To a project".to_string()), "{left:?}");
    assert!(subjects(&mut s, "Projects").contains(&"To a project".to_string()));
    assert!(s.take_new_mail().is_empty(), "not announced");
}

/// Issue #581: Gmail's archive is All Mail, which has what's in Sent already, so a reply isn't
/// moved there; an account that only sends through Gmail (its mail comes in with POP, or from
/// another server) has an archive as any other, and its replies go there.
#[test]
fn a_reply_to_archived_mail_goes_there_but_in_gmails_own_folders() {
    let at = |host: &str| mailcraft_model::ServerConfig { host: host.into(), port: 995, security: mailcraft_model::Security::Tls };
    for (name, imap, pop, moved) in
        [("gmail", "imap.gmail.com", None, false), ("pop", "", Some(at("pop.gmail.com")), true), ("elsewhere", "imap.studio.example", None, true)]
    {
        let mut s = sample_session(&format!("replies-archive-{name}"));
        s.apply(Event::FolderChanged { account: "sample".into(), folder: "Sent".into() });
        s.run("options.repliesInFolder", &json!({"on": true})).unwrap();
        let archive = s.account("sample").unwrap().folders.iter().find(|f| f.role == FolderRole::Archive).unwrap().path.clone();
        let mut m = mailcraft_model::Summary::clone(&s.store.as_ref().unwrap().load_folder("sample", "INBOX").unwrap().messages[0]);
        (m.key.folder, m.key.uid, m.message_id) = (archive, 700, "put-away@project.example".into());
        file_in(&mut s, m.clone(), None);
        let config = &mut s.accounts.iter_mut().find(|a| a.config.id == "sample").unwrap().config;
        config.imap = at(imap);
        config.pop = pop;
        config.smtp = at("smtp.gmail.com");
        s.take_new_mail();
        (m.key.folder, m.key.uid, m.message_id) = ("Sent".into(), 910, "910@sent.example".into());
        (m.subject, m.in_reply_to, m.date) = ("About that".into(), "put-away@project.example".into(), NOW);
        file_in(&mut s, m, None);
        assert_eq!(!subjects(&mut s, "Sent").contains(&"About that".to_string()), moved, "{name}");
    }
}
