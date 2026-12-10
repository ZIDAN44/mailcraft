use super::*;

/// A work hours document as MS-OXOCFG sets it out: Pacific time (480 minutes west, an hour less
/// from the second Sunday of March, back on the first Sunday of November), 08:30 to 17:00,
/// Monday to Thursday. Its weekdays run from Sunday (0).
const PACIFIC: &str = "\u{feff}<?xml version=\"1.0\"?><Root xmlns=\"WorkingHours.xsd\"><WorkHoursVersion1><TimeZone><Bias>480</Bias>\
<Standard><Bias>0</Bias><ChangeDate><Time>02:00:00</Time><Date>0000/11/01</Date><DayOfWeek>0</DayOfWeek></ChangeDate></Standard>\
<DaylightSavings><Bias>-60</Bias><ChangeDate><Time>02:00:00</Time><Date>0000/03/02</Date><DayOfWeek>0</DayOfWeek></ChangeDate></DaylightSavings>\
<Name>Pacific Standard Time</Name><Extra>kept</Extra></TimeZone><TimeSlot><Start>08:30:00</Start><End>17:00:00</End></TimeSlot>\
<WorkDays>Monday Tuesday Wednesday Thursday</WorkDays></WorkHoursVersion1></Root>";

#[test]
fn the_document_is_read() {
    let h = from_xml(PACIFIC).unwrap();
    assert_eq!(h.periods, [WorkPeriod { days: 0b000_1111, start: 8 * 60 + 30, end: 17 * 60 }]);
    assert_eq!(h.zone.bias, 480);
    assert_eq!(h.zone.name.as_deref(), Some("Pacific Standard Time"));
    // Sunday (0 in the document) is 6 from Monday.
    let summer = h.zone.daylight.unwrap();
    assert_eq!((summer.bias, summer.month, summer.order, summer.weekday, summer.minute), (-60, 3, 2, 6, 120));
    assert_eq!(h.zone.standard.map(|c| (c.month, c.order)), Some((11, 1)));
    // Without its name, its rules: 1 July 2026 is summer (UTC−7), 1 January winter (UTC−8).
    let unnamed = WorkZone { name: None, ..h.zone.clone() };
    assert_eq!(unnamed.offset_at(1_782_864_000), -7 * 3600);
    assert_eq!(unnamed.offset_at(1_767_225_600), -8 * 3600);
}

#[test]
fn a_document_that_cant_be_worked_is_none() {
    for bad in [
        "",
        "<Root><WorkHoursVersion1/></Root>",
        &PACIFIC.replace("Monday Tuesday Wednesday Thursday", ""),
        &PACIFIC.replace("<Start>08:30:00</Start>", "<Start>18:00:00</Start>"),
        &PACIFIC.replace("08:30:00", "25:00:00"),
        &PACIFIC.replace("08:30:00", "8"),
    ] {
        assert_eq!(from_xml(bad), None, "{bad}");
    }
    // Days it doesn't know are left out; a zone it can't read is UTC.
    let odd = from_xml(&PACIFIC.replace("Thursday", "Caturday").replace("<Bias>480</Bias>", "<Bias>x</Bias>")).unwrap();
    assert_eq!(odd.periods[0].days, 0b000_0111);
    assert_eq!(odd.zone.bias, 0);
}

#[test]
fn the_document_is_changed_in_place() {
    let p = WorkPeriod { days: 0b100_0001, start: 7 * 60, end: 15 * 60 + 30 };
    let doc = with_work(PACIFIC, p).unwrap();
    // Its hours and days; its zone, and what isn't understood, as they were.
    assert!(doc.contains("<TimeSlot><Start>07:00:00</Start><End>15:30:00</End></TimeSlot>"), "{doc}");
    assert!(doc.contains("<WorkDays>Monday Sunday</WorkDays>"), "{doc}");
    assert!(doc.contains("<Extra>kept</Extra>") && doc.contains("<Time>02:00:00</Time><Date>0000/11/01</Date>"), "{doc}");
    assert_eq!(from_xml(&doc).map(|h| h.periods), Some(vec![p]));
    // No days written yet: they go after the time slot.
    let none = with_work(&PACIFIC.replace("<WorkDays>Monday Tuesday Wednesday Thursday</WorkDays>", "<WorkDays/>"), p).unwrap();
    assert!(none.contains("</TimeSlot><WorkDays>Monday Sunday</WorkDays>"), "{none}");
    let gone = with_work(&PACIFIC.replace("<WorkDays>Monday Tuesday Wednesday Thursday</WorkDays>", ""), p).unwrap();
    assert_eq!(from_xml(&gone).map(|h| h.periods), Some(vec![p]));
    // No time slot: nothing to change in place.
    assert_eq!(with_work("<Root><WorkHoursVersion1/></Root>", p), None);
    // One that isn't the one read (in a comment before it), or a document too long to read:
    // not changed in place, so made again.
    let hidden =
        PACIFIC.replace("<WorkHoursVersion1>", "<!-- <TimeSlot><Start>01:00:00</Start><End>02:00:00</End></TimeSlot> --><WorkHoursVersion1>");
    assert!(from_xml(&hidden).is_some());
    assert_eq!(with_work(&hidden, p), None);
    let long = PACIFIC.replace("<Extra>kept</Extra>", &format!("<Extra>{}</Extra>", "x".repeat(XML_MAX)));
    assert_eq!((from_xml(&long), with_work(&long, p)), (None, None));
}

#[test]
fn a_new_document_reads_back() {
    let p = WorkPeriod { days: 0b001_1111, start: 9 * 60, end: 18 * 60 };
    let h = from_xml(PACIFIC).unwrap();
    let doc = new_xml(p, &h.zone);
    let back = from_xml(&doc).unwrap();
    assert_eq!(back.periods, [p]);
    assert_eq!(back.zone, h.zone);
    // Sunday written as the document counts it (0).
    assert!(doc.contains("<Date>0000/03/02</Date><DayOfWeek>0</DayOfWeek>"), "{doc}");
    // A zone with no summer time: month 0, no change.
    let plain = from_xml(&new_xml(p, &WorkZone { bias: -540, ..WorkZone::default() })).unwrap();
    assert_eq!((plain.zone.bias, plain.zone.standard, plain.zone.daylight), (-540, None, None));
}

#[test]
fn graphs_working_hours_are_read_and_written() {
    let v = json!({
        "daysOfWeek": ["monday", "Tuesday", "friday"],
        "startTime": "09:00:00.0000000",
        "endTime": "18:30:00.0000000",
        "timeZone": {"name": "W. Europe Standard Time"}
    });
    let h = from_graph(&v).unwrap();
    assert_eq!(h.periods, [WorkPeriod { days: 0b001_0011, start: 9 * 60, end: 18 * 60 + 30 }]);
    assert_eq!(h.zone.name.as_deref(), Some("W. Europe Standard Time"));
    // A zone of the user's own: its offset, west of UTC (Pacific time's, as getSchedule's example
    // in Graph's documentation gives it).
    let custom = from_graph(&json!({"daysOfWeek": ["monday"], "startTime": "08:00:00", "endTime": "16:00:00",
        "timeZone": {"@odata.type": "#microsoft.graph.customTimeZone", "bias": 480, "name": "Customized Time Zone"}}))
    .unwrap();
    assert_eq!(custom.zone.offset_at(0), -8 * 3600);
    assert_eq!(from_graph(&json!({"daysOfWeek": [], "startTime": "08:00:00", "endTime": "16:00:00"})), None);
    assert_eq!(from_graph(&json!({"daysOfWeek": ["monday"], "startTime": "nine"})), None);
    // Written: the days in lower case, the zone as the mailbox gave it.
    let out = graph_hours(h.periods[0], v["timeZone"].clone());
    assert_eq!(out["daysOfWeek"], json!(["monday", "tuesday", "friday"]));
    assert_eq!((out["startTime"].as_str(), out["endTime"].as_str()), (Some("09:00:00.0000000"), Some("18:30:00.0000000")));
    assert_eq!(out["timeZone"], v["timeZone"]);
    assert_eq!(from_graph(&out), Some(h));
}

/// Pacific time as Outlook on the web keeps a zone of the user's own (Graph's example of
/// `getSchedule`, with its changes of clocks as Windows writes Pacific time's).
pub(crate) fn custom_pacific() -> serde_json::Value {
    json!({"@odata.type": "#microsoft.graph.customTimeZone", "bias": 480, "name": "Customized Time Zone",
        "standardOffset": {"time": "02:00:00.0000000", "dayOccurrence": 1, "dayOfWeek": "sunday", "month": 11, "year": 0},
        "daylightOffset": {"time": "02:00:00.0000000", "dayOccurrence": 2, "dayOfWeek": "sunday", "month": 3, "year": 0, "daylightBias": -60}})
}

/// Gap 9: a zone of the user's own making is read with its summer time.
#[test]
fn a_custom_zone_keeps_its_summer_time() {
    let h = from_graph(&json!({"daysOfWeek": ["monday"], "startTime": "08:00:00", "endTime": "16:00:00", "timeZone": custom_pacific()})).unwrap();
    // 1 July 2026: summer (UTC-7); 1 January: winter (UTC-8). Summer starts on 8 March 2026, the
    // second Sunday, at 02:00.
    assert_eq!(h.zone.offset_at(1_782_864_000), -7 * 3600);
    assert_eq!(h.zone.offset_at(1_767_225_600), -8 * 3600);
    let march_8 = 1_772_928_000;
    assert_eq!((h.zone.offset_at(march_8 + 9 * 3600), h.zone.offset_at(march_8 + 11 * 3600)), (-8 * 3600, -7 * 3600));
    // One change without the other, or one of a single year: its standard time all year.
    let mut lone = custom_pacific();
    lone.as_object_mut().unwrap().remove("standardOffset");
    let mut once = custom_pacific();
    once["daylightOffset"]["year"] = json!(2026);
    for z in [lone, once] {
        let h = from_graph(&json!({"daysOfWeek": ["monday"], "startTime": "08:00:00", "endTime": "16:00:00", "timeZone": z})).unwrap();
        assert_eq!((h.zone.standard, h.zone.offset_at(1_782_864_000)), (None, -8 * 3600));
    }
}

/// Gap 9: a work time's zone is written as Graph reads it back: by its name when Windows knows
/// it, else as one of the user's own making with its changes of clocks.
#[test]
fn a_zone_is_written_as_graph_reads_it() {
    let named = WorkZone { bias: -60, name: Some("W. Europe Standard Time".into()), ..WorkZone::default() };
    assert_eq!(graph_zone_value(&named), json!({"name": "W. Europe Standard Time"}));
    let custom = graph_zone(&custom_pacific());
    let v = graph_zone_value(&custom);
    assert_eq!((v["bias"].as_i64(), v["daylightOffset"]["daylightBias"].as_i64()), (Some(480), Some(-60)));
    assert_eq!(graph_zone(&v), custom);
    let plain = WorkZone { bias: -330, ..WorkZone::default() };
    assert_eq!(graph_zone(&graph_zone_value(&plain)), WorkZone { name: Some("Customized Time Zone".into()), ..plain });
}

/// A day's end at midnight is written as its last second, which both read back as the day's
/// end: Graph refuses `24:00:00` (and so did every hour's write of one).
#[test]
fn midnight_at_a_days_end_is_its_last_second() {
    let p = WorkPeriod { days: 0b001_1111, start: 9 * 60, end: 24 * 60 };
    let v = graph_hours(p, json!({"name": "UTC"}));
    assert_eq!(v["endTime"], "23:59:59.0000000");
    assert_eq!(from_graph(&v).map(|h| h.periods), Some(vec![p]));
    let doc = new_xml(p, &WorkZone::default());
    assert!(doc.contains("<End>23:59:59</End>"), "{doc}");
    assert_eq!(from_xml(&doc).map(|h| h.periods), Some(vec![p]));
    assert_eq!(with_work(PACIFIC, p).and_then(|d| from_xml(&d)).map(|h| h.periods), Some(vec![p]));
}

/// Review of gap 9: a document with its work days before its time slot is changed in place, all
/// else in it kept (the days' new length moved nothing found before them), not made again.
#[test]
fn work_days_before_the_time_slot_are_changed_in_place() {
    let doc = PACIFIC.replace(
        "<TimeSlot><Start>08:30:00</Start><End>17:00:00</End></TimeSlot><WorkDays>Monday Tuesday Wednesday Thursday</WorkDays>",
        "<WorkDays>Monday Tuesday Wednesday Thursday</WorkDays><TimeSlot><Start>08:30:00</Start><End>17:00:00</End></TimeSlot>",
    );
    assert_ne!(doc, PACIFIC);
    let p = WorkPeriod { days: 0b100_0000, start: 7 * 60, end: 15 * 60 };
    let out = with_work(&doc, p).expect("changed in place");
    assert!(out.contains("<Extra>kept</Extra>") && out.contains("<WorkDays>Sunday</WorkDays><TimeSlot>"), "{out}");
    assert_eq!(from_xml(&out).map(|h| h.periods), Some(vec![p]));
}

/// Review of gap 9: a zone kept with a weekday out of range (a hand-edited setting) is written
/// as reading it takes it, its clocks never changing, never an overflow.
#[test]
fn a_zones_weekday_out_of_range_is_written() {
    let change = |bias, month| Some(ClockChange { bias, month, order: 2, weekday: u32::MAX, minute: 120 });
    let zone = WorkZone { bias: 480, daylight: change(-60, 3), standard: change(0, 11), name: None };
    assert_eq!((zone.offset_at(1_782_864_000), zone.offset_at(1_767_225_600)), (-8 * 3600, -8 * 3600), "read: no change");
    let doc = new_xml(WorkPeriod::default(), &zone);
    let read = from_xml(&doc).expect("written").zone;
    assert_eq!((read.standard, read.daylight, read.offset_at(1_782_864_000)), (None, None, -8 * 3600), "{doc}");
}
