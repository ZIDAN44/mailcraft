//! News feeds in the window: groups, choosing one of a site's, signing in, an item's files,
//! lists of feeds, and the rules for them.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mailcraft_engine::model::feed::FoundFeed;
use mailcraft_engine::model::organize::Condition;
use mailcraft_engine::model::{Event as MailEvent, Job};

use super::*;
use crate::Action;

const PODCAST: &str = "<rss version='2.0'><channel><title>Harbour Radio</title>\
    <item><title>Episode one</title><guid>1</guid><pubDate>Tue, 13 Oct 2026 09:00:00 GMT</pubDate>\
    <enclosure url='https://files.news.example/ep/one.mp3' type='audio/mpeg' length='5000000'/>\
    <enclosure url='https://files.news.example/ep/notes.exe' type='application/octet-stream' length='9'/></item></channel></rss>";

fn feeds(a: &MailApp) -> String {
    a.session.feeds_account().expect("the feeds' account").to_string()
}

/// Services that note what they're asked for, and answer with the paths they have.
struct Asked(Arc<Mutex<Vec<String>>>, PathBuf);
impl crate::Services for Asked {
    fn clock(&self) -> (i64, i32) {
        (NOW, 0)
    }
    fn open_url(&mut self, url: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("page {url}"));
        Ok(())
    }
    fn open_path(&mut self, p: &std::path::Path) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("open {}", p.file_name().unwrap().to_string_lossy()));
        Ok(())
    }
    fn pick_files(&mut self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn save_path(&mut self, name: &str) -> Option<PathBuf> {
        self.0.lock().unwrap().push(format!("save {name}"));
        Some(self.1.join(name))
    }
    fn pick_feeds_file(&mut self) -> Option<PathBuf> {
        Some(self.1.join("MailCraft feeds.opml"))
    }
    fn notify(&mut self, _: &str, _: &str) {}
}

/// A group is made from the heading's menu, a feed added in it and moved out of it; a click folds
/// it, its row then having what's unread in it; and removing it leaves its feeds.
#[test]
fn feeds_are_kept_in_groups() {
    let (mut a, ctx) = following("feed-groups");
    let account = feeds(&a);
    let menu = menu_of(&ctx, &mut a, "RSS feeds");
    assert!(has(&menu, "New group…") && has(&menu, "Import feeds…") && has(&menu, "Export feeds…"), "{menu:?}");
    // No group yet: nowhere to move it to.
    assert!(!has(&menu_of(&ctx, &mut a, "Harbour News"), "Move to group…"));
    a.act(Action::Dialog(Dialog::new_folder(&account, None)));
    frame(&ctx, &mut a, vec![]);
    let said = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&said, "New group") && has(&said, "Group name") && has(&said, "At the top of RSS feeds"), "{said:?}");
    frame(&ctx, &mut a, vec![Event::Text("Town".into())]);
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(a.ui.dialog.is_none() && a.session.is_feed_group(&account, "Town"), "{:?}", a.ui.dialog);

    // Move to group…: the groups alone, by their names.
    assert!(has(&menu_of(&ctx, &mut a, "Harbour News"), "Move to group…"));
    let f = a.session.folder(&account, "Harbour News").unwrap().clone();
    a.act(Action::Dialog(Dialog::move_folder(&f)));
    frame(&ctx, &mut a, vec![]);
    let Some(Dialog::MoveFolder { chosen, .. }) = &mut a.ui.dialog else { panic!("{:?}", a.ui.dialog) };
    *chosen = Some(Some("Town".into()));
    let rows: Vec<Named> = named(&ctx, &mut a, SIZE).into_iter().filter(|n| n.centre().is_some_and(|c| c.x > 300.0)).collect();
    assert!(!rows.iter().any(|n| n.label.as_deref() == Some("Deleted Items") && n.role == Role::Button), "a group or the top");
    click_named(&ctx, &mut a, "Move");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.session.feeds()[0].folder, "Town/Harbour News");

    // The group's own menu, and what folding it shows.
    let menu = menu_of(&ctx, &mut a, "Town");
    for item in ["Add feed…", "New group…", "Rename group…", "Remove group…"] {
        assert!(has(&menu, item), "{item}: {menu:?}");
    }
    for no in ["Open", "Delete folder", "Properties…", "Mark all as read"] {
        assert!(!menu.iter().any(|m| m == no), "{no}: {menu:?}");
    }
    let row = |ctx: &egui::Context, a: &mut MailApp, name: &str| {
        named(ctx, a, SIZE).into_iter().find(|n| n.role == Role::TreeItem && n.label.as_deref().is_some_and(|l| l.starts_with(name)))
    };
    let town = row(&ctx, &mut a, "Town").expect("the group");
    assert_eq!(town.label.as_deref(), Some("Town"));
    let view = a.session.view.clone();
    click_at(&ctx, &mut a, town.centre().unwrap(), egui::PointerButton::Primary, Modifiers::NONE);
    frame(&ctx, &mut a, vec![]);
    assert!(row(&ctx, &mut a, "Harbour News").is_none(), "folded");
    assert_eq!(row(&ctx, &mut a, "Town").unwrap().label.as_deref(), Some("Town, Unread: 2"));
    assert_eq!(a.session.view, view, "a group has nothing to show");

    let g = a.session.folder(&account, "Town").unwrap().clone();
    a.act(Action::Dialog(Dialog::delete_folder(&g)));
    frame(&ctx, &mut a, vec![]);
    assert!(has(&drawn_strings(&ctx, &mut a, SIZE), "Its feeds stay: they move out of it."));
    click_named(&ctx, &mut a, "Remove");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.session.feeds()[0].folder, "Harbour News");
}

/// A site's page with several feeds asks which; closed, the feed's page and menu still offer it.
#[test]
fn a_site_with_several_feeds_asks_which() {
    let (mut a, _) = app("feed-choose");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.run("feed.add", &json!({"url": "https://news.example/", "open": true})).unwrap();
    let found = |n: u8| FoundFeed { url: format!("https://news.example/{n}.xml"), title: format!("Part {n}") };
    answered(&mut a, |_| FeedRead::Page { found: vec![found(1), found(2)] });
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(a.ui.dialog, Some(Dialog::ChooseFeed { .. })), "{:?}", a.ui.dialog);
    let said = drawn_strings(&ctx, &mut a, SIZE);
    assert!(
        has(&said, "news.example has several feeds. Which one do you want to follow?") && has(&said, "Part 1") && has(&said, "Part 2"),
        "{said:?}"
    );
    // Left for later.
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none());
    assert!(has(&drawn_strings(&ctx, &mut a, SIZE), "This website has several feeds: choose the one to follow."));
    click_named(&ctx, &mut a, "Choose a feed…");
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Part 2");
    // Its address, once it's picked: the page may call it anything.
    assert!(has(&drawn_strings(&ctx, &mut a, SIZE), "https://news.example/2.xml"));
    click_named(&ctx, &mut a, "Follow");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "{:?}", a.ui.dialog);
    assert_eq!(a.session.feeds()[0].url, "https://news.example/2.xml");
}

/// A feed that wants a password asks for it, saying where it isn't encrypted; refused, it says
/// so and asks again; a portable copy asks whether to keep it.
#[test]
fn a_feed_with_a_password_asks_for_it() {
    let (mut a, _) = app("feed-sign-in");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.portable = true;
    a.session.run("feed.add", &json!({"url": "http://news.example/private.xml", "open": true})).unwrap();
    answered(&mut a, |_| FeedRead::SignIn { refused: false });
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::SignInFeed { error: None, .. })), "{:?}", a.ui.dialog);
    let said = drawn_strings(&ctx, &mut a, SIZE);
    assert!(said.iter().any(|t| t.contains("isn't encrypted")) && has(&said, "Remember on this computer"), "{said:?}");
    frame(&ctx, &mut a, vec![Event::Text("riley".into())]);
    frame(&ctx, &mut a, vec![key(Key::Tab, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![Event::Text("wrong".into())]);
    click_named(&ctx, &mut a, "Remember on this computer");
    a.session.take_jobs();
    click_named(&ctx, &mut a, "Sign in");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "{:?}", a.ui.dialog);
    answered(&mut a, |_| FeedRead::SignIn { refused: true });
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let Some(Dialog::SignInFeed { user, password, remember, error: Some(_), .. }) = &a.ui.dialog else { panic!("{:?}", a.ui.dialog) };
    assert!(user == "riley" && password.is_empty() && *remember);
}

/// The password goes to the engine with the choice made, and never into the agents' question.
#[test]
fn a_feeds_password_isnt_in_what_an_agents_question_shows() {
    let (mut a, _ctx) = following("feed-agent-password");
    let feed = a.session.feeds()[0].id.clone();
    let (said, details) = a.agent_question("feed.signIn", &json!({"feed": feed, "user": "riley", "password": "s3cret-word"}));
    assert!(said.iter().any(|l| l.contains("riley")) && said.iter().any(|l| l.contains("news.example")), "{said:?}");
    assert!(!format!("{said:?}{details:?}").contains("s3cret-word"), "{said:?} {details:?}");
}

/// An item's files are listed and downloaded when asked: opened once they're here, or put where
/// the user says; a program is only ever saved; and one going on says how far it is.
#[test]
fn an_items_files_are_downloaded_when_asked() {
    let (mut a, _) = app("feed-files");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let dir = scratch("feed-files-saved");
    std::fs::create_dir_all(&dir).unwrap();
    a.services = Box::new(Asked(asked.clone(), dir.clone()));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.run("feed.add", &json!({"url": "https://news.example/pod.xml", "open": true})).unwrap();
    answered(&mut a, whole(PODCAST));
    let first = a.session.row_keys()[0].clone();
    a.run("list.open", json!({"key": first.to_id()}));
    a.session.take_jobs();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let said = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&said, "one.mp3") && said.iter().any(|t| t.ends_with("· files.news.example")), "{said:?}");
    let started = |a: &mut MailApp| -> Vec<(u64, String)> {
        let jobs = a.session.take_jobs().into_iter();
        jobs.filter_map(|j| if let Job::FetchFeedFile { download, path, .. } = j { Some((download, path)) } else { None }).collect()
    };
    assert!(started(&mut a).is_empty(), "nothing comes by itself");

    a.act(Action::FeedFile { key: first.clone(), index: 0, open: false });
    let jobs = started(&mut a);
    assert_eq!(jobs.len(), 1, "{:?}", a.session.notices);
    assert!(jobs[0].1.ends_with("one.mp3") && *asked.lock().unwrap() == ["save one.mp3"]);
    a.session.apply(MailEvent::FeedFile { download: jobs[0].0, done: 1_000_000, total: 5_000_000, end: None });
    frame(&ctx, &mut a, vec![]);
    let said = drawn_strings(&ctx, &mut a, SIZE);
    assert!(said.iter().any(|t| t.starts_with("Downloading… ")) && has(&said, "Stop"), "{said:?}");
    a.session.apply(MailEvent::FeedFile { download: jobs[0].0, done: 5_000_000, total: 5_000_000, end: Some(Ok(())) });
    frame(&ctx, &mut a, vec![]);
    assert_eq!(asked.lock().unwrap().len(), 1, "saved, not opened");

    a.act(Action::FeedFile { key: first.clone(), index: 0, open: true });
    let jobs = started(&mut a);
    assert_eq!(jobs.len(), 1, "{:?}", a.session.notices);
    a.session.apply(MailEvent::FeedFile { download: jobs[0].0, done: 5, total: 5, end: Some(Ok(())) });
    a.feed_files_came();
    assert_eq!(asked.lock().unwrap().last().map(String::as_str), Some("open one.mp3"));

    // A program: never opened from here.
    a.act(Action::FeedFile { key: first, index: 1, open: true });
    assert!(started(&mut a).is_empty());
    assert_eq!(asked.lock().unwrap().len(), 2);
}

/// A download's bar and Stop stay with the item as it moves; the feed gone, Activity has them.
#[test]
fn a_download_can_be_stopped_wherever_its_item_goes() {
    let (mut a, _) = app("feed-file-moved");
    let dir = scratch("feed-file-moved-saved");
    std::fs::create_dir_all(&dir).unwrap();
    a.services = Box::new(Asked(Arc::default(), dir));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.run("feed.add", &json!({"url": "https://news.example/pod.xml", "open": true})).unwrap();
    answered(&mut a, whole(PODCAST));
    let (account, folder) = (feeds(&a), a.session.feeds()[0].folder.clone());
    let key = a.session.row_keys()[0].clone();
    a.run("list.open", json!({"key": key.to_id()}));
    a.act(Action::FeedFile { key, index: 0, open: false });
    assert_eq!(a.session.feed_downloads().len(), 1);
    a.session.run("folder.rename", &json!({"account": account, "folder": folder, "name": "Renamed"})).unwrap();
    a.run("folder.open", json!({"account": account, "folder": "Renamed"}));
    let first = a.session.row_keys()[0].clone();
    a.run("list.open", json!({"key": first.to_id()}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let said = drawn_strings(&ctx, &mut a, SIZE);
    assert!(said.iter().any(|t| t.starts_with("Downloading… ")) && has(&said, "Stop"), "{said:?}");

    a.session.run("feed.remove", &json!({"all": true})).unwrap();
    a.ui.activity.open = true;
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let said = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&said, "one.mp3") && said.iter().any(|t| t.starts_with("Downloading… ")), "{said:?}");
    click_named(&ctx, &mut a, "Stop");
    assert!(a.session.feed_downloads().is_empty());
}

/// The feeds followed go to a file and come back from it, in their groups.
#[test]
fn feeds_go_to_a_file_and_back() {
    let (mut a, _ctx) = following("feed-opml");
    let dir = scratch("feed-opml-saved");
    std::fs::create_dir_all(&dir).unwrap();
    a.services = Box::new(Asked(Arc::default(), dir.clone()));
    let account = feeds(&a);
    a.session.run("folder.create", &json!({"account": account, "name": "Town"})).unwrap();
    a.session.run("folder.move", &json!({"account": account, "folder": "Harbour News", "parent": "Town"})).unwrap();
    a.act(Action::ExportFeeds);
    assert!(dir.join("MailCraft feeds.opml").is_file(), "{:?}", a.session.notices);
    a.act(Action::ImportFeeds);
    assert!(a.session.notices.iter().any(|n| n.text == "Feeds added: 0 · Followed already: 1"), "{:?}", a.session.notices);
    a.session.run("feed.remove", &json!({"all": true})).unwrap();
    a.act(Action::ImportFeeds);
    assert_eq!(a.session.feeds()[0].folder, "Town/Harbour News");
}

/// A feed's rule looked at with no feed followed is what it was; and turned to mail, it doesn't
/// look for the feed's id as words.
#[test]
fn a_rule_for_a_feed_outlives_the_feeds_in_its_form() {
    let (mut a, ctx) = following("feed-rule-left");
    let account = feeds(&a);
    let id = a.session.feeds()[0].id.clone();
    let rule = json!({"name": "One", "account": account, "conditions": [{"if": "feed", "value": id}], "actions": [{"do": "flag"}]});
    a.session.run("rules.add", &json!({"rule": rule})).unwrap();
    a.session.run("feed.remove", &json!({"all": true})).unwrap();
    let form = crate::dialogs::RuleForm::from_rule(0, &a.session.rules[0]);
    a.act(Action::Dialog(Dialog::EditRule(Box::new(form))));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let Some(Dialog::EditRule(f)) = &mut a.ui.dialog else { panic!() };
    f.name = "Another".into();
    let rule = f.to_rule().unwrap();
    assert_eq!((rule.conditions.as_slice(), rule.account.as_ref()), ([Condition::Feed(id)].as_slice(), Some(&account)));
    f.scope = None;
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let Some(Dialog::EditRule(f)) = &a.ui.dialog else { panic!() };
    assert_eq!((f.test, f.text.as_str()), (crate::dialogs::RuleTest::Subject, ""));
}

/// A rule for the feeds looks at what an item has and does what can be done with one.
#[test]
fn a_rule_for_the_feeds_offers_what_is_for_items() {
    let (mut a, ctx) = following("feed-rule");
    let account = feeds(&a);
    a.act(Action::Dialog(Dialog::rule_for_feed(&a.session.feeds()[0].id.clone(), "Harbour News", &account)));
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    // As big as the frames that take the click: the dialog is in their middle.
    let at_size = egui::vec2(1280.0, 800.0);
    let combo = |ctx: &egui::Context, a: &mut MailApp, shown: &str| {
        let all = named(ctx, a, at_size);
        all.iter()
            .find(|n| n.role == Role::ComboBox && n.value.as_deref() == Some(shown))
            .and_then(|n| n.centre())
            .unwrap_or_else(|| panic!("{shown}"))
    };
    let at = combo(&ctx, &mut a, "Mark as read");
    click_at(&ctx, &mut a, at, egui::PointerButton::Primary, Modifiers::NONE);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let offered = drawn_strings(&ctx, &mut a, at_size);
    assert!(["Flag", "Categorize", "Pin"].iter().all(|x| offered.iter().any(|o| o == x)), "{offered:?}");
    assert!(!has(&offered, "Move to folder") && !has(&offered, "Copy to folder"), "{offered:?}");
    // It's for that feed, by its name and not its id.
    assert!(has(&offered, "Is from the feed") && has(&offered, "Harbour News"), "{offered:?}");
    let Some(Dialog::EditRule(f)) = &a.ui.dialog else { panic!() };
    let rule = f.to_rule().unwrap();
    assert_eq!(rule.conditions, [Condition::Feed(a.session.feeds()[0].id.clone())]);
    assert!(crate::dialogs::describe(&a.session, &rule).contains("is from the feed “Harbour News”"));
    // Made for mail and turned to the feeds: what isn't for an item goes.
    let mut d = Dialog::rule_from("sam@studio.example", None);
    let Dialog::EditRule(f) = &mut d else { panic!() };
    f.scope = Some(account);
    f.test = crate::dialogs::RuleTest::To;
    a.ui.dialog = Some(d);
    frame(&ctx, &mut a, vec![]);
    let Some(Dialog::EditRule(f)) = &a.ui.dialog else { panic!() };
    assert!(f.action == crate::dialogs::RuleDo::MarkRead && f.test == crate::dialogs::RuleTest::Subject);
}
