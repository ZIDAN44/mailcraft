//! An account's automatic replies on its server (issue #330): what a save keeps of them.

use super::*;
use mailcraft_model::job::Vacation;

/// An account whose server has these replies, as read.
fn replying(name: &str, v: Vacation) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    s.apply(Event::Vacation { account: id.clone(), vacation: Some(v), error: None });
    (s, id)
}

/// The replies a save sends to the server.
fn sent(s: &mut Session) -> Vacation {
    match s.take_jobs().as_slice() {
        [Job::SetVacation { vacation, .. }] => vacation.clone(),
        other => panic!("{other:?}"),
    }
}

/// Outlook scheduled them from Friday 14:00 to Monday 08:30: saved with their days as they were,
/// they keep those times; they became all of Friday to the end of Monday. A day changed is a day.
#[test]
fn a_save_keeps_the_times_the_server_has_on_days_left_as_they_were() {
    let outlook = Vacation {
        enabled: true,
        text: "Away".into(),
        from: Some("2026-12-04".into()),
        until: Some("2026-12-07".into()),
        starts: Some("2026-12-04T14:00:00Z".into()),
        ends: Some("2026-12-07T08:30:00Z".into()),
        ..Default::default()
    };
    let (mut s, id) = replying("replies-times", outlook.clone());
    s.run("account.setVacation", &json!({"account": id, "enabled": false, "text": "Away", "from": "2026-12-04", "until": "2026-12-07"})).unwrap();
    let v = sent(&mut s);
    assert_eq!((v.starts.as_deref(), v.ends.as_deref()), (Some("2026-12-04T14:00:00Z"), Some("2026-12-07T08:30:00Z")));
    s.apply(Event::Vacation { account: id.clone(), vacation: Some(outlook), error: None });
    s.run("account.setVacation", &json!({"account": id, "text": "Away", "from": "2026-12-04", "until": "2026-12-08"})).unwrap();
    let v = sent(&mut s);
    assert_eq!((v.starts.as_deref(), v.ends, v.until.as_deref()), (Some("2026-12-04T14:00:00Z"), None, Some("2026-12-08")));
}
