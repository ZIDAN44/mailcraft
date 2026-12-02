//! Engine tests: an account's root folder (issue #353, Outlook's Root folder path). On a server
//! that keeps every folder under INBOX (`INBOX.Sent`, as cPanel's and Courier's do), the folders
//! under it are the account's top folders, beside the Inbox, and a new top folder goes there.

use super::*;

fn folder(account: &str, path: &str, role: FolderRole) -> mailcraft_model::Folder {
    mailcraft_model::Folder { account: account.into(), path: path.into(), delimiter: Some('.'), role, selectable: true, ..Default::default() }
}

/// The account's folders as the folder pane lists them: each one's path and how far it's set in.
fn shown(s: &Session, id: &str) -> Vec<(String, usize)> {
    let a = s.account(id).unwrap();
    s.pane_folders(a).iter().map(|f| (f.path.clone(), f.depth())).collect()
}

#[test]
fn folders_under_inbox_are_top_folders() {
    let mut s = Session::open(Some(temp("root-folder")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let listed = |extra: &[&str]| {
        let mut folders = vec![
            folder(&id, "INBOX.Projects.2026", FolderRole::Other),
            folder(&id, "INBOX.Projects", FolderRole::Other),
            folder(&id, "INBOX.Sent", FolderRole::Sent),
            folder(&id, "INBOX", FolderRole::Inbox),
            folder(&id, "INBOX.Trash", FolderRole::Trash),
        ];
        folders.extend(extra.iter().map(|p| folder(&id, p, FolderRole::Other)));
        Event::Folders { account: id.clone(), folders }
    };
    s.apply(listed(&[]));
    let pane = shown(&s, &id);
    assert_eq!(pane.first(), Some(&("INBOX".to_string(), 0)), "{pane:?}");
    // Sent Items and Deleted Items beside the Inbox, not in it; Projects after them, as a folder
    // of the user's at the top is, and its own folder in it.
    let at = |p: &str| pane.iter().position(|(q, _)| q == p).unwrap();
    assert!(at("INBOX.Projects") > at("INBOX.Sent") && at("INBOX.Projects") > at("INBOX.Trash"), "{pane:?}");
    assert_eq!(at("INBOX.Projects.2026"), at("INBOX.Projects") + 1);
    let depth = |p: &str| pane.iter().find(|(q, _)| q == p).unwrap().1;
    assert_eq!(["INBOX.Sent", "INBOX.Trash", "INBOX.Projects", "INBOX.Projects.2026"].map(depth), [0, 0, 0, 1], "{pane:?}");
    s.take_jobs();
    s.run("folder.create", &json!({"name": "Plans"})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Apply { op: Op::CreateFolder { path }, .. }] if path == "INBOX.Plans"));

    // Another program's folder outside INBOX: not every folder is under it, so the account's
    // root folder path says where they are.
    s.apply(listed(&["Notes"]));
    assert_eq!(shown(&s, &id).iter().find(|(p, _)| p == "INBOX.Sent").map(|f| f.1), Some(1), "no root found");
    assert!(s.run("account.update", &json!({"account": id, "rootFolder": "IN*BOX"})).is_err(), "not a folder's name");
    s.run("account.update", &json!({"account": id, "rootFolder": "INBOX."})).unwrap();
    assert_eq!(s.account(&id).unwrap().config.root_folder.as_deref(), Some("INBOX."), "kept as typed");
    let pane = shown(&s, &id);
    assert!(pane.iter().all(|(p, d)| *d == usize::from(p == "INBOX.Projects.2026")), "at once, no new listing: {pane:?}");
    s.take_jobs();
    s.run("folder.create", &json!({"name": "Plans"})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Apply { op: Op::CreateFolder { path }, .. }] if path == "INBOX.Plans"));
    let list = s.run("account.list", &json!({})).unwrap();
    assert_eq!(list[0]["rootFolder"], "INBOX.", "{list}");
    s.run("account.update", &json!({"account": id, "rootFolder": ""})).unwrap();
    assert_eq!(s.account(&id).unwrap().config.root_folder, None, "cleared");
    assert_eq!(shown(&s, &id).iter().find(|(p, _)| p == "INBOX.Sent").map(|f| f.1), Some(1));
}
