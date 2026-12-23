//! Issue #543: feeds in groups, their list in and out as OPML, a site's feeds found, sign-ins,
//! the files items come with, and rules and snoozing for items.

use mailcraft_model::feed::{FeedFile, FeedWait, FoundFeed, MAX_FEEDS};

use super::*;

const OTHER: &str = "https://other.example/rss";

fn account(s: &Session) -> String {
    s.feeds_account().unwrap().to_string()
}

fn folders(s: &Session) -> Vec<String> {
    let a = s.accounts.iter().find(|a| a.is_feeds()).unwrap();
    s.pane_folders(a).iter().map(|f| f.path.clone()).collect()
}

fn on(s: &mut Session, command: &str, params: Value) -> Result<Value, crate::CmdError> {
    let mut params = params;
    params["account"] = json!(account(s));
    s.run(command, &params)
}

fn opened_again(s: Session) -> Session {
    let store = s.store.clone().unwrap();
    let now = s.clock.now;
    drop(s);
    Session::open(Some(store), mailcraft_model::dates::Clock::new(now, 0))
}

#[test]
fn feeds_are_put_in_groups() {
    let (mut s, id) = following("feeds-groups", vec![item("a", "One", 30)]);
    assert_eq!(on(&mut s, "folder.create", json!({"name": "Work"})).unwrap()["created"], "Work");
    assert_eq!(on(&mut s, "folder.create", json!({"name": "Boats/ships", "parent": "Work"})).unwrap()["created"], "Work/Boats&IhU-ships");
    for (name, parent) in [("work", ""), ("Deleted Items", ""), ("Snoozed", ""), ("", ""), ("In a feed", "Harbour News"), ("In none", "Nowhere")] {
        assert!(on(&mut s, "folder.create", json!({"name": name, "parent": parent})).is_err(), "{name} in {parent}");
    }
    // The feed goes in, with all it has, and its group is no folder to open.
    let boats = "Work/Boats&IhU-ships";
    on(&mut s, "folder.move", json!({"folder": "Harbour News", "parent": boats})).unwrap();
    let there = format!("{boats}/Harbour News");
    assert_eq!(s.feeds()[0].folder, there);
    assert_eq!(view(&mut s, &there), ["One"]);
    assert_eq!(folders(&s), ["Work", boats, &there, "Deleted Items"]);
    assert_eq!(s.folder(&account(&s), boats).unwrap().display_name(), "Boats∕ships");
    assert!(s.is_feed_group(&account(&s), "Work") && !s.is_feed_group(&account(&s), &there));
    assert!(on(&mut s, "folder.move", json!({"folder": "Work", "parent": boats})).is_err(), "into itself");
    // Another added into a group; renamed and read, both stay where they are.
    let two = s.run("feed.add", &json!({"url": OTHER, "group": "Work"})).unwrap()["feed"].as_str().unwrap().to_string();
    assert!(s.run("feed.add", &json!({"url": "https://third.example/", "group": "Harbour News"})).is_err());
    read(&mut s, &two, vec![item("b", "Two", 20)]);
    assert_eq!(s.feeds()[1].folder, "Work/Harbour News", "a name of its own in each group");
    on(&mut s, "folder.rename", json!({"folder": "Work/Harbour News", "name": "Port"})).unwrap();
    on(&mut s, "folder.rename", json!({"folder": "Work", "name": "Job"})).unwrap();
    assert_eq!(s.feeds().iter().map(|f| f.folder.as_str()).collect::<Vec<_>>(), ["Job/Boats&IhU-ships/Harbour News", "Job/Port"]);

    // As they were on opening again, and still read into the right place.
    let mut s = opened_again(s);
    assert_eq!(folders(&s), ["Job", "Job/Boats&IhU-ships", "Job/Boats&IhU-ships/Harbour News", "Job/Port", "Deleted Items"]);
    assert!(s.is_feed_group(&account(&s), "Job"));
    read(&mut s, &id, vec![item("a", "One", 30), item("c", "Three", 10)]);
    assert_eq!(view(&mut s, "Job/Boats&IhU-ships/Harbour News"), ["Three", "One"]);
    // A feed's messages name the feed, not where it is.
    assert!(!String::from_utf8_lossy(&s.body_raw(&s.list[0].key.clone()).unwrap()).contains("Boats"));

    // A group removed leaves what was in it where it was; the account's own folders stay.
    on(&mut s, "folder.delete", json!({"folder": "Job"})).unwrap();
    assert_eq!(folders(&s), ["Boats&IhU-ships", "Boats&IhU-ships/Harbour News", "Port", "Deleted Items"]);
    assert_eq!(view(&mut s, "Port"), ["Two"]);
    let own = "Deleted Items";
    assert!(on(&mut s, "folder.delete", json!({"folder": own})).is_err());
    assert!(on(&mut s, "folder.rename", json!({"folder": own, "name": "X"})).is_err());
    assert!(on(&mut s, "folder.move", json!({"folder": own, "parent": "Port"})).is_err());
}

/// Removing a group whose feed is called as something beside the group is: told apart.
#[test]
fn what_leaves_a_group_keeps_a_name_of_its_own() {
    let (mut s, _) = following("feeds-ungroup", vec![]);
    on(&mut s, "folder.create", json!({"name": "News"})).unwrap();
    s.run("feed.add", &json!({"url": OTHER, "name": "News", "group": "News"})).unwrap();
    s.run("feed.add", &json!({"url": "https://third.example/", "name": "Harbour News", "group": "News"})).unwrap();
    on(&mut s, "folder.delete", json!({"folder": "News"})).unwrap();
    assert_eq!(s.feeds().iter().map(|f| f.folder.as_str()).collect::<Vec<_>>(), ["Harbour News", "News (2)", "Harbour News (2)"]);
    // Nor is a long one, given by the user, cut.
    let long = "n".repeat(150);
    on(&mut s, "folder.create", json!({"name": "Long"})).unwrap();
    on(&mut s, "folder.rename", json!({"folder": "News (2)", "name": long})).unwrap();
    on(&mut s, "folder.move", json!({"folder": long, "parent": "Long"})).unwrap();
    on(&mut s, "folder.delete", json!({"folder": "Long"})).unwrap();
    assert_eq!(s.feeds()[1].folder, long);
}

/// Feeds kept from AI agents are still, all unfollowed and others followed in their place.
#[test]
fn feeds_kept_from_agents_stay_so() {
    let (mut s, id) = following("feeds-agents-kept", vec![]);
    s.run("options.agentsAccount", &json!({"account": account(&s), "on": false})).unwrap();
    s.run("feed.remove", &json!({"feed": id})).unwrap();
    s.run("feed.add", &json!({"url": OTHER})).unwrap();
    assert_eq!(s.prefs.agents_hidden, [account(&s)]);
}

#[test]
fn groups_go_only_so_deep() {
    let (mut s, _) = following("feeds-deep", vec![]);
    let mut path = String::new();
    for n in ["a", "b", "c", "d"] {
        path = on(&mut s, "folder.create", json!({"name": n, "parent": path})).unwrap()["created"].as_str().unwrap().to_string();
    }
    assert!(on(&mut s, "folder.create", json!({"name": "e", "parent": path})).is_err());
    on(&mut s, "folder.create", json!({"name": "x"})).unwrap();
    assert!(on(&mut s, "folder.move", json!({"folder": "a", "parent": "x"})).is_err(), "five deep, moved");
    on(&mut s, "folder.move", json!({"folder": "Harbour News", "parent": path})).unwrap();
}

const OPML: &str = r#"<opml version="2.0"><body>
  <outline text="Tech"><outline text="Kernels" type="rss" xmlUrl="https://kernels.example/feed"/>
    <outline text="Deep"><outline type="rss" xmlUrl="https://deep.example/rss"/></outline></outline>
  <outline text="Kernels" type="rss" xmlUrl="https://kernels.example/other"/>
  <outline text="Harbour" type="rss" xmlUrl="https://news.example/feed.xml"/>
</body></opml>"#;

#[test]
fn a_list_of_feeds_comes_in_and_goes_out() {
    let (mut s, _) = following("feeds-opml", vec![]);
    let dir = std::env::temp_dir().join(format!("mailcraft-opml-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (list, out) = (dir.join("in.opml"), dir.join("out.opml"));
    std::fs::write(&list, OPML).unwrap();
    on(&mut s, "folder.create", json!({"name": "tech"})).unwrap();
    let r = s.run("feed.import", &json!({"path": list})).unwrap();
    assert_eq!(r, json!({"added": 3, "already": 1, "leftOut": 0}));
    assert_eq!(folders(&s), ["Harbour News", "Kernels", "tech", "tech/Deep", "tech/Deep/deep.example", "tech/Kernels", "Deleted Items"]);
    assert_eq!(asked(&mut s).len(), 3, "each is read");
    // One that can't be read says so in its place, not one notice for each of a list.
    let id = s.feeds()[1].id.clone();
    let said = s.notices.len();
    came(&mut s, &id, FeedRead::Failed { error: "no".into() });
    assert_eq!((s.notices.len(), s.feeds()[1].error.as_deref()), (said, Some("no")));
    // Again: nothing twice.
    assert_eq!(s.run("feed.import", &json!({"path": list})).unwrap()["added"], 0);

    s.run("feed.signIn", &json!({"feed": "https://deep.example/rss", "user": "robin", "password": "hunter2"})).unwrap();
    assert_eq!(s.run("feed.export", &json!({"path": out})).unwrap()["feeds"], 4);
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(!written.contains("robin") && !written.contains("hunter2"), "{written}");
    let mut other = sample_session("feeds-opml-2");
    other.run("feed.import", &json!({"path": out})).unwrap();
    assert_eq!(folders(&other), folders(&s));
    std::fs::write(&list, "not a list").unwrap();
    assert!(other.run("feed.import", &json!({"path": list})).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_list_longer_than_can_be_followed_says_what_was_left() {
    let mut s = sample_session("feeds-many-listed");
    let outlines: String = (0..MAX_FEEDS + 7).map(|n| format!(r#"<outline text="Same" xmlUrl="https://f{n}.example/"/>"#)).collect();
    let r = s.import_feeds(format!("<opml><body>{outlines}</body></opml>").as_bytes()).unwrap();
    assert_eq!(r, json!({"added": MAX_FEEDS, "already": 0, "leftOut": 7}));
    let names: std::collections::HashSet<String> = folders(&s).into_iter().map(|f| f.to_lowercase()).collect();
    assert_eq!(names.len(), MAX_FEEDS + 1);
}

fn page(urls: &[&str]) -> FeedRead {
    FeedRead::Page { found: urls.iter().map(|u| FoundFeed { url: u.to_string(), title: "Found".into() }).collect() }
}

#[test]
fn a_sites_feeds_are_found_on_its_page() {
    // One: followed.
    let mut s = sample_session("feeds-found");
    let add = |s: &mut Session, url: &str| s.run("feed.add", &json!({"url": url})).unwrap()["feed"].as_str().unwrap().to_string();
    let one = add(&mut s, "https://one.example/");
    s.take_jobs();
    came(&mut s, &one, page(&["https://one.example/rss"]));
    let sent = s.take_jobs();
    let Some(Job::FetchFeed { feed, .. }) = sent.iter().find(|j| matches!(j, Job::FetchFeed { .. })) else { panic!("{sent:?}") };
    assert_eq!((feed.url.as_str(), feed.page.as_str()), ("https://one.example/rss", "https://one.example/"));
    read(&mut s, &one, vec![item("a", "One", 5)]);
    assert!(s.take_feed_waiting().is_none());

    // Several: the user chooses, and nothing is read meanwhile.
    let two = add(&mut s, "https://two.example/");
    came(&mut s, &two, page(&["https://two.example/rss", "https://two.example/comments", "https://one.example/rss"]));
    assert_eq!(s.take_feed_waiting(), Some(two.clone()));
    assert!(s.take_feed_waiting().is_none(), "asked once");
    let listed = s.run("feed.list", &json!({})).unwrap();
    assert_eq!((&listed[1]["waits"], listed[1]["found"].as_array().unwrap().len()), (&json!("choice"), 2), "less the one followed");
    s.take_jobs();
    s.clock.now += 100_000;
    s.tick();
    assert!(!asked(&mut s).iter().any(|(id, ..)| *id == two));
    assert!(s.run("feed.choose", &json!({"feed": two, "url": "https://elsewhere.example/"})).is_err());
    assert!(s.run("feed.signIn", &json!({"feed": two, "user": "a", "password": "b"})).is_err());
    s.run("feed.choose", &json!({"feed": two, "url": "https://two.example/comments"})).unwrap();
    assert_eq!(asked(&mut s)[0].1, "https://two.example/comments");
    // A page found on a page isn't followed further.
    came(&mut s, &two, page(&["https://two.example/deeper"]));
    assert!(asked(&mut s).is_empty());
    assert!(s.feeds()[1].error.as_deref().unwrap().contains("names no feed"));

    // One already read whose address gives a page now keeps what it is.
    came(&mut s, &one, page(&["https://one.example/new"]));
    assert_eq!(s.feeds()[0].url, "https://one.example/rss");
    assert!(s.feeds()[0].error.is_some());
}

fn passwords(s: &mut Session) -> Vec<(String, String, Option<bool>)> {
    let jobs = s.take_jobs().into_iter();
    jobs.filter_map(|j| if let Job::FeedPassword { feed, password, remember } = j { Some((feed.user, password.0, remember)) } else { None }).collect()
}

#[test]
fn a_feed_is_signed_in_to() {
    let mut s = sample_session("feeds-sign-in");
    let id = s.run("feed.add", &json!({"url": URL})).unwrap()["feed"].as_str().unwrap().to_string();
    came(&mut s, &id, FeedRead::SignIn { refused: false });
    assert_eq!((s.take_feed_waiting(), s.feeds()[0].waits), (Some(id.clone()), FeedWait::SignIn));
    for (user, password) in [("", "x"), ("a:b", "x"), ("a\nb", "x"), ("robin", ""), ("robin", "a\r\nX: y")] {
        assert!(s.run("feed.signIn", &json!({"feed": id, "user": user, "password": password})).is_err(), "{user:?} {password:?}");
    }
    let sign_in =
        |s: &mut Session, user: &str, pw: &str| s.run("feed.signIn", &json!({"feed": id, "user": user, "password": pw, "remember": true})).unwrap();
    s.take_jobs();
    sign_in(&mut s, "robin", "wrong");
    assert_eq!(passwords(&mut s), [("robin".into(), "wrong".into(), None)], "nothing to remember in an installed copy");
    came(&mut s, &id, FeedRead::SignIn { refused: true });
    assert!(s.take_feed_waiting().is_some() && s.feeds()[0].error.is_some());
    // A password refused isn't sent again by itself.
    s.clock.now += 100_000;
    s.tick();
    assert!(asked(&mut s).is_empty());
    s.portable = true;
    sign_in(&mut s, "alex", "right");
    assert_eq!(passwords(&mut s), [("robin".into(), String::new(), None), ("alex".into(), "right".into(), Some(true))]);
    read(&mut s, &id, vec![]);
    assert!(s.feeds()[0].waits.is_nothing() && s.feeds()[0].error.is_none());
    // Nowhere in what's kept.
    let kept = serde_json::to_string(s.feeds()).unwrap();
    assert!(!kept.contains("right") && kept.contains("alex"));

    // Started again without its password: read, and asked for once.
    came(&mut s, &id, FeedRead::SignIn { refused: false });
    let mut s = opened_again(s);
    s.tick();
    assert_eq!(asked(&mut s).len(), 1);
    came(&mut s, &id, FeedRead::SignIn { refused: false });
    assert_eq!(s.take_feed_waiting(), Some(id.clone()));
    s.run("feed.remove", &json!({"feed": id})).unwrap();
    assert_eq!(passwords(&mut s), [("alex".into(), String::new(), None)], "forgotten with the feed");
}

/// The page a user signed in to names the feed: on that very server the sign-in goes along; on
/// another (its host, scheme or port) it's forgotten first, under the address it was kept for.
#[test]
fn a_sign_in_stays_with_the_server_it_was_given_for() {
    for (n, (url, goes)) in [
        ("https://site.example/rss", true),
        ("https://SITE.example:443/rss", true),
        ("https://other.example/rss", false),
        ("https://www.site.example/rss", false),
        ("http://site.example/rss", false),
        ("https://site.example:8443/rss", false),
    ]
    .into_iter()
    .enumerate()
    {
        for choose in [false, true] {
            let mut s = sample_session(&format!("feeds-origin-{n}-{choose}"));
            let id = s.run("feed.add", &json!({"url": "https://site.example/"})).unwrap()["feed"].as_str().unwrap().to_string();
            came(&mut s, &id, FeedRead::SignIn { refused: false });
            s.portable = true;
            s.run("feed.signIn", &json!({"feed": id, "user": "robin", "password": "pw", "remember": true})).unwrap();
            let found = if choose { vec![url, "https://site.example/more"] } else { vec![url] };
            came(&mut s, &id, page(&found));
            if choose {
                s.take_jobs();
                s.run("feed.choose", &json!({"feed": id, "url": url})).unwrap();
            }
            let jobs = s.take_jobs();
            let at = jobs.iter().rposition(|j| matches!(j, Job::FetchFeed { .. })).unwrap();
            let Job::FetchFeed { feed, .. } = &jobs[at] else { panic!() };
            assert_eq!((feed.url.as_str(), feed.user.as_str()), (url, if goes { "robin" } else { "" }), "{choose}");
            // Before the read, so nothing's left that could answer for it.
            let forgotten: Vec<&str> = jobs[..at]
                .iter()
                .filter_map(
                    |j| if let Job::FeedPassword { feed, password, .. } = j { password.0.is_empty().then_some(feed.url.as_str()) } else { None },
                )
                .collect();
            assert_eq!(forgotten, if goes { vec![] } else { vec!["https://site.example/"] }, "{url}");
            assert_eq!((s.feeds()[0].user.is_empty(), s.feed_remembered(&id)), (!goes, goes), "{url}");
        }
    }
}

/// A sign-in refused changes nothing: another user's, given while the site's feeds wait to be
/// chosen from, forgot the password of the one the feed is signed in to with.
#[test]
fn a_sign_in_refused_forgets_nothing() {
    let mut s = sample_session("feeds-refused-sign-in");
    let id = s.run("feed.add", &json!({"url": "https://site.example/"})).unwrap()["feed"].as_str().unwrap().to_string();
    came(&mut s, &id, FeedRead::SignIn { refused: false });
    s.run("feed.signIn", &json!({"feed": id, "user": "robin", "password": "pw"})).unwrap();
    came(&mut s, &id, page(&["https://site.example/a", "https://site.example/b"]));
    s.take_jobs();
    assert!(s.run("feed.signIn", &json!({"feed": id, "user": "alex", "password": "other"})).is_err());
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FeedPassword { .. })));
    assert_eq!(s.feeds()[0].user, "robin");
}

fn episode(id: &str, title: &str) -> FeedItem {
    let files = vec![FeedFile { url: format!("https://news.example/{id}.mp3"), mime: "audio/mpeg".into(), size: 1000 }];
    FeedItem { files, ..item(id, title, 10) }
}

#[test]
fn an_items_file_is_downloaded_when_asked_for() {
    let (mut s, id) = following("feeds-files", vec![episode("a", "Episode")]);
    view(&mut s, "Harbour News");
    let key = select(&mut s, "Episode");
    assert_eq!(s.feed_files(&key).len(), 1);
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FetchFeedFile { .. })), "nothing by itself");
    let path = std::env::temp_dir().join(format!("mailcraft-episode-{}.mp3", std::process::id()));
    let save = |s: &mut Session, index: usize, path: &std::path::Path, open: bool| {
        s.run("feed.saveFile", &json!({"index": index, "path": path, "open": open}))
    };
    assert!(save(&mut s, 1, &path, false).is_err());
    assert!(save(&mut s, 0, &path.with_extension("exe"), true).is_err(), "never opens a program");
    let n = save(&mut s, 0, &path, true).unwrap()["download"].as_u64().unwrap();
    assert!(save(&mut s, 0, &path, true).is_err(), "there already");
    let jobs = s.take_jobs();
    let Some(Job::FetchFeedFile { feed, url, .. }) = jobs.iter().find(|j| matches!(j, Job::FetchFeedFile { .. })) else { panic!("{jobs:?}") };
    assert_eq!((feed.id.as_str(), url.as_str()), (id.as_str(), "https://news.example/a.mp3"));
    s.apply(Event::FeedFile { download: n, done: 10, total: 0, end: None });
    assert_eq!((s.feed_downloads()[0].done, s.feed_downloads()[0].total), (10, 1000));
    std::fs::write(&path, "sound").unwrap();
    s.apply(Event::FeedFile { download: n, done: 0, total: 0, end: Some(Ok(())) });
    let done = s.take_feed_file().unwrap();
    assert!(done.open && done.end == Some(Ok(())) && s.feed_downloads().is_empty());
    std::fs::remove_file(&path).unwrap();

    let n = save(&mut s, 0, &path, false).unwrap()["download"].as_u64().unwrap();
    s.run("feed.stopFile", &json!({"download": n})).unwrap();
    assert!(s.take_jobs().contains(&Job::StopFeedFile { download: n }));
    s.apply(Event::FeedFile { download: n, done: 0, total: 0, end: Some(Err("stopped".into())) });
    assert!(s.take_feed_file().is_none(), "one stopped isn't said to have failed");
}

/// A download is its item's wherever that goes, and goes on without it till it's stopped.
#[test]
fn a_download_stays_with_its_item() {
    let (mut s, id) = following("feeds-files-moved", vec![episode("a", "Episode")]);
    view(&mut s, "Harbour News");
    let key = select(&mut s, "Episode");
    let path = std::env::temp_dir().join(format!("mailcraft-moved-{}.mp3", std::process::id()));
    let n = s.run("feed.saveFile", &json!({"index": 0, "path": path})).unwrap()["download"].as_u64().unwrap();
    on(&mut s, "folder.rename", json!({"folder": "Harbour News", "name": "Harbour"})).unwrap();
    view(&mut s, "Harbour");
    let now = select(&mut s, "Episode");
    assert_ne!(now, key);
    assert_eq!(s.summary(&now).unwrap().message_id, s.feed_downloads()[0].item);
    s.run("feed.remove", &json!({"feed": id})).unwrap();
    assert_eq!(s.feed_downloads().len(), 1);
    s.take_jobs();
    s.run("feed.stopFile", &json!({"download": n})).unwrap();
    assert!(s.take_jobs().contains(&Job::StopFeedFile { download: n }));
}

#[test]
fn rules_for_the_feeds_run_on_new_items() {
    let (mut s, id) = following("feeds-rules", vec![item("a", "Old advert", 100)]);
    let feeds = account(&s);
    let rule = |name: &str, account: Value, word: &str, action: Value| json!({"rule": {"name": name, "account": account, "conditions": [{"if": "subject", "value": word}], "actions": [action]}});
    for action in [
        json!({"do": "moveTo", "value": "Harbour News"}),
        json!({"do": "moveToRole", "value": "archive"}),
        json!({"do": "copyTo", "value": {"folder": "INBOX"}}),
    ] {
        assert!(s.run("rules.add", &rule("No", json!(feeds), "x", action.clone())).is_err(), "{action}");
    }
    let among = json!({"do": "moveToAccount", "value": {"account": feeds, "folder": "Harbour News"}});
    assert!(s.run("rules.add", &rule("No", Value::Null, "x", among)).is_err(), "mail among the feeds");
    s.run("rules.add", &rule("Adverts", json!(feeds), "advert", json!({"do": "delete"}))).unwrap();
    s.run("rules.add", &rule("Boats", json!(feeds), "boat", json!({"do": "flag"}))).unwrap();
    // One for every account's mail isn't for them.
    s.run("rules.add", &rule("All mail", Value::Null, "news", json!({"do": "delete"}))).unwrap();
    read(&mut s, &id, vec![item("a", "Old advert", 100), item("b", "An advert", 30), item("c", "A boat", 20), item("d", "Any news", 10)]);
    assert_eq!(view(&mut s, "Harbour News"), ["Any news", "A boat", "Old advert"], "what was there stays, till the rules are run on it");
    assert!(s.list.iter().find(|m| m.subject == "A boat").unwrap().flags.flagged);
    // Deleted by a rule, it isn't back with the next read.
    read(&mut s, &id, vec![item("b", "An advert", 30)]);
    assert_eq!(view(&mut s, "Harbour News").len(), 3);
    assert_eq!(s.run("rules.run", &json!({"index": 0, "inbox": true})).unwrap()["matched"], 1);
    assert_eq!(view(&mut s, "Harbour News"), ["Any news", "A boat"]);
}

#[test]
fn an_item_is_snoozed_and_comes_back() {
    let (mut s, id) = following("feeds-snooze", vec![item("a", "One", 30), item("b", "Two", 20)]);
    view(&mut s, "Harbour News");
    select(&mut s, "One");
    s.run("mail.snooze", &json!({"until": NOW + 5000})).unwrap();
    assert_eq!(view(&mut s, "Harbour News"), ["Two"]);
    assert_eq!(view(&mut s, "Snoozed"), ["One"]);
    assert_eq!(folders(&s), ["Harbour News", "Deleted Items", "Snoozed"]);
    assert!(on(&mut s, "folder.delete", json!({"folder": "Snoozed"})).is_err());
    // Read meanwhile, it isn't filed again; its feed renamed, it comes back to that.
    read(&mut s, &id, vec![item("a", "One", 30), item("b", "Two", 20)]);
    s.run("feed.rename", &json!({"feed": id, "name": "Port"})).unwrap();
    assert_eq!(view(&mut s, "Port"), ["Two"]);
    s.clock.now = NOW + 5001;
    s.tick();
    assert_eq!(view(&mut s, "Port"), ["Two", "One"]);
    assert!(!s.list.iter().find(|m| m.subject == "One").unwrap().flags.seen);

    // A feed removed takes what it had snoozed with it.
    s.run("feed.add", &json!({"url": OTHER})).unwrap();
    view(&mut s, "Port");
    select(&mut s, "Two");
    s.run("mail.snooze", &json!({"until": NOW + 9000})).unwrap();
    s.run("feed.remove", &json!({"feed": id})).unwrap();
    assert!(view(&mut s, "Snoozed").is_empty() && s.snoozes.is_empty());
}

#[test]
fn an_agent_kept_from_the_feeds_does_nothing_to_them() {
    let (mut s, id) = following("feeds-agent-more", vec![episode("a", "Episode")]);
    let feeds = account(&s);
    s.prefs.agents_hidden.push(feeds);
    for (c, v) in [
        ("feed.choose", json!({"feed": id, "url": URL})),
        ("feed.signIn", json!({"feed": id, "user": "a", "password": "b"})),
        ("feed.export", json!({"path": "nowhere"})),
    ] {
        assert!(s.run_for_agent(c, &v).is_err(), "{c}");
    }
}

/// A rule for the feeds stays with them: never an account's added after they went, nor every
/// account's on another computer; and it's there for the feeds followed next.
#[test]
fn a_rule_for_the_feeds_is_never_for_mail() {
    let (mut s, id) = following("feeds-rules-left", vec![]);
    let feeds = account(&s);
    let rule = json!({"name": "Adverts", "account": feeds, "conditions": [{"if": "every"}], "actions": [{"do": "delete"}]});
    s.run("rules.add", &json!({"rule": rule})).unwrap();
    s.run("feed.remove", &json!({"feed": id})).unwrap();
    let mut s = opened_again(s);
    let added = s.run("account.add", &json!({"email": "me@studio.example", "local": true})).unwrap();
    assert_ne!(added["account"], json!(feeds));
    assert!(s.accounts.iter().all(|a| a.config.id != feeds));
    let file = s.rules_file().unwrap();
    let taken = sample_session("feeds-rules-elsewhere").rules_in_file(&file).unwrap().0;
    assert!(matches!(taken.as_slice(), [(r, true)] if !r.enabled && r.account.as_deref().is_some_and(crate::is_feeds_id)), "{taken:?}");
    // Nor does a rule for mail take it to feeds followed later, which would stop every rule from
    // being saved then.
    let into =
        json!({"name": "In", "conditions": [{"if": "every"}], "actions": [{"do": "moveToAccount", "value": {"account": feeds, "folder": "X"}}]});
    assert!(s.run("rules.add", &json!({"rule": into})).unwrap_err().to_string().contains("feeds"));
    let mail = json!({"name": "Mail", "conditions": [{"if": "subject", "value": "x"}], "actions": [{"do": "moveTo", "value": "INBOX"}]});
    s.run("rules.add", &json!({"rule": mail})).unwrap();
    s.run("feed.add", &json!({"url": URL})).unwrap();
    assert_eq!(s.rules[0].account.as_deref(), s.feeds_account());
    s.run("feed.add", &json!({"url": OTHER})).unwrap();
    s.run("rules.add", &json!({"rule": {"name": "More", "conditions": [{"if": "bulk"}], "actions": [{"do": "flag"}]}})).unwrap();
}

/// A rule for one feed is for its items alone, whoever wrote them.
#[test]
fn a_rule_names_its_feed() {
    let (mut s, one) = following("feeds-rule-one", vec![]);
    let two = s.run("feed.add", &json!({"url": OTHER})).unwrap()["feed"].as_str().unwrap().to_string();
    let rule = json!({"name": "One", "account": account(&s), "conditions": [{"if": "feed", "value": one}], "actions": [{"do": "flag"}]});
    s.run("rules.add", &json!({"rule": rule})).unwrap();
    read(&mut s, &one, vec![item("a", "One", 30)]);
    read(&mut s, &two, vec![item("b", "Two", 20)]);
    let flagged = |s: &mut Session, n: usize| {
        let folder = s.feeds()[n].folder.clone();
        view(s, &folder);
        s.list[0].flags.flagged
    };
    assert!(flagged(&mut s, 0) && !flagged(&mut s, 1));
}

/// Groups in a list whose names feeds have here, or the account's own folders: one of each, not
/// one for each feed in it.
#[test]
fn a_listed_group_is_made_once() {
    let mut s = sample_session("feeds-opml-named");
    s.run("feed.add", &json!({"url": URL, "name": "Tech"})).unwrap();
    let feeds = |group: &str| (0..3).map(|n| format!(r#"<outline text="{n}" xmlUrl="https://{n}.{}.example/"/>"#, group.len())).collect::<String>();
    let list: String = ["Tech", "Snoozed"].iter().map(|g| format!(r#"<outline text="{g}">{}</outline>"#, feeds(g))).collect();
    s.import_feeds(format!("<opml><body>{list}</body></opml>").as_bytes()).unwrap();
    let mut groups: Vec<String> = s.feed_groups().map(|f| f.path.clone()).collect();
    groups.sort();
    assert_eq!(groups, ["Snoozed (2)", "Tech (2)"]);
}

/// Two names that aren't in English letters are two, though what they're written as differs only
/// in case; and one name in two cases is one.
#[test]
fn names_are_told_apart_as_they_are_read() {
    let (mut s, _) = following("feeds-names", vec![]);
    let make = |s: &mut Session, name: &str| on(s, "folder.create", json!({"name": name})).is_ok();
    // `&AOQ-` and `&aoq-`, of the same letters.
    assert!(make(&mut s, "\u{e4}") && make(&mut s, "\u{6a8a}"));
    assert!(!make(&mut s, "\u{c4}"));
}

/// An answer that was on its way as the feed was signed in to doesn't undo that.
#[test]
fn an_answer_to_an_earlier_read_is_no_answer_now() {
    let (mut s, id) = following("feeds-late", vec![]);
    let feeds = account(&s);
    s.run("feed.refresh", &json!({"feed": id})).unwrap();
    let asked = s.feed_asked(&id).unwrap();
    s.run("feed.signIn", &json!({"feed": id, "user": "robin", "password": "right"})).unwrap();
    s.apply(Event::FeedFetched { account: feeds, feed: id.clone(), asked, read: FeedRead::SignIn { refused: true } });
    assert!(s.feeds()[0].waits.is_nothing() && s.feed_reading(&id) && s.take_feed_waiting().is_none());
    came(&mut s, &id, FeedRead::SignIn { refused: true });
    assert_eq!(s.take_feed_waiting(), Some(id.clone()));
    // Send / Receive doesn't send what was refused again; asked for by name, it's read.
    s.take_jobs();
    s.sync_all(None);
    assert!(asked_for(&mut s).is_empty());
    s.run("feed.refresh", &json!({"feed": id})).unwrap();
    assert_eq!(asked_for(&mut s).len(), 1);
}

fn asked_for(s: &mut Session) -> Vec<(String, String, String)> {
    super::asked(s)
}

/// A folder whose feed is lost (the list of them damaged) can be taken away; nothing else is.
#[test]
fn a_folder_no_feed_has_can_go() {
    let (s, _) = following("feeds-lost", vec![item("a", "One", 30)]);
    let feeds = account(&s);
    let store = s.store.clone().unwrap();
    store.save_account_doc(&feeds, "feeds.json", &Vec::<u8>::new()).unwrap();
    let mut s = opened_again(s);
    assert!(s.feeds().is_empty());
    assert!(on(&mut s, "folder.delete", json!({"folder": "Deleted Items"})).is_err());
    on(&mut s, "folder.delete", json!({"folder": "Harbour News"})).unwrap();
    assert_eq!(folders(&s), ["Deleted Items"]);
}

/// Working offline, a download stops and a feed being read is due once that's over.
#[test]
fn working_offline_stops_the_feeds() {
    let (mut s, id) = following("feeds-offline", vec![episode("a", "Episode")]);
    view(&mut s, "Harbour News");
    select(&mut s, "Episode");
    let path = std::env::temp_dir().join("mailcraft-never-made.mp3");
    let n = s.run("feed.saveFile", &json!({"index": 0, "path": path})).unwrap()["download"].as_u64().unwrap();
    s.run("feed.refresh", &json!({"feed": id})).unwrap();
    s.set_work_offline(true);
    let jobs = s.take_jobs();
    assert!(jobs.contains(&Job::StopFeedFile { download: n }) && !jobs.iter().any(|j| matches!(j, Job::FetchFeed { .. })), "{jobs:?}");
    assert!(s.feed_downloads().is_empty() && !s.feed_reading(&id));
    s.tick();
    assert!(asked_for(&mut s).is_empty());
    s.set_work_offline(false);
    s.tick();
    assert_eq!(asked_for(&mut s).len(), 1);
}

/// A page with no feed on it, or none that isn't followed, isn't looked in every hour.
#[test]
fn a_page_with_no_feed_is_looked_in_once_a_day() {
    let mut s = sample_session("feeds-page-none");
    let id = s.run("feed.add", &json!({"url": "https://one.example/"})).unwrap()["feed"].as_str().unwrap().to_string();
    came(&mut s, &id, page(&[]));
    s.take_jobs();
    let mut s = opened_again(s);
    s.clock.now += 80_000;
    s.tick();
    assert!(asked_for(&mut s).is_empty());
    // The site only being worked on, the feed is back by itself, and kept up to date.
    s.clock.now += 10_000;
    s.tick();
    assert_eq!(asked_for(&mut s).len(), 1);
    read(&mut s, &id, vec![item("a", "One", 5)]);
    s.take_jobs();
    s.clock.now += 100_000;
    s.tick();
    assert_eq!(asked_for(&mut s).len(), 1);
}

/// A portable copy that kept a feed's password says so after it started again, so signing in
/// anew doesn't forget it.
#[test]
fn a_password_kept_is_known_to_be() {
    let (mut s, id) = following("feeds-password-kept", vec![]);
    s.portable = true;
    s.run("feed.signIn", &json!({"feed": id, "user": "robin", "password": "right", "remember": true})).unwrap();
    read(&mut s, &id, vec![]);
    let mut s = opened_again(s);
    s.portable = true;
    assert!(!s.feed_remembered(&id));
    s.run("feed.refresh", &json!({"feed": id})).unwrap();
    came(&mut s, &id, FeedRead::SignIn { refused: true });
    assert!(s.feed_remembered(&id));
    s.run("feed.signIn", &json!({"feed": id, "user": "robin", "password": "right", "remember": false})).unwrap();
    read(&mut s, &id, vec![]);
    assert!(!s.feed_remembered(&id), "as the user said since");
}
