//! My templates (issue #327): pieces of text with a title, kept for the person on this computer
//! and put into a message being written where its cursor is, formatted as they were made.

use super::*;

fn titles(s: &mut Session) -> Vec<String> {
    let v = s.run("templates.list", &json!({})).unwrap();
    v["templates"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap().to_string()).collect()
}

/// Made, listed, renamed, changed, put into a message at a place in it (formatted, or as words
/// alone in plain text), deleted; kept between runs; a title another one has is refused on
/// renaming, and a title is one line.
#[test]
fn templates_are_kept_and_put_into_a_message() {
    let store = temp("templates");
    sample::seed_if_empty(&store, NOW).unwrap();
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    assert!(titles(&mut s).is_empty());
    s.run("templates.save", &json!({"title": "Bank details", "text": "IBAN on request"})).unwrap();
    s.run(
        "templates.save",
        &json!({"title": "  Directions\nto the studio ", "text": "Take the second left.", "html": "<p>Take the <b>second</b> left.</p>"}),
    )
    .unwrap();
    assert_eq!(titles(&mut s), ["Bank details", "Directions to the studio"]);
    // Saved again under its title: changed in its place.
    s.run("templates.save", &json!({"title": "bank details", "text": "IBAN DE00 0000"})).unwrap();
    assert_eq!(titles(&mut s), ["bank details", "Directions to the studio"]);
    // Renamed to another's title: refused.
    assert!(matches!(
        s.run("templates.save", &json!({"title": "Directions to the studio", "text": "x", "was": "bank details"})),
        Err(CmdError::Params(_))
    ));
    s.run("templates.save", &json!({"title": "Bank", "text": "IBAN DE00 0000", "was": "bank details"})).unwrap();
    assert_eq!(titles(&mut s), ["Bank", "Directions to the studio"]);
    for bad in [json!({"title": " ", "text": "x"}), json!({"title": "Empty", "text": "  \n "}), json!({"title": "No text"})] {
        assert!(s.run("templates.save", &bad).is_err(), "{bad}");
    }

    // Into a message at its cursor, formatted.
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"body": "Hello,\n\nSee you."})).unwrap();
    let r = s.run("compose.insertTemplate", &json!({"title": "directions to the studio", "at": 7})).unwrap();
    let c = s.compose.clone().unwrap();
    assert_eq!(c.body, "Hello,\nTake the second left.\nSee you.");
    assert_eq!(r["end"], json!(7 + "Take the second left.".chars().count()));
    let second = c.body.find("second").map(|b| c.body[..b].chars().count()).unwrap();
    assert!(c.styles.style(second).bold && !c.styles.style(second - 2).bold, "its look kept");
    // In plain text: the words alone.
    s.run("compose.format", &json!({"plain": true})).unwrap();
    s.run("compose.insertTemplate", &json!({"title": "Directions to the studio"})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.body.starts_with("Take the second left.Hello,"), "{}", c.body);
    assert!(!c.styles.style(9).bold, "no look of its own in plain text");
    assert!(matches!(s.run("compose.insertTemplate", &json!({"title": "Nothing like it"})), Err(CmdError::Params(_))));

    // Kept between runs, and deleted.
    drop(s);
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    assert_eq!(titles(&mut s), ["Bank", "Directions to the studio"]);
    assert!(s.template("Directions to the studio").is_some_and(|t| t.html.contains("<b>") || t.html.contains("bold")));
    s.run("templates.remove", &json!({"title": "bank"})).unwrap();
    assert!(s.run("templates.remove", &json!({"title": "bank"})).is_err());
    assert_eq!(titles(&mut s), ["Directions to the studio"]);
}

/// Hostile and huge: pictures left out of a template (made from text with one), right-to-left
/// text as it is, a text far past any kept to its length, hundreds of templates up to the most,
/// a title of a thousand characters cut; and a file damaged by hand set aside, never fatal.
#[test]
fn templates_hold_what_they_should_and_no_more() {
    let store = temp("templates-hostile");
    sample::seed_if_empty(&store, NOW).unwrap();
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    // A picture in its text, as the editor keeps one: left out, with its look.
    let text = format!("Logo {}here", mailcraft_mime::rich::PICTURE);
    let mut styles = mailcraft_mime::rich::Styles::plain(&text);
    styles.restyle(&text, 5..6, |st| mailcraft_mime::rich::Style { picture: Some("logo@x".into()), ..st.clone() });
    styles.restyle(&text, 6..10, |st| mailcraft_mime::rich::Style { bold: true, ..st.clone() });
    let t = crate::session::Template::new("Logo", &text, &styles).unwrap();
    assert_eq!(t.text, "Logo here");
    let (body, st) = t.parts();
    assert_eq!(body, "Logo here");
    assert!(st.style(6).bold && st.palette.iter().all(|p| p.picture.is_none()));
    // Right to left, kept as written.
    let hebrew = "שלום, ההודעה התקבלה";
    s.run("templates.save", &json!({"title": "תודה", "text": hebrew})).unwrap();
    assert_eq!(s.template("תודה").map(|t| t.parts().0), Some(hebrew.to_string()));
    // Huge: kept to its length.
    let huge = "word ".repeat(200_000);
    s.run("templates.save", &json!({"title": "Huge", "text": huge})).unwrap();
    assert_eq!(s.template("Huge").map(|t| t.text.chars().count()), Some(crate::session::TEMPLATE_TEXT_MAX), "cut");
    let long_title = "T".repeat(1000);
    s.run("templates.save", &json!({"title": long_title, "text": "x"})).unwrap();
    assert!(titles(&mut s).iter().any(|t| t.chars().count() == crate::session::TEMPLATE_TITLE_MAX));
    // Hundreds: up to the most, then refused.
    for n in 0..crate::session::TEMPLATES_MAX {
        let _ = s.run("templates.save", &json!({"title": format!("Reply {n}"), "text": format!("Answer {n}")}));
    }
    assert_eq!(titles(&mut s).len(), crate::session::TEMPLATES_MAX);
    assert!(matches!(s.run("templates.save", &json!({"title": "One more", "text": "x"})), Err(CmdError::Params(_))));

    // Damaged by hand: set aside, and the next run starts with none (and can keep new ones).
    drop(s);
    let path = store.root().join("templates.json");
    std::fs::write(&path, b"[{\"title\": \"Half").unwrap();
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    assert!(titles(&mut s).is_empty());
    assert!(path.with_extension("json.bad").exists(), "set aside");
    s.run("templates.save", &json!({"title": "Fresh", "text": "Start again"})).unwrap();
    // Wrong in parts: what can be a template is kept.
    drop(s);
    let parts = json!([{"title": "", "text": "no title"}, {"title": "Ok", "text": "fine"}, {"title": "ok", "text": "twice"}, {"title": "Empty"}]);
    std::fs::write(&path, serde_json::to_vec(&parts).unwrap()).unwrap();
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    assert_eq!(titles(&mut s), ["Ok"]);
}

/// Issue #327 with #245: an organisation's profile gives templates (the top's, then those of the
/// profile for the person's domain), listed first, put into a message as the person's are, and
/// neither changed nor deleted, nor their titles taken; what can't be read is said in File › Info.
#[test]
fn an_organisations_templates_are_given_and_kept_as_given() {
    let profile = json!({
        "templates": [
            {"title": "Directions", "text": "Reception is on the ground floor."},
            {"title": "Data protection", "html": "<p>See <b>our notice</b>.</p>"},
            {"text": "no title"},
            "not one"
        ],
        "profiles": [{"domains": ["fabrikam.example"], "templates": [{"title": "Fabrikam hours", "text": "9 to 5"}, {"title": "directions", "text": "theirs"}]}]
    });
    let o = crate::policy::Organisation::from_sources(vec![("test".into(), profile, true)]);
    assert_eq!(o.top.templates.len(), 2);
    assert!(o.ignored.iter().any(|i| i.contains("templates[2]")) && o.ignored.iter().any(|i| i.contains("templates[3]")), "{:?}", o.ignored);
    let (mut s, _) = server_account("org-templates", json!({"email": "zoe@fabrikam.example", "password": "pw"}), &[("Drafts", FolderRole::Drafts)]);
    s.run("templates.save", &json!({"title": "Mine", "text": "My own"})).unwrap();
    s.set_organisation(o);
    let list = s.run("templates.list", &json!({})).unwrap();
    let shown: Vec<(String, bool)> =
        list["templates"].as_array().unwrap().iter().map(|t| (t["title"].as_str().unwrap().to_string(), t["organisation"] == json!(true))).collect();
    let want = [("Directions", true), ("Data protection", true), ("Fabrikam hours", true), ("Mine", false)];
    assert_eq!(shown, want.map(|(t, o)| (t.to_string(), o)), "the top's, the domain's (a title once), then the person's");
    // Not changed, deleted, nor its title taken.
    assert!(matches!(s.run("templates.save", &json!({"title": "directions", "text": "x"})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("templates.save", &json!({"title": "Other", "text": "x", "was": "Directions"})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("templates.remove", &json!({"title": "Directions"})), Err(CmdError::Params(m)) if m.contains("organisation")));
    // Put into a message, formatted.
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.insertTemplate", &json!({"title": "Data protection"})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.body.starts_with("See our notice."), "{}", c.body);
    assert!(c.styles.style(5).bold);
    // The profile gone: the person's alone.
    s.set_organisation(crate::policy::Organisation::default());
    assert_eq!(titles(&mut s), ["Mine"]);
}

/// Found in review: a template is read as it was written: its list came back as text, and its
/// indents, sides and spaces were gone.
#[test]
fn a_templates_lists_and_indents_are_put_into_a_message() {
    use mailcraft_mime::rich::{Align, List, Para, Styles};
    let mut s = sample_session("template-lists");
    let text = "To do:\none  two\nthree\nin\nright";
    let mut styles = Styles::plain(text);
    styles.paras[1].list = List::Bullet;
    styles.paras[2].list = List::Number;
    styles.paras[3].indent = 2;
    styles.paras[4].align = Align::Right;
    let html = mailcraft_mime::rich::to_html(text, &styles);
    s.run("templates.save", &json!({"title": "To do", "text": text, "html": html})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.insertTemplate", &json!({"title": "To do", "at": 0})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert!(c.body.starts_with(text), "{:?}", c.body);
    let paras: Vec<Para> = c.styles.paras[..5].to_vec();
    assert_eq!(paras, styles.paras);
}
