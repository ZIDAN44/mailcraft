//! UI tests: @mentions in a message's text (issue #313), as Outlook's: `@` and the start of a
//! name suggest people as To does; the one taken is put in the text, a link to their address,
//! and added to To.

use mailcraft_engine::mime::rich::Styles;

use super::*;

/// A new message in the reading pane, its text `body` typed in, the cursor at its end.
fn writing(name: &str, body: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    // Without the signature, so the text is what's typed.
    a.run("compose.update", json!({"body": ""}));
    frame(&ctx, &mut a, vec![]);
    let id = crate::rich_edit::body_id(a.session.compose.as_ref().expect("a message is written"));
    ctx.memory_mut(|m| m.request_focus(id));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![Event::Text(body.into())]);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

fn message(a: &MailApp) -> mailcraft_engine::Compose {
    a.session.compose.clone().expect("a message is written")
}

/// Where a mention starts: an `@` at a word's start, a name after it (a first name and the
/// start of the last at most); not an address's `@`, nor a mention put in already.
#[test]
fn a_mention_is_an_at_at_a_words_start() {
    let plain = |text: &str| crate::rich_edit::mention_at(text, &Styles::plain(text), text.chars().count());
    assert_eq!(plain("Hi @zo"), Some((3, "zo".to_string())));
    assert_eq!(plain("@Zoe P"), Some((0, "Zoe P".to_string())));
    assert_eq!(plain("(@ana"), Some((1, "ana".to_string())));
    for none in ["Hi @", "mail ann@zo", "@Zoe Park and", "@zo ", "@zo,", "@a\nb", "no at all", "@😀x"] {
        assert_eq!(plain(none), None, "{none:?}");
    }
    let long = format!("@{}", "a".repeat(60));
    assert_eq!(plain(&long), None, "a name that long is no name");
    // Before the cursor only.
    assert_eq!(crate::rich_edit::mention_at("@zo and more", &Styles::plain("@zo and more"), 3), Some((0, "zo".to_string())));
}

/// Typing `@zo` suggests Zoe as To does; Enter takes her: "@Zoe Park" in the text, a link to her
/// address in what's sent, a space after it, and she's in To. Undo takes the mention back.
#[test]
fn a_person_mentioned_is_put_in_the_text_and_in_to() {
    let (mut a, ctx) = writing("mention", "Thanks @zo");
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    assert!(texts.iter().any(|t| t == "zoe@studio.example"), "suggested: {texts:?}");
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![Event::Text("!".into())]);
    frame(&ctx, &mut a, vec![]);
    let c = message(&a);
    assert_eq!(c.body, "Thanks @Zoe Park !");
    assert_eq!(c.to, "Zoe Park <zoe@studio.example>; ");
    assert_eq!(c.styles.style(7).link.as_deref(), Some("mailto:zoe@studio.example"));
    assert_eq!((c.styles.style(16).link, c.styles.style(17).link), (None, None), "typing after it isn't in the link");
    let html = c.bodies().1.expect("sent as HTML");
    assert!(html.contains("<a href=\"mailto:zoe@studio.example\">@Zoe Park</a>"), "{html}");
    // Undo: the mention (and what was typed straight after it), back to what was typed.
    frame(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(message(&a).body, "Thanks @zo");
}

/// Someone among the message's people already (in Cc here) isn't added to To; a message in
/// plain text gets the name alone; Escape puts the suggestions away, and Enter is a new line.
#[test]
fn a_mention_adds_no_one_twice_and_escape_puts_them_away() {
    let (mut a, ctx) = writing("mention-cc", "Hi @zo");
    a.session.compose.as_mut().expect("written").cc = "zoe@studio.example".into();
    a.session.compose.as_mut().expect("written").plain = true;
    frame(&ctx, &mut a, vec![key(Key::Tab, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    let c = message(&a);
    assert_eq!((c.body.as_str(), c.to.as_str()), ("Hi @Zoe Park ", ""));
    assert_eq!(c.styles.style(4).link, None, "plain text: no link");

    let (mut a, ctx) = writing("mention-escape", "Hi @zo");
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    let c = message(&a);
    assert_eq!((c.body.as_str(), c.to.as_str()), ("Hi @zo\n", ""));
}

/// A mention in the middle of the text: in place of what was typed, no second space before one
/// that's there, the cursor after it; a name from the address book with a line break in it (as
/// a file may have) one line, in the text and in To.
#[test]
fn a_mention_in_the_text_takes_the_place_of_what_was_typed() {
    let (a, _) = writing("mention-middle", "Hi @zo there");
    let mut ed = crate::rich_edit::Editor::new(message(&a).id);
    let mut c = message(&a);
    let zoe = mailcraft_engine::model::EmailAddress { name: "Zoe\nPark".into(), email: " zoe@studio.example".into() };
    let at = crate::rich_edit::mention(&mut ed, &mut c, 3..6, &zoe);
    assert_eq!((c.body.as_str(), at), ("Hi @Zoe Park there", 13), "after the space that was there");
    assert_eq!(c.to, "Zoe Park <zoe@studio.example>; ");
    assert_eq!(c.styles.style(3).link.as_deref(), Some("mailto:zoe@studio.example"));
}
