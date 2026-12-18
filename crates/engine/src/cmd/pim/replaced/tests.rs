//! Every field of an event, a task and a contact is compared ([`changed`]): each struct is
//! written out here whole, with no `..Default::default()`, so a field added to one doesn't build
//! until it's here, and each is then taken out and must be said.

use mailcraft_model::ical::{Attendee, CalEvent};
use mailcraft_model::pim::{Task, TaskPriority, TaskSource, TaskStatus};
use mailcraft_model::vcard::{Card, PostalAddress, Typed};
use serde::de::DeserializeOwned;

use super::*;

fn some(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// Each field of `full` emptied in turn, alone: said as replaced, by its name, with nothing in
/// its place.
fn each_is_said<T: Serialize + Default + DeserializeOwned>(full: &T) {
    let Value::Object(all) = serde_json::to_value(full).unwrap() else { panic!("an object") };
    let Value::Object(new) = serde_json::to_value(T::default()).unwrap() else { panic!("an object") };
    for name in all.keys() {
        let mut without = all.clone();
        without.remove(name);
        // A field an item must have is as a new one has it.
        if let Some(v) = new.get(name) {
            without.insert(name.clone(), v.clone());
        }
        let after: T = serde_json::from_value(Value::Object(without)).unwrap();
        let said: Vec<String> = changed(full, &after, &|_, _| None).into_iter().map(|r| r.field).collect();
        let wanted = if name == "extra" { some(&["NICKNAME", "VALARM"]) } else { some(&[name]) };
        assert_eq!(said, wanted, "{name} taken out");
        assert!(changed(&after, full, &|_, _| None).is_empty(), "{name} filled in");
    }
    assert!(changed(full, full, &|_, _| None).is_empty());
}

#[test]
fn no_field_of_an_event_task_or_contact_is_left_out() {
    let extra = some(&["item1.NICKNAME:Zo\\, Z", "BEGIN:VALARM", "TRIGGER:-PT15M", "END:VALARM"]);
    each_is_said(&CalEvent {
        uid: "u".into(),
        summary: "Review".into(),
        description: "Notes".into(),
        location: "Room 2".into(),
        start: 86_400,
        end: 90_000,
        all_day: true,
        tzid: "Europe/Paris".into(),
        vtimezone: some(&["BEGIN:VTIMEZONE"]),
        rrule: Some("FREQ=WEEKLY".into()),
        exdates: vec![1],
        rdates: vec![2],
        recurrence_id: Some(3),
        organizer: Some(Attendee { email: "ana@example.org".into(), ..Default::default() }),
        attendees: vec![Attendee { email: "bo@example.org".into(), ..Default::default() }],
        status: "CONFIRMED".into(),
        sequence: 4,
        dtstamp: 5,
        categories: some(&["Work"]),
        extra: extra.clone(),
        join_url: "https://meet.example.org/1".into(),
        client_scheduled: true,
        server_delivered: true,
    });
    each_is_said(&Task {
        uid: "u".into(),
        title: "Call".into(),
        notes: "Before noon".into(),
        start: Some(1),
        due: Some(2),
        completed: Some(3),
        status: TaskStatus::InProgress,
        percent: 40,
        priority: TaskPriority::High,
        categories: some(&["Work"]),
        reminder: Some(4),
        rrule: Some("FREQ=DAILY".into()),
        modified: 5,
        extra: extra.clone(),
        source: Some(Box::new(TaskSource { alarms: some(&["BEGIN:VALARM"]), ..Default::default() })),
    });
    each_is_said(&Card {
        uid: "u".into(),
        name: "Zoe Park".into(),
        given: "Zoe".into(),
        family: "Park".into(),
        name_rest: "Marie;Dr.;".into(),
        emails: vec![Typed { value: "zoe@example.org".into(), kind: "work".into() }],
        phones: vec![Typed { value: "555 0100".into(), kind: String::new() }],
        org: "Studio".into(),
        department: "Story".into(),
        title: "Editor".into(),
        note: "Met at the fair".into(),
        addresses: vec![PostalAddress { city: "Oslo".into(), ..Default::default() }],
        birthday: "1990-01-02".into(),
        extra,
        as_written: [("ORG".to_string(), "ORG:Studio".to_string())].into(),
        version: "3.0".into(),
    });
}

/// A property's value is said without its line's name, group and escapes, a part between
/// `BEGIN` and `END` as one; a value that's an address or number, first, then its kind.
#[test]
fn what_is_kept_as_written_is_said_by_its_property() {
    let lines =
        ["item1.NICKNAME;X=\"a:b\":Zo\\, Z", "BEGIN:VALARM", "TRIGGER:-PT15M", "ACTION:DISPLAY", "END:VALARM", "BEGIN:VALARM", "TRIGGER:-PT5M"];
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        properties(lines.into_iter()),
        [pair("NICKNAME", "Zo, Z"), pair("VALARM", "TRIGGER:-PT15M; ACTION:DISPLAY"), pair("VALARM", "TRIGGER:-PT5M")]
    );
    assert_eq!(plain(&serde_json::json!([{"kind": "work", "value": "555 0100"}, {"value": "555 0199"}])), "555 0100 work, 555 0199");
}
