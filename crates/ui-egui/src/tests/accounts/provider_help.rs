//! Issue #486: the pages of help an account's mail service gives, in File › Info.

use super::*;

/// An account with a page of help from its mail service has a row for it in File › Info, saying
/// what it's about in the window's language and where it goes; Open opens it. One with none has
/// no such row.
#[test]
fn file_info_offers_the_mail_services_help() {
    let (mut a, _) = app("provider-help");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    a.act(crate::Action::Backstage(crate::backstage::Page::Info));
    frame(&ctx, &mut a, vec![]);
    let size = egui::vec2(1280.0, 800.0);
    assert!(!has(&drawn_strings(&ctx, &mut a, size), "Help from your mail service"));
    let help = mailcraft_engine::model::ProviderHelp::new(
        "https://www.example.org/help/password",
        [("en".to_string(), "Change your password".to_string()), ("de".to_string(), "Passwort ändern".to_string())],
    )
    .unwrap();
    if let Some(x) = a.session.accounts.iter_mut().find(|x| x.config.id == "sample") {
        x.config.provider_help = vec![help];
    }
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(has(&texts, "Help from your mail service") && has(&texts, "Change your password · www.example.org"), "{texts:?}");
    a.session.notices.clear();
    click_named(&ctx, &mut a, "Open");
    frame(&ctx, &mut a, vec![]);
    // The test's services open nothing: that they were asked to is the notice they give.
    assert!(a.session.notices.iter().any(|n| n.text.contains("The link couldn't be opened")), "{:?}", a.session.notices);
}
