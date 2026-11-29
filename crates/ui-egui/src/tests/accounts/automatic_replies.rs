//! UI tests: an account's automatic replies (issue #330).

use super::*;
use mailcraft_engine::model::job::Vacation;

/// The replies' dialog drawn for `v`, and the words in it.
fn dialog_words(name: &str, v: &Vacation, exchange: bool) -> Vec<String> {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    a.ui.dialog = Some(Dialog::vacation("sample", v, exchange, &a.session.clock));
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

/// On an IMAP server MailCraft's script sends them: it says lists and bulk mail get none; the
/// interval is said without "a day" (it's a week there, once on Exchange).
#[test]
fn an_imap_servers_replies_say_lists_get_none() {
    let (mut a, _) = app("replies-sieve");
    let ctx = egui::Context::default();
    let mut d = Dialog::vacation("sample", &Vacation { enabled: true, text: "Away".into(), ..Default::default() }, false, &a.session.clock);
    if let Dialog::Vacation(f) = &mut d {
        f.sieve = true;
    }
    a.ui.dialog = Some(d);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let words = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    assert!(words.iter().any(|t| t == "Mailing lists, bulk mail and mail sent automatically get no reply."), "{words:?}");
    assert!(words.iter().any(|t| t.starts_with("Each sender gets one reply, not one for every message.")), "{words:?}");
}

/// Times of day (issue #330): the server's moments shown as days and times in this computer's
/// zone, and sent back as typed; one at midnight is the whole day, shown with no time.
#[test]
fn the_replies_times_are_shown_and_sent_in_this_computers_zone() {
    let clock = Clock::new(NOW, 6 * 3600);
    let v = Vacation {
        enabled: true,
        text: "Away".into(),
        starts: Some("2026-12-04T08:00:00Z".into()),
        ends: Some("2026-12-07T18:00:00Z".into()),
        ..Default::default()
    };
    let Dialog::Vacation(f) = Dialog::vacation("sample", &v, true, &clock) else { panic!("not the replies dialog") };
    assert_eq!((f.dated, f.from.as_str(), f.from_time.as_str()), (true, "2026-12-04", "14:00"));
    assert_eq!((f.until.as_str(), f.until_time.as_str()), ("2026-12-07", ""), "midnight after the 7th: the 7th, whole");
    let p = f.params();
    let sent = (&p["from"], &p["fromTime"], &p["until"], &p["untilTime"]);
    assert_eq!(sent, (&json!("2026-12-04"), &json!("14:00"), &json!("2026-12-07"), &json!("")));
    let (from, until) = crate::dialogs::mailbox::shown_when(&v, &clock);
    assert_eq!((from.as_deref(), until.as_deref()), (Some("Fri Dec 4 14:00"), Some("Mon Dec 7")));
    // In the interface's language, as the list writes dates (they were in English in German).
    crate::i18n::set_current(crate::i18n::Lang::all().find(|l| l.code() == "de").unwrap_or(crate::i18n::Lang::EN));
    let (from, until) = crate::dialogs::mailbox::shown_when(&v, &clock);
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert_eq!((from.as_deref(), until.as_deref()), (Some("Fr Dez 4 14:00"), Some("Mo Dez 7")));
}
