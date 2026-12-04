//! UI tests: an Exchange or Microsoft 365 account's shared mailboxes in Account settings.

use mailcraft_engine::model::{SHARED_MAILBOX_DENIED, SHARED_MAILBOX_REFUSED};

use super::*;

/// The text of the shapes a frame draws, with the colour of each of its parts.
fn drawn_coloured(ctx: &egui::Context, a: &mut MailApp, size: egui::Vec2) -> Vec<Vec<(String, egui::Color32)>> {
    sized_frame(ctx, a, size, vec![])
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => {
                let job = &t.galley.job;
                Some(
                    job.sections
                        .iter()
                        .filter_map(|p| Some((job.text.get(p.byte_range.start.0..p.byte_range.end.0)?.to_string(), p.format.color)))
                        .collect(),
                )
            }
            _ => None,
        })
        .collect()
}

/// A shared mailbox the account couldn't open is said under Shared mailboxes, with why: it was
/// only in the log, and the mailbox just never came. Only the refusal is in the warning's colour
/// (the mailboxes added stay in the note's), and MailCraft's own reason is translated. One no
/// longer added isn't said, and the next listing's word (none refused) takes it away.
#[test]
fn a_shared_mailbox_that_cant_be_opened_is_said_in_account_settings() {
    let (mut a, _) = app("shared-mailbox-refused");
    a.session.oauth_available = vec!["microsoft".into()];
    let id =
        a.session.run("account.add", &json!({"email": "riley@contoso.example", "graph": true})).unwrap()["account"].as_str().unwrap().to_string();
    for address in ["sales@contoso.example", "help@contoso.example"] {
        a.session.run("account.addSharedMailbox", &json!({"account": id, "address": address})).unwrap();
    }
    a.session.take_jobs();
    // As the worker says it: the transport's refusal around MailCraft's reason.
    let refused = |who: &str| (who.to_string(), format!("the server refused: {SHARED_MAILBOX_REFUSED}"));
    a.session
        .apply(MailEvent::SharedRefused { account: id.clone(), refused: vec![refused("sales@contoso.example"), refused("gone@contoso.example")] });
    let ctx = egui::Context::default();
    a.act(crate::Action::Backstage(crate::backstage::Page::Info));
    if let Some(b) = a.ui.backstage.as_mut() {
        b.account = Some(id.clone());
    }
    let size = egui::vec2(1280.0, 1600.0);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let shapes = drawn_coloured(&ctx, &mut a, size);
    let said = |parts: &[(String, egui::Color32)], who: &str| {
        parts.iter().find(|(text, _)| text.contains(&format!("{who} couldn't be opened: {SHARED_MAILBOX_REFUSED}"))).map(|(_, c)| *c)
    };
    let shape = shapes.iter().find(|parts| said(parts, "sales@contoso.example").is_some()).expect("said");
    let warn = said(shape, "sales@contoso.example");
    assert!(warn == Some(crate::theme::Tokens::light().warn) || warn == Some(crate::theme::Tokens::dark().warn), "{shape:?}");
    let listed = shape.iter().find(|(text, _)| text.contains("sales@contoso.example, help@contoso.example")).map(|(_, c)| *c);
    assert!(listed.is_some() && listed != warn, "the mailboxes added in the note's colour: {shape:?}");
    let anywhere = |shapes: &[Vec<(String, egui::Color32)>], who: &str| shapes.iter().any(|parts| said(parts, who).is_some());
    assert!(!anywhere(&shapes, "help@contoso.example") && !anywhere(&shapes, "gone@contoso.example"), "only one added and refused: {shapes:?}");

    // In German, MailCraft's own reason too (Exchange's, this time).
    a.session.apply(MailEvent::SharedRefused { account: id.clone(), refused: vec![("sales@contoso.example".into(), SHARED_MAILBOX_DENIED.into())] });
    a.ui.language = "de".into();
    crate::i18n::set_current(crate::i18n::Lang::from_code("de").unwrap());
    let german = crate::i18n::t(SHARED_MAILBOX_DENIED).to_string();
    let texts = drawn_strings(&ctx, &mut a, size);
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert_ne!(german, SHARED_MAILBOX_DENIED, "translated");
    assert!(texts.iter().any(|t| t.contains(&format!("sales@contoso.example konnte nicht geöffnet werden: {german}"))), "{texts:?}");
    a.ui.language = "en".into();

    a.session.apply(MailEvent::SharedRefused { account: id, refused: Vec::new() });
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(!texts.iter().any(|t| t.contains("couldn't be opened")), "opened now: {texts:?}");
}
