//! A message's subject changed in the window (issue #392): the reading pane's More actions has
//! Edit subject, which makes the subject a box holding it; Enter keeps what's typed, Escape
//! leaves it as it was, and Undo puts the old one back.

use super::*;

const SCREEN: egui::Vec2 = egui::vec2(1280.0, 800.0);
const SUBJECT: &str = "Open call: winter group show";

fn subject_of(a: &MailApp, key: &MessageKey) -> String {
    a.session.summary(key).map(|m| m.subject.clone()).unwrap_or_default()
}

fn shows(ctx: &egui::Context, a: &mut MailApp, label: &str) -> bool {
    named(ctx, a, SCREEN).iter().any(|n| n.name() == Some(label))
}

/// Click what a screen reader names `label` (the last of that name: the reading pane's).
fn click_last(ctx: &egui::Context, a: &mut MailApp, label: &str) {
    let all = named(ctx, a, SCREEN);
    let at = all.iter().filter(|n| n.name() == Some(label)).filter_map(Named::centre).next_back();
    let at = at.unwrap_or_else(|| panic!("no {label} to click: {:?}", all.iter().filter_map(Named::name).collect::<Vec<_>>()));
    click(ctx, a, at);
}

/// The message open in the reading pane, its subject made a box from its More actions.
fn editing(name: &str) -> (MailApp, egui::Context, MessageKey) {
    editing_found(name, None)
}

/// [`editing`], the message found by a search for `query` when there's one.
fn editing_found(name: &str, query: Option<&str>) -> (MailApp, egui::Context, MessageKey) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    if let Some(query) = query {
        a.run("search.run", json!({"query": query}));
        for _ in 0..200 {
            if a.session.list.iter().any(|m| m.subject == SUBJECT) && a.session.search_progress().is_none_or(|p| p.done) {
                break;
            }
            frame(&ctx, &mut a, vec![]);
        }
    }
    let msg = a.session.list.iter().find(|m| m.subject == SUBJECT).map(|m| m.key.clone()).unwrap();
    a.run("list.open", json!({"key": msg.to_id()}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(!shows(&ctx, &mut a, "Subject"), "no box before it's asked for");
    click_last(&ctx, &mut a, "More actions");
    click_last(&ctx, &mut a, "Edit subject");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(shows(&ctx, &mut a, "Subject"), "the subject made a box");
    (a, ctx, msg)
}

#[test]
fn more_actions_edits_the_subject_and_undo_puts_it_back() {
    let (mut a, ctx, msg) = editing("edit-subject-pane");
    // All of it selected: what's typed takes its place.
    frame(&ctx, &mut a, vec![Event::Text("Winter show: applied".into())]);
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(subject_of(&a, &msg), "Winter show: applied");
    assert!(!shows(&ctx, &mut a, "Subject"), "the box gone once it's kept");
    assert!(drawn_strings(&ctx, &mut a, SCREEN).iter().any(|s| s == "Winter show: applied"), "the pane shows the new one");
    a.run("edit.undo", json!({}));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(subject_of(&a, &msg), SUBJECT, "Undo put it back");
}

#[test]
fn escape_leaves_the_subject_as_it_was() {
    let (mut a, ctx, msg) = editing("edit-subject-escape");
    frame(&ctx, &mut a, vec![Event::Text("Not this".into())]);
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(subject_of(&a, &msg), SUBJECT);
    assert!(!shows(&ctx, &mut a, "Subject"), "the box gone");
    assert!(a.session.reading.as_ref().is_some_and(|r| r.key == msg), "the message still open");
}

/// Escape in the box leaves the box alone: a search going on stays (the main window's Escape
/// clears one only from outside a box of its own).
#[test]
fn escape_in_the_box_keeps_the_search() {
    let (mut a, ctx, msg) = editing_found("edit-subject-escape-search", Some("winter"));
    assert!(a.session.search.is_some());
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert!(!shows(&ctx, &mut a, "Subject"), "the box gone");
    assert!(a.session.search.is_some(), "the search kept");
    assert_eq!(subject_of(&a, &msg), SUBJECT);
}
