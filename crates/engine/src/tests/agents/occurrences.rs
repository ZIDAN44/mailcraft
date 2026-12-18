//! One occurrence named is that one, or refused (GHSA-j6hp-9m89-5m2c, found in the twenty-ninth
//! review: of a series made of dates alone, the whole series was deleted).

use super::*;

/// An event of the user's on the sample's own calendar, at `dates` besides its first.
fn dated(s: &mut Session, dates: &[i64]) -> (String, i64) {
    let p = json!({"account": "sample", "summary": "Session", "start": NOW + 86_400, "end": NOW + 90_000});
    let uid = s.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    let e = s.pim_mut("sample").events.iter_mut().find(|e| e.event.uid == uid).unwrap();
    e.event.rdates = dates.iter().map(|d| e.event.start + d).collect();
    (uid.clone(), e.event.start)
}

#[test]
fn an_occurrence_of_a_series_of_dates_goes_alone() {
    let mut s = sample_session("agents-dates-alone");
    let day = 86_400;
    let (uid, start) = dated(&mut s, &[day, 5 * day]);
    let there = |s: &Session, at: i64| s.occurrence_event(&uid, at).is_some();
    // None of its days: refused, before an agent's is asked about as well.
    let none = json!({"uid": uid, "occurrence": start + 2 * day});
    assert!(s.run("event.delete", &none).unwrap_err().to_string().contains("no occurrence"));
    s.prefs.agents = true;
    s.prefs.agents_run = true;
    assert!(s.agent_may_run("event.delete", &none).unwrap_err().contains("no occurrence"));
    let one = json!({"uid": uid, "occurrence": start + day});
    assert!(s.agent_may_run("event.delete", &one).is_ok());
    s.run_for_agent("event.delete", &one).unwrap();
    assert!(there(&s, start) && !there(&s, start + day) && there(&s, start + 5 * day));
    // The series whole, with none named.
    s.run("event.delete", &json!({"uid": uid})).unwrap();
    assert!(s.find_event(&uid).is_none());
}

#[test]
fn an_event_that_doesnt_repeat_has_only_itself() {
    let mut s = sample_session("agents-dates-none");
    let (uid, start) = dated(&mut s, &[]);
    assert!(s.run("event.delete", &json!({"uid": uid, "occurrence": start + 86_400})).is_err());
    assert!(s.find_event(&uid).is_some());
    s.run("event.delete", &json!({"uid": uid, "occurrence": start})).unwrap();
    assert!(s.find_event(&uid).is_none());
}
