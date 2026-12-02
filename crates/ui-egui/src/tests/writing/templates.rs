//! My templates (issue #327) in the window: picked from the message's ribbon, one goes in at the
//! cursor with its look, and Undo takes it out; a new one is made from what's selected, in a
//! dialog over the message.

use super::*;

/// A message being written in the reading pane, two templates kept, the ribbon drawn (narrow
/// there: My templates is in More actions).
fn writing(name: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("templates.save", json!({"title": "Bank details", "text": "IBAN on request"}));
    a.run("templates.save", json!({"title": "Directions", "text": "Take the second left.", "html": "<p>Take the <b>second</b> left.</p>"}));
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ana@soundlab.example", "subject": "Visit", "body": "Hello,\n\nSee you."}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

/// My templates' menu, from More actions.
fn open_templates(ctx: &egui::Context, a: &mut MailApp) {
    click_named(ctx, a, "More actions");
    frame(ctx, a, vec![]);
    click_named(ctx, a, "My templates");
    frame(ctx, a, vec![]);
}

#[test]
fn a_template_goes_in_at_the_cursor_with_its_look() {
    let (mut a, ctx) = writing("templates-insert");
    if let Some(ed) = a.ui.editor.as_mut() {
        ed.refocus = Some(7..7);
    }
    frame(&ctx, &mut a, vec![]);
    open_templates(&ctx, &mut a);
    click_named(&ctx, &mut a, "Directions");
    let c = a.session.compose.clone().unwrap();
    assert_eq!(c.body, "Hello,\nTake the second left.\nSee you.");
    let second = c.body.find("second").map(|b| c.body[..b].chars().count()).unwrap();
    assert!(c.styles.style(second).bold, "its look kept");
    // Undo takes it out again.
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    frame(&ctx, &mut a, vec![Event::ModifiersChanged(Modifiers::COMMAND), key(Key::Z, Modifiers::COMMAND)]);
    frame(&ctx, &mut a, vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!(a.session.compose.as_ref().map(|c| c.body.as_str()), Some("Hello,\n\nSee you."));
}

#[test]
fn a_new_template_starts_from_what_is_selected() {
    let (mut a, ctx) = writing("templates-new");
    if let Some(ed) = a.ui.editor.as_mut() {
        ed.refocus = Some(0..6);
    }
    frame(&ctx, &mut a, vec![]);
    open_templates(&ctx, &mut a);
    click_named(&ctx, &mut a, "New template from the selection…");
    let Some(crate::Dialog::Templates(f)) = a.ui.dialog.as_mut() else { panic!("the templates' dialog: {:?}", a.ui.dialog) };
    assert_eq!((f.editing.as_deref(), f.compose.body.as_str()), (None, "Hello,"), "a new one, the selection's text");
    assert!(a.ui.dialog.as_ref().is_some_and(crate::Dialog::for_compose), "over the message");
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(has(&texts, "My templates") && has(&texts, "Title"), "{texts:?}");
    // No title yet is no mistake: nothing said, Save off until there is one.
    assert!(!texts.iter().any(|t| t.starts_with("A template needs") || t.starts_with("Another template")), "{texts:?}");
    let save = named(&ctx, &mut a, size).into_iter().find(|n| n.label.as_deref() == Some("Save")).expect("Save");
    assert!(save.disabled, "Save off without a title");
    if let Some(crate::Dialog::Templates(f)) = a.ui.dialog.as_mut() {
        f.title = "Greeting".into();
    }
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Save");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(a.ui.dialog.is_none());
    assert_eq!(a.session.template("Greeting").map(|t| t.text), Some("Hello,".to_string()));
    // Another one's title is said, and Save is off.
    a.act(crate::Action::Templates { new: true, text: None });
    if let Some(crate::Dialog::Templates(f)) = a.ui.dialog.as_mut() {
        (f.title, f.compose.body) = ("bank details".into(), "Again".into());
    }
    // Said under the Title box, between it and the Text label (it was under the text, docs/
    // interface.md: an error goes under its field).
    let drawn = drawn_text(&ctx, &mut a, size);
    let at = |text: &str| drawn.iter().find(|d| d.text == text).map(|d| d.rect).unwrap_or_else(|| panic!("{text} drawn"));
    let (title, error, text) = (at("Title"), at("Another template has that title."), at("Text"));
    assert!(title.max.y < error.min.y && error.max.y < text.min.y, "Title {title:?}, the error {error:?}, Text {text:?}");
}

/// An organisation's templates (#245) are in the menu first, to put in as the person's are, and
/// not in the dialog that edits the person's, whose titles can't be theirs.
#[test]
fn an_organisations_templates_are_listed_not_edited() {
    let (mut a, ctx) = writing("templates-org");
    let profile = json!({"templates": [{"title": "Data protection", "text": "How we keep your data."}]});
    a.session.set_organisation(mailcraft_engine::policy::Organisation::from_sources(vec![("test".into(), profile, true)]));
    frame(&ctx, &mut a, vec![]);
    open_templates(&ctx, &mut a);
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let texts = drawn_strings(&ctx, &mut a, size);
    let at = |t: &str| texts.iter().position(|x| x == t);
    assert!(at("Data protection").is_some() && at("Data protection") < at("Bank details"), "{texts:?}");
    click_named(&ctx, &mut a, "Data protection");
    assert!(a.session.compose.as_ref().is_some_and(|c| c.body.starts_with("How we keep your data.")));
    a.act(crate::Action::Templates { new: false, text: None });
    let Some(crate::Dialog::Templates(f)) = a.ui.dialog.as_mut() else { panic!("the dialog") };
    assert_eq!(f.titles, ["Bank details", "Directions"], "the person's alone");
    (f.title, f.compose.body) = ("data protection".into(), "Mine".into());
    assert!(f.title_problem().is_some_and(|p| p.contains("Another template")));
}

/// A click in My templates' menu on none of its items (between its two parts, where its scroll
/// bar's track also is) leaves it open: it closed on any click inside it, as FigCraft found.
#[test]
fn a_click_inside_my_templates_choosing_nothing_keeps_it_open() {
    let size = egui::vec2(2600.0, 1000.0);
    // Wide enough for My templates to be a button of its own on the message's ribbon.
    let _wide = crate::tests::windows::layout::Dressed::new(size, "");
    let (mut a, ctx) = writing("templates-stay-open");
    click_named(&ctx, &mut a, "My templates");
    frame(&ctx, &mut a, vec![]);
    let nodes = named(&ctx, &mut a, size);
    let rect = |name: &str| nodes.iter().find(|n| n.name() == Some(name)).and_then(|n| n.rect);
    let last = rect("Directions").expect("the menu is open");
    let next = rect("New template…").expect("its second part");
    click(&ctx, &mut a, egui::pos2(last.center().x, (last.bottom() + next.top()) / 2.0));
    frame(&ctx, &mut a, vec![]);
    let open = named(&ctx, &mut a, size).iter().any(|n| n.name() == Some("Directions") && n.rect.is_some());
    assert!(open, "still open");
}
