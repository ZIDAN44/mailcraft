//! Forms, lists and boxes from the right in Arabic and Hebrew: a form's labels and their values,
//! the rows drawn by hand in dialogs, and where a text box's words start.

use super::*;

/// Draw `dialog` in `lang` a few frames, then where each text's letters are.
fn dialog_texts(lang: &str, dialog: Dialog) -> (MailApp, egui::Context, Vec<Drawn>) {
    let (mut a, _) = app(&format!("rtl-form-{lang}-{}", dialog_name(&dialog)));
    a.ui.language = lang.into();
    a.ui.dialog = Some(dialog);
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..4 {
        drawn_text(&ctx, &mut a, size);
    }
    let texts = drawn_text(&ctx, &mut a, size);
    (a, ctx, texts)
}

fn dialog_name(d: &Dialog) -> String {
    format!("{d:?}").chars().take_while(|c| c.is_alphanumeric()).collect()
}

/// Where `label` is drawn (the last, the dialog's over the window's).
fn ink(texts: &[Drawn], label: &str) -> egui::Rect {
    texts
        .iter()
        .rev()
        .find(|d| d.text == label)
        .map(|d| d.ink)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", texts.iter().map(|d| d.text.as_str()).collect::<Vec<_>>()))
}

/// In Arabic and Hebrew a form's labels are at its right, their values left of them, as the
/// dialog's title (egui's grid put the labels at the left whatever the language): Folder
/// properties and Word count.
#[test]
fn a_forms_labels_start_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true), ("ar", true)] {
        let folder = Dialog::FolderProperties {
            name: "Inbox".into(),
            account: "riley@studio.example".into(),
            location: "INBOX".into(),
            total: 7,
            unread: 3,
            size: 20_480,
            archive: None,
        };
        let (_, _, texts) = dialog_texts(lang, folder);
        let title = ink(&texts, &tf!("{folder} properties", folder = "Inbox"));
        let (label, value) = (ink(&texts, tl!("Location")), ink(&texts, "INBOX"));
        assert_eq!(label.center().x > value.center().x, rtl, "{lang}: Location's label at the start: {label:?} {value:?}");
        let (start, other) = if rtl { (title.max.x, label.max.x) } else { (title.min.x, label.min.x) };
        assert!((start - other).abs() < 2.0, "{lang}: the labels from the title's side: {title:?} {label:?}");
        // The values one column: each starts where the others do.
        let messages = ink(&texts, "7");
        let (a, b) = if rtl { (value.max.x, messages.max.x) } else { (value.min.x, messages.min.x) };
        assert!((a - b).abs() < 2.0, "{lang}: the values lined up: {value:?} {messages:?}");

        let counts = crate::rich_edit::Counts { words: 248, chars: 1_412, chars_no_spaces: 1_170, paragraphs: 6, lines: 21 };
        let (_, _, texts) = dialog_texts(lang, Dialog::WordCount(counts, false));
        let (label, value) = (ink(&texts, tl!("Words")), ink(&texts, "248"));
        assert_eq!(label.center().x > value.center().x, rtl, "{lang}: Words' label at the start: {label:?} {value:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A form's box from the right in Hebrew is where it's clicked: the rule's name typed into.
#[test]
fn a_forms_box_takes_what_is_typed_where_it_is_drawn() {
    let mut rule = Dialog::rule_from("ana@example.com", None);
    if let Dialog::EditRule(f) = &mut rule {
        f.name.clear();
    }
    let (mut a, ctx, texts) = dialog_texts("he", rule);
    let label = ink(&texts, tl!("Name"));
    // The box is left of its label, past the widest label (When mail).
    let at = egui::pos2(label.min.x - 150.0, label.center().y);
    click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![Event::Text("שלום".into())]);
    let Some(Dialog::EditRule(f)) = &a.ui.dialog else { panic!("the rule's dialog") };
    assert_eq!(f.name, "שלום");
    crate::i18n::set_current(crate::i18n::Lang::EN);
}
