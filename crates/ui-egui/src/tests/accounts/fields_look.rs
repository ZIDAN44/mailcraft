//! A form's text boxes and checkboxes as they read: the words in a box in its middle, top to
//! bottom (they sat high, the box's spare height all under them), and a checkbox beside the first
//! line of its words (it sat lower, in the middle of a control's height).

use egui::accesskit::Role;

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 1400.0);

/// The account form, filled in (changing an account), drawn until it has settled.
fn form(name: &str, dialog: Dialog) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.ui.dialog = Some(dialog);
    for _ in 0..4 {
        let _ = drawn_text(&ctx, &mut a, SIZE);
    }
    (a, ctx)
}

#[test]
fn a_text_boxs_words_sit_in_its_middle() {
    let config = {
        let (a, _) = app("fields-look-config");
        a.session.accounts[0].config.clone()
    };
    let (mut a, ctx) = form("fields-look-boxes", Dialog::edit_account(&config));
    let texts = drawn_text(&ctx, &mut a, SIZE);
    let boxes: Vec<(egui::Rect, String)> = named(&ctx, &mut a, SIZE)
        .into_iter()
        .filter(|n| n.role == Role::TextInput)
        .filter_map(|n| Some((n.rect?, n.value.unwrap_or_default())))
        .collect();
    let mut checked = 0;
    for (b, value) in &boxes {
        // The words drawn inside this box (the address, the name, a server's host): its own, not
        // a list's behind the dialog that its place happens to cover.
        for d in texts.iter().filter(|d| !d.text.trim().is_empty() && d.text == *value && b.contains_rect(d.rect)) {
            let off = d.rect.center().y - b.center().y;
            assert!(off.abs() <= 1.0, "\"{}\" is {off:+.1} points from the middle of its box {b:?}", d.text);
            checked += 1;
        }
    }
    assert!(checked >= 3, "boxes with words in them: {checked} of {}", boxes.len());
}

#[test]
fn a_checkbox_sits_beside_its_first_line() {
    let (mut a, ctx) = form("fields-look-checkbox", Dialog::add_account());
    let words = "Online only: keep none of this account's mail on this computer";
    let text = drawn_text(&ctx, &mut a, SIZE).into_iter().find(|d| d.text == words).map(|d| d.rect).expect("the checkbox's words");
    let check = named(&ctx, &mut a, SIZE)
        .into_iter()
        .filter(|n| n.role == Role::CheckBox)
        .filter_map(|n| n.rect)
        .find(|r| (r.center().y - text.center().y).abs() < 30.0 && r.right() <= text.left() + 1.0)
        .expect("the box before the words");
    let line = ctx.fonts_mut(|f| f.row_height(&crate::theme::regular(crate::sizes::BODY)));
    let first_line = text.top() + line / 2.0;
    let off = check.center().y - first_line;
    assert!(off.abs() <= 1.0, "the box {check:?} is {off:+.1} points from the middle of the first line ({first_line})");
}

/// Choosing no encryption leaves the window as it is, in every language: "None (unsafe)" is longer
/// than its box in most, and the whole window grew for it (12 points in German).
#[test]
fn choosing_no_encryption_leaves_the_window_as_it_is() {
    use mailcraft_engine::model::Security;
    let (mut a, _) = app("fields-look-server-row");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut off = Vec::new();
    for lang in crate::i18n::Lang::all() {
        a.ui.language = lang.code().into();
        crate::i18n::set_current(lang);
        // The security's box, and the sign-in's under it, as wide as the window's fields.
        let mut boxes = |security: Security| {
            let mut f = crate::dialogs::LdapForm::of(None);
            f.security = security;
            a.ui.dialog = Some(Dialog::Directory(Box::new(f)));
            for _ in 0..4 {
                let _ = drawn_text(&ctx, &mut a, SIZE);
            }
            let all = named(&ctx, &mut a, SIZE);
            ["Security", "Sign-in"].map(|says| {
                let says = crate::i18n::t(says);
                all.iter().find(|n| n.role == Role::ComboBox && n.label.as_deref() == Some(says)).and_then(|n| n.rect).expect("its box").x_range()
            })
        };
        let (tls, none) = (boxes(Security::Tls), boxes(Security::None));
        let same = tls.iter().zip(&none).all(|(x, y)| (x.min - y.min).abs() <= 0.1 && (x.max - y.max).abs() <= 0.1);
        // The window as wide as it's meant to be, and the row within it.
        if !same || (tls[1].span() - 440.0).abs() > 0.1 || tls[0].min < tls[1].min - 0.1 || tls[0].max > tls[1].max + 0.1 {
            off.push(format!("{}: {tls:?}, then {none:?}", lang.code()));
        }
    }
    a.ui.language = "en".into();
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(off.is_empty(), "{}", off.join("\n"));
}
