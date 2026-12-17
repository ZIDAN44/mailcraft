//! Issue #185: the work time, the days the work week shows and the hours the calendar shades
//! outside of.

use mailcraft_model::dates::day_string;
use mailcraft_model::pim::work_hours::{WorkHours, WorkPeriod, WorkZone};

use super::*;

/// The local day of `2026-10-24`.
fn day(d: &str) -> i64 {
    let n = |a: usize, b: usize| d[a..b].parse::<u32>().unwrap();
    mailcraft_model::dates::days_from_civil(i64::from(n(0, 4)), n(5, 7), n(8, 10))
}

fn listed(s: &Session) -> Vec<String> {
    s.cal_day_list().into_iter().map(day_string).collect()
}

#[test]
fn the_work_week_shows_the_days_worked() {
    let mut s = sample_session("work-time-days");
    // Saturday 2026-10-24.
    s.run("calendar.goto", &json!({"date": "2026-10-24"})).unwrap();
    s.run("calendar.view", &json!({"mode": "workWeek"})).unwrap();
    assert_eq!(listed(&s), ["2026-10-19", "2026-10-20", "2026-10-21", "2026-10-22", "2026-10-23"], "Monday to Friday to start with");

    // Sunday to Thursday: the week from the Sunday before.
    let r = s.run("calendar.workTime", &json!({"days": [6, 0, 1, 2, 3]})).unwrap();
    assert_eq!(r["days"], json!([0, 1, 2, 3, 6]));
    assert_eq!(listed(&s), ["2026-10-18", "2026-10-19", "2026-10-20", "2026-10-21", "2026-10-22"]);
    assert_eq!(s.cal_days(), (day("2026-10-18"), day("2026-10-23")));

    // Days apart: those alone, the range across them.
    s.run("calendar.workTime", &json!({"days": [0, 2, 4]})).unwrap();
    assert_eq!(listed(&s), ["2026-10-19", "2026-10-21", "2026-10-23"]);
    assert_eq!(s.cal_days(), (day("2026-10-19"), day("2026-10-24")));
    // What it shows is those days': not a Tuesday's event.
    let tuesday = s.local_midnight(day("2026-10-20")) + 10 * 3600;
    s.run("event.create", &json!({"summary": "On a Tuesday", "start": tuesday, "end": tuesday + 3600})).unwrap();
    let events = s.run("calendar.events", &json!({})).unwrap();
    assert!(!events.as_array().unwrap().iter().any(|e| e["summary"] == "On a Tuesday"), "{events}");
    let asked = s.run("calendar.events", &json!({"from": "2026-10-20", "to": "2026-10-20"})).unwrap();
    assert!(asked.as_array().unwrap().iter().any(|e| e["summary"] == "On a Tuesday"), "asked for: {asked}");
    s.run("calendar.goto", &json!({"step": 1})).unwrap();
    assert_eq!(listed(&s), ["2026-10-26", "2026-10-28", "2026-10-30"], "a week on");

    // The week view keeps all seven.
    s.run("calendar.view", &json!({"mode": "week"})).unwrap();
    assert_eq!(s.cal_day_list().len(), 7);
}

#[test]
fn the_work_hours_are_checked_and_kept() {
    let mut s = sample_session("work-time-hours");
    let r = s.run("calendar.workTime", &json!({"start": "09:30", "end": "18:00"})).unwrap();
    assert_eq!((r["start"].as_str(), r["end"].as_str()), (Some("09:30"), Some("18:00")));
    for bad in [
        json!({"days": []}),
        json!({"days": [7]}),
        json!({"days": "monday"}),
        json!({"start": "17:00", "end": "08:00"}),
        json!({"start": "25:00"}),
        json!({"end": "nine"}),
        json!({"start": "18:00"}),
    ] {
        assert!(s.run("calendar.workTime", &bad).is_err(), "{bad}");
    }
    let w = s.work_time();
    assert_eq!((w.start, w.end, w.days), (9 * 60 + 30, 18 * 60, mailcraft_model::pim::work_hours::MONDAY_TO_FRIDAY), "unchanged by those refused");
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["workTime"], json!({"days": 31, "start": 570, "end": 1080}));

    // The hours worked on a Monday, and none on the Saturday.
    let monday = s.local_midnight(day("2026-10-19"));
    assert_eq!(s.work_spans(monday, monday + 86_400), [(monday + 570 * 60, monday + 1080 * 60)]);
    let saturday = s.local_midnight(day("2026-10-24"));
    assert!(s.work_spans(saturday, saturday + 86_400).is_empty());
}

/// Issue #444: weeks from Sunday (or any day), as Outlook's First day of week.
#[test]
fn weeks_start_on_the_first_day_chosen() {
    let mut s = sample_session("first-day");
    // Wednesday 2026-10-21.
    s.run("calendar.goto", &json!({"date": "2026-10-21"})).unwrap();
    s.run("calendar.view", &json!({"mode": "week"})).unwrap();
    assert_eq!(s.cal_days(), (day("2026-10-19"), day("2026-10-26")), "Monday first to start with");
    assert_eq!(s.run("calendar.firstDay", &json!({"day": 6})).unwrap(), json!({"day": 6}));
    assert_eq!(s.prefs.first_day, 6);
    assert_eq!(s.cal_days(), (day("2026-10-18"), day("2026-10-25")), "Sunday to Saturday");
    // On a Sunday, the week it starts.
    s.run("calendar.goto", &json!({"date": "2026-10-25"})).unwrap();
    assert_eq!(s.cal_days(), (day("2026-10-25"), day("2026-11-01")));
    // October 2026 from the Sunday before its first, 27 September.
    s.run("calendar.view", &json!({"mode": "month"})).unwrap();
    assert_eq!(s.cal_days(), (day("2026-09-27"), day("2026-11-08")));
    // The work week keeps the days worked.
    s.run("calendar.view", &json!({"mode": "workWeek"})).unwrap();
    assert_eq!(listed(&s), ["2026-10-26", "2026-10-27", "2026-10-28", "2026-10-29", "2026-10-30"]);
    // Kept with the settings; the clock set from them each frame.
    s.set_clock(s.clock.now, s.clock.offset);
    assert_eq!(s.clock.first_day, 6);
    for bad in [json!({"day": 7}), json!({}), json!({"day": "sunday"})] {
        assert!(s.run("calendar.firstDay", &bad).is_err(), "{bad}");
    }
    s.run("calendar.firstDay", &json!({"day": 0})).unwrap();
    s.run("calendar.view", &json!({"mode": "week"})).unwrap();
    assert_eq!(s.cal_days(), (day("2026-10-19"), day("2026-10-26")), "Monday first again");
}

/// An Exchange account (EWS), this computer at UTC, its jobs so far taken.
fn exchange(name: &str) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    s.take_jobs();
    (s, id)
}

/// The work time jobs asked for since the last look: (account, what's to be written).
fn work_jobs(s: &mut Session) -> Vec<(String, Option<WorkHours>)> {
    s.take_jobs().into_iter().filter_map(|j| if let Job::WorkTime { account, set, .. } = j { Some((account, set)) } else { None }).collect()
}

/// A mailbox's work time, as its server gives it: hours in a zone `east` minutes from UTC.
fn mailbox(days: u8, start: u16, end: u16, east: i32) -> WorkHours {
    WorkHours { periods: vec![WorkPeriod { days, start, end }], zone: WorkZone { bias: -east, ..WorkZone::default() } }
}

fn said(s: &mut Session, id: &str, work: Option<WorkHours>) {
    let request = asked(s, id);
    s.apply(Event::WorkTime { account: id.into(), request, work, error: None, written: false });
}

/// A read of an account's mailbox asked now (as the hourly one is), its request.
fn asked(s: &mut Session, id: &str) -> u64 {
    s.work_requests += 1;
    s.work_asked.insert(id.into(), (s.work_requests, None));
    s.work_requests
}

/// The answer to the last ask of an account's mailbox (`written`: a write's, done).
fn answer(s: &mut Session, id: &str, work: Option<WorkHours>, written: bool) {
    let request = s.work_asked.get(id).map_or(0, |a| a.0);
    s.apply(Event::WorkTime { account: id.into(), request, work, error: None, written });
}

/// Another Exchange account in `s`, its jobs so far taken.
fn another(s: &mut Session, email: &str) -> String {
    let id =
        s.run("account.add", &json!({"email": email, "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"})).unwrap()["account"]
            .as_str()
            .unwrap()
            .to_string();
    s.take_jobs();
    id
}

/// Gap 9: the work time Outlook set for an Exchange mailbox comes in, moved from the mailbox's
/// zone to this computer's; one changed in Outlook since is taken, one changed here written
/// over it, in its zone.
#[test]
fn a_mailboxs_work_time_is_taken_or_written_over() {
    let (mut s, id) = exchange("mailbox-work");
    // Read with its calendar, once an hour at most.
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::default() });
    assert_eq!(work_jobs(&mut s), [(id.clone(), None)]);
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::default() });
    assert_eq!(work_jobs(&mut s), [], "not again within the hour");
    // Met for the first time, MailCraft's as it starts: the mailbox's. Tuesday to Saturday,
    // 09:00 to 18:00 an hour east of here: 08:00 to 17:00 here.
    let tue_sat = 0b011_1110;
    said(&mut s, &id, Some(mailbox(tue_sat, 9 * 60, 18 * 60, 60)));
    assert_eq!(s.work_time(), WorkPeriod { days: tue_sat, start: 8 * 60, end: 17 * 60 });
    assert_eq!(work_jobs(&mut s), [], "nothing written");
    assert!(s.notices.iter().any(|n| n.text.contains("Work time taken from your mailbox")), "said");
    // The same again: nothing changes.
    said(&mut s, &id, Some(mailbox(tue_sat, 9 * 60, 18 * 60, 60)));
    assert_eq!((s.work_time().start, work_jobs(&mut s)), (8 * 60, vec![]));
    // Changed in Outlook: taken.
    said(&mut s, &id, Some(mailbox(tue_sat, 10 * 60, 18 * 60, 60)));
    assert_eq!(s.work_time(), WorkPeriod { days: tue_sat, start: 9 * 60, end: 17 * 60 });
    // Changed here: the mailbox is read at once, and written over in its own zone.
    s.run("calendar.workTime", &json!({"start": "07:00"})).unwrap();
    assert_eq!(work_jobs(&mut s), [(id.clone(), None)]);
    said(&mut s, &id, Some(mailbox(tue_sat, 10 * 60, 18 * 60, 60)));
    let written = mailbox(tue_sat, 8 * 60, 18 * 60, 60);
    assert_eq!(work_jobs(&mut s), [(id.clone(), Some(written.clone()))]);
    assert_eq!(s.work_time().start, 7 * 60, "MailCraft's kept");
    // The mailbox gives it back: agreed, nothing more.
    said(&mut s, &id, Some(written));
    assert_eq!(work_jobs(&mut s), []);
    assert_eq!(s.prefs.mailbox_work.get(&id).map(|a| a.local), Some(s.work_time()));
    // Changed in both places since: MailCraft's.
    s.run("calendar.workTime", &json!({"end": "16:00"})).unwrap();
    work_jobs(&mut s);
    said(&mut s, &id, Some(mailbox(tue_sat, 6 * 60, 12 * 60, 60)));
    assert_eq!(work_jobs(&mut s), [(id.clone(), Some(mailbox(tue_sat, 8 * 60, 17 * 60, 60)))]);
    assert_eq!((s.work_time().start, s.work_time().end), (7 * 60, 16 * 60));
    // A server that couldn't be asked changes nothing.
    let request = asked(&mut s, &id);
    s.apply(Event::WorkTime { account: id.clone(), request, work: None, error: Some("the server couldn't be reached".into()), written: false });
    assert_eq!((work_jobs(&mut s), s.work_time().start), (vec![], 7 * 60));
    // Removed, the account's agreement goes with it.
    s.run("account.remove", &json!({"account": id})).unwrap();
    assert!(s.prefs.mailbox_work.is_empty());
}

/// A mailbox with no work time (Outlook never set one) gets MailCraft's, in this computer's
/// zone, once it was set here; MailCraft's set here wins the first time too. Other accounts'
/// servers aren't asked.
#[test]
fn mailcrafts_work_time_goes_to_a_mailbox_that_has_none_or_where_it_was_set() {
    let (mut s, id) = exchange("mailbox-work-none");
    said(&mut s, &id, None);
    assert_eq!(work_jobs(&mut s), [], "never set here: nothing to give");
    s.run("calendar.workTime", &json!({"start": "08:30"})).unwrap();
    assert_eq!(work_jobs(&mut s), [(id.clone(), None)]);
    assert!(s.prefs.work_time_set);
    said(&mut s, &id, None);
    let here = WorkHours { periods: vec![WorkPeriod { start: 8 * 60 + 30, ..WorkPeriod::default() }], zone: WorkZone::default() };
    assert_eq!(work_jobs(&mut s), [(id.clone(), Some(here))]);

    let (mut s, id) = exchange("mailbox-work-mine");
    s.run("calendar.workTime", &json!({"start": "09:30"})).unwrap();
    assert_eq!(work_jobs(&mut s), [(id.clone(), None)], "read, to be written over");
    said(&mut s, &id, Some(mailbox(0b001_1111, 8 * 60, 17 * 60, 0)));
    assert_eq!(work_jobs(&mut s), [(id.clone(), Some(mailbox(0b001_1111, 9 * 60 + 30, 17 * 60, 0)))]);
    assert_eq!(s.work_time().start, 9 * 60 + 30);

    let mut s = Session::open(Some(temp("mailbox-work-imap")), mailcraft_model::dates::Clock::new(NOW, 0));
    let imap = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    s.apply(Event::DavSynced { account: imap.clone(), sync: Box::default() });
    s.run("calendar.workTime", &json!({"start": "09:30"})).unwrap();
    assert_eq!(work_jobs(&mut s), []);
}

/// Gap 9: a mailbox's hours that a zone far off puts past midnight here are taken in that zone,
/// which the work time keeps: the calendar shades them where they fall, and they're written
/// back in it. Put back in this computer's zone, they're written in this one.
#[test]
fn a_far_mailboxs_hours_are_kept_in_its_time_zone() {
    let (mut s, id) = exchange("mailbox-work-far");
    // 09:00 to 18:00 ten hours west is 19:00 to 04:00 here.
    let far = mailbox(0b001_1111, 9 * 60, 18 * 60, -600);
    said(&mut s, &id, Some(far.clone()));
    assert_eq!(s.work_time(), WorkPeriod { days: 0b001_1111, start: 9 * 60, end: 18 * 60 });
    assert_eq!(s.prefs.work_zone.as_ref(), Some(&far.zone));
    assert_eq!(work_jobs(&mut s), [], "nothing written");
    // Monday 19 October 2026: 19:00 to 04:00 UTC.
    let monday = day("2026-10-19") * 86_400;
    assert!(
        s.work_spans(monday, monday + 2 * 86_400).contains(&(monday + 19 * 3600, monday + 28 * 3600)),
        "{:?}",
        s.work_spans(monday, monday + 2 * 86_400)
    );
    // The same again: agreed.
    said(&mut s, &id, Some(far.clone()));
    assert_eq!(work_jobs(&mut s), []);
    // Changed here: written in the mailbox's zone, the hours as set.
    s.run("calendar.workTime", &json!({"start": "08:00"})).unwrap();
    work_jobs(&mut s);
    said(&mut s, &id, Some(far.clone()));
    assert_eq!(work_jobs(&mut s), [(id.clone(), Some(mailbox(0b001_1111, 8 * 60, 18 * 60, -600)))]);
    said(&mut s, &id, Some(mailbox(0b001_1111, 8 * 60, 18 * 60, -600)));
    // Put back in this computer's zone: 08:00 to 18:00 here, past midnight in the mailbox's, so
    // written in this one.
    s.run("calendar.workTimeHere", &json!({})).unwrap();
    assert_eq!((s.prefs.work_zone.clone(), s.work_time().start), (None, 8 * 60));
    assert_eq!(work_jobs(&mut s), [(id.clone(), None)]);
    said(&mut s, &id, Some(mailbox(0b001_1111, 8 * 60, 18 * 60, -600)));
    let here = WorkHours { periods: vec![WorkPeriod { days: 0b001_1111, start: 8 * 60, end: 18 * 60 }], zone: WorkZone::default() };
    assert_eq!(work_jobs(&mut s), [(id.clone(), Some(here.clone()))]);
    said(&mut s, &id, Some(here));
    assert_eq!(work_jobs(&mut s), []);
}

/// Agreed with a mailbox in a zone whose clocks change when this computer's don't: neither has
/// changed when its summer time ends, so nothing is taken or written (the hours here move by
/// an hour against the mailbox's, as they would with Outlook).
#[test]
fn a_change_of_clocks_in_one_zone_changes_neither() {
    let (mut s, id) = exchange("mailbox-work-clocks");
    let pacific = WorkHours {
        periods: vec![WorkPeriod { days: 0b001_1111, start: 8 * 60, end: 16 * 60 }],
        zone: WorkZone { bias: 480, name: Some("Pacific Standard Time".into()), ..WorkZone::default() },
    };
    // October, summer there: 15:00 to 23:00 here.
    said(&mut s, &id, Some(pacific.clone()));
    assert_eq!((s.work_time().start, s.work_time().end), (15 * 60, 23 * 60));
    s.notices.clear();
    // November, winter there: 16:00 to 24:00 now, but neither side changed.
    s.set_clock(day("2026-11-16") * 86_400 + 12 * 3600, 0);
    said(&mut s, &id, Some(pacific));
    assert_eq!((s.work_time().start, work_jobs(&mut s)), (15 * 60, vec![]));
    assert!(s.notices.is_empty(), "nothing taken");
}

/// Gap 9: each day may have hours of its own (a shorter Friday): the calendar shades each day's,
/// a mailbox is given the earliest start to the latest end, and one set of hours for all again
/// takes those most days had.
#[test]
fn each_day_may_have_hours_of_its_own() {
    let (mut s, id) = exchange("each-day");
    assert!(s.run("calendar.workTime", &json!({"day": 4, "end": "13:00"})).is_err(), "not till the days have their own");
    s.run("calendar.workTime", &json!({"eachDay": true})).unwrap();
    assert!(s.hours_each_day());
    s.run("calendar.workTime", &json!({"day": 4, "end": "13:00"})).unwrap();
    s.run("calendar.workTime", &json!({"day": 0, "start": "09:30"})).unwrap();
    let got = s.run("calendar.workTime", &json!({"day": 1, "start": "07:00", "end": "15:00"})).unwrap();
    assert_eq!(got["eachDay"][4], json!({"day": 4, "start": "08:00", "end": "13:00"}));
    // Monday 19 October 2026 to Friday 23rd, this computer at UTC.
    let monday = day("2026-10-19") * 86_400;
    let spans = s.work_spans(monday, monday + 7 * 86_400);
    let at = |d: i64, h0: i64, h1: i64| (monday + d * 86_400 + h0, monday + d * 86_400 + h1);
    assert_eq!(
        spans,
        [at(0, 34_200, 61_200), at(1, 25_200, 54_000), at(2, 28_800, 61_200), at(3, 28_800, 61_200), at(4, 28_800, 46_800)],
        "Monday from 09:30, Tuesday 07:00 to 15:00, Friday to 13:00"
    );
    // The mailbox: one set of hours, 07:00 (Tuesday's start) to 17:00 (the latest end).
    work_jobs(&mut s);
    said(&mut s, &id, Some(mailbox(0b001_1111, 8 * 60, 17 * 60, 0)));
    assert_eq!(work_jobs(&mut s), [(id.clone(), Some(mailbox(0b001_1111, 7 * 60, 17 * 60, 0)))]);
    said(&mut s, &id, Some(mailbox(0b001_1111, 7 * 60, 17 * 60, 0)));
    assert_eq!(work_jobs(&mut s), [], "agreed");
    // A day's own hours within those: the mailbox's stay as they are, not asked again.
    s.run("calendar.workTime", &json!({"day": 2, "end": "16:00"})).unwrap();
    assert_eq!(work_jobs(&mut s), []);
    // One set of hours for all again: those most days have (Wednesday's and Thursday's, 08:00 to
    // 17:00; the others each have their own).
    s.run("calendar.workTime", &json!({"day": 2, "end": "17:00"})).unwrap();
    s.run("calendar.workTime", &json!({"eachDay": false})).unwrap();
    assert!(!s.hours_each_day());
    assert_eq!((s.work_time().start, s.work_time().end), (8 * 60, 17 * 60), "Wednesday and Thursday's, most days'");
    // Changed in Outlook: taken, each day's own hours within its (the earliest start and the
    // latest end moved to the mailbox's).
    s.run("calendar.workTime", &json!({"eachDay": true})).unwrap();
    s.run("calendar.workTime", &json!({"day": 4, "end": "13:00"})).unwrap();
    work_jobs(&mut s);
    said(&mut s, &id, Some(mailbox(0b001_1111, 8 * 60, 17 * 60, 0)));
    said(&mut s, &id, Some(mailbox(0b001_1111, 9 * 60, 18 * 60, 0)));
    assert!(s.hours_each_day(), "the days' own kept");
    assert_eq!([s.day_hours(0), s.day_hours(4)], [(9 * 60, 18 * 60), (9 * 60, 13 * 60)]);
    assert_eq!(s.work_summary(), WorkPeriod { days: 0b001_1111, start: 9 * 60, end: 18 * 60 }, "the mailbox's");
}

/// Review of gap 9: the work time is MailCraft's to give only once it was set here. Taken from
/// the first mailbox met, it isn't written over a second's (nor one added again), and a change
/// taken from one mailbox isn't written to the others; a change made here goes to all.
#[test]
fn mailboxes_keep_their_own_hours_till_the_work_time_is_set_here() {
    let (mut s, a) = exchange("mailbox-work-two");
    said(&mut s, &a, Some(mailbox(0b001_1111, 8 * 60, 16 * 60, 0)));
    assert_eq!((s.work_time().start, s.prefs.work_time_set), (8 * 60, false), "taken, not set here");
    let b = another(&mut s, "riley@contoso.example");
    let theirs = mailbox(0b011_1110, 12 * 60, 20 * 60, 0);
    said(&mut s, &b, Some(theirs.clone()));
    assert_eq!((work_jobs(&mut s), s.work_time().start), (vec![], 8 * 60), "each keeps its own");
    said(&mut s, &b, Some(theirs.clone()));
    assert_eq!(work_jobs(&mut s), [], "agreed as they are");
    // Changed in the first one's Outlook: taken, and not written to the second.
    said(&mut s, &a, Some(mailbox(0b001_1111, 7 * 60, 15 * 60, 0)));
    assert_eq!(s.work_time().start, 7 * 60);
    said(&mut s, &b, Some(theirs.clone()));
    assert_eq!(work_jobs(&mut s), []);
    // Removed and added again: met as a second mailbox is, left as it is.
    s.run("account.remove", &json!({"account": b})).unwrap();
    let b = another(&mut s, "riley@contoso.example");
    said(&mut s, &b, Some(theirs.clone()));
    assert_eq!(work_jobs(&mut s), []);
    // Changed here: written to both.
    s.run("calendar.workTime", &json!({"end": "17:00"})).unwrap();
    work_jobs(&mut s);
    said(&mut s, &a, Some(mailbox(0b001_1111, 7 * 60, 15 * 60, 0)));
    said(&mut s, &b, Some(theirs));
    let ours = mailbox(0b001_1111, 7 * 60, 17 * 60, 0);
    assert_eq!(work_jobs(&mut s), [(a, Some(ours.clone())), (b, Some(ours))]);
}

/// Review of gap 9: MailCraft's is written over the mailbox's as it was read (the worker
/// writes nothing if Outlook changed it meanwhile); what the server keeps after is agreed on
/// however it reads, so a server storing hours its own way isn't written every hour. An answer
/// for an account removed since is let go.
#[test]
fn a_write_is_over_what_was_read_and_its_answer_agreed() {
    let (mut s, id) = exchange("mailbox-work-written");
    s.run("calendar.workTime", &json!({"start": "09:00", "end": "17:00"})).unwrap();
    work_jobs(&mut s);
    let read = mailbox(0b001_1111, 8 * 60, 16 * 60, 0);
    said(&mut s, &id, Some(read.clone()));
    let seen: Vec<_> = s.take_jobs().into_iter().filter_map(|j| if let Job::WorkTime { seen, .. } = j { Some(seen) } else { None }).collect();
    assert_eq!(seen, [Some(read)], "over what was read");
    // Kept its own way (to the quarter hour, say): agreed, not written again.
    let kept = mailbox(0b001_1111, 9 * 60, 16 * 60 + 45, 0);
    answer(&mut s, &id, Some(kept.clone()), true);
    assert_eq!(work_jobs(&mut s), []);
    said(&mut s, &id, Some(kept));
    assert_eq!((work_jobs(&mut s), s.work_time().end), (vec![], 17 * 60), "neither changed since");
    // Removed while a read was on its way: its answer leaves nothing and writes nothing.
    s.run("calendar.workTime", &json!({"start": "10:00"})).unwrap();
    s.run("account.remove", &json!({"account": id})).unwrap();
    s.take_jobs();
    answer(&mut s, &id, Some(mailbox(0b001_1111, 6 * 60, 12 * 60, 0)), false);
    assert_eq!((work_jobs(&mut s), s.prefs.mailbox_work.len(), s.work_time().start), (vec![], 0, 10 * 60));
}

/// Review of gap 9: a write the worker didn't make, the mailbox having changed in Outlook since
/// it was read, isn't asked again: what the mailbox says now, the newer, is taken.
#[test]
fn a_mailbox_changed_before_a_write_is_taken_not_written_over() {
    let (mut s, id) = exchange("mailbox-work-refused");
    s.run("calendar.workTime", &json!({"start": "09:00", "end": "17:00"})).unwrap();
    work_jobs(&mut s);
    said(&mut s, &id, Some(mailbox(0b001_1111, 8 * 60, 16 * 60, 0)));
    assert_eq!(work_jobs(&mut s).len(), 1, "a write asked");
    // Changed in Outlook meanwhile: not written, and said as it is now.
    let outlook = mailbox(0b001_1111, 7 * 60, 15 * 60, 0);
    answer(&mut s, &id, Some(outlook.clone()), false);
    assert_eq!(work_jobs(&mut s), [], "not asked again");
    assert_eq!((s.work_time().start, s.work_time().end), (7 * 60, 15 * 60), "taken");
    // The next read finds them agreed.
    said(&mut s, &id, Some(outlook));
    assert_eq!(work_jobs(&mut s), []);
}

/// Review of gap 9: an answer still on its way when its account was removed and added again
/// under the same id is the old account's: let go, the new one's own read taken.
#[test]
fn an_answer_for_an_account_before_it_was_added_again_is_let_go() {
    let (mut s, id) = exchange("mailbox-work-again");
    s.run("calendar.workTime", &json!({"start": "09:00"})).unwrap();
    let old = s.work_asked.get(&id).map(|a| a.0);
    s.run("account.remove", &json!({"account": id})).unwrap();
    // As once MailCraft has opened again: while it runs, no id is given twice.
    s.gone_ids.clear();
    let again = another(&mut s, "zoe@contoso.example");
    assert_eq!(again, id, "the same id");
    let new = asked(&mut s, &again);
    s.apply(Event::WorkTime {
        account: id.clone(),
        request: old.unwrap(),
        work: Some(mailbox(0b001_1111, 6 * 60, 12 * 60, 0)),
        error: None,
        written: false,
    });
    assert_eq!((work_jobs(&mut s), s.prefs.mailbox_work.get(&id)), (vec![], None), "the old answer let go");
    let theirs = mailbox(0b001_1111, 8 * 60, 16 * 60, 0);
    s.apply(Event::WorkTime { account: id.clone(), request: new, work: Some(theirs.clone()), error: None, written: false });
    assert_eq!(work_jobs(&mut s), [(id, Some(mailbox(0b001_1111, 9 * 60, 17 * 60, 0)))], "the new one's read: written over, set here");
}

/// Review of gap 9: whether the work time was set here is kept with the settings as it is, never
/// read back as set: a work time taken from one mailbox, the app started again, doesn't go over
/// a second mailbox's.
#[test]
fn a_work_time_taken_is_still_not_set_here_after_a_restart() {
    let (mut s, a) = exchange("mailbox-work-restart");
    said(&mut s, &a, Some(mailbox(0b001_1111, 8 * 60, 16 * 60, 0)));
    assert_eq!((s.work_time().start, s.prefs.work_time_set), (8 * 60, false));
    let saved = serde_json::to_value(&s.prefs).unwrap();
    s.prefs = crate::Prefs::from_saved(&saved).unwrap().0;
    assert!(!s.prefs.work_time_set, "kept as it was");
    let b = another(&mut s, "riley@contoso.example");
    said(&mut s, &b, Some(mailbox(0b011_1110, 12 * 60, 20 * 60, 0)));
    assert_eq!((work_jobs(&mut s), s.work_time().start), (vec![], 8 * 60), "the second keeps its own");
}

/// Settings saved before MailCraft kept whether the work time was set here: hours not as they
/// start were set here (no mailbox's could be taken then).
#[test]
fn a_work_time_saved_before_was_set_here() {
    let read = |v: serde_json::Value| crate::Prefs::from_saved(&v).map(|(p, _)| p.work_time_set);
    assert_eq!(read(json!({"workTime": {"days": 31, "start": 540, "end": 1020}})), Some(true));
    assert_eq!(read(json!({"workTime": {"days": 31, "start": 480, "end": 1020}})), Some(false), "as it starts");
    assert_eq!(read(json!({})), Some(false));
    assert_eq!(read(json!({"workTime": {"days": 31, "start": 540, "end": 1020}, "workTimeSet": false})), Some(false), "said");
}

/// Settings whose days' own hours name no weekday (edited by hand) have no hours of each day's
/// own: the work time's hold every day, and the switch turns them on.
#[test]
fn hours_of_no_weekday_are_no_days_own() {
    let (mut s, _) = exchange("each-day-none");
    s.prefs.day_hours.insert(9, crate::session::DayHours { start: 6 * 60, end: 7 * 60 });
    assert!(!s.hours_each_day());
    let got = s.run("calendar.workTime", &json!({})).unwrap();
    assert!(got.get("eachDay").is_none(), "{got}");
    s.run("calendar.workTime", &json!({"eachDay": true})).unwrap();
    assert!(s.hours_each_day());
    assert_eq!(s.day_hours(0), (8 * 60, 17 * 60));
}

/// Review of gap 9: a change made here written to two mailboxes, one of them changed in Outlook
/// meanwhile: its change is taken, and the other mailbox, given the change made here (abandoned
/// now), is written the one taken, once, whichever answers first.
#[test]
fn a_change_refused_by_one_mailbox_goes_to_the_others_as_taken() {
    for refused_first in [true, false] {
        let (mut s, a) = exchange(&format!("mailbox-work-spread-{refused_first}"));
        s.run("calendar.workTime", &json!({"start": "09:00", "end": "17:00"})).unwrap();
        let b = another(&mut s, "riley@contoso.example");
        work_jobs(&mut s);
        let old = mailbox(0b001_1111, 8 * 60, 16 * 60, 0);
        said(&mut s, &a, Some(old.clone()));
        said(&mut s, &b, Some(old.clone()));
        work_jobs(&mut s);
        // A change made here: both read, both to be written.
        s.run("calendar.workTime", &json!({"start": "10:00"})).unwrap();
        work_jobs(&mut s);
        let ours = mailbox(0b001_1111, 10 * 60, 17 * 60, 0);
        answer(&mut s, &a, Some(old.clone()), false);
        answer(&mut s, &b, Some(old.clone()), false);
        assert_eq!(work_jobs(&mut s), [(a.clone(), Some(ours.clone())), (b.clone(), Some(ours.clone()))]);
        // The first refuses (changed in Outlook meanwhile); the second writes the change. Each
        // answers the write it was asked.
        let outlook = mailbox(0b001_1111, 7 * 60, 15 * 60, 0);
        let asked = |s: &Session, id: &str| s.work_asked.get(id).map_or(0, |w| w.0);
        let (ra, rb) = (asked(&s, &a), asked(&s, &b));
        let event = |id: &str, request, work: &WorkHours, written| Event::WorkTime {
            account: id.into(),
            request,
            work: Some(work.clone()),
            error: None,
            written,
        };
        let refuse = |s: &mut Session| s.apply(event(&a, ra, &outlook, false));
        let write = |s: &mut Session| s.apply(event(&b, rb, &ours, true));
        if refused_first {
            refuse(&mut s);
            write(&mut s);
        } else {
            write(&mut s);
            refuse(&mut s);
        }
        assert_eq!((s.work_time().start, s.work_time().end), (7 * 60, 15 * 60), "{refused_first}: taken");
        // The second is read again and given the one taken, over the change it holds.
        let jobs = work_jobs(&mut s);
        let asked: Vec<&String> = jobs.iter().map(|j| &j.0).collect();
        assert_eq!(asked, [&b], "{refused_first}: {jobs:?}");
        if jobs[0].1.is_none() {
            answer(&mut s, &b, Some(ours.clone()), false);
            assert_eq!(work_jobs(&mut s), [(b.clone(), Some(outlook.clone()))], "{refused_first}");
        } else {
            assert_eq!(jobs[0].1, Some(outlook.clone()), "{refused_first}");
        }
        answer(&mut s, &b, Some(outlook.clone()), true);
        assert_eq!(work_jobs(&mut s), [], "{refused_first}: once");
        said(&mut s, &a, Some(outlook.clone()));
        said(&mut s, &b, Some(outlook.clone()));
        assert_eq!((work_jobs(&mut s), s.work_time().start), (vec![], 7 * 60), "{refused_first}: agreed");
    }
}

/// An IMAP account whose calendars are on a CalDAV server that schedules (as Nextcloud's or
/// Stalwart's), found by a sync; this computer at UTC, its jobs so far taken.
fn caldav(name: &str) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let sync = mailcraft_model::pim::DavSync {
        caldav_home: Some("https://dav.studio.example/cal/".into()),
        auto_schedule: Some(true),
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    (s, id)
}

fn week(periods: &[(u8, u16, u16)], zone: WorkZone) -> WorkHours {
    WorkHours { periods: periods.iter().map(|(days, start, end)| WorkPeriod { days: *days, start: start * 60, end: end * 60 }).collect(), zone }
}

/// A CalDAV server's work time (RFC 7953, on its inbox) is kept in step as a mailbox's is, but
/// with each day's own hours: written as they are, and taken as they are. Before, only Exchange
/// accounts' servers were asked.
#[test]
fn a_calendar_servers_work_time_keeps_each_days_hours() {
    let (mut s, id) = caldav("caldav-work");
    assert_eq!(work_jobs(&mut s), [(id.clone(), None)], "read with its calendar");
    // None kept there, and none set here: the default isn't given it.
    said(&mut s, &id, None);
    assert_eq!(work_jobs(&mut s), []);
    // A shorter Friday set here: written with each day's own hours, in this computer's zone by
    // its name (a mailbox would have been left as it was: within its hours).
    let utc = WorkZone { name: Some(s.clock.local_zone().id()), ..WorkZone::default() };
    s.run("calendar.workTime", &json!({"eachDay": true})).unwrap();
    s.run("calendar.workTime", &json!({"day": 4, "end": "13:00"})).unwrap();
    work_jobs(&mut s);
    said(&mut s, &id, None);
    let jobs = work_jobs(&mut s);
    let mine = week(&[(0b000_1111, 8, 17), (0b001_0000, 8, 13)], utc.clone());
    assert_eq!(jobs.len(), 1);
    let set = jobs[0].1.clone().unwrap();
    assert_eq!((set.periods.clone(), set.zone.name.clone()), (mine.periods.clone(), utc.name.clone()));
    answer(&mut s, &id, Some(set.clone()), true);
    said(&mut s, &id, Some(set));
    assert_eq!(work_jobs(&mut s), [], "agreed");
    // Changed there alone (Nextcloud's Availability settings, in Dhaka's zone, six hours east):
    // taken, each day's own, moved here.
    let dhaka = WorkZone { name: Some("Asia/Dhaka".into()), ..WorkZone::default() };
    said(&mut s, &id, Some(week(&[(0b000_0111, 9, 17), (0b000_1000, 10, 14)], dhaka.clone())));
    assert!(s.notices.iter().any(|n| n.text.contains("Work time taken from your calendar server")), "said");
    assert!(s.hours_each_day());
    assert_eq!(s.work_time().days, 0b000_1111, "Friday not worked there");
    assert_eq!([s.day_hours(0), s.day_hours(2), s.day_hours(3)], [(3 * 60, 11 * 60), (3 * 60, 11 * 60), (4 * 60, 8 * 60)]);
    assert_eq!(work_jobs(&mut s), [], "nothing written");
    // The same again: agreed. One set of hours for every day there: taken as that.
    said(&mut s, &id, Some(week(&[(0b000_0111, 9, 17), (0b000_1000, 10, 14)], dhaka.clone())));
    assert_eq!(work_jobs(&mut s), []);
    said(&mut s, &id, Some(week(&[(0b001_1111, 9, 17)], dhaka.clone())));
    assert!(!s.hours_each_day());
    assert_eq!(s.work_time(), WorkPeriod { days: 0b001_1111, start: 3 * 60, end: 11 * 60 });
    // Changed here: written in the server's zone, over what was read.
    s.run("calendar.workTime", &json!({"end": "12:00"})).unwrap();
    work_jobs(&mut s);
    said(&mut s, &id, Some(week(&[(0b001_1111, 9, 17)], dhaka.clone())));
    assert_eq!(work_jobs(&mut s), [(id.clone(), Some(week(&[(0b001_1111, 9, 18)], dhaka)))]);
}

/// Review: on first meeting, a calendar server's hours are taken only when nothing was set here
/// and no other server's were met first; a second server's are left as they are, as a second
/// mailbox's. Hours set here go to every one, each as it keeps them.
#[test]
fn a_calendar_server_met_second_keeps_its_own_hours() {
    let (mut s, ex) = exchange("caldav-work-second");
    said(&mut s, &ex, Some(mailbox(0b001_1111, 8 * 60, 16 * 60, 0)));
    assert_eq!(s.work_time().end, 16 * 60, "the first met: taken");
    let id = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let sync = mailcraft_model::pim::DavSync {
        caldav_home: Some("https://dav.studio.example/cal/".into()),
        auto_schedule: Some(true),
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    s.take_jobs();
    let dhaka = WorkZone { name: Some("Asia/Dhaka".into()), ..WorkZone::default() };
    let theirs = week(&[(0b000_0111, 9, 17), (0b000_1000, 10, 14)], dhaka);
    said(&mut s, &id, Some(theirs.clone()));
    assert_eq!((work_jobs(&mut s), s.work_time().end, s.hours_each_day()), (vec![], 16 * 60, false), "each keeps its own");
    said(&mut s, &id, Some(theirs.clone()));
    assert_eq!(work_jobs(&mut s), [], "agreed as they are");
    // Set here, a shorter Friday: the calendar server is given each day's, in its zone; the
    // mailbox's one set of hours (08:00 to 16:00) is as it was, so it's left.
    s.run("calendar.workTime", &json!({"eachDay": true})).unwrap();
    s.run("calendar.workTime", &json!({"day": 4, "end": "13:00"})).unwrap();
    work_jobs(&mut s);
    said(&mut s, &ex, Some(mailbox(0b001_1111, 8 * 60, 16 * 60, 0)));
    said(&mut s, &id, Some(theirs.clone()));
    let jobs = work_jobs(&mut s);
    assert_eq!(jobs, [(id, Some(week(&[(0b000_1111, 14, 22), (0b001_0000, 14, 19)], theirs.zone)))]);
}

/// Review: hours taken from a mailbox (one set for all its days) while the days here have their
/// own keep them within its hours, so the calendar server is still given each day's; before,
/// they became one set, and the next change here gave the server the same hours every day.
#[test]
fn hours_taken_from_a_mailbox_keep_each_days_own() {
    let (mut s, ex) = exchange("work-taken-keeps-days");
    let id = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let sync = mailcraft_model::pim::DavSync {
        caldav_home: Some("https://dav.studio.example/cal/".into()),
        auto_schedule: Some(true),
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    s.run("calendar.workTime", &json!({"eachDay": true})).unwrap();
    s.run("calendar.workTime", &json!({"day": 4, "end": "13:00"})).unwrap();
    work_jobs(&mut s);
    // Both agreed with 08:00 to 17:00, Friday to 13:00 (the mailbox: the earliest start to the
    // latest end).
    let utc = WorkZone { name: Some(s.clock.local_zone().id()), ..WorkZone::default() };
    let ours = week(&[(0b000_1111, 8, 17), (0b001_0000, 8, 13)], utc.clone());
    asked(&mut s, &ex);
    answer(&mut s, &ex, Some(mailbox(0b001_1111, 8 * 60, 17 * 60, 0)), true);
    asked(&mut s, &id);
    answer(&mut s, &id, Some(ours.clone()), true);
    // Changed in Outlook to 07:00 to 16:00: the days keep their own within it.
    said(&mut s, &ex, Some(mailbox(0b001_1111, 7 * 60, 16 * 60, 0)));
    assert_eq!(s.work_periods(), week(&[(0b000_1111, 7, 16), (0b001_0000, 7, 13)], utc.clone()).periods);
    assert_eq!(work_jobs(&mut s), [], "the calendar server isn't given it: taken from one mailbox");
    said(&mut s, &id, Some(ours.clone()));
    assert_eq!(work_jobs(&mut s), [], "the calendar server as agreed");
    // Changed here, a Friday to 12:00: the calendar server is given each day's.
    s.run("calendar.workTime", &json!({"day": 4, "end": "12:00"})).unwrap();
    work_jobs(&mut s);
    said(&mut s, &id, Some(ours));
    let jobs = work_jobs(&mut s);
    assert_eq!(jobs, [(id, Some(week(&[(0b000_1111, 7, 16), (0b001_0000, 7, 12)], utc)))]);
    // A span that leaves a day's hours out of it gives that day the span.
    said(&mut s, &ex, Some(mailbox(0b001_1111, 7 * 60, 16 * 60, 0)));
    said(&mut s, &ex, Some(mailbox(0b001_1111, 13 * 60, 18 * 60, 0)));
    assert_eq!([s.day_hours(0), s.day_hours(4)], [(13 * 60, 18 * 60), (13 * 60, 18 * 60)]);
}

/// Review: a calendar server met for the first time once the work time was set here is given
/// MailCraft's, over its own (as a mailbox is); what it had is what's written over.
#[test]
fn a_calendar_server_met_after_the_work_time_was_set_gets_mailcrafts() {
    let (mut s, id) = caldav("caldav-work-set-first");
    work_jobs(&mut s);
    s.run("calendar.workTime", &json!({"end": "16:00"})).unwrap();
    work_jobs(&mut s);
    let dhaka = WorkZone { name: Some("Asia/Dhaka".into()), ..WorkZone::default() };
    let theirs = week(&[(0b001_1111, 9, 17)], dhaka.clone());
    said(&mut s, &id, Some(theirs.clone()));
    assert_eq!(s.work_time().end, 16 * 60, "not taken");
    let jobs: Vec<Job> = s.take_jobs().into_iter().filter(|j| matches!(j, Job::WorkTime { .. })).collect();
    let [Job::WorkTime { set, seen, .. }] = &jobs[..] else { panic!("one write: {jobs:?}") };
    assert_eq!((set.clone(), seen.clone()), (Some(week(&[(0b001_1111, 14, 22)], dhaka)), Some(theirs)));
}

/// Review: a mailbox's hours that end before they start (a server's own, never MailCraft's),
/// taken while the days here have their own, don't crash keeping them within those hours.
#[test]
fn hours_that_end_before_they_start_are_taken_without_a_crash() {
    let (mut s, ex) = exchange("work-taken-backwards");
    s.run("calendar.workTime", &json!({"eachDay": true})).unwrap();
    s.run("calendar.workTime", &json!({"day": 4, "end": "13:00"})).unwrap();
    work_jobs(&mut s);
    asked(&mut s, &ex);
    answer(&mut s, &ex, Some(mailbox(0b001_1111, 8 * 60, 17 * 60, 0)), true);
    said(&mut s, &ex, Some(mailbox(0b001_1111, 17 * 60, 8 * 60, 0)));
    assert_eq!(s.work_time().days, 0b001_1111);
}

/// Review: a calendar server's work time read on 31 December and again on 1 January is the same,
/// though its zone's changes of clocks are worked out for each year (Mexico City's summer time
/// ended with 2022). Before, it read as changed there, and was taken again ("Work time taken").
#[test]
fn a_calendar_servers_work_time_is_the_same_across_new_year() {
    let (mut s, id) = caldav("caldav-work-new-year");
    work_jobs(&mut s);
    let text = "BEGIN:VCALENDAR\r\nBEGIN:VAVAILABILITY\r\nBEGIN:AVAILABLE\r\nDTSTART;TZID=America/Mexico_City:20240101T090000\r\n\
DTEND;TZID=America/Mexico_City:20240101T170000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR\r\nEND:AVAILABLE\r\nEND:VAVAILABILITY\r\nEND:VCALENDAR\r\n";
    // 31 December 2022 and 1 January 2023, at noon UTC.
    let read = |t: i64| mailcraft_model::pim::ical::read_availability(text, t).unwrap().unwrap();
    let (december, january) = (read(1_672_488_000), read(1_672_574_400));
    assert_ne!(december.zone, january.zone, "each year's clocks");
    // Agreed in December, each as it was though they differ (09:00 to 17:00 in Mexico City; 08:00
    // to 17:00 here, at UTC).
    let local = s.work_periods();
    let agreed = crate::session::AgreedWork { local: s.work_summary(), each_day: local, zone: None, mailbox: december };
    s.prefs.mailbox_work.insert(id.clone(), agreed);
    s.clock.now = 1_672_574_400;
    said(&mut s, &id, Some(january));
    assert_eq!((s.work_time().start, s.work_time().end), (8 * 60, 17 * 60), "not taken");
    assert!(!s.notices.iter().any(|n| n.text.contains("Work time taken")));
    assert_eq!(work_jobs(&mut s), []);
}
