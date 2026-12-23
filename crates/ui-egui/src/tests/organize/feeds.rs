//! News feeds in the window (issue #543): a feed added in its dialog, its folder and menus, its
//! items in the list and the reading pane, what isn't for them, and what an empty one says.

use egui::accesskit::Role;
use mailcraft_engine::mime::feed::read_feed;
use mailcraft_engine::model::feed::FeedRead;

use super::*;

mod more;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 900.0);

const HARBOUR: &str = "<rss version='2.0'><channel><title>Harbour News</title><link>https://news.example/</link>\
    <item><title>Ferry back in service</title><link>https://news.example/ferry</link><guid>1</guid>\
    <pubDate>Tue, 13 Oct 2026 09:00:00 GMT</pubDate><description>&lt;p&gt;The first boat leaves at &lt;b&gt;six&lt;/b&gt;.&lt;/p&gt;</description></item>\
    <item><title>New crane</title><guid>2</guid><pubDate>Mon, 12 Oct 2026 09:00:00 GMT</pubDate><description>It is tall.</description></item>\
    </channel></rss>";

/// The feeds being read answered, each as `read` makes it.
fn answered(a: &mut MailApp, read: impl Fn(&str) -> FeedRead) {
    let account = a.session.feeds_account().expect("the feeds' account").to_string();
    for f in a.session.feeds().to_vec() {
        assert!(a.session.feed_reading(&f.id), "{} was asked for", f.url);
        a.session.apply(MailEvent::FeedFetched {
            account: account.clone(),
            asked: a.session.feed_asked(&f.id).unwrap(),
            read: read(&f.url),
            feed: f.id,
        });
    }
}

fn whole(xml: &str) -> impl Fn(&str) -> FeedRead {
    let xml = xml.to_string();
    move |url| {
        let feed = read_feed(xml.as_bytes(), "application/rss+xml", url).unwrap();
        FeedRead::Read { feed: Box::new(feed), etag: String::new(), modified: String::new() }
    }
}

/// The sample with Harbour News followed and read, its folder shown.
fn following(name: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    a.session.run("feed.add", &json!({"url": "https://news.example/feed.xml", "open": true})).unwrap();
    answered(&mut a, whole(HARBOUR));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    (a, ctx)
}

fn labels(ctx: &egui::Context, a: &mut MailApp, role: Role) -> Vec<String> {
    let mut all = named(ctx, a, SIZE);
    // As they are down the window.
    all.retain(|n| n.role == role);
    all.sort_by(|x, y| x.centre().map_or(0.0, |c| c.y).total_cmp(&y.centre().map_or(0.0, |c| c.y)));
    all.into_iter().filter_map(|n| n.label).collect()
}

/// What a right click at `at` brought up: what's drawn that wasn't.
fn opened(ctx: &egui::Context, a: &mut MailApp, at: egui::Pos2) -> Vec<String> {
    let mut before = drawn_strings(ctx, a, SIZE);
    click_at(ctx, a, at, egui::PointerButton::Secondary, Modifiers::NONE);
    frame(ctx, a, vec![]);
    let mut now = drawn_strings(ctx, a, SIZE);
    now.retain(|t| before.iter().position(|b| b == t).map(|i| before.swap_remove(i)).is_none());
    now
}

/// Its row in the folder pane, right-clicked: what the menu has.
fn menu_of(ctx: &egui::Context, a: &mut MailApp, row: &str) -> Vec<String> {
    let at = named(ctx, a, SIZE)
        .iter()
        .filter(|n| n.label.as_deref().is_some_and(|l| l == row || l.starts_with(&format!("{row}, "))))
        .filter_map(|n| n.centre())
        .find(|c| c.x < 260.0)
        .unwrap_or_else(|| panic!("{row} in the folder pane"));
    let said = opened(ctx, a, at);
    frame(ctx, a, vec![key(Key::Escape, Modifiers::NONE)]);
    frame(ctx, a, vec![]);
    said
}

/// New items › News feed… asks for an address; once it's one, Add follows it and shows its
/// folder, which takes the feed's own name when it's read, and its items, newest first.
#[test]
fn a_feed_is_added_in_its_dialog_and_shows_its_items() {
    let (mut a, _) = app("feed-added");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Dialog(Dialog::add_feed(None)));
    frame(&ctx, &mut a, vec![]);
    // Each field is named by the label over it.
    let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
    let nodes = out.platform_output.accesskit_update.expect("AccessKit is on").nodes;
    let label = |id: &egui::accesskit::NodeId| nodes.iter().find(|(x, _)| x == id).and_then(|(_, n)| n.label().or(n.value()).map(str::to_string));
    let fields: Vec<String> =
        nodes.iter().filter(|(_, n)| n.role() == Role::TextInput).flat_map(|(_, n)| n.labelled_by()).filter_map(label).collect();
    assert_eq!(fields, ["Address of a feed or a website", "Name (optional)"]);
    // Not an address: Enter adds nothing.
    frame(&ctx, &mut a, vec![Event::Text("news".into())]);
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(a.session.feeds().is_empty() && a.ui.dialog.is_some());
    frame(&ctx, &mut a, vec![Event::Text(".example/feed.xml".into())]);
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Add");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "{:?}", a.ui.dialog);
    assert_eq!(a.session.feeds().len(), 1);
    // Being read: the list says so.
    assert!(has(&drawn_strings(&ctx, &mut a, SIZE), "Reading the feed…"));

    answered(&mut a, whole(HARBOUR));
    frame(&ctx, &mut a, vec![]);
    let mut rows = named(&ctx, &mut a, SIZE);
    rows.retain(|n| n.role == Role::TreeItem);
    rows.sort_by(|x, y| x.rect.unwrap().min.y.total_cmp(&y.rect.unwrap().min.y));
    let rows: Vec<String> = rows.into_iter().filter_map(|n| n.label).collect();
    // The feeds first, then the Deleted Items they share.
    assert!(rows.iter().position(|r| r.starts_with("Harbour News")) < rows.iter().rposition(|r| r == "Deleted Items"), "{rows:?}");
    assert!(rows.iter().any(|r| r == "Harbour News, Unread: 2"), "{rows:?}");
    let items = labels(&ctx, &mut a, Role::ListItem);
    assert!(!items.iter().any(|i| i.contains("https://")), "its text alone in the list: {items:?}");
    assert!(items.len() == 2 && items[0].contains("Ferry back in service") && items[1].contains("New crane"), "{items:?}");
    assert!(has(&drawn_strings(&ctx, &mut a, SIZE), "RSS feeds"));

    // Followed already: said in the dialog, which stays.
    a.act(crate::Action::Dialog(Dialog::add_feed(None)));
    a.act(crate::Action::Submit("feed.add", json!({"url": "https://news.example/feed.xml"})));
    assert!(matches!(&a.ui.dialog, Some(Dialog::AddFeed { error: Some(_), .. })), "{:?}", a.ui.dialog);
}

/// An item opens in the reading pane with its page beside it, and none of what answers a
/// sender; one with no page has no way to it. Mail keeps all its own.
#[test]
fn an_item_has_its_page_where_mail_has_reply() {
    let (mut a, ctx) = following("feed-item");
    let keys = a.session.row_keys().to_vec();
    a.run("list.open", json!({"key": keys[0].to_id()}));
    frame(&ctx, &mut a, vec![]);
    let pane = |ctx: &egui::Context, a: &mut MailApp| -> Vec<String> {
        named(ctx, a, SIZE)
            .into_iter()
            .filter(|n| n.role == Role::Button && n.centre().is_some_and(|c| c.x > 600.0 && c.y > 140.0))
            .filter_map(|n| n.label)
            .collect()
    };
    let shown = pane(&ctx, &mut a);
    assert!(shown.iter().any(|b| b == "Open web page") && shown.iter().any(|b| b == "Forward"), "{shown:?}");
    for no in ["Reply", "Reply all", "React", "Add to contacts"] {
        assert!(!shown.iter().any(|b| b == no), "{no}: {shown:?}");
    }
    assert!(has(&drawn_strings(&ctx, &mut a, SIZE), "https://news.example/ferry"), "its page under its text");
    a.session.notices.clear();
    click_named(&ctx, &mut a, "Open web page");
    frame(&ctx, &mut a, vec![]);
    // The test's services open nothing: that they were asked to is the notice they give.
    assert!(a.session.notices.iter().any(|n| n.text.contains("The link couldn't be opened")), "{:?}", a.session.notices);

    a.run("list.open", json!({"key": keys[1].to_id()}));
    frame(&ctx, &mut a, vec![]);
    let shown = pane(&ctx, &mut a);
    assert!(!shown.iter().any(|b| b == "Open web page"), "{shown:?}");

    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    a.run("list.open", json!({"key": "sample:1:1:INBOX"}));
    frame(&ctx, &mut a, vec![]);
    let shown = pane(&ctx, &mut a);
    assert!(shown.iter().any(|b| b == "Reply") && !shown.iter().any(|b| b == "Open web page"), "{shown:?}");
}

/// The ribbon greys what isn't for an item, and a row's menu leaves it out.
#[test]
fn what_is_for_mail_is_greyed_or_gone_on_an_item() {
    let (mut a, ctx) = following("feed-greyed");
    let first = a.session.row_keys()[0].clone();
    a.run("list.open", json!({"key": first.to_id()}));
    for (id, on) in
        [("mail.reply", false), ("mail.archive", false), ("mail.junk", false), ("mail.forward", true), ("mail.delete", true), ("mail.flag", true)]
    {
        assert_eq!(crate::feeds::for_the_selection(&a.session, id), on, "{id}");
    }
    // As the ribbon draws them.
    let ribbon = named(&ctx, &mut a, SIZE);
    for (label, on) in [("Reply", false), ("Archive", false), ("Delete", true)] {
        let drawn: Vec<bool> =
            ribbon.iter().filter(|n| n.label.as_deref() == Some(label) && n.centre().is_some_and(|c| c.y < 140.0)).map(|n| !n.disabled).collect();
        assert_eq!(drawn, [on], "{label}");
    }
    let at = named(&ctx, &mut a, SIZE).into_iter().find(|n| n.role == Role::ListItem).and_then(|n| n.centre()).unwrap();
    let menu = opened(&ctx, &mut a, at);
    assert!(has(&menu, "Categorize") && has(&menu, "Mark as unread"), "{menu:?}");
    assert!(has(&menu, "Create rule…") && has(&menu, "Snooze"), "{menu:?}");
    for no in ["Report junk", "Ignore"] {
        assert!(!menu.iter().any(|m| m == no), "{no}: {menu:?}");
    }
}

/// The sender of an item is a web site: no card, no menu of what to do with a person.
#[test]
fn an_items_sender_is_nobody_to_write_to() {
    let (mut a, ctx) = following("feed-sender");
    let first = a.session.row_keys()[0].to_id();
    a.run("list.open", json!({"key": first}));
    frame(&ctx, &mut a, vec![]);
    let sender = |ctx: &egui::Context, a: &mut MailApp| {
        let all = named(ctx, a, SIZE);
        let from = |n: &&Named| n.name().is_some_and(|l| l == "Harbour News") && n.centre().is_some_and(|c| c.x > 600.0 && c.y > 140.0);
        all.iter().find(from).and_then(|n| n.centre()).expect("the sender")
    };
    let at = sender(&ctx, &mut a);
    let menu = opened(&ctx, &mut a, at);
    assert!(menu.is_empty(), "{menu:?}");
}

/// Feeds alone, with no mailbox: nothing that needs one is offered, and one can still be added.
#[test]
fn feeds_alone_leave_the_way_to_a_mailbox() {
    let store = scratch_store(Store::open(scratch("feed-alone")).unwrap());
    let mut a = MailApp::new(Session::open(Some(store), Clock::new(NOW, 0)), Box::new(NullBackend), Box::new(NullServices(NOW)));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.run("feed.add", &json!({"url": "https://news.example/feed.xml", "open": true})).unwrap();
    answered(&mut a, whole(HARBOUR));
    frame(&ctx, &mut a, vec![]);
    let all = named(&ctx, &mut a, SIZE);
    assert!(all.iter().filter(|n| n.name().is_some_and(|l| l == "New mail")).all(|n| n.disabled));
    click_named(&ctx, &mut a, "Add account…");
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(a.ui.dialog, Some(Dialog::AddAccount(..))), "{:?}", a.ui.dialog);
}

/// Mail and an item selected together: Archive is for neither, and a Quick Step that files where
/// the feeds have no folder is greyed for an item.
#[test]
fn a_mix_of_mail_and_items_has_what_is_for_both() {
    let (mut a, _) = following("feed-mixed");
    let item = a.session.row_keys()[0].clone();
    let mail = mailcraft_engine::model::MessageKey::from_id("sample:1:1:INBOX").unwrap();
    let archive: mailcraft_engine::QuickStep =
        serde_json::from_value(json!({"name": "Done", "actions": [{"do": "moveToRole", "value": "archive"}]})).unwrap();
    a.session.selection = vec![mail.clone()];
    assert!(crate::feeds::for_the_selection(&a.session, "mail.archive") && crate::feeds::quick_step(&a.session, &archive));
    a.session.selection = vec![mail, item];
    assert!(!crate::feeds::for_the_selection(&a.session, "mail.archive") && !crate::feeds::quick_step(&a.session, &archive));
}

/// Move to offers an item its own feed's folder and Deleted Items, never another feed's; and a
/// feed's folder is renamed as a feed.
#[test]
fn an_item_moves_among_its_own_folders() {
    let (mut a, ctx) = following("feed-move");
    a.session.run("feed.add", &json!({"url": "https://other.example/rss", "name": "Other feed"})).unwrap();
    let first = a.session.row_keys()[0].to_id();
    a.run("list.open", json!({"key": first}));
    a.act(crate::Action::Dialog(Dialog::move_to()));
    frame(&ctx, &mut a, vec![]);
    let count = |all: &[Named], l: &str| all.iter().filter(|n| n.label.as_deref().is_some_and(|x| x.starts_with(l))).count();
    let all = named(&ctx, &mut a, SIZE);
    assert_eq!((count(&all, "Other feed"), count(&all, "Harbour News") >= 2), (1, true), "the other in the folder pane alone");
    let feeds = a.session.feeds_account().unwrap().to_string();
    let f = a.session.folder(&feeds, "Harbour News").unwrap().clone();
    a.act(crate::Action::Dialog(Dialog::rename_folder(&f)));
    frame(&ctx, &mut a, vec![]);
    let said = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&said, "Rename feed") && has(&said, "Feed name") && !has(&said, "Rename folder"), "{said:?}");
}

/// A feed's menu, its heading's and the Deleted Items beside it have what's for feeds and
/// nothing that isn't; removing one is asked first.
#[test]
fn the_menus_are_the_feeds_own() {
    let (mut a, ctx) = following("feed-menus");
    let menu = menu_of(&ctx, &mut a, "Harbour News");
    for item in ["Refresh", "Mark all as read", "Open website", "Copy feed address", "Rename feed…", "Remove feed…"] {
        assert!(menu.iter().any(|m| m == item), "{item}: {menu:?}");
    }
    for no in ["New folder…", "Move folder…", "Update folder", "Delete folder"] {
        assert!(!menu.iter().any(|m| m == no), "{no}: {menu:?}");
    }
    let menu = menu_of(&ctx, &mut a, "RSS feeds");
    for item in ["Add feed…", "Refresh", "Remove all feeds…"] {
        assert!(menu.iter().any(|m| m == item), "{item}: {menu:?}");
    }
    for no in ["Send / Receive", "Rename account…", "Signature…", "New folder…", "Remove account…"] {
        assert!(!menu.iter().any(|m| m == no), "{no}: {menu:?}");
    }

    let feed = a.session.feeds()[0].id.clone();
    a.act(crate::Action::Dialog(Dialog::RemoveFeeds { feed: Some(feed), name: "Harbour News".into() }));
    frame(&ctx, &mut a, vec![]);
    // Enter isn't Remove: it can't be undone.
    assert_eq!(a.session.feeds().len(), 1);
    click_named(&ctx, &mut a, "Remove");
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.feeds().is_empty() && a.session.feeds_account().is_none());
    assert!(!has(&drawn_strings(&ctx, &mut a, SIZE), "RSS feeds"));
}

/// A feed that couldn't be read says why where its items would be, and its folder is marked.
#[test]
fn a_feed_that_couldnt_be_read_says_why() {
    let (mut a, _) = app("feed-failed");
    let ctx = egui::Context::default();
    a.session.run("feed.add", &json!({"url": "https://gone.example/rss", "open": true})).unwrap();
    answered(&mut a, |_| FeedRead::Failed { error: "there's no feed at that address".into() });
    frame(&ctx, &mut a, vec![]);
    let said = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&said, "The last refresh failed: there's no feed at that address"), "{said:?}");
}

/// The feeds' account isn't one of the user's mailboxes: not among those the File page, a rule
/// or a new task is for, nor a place to move mail to.
#[test]
fn the_feeds_arent_a_mailbox_to_pick() {
    let (mut a, ctx) = following("feed-pickers");
    a.ui.backstage = Some(crate::backstage::Backstage::new(crate::backstage::Page::Info));
    frame(&ctx, &mut a, vec![]);
    assert!(!has(&drawn_strings(&ctx, &mut a, SIZE), "Outlook data file"));
    a.ui.backstage = None;
    assert!(crate::dialogs::QuickStepForm::folders(&a.session).iter().all(|f| f != "Harbour News"));
    a.act(crate::Action::Dialog(Dialog::new_task(&a.session, None)));
    frame(&ctx, &mut a, vec![]);
    let named_feeds = named(&ctx, &mut a, SIZE).iter().filter(|n| n.name().is_some_and(|l| l.contains("RSS feeds"))).count();
    assert_eq!(named_feeds, 1, "its heading in the folder pane alone");
    a.ui.dialog = None;
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    a.run("list.open", json!({"key": "sample:1:1:INBOX"}));
    a.act(crate::Action::Dialog(Dialog::move_to()));
    frame(&ctx, &mut a, vec![]);
    let in_dialog = named(&ctx, &mut a, SIZE).into_iter().filter(|n| n.label.as_deref().is_some_and(|l| l.starts_with("Harbour News"))).count();
    assert_eq!(in_dialog, 1, "in the folder pane alone");
}

/// An AI agent that asks to follow a feed, or to leave one, is asked about with its address.
#[test]
fn an_agents_question_names_the_address() {
    let (mut a, _ctx) = following("feed-agent");
    let (said, _) = a.agent_question("feed.add", &json!({"url": "https://elsewhere.example/f.xml"}));
    assert!(said.iter().any(|l| l.contains("https://elsewhere.example/f.xml")), "{said:?}");
    let (said, _) = a.agent_question("feed.remove", &json!({"all": true}));
    assert!(said.iter().any(|l| l.contains("https://news.example/feed.xml")) && said.len() == 3, "{said:?}");
    let first = a.session.row_keys()[0].to_id();
    let (said, _) = a.agent_question("feed.openPage", &json!({"key": first}));
    assert!(said.iter().any(|l| l.contains("https://news.example/ferry")), "{said:?}");
}
