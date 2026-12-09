//! A message being written saved on its own every few minutes (issue #327): when, beside Save
//! draft, and nothing more said; and how often, in File › Options › Mail.

use super::*;

/// Three minutes on by the window's clock, a message written in its own window is saved, and says
/// when beside Save draft, as the list writes a time; no notice pops up.
#[test]
fn a_message_saved_on_its_own_says_when_beside_save_draft() {
    let (mut a, _) = app("saved-on-its-own");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ana@soundlab.example", "subject": "Plans", "body": "First thoughts"}));
    for _ in 0..3 {
        let _ = drawn_strings(&ctx, &mut a, size);
    }
    let when = |a: &MailApp, at: i64| format!("Saved {}", mailcraft_engine::model::dates::list_time(at, &a.session.clock));
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(!texts.iter().any(|t| t.starts_with("Saved ")), "not saved yet: {texts:?}");
    a.services = Box::new(crate::services::NullServices(NOW + 180));
    for _ in 0..3 {
        let _ = drawn_strings(&ctx, &mut a, size);
    }
    let texts = drawn_strings(&ctx, &mut a, size);
    let saved = when(&a, NOW + 180);
    assert!(has(&texts, &saved), "{saved}: {texts:?}");
    assert!(!a.session.notices.iter().any(|n| n.text == "Draft saved"), "quietly");
    // In German too.
    a.ui.language = "de".into();
    crate::i18n::set_current(crate::i18n::Lang::from_code("de").unwrap());
    let _ = drawn_strings(&ctx, &mut a, size);
    let german = drawn_strings(&ctx, &mut a, size);
    a.ui.language = "en".into();
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(german.iter().any(|t| t.starts_with("Gespeichert ")), "{german:?}");
}

/// File › Options › Mail: how often, as joined choices, three minutes (Outlook's) chosen; another
/// chosen is set.
#[test]
fn how_often_drafts_are_saved_is_chosen_in_options() {
    let (mut a, _) = app("saved-options");
    let ctx = egui::Context::default();
    let tall = egui::vec2(1280.0, 3000.0);
    frame(&ctx, &mut a, vec![]);
    a.act(crate::Action::Backstage(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Mail);
    for _ in 0..3 {
        let _ = drawn_text(&ctx, &mut a, tall);
    }
    let texts = drawn_strings(&ctx, &mut a, tall);
    assert!(has(&texts, "Save drafts as you write") && has(&texts, "3 min") && has(&texts, "10 min"), "{texts:?}");
    let ten = drawn_text(&ctx, &mut a, tall).into_iter().find(|d| d.text == "10 min").map(|d| d.rect.center()).unwrap();
    frame(
        &ctx,
        &mut a,
        vec![
            Event::PointerMoved(ten),
            Event::PointerButton { pos: ten, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() },
        ],
    );
    frame(&ctx, &mut a, vec![Event::PointerButton { pos: ten, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
    assert_eq!(a.session.prefs.save_drafts_minutes, 10);
}
