//! Issue #380: each module's toolbar as the user makes it, Outlook's Customize Toolbar: its
//! buttons in their order, some taken off and others added, its own again; changed from a
//! right-click on the ribbon or File › Options, and fitted to a narrow window as before.

use super::*;
use egui::accesskit::Role;
use mailcraft_engine::Module;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

/// The ribbon's buttons, left to right: what a screen reader calls each.
fn ribbon_buttons(ctx: &egui::Context, a: &mut MailApp, size: egui::Vec2) -> Vec<String> {
    let nodes = named(ctx, a, size);
    let ribbon = a.ui.ribbon_rect.expect("the ribbon");
    let mut on: Vec<(f32, String)> = nodes
        .into_iter()
        .filter(|n| n.role == Role::Button)
        .filter_map(|n| Some((n.rect?, n.label?)))
        .filter(|(r, _)| ribbon.contains(r.center()))
        .map(|(r, l)| (r.left(), l))
        .collect();
    on.sort_by(|x, y| x.0.total_cmp(&y.0));
    on.into_iter().map(|(_, l)| l).collect()
}

/// Where `label` is among the dialog's buttons, the first under the text `under` (a list's name).
fn under(ctx: &egui::Context, a: &mut MailApp, label: &str, under: &str) -> egui::Pos2 {
    let top = drawn_text(ctx, a, SIZE).iter().filter(|d| d.text == under).map(|d| d.rect.bottom()).fold(f32::NAN, f32::max);
    assert!(!top.is_nan(), "no {under}");
    let mut found: Vec<egui::Pos2> = named(ctx, a, SIZE)
        .iter()
        .filter(|n| n.label.as_deref() == Some(label) && !n.disabled)
        .filter_map(Named::centre)
        .filter(|c| c.y > top)
        .collect();
    found.sort_by(|x, y| x.y.total_cmp(&y.y));
    *found.first().unwrap_or_else(|| panic!("no {label} under {under}"))
}

fn mail(a: &MailApp) -> Vec<String> {
    a.session.prefs.toolbars.get("mail").cloned().unwrap_or_default()
}

/// The toolbar draws the buttons chosen, in their order (the issue's: Delete, Flag, Read /
/// Unread, Mark all as read, Send / Receive, a new event), and nothing else; another module's
/// too; a narrow window takes their labels from the end as it did Home's.
#[test]
fn the_toolbar_has_the_buttons_chosen_in_their_order() {
    let (mut a, _) = app("toolbar-chosen");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let own = ribbon_buttons(&ctx, &mut a, SIZE);
    assert!(own.first().is_some_and(|b| b == "New mail") && own.iter().any(|b| b == "Reply"), "{own:?}");
    let mine = ["mail.delete", "mail.flag", "mail.toggleRead", "mail.markAllRead", "mail.sync", "event.create"];
    a.run("view.toolbar", json!({"module": "mail", "items": mine}));
    frame(&ctx, &mut a, vec![]);
    let shown = ribbon_buttons(&ctx, &mut a, SIZE);
    let at = |b: &str| shown.iter().position(|s| s == b).unwrap_or_else(|| panic!("no {b}: {shown:?}"));
    let read = if shown.iter().any(|s| s == "Mark read") { "Mark read" } else { "Mark unread" };
    let order = [at("Delete"), at("Flag"), at(read), at("Mark all as read"), at("Send / Receive all folders"), at("New event")];
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{shown:?}");
    for gone in ["New mail", "Reply", "Archive", "Filter"] {
        assert!(!shown.iter().any(|s| s == gone), "{gone}: {shown:?}");
    }
    // New event on Mail's toolbar is a button as the others, the filled one being Mail's New.
    // Too narrow for every label: the last lose theirs (named still), as Home's did.
    let narrow = egui::vec2(560.0, 800.0);
    for _ in 0..3 {
        sized_frame(&ctx, &mut a, narrow, vec![]);
    }
    let ribbon = a.ui.ribbon_rect.expect("the ribbon");
    let words: Vec<String> = drawn_text(&ctx, &mut a, narrow).into_iter().filter(|d| ribbon.contains(d.rect.center())).map(|d| d.text).collect();
    assert!(words.iter().any(|w| w == "Delete") && !words.iter().any(|w| w == "New event"), "{words:?}");
    assert!(ribbon_buttons(&ctx, &mut a, narrow).iter().any(|b| b == "New event"));
    // Notes', in an order of its own: Arrange by first.
    a.run("view.module", json!({"name": "notes"}));
    a.run("view.toolbar", json!({"module": "notes", "items": ["note.arrange", "note.create", "mail.new"]}));
    frame(&ctx, &mut a, vec![]);
    let notes = ribbon_buttons(&ctx, &mut a, SIZE);
    let at = |b: &str| notes.iter().position(|s| s == b).unwrap_or_else(|| panic!("no {b}: {notes:?}"));
    assert!(at("Arrange by") < at("New note") && at("New note") < at("New mail"), "{notes:?}");
    assert!(!notes.iter().any(|s| s == "Delete"), "{notes:?}");
    // Nothing on it: the way to put something there.
    a.run("view.toolbar", json!({"module": "notes", "items": []}));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(ribbon_buttons(&ctx, &mut a, SIZE), ["Customize toolbar…"]);
    click_named(&ctx, &mut a, "Customize toolbar…");
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::Toolbar(f)) if f.module == Module::Notes), "{:?}", a.ui.dialog.is_some());
}

/// A right-click on the ribbon, beside its buttons or on one, offers Customize toolbar, which
/// opens on the module shown.
#[test]
fn a_right_click_on_the_ribbon_customizes_it() {
    let (mut a, _) = app("toolbar-right-click");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let ribbon = a.ui.ribbon_rect.expect("the ribbon");
    let reply = named(&ctx, &mut a, SIZE).iter().filter(|n| n.label.as_deref() == Some("Reply")).find_map(Named::centre).expect("Reply");
    for at in [egui::pos2(ribbon.right() - 20.0, ribbon.center().y), reply] {
        a.ui.dialog = None;
        click_at(&ctx, &mut a, at, egui::PointerButton::Secondary, Modifiers::NONE);
        frame(&ctx, &mut a, vec![]);
        assert!(a.session.prefs.toolbars.is_empty(), "a right-click on Reply replies to nothing");
        click_named(&ctx, &mut a, "Customize toolbar…");
        frame(&ctx, &mut a, vec![]);
        assert!(matches!(&a.ui.dialog, Some(Dialog::Toolbar(f)) if f.module == Module::Mail), "at {at:?}");
    }
}

/// Customize toolbar: a button taken off (with Undo), one added, one moved, the module changed,
/// and the toolbar its own again (with Undo); each change at once.
#[test]
fn customize_toolbar_changes_it_at_once() {
    let (mut a, _) = app("toolbar-dialog");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    a.ui.dialog = Some(Dialog::customize_toolbar(Module::Mail));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    // The first, New mail, taken off; then back with Undo.
    let at = under(&ctx, &mut a, "Remove", "On the toolbar");
    click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(mail(&a).first().map(String::as_str), Some("mail.delete"));
    assert!(!mail(&a).iter().any(|i| i == "mail.new"));
    assert!(drawn_strings(&ctx, &mut a, SIZE).iter().any(|s| s == "“New mail” taken off the toolbar."));
    click_named(&ctx, &mut a, "Undo");
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.prefs.toolbars.is_empty(), "its own again: {:?}", a.session.prefs.toolbars);
    // The first of those it can have added: at its end.
    let at = under(&ctx, &mut a, "Add", "More buttons");
    click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(mail(&a).last().map(String::as_str), Some("mail.markAllRead"));
    // The first moved down a place.
    let at = under(&ctx, &mut a, "Move down", "On the toolbar");
    click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(mail(&a).get(..2), Some(&["mail.delete".to_string(), "mail.new".to_string()][..]));
    // Its own again, then the user's back with Undo.
    let made = mail(&a);
    click_named(&ctx, &mut a, "Reset toolbar");
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.prefs.toolbars.is_empty());
    click_named(&ctx, &mut a, "Undo");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(mail(&a), made);
    // Another module's, picked in the dialog.
    if let Some(Dialog::Toolbar(f)) = a.ui.dialog.as_mut() {
        f.module = Module::Calendar;
    }
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let at = under(&ctx, &mut a, "Remove", "On the toolbar");
    click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.prefs.toolbars.get("calendar").is_some_and(|c| !c.iter().any(|i| i == "event.create")));
    assert_eq!(mail(&a), made, "Mail's kept");
    // Closed with Close.
    click_named(&ctx, &mut a, "Close");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none());
}

/// Where `text` is drawn in the list of what's on the toolbar (between its name and the next's).
fn on_list(ctx: &egui::Context, a: &mut MailApp, text: &str) -> egui::Pos2 {
    let drawn = drawn_text(ctx, a, SIZE);
    let at = |w: &str| drawn.iter().filter(|d| d.text == w).map(|d| d.rect).next_back().unwrap_or_else(|| panic!("no {w}"));
    let (top, end) = (at("On the toolbar"), at("More buttons"));
    // In the dialog, right of the folder pane (which has an Archive of its own).
    drawn
        .iter()
        .find(|d| d.text == text && d.rect.left() >= top.left() && d.rect.center().y > top.bottom() && d.rect.center().y < end.top())
        .map(|d| d.rect.center())
        .unwrap_or_else(|| panic!("no {text} on the toolbar's list"))
}

/// Pressed at `from`, moved to `to` a frame a step, and let go there.
fn drag(ctx: &egui::Context, a: &mut MailApp, from: egui::Pos2, to: egui::Pos2) {
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(ctx, a, vec![Event::PointerMoved(from)]);
    frame(ctx, a, vec![press(from, true)]);
    for step in 1..=6 {
        frame(ctx, a, vec![Event::PointerMoved(from + (to - from) * (step as f32 / 6.0))]);
    }
    frame(ctx, a, vec![press(to, false)]);
    frame(ctx, a, vec![]);
}

/// A button on the toolbar's list dragged to another place in it goes there (as Outlook's list
/// is ordered by dragging), as well as with Move up and Move down.
#[test]
fn a_button_is_dragged_to_its_place() {
    let (mut a, _) = app("toolbar-drag");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    a.ui.dialog = Some(Dialog::customize_toolbar(Module::Mail));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    // New mail, the first, let go between Archive and Report junk: third.
    let (from, archive, junk) = (on_list(&ctx, &mut a, "New mail"), on_list(&ctx, &mut a, "Archive"), on_list(&ctx, &mut a, "Report junk"));
    drag(&ctx, &mut a, from, egui::pos2(from.x, (archive.y + junk.y) / 2.0));
    assert_eq!(mail(&a).get(..4), Some(&["mail.delete", "mail.archive", "mail.new", "mail.junk"].map(String::from)[..]), "{:?}", mail(&a));
    // And back up, above Delete: first again (its own order: nothing of the user's kept).
    let (from, delete) = (on_list(&ctx, &mut a, "New mail"), on_list(&ctx, &mut a, "Delete"));
    drag(&ctx, &mut a, from, egui::pos2(from.x, delete.y - 12.0));
    assert!(a.session.prefs.toolbars.is_empty(), "{:?}", a.session.prefs.toolbars);
    // Let go where it was: nothing changes.
    let from = on_list(&ctx, &mut a, "Archive");
    drag(&ctx, &mut a, from, from + egui::vec2(0.0, 4.0));
    assert!(a.session.prefs.toolbars.is_empty(), "{:?}", a.session.prefs.toolbars);
}
