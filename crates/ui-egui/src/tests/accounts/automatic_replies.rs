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

/// Another program's reply turned on beside MailCraft's, in filters ours include: the dialog
/// says the server may send neither, and to turn one off.
#[test]
fn another_programs_reply_beside_ours_is_said_in_the_dialog() {
    let v = Vacation { enabled: true, text: "Away".into(), also: Some("roundcube".into()), ..Default::default() };
    let words = dialog_words("replies-also", &v, false);
    assert!(words.iter().any(|t| t.starts_with("Your other filters on the server (“roundcube”) send an automatic reply too.")), "{words:?}");
}

/// While an account's replies are being sent, the bar over the panes says so, with when they stop
/// and Turn off, which turns them off and keeps their text; replies that haven't started or have
/// ended aren't said there.
#[test]
fn replies_being_sent_are_a_bar_with_turn_off() {
    use mailcraft_engine::model::Event as MailEvent;
    let (mut a, _) = app("replies-bar");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.work_offline = false;
    let id = a.session.add_account(mailcraft_engine::model::AccountConfig::guess("zoe@studio.example"), None).unwrap();
    a.session.apply(MailEvent::Status { account: id.clone(), status: SyncStatus::Online { at: NOW } });
    let size = egui::vec2(1280.0, 800.0);
    let words = |a: &mut MailApp| {
        for _ in 0..3 {
            drawn_text(&ctx, a, size);
        }
        drawn_text(&ctx, a, size).into_iter().map(|d| d.text).collect::<Vec<_>>()
    };
    let stamp = mailcraft_engine::model::dates::utc_stamp;
    let replies = |starts: i64, ends: i64| Vacation {
        enabled: true,
        text: "Away".into(),
        starts: Some(stamp(starts)),
        ends: Some(stamp(ends)),
        ..Default::default()
    };
    for (v, shown) in [(replies(NOW + 3600, NOW + 7200), false), (replies(NOW - 7200, NOW - 3600), false), (replies(NOW - 3600, NOW + 86_400), true)]
    {
        a.session.apply(MailEvent::Vacation { account: id.clone(), vacation: Some(v.clone()), error: None });
        let w = words(&mut a);
        assert_eq!(w.iter().any(|t| t == "Automatic replies are on"), shown, "{v:?}: {w:?}");
    }
    let w = words(&mut a);
    assert!(w.iter().any(|t| t.starts_with("zoe@studio.example: until ")), "{w:?}");
    click_named(&ctx, &mut a, "Turn off");
    assert!(matches!(a.session.account(&id).map(|x| &x.vacation), Some(mailcraft_engine::VacationState::Loading)), "sent to the server");
    let off = Vacation { enabled: false, ..replies(NOW - 3600, NOW + 86_400) };
    a.session.apply(MailEvent::Vacation { account: id.clone(), vacation: Some(off), error: None });
    assert!(!words(&mut a).iter().any(|t| t == "Automatic replies are on"), "gone once off");
}

/// An empty date box says how to write a day in the window's language, as the contact form's
/// birthday does: it said "YYYY-MM-DD" in English in every language (seen in the replies'
/// dialog, the same in every date box). Each order File › Options offers has its words.
#[test]
fn an_empty_date_box_says_how_to_write_a_day_in_the_windows_language() {
    let (mut a, _) = app("replies-date-hint");
    let ctx = egui::Context::default();
    let mut d = Dialog::vacation("sample", &Vacation { enabled: true, text: "Away".into(), ..Default::default() }, false, &a.session.clock);
    if let Dialog::Vacation(f) = &mut d {
        f.dated = true;
    }
    a.ui.dialog = Some(d);
    a.ui.language = "de".into();
    let de = crate::i18n::Lang::all().find(|l| l.code() == "de").unwrap_or(crate::i18n::Lang::EN);
    crate::i18n::set_current(de);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let words = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    use mailcraft_engine::model::dates::DateOrder;
    let hints: Vec<&str> = DateOrder::ALL.iter().map(|o| crate::pim_dialogs::date_pattern(*o)).collect();
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert_eq!(words.iter().filter(|t| *t == "JJJJ-MM-TT").count(), 2, "both days' boxes: {words:?}");
    assert_eq!(hints, ["JJJJ-MM-TT", "TT/MM/JJJJ", "MM/TT/JJJJ", "TT.MM.JJJJ", "JJJJ.MM.TT"]);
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
