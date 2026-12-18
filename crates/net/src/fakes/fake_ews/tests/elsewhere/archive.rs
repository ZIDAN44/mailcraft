//! The online archive: listed as a mailbox of the account's own address beside its folders, its
//! Deleted Items its bin, its messages read there; an account without one has none.

use mailcraft_model::FolderRole;

use super::*;

#[test]
fn the_online_archive_is_listed_and_read() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.deliver(&inbox, &mail("Own", "o1"), false, "2026-10-19T08:00:00Z");
    let root = d.folder("Top of Information Store", None, Some("archivemsgfolderroot"), "IPF.Note");
    let old = d.folder("Inbox", Some(&root), None, "IPF.Note");
    let year = d.folder("2019", Some(&old), None, "IPF.Note");
    d.folder("Deleted Items", None, Some("deleteditems"), "IPF.Note");
    d.folder("Deleted Items", Some(&root), Some("archivedeleteditems"), "IPF.Note");
    let kept = mail("Kept for years", "a1");
    d.deliver(&year, &kept, true, "2019-03-04T08:00:00Z");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let store = crate::fake::store("ews-archive");
    let mut st = crate::jmap::State::default();
    let folders = crate::ews::list_folders(&c, &mut st, "a1").unwrap();
    let paths: Vec<&str> = folders.iter().map(|f| f.path.as_str()).collect();
    let top = "Online Archive - riley@contoso.example";
    assert!(paths.contains(&"INBOX"), "{paths:?}");
    assert!(paths.contains(&top), "{paths:?}");
    assert!(paths.contains(&format!("{top}/Inbox").as_str()), "{paths:?}");
    let deep = format!("{top}/Inbox/2019");
    assert!(paths.contains(&deep.as_str()), "{paths:?}");
    // Its folders aren't also among the mailbox's own.
    assert_eq!(paths.iter().filter(|p| p.ends_with("/2019") || **p == "2019").count(), 1, "{paths:?}");
    // They're a mailbox of the account's own address, its Deleted Items the bin there; the
    // account's own folders are in no other mailbox.
    let of = |p: &str| folders.iter().find(|f| f.path == p).unwrap();
    let me = Some("riley@contoso.example".to_string());
    assert_eq!(of(top).mailbox, me);
    assert_eq!(of(&deep).mailbox, me);
    assert_eq!(of(&deep).mailbox_role, FolderRole::Other);
    let bin = of(&format!("{top}/Deleted Items"));
    assert_eq!((bin.mailbox.clone(), bin.mailbox_role), (me.clone(), FolderRole::Trash));
    assert_eq!(of("INBOX").mailbox, None);
    assert_eq!(folders.iter().filter(|f| f.role == FolderRole::Trash).map(|f| f.path.as_str()).collect::<Vec<_>>(), ["Deleted Items"]);
    crate::ews::sync_folder(&c, &mut st, &store, "a1", &deep, &crate::sync::SyncOptions::default()).unwrap();
    let fs = store.load_folder("a1", &deep).unwrap();
    assert_eq!(fs.messages.len(), 1);
    store.remove_body(&fs.messages[0].key);
    assert_eq!(&crate::ews::fetch_body(&c, &st, &store, &fs.messages[0].key, 0).unwrap().0, &kept);
}

#[test]
fn an_account_without_an_archive_has_none() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let mut st = crate::jmap::State::default();
    let folders = crate::ews::list_folders(&c, &mut st, "a1").unwrap();
    assert!(folders.iter().all(|f| !f.path.starts_with("Online Archive")), "{:?}", folders.iter().map(|f| &f.path).collect::<Vec<_>>());
}

/// A folder of the account's own named as the archive's would be: the archive's is named apart,
/// so their paths, and what's done to one of them, stay apart.
#[test]
fn the_archive_isnt_named_as_a_folder_of_the_account() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let own = d.folder("Online Archive - riley@contoso.example", None, None, "IPF.Note");
    d.folder("Keep", Some(&own), None, "IPF.Note");
    // The numbered names taken too, as far as (99): the next free one, past what was tried
    // before.
    for n in 2..100 {
        d.folder(&format!("Online Archive - riley@contoso.example ({n})"), None, None, "IPF.Note");
    }
    let root = d.folder("Top of Information Store", None, Some("archivemsgfolderroot"), "IPF.Note");
    d.folder("Keep", Some(&root), None, "IPF.Note");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let mut st = crate::jmap::State::default();
    let folders = crate::ews::list_folders(&c, &mut st, "a1").unwrap();
    let paths: Vec<(&str, bool)> = folders.iter().map(|f| (f.path.as_str(), f.mailbox.is_some())).collect();
    assert!(paths.contains(&("Online Archive - riley@contoso.example/Keep", false)), "{paths:?}");
    assert!(paths.contains(&("Online Archive - riley@contoso.example (100)/Keep", true)), "{paths:?}");
}

/// The archive out of reach as it's listed (the connection lost): the listing fails as a whole, so
/// the folders listed before stay, the archive's with them, rather than its being taken for gone.
#[test]
fn an_archive_out_of_reach_fails_the_listing() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let root = d.folder("Top of Information Store", None, Some("archivemsgfolderroot"), "IPF.Note");
    d.folder("Old", Some(&root), None, "IPF.Note");
    d.archive_unreachable = true;
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let mut st = crate::jmap::State::default();
    assert!(crate::ews::list_folders(&c, &mut st, "a1").is_err());
    server.data.lock().unwrap().archive_unreachable = false;
    let folders = crate::ews::list_folders(&c, &mut st, "a1").unwrap();
    assert!(folders.iter().any(|f| f.path == "Online Archive - riley@contoso.example/Old"));
}
