//! Engine tests: the list, reading, changing and searching mail.

use super::*;

mod across;
mod big_moves;
mod conversations;
mod deferred;
mod echo;
mod follow_up;
mod kept_unread;
mod mark_all;
mod marks;
mod moving;
mod nav;
mod one_undo;
mod search;
mod search_big;
mod store_errors;
mod subject;

#[test]
fn sample_inbox_lists_newest_first_with_groups() {
    let s = sample_session("inbox");
    assert_eq!(s.view_title(), "Inbox");
    assert_eq!(s.list.len(), 7);
    assert_eq!(s.list[0].subject, "Re: Storyboard review on Thursday");
    let rows = s.rows();
    assert_eq!(rows[0], Row::Header("Today"));
    assert!(rows.contains(&Row::Header("Yesterday")));
    let inbox = s.account(sample::SAMPLE_ACCOUNT).unwrap().folder(FolderRole::Inbox).unwrap();
    assert_eq!((inbox.unread, inbox.total), (3, 7));
}

#[test]
fn open_marks_read_and_shows_text_and_attachments() {
    let mut s = sample_session("open");
    let k = key_of(&s, "Storyboard review on Thursday");
    s.run("list.open", &k).unwrap();
    let r = s.reading.clone().unwrap();
    let p = r.parsed.unwrap();
    assert!(p.text.contains("revised frames"));
    assert_eq!(p.attachments[0].name, "colour-key.png");
    assert!(r.thread.is_empty(), "one message shown, as the list isn't grouped by conversation (issue #1)");
    assert!(s.list.iter().find(|m| m.subject == "Storyboard review on Thursday").unwrap().flags.seen);
    // Persisted for local accounts.
    let st = s.store.as_ref().unwrap().load_folder(sample::SAMPLE_ACCOUNT, "INBOX").unwrap();
    assert!(st.messages.iter().find(|m| m.subject == "Storyboard review on Thursday").unwrap().flags.seen);
    let inbox = s.account(sample::SAMPLE_ACCOUNT).unwrap().folder(FolderRole::Inbox).unwrap();
    assert_eq!(inbox.unread, 2);
    // Counts survive a restart.
    let reopened = Session::open(Some(Store::open(s.store.as_ref().unwrap().root()).unwrap()), mailcraft_model::dates::Clock::new(NOW, 0));
    assert_eq!(reopened.account(sample::SAMPLE_ACCOUNT).unwrap().folder(FolderRole::Inbox).unwrap().unread, 2);
    let read = s.run("message.read", &json!({})).unwrap();
    assert_eq!(read["attachments"][0]["mime"], "image/png");
    let out = s.store.as_ref().unwrap().root().join("saved.png");
    s.run("attachment.save", &json!({"index": 0, "path": out.to_string_lossy()})).unwrap();
    assert_eq!(&std::fs::read(&out).unwrap()[..4], b"\x89PNG");
    // A picture that is one isn't marked as from the internet (Photos would ask before showing
    // it); the same bytes under a name another program opens are, so SmartScreen and Protected
    // View apply.
    if cfg!(windows) {
        assert!(std::fs::read_to_string(format!("{}:Zone.Identifier", out.display())).is_err(), "a picture isn't marked");
        let doc = s.store.as_ref().unwrap().root().join("saved.docx");
        s.run("attachment.save", &json!({"index": 0, "path": doc.to_string_lossy()})).unwrap();
        let zone = std::fs::read_to_string(format!("{}:Zone.Identifier", doc.display())).unwrap();
        assert!(zone.contains("ZoneId=3"), "{zone}");
    }
    // macOS' own mark on whatever is saved, for Gatekeeper to look at it.
    #[cfg(target_os = "macos")]
    {
        let mark = std::process::Command::new("/usr/bin/xattr").args(["-p", "com.apple.quarantine"]).arg(&out).output().unwrap();
        assert!(String::from_utf8_lossy(&mark.stdout).contains(";MailCraft;"), "{mark:?}");
    }
    // Saved to be opened by another app: never something that runs code.
    let exe = s.store.as_ref().unwrap().root().join("colour-key.png.exe");
    let refused = s.run("attachment.save", &json!({"index": 0, "path": exe.to_string_lossy(), "open": true}));
    assert!(matches!(refused, Err(CmdError::Disabled(_))), "{refused:?}");
    assert!(!exe.exists(), "not written");
    let png = s.store.as_ref().unwrap().root().join("to-open.png");
    // Opened again where an earlier copy was marked (an older MailCraft marked pictures, and
    // writing a file keeps its streams): the old mark goes, or Photos asks before showing it.
    if cfg!(windows) {
        std::fs::write(&png, b"old").unwrap();
        std::fs::write(format!("{}:Zone.Identifier", png.display()), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    }
    s.run("attachment.save", &json!({"index": 0, "path": png.to_string_lossy(), "open": true})).unwrap();
    if cfg!(windows) {
        assert!(std::fs::read_to_string(format!("{}:Zone.Identifier", png.display())).is_err(), "the earlier copy's mark is gone");
    }
    // Saved on purpose, any name is the user's call.
    s.run("attachment.save", &json!({"index": 0, "path": exe.to_string_lossy()})).unwrap();
    assert!(exe.exists());
}

#[test]
fn delete_archive_move_and_permanent_delete() {
    let mut s = sample_session("delete");
    let k = key_of(&s, "Sound mix, version 3");
    s.run("list.open", &k).unwrap();
    s.run("mail.delete", &json!({})).unwrap();
    assert!(!s.list.iter().any(|m| m.subject == "Sound mix, version 3"));
    // The next message opens without being marked read.
    assert!(s.reading.is_some());
    s.run("folder.open", &json!({"account": "sample", "folder": "Trash"})).unwrap();
    assert_eq!(s.list.len(), 1);
    let k = key_of(&s, "Sound mix, version 3");
    s.run("list.select", &k).unwrap();
    s.run("mail.delete", &json!({})).unwrap();
    assert!(s.list.is_empty(), "deleting in Deleted Items is permanent");

    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let k = key_of(&s, "Character turnarounds");
    s.run("list.select", &k).unwrap();
    s.run("mail.archive", &json!({})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Archive"})).unwrap();
    assert!(s.list.iter().any(|m| m.subject == "Character turnarounds"));
    let moved = s.list.iter().find(|m| m.subject == "Character turnarounds").unwrap();
    assert!(s.store.as_ref().unwrap().has_body(&moved.key), "the source moves with the message");

    let k = key_of(&s, "Kick-off notes");
    s.run("list.select", &k).unwrap();
    s.run("mail.move", &json!({"folder": "Projects/Short film"})).unwrap();
    assert!(s.run("mail.move", &json!({"folder": "Nowhere"})).is_err());
    s.run("folder.open", &json!({"account": "sample", "folder": "Projects/Short film"})).unwrap();
    assert_eq!(s.list.len(), 3);
}

/// Issue #1: a message's whole conversation showed above it in the reading pane though the
/// list wasn't grouped by conversation; as Outlook, it shows only while grouped, and turning
/// conversations on or off changes the open message at once.
#[test]
fn the_conversation_shows_above_a_message_only_when_grouped() {
    let mut s = sample_session("conversation-pane");
    assert!(!s.prefs.conversations);
    let k = key_of(&s, "Storyboard review on Thursday");
    s.run("list.open", &k).unwrap();
    assert!(s.reading.as_ref().unwrap().thread.is_empty());
    s.run("view.conversations", &json!({"on": true})).unwrap();
    assert_eq!(s.reading.as_ref().unwrap().thread.len(), 2, "the reply joins the conversation");
    // Arranged by something other than date, conversations still show above the message.
    s.run("view.arrange", &json!({"by": "from"})).unwrap();
    s.run("list.open", &k).unwrap();
    assert_eq!(s.reading.as_ref().unwrap().thread.len(), 2);
    s.run("view.conversations", &json!({"on": false})).unwrap();
    assert!(s.reading.as_ref().unwrap().thread.is_empty());
}

#[test]
fn folders_create_rename_move_delete_and_favorites() {
    let mut s = sample_session("folders");
    let a = sample::SAMPLE_ACCOUNT;
    let paths = |s: &Session| s.account(a).unwrap().folders.iter().map(|f| f.path.clone()).collect::<Vec<_>>();
    // Default favorites: Inbox, Sent Items, Drafts.
    assert_eq!(s.favorites().len(), 3);

    s.run("folder.create", &json!({"name": "Clients"})).unwrap();
    assert!(s.folder(a, "Clients").is_some());
    assert!(matches!(s.run("folder.create", &json!({"name": "Clients"})), Err(CmdError::Params(_))), "no duplicates");
    assert!(s.run("folder.create", &json!({"name": "a/b"})).is_err(), "no delimiters in names");
    s.run("folder.create", &json!({"name": "Café Acme", "parent": "Clients"})).unwrap();
    let acme = "Clients/Caf&AOk- Acme";
    assert!(s.folder(a, acme).is_some(), "{:?}", paths(&s));
    assert_eq!(s.folder(a, acme).unwrap().display_name(), "Café Acme");

    // File a message there, then rename the parent: the folder, its mail and the view follow.
    let k = key_of(&s, "Character turnarounds");
    s.run("list.select", &k).unwrap();
    s.run("mail.move", &json!({"folder": acme})).unwrap();
    s.run("folder.open", &json!({"account": a, "folder": acme})).unwrap();
    assert_eq!(s.list.len(), 1);
    s.run("folder.favorite", &json!({"folder": "Clients"})).unwrap();
    assert_eq!(s.favorites().len(), 4);
    s.run("folder.rename", &json!({"folder": "Clients", "name": "Customers"})).unwrap();
    let acme = "Customers/Caf&AOk- Acme";
    assert_eq!(s.view, View::Folder { account: a.into(), folder: acme.into() });
    assert_eq!(s.list.len(), 1, "the mail moved with the folder");
    assert!(s.favorites().iter().any(|f| f.folder == "Customers"), "favorites follow a rename");
    assert!(s.store.as_ref().unwrap().has_body(&s.list[0].key));

    // Move to the top level, and back inside; never into itself.
    s.run("folder.move", &json!({"folder": acme})).unwrap();
    assert!(s.folder(a, "Caf&AOk- Acme").is_some());
    assert!(s.run("folder.move", &json!({"folder": "Customers", "parent": "Customers"})).is_err());
    // Special folders stay put.
    assert!(s.run("folder.rename", &json!({"folder": "INBOX", "name": "x"})).is_err());
    assert!(s.run("folder.delete", &json!({"folder": "Sent"})).is_err());

    // Deleting goes to Deleted Items first, then for good.
    s.run("folder.delete", &json!({"folder": "Caf&AOk- Acme"})).unwrap();
    assert!(s.folder(a, "Trash/Caf&AOk- Acme").is_some(), "{:?}", paths(&s));
    s.run("folder.open", &json!({"account": a, "folder": "Trash/Caf&AOk- Acme"})).unwrap();
    s.run("folder.delete", &json!({"folder": "Trash/Caf&AOk- Acme"})).unwrap();
    assert!(s.folder(a, "Trash/Caf&AOk- Acme").is_none());
    assert_ne!(s.view, View::Folder { account: a.into(), folder: "Trash/Caf&AOk- Acme".into() }, "the view leaves a deleted folder");

    // Changes persist.
    let root = s.store.as_ref().unwrap().root().to_path_buf();
    let s2 = Session::open(Some(Store::open(&root).unwrap()), mailcraft_model::dates::Clock::new(NOW, 0));
    assert!(s2.folder(a, "Customers").is_some());
    assert!(s2.folder(a, "Clients").is_none());
}

#[test]
fn remote_folder_changes_are_queued_as_jobs() {
    let store = temp("remote-folders");
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let f = |p: &str, role| mailcraft_model::Folder {
        account: id.clone(),
        path: p.into(),
        delimiter: Some('.'),
        role,
        selectable: true,
        ..Default::default()
    };
    // A server that keeps every folder under INBOX.
    s.apply(Event::Folders { account: id.clone(), folders: vec![f("INBOX", FolderRole::Inbox), f("INBOX.Trash", FolderRole::Trash)] });
    s.take_jobs();
    s.run("folder.create", &json!({"name": "Plans"})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Apply { op: Op::CreateFolder { path }, .. }] if path == "INBOX.Plans"));
    s.run("folder.delete", &json!({"folder": "INBOX.Plans"})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Apply { op: Op::RenameFolder { to, .. }, .. }] if to == "INBOX.Trash.Plans"));
    s.run("folder.delete", &json!({"folder": "INBOX.Trash.Plans"})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Apply { op: Op::DeleteFolder { path }, .. }] if path == "INBOX.Trash.Plans"));
}

/// A folder of a shared mailbox stays in its mailbox: it can't be moved into the account's
/// own folders (nor one of those into it — the server refuses the move and the folder would
/// come back at the next sync), and deleted, it goes to that mailbox's Deleted Items, not the
/// account's.
#[test]
fn a_shared_mailboxs_folder_stays_in_its_mailbox() {
    let store = temp("shared-folder-moves");
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let own = |p: &str, role| mailcraft_model::Folder {
        account: id.clone(),
        path: p.into(),
        delimiter: Some('/'),
        role,
        selectable: true,
        ..Default::default()
    };
    let shared = |p: &str, there: FolderRole| mailcraft_model::Folder {
        account: id.clone(),
        path: p.into(),
        delimiter: Some('/'),
        mailbox: Some("sales@contoso.example".into()),
        mailbox_role: there,
        selectable: true,
        ..Default::default()
    };
    // The mailbox's folder on top, its folders under it, as the listing says them.
    s.apply(Event::Folders {
        account: id.clone(),
        folders: vec![
            own("INBOX", FolderRole::Inbox),
            own("Trash", FolderRole::Trash),
            own("Work", FolderRole::Other),
            shared("sales@contoso.example", FolderRole::Other),
            shared("sales@contoso.example/Deleted Items", FolderRole::Trash),
            shared("sales@contoso.example/Inbox", FolderRole::Inbox),
            shared("sales@contoso.example/Planning", FolderRole::Other),
        ],
    });
    s.take_jobs();

    // Between the mailboxes is refused, either way.
    assert!(s.run("folder.move", &json!({"account": id, "folder": "sales@contoso.example/Planning", "parent": "Work"})).is_err());
    assert!(s.run("folder.move", &json!({"account": id, "folder": "Work", "parent": "sales@contoso.example/Planning"})).is_err());
    // To the top means the account's top for the account's own folders, refused for the shared
    // mailbox's; within the shared mailbox works.
    assert!(s.run("folder.move", &json!({"account": id, "folder": "Work"})).is_ok());
    assert!(s.run("folder.move", &json!({"account": id, "folder": "sales@contoso.example/Planning"})).is_err());
    s.run("folder.create", &json!({"account": id, "name": "Notes", "parent": "sales@contoso.example/Planning"})).unwrap();
    s.run("folder.move", &json!({"account": id, "folder": "sales@contoso.example/Planning/Notes", "parent": "sales@contoso.example"})).unwrap();
    assert!(s.folder(&id, "sales@contoso.example/Notes").is_some());

    // Deleted, the folder waits in that mailbox's Deleted Items.
    s.run("folder.delete", &json!({"account": id, "folder": "sales@contoso.example/Notes"})).unwrap();
    assert!(
        s.folder(&id, "sales@contoso.example/Deleted Items/Notes").is_some(),
        "{:?}",
        s.account(&id).unwrap().folders.iter().map(|f| f.path.clone()).collect::<Vec<_>>()
    );
    assert!(s.folder(&id, "Trash/Notes").is_none());
}

#[test]
fn messages_open_in_windows_of_their_own() {
    let mut s = sample_session("windows");
    let k = s.list.iter().find(|m| !m.flags.seen).map(|m| m.key.clone()).unwrap();
    s.run("message.popOut", &json!({"key": k.to_id()})).unwrap();
    s.run("message.popOut", &json!({"key": k.to_id()})).unwrap();
    assert_eq!(s.windows.len(), 1, "opening again doesn't add a window");
    assert!(s.windows[0].parsed.is_some(), "cached: shown at once");
    assert!(s.summary(&k).unwrap().flags.seen, "opening marks it read");
    assert!(s.reading.is_none(), "the reading pane is left alone");
    // Not downloaded yet: fetched, then filled in when it arrives.
    let k2 = s.list.iter().find(|m| m.key != k).map(|m| m.key.clone()).unwrap();
    s.store.as_ref().unwrap().remove_body(&k2);
    s.run("message.popOut", &json!({"key": k2.to_id()})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::FetchBody { key } if *key == k2)));
    assert!(s.windows[1].parsed.is_none());
    s.apply(Event::Body {
        key: k2.clone(),
        raw: b"Subject: Arrived

hi
"
        .to_vec(),
    });
    assert_eq!(s.windows[1].parsed.as_ref().unwrap().subject, "Arrived");
    s.run("message.closeWindow", &json!({"key": k.to_id()})).unwrap();
    assert_eq!(s.windows.len(), 1);
    // The focused message without a key; and never more than a handful of windows.
    let keys: Vec<mailcraft_model::MessageKey> = s.list.iter().map(|m| m.key.clone()).collect();
    for k in &keys {
        s.run("list.select", &json!({"key": k.to_id()})).unwrap();
        s.run("message.popOut", &json!({})).unwrap();
    }
    assert_eq!(s.windows.len(), keys.len().min(crate::session::MAX_WINDOWS));
}

/// "Everything with them…" lists mail from every folder; one of them clicked while
/// another folder is shown opens in its window, not refused as not in the list (#547). A key no
/// folder holds is still refused.
#[test]
fn a_message_from_another_folder_opens_in_its_window() {
    let mut s = sample_session("window-other-folder");
    assert_eq!(s.view_title(), "Inbox");
    let k = s.folder_state("sample", "Sent").messages.first().map(|m| m.key.clone()).unwrap();
    assert!(s.summary(&k).is_none(), "not in the list shown");
    s.run("message.popOut", &json!({"key": k.to_id()})).unwrap();
    assert_eq!(s.windows.len(), 1);
    assert_eq!(s.windows[0].key, k);
    let mut gone = k.clone();
    gone.uid = u32::MAX;
    assert!(s.run("message.popOut", &json!({"key": gone.to_id()})).is_err());
    assert_eq!(s.windows.len(), 1);
}

/// A message waiting in the reading pane and in a window of its own is parsed once when it
/// comes, both showing that one parse (each frame copies it for nothing); a reply quotes a copy
/// of its own, the one shown left as it was.
#[test]
fn a_message_shown_twice_is_parsed_once() {
    use std::sync::Arc;
    let mut s = sample_session("parsed-once");
    let k = s.list.first().map(|m| m.key.clone()).unwrap();
    s.store.as_ref().unwrap().remove_body(&k);
    s.run("list.open", &json!({"key": k.to_id()})).unwrap();
    s.run("message.popOut", &json!({"key": k.to_id()})).unwrap();
    assert!(s.reading.as_ref().unwrap().parsed.is_none() && s.windows[0].parsed.is_none());
    s.apply(Event::Body { key: k.clone(), raw: b"From: Ana <ana@posteo.example>\r\nSubject: Twice\r\n\r\nhi\r\n".to_vec() });
    let pane = s.reading.as_ref().unwrap().parsed.clone().unwrap();
    let window = s.windows[0].parsed.clone().unwrap();
    assert!(Arc::ptr_eq(&pane, &window), "one parse");
    assert_eq!(pane.subject, "Twice");
    s.run("mail.reply", &json!({})).unwrap();
    assert!(s.compose.as_ref().is_some_and(|c| c.subject.contains("Twice")));
    assert!(Arc::ptr_eq(s.reading.as_ref().unwrap().parsed.as_ref().unwrap(), &pane), "the one shown is left as it was");
    assert_eq!(*pane, *window);
}

#[test]
fn mailbox_settings_commands() {
    // Emptying Deleted Items (the sample mailbox: straight to the cache).
    let mut s = sample_session("mailbox");
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let first = s.list[0].key.clone();
    s.run("list.select", &json!({"key": first.to_id()})).unwrap();
    s.run("mail.delete", &json!({})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Trash"})).unwrap();
    assert!(!s.list.is_empty());
    // Delete All elsewhere moves everything to Deleted Items, as Outlook's.
    let inbox = s.store.as_ref().unwrap().load_folder("sample", "INBOX").unwrap().messages.len();
    let moved = s.run("folder.empty", &json!({"account": "sample", "folder": "INBOX"})).unwrap()["moved"].as_u64().unwrap();
    assert!(inbox > 0 && moved == u64::try_from(inbox).unwrap());
    assert!(s.store.as_ref().unwrap().load_folder("sample", "INBOX").unwrap().messages.is_empty());
    s.run("folder.open", &json!({"account": "sample", "folder": "Trash"})).unwrap();
    assert!(s.list.len() > inbox);
    s.run("folder.empty", &json!({"account": "sample", "role": "trash"})).unwrap();
    assert!(s.list.is_empty() && s.store.as_ref().unwrap().load_folder("sample", "Trash").unwrap().messages.is_empty());
    assert!(s.run("account.mailbox", &json!({"account": "sample"})).unwrap()["cached"].as_u64().unwrap() > 0);
    assert!(s.run("account.setVacation", &json!({"account": "sample", "text": "x"})).is_err(), "no server");
    assert!(s.run("account.update", &json!({"account": "sample", "imapHost": "x"})).is_err());
    drop(s);

    // A server account: replies, quota and settings go through jobs and events.
    let mut s = Session::open(Some(temp("mailbox-remote")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    assert_eq!(s.run("account.vacation", &json!({"account": id})).unwrap()["pending"], true);
    assert!(matches!(s.take_jobs().as_slice(), [Job::GetVacation { .. }]));
    s.apply(Event::Vacation { account: id.clone(), vacation: None, error: Some("no ManageSieve".into()) });
    assert_eq!(s.run("account.vacation", &json!({"account": id, "refresh": false})).unwrap()["error"], "no ManageSieve");
    for bad in [
        json!({"text": "x", "from": "tomorrow"}),
        json!({"text": "x", "from": "2026-10-20", "until": "2026-10-19"}),
        json!({"enabled": true, "text": " "}),
    ] {
        let mut p = bad.clone();
        p["account"] = json!(id);
        assert!(s.run("account.setVacation", &p).is_err(), "{bad}");
    }
    s.run("account.setVacation", &json!({"account": id, "subject": "Away", "text": "Back Monday", "until": "2026-10-20"})).unwrap();
    assert!(
        matches!(s.take_jobs().as_slice(), [Job::SetVacation { vacation, .. }] if vacation.enabled && vacation.until.as_deref() == Some("2026-10-20"))
    );
    let v = mailcraft_model::job::Vacation { enabled: true, text: "Back Monday".into(), ..Default::default() };
    s.apply(Event::Vacation { account: id.clone(), vacation: Some(v.clone()), error: Some("refused".into()) });
    assert_eq!(s.run("account.vacation", &json!({"account": id, "refresh": false})).unwrap()["vacation"]["text"], "Back Monday");
    assert!(s.notices.last().is_some_and(|n| n.error && n.text.contains("refused")));
    s.apply(Event::Quota { account: id.clone(), used: 5 << 20, limit: 1 << 30 });
    assert_eq!(s.run("account.mailbox", &json!({"account": id})).unwrap()["quota"]["used"], 5 << 20);
    // Server settings: a change reconnects; JMAP replaces IMAP and back.
    s.run("account.update", &json!({"account": id, "imapHost": "imap.example.org", "imapPort": 993, "name": "Zoe"})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { account, .. }] if account.imap.host == "imap.example.org" && account.name == "Zoe"));
    s.run("account.update", &json!({"account": id, "jmap": "https://api.example.org/jmap/session"})).unwrap();
    assert!(s.account(&id).unwrap().config.jmap.is_some());
    s.run("account.update", &json!({"account": id, "jmap": null})).unwrap();
    assert!(s.account(&id).unwrap().config.jmap.is_none());
    assert!(s.run("account.update", &json!({"account": id, "imapHost": "bad host"})).is_err());
}

#[test]
fn web_pictures_load_only_when_asked() {
    let (mut s, id) = server_account("pictures", json!({"email": "zoe@example.org", "password": "pw"}), &[("INBOX", FolderRole::Inbox)]);
    let store = s.store.clone().unwrap();
    let key = |uid| mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid };
    let msgs = vec![
        mailcraft_model::Summary { key: key(1), subject: "News".into(), date: NOW, ..Default::default() },
        mailcraft_model::Summary { key: key(2), subject: "More".into(), date: NOW - 1, ..Default::default() },
    ];
    store
        .save_folder(
            &id,
            "INBOX",
            &mailcraft_store::FolderState {
                validity: 1,
                uid_next: 3,
                highest_modseq: 0,
                messages: msgs.into_iter().map(Into::into).collect(),
                window: 0,
            },
        )
        .unwrap();
    let html = |n: u32| {
        format!(
            "From: Shop <news@shop.example>\r\nSubject: n\r\nContent-Type: text/html\r\n\r\n<p>Sale</p><img src=\"https://cdn.shop.example/{n}.png\">"
        )
    };
    store.write_body(&key(1), html(1).as_bytes()).unwrap();
    store.write_body(&key(2), html(2).as_bytes()).unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    s.take_jobs();
    s.run("list.open", &json!({"key": key(1).to_id()})).unwrap();
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FetchUrl { .. })), "nothing loads by itself");
    assert!(!s.pictures_allowed());
    assert_eq!(s.remote_pictures(), vec!["https://cdn.shop.example/1.png".to_string()]);
    s.run("message.showPictures", &json!({})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::FetchUrl { url }] if url == "https://cdn.shop.example/1.png"));
    s.apply(Event::Fetched { url: "https://cdn.shop.example/1.png".into(), data: Some(vec![1, 2]), error: None });
    assert!(matches!(s.pictures.get("https://cdn.shop.example/1.png"), Some(crate::Picture::Ready(_))));
    // Once only: the next message from the sender still asks…
    s.run("list.open", &json!({"key": key(2).to_id()})).unwrap();
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FetchUrl { .. })));
    // …until the sender is trusted; then pictures load on opening, and blocking stops that.
    s.run("message.showPictures", &json!({"always": true})).unwrap();
    s.take_jobs();
    s.run("list.open", &json!({"key": key(1).to_id()})).unwrap();
    assert!(s.pictures_allowed());
    s.run("message.blockPictures", &json!({})).unwrap();
    assert!(!s.pictures_allowed());
    // Told to load them unless a message looks suspicious: the server's word on who sent it.
    s.run("view.autoPictures", &json!({"on": true})).unwrap();
    s.run("list.open", &json!({"key": key(1).to_id()})).unwrap();
    assert!(!s.pictures_allowed(), "nothing says who sent it");
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FetchUrl { .. })));
    let mail = |result: &str| {
        format!(
            "Authentication-Results: mx.studio.example; dmarc={result} header.from=shop.example\r\nFrom: Shop <news@shop.example>\r\nSubject: n\r\nContent-Type: text/html\r\n\r\n<p>Sale</p><img src=\"https://cdn.shop.example/1.png\">"
        )
    };
    let store = s.store.clone().unwrap();
    store.write_body(&key(1), mail("fail").as_bytes()).unwrap();
    s.run("list.open", &json!({"key": key(2).to_id()})).unwrap();
    s.run("list.open", &json!({"key": key(1).to_id()})).unwrap();
    assert!(!s.pictures_allowed(), "failed");
    store.write_body(&key(1), mail("pass").as_bytes()).unwrap();
    s.apply(Event::Body { key: key(1), raw: mail("pass").into_bytes() });
    assert!(s.pictures_allowed(), "confirmed");
    assert!(s.pictures_load_alone());
    s.prefs.blocked_senders.insert("news@shop.example".into());
    assert!(!s.pictures_load_alone(), "a blocked sender");
    s.prefs.blocked_senders.clear();
    assert!(s.pictures_load_alone());
    // In Junk: it asks, whoever sent it.
    let junk = mailcraft_model::Folder { account: id.clone(), path: "INBOX".into(), role: FolderRole::Junk, selectable: true, ..Default::default() };
    s.apply(Event::Folders { account: id.clone(), folders: vec![junk] });
    assert!(!s.pictures_load_alone(), "in Junk");
    s.run("view.autoPictures", &json!({"on": false})).unwrap();
    assert!(!s.pictures_allowed(), "off again: it asks");
    // Issue #276: every message's, looking suspicious or not, but Junk's and blocked senders'.
    store.write_body(&key(1), mail("fail").as_bytes()).unwrap();
    s.apply(Event::Body { key: key(1), raw: mail("fail").into_bytes() });
    s.run("view.webPictures", &json!({"load": "always"})).unwrap();
    assert!(s.prefs.auto_pictures && s.prefs.all_pictures);
    assert!(!s.pictures_allowed(), "in Junk: it asks");
    let inbox =
        mailcraft_model::Folder { account: id.clone(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
    s.apply(Event::Folders { account: id.clone(), folders: vec![inbox] });
    assert!(s.pictures_allowed(), "failed, and shown all the same");
    s.prefs.blocked_senders.insert("news@shop.example".into());
    assert!(!s.pictures_allowed(), "a blocked sender's ask");
    s.prefs.blocked_senders.clear();
    s.run("view.webPictures", &json!({"load": "safe"})).unwrap();
    assert!(!s.pictures_allowed(), "unless suspicious: failed, so it asks");
    s.run("view.webPictures", &json!({"load": "ask"})).unwrap();
    assert!(!s.prefs.auto_pictures && !s.prefs.all_pictures);
    assert!(s.run("view.webPictures", &json!({"load": "sometimes"})).is_err());
}

#[test]
fn only_mail_that_arrives_later_is_announced() {
    let (mut s, id) = server_account("notify", json!({"email": "zoe@example.org", "password": "pw"}), &[("INBOX", FolderRole::Inbox)]);
    let store = s.store.clone().unwrap();
    let m = |uid: u32, seen: bool, age: i64| mailcraft_model::Summary {
        key: mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 9, uid },
        subject: format!("m{uid}"),
        date: NOW - age,
        flags: mailcraft_model::Flags { seen, ..Default::default() },
        ..Default::default()
    };
    let save = |msgs: Vec<mailcraft_model::Summary>| {
        store
            .save_folder(
                &id,
                "INBOX",
                &mailcraft_store::FolderState {
                    validity: 9,
                    uid_next: 99,
                    highest_modseq: 0,
                    messages: msgs.into_iter().map(Into::into).collect(),
                    window: 0,
                },
            )
            .unwrap();
    };
    // The first sync's backlog is not news.
    save(vec![m(2, false, 60), m(1, false, 120)]);
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert!(s.take_new_mail().is_empty());
    // Then: one new unread, one new but already read elsewhere, one old one finally synced.
    save(vec![m(5, false, 10), m(4, true, 20), m(3, false, 5 * 86_400), m(2, false, 60), m(1, false, 120)]);
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    let news: Vec<String> = s.take_new_mail().into_iter().map(|m| m.subject).collect();
    assert_eq!(news, vec!["m5".to_string()]);
    assert!(s.take_new_mail().is_empty(), "announced once");
    // Counted on the taskbar till a window is used, or it's read elsewhere (issue #542).
    assert_eq!(s.came_in(), 1, "not the backlog, nor the read or old one");
    save(vec![m(7, false, 5), m(5, true, 10), m(2, false, 60), m(1, false, 120)]);
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert_eq!(s.came_in(), 1, "7 came, 5 was read elsewhere");
    s.window_used();
    assert_eq!(s.came_in(), 0);
    s.take_new_mail();
    // Switched off: nothing.
    s.run("view.notifications", &json!({"on": false})).unwrap();
    save(vec![m(8, false, 1), m(7, false, 10)]);
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert!(s.take_new_mail().is_empty());
    assert_eq!(s.came_in(), 0);
}

/// A new account whose Inbox was empty at its first sync: nothing said the Inbox changed, so
/// its first message was taken for the backlog (not announced; no rules, no invitation into the
/// calendar). Synced in full, the empty Inbox is marked.
#[test]
fn the_first_message_of_an_empty_inbox_is_new() {
    let (mut s, id) = server_account("notify-empty", json!({"email": "zoe@example.org", "password": "pw"}), &[("INBOX", FolderRole::Inbox)]);
    let store = s.store.clone().unwrap();
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Online { at: NOW } });
    let m = mailcraft_model::Summary {
        key: mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 9, uid: 1 },
        subject: "first".into(),
        date: NOW,
        ..Default::default()
    };
    store
        .save_folder(&id, "INBOX", &mailcraft_store::FolderState { validity: 9, uid_next: 2, highest_modseq: 0, messages: vec![m.into()], window: 0 })
        .unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert_eq!(s.take_new_mail().into_iter().map(|m| m.subject).collect::<Vec<_>>(), ["first"]);
}

/// A server that numbers an Inbox again (a new UIDVALIDITY: the cache is dropped and synced
/// again) brings the same mail under new numbers: none of it arrived, whatever its number, and
/// what comes after it did.
#[test]
fn an_inbox_numbered_again_brings_no_new_mail() {
    let (mut s, id) = server_account("notify-renumbered", json!({"email": "zoe@example.org", "password": "pw"}), &[("INBOX", FolderRole::Inbox)]);
    let store = s.store.clone().unwrap();
    let state = |validity: u32, uids: std::ops::RangeInclusive<u32>| {
        let messages = uids
            .map(|uid| {
                let key = mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity, uid };
                mailcraft_model::Summary { key, subject: format!("{validity}/{uid}"), date: NOW, ..Default::default() }.into()
            })
            .collect();
        mailcraft_store::FolderState { validity, uid_next: 0, highest_modseq: 0, messages, window: 0 }
    };
    store.save_folder(&id, "INBOX", &state(9, 1..=3)).unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert!(s.take_new_mail().is_empty(), "the first look is the backlog");
    store.save_folder(&id, "INBOX", &state(10, 1..=20)).unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert!(s.take_new_mail().is_empty(), "numbered again, nothing arrived");
    store.save_folder(&id, "INBOX", &state(10, 1..=21)).unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert_eq!(s.take_new_mail().into_iter().map(|m| m.subject).collect::<Vec<_>>(), ["10/21"]);
}

#[test]
fn recipients_are_suggested_from_mail_seen() {
    let mut s = sample_session("contacts");
    let r = s.run("contacts.suggest", &json!({"query": "zo"})).unwrap();
    assert_eq!(r[0]["email"], "zoe@studio.example");
    assert_eq!(r[0]["address"], "Zoe Park <zoe@studio.example>");
    // Someone you wrote to (the print shop, in Sent Items) is suggested by any part of the name.
    let r = s.run("contacts.suggest", &json!({"query": "shop"})).unwrap();
    assert_eq!(r[0]["email"], "orders@printshop.example");
    assert!(r[0]["sent"].as_u64().unwrap() >= 1);
    // Your own address isn't.
    assert_eq!(s.run("contacts.suggest", &json!({"query": "riley"})).unwrap().as_array().unwrap().len(), 0);
    assert!(s.run("contacts.suggest", &json!({})).is_err());
}

/// A folder made in the Inbox shows under it, as Outlook shows one.
#[test]
fn a_folder_made_in_the_inbox_shows_under_it() {
    let mut s = sample_session("subfolder");
    let r = s.run("folder.create", &json!({"account": "sample", "parent": "INBOX", "name": "Clients"})).unwrap();
    let path = r["created"].as_str().unwrap().to_string();
    let order: Vec<String> = s.account("sample").unwrap().folders.iter().map(|f| f.path.clone()).collect();
    let inbox = order.iter().position(|p| p == "INBOX").unwrap();
    assert_eq!(order.get(inbox + 1), Some(&path), "right under the Inbox: {order:?}");
    assert_eq!(s.folder("sample", &path).map(mailcraft_model::Folder::depth), Some(1));
}

#[test]
fn the_samples_office_files_read_as_documents() {
    use mailcraft_mime::office::{Block, Preview, preview};
    let Some(Preview::Document(b)) = preview("order-4471.docx", "", &sample::sample_docx()) else { panic!("not a document") };
    assert!(matches!(&b[0], Block::Paragraph { heading: true, .. }));
    assert!(b.iter().any(|x| matches!(x, Block::Table(rows) if rows.len() == 3 && rows[1][1] == "A2")));
    let Some(Preview::Workbook(sheets)) = preview("order-4471.xlsx", "", &sample::sample_xlsx()) else { panic!("not a workbook") };
    assert_eq!(sheets[0].0, "Order 4471");
    assert_eq!(sheets[0].1[3], vec!["Total".to_string(), String::new(), String::new(), "802.5".into()]);
}

/// Issue #1: the reading pane marks mail read as Outlook's Reading Pane options say: when shown
/// (after a wait), once another message is chosen, or not at all; a message opened in its own
/// window (a double-click) is always read.
#[test]
fn the_reading_pane_marks_mail_read_as_chosen() {
    let mut s = sample_session("read-options");
    let unread: Vec<mailcraft_model::MessageKey> = s.list.iter().take(4).map(|m| m.key.clone()).collect();
    assert_eq!(unread.len(), 4, "the sample has mail");
    s.selection = unread.clone();
    s.run("mail.markUnread", &json!({})).unwrap();
    let seen = |s: &Session, k: &mailcraft_model::MessageKey| s.summary(k).is_some_and(|m| m.flags.seen);
    // After a wait: not read until its time, and not at all when left before.
    s.run("view.readingOptions", &json!({"when": "shown", "after": 3})).unwrap();
    s.open_message(&unread[0]);
    assert!(!seen(&s, &unread[0]));
    s.open_message(&unread[1]);
    s.clock.now += 5;
    s.tick();
    assert!(!seen(&s, &unread[0]), "left before its time");
    s.open_message(&unread[1]);
    s.clock.now += 3;
    s.tick();
    assert!(seen(&s, &unread[1]), "read once shown long enough");
    // Once another is chosen.
    s.run("view.readingOptions", &json!({"when": "left"})).unwrap();
    s.open_message(&unread[2]);
    assert!(!seen(&s, &unread[2]));
    s.open_message(&unread[3]);
    assert!(seen(&s, &unread[2]) && !seen(&s, &unread[3]));
    // Not in the pane at all: only a double-click (its own window) marks it.
    s.run("view.readingOptions", &json!({"markRead": false})).unwrap();
    s.open_message(&unread[0]);
    assert!(!seen(&s, &unread[0]));
    s.run("message.popOut", &json!({"key": unread[0].to_id()})).unwrap();
    assert!(seen(&s, &unread[0]), "opened in its own window");
    // The reading pane off: chosen (clicked, or passed over with the arrow keys) isn't shown, so
    // isn't read, whatever the options say (#146); its own window still reads it.
    s.run("view.readingOptions", &json!({"markRead": true, "when": "shown", "after": 0})).unwrap();
    s.run("view.readingPane", &json!({"value": "off"})).unwrap();
    s.selection = vec![unread[1].clone(), unread[3].clone()];
    s.run("mail.markUnread", &json!({})).unwrap();
    s.open_message(&unread[1]);
    s.open_message(&unread[3]);
    s.clock.now += 60;
    s.tick();
    assert!(!seen(&s, &unread[1]) && !seen(&s, &unread[3]), "not shown, not read");
    s.run("message.popOut", &json!({"key": unread[1].to_id()})).unwrap();
    assert!(seen(&s, &unread[1]), "opened in its own window");
    s.run("view.readingPane", &json!({"value": "right"})).unwrap();
    s.open_message(&unread[3]);
    assert!(seen(&s, &unread[3]), "shown once the pane is back");
    assert!(s.run("view.readingOptions", &json!({"when": "sometime"})).is_err());
    let back: crate::Prefs = serde_json::from_value(json!({"markReadOnOpen": false})).unwrap();
    assert_eq!(
        (back.mark_read_on_open, back.read_in_pane, back.read_after_secs),
        (false, crate::ReadInPane::Shown, 0),
        "older settings read as before"
    );
}

/// Mail sent long before it came (a data file's) is listed, headed and threaded by when it came;
/// alone or in its conversation, it goes under Today.
#[test]
fn received_mail_is_listed_when_it_came() {
    let store = temp("received-order");
    sample::seed_if_empty(&store, NOW).unwrap();
    let mut st = store.load_folder("sample", "Projects").unwrap();
    let m = |uid: u32, subject: &str, date: i64, received: i64| mailcraft_model::Summary {
        key: mailcraft_model::MessageKey { account: "sample".into(), folder: "Projects".into(), validity: st.validity, uid },
        message_id: format!("m{uid}@x"),
        subject: subject.into(),
        date,
        received,
        ..Default::default()
    };
    let mut late = m(1, "Late", NOW - 20 * 86_400, NOW - 60);
    late.in_reply_to = "m3@x".into();
    st.messages = vec![late.into(), m(2, "Yesterday's", NOW - 86_400, 0).into(), m(3, "First", NOW - 30 * 86_400, 0).into()];
    store.save_folder("sample", "Projects", &st).unwrap();
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    s.run("folder.open", &json!({"account": "sample", "folder": "Projects"})).unwrap();
    let subjects: Vec<&str> = s.list.iter().map(|m| m.subject.as_str()).collect();
    assert_eq!(subjects, ["Late", "Yesterday's", "First"]);
    let rows = s.rows();
    assert_eq!(rows[..2], [Row::Header("Today"), Row::Message { index: 0, count: 1, unread: 1 }]);
    assert_eq!(rows[2], Row::Header("Yesterday"));
    assert_eq!(s.run("list.messages", &json!({})).ok().and_then(|v| v["messages"][0]["received"].as_i64()), Some(NOW - 60));
    s.run("view.conversations", &json!({"on": true})).unwrap();
    let rows = s.rows();
    assert_eq!(rows[..2], [Row::Header("Today"), Row::Message { index: 0, count: 2, unread: 2 }]);
    assert_eq!(s.threads[0].latest, NOW - 60);
}

/// A big folder (tens of thousands of messages, as a 60 GB data file brings): selecting all and
/// marking them read, then deleting them, changes every one of them, in the list and on disk. How
/// long it takes is measured apart, [`measure_a_big_folder_changed_all_at_once`]: moments, not
/// minutes (per message, a delete read its whole folder again, and lookups went through whole
/// lists: 8,000 took 65 s).
#[test]
fn a_big_folder_changes_all_at_once() {
    let mut s = big_folder("big-folder-ops");
    s.run("list.selectAll", &json!({})).unwrap();
    s.run("mail.markRead", &json!({})).unwrap();
    assert!(s.list.iter().all(|m| m.flags.seen));
    assert!(s.store.as_ref().unwrap().load_folder("sample", "Projects").unwrap().messages.iter().all(|m| m.flags.seen));
    s.run("list.selectAll", &json!({})).unwrap();
    s.run("mail.delete", &json!({})).unwrap();
    assert!(s.list.is_empty(), "{}", s.list.len());
}

/// What [`a_big_folder_changes_all_at_once`] takes (`cargo test -p mailcraft-engine --release
/// measure_a_big_folder_changed_all_at_once -- --ignored --nocapture`).
#[test]
#[ignore = "a measurement: run in release"]
fn measure_a_big_folder_changed_all_at_once() {
    let mut s = big_folder("big-folder-ops-measured");
    let began = std::time::Instant::now();
    s.run("list.selectAll", &json!({})).unwrap();
    s.run("mail.markRead", &json!({})).unwrap();
    let marked = began.elapsed();
    let began = std::time::Instant::now();
    s.run("list.selectAll", &json!({})).unwrap();
    s.run("mail.delete", &json!({})).unwrap();
    let deleted = began.elapsed();
    assert!(s.list.is_empty());
    println!("MEASURE a folder of 20000: all marked read in {} ms, all deleted in {} ms", marked.as_millis(), deleted.as_millis());
}

/// The sample, on disk, with its Projects made a folder of 20,000 messages, open.
fn big_folder(name: &str) -> Session {
    big_projects(&temp(name), 20_000)
}

/// Issue #4: closing loses what online-only accounts hold in memory only (unsent mail, changes
/// not on the server yet): counted, to ask first. A start without a kept password asks for it,
/// once while MailCraft runs.
#[test]
fn closing_counts_whats_lost_and_a_missing_password_is_asked_for() {
    let mut s = sample_session("lost-on-close");
    let a = s
        .run("account.add", &json!({"email": "zoe@example.org", "password": "pw", "imapHost": "mail.example.org", "smtpHost": "mail.example.org", "onlineOnly": true}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(s.lost_on_close(), (0, 0));
    let store = s.store.clone().unwrap();
    store.save_ops(&a, &[mailcraft_model::Op::Expunge { keys: Vec::new() }]).unwrap();
    s.outbox.push((a.clone(), mailcraft_store::OutboxItem { id: 3, ..Default::default() }));
    s.outbox.push(("sample".into(), mailcraft_store::OutboxItem { id: 4, ..Default::default() }));
    assert_eq!(s.lost_on_close(), (1, 1), "only the online-only account's");
    store.sent_copy_add(&a, &mailcraft_store::SentCopy { id: 5, ..Default::default() }, b"mail").unwrap();
    assert_eq!(s.lost_on_close(), (1, 2), "a sent message's copy not in Sent Items yet (issue #617)");
    s.run("account.onlineOnly", &json!({"account": a, "on": false})).unwrap();
    assert_eq!(s.lost_on_close(), (0, 0), "kept on this computer: nothing lost");

    let needs = |s: &mut Session| s.apply(Event::Status { account: a.clone(), status: SyncStatus::NeedsPassword { error: String::new() } });
    needs(&mut s);
    assert_eq!(s.ask_password, std::slice::from_ref(&a));
    s.ask_password.clear();
    needs(&mut s);
    assert!(s.ask_password.is_empty(), "once while MailCraft runs");
}

/// Issue #46: dates and times as the user writes them, day first and on a 12-hour clock, with the
/// whole date and time on every message in the list; kept as the clock ticks on, and a date
/// order that isn't one refused.
#[test]
fn dates_are_written_as_chosen() {
    let mut s = sample_session("dates-as-chosen");
    let first = s.list[0].when();
    let before = mailcraft_model::dates::list_time(first, &s.clock);
    let out = s.run("view.dateFormat", &json!({"order": "dmy", "hours12": true, "fullInList": true})).unwrap();
    assert_eq!(out, json!({"order": "dmy", "hours12": true, "fullInList": true}));
    s.set_clock(NOW + 60, 0);
    let now = mailcraft_model::dates::list_time(first, &s.clock);
    assert_ne!(now, before);
    assert!(now.contains('/') && (now.ends_with(" AM") || now.ends_with(" PM")), "{now}");
    // One at a time: the others stay.
    s.run("view.dateFormat", &json!({"hours12": false})).unwrap();
    assert_eq!(s.prefs.date_style.order, mailcraft_model::dates::DateOrder::DayMonthYear);
    assert!(s.prefs.date_style.full_in_list && !s.clock.style.hours12);
    assert!(matches!(s.run("view.dateFormat", &json!({"order": "ydm"})), Err(CmdError::Params(_))));
}
