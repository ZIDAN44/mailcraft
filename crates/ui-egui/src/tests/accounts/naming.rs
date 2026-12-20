//! Issue #450: an account shown in the folder pane by a name of its own.

use super::*;

/// Named in its dialog, the account is shown by the name in the folder pane, where its address
/// was; named nothing, by its address again.
#[test]
fn the_folder_pane_shows_an_account_by_its_name() {
    let (mut a, _dir) = app("rename-account");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(has(&texts, "riley@studio.example (sample)"), "{texts:?}");
    let config = a.session.account("sample").unwrap().config.clone();
    a.ui.dialog = Some(Dialog::rename_account(&config));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![Event::Text("Band mail".into())]);
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "renamed, it closes");
    assert_eq!(a.session.account("sample").unwrap().shown_name(), "Band mail");
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(has(&texts, "Band mail") && !has(&texts, "riley@studio.example (sample)"), "{texts:?}");
    a.run("account.rename", serde_json::json!({"account": "sample", "name": ""}));
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(has(&texts, "riley@studio.example (sample)"), "{texts:?}");
}
