//! Issue #543: news feeds followed by their address, their items kept as messages.

use mailcraft_model::MessageKey;
use mailcraft_model::feed::{Feed, FeedItem, FeedRead, MAX_ITEMS, item_key};

use super::*;
use crate::View;

mod more;

const URL: &str = "https://news.example/feed.xml";

/// An item called `title`, published `ago` seconds before [`NOW`].
fn item(id: &str, title: &str, ago: i64) -> FeedItem {
    FeedItem {
        key: item_key(id),
        title: title.into(),
        author: "Robin Reporter".into(),
        link: format!("https://news.example/{id}"),
        html: format!("<p>All about {title}.</p>"),
        preview: format!("All about {title}."),
        date: NOW - ago,
        ..Default::default()
    }
}

fn feed(items: Vec<FeedItem>) -> Feed {
    Feed { title: "Harbour News".into(), site: "https://news.example/".into(), items, ..Default::default() }
}

/// The reads the session asked for: (feed, url, etag).
fn asked(s: &mut Session) -> Vec<(String, String, String)> {
    let jobs = s.take_jobs().into_iter();
    jobs.filter_map(|j| if let Job::FetchFeed { feed, etag, .. } = j { Some((feed.id, feed.url, etag)) } else { None }).collect()
}

fn came(s: &mut Session, id: &str, read: FeedRead) {
    let account = s.feeds_account().unwrap_or("none").to_string();
    if s.feed_asked(id).is_none() {
        // Not asked for since the session opened: it is now.
        let _ = s.run("feed.refresh", &json!({"feed": id}));
    }
    let asked = s.feed_asked(id).unwrap_or_default();
    s.apply(Event::FeedFetched { account, feed: id.into(), asked, read });
}

fn read(s: &mut Session, id: &str, items: Vec<FeedItem>) {
    came(s, id, FeedRead::Read { feed: Box::new(feed(items)), etag: "\"v1\"".into(), modified: String::new() });
}

/// A session on the sample mailbox following one feed, read once with `items`: its id.
fn following(name: &str, items: Vec<FeedItem>) -> (Session, String) {
    let mut s = sample_session(name);
    let id = s.run("feed.add", &json!({"url": URL})).unwrap()["feed"].as_str().unwrap().to_string();
    assert_eq!(asked(&mut s).len(), 1);
    read(&mut s, &id, items);
    (s, id)
}

fn view(s: &mut Session, folder: &str) -> Vec<String> {
    let account = s.feeds_account().unwrap().to_string();
    s.run("folder.open", &json!({"account": account, "folder": folder})).unwrap();
    s.list.iter().map(|m| m.subject.clone()).collect()
}

fn select(s: &mut Session, subject: &str) -> MessageKey {
    let key = s.list.iter().find(|m| m.subject == subject).unwrap().key.clone();
    s.open_message(&key);
    key
}

fn unread(s: &Session, folder: &str) -> u32 {
    s.folder(s.feeds_account().unwrap(), folder).unwrap().unread
}

#[test]
fn a_feed_is_followed_by_its_address() {
    let mut s = sample_session("feeds-follow");
    for bad in ["", "news", "ftp://news.example/feed", "https://me:pw@news.example/feed", "javascript:alert(1)"] {
        assert!(s.run("feed.add", &json!({"url": bad})).is_err(), "{bad:?}");
    }
    // A name a folder can't have makes nothing either.
    assert!(s.run("feed.add", &json!({"url": URL, "name": "50% off"})).is_err());
    assert!(s.feeds_account().is_none() && asked(&mut s).is_empty());
    assert_eq!(s.run("feed.list", &json!({})).unwrap(), json!([]));

    let r = s.run("feed.add", &json!({"url": "feed://news.example/feed.xml"})).unwrap();
    let id = r["feed"].as_str().unwrap().to_string();
    assert_eq!(r["folder"], "news.example", "named for its host until it's read");
    assert_eq!(asked(&mut s), [(id.clone(), URL.to_string(), String::new())]);
    assert!(s.run("feed.add", &json!({"url": URL})).is_err(), "followed already");

    // Read: its own title, its items newest first, unread, each from its author.
    read(&mut s, &id, vec![item("a", "Older", 7200), item("b", "Newer", 60)]);
    assert_eq!(view(&mut s, "Harbour News"), ["Newer", "Older"]);
    assert_eq!(unread(&s, "Harbour News"), 2);
    let key = select(&mut s, "Newer");
    let r = s.reading.as_ref().unwrap().parsed.clone().unwrap();
    assert!(r.text.contains("All about Newer."), "{}", r.text);
    let m = s.summary(&key).unwrap();
    assert_eq!((m.from.name.as_str(), m.from.email.as_str()), ("Robin Reporter", "news.example"));
    assert_eq!(s.run("feed.openPage", &json!({})).unwrap()["opened"], "https://news.example/b");
    assert_eq!(s.open_pages, ["https://news.example/b"]);
    let listed = s.run("feed.list", &json!({})).unwrap();
    assert_eq!((&listed[0]["name"], &listed[0]["items"], &listed[0]["error"]), (&json!("Harbour News"), &json!(2), &Value::Null));

    // Another that calls itself the same is told apart, and one the user named keeps the name.
    let two = s.run("feed.add", &json!({"url": "https://other.example/rss"})).unwrap()["feed"].as_str().unwrap().to_string();
    read(&mut s, &two, vec![]);
    let three = s.run("feed.add", &json!({"url": "https://third.example/rss", "name": "Mine"})).unwrap()["feed"].as_str().unwrap().to_string();
    read(&mut s, &three, vec![]);
    assert_eq!(s.feeds().iter().map(|f| f.folder.as_str()).collect::<Vec<_>>(), ["Harbour News", "Harbour News (2)", "Mine"]);
    // A feed's page and account are nobody's mail: the feeds' account is last, and never "the" account.
    view(&mut s, "Mine");
    assert!(!s.current_account().unwrap().is_feeds());
    assert!(s.accounts.last().unwrap().is_feeds());
}

#[test]
fn what_was_read_deleted_and_flagged_stays_so() {
    let (mut s, id) = following("feeds-kept", vec![item("a", "One", 30), item("b", "Two", 20), item("c", "Three", 10)]);
    view(&mut s, "Harbour News");
    select(&mut s, "One");
    s.run("mail.markRead", &json!({})).unwrap();
    s.run("mail.flag", &json!({"on": true})).unwrap();
    select(&mut s, "Two");
    s.run("mail.delete", &json!({})).unwrap();
    assert_eq!(view(&mut s, "Harbour News"), ["Three", "One"]);

    // Opened again without a network: everything is as it was, and nothing is taken for an
    // import that stopped.
    let store = s.store.clone().unwrap();
    drop(s);
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW + 60, 0));
    let account = s.feeds_account().unwrap().to_string();
    assert!(s.import_state(&account).is_none());
    assert_eq!(view(&mut s, "Harbour News"), ["Three", "One"]);
    assert_eq!(unread(&s, "Harbour News"), 1);

    // Read again with all three, one of them changed: nothing twice, the deleted one stays
    // deleted, and the changed one keeps its marks.
    let changed = FeedItem { title: "One, corrected".into(), ..item("a", "One", 30) };
    read(&mut s, &id, vec![changed.clone(), item("b", "Two", 20), item("c", "Three", 10)]);
    assert_eq!(view(&mut s, "Harbour News"), ["Three", "One, corrected"]);
    let one = s.list.iter().find(|m| m.subject == "One, corrected").unwrap().clone();
    assert!(one.flags.seen && one.flags.flagged);
    assert_eq!(unread(&s, "Harbour News"), 1);
    // So it does once it's gone for good, and when it changes afterwards.
    s.run("folder.empty", &json!({"account": account, "role": "trash"})).unwrap();
    let again = FeedItem { html: "<p>New words.</p>".into(), ..item("b", "Two", 20) };
    read(&mut s, &id, vec![changed, again, item("c", "Three", 10)]);
    assert_eq!(view(&mut s, "Harbour News"), ["Three", "One, corrected"]);

    // Undo of a deletion puts an item back in its feed.
    select(&mut s, "Three");
    s.run("mail.delete", &json!({})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(view(&mut s, "Harbour News"), ["Three", "One, corrected"]);
}

/// The item being read isn't swapped for another under the reader's eyes: it's taken the next
/// time, asked for whole even though the server would say nothing changed.
#[test]
fn an_item_that_changes_while_its_open_waits() {
    let (mut s, id) = following("feeds-open", vec![item("a", "One", 30)]);
    view(&mut s, "Harbour News");
    let key = select(&mut s, "One");
    let changed = vec![FeedItem { title: "One, corrected".into(), ..item("a", "One", 30) }];
    read(&mut s, &id, changed.clone());
    assert_eq!(s.reading.as_ref().map(|r| r.key.clone()), Some(key));
    assert_eq!(view(&mut s, "Harbour News"), ["One"]);
    s.run("feed.refresh", &json!({"feed": id})).unwrap();
    assert_eq!(asked(&mut s), [(id.clone(), URL.to_string(), String::new())], "asked for whole");
    s.run("list.selectNone", &json!({})).ok();
    s.reading = None;
    read(&mut s, &id, changed);
    assert_eq!(view(&mut s, "Harbour News"), ["One, corrected"]);
    s.run("feed.refresh", &json!({"feed": id})).unwrap();
    assert_eq!(asked(&mut s), [(id, URL.to_string(), "\"v1\"".to_string())]);
}

#[test]
fn items_without_a_date_keep_the_feeds_order_and_none_is_from_the_future() {
    let undated = |id: &str| FeedItem { date: 0, ..item(id, id, 0) };
    let (mut s, id) = following("feeds-dates", vec![undated("first"), undated("second"), item("old", "old", 86_400), item("next", "next", -86_400)]);
    let order = view(&mut s, "Harbour News");
    assert_eq!(order.last().unwrap(), "old");
    assert!(order.iter().position(|x| x == "first") < order.iter().position(|x| x == "second"), "{order:?}");
    assert!(s.list.iter().all(|m| m.date <= NOW));
    // The same item listed twice at once is one.
    read(&mut s, &id, vec![item("x", "x", 5), item("x", "x", 5)]);
    assert_eq!(view(&mut s, "Harbour News").iter().filter(|t| *t == "x").count(), 1);
}

/// Only the newest [`MAX_ITEMS`] are kept, and those the user flagged.
#[test]
fn a_feed_keeps_its_newest_items() {
    let n = i64::try_from(MAX_ITEMS).unwrap();
    let many = |from: i64, to: i64| (from..to).map(|i| item(&format!("i{i}"), &format!("Item {i}"), 1_000_000 - i)).collect::<Vec<_>>();
    let (mut s, id) = following("feeds-many", many(0, n + 5));
    let first = view(&mut s, "Harbour News");
    assert_eq!((first.len(), first.last().unwrap().as_str()), (MAX_ITEMS, "Item 5"));
    select(&mut s, "Item 5");
    s.run("mail.flag", &json!({"on": true})).unwrap();
    s.reading = None;
    read(&mut s, &id, many(5, n + 8));
    let now = view(&mut s, "Harbour News");
    assert_eq!((now.len(), now[0].clone(), now.last().unwrap().as_str()), (MAX_ITEMS, format!("Item {}", n + 7), "Item 5"));
    assert!(!now.contains(&"Item 6".to_string()) && !now.contains(&"Item 8".to_string()) && now.contains(&"Item 9".to_string()));
    // Those gone don't come back while the feed still lists them.
    read(&mut s, &id, many(0, n + 8));
    assert_eq!(view(&mut s, "Harbour News"), now);
}

#[test]
fn a_feed_that_cant_be_read_keeps_its_items_and_is_tried_again() {
    let (mut s, id) = following("feeds-fail", vec![item("a", "One", 30)]);
    let at = |s: &mut Session, t: i64| {
        s.set_clock(t, 0);
        s.tick();
        asked(s).len()
    };
    assert_eq!(at(&mut s, NOW + 3599), 0, "hourly");
    assert_eq!(at(&mut s, NOW + 3600), 1);
    assert_eq!(at(&mut s, NOW + 3700), 0, "being read");
    let before = s.notices.len();
    came(&mut s, &id, FeedRead::Failed { error: "the feed's server is busy".into() });
    assert_eq!(s.feeds()[0].error.as_deref(), Some("the feed's server is busy"));
    assert_eq!(s.notices.len(), before, "a feed that worked before fails quietly: its folder says so");
    assert_eq!(view(&mut s, "Harbour News"), ["One"]);
    assert_eq!(at(&mut s, NOW + 7100), 0);
    assert_eq!(at(&mut s, NOW + 7200), 1);
    came(&mut s, &id, FeedRead::Unchanged);
    assert_eq!(s.feeds()[0].error, None);
    // As seldom as it asks.
    let slow = Feed { every: 6 * 3600, ..feed(vec![item("a", "One", 30)]) };
    s.run("feed.refresh", &json!({})).unwrap();
    assert_eq!(asked(&mut s).len(), 1);
    came(&mut s, &id, FeedRead::Read { feed: Box::new(slow), etag: String::new(), modified: String::new() });
    assert_eq!(at(&mut s, NOW + 7200 + 5 * 3600), 0);
    // Not while working offline.
    s.run("mail.workOffline", &json!({"on": true})).unwrap();
    assert_eq!(at(&mut s, NOW + 7200 + 7 * 3600), 0);
    assert!(s.run("feed.refresh", &json!({})).is_err());
    s.run("mail.workOffline", &json!({"on": false})).unwrap();
    assert_eq!(at(&mut s, NOW + 7200 + 7 * 3600), 1);
    // A clock set back doesn't stop it.
    came(&mut s, &id, FeedRead::Unchanged);
    assert_eq!(at(&mut s, NOW - 86_400), 1);

    // One damaged keeps what was read of it, says so, and is asked for whole.
    let cut = Feed { damaged: true, ..feed(vec![item("b", "Two", 5)]) };
    came(&mut s, &id, FeedRead::Read { feed: Box::new(cut), etag: String::new(), modified: String::new() });
    assert_eq!(view(&mut s, "Harbour News").len(), 2);
    assert!(s.feeds()[0].error.as_deref().is_some_and(|e| e.contains("damaged")) && s.feeds()[0].etag.is_empty());

    // A new one that can't be read is said at once.
    let other = s.run("feed.add", &json!({"url": "https://gone.example/rss"})).unwrap()["feed"].as_str().unwrap().to_string();
    came(&mut s, &other, FeedRead::Failed { error: "there's no feed at that address".into() });
    assert!(s.notices.last().is_some_and(|n| n.error && n.text == "there's no feed at that address"));
}

#[test]
fn what_answers_or_judges_a_sender_isnt_for_an_item() {
    let (mut s, _) = following("feeds-refuse", vec![item("a", "One", 30)]);
    let feeds = s.feeds_account().unwrap().to_string();
    let mine = s.accounts[0].config.id.clone();
    view(&mut s, "Harbour News");
    let key = select(&mut s, "One");
    let before = s.accounts.len();
    for (id, v) in [
        ("mail.reply", json!({})),
        ("mail.replyAll", json!({})),
        ("message.reply", json!({"key": key.to_id()})),
        ("mail.react", json!({"emoji": "👍"})),
        ("mail.junk", json!({})),
        ("junk.blockSender", json!({})),
        ("mail.archive", json!({})),
        ("mail.editSubject", json!({"subject": "Mine"})),
        ("account.update", json!({"account": feeds, "email": "me@studio.example"})),
        ("account.setAddress", json!({"account": feeds, "address": "me@studio.example"})),
        ("event.create", json!({"account": feeds, "summary": "x", "start": "2027-01-01T10:00"})),
        ("file.addToFolder", json!({"account": feeds, "folder": "Harbour News", "paths": ["C:/a.eml"]})),
    ] {
        let r = s.run(id, &v);
        assert!(matches!(r, Err(crate::CmdError::Disabled(_))), "{id}: {r:?}");
    }
    assert!(s.compose.is_none() && s.accounts.len() == before);
    // What is for an item still is: it's sent on from a mailbox that sends, and copied to one.
    s.run("mail.forward", &json!({})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().account, mine);
    s.run("compose.discard", &json!({})).unwrap();
    s.run("mail.copy", &json!({"account": mine, "folder": "INBOX"})).unwrap();
    s.run("folder.open", &json!({"account": mine, "folder": "INBOX"})).unwrap();
    // Mail of the user's never goes in with the feeds, where the oldest go by themselves.
    let own = s.list.iter().find(|m| m.subject != "One").unwrap().key.clone();
    s.open_message(&own);
    for id in ["mail.move", "mail.copy"] {
        assert!(s.run(id, &json!({"account": feeds, "folder": "Harbour News"})).is_err(), "{id}");
    }
    // Nor is one feed's item another's.
    s.run("feed.add", &json!({"url": "https://other.example/rss", "name": "Other"})).unwrap();
    view(&mut s, "Harbour News");
    select(&mut s, "One");
    assert!(s.run("mail.move", &json!({"folder": "Other"})).is_err());
    s.run("mail.move", &json!({"folder": "Deleted Items"})).unwrap();
    view(&mut s, "Deleted Items");
    select(&mut s, "One");
    s.run("mail.move", &json!({"folder": "Harbour News"})).unwrap();
    assert_eq!(view(&mut s, "Harbour News"), ["One"]);
}

#[test]
fn a_feed_is_renamed_and_removed_with_its_folder() {
    let (mut s, id) = following("feeds-remove", vec![item("a", "One", 30)]);
    let feeds = s.feeds_account().unwrap().to_string();
    // From the folder's own command too, the feed following.
    s.run("folder.rename", &json!({"account": feeds, "folder": "Harbour News", "name": "Harbour"})).unwrap();
    assert_eq!(s.feeds()[0].folder, "Harbour");
    assert!(s.run("feed.rename", &json!({"feed": id, "name": "Deleted items"})).is_err());
    s.run("feed.rename", &json!({"feed": URL, "name": "Häfen"})).unwrap();
    let folder = s.feeds()[0].folder.clone();
    read(&mut s, &id, vec![item("a", "One", 30), item("b", "Two", 5)]);
    assert_eq!(view(&mut s, &folder), ["Two", "One"], "the feed's title doesn't take its name back");

    let two = s.run("feed.add", &json!({"url": "https://other.example/rss"})).unwrap()["feed"].as_str().unwrap().to_string();
    asked(&mut s);
    s.run("folder.delete", &json!({"account": feeds, "folder": folder})).unwrap();
    assert_eq!(s.feeds().len(), 1);
    assert!(s.folder(&feeds, &folder).is_none());
    // What comes for it now goes nowhere.
    s.apply(Event::FeedFetched {
        account: feeds.clone(),
        feed: id,
        asked: 1,
        read: FeedRead::Read { feed: Box::new(feed(vec![item("a", "One", 1)])), etag: String::new(), modified: String::new() },
    });
    assert!(s.folder(&feeds, &folder).is_none());

    // The last takes the feeds' account with it, on the disk too.
    s.run("feed.remove", &json!({"feed": two})).unwrap();
    assert!(s.feeds_account().is_none() && s.feeds().is_empty());
    let store = s.store.clone().unwrap();
    let s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    assert!(s.feeds_account().is_none());
}

/// An account added afterwards goes before the feeds: the first account is the user's mail.
#[test]
fn the_feeds_come_after_every_account() {
    let mut s = Session::open(Some(temp("feeds-last")), mailcraft_model::dates::Clock::new(NOW, 0));
    let r = s.run("feed.add", &json!({"url": URL})).unwrap();
    assert_eq!(s.view, View::Folder { account: r["account"].as_str().unwrap().into(), folder: "news.example".into() });
    assert!(s.current_account().is_none(), "nothing new is made in it");
    assert!(s.run("mail.new", &json!({})).is_err());
    assert!(s.run("event.create", &json!({"summary": "x", "start": "2027-01-01T10:00"})).is_err());
    s.run("account.add", &json!({"email": "me@studio.example", "local": true})).unwrap();
    assert_eq!(s.accounts.iter().map(|a| a.is_feeds()).collect::<Vec<_>>(), [false, true]);
    assert_eq!(s.view, View::Folder { account: s.accounts[0].config.id.clone(), folder: "INBOX".into() }, "the first mailbox is shown");
    // Send / Receive for all reads them, and their folder's own refresh reads that one.
    asked(&mut s);
    came(&mut s, r["feed"].as_str().unwrap(), FeedRead::Unchanged);
    s.run("mail.sync", &json!({})).unwrap();
    assert_eq!(asked(&mut s).len(), 1);
    came(&mut s, r["feed"].as_str().unwrap(), FeedRead::Unchanged);
    view(&mut s, "news.example");
    assert_eq!(s.run("folder.sync", &json!({})).unwrap()["folders"], 1);
    assert_eq!(asked(&mut s).len(), 1);
}

/// An account the user keeps from AI agents, as any other.
#[test]
fn an_agent_sees_the_feeds_only_as_the_user_lets_it() {
    let (mut s, id) = following("feeds-agents", vec![item("a", "One", 30)]);
    let feeds = s.feeds_account().unwrap().to_string();
    assert_eq!(s.run_for_agent("feed.list", &json!({})).unwrap().as_array().unwrap().len(), 1);
    s.prefs.agents_hidden.push(feeds);
    assert_eq!(s.run_for_agent("feed.list", &json!({})).unwrap(), json!([]));
    for c in ["feed.rename", "feed.remove", "feed.refresh"] {
        assert!(s.run_for_agent(c, &json!({"feed": id, "name": "x"})).is_err(), "{c}");
    }
    assert!(s.run_for_agent("feed.remove", &json!({"all": true})).is_err());
    // Nor is it told which are followed, by asking for one there already.
    for url in [URL, "https://other.example/rss"] {
        let e = s.run_for_agent("feed.add", &json!({"url": url})).unwrap_err().to_string();
        assert!(e.contains("kept from AI agents"), "{e}");
    }
    assert_eq!(s.feeds().len(), 1);
}

/// An agent's `keys` name an item with another folder shown: what isn't for an item is refused
/// there too, and it goes nowhere but to Deleted Items; what is for one is done.
#[test]
fn an_agents_keys_name_an_item_as_the_feeds_let_it() {
    let (mut s, _) = following("feeds-agents-keys", vec![item("a", "One", 30)]);
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    let mine = s.accounts[0].config.id.clone();
    view(&mut s, "Harbour News");
    let key = s.list[0].key.clone();
    let own = s.folder_state(&mine, "Sent").messages[0].key.clone();
    s.run("folder.open", &json!({"account": mine, "folder": "INBOX"})).unwrap();
    let keys = json!([key.to_id()]);
    for (id, v) in [
        ("mail.archive", json!({"keys": keys})),
        ("mail.junk", json!({"keys": keys})),
        ("mail.move", json!({"keys": keys, "folder": "INBOX"})),
        ("mail.move", json!({"keys": [own.to_id()], "account": key.account, "folder": "Harbour News"})),
        ("mail.copy", json!({"keys": [own.to_id()], "account": key.account, "folder": "Harbour News"})),
    ] {
        assert!(s.run_for_agent(id, &v).is_err(), "{id}");
    }
    s.run_for_agent("mail.flag", &json!({"keys": keys, "on": true})).unwrap();
    let kept = s.folder_state(&key.account, &key.folder).messages.clone();
    assert!(kept.len() == 1 && kept[0].flags.flagged, "{kept:?}");
    s.run_for_agent("mail.delete", &json!({"keys": keys})).unwrap();
    assert!(view(&mut s, "Harbour News").is_empty());
    assert_eq!(view(&mut s, "Deleted Items"), ["One"]);
}

/// A command that names no account is for the one on screen: the feeds' when it's theirs, and
/// never the user's mailbox behind it.
#[test]
fn what_is_done_to_the_folder_shown_isnt_done_to_a_mailbox() {
    let (mut s, _) = following("feeds-shown", vec![item("a", "One", 30)]);
    let mine = s.accounts[0].config.id.clone();
    s.run("folder.open", &json!({"account": mine, "folder": "INBOX"})).unwrap();
    let first = s.list[0].key.clone();
    s.open_message(&first);
    s.run("mail.delete", &json!({})).unwrap();
    let trash = |s: &Session| s.account(&mine).unwrap().folder(FolderRole::Trash).unwrap().total;
    let before = trash(&s);
    assert!(before > 0);
    view(&mut s, "Harbour News");
    select(&mut s, "One");
    s.run("mail.delete", &json!({})).unwrap();
    assert_eq!(view(&mut s, "Deleted Items"), ["One"]);
    s.run("folder.empty", &json!({"role": "trash"})).unwrap();
    assert!(view(&mut s, "Deleted Items").is_empty());
    assert_eq!(trash(&s), before, "the user's own is as it was");
    for (id, v) in [("dataFile.archive", json!({})), ("autoArchive.folder", json!({"folder": "Harbour News"}))] {
        assert!(matches!(s.run(id, &v), Err(crate::CmdError::Disabled(_))), "{id}");
    }
}

/// What a mailbox has, the feeds don't: started again, there's no calendar, contacts or tasks of
/// theirs, nothing of theirs is archived, and a feed isn't someone to write to.
#[test]
fn the_feeds_are_no_mailbox_after_a_restart() {
    let (mut s, id) = following("feeds-restart", vec![item("a", "One", 30)]);
    view(&mut s, "Harbour News");
    let key = select(&mut s, "One");
    s.run("mail.markRead", &json!({})).unwrap();
    let store = s.store.clone().unwrap();
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    let feeds = s.feeds_account().unwrap().to_string();
    assert!(!s.pim.contains_key(&feeds) && !s.auto_archives(&feeds));
    assert_eq!((unread(&s, "Harbour News"), view(&mut s, "Harbour News")), (0, vec!["One".to_string()]));
    assert!(s.suggest_contacts("robin", 5).is_empty());
    read(&mut s, &id, vec![item("a", "One", 30)]);
    assert_eq!((unread(&s, "Harbour News"), s.list.len(), s.list[0].key == key), (0, 1, true), "not new again");
    // A mail command names the feeds' account in vain, and rules pass its items by.
    assert!(s.run("mail.new", &json!({"account": feeds})).is_err());
    s.run("rules.add", &json!({"rule": {"name": "All", "conditions": [{"if": "every"}], "actions": [{"do": "flag"}]}})).unwrap();
    assert_eq!(s.run("rules.run", &json!({})).unwrap()["matched"], 0);
}

/// A filing broken off between the new copy and the old one's going leaves both: the next read
/// takes the old one out.
#[test]
fn an_item_there_twice_is_put_right() {
    let (s, id) = following("feeds-twice", vec![item("a", "One", 30)]);
    let feeds = s.feeds_account().unwrap().to_string();
    let store = s.store.clone().unwrap();
    let raw = mailcraft_mime::feed::feed_message(&item("a", "One", 30), &id, "Harbour News", "", NOW - 30);
    let mut filing = mailcraft_store::Filing::new(&store, &feeds, "Harbour News").unwrap();
    let key = filing.key().unwrap();
    filing.add(mailcraft_mime::summary_from_header(&raw, key, Default::default(), 1, NOW - 30), Some(raw)).unwrap();
    filing.finish().unwrap();
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    assert_eq!(view(&mut s, "Harbour News").len(), 2);
    // The older one flagged in the meantime: it's the one that stays.
    let oldest = s.list.iter().min_by_key(|m| m.key.uid).unwrap().key.clone();
    s.open_message(&oldest);
    s.run("mail.flag", &json!({})).unwrap();
    read(&mut s, &id, vec![item("a", "One", 30)]);
    assert_eq!(view(&mut s, "Harbour News"), ["One"]);
    assert!(s.list[0].key == oldest && s.list[0].flags.flagged);
}

/// A feed followed in the clear before the organisation asked for encryption says why it's no
/// longer read.
#[test]
fn a_feed_in_the_clear_says_why_it_isnt_read() {
    let mut s = sample_session("feeds-clear");
    s.run("feed.add", &json!({"url": "http://news.example/feed.xml"})).unwrap();
    let id = asked(&mut s)[0].0.clone();
    came(&mut s, &id, FeedRead::Unchanged);
    s.org.require_encryption = true;
    s.run("feed.refresh", &json!({"feed": id})).unwrap();
    assert!(asked(&mut s).is_empty());
    assert!(s.feeds()[0].error.as_deref().is_some_and(|e| e.contains("encr")), "{:?}", s.feeds()[0].error);
}

/// How long a first read of a full feed holds the window, and one with a single new item.
#[test]
#[ignore = "a measurement: cargo test --release -p mailcraft-engine --lib measure_filing_a_feed -- --ignored --nocapture"]
fn measure_filing_a_feed() {
    let long = "<p>The first boat leaves at <b>six</b>, and every half hour after that until ten in the evening.</p>".repeat(40);
    let many = |from: usize| {
        (from..from + MAX_ITEMS)
            .map(|i| FeedItem { html: long.clone(), ..item(&i.to_string(), &format!("Item {i}"), 100_000 - i64::try_from(i).unwrap()) })
            .collect::<Vec<_>>()
    };
    // On a data file, as the app keeps it.
    let dir = std::env::temp_dir().join(format!("mailcraft-feed-measure-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::open_packed(dir.join("app"), dir.join("MailCraft Files")).unwrap();
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("feed.add", &json!({"url": URL})).unwrap()["feed"].as_str().unwrap().to_string();
    for (what, from) in [("first read", 0), ("nothing new", 0), ("one new", 1), ("all new", 5000)] {
        let items = many(from);
        let t = std::time::Instant::now();
        read(&mut s, &id, items);
        eprintln!("{what}: {:?}", t.elapsed());
    }
}
