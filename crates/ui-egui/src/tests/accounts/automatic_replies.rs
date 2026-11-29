//! UI tests: an account's automatic replies (issue #330).

use super::*;
use mailcraft_engine::model::job::Vacation;

/// The replies' dialog drawn for `v`, and the words in it.
fn dialog_words(name: &str, v: &Vacation, exchange: bool) -> Vec<String> {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    a.ui.dialog = Some(Dialog::vacation("sample", v, exchange));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0))
}

/// A reply the server keeps formatted says what saving it here does to that; one in plain text
/// says nothing.
#[test]
fn a_formatted_reply_says_changing_its_words_saves_it_as_plain_text() {
    let note = "It's formatted on your server: changing its words here saves it as plain text.";
    let v = Vacation { enabled: true, text: "**Away** until Monday".into(), formatted: true, ..Default::default() };
    assert!(dialog_words("replies-formatted", &v, true).iter().any(|t| t == note));
    let plain = Vacation { formatted: false, ..v };
    assert!(!dialog_words("replies-plain", &plain, true).iter().any(|t| t == note));
}
