//! Issue #568: a message's categories on Exchange, both ways, and Outlook's own list of them.

use std::sync::Arc;

use mailcraft_model::job::Secret;
use mailcraft_model::organize::Category;
use mailcraft_model::{Event, Job, Op, SyncStatus};
use mailcraft_store::Store;

use super::*;
use crate::waiting::{eventually, until};

const LIST: &str = "<?xml version=\"1.0\"?><categories xmlns=\"CategoryList.xsd\"><category name=\"Client &amp; Co\" color=\"0\"/></categories>";

#[test]
fn categories_go_both_ways() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let id = d.deliver(&inbox, &super::super::mail("Budget", "m1"), false, "2026-12-18T09:00:00Z");
    d.category_list = Some(mailcraft_model::base64::encode(LIST.as_bytes()));
    d.items.iter_mut().for_each(|i| i.categories = vec!["Client & Co".into(), "Work".into()]);
    let server = serve(d);
    let data = server.data.clone();
    let store = Store::open(crate::data_files::scratch::scratch("ews-categories")).unwrap();
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Categories { list: vec![Category { name: "Work".into(), keyword: "$label2".into(), color: 1 }] });
    pool.submit(Job::Start { account: super::super::account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    let mut lists = Vec::new();
    until(&pool, "online", |e| {
        if let Event::CategoriesRead { list, .. } = e {
            lists.push(list.clone());
        }
        matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. })
    });
    assert_eq!(lists.first().map(|l| l.iter().map(|c| (c.name.as_str(), c.color)).collect::<Vec<_>>()), Some(vec![("Client & Co", 0)]));
    let kept = || store.load_folder("a1", "INBOX").unwrap().messages.first().map(|m| (**m).clone()).unwrap();
    let client = mailcraft_model::keyword_for("Client & Co");
    assert_eq!(kept().flags.keywords, ["$label2".to_string(), client.clone()]);

    let key = kept().key.clone();
    let set = |pool: &mut crate::worker::Pool, k: &str, on: bool| {
        pool.submit(Job::Apply { account: "a1".into(), op: Op::SetKeyword { keys: vec![key.clone()], keyword: k.into(), on } });
    };
    let there = || data.lock().unwrap().items.iter().find(|i| i.id == id).map(|i| i.categories.clone()).unwrap();
    set(&mut pool, "$label2", false);
    eventually("one taken off", || there() == ["Client & Co"]);
    set(&mut pool, "later", true);
    eventually("one put on", || there() == ["Client & Co", "Later"] || there() == ["Client & Co", "later"]);
    set(&mut pool, "later", false);
    set(&mut pool, &client, false);
    eventually("none left", || there().is_empty());
    // Given in Outlook since.
    data.lock().unwrap().items.iter_mut().for_each(|i| i.categories = vec!["WORK".into()]);
    pool.submit(Job::SyncFolder { account: "a1".into(), folder: "INBOX".into() });
    eventually("Outlook's", || kept().flags.keywords == ["$label2"]);
}

/// Found in review: of the categories kept on this computer, those a server couldn't take for
/// now, or wouldn't for one message, were lost here with the next listing.
#[test]
fn categories_kept_here_outlast_a_refusal() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let ids: Vec<String> = (0..60)
        .map(|i| d.deliver(&inbox, &super::super::mail(&format!("Mail {i}"), &format!("m{i}")), false, &format!("2026-12-18T09:{i:02}:00Z")))
        .collect();
    let server = serve(d);
    let store = Store::open(crate::data_files::scratch::scratch("ews-categories-refused")).unwrap();
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let mut st = crate::jmap::State::default();
    crate::ews::list_folders(&c, &mut st, "a1").unwrap();
    let sync = |st: &mut crate::jmap::State| crate::ews::sync_folder(&c, st, &store, "a1", "INBOX", &crate::sync::SyncOptions::default());
    sync(&mut st).unwrap();
    // From before: on this computer alone.
    st.categorized.clear();
    let mut fs = store.load_folder("a1", "INBOX").unwrap();
    for m in &mut fs.messages {
        let mut one = (**m).clone();
        one.flags.set_keyword("later", true);
        *m = one.into();
    }
    store.save_folder("a1", "INBOX", &fs).unwrap();
    let marked = || store.load_folder("a1", "INBOX").unwrap().messages.iter().filter(|m| m.flags.has("later")).count();
    let there = || server.data.lock().unwrap().items.iter().filter(|i| !i.categories.is_empty()).count();
    server.data.lock().unwrap().categories_refused = vec![(ids[0].clone(), "ErrorServerBusy")];
    assert!(sync(&mut st).is_err(), "asked again at the next sync");
    assert_eq!(marked(), 60);
    // (A damaged message's answer, the same for ever: the folder syncs on.)
    server.data.lock().unwrap().categories_refused = vec![(ids[0].clone(), "ErrorInternalServerError")];
    for _ in 0..2 {
        sync(&mut st).unwrap();
        assert_eq!((there(), marked()), (59, 60), "the one refused stays here");
    }
    // Taken off in Outlook, or here, it's off.
    server.data.lock().unwrap().items.iter_mut().for_each(|i| i.categories.clear());
    sync(&mut st).unwrap();
    assert_eq!(marked(), 1);
    let mut fs = store.load_folder("a1", "INBOX").unwrap();
    for m in &mut fs.messages {
        let mut one = (**m).clone();
        one.flags.set_keyword("later", false);
        *m = one.into();
    }
    store.save_folder("a1", "INBOX", &fs).unwrap();
    sync(&mut st).unwrap();
    assert_eq!(marked(), 0);
}
