//! Discussion #407: a data file is named in the folder pane, Favorites, folder pickers and All
//! Inboxes as Outlook names one, without its file's extension: "Local Folders", where it was
//! "Local Folders.mailcraft".

use super::*;

#[test]
fn a_data_file_is_named_without_its_extension() {
    // A store that keeps data files, as the app's does.
    let dir = scratch("data-file-name");
    let store = scratch_store(Store::open_packed(dir.join("app"), dir.join("MailCraft Files")).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let s = Session::open(Some(store), Clock::new(NOW, 0));
    let mut a = MailApp::new(s, Box::new(NullBackend), Box::new(NullServices(NOW)));
    let path = dir.join("Local Folders.mailcraft");
    let made = a.session.run("account.newDataFile", &json!({"path": path.to_string_lossy()})).unwrap();
    let id = made["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    a.run("folder.create", json!({"account": id, "name": "Kept"}));
    a.run("folder.favorite", json!({"account": id, "folder": "Kept", "on": true}));
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 900.0);
    let mut drawn = Vec::new();
    for _ in 0..3 {
        drawn = drawn_text(&ctx, &mut a, size);
    }
    let texts: Vec<&str> = drawn.iter().map(|d| d.text.as_str()).collect();
    assert!(texts.contains(&"Local Folders"), "the folder pane names it: {texts:?}");
    assert!(texts.contains(&"Kept · Local Folders"), "Favorites names it: {texts:?}");
    assert!(!texts.iter().any(|t| t.contains(".mailcraft")), "{texts:?}");
    // The engine's own name for it, which the folder pickers and All Inboxes use.
    assert_eq!(a.session.account(&id).map(|x| x.mailbox_name()), Some("Local Folders"));
    // An account on a server keeps its address.
    assert_eq!(a.session.account("sample").map(|x| x.mailbox_name()), Some("riley@studio.example"));
}
