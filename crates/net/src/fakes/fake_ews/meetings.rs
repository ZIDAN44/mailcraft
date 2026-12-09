//! A series' occurrences named by their series and number (`OccurrenceItemId`), read and
//! deleted as Exchange does; and a meeting answered with a response object (`AcceptItem`,
//! `TentativelyAcceptItem`, `DeclineItem`) made by `CreateItem`.

use super::*;

/// An occurrence's id here: its series' and its number.
fn occurrence_id(master: &str, n: usize) -> String {
    format!("{master}#{n}")
}

/// The series and number an occurrence's id names (`None`: not an occurrence's).
fn of_occurrence(id: &str) -> Option<(&str, usize)> {
    let (master, n) = id.rsplit_once('#')?;
    Some((master, n.parse().ok()?))
}

/// The series and number an `OccurrenceItemId` names.
pub(super) fn named(el: &El) -> Option<(String, usize)> {
    Some((el.attr("RecurringMasterId")?.to_string(), el.attr("InstanceIndex")?.parse().ok()?))
}

impl Data {
    /// When the occurrence `n` (from 1, those deleted counted) of the series `master` starts, by
    /// its rule: a daily or a weekly one (its days, every so many weeks) only. `None`: no such
    /// occurrence, or a rule this server doesn't follow.
    fn occurrence_start(&self, master: &str, n: usize) -> Option<i64> {
        let el = &self.pim.iter().find(|p| p.id == master)?.el;
        let start = mailcraft_jmap::utc_date(el.text_of("Start")?.trim())?;
        let rule = el.child("Recurrence")?;
        let count = rule.child("NumberedRecurrence").and_then(|r| r.text_of("NumberOfOccurrences")?.trim().parse::<usize>().ok());
        if n == 0 || count.is_some_and(|c| n > c) {
            return None;
        }
        const DAY: i64 = 86_400;
        if let Some(d) = rule.child("DailyRecurrence") {
            let every = d.text_of("Interval").and_then(|i| i.trim().parse::<i64>().ok()).unwrap_or(1).max(1);
            return Some(start + (n as i64 - 1) * every * DAY);
        }
        let w = rule.child("WeeklyRecurrence")?;
        let every = w.text_of("Interval").and_then(|i| i.trim().parse::<i64>().ok()).unwrap_or(1).max(1);
        const NAMES: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
        let days: Vec<i64> =
            w.text_of("DaysOfWeek")?.split_whitespace().filter_map(|d| NAMES.iter().position(|x| *x == d)).map(|d| d as i64).collect();
        // Day by day from the series' start: 1 January 1970 was a Thursday (4).
        let first_week = (start.div_euclid(DAY) + 4).div_euclid(7);
        let mut seen = 0;
        for k in 0..(n as i64 * 7 * every + 7) {
            let t = start + k * DAY;
            let day = (t.div_euclid(DAY) + 4).rem_euclid(7);
            let week = (t.div_euclid(DAY) + 4).div_euclid(7);
            if days.contains(&day) && (week - first_week) % every == 0 {
                seen += 1;
                if seen == n {
                    return Some(t);
                }
            }
        }
        None
    }

    /// Whether the series `master` has its occurrence starting `at` deleted.
    fn deleted_at(&self, master: &str, at: i64) -> bool {
        self.pim
            .iter()
            .find(|p| p.id == master)
            .and_then(|p| p.el.child("DeletedOccurrences"))
            .is_some_and(|d| d.children("DeletedOccurrence").any(|o| o.text_of("Start").and_then(|s| mailcraft_jmap::utc_date(s.trim())) == Some(at)))
    }

    /// `GetItem` of the occurrence `n` of `master`: the series' details at that occurrence's
    /// time, an `Occurrence` with an id of its own.
    pub(super) fn get_occurrence(&self, master: &str, n: usize) -> String {
        let (Some(at), Some(series)) = (self.occurrence_start(master, n), self.pim.iter().find(|p| p.id == master)) else {
            return err("ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange");
        };
        if self.deleted_at(master, at) {
            return err("ErrorCalendarOccurrenceIsDeletedFromRecurrence");
        }
        let mut el = series.el.clone();
        let start = el.text_of("Start").and_then(|s| mailcraft_jmap::utc_date(s.trim())).unwrap_or(at);
        let end = el.text_of("End").and_then(|s| mailcraft_jmap::utc_date(s.trim())).unwrap_or(start);
        el.kids.retain(|k| {
            !matches!(k.name.as_str(), "Start" | "End" | "Recurrence" | "CalendarItemType" | "DeletedOccurrences" | "ModifiedOccurrences")
        });
        let field = |name: &str, text: String| El { name: name.into(), text, ..Default::default() };
        el.kids.extend([
            field("Start", mailcraft_model::dates::utc_stamp(at)),
            field("End", mailcraft_model::dates::utc_stamp(at + (end - start))),
            field("CalendarItemType", "Occurrence".into()),
        ]);
        let id = occurrence_id(master, n);
        el.kids.insert(0, El { name: "ItemId".into(), attrs: vec![("Id".into(), id), ("ChangeKey".into(), "ck".into())], ..Default::default() });
        ok(format!("<m:Items>{}</m:Items>", xml(&el)))
    }

    /// `DeleteItem` of the occurrence `n` of `master`: it's among the series' deleted ones after.
    pub(super) fn delete_occurrence(&mut self, master: &str, n: usize) -> String {
        let Some(at) = self.occurrence_start(master, n) else { return err("ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange") };
        if self.deleted_at(master, at) {
            return err("ErrorCalendarOccurrenceIsDeletedFromRecurrence");
        }
        let Some(series) = self.pim.iter_mut().find(|p| p.id == master) else { return err("ErrorItemNotFound") };
        let one = parse(&format!("<t:DeletedOccurrence><t:Start>{}</t:Start></t:DeletedOccurrence>", mailcraft_model::dates::utc_stamp(at)));
        match series.el.kids.iter_mut().find(|k| k.name == "DeletedOccurrences") {
            Some(list) => list.kids.extend(one.kids),
            None => series.el.kids.push(El { name: "DeletedOccurrences".into(), kids: one.kids, ..Default::default() }),
        }
        self.occurrences_deleted.push((master.to_string(), n));
        ok(String::new())
    }

    /// `DeleteItem` of an id that is an occurrence's ([`Data::get_occurrence`]): `None` when it
    /// isn't one.
    pub(super) fn delete_occurrence_by_id(&mut self, id: &str) -> Option<String> {
        let (master, n) = of_occurrence(id)?;
        Some(self.delete_occurrence(master, n))
    }

    /// A response object (`AcceptItem`, `TentativelyAcceptItem`, `DeclineItem`) to the meeting
    /// its `ReferenceItemId` names, sent as `disposition` says: the answer is the item's
    /// `MyResponseType`; a series or meeting declined goes from the calendar, an occurrence
    /// declined is deleted from its series, as Exchange does.
    pub(super) fn respond(&mut self, m: &El, disposition: &str) -> String {
        let Some(id) = m.child("ReferenceItemId").and_then(|r| r.attr("Id")).map(str::to_string) else {
            return err("ErrorInvalidIdEmpty");
        };
        self.responses.push((m.name.clone(), id.clone(), disposition.to_string()));
        let answer = match m.name.as_str() {
            "AcceptItem" => "Accept",
            "TentativelyAcceptItem" => "Tentative",
            _ => "Decline",
        };
        if let Some((master, n)) = of_occurrence(&id) {
            return if answer == "Decline" { self.delete_occurrence(master, n) } else { ok(String::new()) };
        }
        let Some(n) = self.pim.iter().position(|p| p.id == id) else { return err("ErrorItemNotFound") };
        if answer == "Decline" {
            self.pim.remove(n);
            return ok(String::new());
        }
        if let Some(item) = self.pim.get_mut(n) {
            item.el.kids.retain(|k| k.name != "MyResponseType");
            item.el.kids.push(El { name: "MyResponseType".into(), text: answer.into(), ..Default::default() });
        }
        ok(String::new())
    }
}
