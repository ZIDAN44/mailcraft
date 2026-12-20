//! UI tests: the people above a message, by the contacts they're saved as.

use mailcraft_engine::model::EmailAddress;
use mailcraft_engine::model::pim::StoredCard;
use mailcraft_engine::model::vcard::{Card, Typed};

use super::*;

/// Save `n` people, `Person {i}` at `person{i}@example.org`, in the sample's address book.
fn save_people(a: &mut MailApp, n: usize) {
    let p = a.session.pim_mut("sample");
    let book = p.books.first().map(|b| b.id.clone()).unwrap_or_default();
    for i in 0..n {
        let card = Card {
            uid: format!("c{i}"),
            name: format!("Person {i}"),
            org: "Studio".into(),
            emails: vec![Typed { value: format!("person{i}@example.org"), ..Default::default() }],
            ..Default::default()
        };
        p.cards.push(StoredCard { book: book.clone(), card, ..Default::default() });
    }
}

/// A message from `from` to `to`, first in the Inbox, and opened.
fn open_message(a: &mut MailApp, from: &EmailAddress, to: Vec<EmailAddress>) {
    let d = mailcraft_engine::mime::Draft { subject: "Plans".into(), body: "See you there.".into(), to, ..Default::default() };
    let raw = mailcraft_engine::mime::build(&d, from, NOW, "<people@x>").unwrap();
    let key = with_raw(a, 9950, &raw);
    a.run("list.open", json!({"key": key.to_id()}));
}

/// What the frame shows, as a screen reader is told it: the named nodes on screen.
fn shown(ctx: &egui::Context, a: &mut MailApp, events: Vec<Event>) -> Vec<Named> {
    let nodes = named_in(&sized_frame(ctx, a, egui::vec2(1280.0, 800.0), events));
    nodes.into_iter().filter(|n| n.rect.is_some() && n.name().is_some()).collect()
}

/// A click with `button` on `at`, and what the frame after it shows.
fn click_with(ctx: &egui::Context, a: &mut MailApp, at: egui::Pos2, button: egui::PointerButton) -> Vec<Named> {
    click_at(ctx, a, at, button, Modifiers::NONE);
    shown(ctx, a, vec![])
}

/// Whether one of `nodes` is named `name`.
fn says(nodes: &[Named], name: &str) -> bool {
    nodes.iter().any(|n| n.name() == Some(name))
}

/// Someone saved as a contact gets "Edit contact…" and their card shows their saved name; someone
/// who isn't gets "Add to contacts…" (and the From line's button for it).
#[test]
fn people_above_a_message_are_found_among_the_contacts() {
    let (mut a, _) = app("people-known");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    save_people(&mut a, 3);
    open_message(&mut a, &EmailAddress::new("Pat", "Person1@Example.org"), vec![EmailAddress::new("Quinn", "quinn@example.org")]);
    for _ in 0..2 {
        shown(&ctx, &mut a, vec![]);
    }
    let nodes = shown(&ctx, &mut a, vec![]);
    assert!(!says(&nodes, "Add to contacts"), "Pat is saved: {nodes:?}");
    let at = |nodes: &[Named], who: &str| nodes.iter().find(|n| n.name() == Some(who)).and_then(Named::centre).expect(who);
    // Right-clicked: what can be done with each.
    let pat = at(&nodes, "Pat");
    let menu = click_with(&ctx, &mut a, pat, egui::PointerButton::Secondary);
    assert!(says(&menu, "Edit contact…") && !says(&menu, "Add to contacts…"), "{menu:?}");
    shown(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    let nodes = shown(&ctx, &mut a, vec![]);
    let quinn = at(&nodes, "Quinn");
    let menu = click_with(&ctx, &mut a, quinn, egui::PointerButton::Secondary);
    assert!(says(&menu, "Add to contacts…") && !says(&menu, "Edit contact…"), "{menu:?}");
    shown(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    // Clicked: the card, with the name Pat is saved as.
    let nodes = shown(&ctx, &mut a, vec![]);
    let card = click_with(&ctx, &mut a, at(&nodes, "Pat"), egui::PointerButton::Primary);
    assert!(says(&card, "Person 1"), "{card:?}");
    assert!(says(&card, "Edit contact…"), "{card:?}");
}

/// A frame of a message to 50 people (the most named above it, about half of them saved), with no
/// contacts and with 5,000, and a fingerprint of what it draws (the same before and after a
/// change that only makes it faster). Run in release under the machine's lock:
/// `cargo test --release -p mailcraft-ui-egui --lib measure_people_above_a_message -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_people_above_a_message() {
    use std::hash::{Hash, Hasher};
    let (mut a, _) = app("measure-people");
    let ctx = egui::Context::default();
    let to: Vec<EmailAddress> = (0..50).map(|i| EmailAddress::new(format!("Reader {i}"), format!("person{}@example.org", i * 197))).collect();
    open_message(&mut a, &EmailAddress::new("Pat", "pat@example.org"), to);
    let timed = |a: &mut MailApp, label: &str| {
        let texts = drawn_text(&ctx, a, egui::vec2(1280.0, 800.0));
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for d in &texts {
            (&d.text, d.rect.min.x.to_bits(), d.rect.min.y.to_bits()).hash(&mut h);
        }
        let t = std::time::Instant::now();
        for _ in 0..100 {
            frame(&ctx, a, vec![]);
        }
        let each = t.elapsed().as_secs_f64() * 1000.0 / 100.0;
        println!("MEASURE a message to 50 people, {label}: {each:.3} ms a frame; drawn {} texts, {:016x}", texts.len(), h.finish());
        each
    };
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let none = timed(&mut a, "no contacts");
    save_people(&mut a, 5000);
    let many = timed(&mut a, "5000 contacts");
    println!("MEASURE the contacts' part of a frame: {:.3} ms", many - none);
}

/// Issue #223: a sender whose contact has a photo shows it, in the list and above the message,
/// where their initials were; a picture that can't be read leaves the initials.
#[test]
fn a_contacts_photo_takes_the_place_of_their_initials() {
    let (mut a, _) = app("people-photos");
    let ctx = egui::Context::default();
    // A small picture, as a contact's card has it.
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(8, 6, image::Rgba([200, 40, 40, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let b64 = mailcraft_engine::model::base64::encode(&png);
    let p = a.session.pim_mut("sample");
    let book = p.books.first().map(|b| b.id.clone()).unwrap_or_default();
    for (uid, email, photo) in [("zoe", "zoe@studio.example", b64.as_str()), ("sam", "sam@studio.example", "bm90IGEgcGljdHVyZQ==")] {
        let card = Card {
            uid: uid.into(),
            name: uid.into(),
            emails: vec![Typed { value: email.into(), ..Default::default() }],
            extra: vec![format!("PHOTO;ENCODING=b;TYPE=PNG:{photo}")],
            ..Default::default()
        };
        p.cards.push(StoredCard { book: book.clone(), card, ..Default::default() });
    }
    a.session.pim_revision += 1;
    let named = |ctx: &egui::Context| -> Vec<String> {
        ctx.tex_manager().read().allocated().map(|(_, m)| m.name.clone()).filter(|n| n.starts_with("photo:")).collect()
    };
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(named(&ctx), ["photo:zoe@studio.example"], "Zoe's drawn; Sam's isn't a picture");
    assert_eq!(a.session.photo("zoe@studio.example").as_deref(), Some(&png[..]));
    // Opened: above the message too, the same picture.
    let zoe = a.session.list.iter().find(|m| m.from.email == "zoe@studio.example").map(|m| m.key.clone()).expect("mail from Zoe");
    a.run("list.open", json!({"key": zoe.to_id()}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(named(&ctx), ["photo:zoe@studio.example"]);
}

/// Issue #421: a contact with a photo and no address shows it in People, in the list, as a card
/// and opened (photos were looked up by address alone; only the contact form showed it).
#[test]
fn a_contact_with_no_address_shows_its_photo() {
    let (mut a, _) = app("people-photo-no-address");
    let ctx = egui::Context::default();
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(8, 8, image::Rgba([40, 40, 200, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let photo = format!("PHOTO;ENCODING=b;TYPE=PNG:{}", mailcraft_engine::model::base64::encode(&png));
    let p = a.session.pim_mut("sample");
    let book = p.books.first().map(|b| b.id.clone()).unwrap_or_default();
    // No one else: the list has no address to look up at all.
    p.cards = vec![StoredCard {
        book,
        card: Card { uid: "plumber".into(), name: "Plumber".into(), extra: vec![photo], ..Default::default() },
        ..Default::default()
    }];
    a.session.pim_revision += 1;
    a.run("view.people", json!({}));
    let drawn = |a: &mut MailApp, view, person: Option<&str>| {
        a.ui.people_view = view;
        a.ui.person = person.map(str::to_string);
        for _ in 0..3 {
            frame(&ctx, a, vec![]);
        }
        let photo = ctx.tex_manager().read().allocated().find(|(_, m)| m.name == "photo:contact plumber").map(|(id, _)| *id);
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| a.ui(ui));
        out.textures_delta.clear();
        out.shapes.iter().filter(|s| s.shape.texture_id() == photo.unwrap_or_default() && photo.is_some()).count()
    };
    assert_eq!(drawn(&mut a, crate::people::PeopleView::People, None), 1, "in the list");
    assert_eq!(drawn(&mut a, crate::people::PeopleView::People, Some("plumber")), 2, "and opened");
    assert_eq!(drawn(&mut a, crate::people::PeopleView::Cards, None), 1, "and as a card, where the list is hidden");
}

/// Issue #430: a message to many people shows To and Cc on one line each, as many as fit and
/// "+N more"; a click on that unfolds both, all of them, and "Show fewer" folds them again. A
/// list that fits is shown whole, with neither.
#[test]
fn a_long_to_and_cc_start_folded_to_a_line() {
    let (mut a, _) = app("people-folded");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let to: Vec<EmailAddress> = (0..38).map(|i| EmailAddress::new(format!("Reader {i}"), format!("reader{i}@example.org"))).collect();
    let d = mailcraft_engine::mime::Draft {
        subject: "Plans".into(),
        body: "See you there.".into(),
        to,
        cc: vec![EmailAddress::new("Team", "team@example.org")],
        ..Default::default()
    };
    let raw = mailcraft_engine::mime::build(&d, &EmailAddress::new("Pat", "pat@example.org"), NOW, "<many@x>").unwrap();
    let key = with_raw(&mut a, 9951, &raw);
    a.run("list.open", json!({"key": key.to_id()}));
    let readers = |a: &mut MailApp| -> Vec<egui::Rect> {
        let texts = drawn_text(&ctx, a, egui::vec2(1280.0, 800.0));
        texts.into_iter().filter(|d| d.text.starts_with("Reader ")).map(|d| d.rect).collect()
    };
    let more = |nodes: &[Named]| nodes.iter().find(|n| n.name().is_some_and(|x| x.starts_with('+') && x.ends_with(" more"))).cloned();
    for _ in 0..3 {
        shown(&ctx, &mut a, vec![]);
    }
    let folded = readers(&mut a);
    assert!(!folded.is_empty() && folded.len() < 38, "some, not all: {}", folded.len());
    let top = folded[0].center().y;
    assert!(folded.iter().all(|r| (r.center().y - top).abs() < 2.0), "on one line: {folded:?}");
    let nodes = shown(&ctx, &mut a, vec![]);
    let link = more(&nodes).expect("+N more");
    assert_eq!(link.name(), Some(format!("+{} more", 38 - folded.len()).as_str()));
    assert!(says(&nodes, "Team"), "the Cc, which fits, whole");
    // "To:" and "Cc:" apart from the names after them, semibold (issue #514).
    for label in ["To:", "Cc:"] {
        let texts = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0));
        let wide = texts.iter().find(|d| d.text == label).map(|d| d.rect.width()).expect(label);
        let font = crate::theme::semibold(crate::sizes::CAPTION);
        let semibold = ctx.fonts_mut(|f| f.layout_no_wrap(label.into(), font, egui::Color32::WHITE).size().x);
        assert!((wide - semibold).abs() < 0.1, "{label}: {wide} {semibold}");
    }

    click(&ctx, &mut a, link.centre().unwrap());
    let nodes = shown(&ctx, &mut a, vec![]);
    assert_eq!(readers(&mut a).len(), 38, "all of them, unfolded");
    assert!(more(&nodes).is_none(), "{nodes:?}");
    let fewer = nodes.iter().find(|n| n.name() == Some("Show fewer")).expect("Show fewer").centre().unwrap();
    click(&ctx, &mut a, fewer);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(readers(&mut a).len(), folded.len(), "folded again");

    // A few people: all of them, nothing to unfold.
    open_message(
        &mut a,
        &EmailAddress::new("Pat", "pat@example.org"),
        (0..3).map(|i| EmailAddress::new(format!("Reader {i}"), format!("r{i}@example.org"))).collect(),
    );
    for _ in 0..3 {
        shown(&ctx, &mut a, vec![]);
    }
    let nodes = shown(&ctx, &mut a, vec![]);
    assert_eq!(readers(&mut a).len(), 3);
    assert!(more(&nodes).is_none() && !says(&nodes, "Show fewer"));
}
