//! UI tests: how much a list holds, said under its name, and a folder's, said on hover (issue
//! #441: the status bar said it before 0.43).

use mailcraft_engine::model::FolderRole;

use super::*;

/// The window's texts, at its usual size.
fn texts(ctx: &egui::Context, a: &mut MailApp, events: Vec<Event>) -> Vec<Drawn> {
    drawn_with(ctx, a, egui::vec2(1280.0, 800.0), events)
}

/// The app, its first frames drawn.
fn shown(name: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    a.session.prefs.animations = false;
    for _ in 0..3 {
        texts(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

#[test]
fn the_list_says_how_much_it_holds_and_how_many_are_selected() {
    let (mut a, ctx) = shown("list-counts");
    let Some(inbox) = a.session.accounts[0].folders.iter().find(|f| f.path == "INBOX").cloned() else { panic!("the sample's Inbox") };
    assert!(inbox.total > inbox.unread && inbox.unread > 0, "{} of {}", inbox.unread, inbox.total);
    let said = format!("{} items · {} unread", inbox.total, inbox.unread);
    let drawn = texts(&ctx, &mut a, vec![]);
    let Some(name) = drawn.iter().rfind(|d| d.text == "Inbox" && d.rect.min.x > 230.0) else { panic!("the list's name: {drawn:?}") };
    let Some(counts) = drawn.iter().find(|d| d.text == said) else { panic!("{said}: {drawn:?}") };
    assert!(counts.rect.min.y >= name.rect.max.y - 1.0 && (counts.rect.min.x - name.rect.min.x).abs() < 1.0, "under the name: {counts:?} {name:?}");

    // Mail on its server and not kept here counts too: the folder's, not the list's.
    if let Some(f) = a.session.accounts[0].folders.iter_mut().find(|f| f.path == "INBOX") {
        f.total = 1234;
    }
    assert!(texts(&ctx, &mut a, vec![]).iter().any(|d| d.text == format!("1,234 items · {} unread", inbox.unread)));

    // Several selected: how many.
    let keys: Vec<String> = a.session.list.iter().take(2).map(|m| m.key.to_id()).collect();
    a.run("list.select", json!({"key": keys[0]}));
    a.run("list.select", json!({"key": keys[1], "add": true}));
    assert!(texts(&ctx, &mut a, vec![]).iter().any(|d| d.text == "2 selected"));

    // The single-line list: after its name, on its one line.
    a.run("view.singleLine", json!({"on": true}));
    a.run("list.select", json!({"key": keys[0]}));
    let drawn = texts(&ctx, &mut a, vec![]);
    let line = format!("Inbox1,234 items · {} unread", inbox.unread);
    assert!(drawn.iter().any(|d| d.text == line), "{line}: {drawn:?}");
}

#[test]
fn a_folder_says_how_much_it_holds_on_hover() {
    let (mut a, ctx) = shown("folder-counts");
    let Some(sent) = a.session.accounts[0].folders.iter().find(|f| f.role == FolderRole::Sent).cloned() else { panic!("the sample's Sent Items") };
    assert!(sent.total > 0);
    let said = crate::list::items(sent.total, 0);
    let drawn = texts(&ctx, &mut a, vec![]);
    assert!(!drawn.iter().any(|d| d.text == said), "not until hovered");
    let Some(row) = drawn.iter().rfind(|d| d.text == "Sent Items" && d.rect.min.x < 230.0).map(|d| d.rect.center()) else { panic!("{drawn:?}") };
    texts(&ctx, &mut a, vec![Event::PointerMoved(row)]);
    let mut seen = false;
    for _ in 0..80 {
        seen |= texts(&ctx, &mut a, vec![]).iter().any(|d| d.text == said);
    }
    assert!(seen, "{said} on hover");
}
