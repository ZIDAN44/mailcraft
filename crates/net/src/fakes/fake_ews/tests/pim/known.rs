//! A calendar read again reads only what changed there (issue #388): forty seconds on the
//! reporter's server for one appointment made elsewhere, every appointment read each time.

use mailcraft_model::pim::{DavSync, Pim, StoredEvent};

use super::*;
use crate::ews_pim::{Known, Pass};

const ANA: &str = "ana@contoso.example";

fn appointment(uid: &str, start: &str, extra: &str) -> El {
    let el = parse(&format!(
        "<t:CalendarItem><t:Subject>{uid}</t:Subject><t:UID>{uid}</t:UID><t:Start>{start}</t:Start><t:End>{start}</t:End>{extra}</t:CalendarItem>"
    ));
    el.kids[0].clone()
}

/// A weekly series `weekly`, its second occurrence (`X1`) moved, and that occurrence's item.
fn series(d: &mut Data, cal: &str) {
    let rule = "<t:CalendarItemType>RecurringMaster</t:CalendarItemType>\
                <t:ModifiedOccurrences><t:Occurrence><t:ItemId Id=\"X1\" ChangeKey=\"k\"/><t:Start>2026-10-12T14:00:00Z</t:Start>\
                <t:OriginalStart>2026-10-12T09:00:00Z</t:OriginalStart></t:Occurrence></t:ModifiedOccurrences>\
                <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek></t:WeeklyRecurrence>\
                <t:NoEndRecurrence><t:StartDate>2026-10-05Z</t:StartDate></t:NoEndRecurrence></t:Recurrence>";
    d.pim.push(PimItem::new("S1", cal, appointment("weekly", "2026-10-05T09:00:00Z", rule)));
    let moved = appointment("weekly", "2026-10-12T14:00:00Z", "<t:CalendarItemType>Exception</t:CalendarItemType>");
    d.pim.push(PimItem::new("X1", cal, moved));
}

struct Mailbox {
    server: Server,
    c: crate::ews::Client,
    pim: Pim,
    known: Known,
}

impl Mailbox {
    fn new(d: Data, shared: &[&str]) -> Mailbox {
        let server = serve(d);
        let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
        Mailbox { server, c, pim: Pim { shared: shared.iter().map(|s| s.to_string()).collect(), ..Default::default() }, known: Known::default() }
    }

    /// A whole pass, what it read kept as the engine keeps it: the items read, in order, and the
    /// events' subjects and starts.
    fn pass(&mut self) -> (Vec<String>, Vec<(String, i64)>) {
        self.server.data.lock().unwrap().got.clear();
        let mut pass = Pass::new(1_792_000_000).knowing(std::mem::take(&mut self.known));
        let sync: DavSync = loop {
            if let Some(done) = pass.step(&self.c, &self.pim).unwrap() {
                break done;
            }
        };
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        self.known = pass.known();
        self.pim.calendars = sync.calendars.clone().unwrap_or_default();
        self.pim.events = sync.events;
        let mut events: Vec<(String, i64)> = self.pim.events.iter().map(|e| (e.event.summary.clone(), e.event.start)).collect();
        events.sort();
        (std::mem::take(&mut self.server.data.lock().unwrap().got), events)
    }

    fn event(&mut self, uid: &str) -> &mut StoredEvent {
        self.pim.events.iter_mut().find(|e| e.event.uid == uid && e.event.recurrence_id.is_none()).unwrap()
    }
}

#[test]
fn a_calendar_read_again_reads_what_changed() {
    let mut d = Data::default();
    let cal = d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    series(&mut d, &cal);
    for n in 0..60 {
        d.pim.push(PimItem::new(format!("E{n}"), cal.clone(), appointment(&format!("one-{n}"), "2026-10-05T09:00:00Z", "")));
    }
    let mut m = Mailbox::new(d, &[]);
    let (got, first) = m.pass();
    assert_eq!((got.len(), first.len()), (62, 62), "whole");

    let (got, again) = m.pass();
    assert!(got.is_empty(), "nothing changed, yet read: {got:?}");
    assert_eq!(again, first, "all there, the moved occurrence with its series");

    // One made elsewhere, one changed, one deleted.
    {
        let mut d = m.server.data.lock().unwrap();
        d.pim.push(PimItem::new("NEW", cal.clone(), appointment("made-in-owa", "2026-10-06T09:00:00Z", "")));
        d.pim.iter_mut().find(|p| p.id == "E3").unwrap().el = appointment("one-3", "2026-10-07T09:00:00Z", "");
        d.pim.retain(|p| p.id != "E4");
    }
    let (mut got, now) = m.pass();
    got.sort();
    assert_eq!(got, ["E3", "NEW"]);
    assert_eq!(now.len(), 62);
    assert!(now.iter().any(|(s, _)| s == "made-in-owa") && !now.iter().any(|(s, _)| s == "one-4"));
    let moved = mailcraft_jmap::utc_date("2026-10-07T09:00:00Z").unwrap();
    assert!(now.contains(&("one-3".into(), moved)));

    // The series' moved occurrence moved again: the series' item is another then, and both come.
    m.server.data.lock().unwrap().pim.iter_mut().find(|p| p.id == "X1").unwrap().el =
        appointment("weekly", "2026-10-12T16:00:00Z", "<t:CalendarItemType>Exception</t:CalendarItemType>");
    let (got, now) = m.pass();
    assert_eq!(got, ["S1", "X1"]);
    assert!(now.contains(&("weekly".into(), mailcraft_jmap::utc_date("2026-10-12T16:00:00Z").unwrap())));
}

/// What's kept here isn't as the server had it: an event changed here, or gone from here, is read.
#[test]
fn whats_not_kept_as_it_was_is_read() {
    let mut d = Data::default();
    let cal = d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    for n in 0..4 {
        d.pim.push(PimItem::new(format!("E{n}"), cal.clone(), appointment(&format!("one-{n}"), "2026-10-05T09:00:00Z", "")));
    }
    // Two appointments under one uid, told apart by both.
    d.pim.push(PimItem::new("T1", cal.clone(), appointment("twice", "2026-10-05T09:00:00Z", "")));
    d.pim.push(PimItem::new("T2", cal.clone(), appointment("twice", "2026-10-06T09:00:00Z", "")));
    let mut m = Mailbox::new(d, &[]);
    m.pass();
    m.event("one-0").event.location = "Studio 2".into();
    m.event("one-0").dirty = true;
    m.event("one-1").etag = "another".into();
    m.pim.events.retain(|e| e.event.uid != "one-2");
    let (mut got, now) = m.pass();
    got.sort();
    got.dedup();
    assert_eq!(got, ["E0", "E1", "E2", "T1", "T2"]);
    assert_eq!(now.len(), 6);
    let uids: std::collections::BTreeSet<&str> = m.pim.events.iter().map(|e| e.event.uid.as_str()).collect();
    assert_eq!(uids.len(), 6, "{uids:?}");
}

/// A changed occurrence the server wouldn't give is asked for again at the next read, with its
/// series: it isn't lost until the series changes.
#[test]
fn a_changed_occurrence_refused_is_asked_for_again() {
    let mut d = Data::default();
    let cal = d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    series(&mut d, &cal);
    let moved = d.pim.pop().unwrap();
    d.change_keys.push(("S1".into(), "as-ever".into()));
    let mut m = Mailbox::new(d, &[]);
    assert_eq!(m.pass().1.len(), 1);
    m.server.data.lock().unwrap().pim.push(moved);
    assert_eq!(m.pass().1.len(), 2, "given now");
    assert!(m.pass().0.is_empty(), "and then known");
}

/// A colleague's calendar too, which stays one that may be changed (the events' own rights say
/// so) though none of them is read again; one of them asked its rights again, which once taken
/// away make it read-only here (it stayed editable, every change refused).
#[test]
fn a_colleagues_calendar_read_again_reads_what_changed() {
    let mut d = Data::default();
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    d.editors.push(ANA.into());
    d.pim.push(PimItem::new("A1", format!("mailbox:{ANA}"), appointment("anas", "2026-10-05T09:00:00Z", "")));
    let mut m = Mailbox::new(d, &[ANA]);
    let (got, first) = m.pass();
    assert_eq!((got.len(), first.len()), (1, 1));
    let editable = |m: &Mailbox| m.pim.calendars.iter().any(|c| c.id == mailcraft_model::pim::shared_calendar_id(ANA) && !c.read_only);
    assert!(editable(&m));
    let (got, again) = m.pass();
    assert_eq!(got, ["A1"], "its rights asked, nothing else");
    assert_eq!(again, first);
    assert!(editable(&m));
    m.server.data.lock().unwrap().editors.clear();
    assert_eq!(m.pass().1, first);
    assert!(!editable(&m), "the right taken away");
}
