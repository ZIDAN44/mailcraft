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
    assert_eq!((v.starts.as_deref(), v.ends.as_deref()), (Some("2026-12-04T14:00:00Z"), Some("2026-12-09T00:00:00Z")), "the new last day, whole");
}

/// An Exchange or JMAP account's replies are asked for once it's connected, once (issue #330:
/// the window says while they're on, as Outlook does); an IMAP account's ManageSieve isn't asked
/// at every start.
#[test]
fn the_replies_are_asked_for_once_an_account_is_connected() {
    let mut s = Session::open(Some(temp("replies-at-start")), mailcraft_model::dates::Clock::new(NOW, 0));
    let imap = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let add = json!({"email": "riley@studio.example", "password": "pw", "ews": "https://mail.studio.example/EWS/Exchange.asmx"});
    let id = s.run("account.add", &add).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    s.apply(Event::Status { account: imap.clone(), status: mailcraft_model::SyncStatus::Online { at: NOW } });
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::GetVacation { .. })), "not IMAP's at start");
    let online = || mailcraft_model::SyncStatus::Online { at: NOW };
    s.apply(Event::Status { account: id.clone(), status: online() });
    let asked = |jobs: &[Job]| jobs.iter().filter(|j| matches!(j, Job::GetVacation { account } if *account == id)).count();
    assert_eq!(asked(&s.take_jobs()), 1);
    s.apply(Event::Status { account: id.clone(), status: online() });
    assert_eq!(asked(&s.take_jobs()), 0, "asked once");
}

/// Times of day, as Outlook sets them (issue #330): in this computer's zone, given as moments;
/// the time shown kept to the second; the whole day when the time is left empty; a stop before
/// the start, or a time that isn't one, refused.
#[test]
fn times_of_day_are_moments_in_this_computers_zone() {
    let mut s = Session::open(Some(temp("replies-zone")), mailcraft_model::dates::Clock::new(NOW, 6 * 3600));
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let set = |s: &mut Session, p: serde_json::Value| {
        let mut p = p;
        p["account"] = json!(id);
        p["text"] = json!("Away");
        s.run("account.setVacation", &p)
    };
    set(&mut s, json!({"from": "2026-12-04", "fromTime": "14:00", "until": "2026-12-07", "untilTime": "8:30"})).unwrap();
    let v = sent(&mut s);
    assert_eq!((v.starts.as_deref(), v.ends.as_deref()), (Some("2026-12-04T08:00:00Z"), Some("2026-12-07T02:30:00Z")));
    assert_eq!((v.from.as_deref(), v.until.as_deref()), (Some("2026-12-04"), Some("2026-12-07")));
    set(&mut s, json!({"from": "2026-12-04", "fromTime": "", "until": "2026-12-07", "untilTime": ""})).unwrap();
    let v = sent(&mut s);
    assert_eq!((v.starts.as_deref(), v.ends.as_deref()), (Some("2026-12-03T18:00:00Z"), Some("2026-12-07T18:00:00Z")), "whole days, here");
    // What the server has, to the second, while the minute shown is the same.
    let server = Vacation { starts: Some("2026-12-04T08:00:59Z".into()), ends: Some("2026-12-07T02:30:30Z".into()), ..v };
    s.apply(Event::Vacation { account: id.clone(), vacation: Some(server), error: None });
    set(&mut s, json!({"from": "2026-12-04", "fromTime": "14:00", "until": "2026-12-07", "untilTime": "08:31"})).unwrap();
    let v = sent(&mut s);
    assert_eq!((v.starts.as_deref(), v.ends.as_deref()), (Some("2026-12-04T08:00:59Z"), Some("2026-12-07T02:31:00Z")));
    // A day given back as it was read (UTC's, here the day after) keeps the server's moment.
    let mut west = Session::open(Some(temp("replies-west")), mailcraft_model::dates::Clock::new(NOW, -10 * 3600));
    let wid = west.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    west.take_jobs();
    let read = Vacation {
        enabled: true,
        text: "Away".into(),
        from: Some("2026-12-05".into()),
        starts: Some("2026-12-05T00:00:00Z".into()),
        ..Default::default()
    };
    west.apply(Event::Vacation { account: wid.clone(), vacation: Some(read), error: None });
    west.run("account.setVacation", &json!({"account": wid, "text": "Away", "from": "2026-12-05"})).unwrap();
    assert_eq!(sent(&mut west).starts.as_deref(), Some("2026-12-05T00:00:00Z"));
    for bad in [
        json!({"from": "2026-12-04", "fromTime": "14:00", "until": "2026-12-04", "untilTime": "13:00"}),
        json!({"from": "2026-12-04", "fromTime": "noon-ish"}),
        json!({"from": "2026-12-04", "fromTime": 14}),
        json!({"starts": "tomorrow"}),
    ] {
        assert!(set(&mut s, bad.clone()).is_err(), "{bad}");
    }
}
