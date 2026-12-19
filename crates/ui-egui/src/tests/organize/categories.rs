//! The Categories dialog: the keywords on mail that aren't in the list, counted again as the mail
//! and the list change; and what a frame of it costs over a big mailbox.

use super::*;

/// The dialog's frame: each text drawn that can be seen (not wholly outside its clip), where.
fn categories_drawn(ctx: &egui::Context, a: &mut MailApp) -> Vec<(String, egui::Pos2)> {
    a.ui.dialog = Some(Dialog::Categories);
    frame(ctx, a, vec![]);
    drawn_text(ctx, a, egui::vec2(1280.0, 800.0)).into_iter().filter(Drawn::seen).map(|d| (d.text, d.rect.min)).collect()
}

/// A keyword on mail shows with how many messages have it, the count follows the mail while the
/// dialog stays open, and the keyword leaves "not in the list" once a category has it.
#[test]
fn the_categories_dialog_counts_keywords_on_mail_as_it_changes() {
    let (mut a, _) = app("categories-unlisted");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let keys: Vec<String> = a.session.list.iter().take(2).map(|m| m.key.to_id()).collect();
    let row = |texts: &[(String, egui::Pos2)]| texts.iter().find(|(t, _)| t.starts_with("projectx")).map(|(t, _)| t.clone());
    a.run("list.select", json!({"key": keys[0]}));
    a.run("mail.categorize", json!({"keyword": "projectx"}));
    let texts = categories_drawn(&ctx, &mut a);
    assert_eq!(row(&texts).as_deref(), Some("projectxMessages: 1"), "{texts:?}");
    // Another message gets it, the dialog open all the while.
    a.run("list.select", json!({"key": keys[1]}));
    a.run("mail.categorize", json!({"keyword": "projectx"}));
    let texts = categories_drawn(&ctx, &mut a);
    assert_eq!(row(&texts).as_deref(), Some("projectxMessages: 2"), "{texts:?}");
    // In the list now: not among those that aren't.
    a.run("category.create", json!({"name": "Project X", "keyword": "projectx"}));
    let texts = categories_drawn(&ctx, &mut a);
    assert_eq!(row(&texts), None, "{texts:?}");
    assert!(texts.iter().any(|(t, _)| t == "Project X"), "{texts:?}");
}

/// A frame of the Categories dialog over the made-up big mailbox's Inbox (12,000 messages), each
/// with three keywords not in the list, and a fingerprint of what it draws (the same before and
/// after a change that only makes it faster). Run in release under the machine's lock:
/// `cargo test --release -p mailcraft-ui-egui --lib measure_categories_dialog -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_categories_dialog() {
    use std::hash::{Hash, Hasher};
    let store = Store::memory();
    mailcraft_engine::sample::big::generate(&store, NOW, mailcraft_engine::sample::big::Shape::default()).unwrap();
    let s = Session::open(Some(store), Clock::new(NOW, 0));
    let mut a = MailApp::new(s, Box::new(NullBackend), Box::new(NullServices(NOW)));
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("list.selectAll", json!({}));
    for k in ["projectx", "r=c3=bcckfrage", "Kunde_A"] {
        a.run("mail.categorize", json!({"keyword": k, "on": true}));
    }
    a.run("list.select", json!({"key": a.session.list[0].key.to_id()}));
    let listed = a.session.list.len();
    let timed = |a: &mut MailApp| {
        let t = std::time::Instant::now();
        for _ in 0..50 {
            frame(&ctx, a, vec![]);
        }
        t.elapsed().as_secs_f64() * 1000.0 / 50.0
    };
    frame(&ctx, &mut a, vec![]);
    let window = timed(&mut a);
    println!("MEASURE the window alone ({listed} listed): {window:.2} ms a frame");
    let drawn = categories_drawn(&ctx, &mut a);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (t, p) in &drawn {
        (t, p.x.to_bits(), p.y.to_bits()).hash(&mut h);
    }
    let each = timed(&mut a);
    println!(
        "MEASURE categories dialog, {listed} listed, 3 keywords each: {each:.2} ms a frame, the dialog {:.2} ms; drawn {} texts, {:016x}",
        each - window,
        drawn.len(),
        h.finish()
    );
}

/// Audit D18 and D27: the Categories list has New, Import and Export over it and Close alone
/// under it (Close was on a row of its own under them); its rows name each category without its
/// keyword (a column of "$label1"s, now said on hover), their Edit and Delete drawn only while
/// the row is pointed at; and each colour to pick has a name.
#[test]
fn the_categories_list_is_worked_from_above_with_buttons_on_hover() {
    let (mut a, _) = app("categories-tidy");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    a.session.prefs.animations = false;
    assert!(a.session.prefs.categories.iter().any(|c| c.name == "Important" && c.keyword == "$label1"), "the sample's");
    a.ui.dialog = Some(Dialog::Categories);
    for _ in 0..4 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    let texts = drawn_text(&ctx, &mut a, size);
    let at = |what: &str| texts.iter().find(|d| d.text == what).map(|d| d.rect).unwrap_or_else(|| panic!("no {what}"));
    let new = at("New category…");
    // The list's row (the sample's mail shows the category too).
    let row = texts.iter().filter(|d| d.text == "Important" && d.rect.top() > new.bottom()).map(|d| d.rect).next().expect("Important's row");
    let close = at("Close");
    assert!(new.bottom() < row.top() && (new.center().y - at("Import…").center().y).abs() < 1.0, "New and Import over the list");
    assert!(close.top() > row.bottom(), "Close under it");
    assert!(!texts.iter().any(|d| d.text.contains("$label1")), "no keyword column");
    // Its row's buttons: there for the keyboard and a screen reader, drawn only under the pointer.
    let all = named(&ctx, &mut a, size);
    let edit = all
        .iter()
        .filter(|n| n.label.as_deref() == Some("Edit"))
        .filter_map(|n| n.rect)
        .find(|r| (r.center().y - row.center().y).abs() < 12.0)
        .expect("the row's Edit");
    let ink_at = |ctx: &egui::Context, a: &mut MailApp, events: Vec<Event>| {
        let out = sized_frame(ctx, a, size, events);
        out.shapes.iter().filter(|s| s.shape.visual_bounding_rect().intersects(edit) && s.shape.visual_bounding_rect().width() < 40.0).count()
    };
    let away = ink_at(&ctx, &mut a, vec![Event::PointerMoved(egui::pos2(5.0, 5.0))]);
    let _ = ink_at(&ctx, &mut a, vec![Event::PointerMoved(row.center())]);
    let over = ink_at(&ctx, &mut a, vec![]);
    assert!(away == 0 && over > 0, "Edit drawn away {away}, over the row {over}");
    // A colour picked by its name.
    a.ui.dialog = Some(Dialog::new_category(&a.session));
    for _ in 0..3 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    let names: Vec<String> = named(&ctx, &mut a, size).into_iter().filter_map(|n| n.label).collect();
    for colour in ["Red", "Orange", "Green", "Blue", "Purple", "Yellow", "Teal", "Pink"] {
        assert!(names.iter().any(|n| n == colour), "{colour}: {names:?}");
    }
}

/// Audit L4: the categories MailCraft starts with are in the language shown while they're still
/// called that (they stayed English in every language); one renamed is as it's named.
#[test]
fn built_in_categories_are_in_the_language_shown() {
    let (mut a, _) = app("categories-german");
    let ctx = egui::Context::default();
    a.ui.language = "de".into();
    crate::i18n::set_current(crate::i18n::Lang::from_code("de").unwrap());
    let texts: Vec<String> = categories_drawn(&ctx, &mut a).into_iter().map(|(t, _)| t).collect();
    let calendar = crate::i18n::calendar("Calendar").to_string();
    a.ui.language = "en".into();
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(texts.iter().any(|t| t == "Wichtig") && !texts.iter().any(|t| t == "Important"), "{texts:?}");
    assert_eq!(calendar, "Kalender");
    assert_eq!(crate::i18n::category("Clients"), "Clients", "the user's own as named");
}

/// Categories by name in the list: off, as it starts, a tagged message shows a dot, its name
/// nowhere in the list; on, its name in a label, in the two-line list and the single-line one.
/// Tinted, its row rests on a wash of its category's colour; not, it doesn't.
#[test]
fn categories_show_by_name_and_tint_their_messages_when_asked() {
    let (mut a, _) = app("category-labels");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    let (first, second) = (a.session.list[0].key.clone(), a.session.list[1].key.clone());
    a.run("list.select", json!({"key": first.to_id()}));
    a.run("mail.categorize", json!({"category": "Work"}));
    // Another message chosen: the tagged one's row is neither selected nor open.
    a.run("list.select", json!({"key": second.to_id()}));
    let work = a.session.prefs.categories.iter().find(|c| c.name == "Work").map(|c| c.color).expect("the sample's Work");
    let named = |ctx: &egui::Context, a: &mut MailApp| {
        frame(ctx, a, vec![]);
        drawn_text(ctx, a, size).into_iter().filter(|d| d.seen() && d.text == "Work").count()
    };
    let tinted = |ctx: &egui::Context, a: &mut MailApp| {
        let t = a.ui.tokens;
        let wash = crate::motion::mix(t.surface, crate::theme::category_color(work, t.dark), if t.dark { 0.22 } else { 0.12 });
        frame(ctx, a, vec![]);
        let out = sized_frame(ctx, a, size, vec![]);
        out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == wash && r.rect.width() > 200.0))
    };
    let before = named(&ctx, &mut a);
    a.run("view.categoryNames", json!({"on": true}));
    assert_eq!(named(&ctx, &mut a), before + 1, "its name in the two-line list");
    // The single-line list wide enough for its Categories column (narrow, it gives way).
    a.run("view.readingPane", json!({"value": "off"}));
    a.run("view.singleLine", json!({"on": true}));
    assert_eq!(named(&ctx, &mut a), before + 1, "and in the single-line list's column");
    a.run("view.categoryNames", json!({"on": false}));
    assert_eq!(named(&ctx, &mut a), before, "a dot again");
    assert!(!tinted(&ctx, &mut a), "not tinted as it starts");
    a.run("view.categoryTint", json!({"on": true}));
    assert!(tinted(&ctx, &mut a), "tinted when asked");
    a.run("view.singleLine", json!({"on": false}));
    assert!(tinted(&ctx, &mut a), "in the two-line list too");
}

/// A tagged message's categories are said with its row, by name, the way its dots or labels show
/// them; a screen reader heard none of them, the names shown or not (review of #356).
#[test]
fn a_rows_categories_are_said_with_it() {
    let (mut a, _) = app("category-spoken");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let (key, subject) = (a.session.list[0].key.clone(), a.session.list[0].subject.clone());
    let said = |ctx: &egui::Context, a: &mut MailApp| -> String {
        named(ctx, a, egui::vec2(1280.0, 800.0))
            .into_iter()
            .filter(|n| n.role == egui::accesskit::Role::ListItem)
            .filter_map(|n| n.label)
            .find(|l| l.contains(&format!(", {subject}, ")))
            .unwrap_or_default()
    };
    assert!(!said(&ctx, &mut a).is_empty(), "its row is there");
    assert!(!said(&ctx, &mut a).contains("Work"), "not tagged yet");
    a.run("list.select", json!({"key": key.to_id()}));
    a.run("mail.categorize", json!({"category": "Work"}));
    a.run("mail.categorize", json!({"category": "Personal"}));
    assert!(said(&ctx, &mut a).ends_with(", Work, Personal"), "{}", said(&ctx, &mut a));
    a.run("view.categoryNames", json!({"on": true}));
    assert!(said(&ctx, &mut a).ends_with(", Work, Personal"), "the same with their names shown");
}

/// Issue #492: a category made from the list closed the list too, opened again from the menu for
/// each one. The list is back once the category is made or changed, cancelled or put away with
/// Esc; so is the Rules list after a rule. Opened from elsewhere, neither opens a list.
#[test]
fn a_list_is_back_once_one_of_its_items_is_done_with() {
    use crate::Action;
    let (mut a, _) = app("list-back");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let esc = || Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    // What a click in the list or the form does, at a frame's end as a click's is.
    let does = |a: &mut MailApp, act: Action| {
        a.after_drawing(&ctx, vec![act]);
        frame(&ctx, a, vec![]);
    };
    a.ui.dialog = Some(Dialog::Categories);
    for name in ["Studio", "Press"] {
        let d = Dialog::new_category(&a.session);
        does(&mut a, Action::Dialog(d));
        assert!(matches!(a.ui.dialog, Some(Dialog::NewCategory { .. })));
        does(&mut a, Action::Submit("category.create", json!({"name": name, "color": 2})));
        assert!(matches!(a.ui.dialog, Some(Dialog::Categories)), "after {name}: {:?}", a.ui.dialog);
    }
    assert!(["Studio", "Press"].iter().all(|n| a.session.prefs.categories.iter().any(|c| c.name == *n)));
    // Refused (a name taken): the form stays, with why.
    let d = Dialog::new_category(&a.session);
    does(&mut a, Action::Dialog(d));
    does(&mut a, Action::Submit("category.create", json!({"name": "Studio", "color": 2})));
    assert!(matches!(&a.ui.dialog, Some(Dialog::NewCategory { error: Some(_), .. })), "{:?}", a.ui.dialog);
    frame(&ctx, &mut a, vec![esc()]);
    assert!(matches!(a.ui.dialog, Some(Dialog::Categories)), "Esc: {:?}", a.ui.dialog);
    frame(&ctx, &mut a, vec![esc()]);
    assert!(a.ui.dialog.is_none(), "and Esc there puts the list away: {:?}", a.ui.dialog);

    a.ui.dialog = Some(Dialog::Rules);
    does(&mut a, Action::Dialog(Dialog::rule_from("zoe@studio.example", None)));
    assert!(matches!(a.ui.dialog, Some(Dialog::EditRule(_))));
    frame(&ctx, &mut a, vec![esc()]);
    assert!(matches!(a.ui.dialog, Some(Dialog::Rules)), "{:?}", a.ui.dialog);

    // Another dialog in place of the form: the list doesn't come back after it.
    let d = Dialog::new_category(&a.session);
    a.ui.dialog = Some(Dialog::Categories);
    does(&mut a, Action::Dialog(d.clone()));
    does(&mut a, Action::Dialog(Dialog::EmptySubject));
    a.ui.dialog = None;
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "{:?}", a.ui.dialog);
    // From the message's menu: no list.
    does(&mut a, Action::Dialog(d));
    frame(&ctx, &mut a, vec![esc()]);
    assert!(a.ui.dialog.is_none(), "{:?}", a.ui.dialog);
}
