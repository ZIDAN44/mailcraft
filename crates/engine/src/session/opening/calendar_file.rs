//! A calendar file (`.ics`) opened with MailCraft: its events into the calendar of the user's
//! choosing (issue #506), its to-dos into the tasks.

use std::collections::HashMap;

use mailcraft_model::ical::{CalEvent, ICalendar};
use mailcraft_model::pim::{LOCAL, StoredEvent, is_web_calendar};
use serde_json::json;

use super::*;
use crate::session::pim::invite::put_occurrence;
use crate::session::pim::{calendar_named, check_event};

/// An event a file holds that's in a calendar here already (the same uid).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlreadyThere {
    pub uid: String,
    pub account: String,
    /// The calendar's id.
    pub calendar: String,
}

/// Whether a file's events are ones to add: not an answer to an invitation, a time proposed back,
/// nor an invitation taken back, whose event is what's said of it (one guest, say): put in the
/// place of the meeting in the calendar, a server that schedules would tell its other guests
/// they're no longer asked.
pub fn brings_events(cal: &ICalendar) -> bool {
    !cal.method.as_deref().is_some_and(|m| matches!(m, "REPLY" | "COUNTER" | "DECLINECOUNTER" | "CANCEL" | "REFRESH"))
}

/// Each event's number in the file, for adding some of them alone (`file.open`'s `only`): in the
/// order they come, a series and its changed occurrences (one uid) under one.
pub fn event_numbers(cal: &ICalendar) -> Vec<usize> {
    let mut of: HashMap<&str, usize> = HashMap::new();
    let mut next = 0usize;
    let mut out = Vec::with_capacity(cal.events.len());
    for e in &cal.events {
        let uid = e.uid.trim();
        let n = match of.get(uid) {
            Some(n) if !uid.is_empty() => *n,
            _ => {
                let n = next;
                next = next.saturating_add(1);
                of.insert(uid, n);
                n
            }
        };
        out.push(n);
    }
    out
}

impl Session {
    /// The calendars an event can be put in: each one's account and id, in the accounts' order.
    pub fn calendars_to_add_to(&self) -> Vec<(String, String)> {
        self.accounts
            .iter()
            .filter_map(|a| self.pim.get(&a.config.id).map(|p| (a, p)))
            .flat_map(|(a, p)| p.calendars.iter().filter(|c| !c.read_only && !is_web_calendar(&c.id)).map(|c| (a.config.id.clone(), c.id.clone())))
            .collect()
    }

    /// Where the events of `cal` are already, in the calendars that can be changed.
    pub fn already_in_calendars(&self, cal: &ICalendar) -> Vec<AlreadyThere> {
        let uids: HashSet<&str> = cal.events.iter().map(|e| e.uid.as_str()).filter(|u| !u.trim().is_empty()).collect();
        let mut out: Vec<AlreadyThere> = Vec::new();
        for (account, calendar) in self.calendars_to_add_to() {
            let Some(p) = self.pim.get(&account) else { continue };
            let mut here: Vec<&str> =
                p.events.iter().filter(|e| e.calendar == calendar).map(|e| e.event.uid.as_str()).filter(|u| uids.contains(u)).collect();
            here.sort_unstable();
            here.dedup();
            out.extend(here.into_iter().map(|uid| AlreadyThere { uid: uid.to_string(), account: account.clone(), calendar: calendar.clone() }));
        }
        out
    }

    /// Add what a calendar file holds to `account` (`None`: the one on screen): its events to
    /// `calendar` (by id or name; `None`: the account's default, or the one each is in), its
    /// to-dos to the tasks. An event the account has already is changed to the file's, and moved
    /// to `calendar` from another of the account's where its server can. `only` some of its events
    /// ([`event_numbers`]).
    pub(crate) fn add_calendar_file(
        &mut self,
        account: Option<&str>,
        calendar: Option<&str>,
        only: Option<&HashSet<usize>>,
        cal: ICalendar,
    ) -> CmdResult {
        if !brings_events(&cal) {
            return Err(CmdError::Params("this file answers an invitation or takes one back: it has no event to add".into()));
        }
        let account = self.account_or_shown(account)?;
        let chosen = match calendar {
            None => None,
            Some(c) => {
                let found = calendar_named(self.pim_mut(&account), c)?.ok_or_else(|| CmdError::Params(format!("no calendar `{c}`")))?;
                if found.read_only || is_web_calendar(&found.id) {
                    return Err(CmdError::Params(format!("{} can't be changed", found.name)));
                }
                Some(found.id.clone())
            }
        };
        let (mut skipped, mut stayed, mut older, mut tasks) = (0usize, 0usize, 0usize, 0usize);
        // A series with occurrences changed on their own is several events with one uid: together
        // (each took the one before it out, and the last occurrence alone was left).
        let mut items: Vec<(String, Vec<CalEvent>)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        let numbers = event_numbers(&cal);
        for (mut e, n) in cal.events.into_iter().zip(numbers) {
            if only.is_some_and(|only| !only.contains(&n)) {
                continue;
            }
            if check_event(&e).is_err() {
                skipped = skipped.saturating_add(1);
                continue;
            }
            if e.uid.trim().is_empty() {
                e.uid = self.new_uid();
            }
            match at.get(&e.uid).and_then(|i| items.get_mut(*i)) {
                Some((_, parts)) => parts.push(e),
                None => {
                    at.insert(e.uid.clone(), items.len());
                    items.push((e.uid.clone(), vec![e]));
                }
            }
        }
        let first = items.iter().flat_map(|(_, parts)| parts).next().map(|e| e.start);
        let count = items.len();
        if !items.is_empty() {
            (stayed, older) = self.put_file_events(&account, chosen.as_deref(), items)?;
        }
        for t in cal.tasks {
            match self.open_task(Some(&account), t) {
                Ok(_) => tasks = tasks.saturating_add(1),
                Err(e @ CmdError::Disabled(_)) => return Err(e),
                Err(_) => skipped = skipped.saturating_add(1),
            }
        }
        // The calendar goes to the first one's day, to show it.
        if let Some(start) = first {
            self.cal_day = Some(start.saturating_add(i64::from(self.clock.offset)).div_euclid(86_400));
        }
        Ok(json!({
            "kind": "calendar", "added": count.saturating_sub(older), "tasks": tasks, "skipped": skipped, "stayed": stayed, "older": older, "start": first,
            "account": account, "calendar": chosen,
        }))
    }

    /// Put each item's events (by uid) in the account's calendar; how many stayed in another of
    /// its calendars, which couldn't be moved from; and how many were left as they are, as the
    /// calendar has a later version of them.
    fn put_file_events(&mut self, account: &str, chosen: Option<&str>, mut items: Vec<(String, Vec<CalEvent>)>) -> Result<(usize, usize), CmdError> {
        let p = self.pim_mut(account);
        let writable: Vec<String> = p.calendars.iter().filter(|c| !c.read_only && !is_web_calendar(&c.id)).map(|c| c.id.clone()).collect();
        let default = match p.default_calendar() {
            _ if chosen.is_some() => String::new(),
            Some(c) if c.read_only => return Err(CmdError::Params(format!("{} can't be changed", c.name))),
            Some(c) => c.id.clone(),
            None => return Err(CmdError::Disabled("no calendar to add to".into())),
        };
        // Where each is already in the account: in the one chosen, when it's in several.
        let uids: HashSet<&str> = items.iter().map(|(uid, _)| uid.as_str()).collect();
        let mut here: HashMap<String, String> = HashMap::new();
        for e in p.events.iter().filter(|e| uids.contains(e.event.uid.as_str()) && writable.contains(&e.calendar)) {
            let at = here.entry(e.event.uid.clone()).or_insert_with(|| e.calendar.clone());
            if chosen == Some(e.calendar.as_str()) {
                at.clone_from(&e.calendar);
            }
        }
        drop(uids);
        // An older version than the calendar's (an invitation saved before it was changed) changes
        // nothing: sent to the server, its guests would be told of the old time again. By `SEQUENCE`
        // alone, as a stored copy's stamp is when it was written there.
        let count = items.len();
        items.retain(|(uid, parts)| {
            let Some(calendar) = here.get(uid) else { return true };
            let stored = p.events.iter().filter(|e| e.event.uid == *uid && e.calendar == *calendar);
            !stored.into_iter().any(|e| parts.iter().any(|x| x.recurrence_id == e.event.recurrence_id && x.sequence < e.event.sequence))
        });
        let older = count.saturating_sub(items.len());
        here.retain(|uid, _| items.iter().any(|(u, _)| u == uid));
        let mut stayed = 0usize;
        if let Some(to) = chosen {
            let was = self.event_account.replace(account.to_string());
            for (uid, from) in here.iter_mut().filter(|(_, from)| from.as_str() != to) {
                match self.move_event_to(uid, to) {
                    Ok(_) => *from = to.to_string(),
                    // (A meeting off the server, or Exchange's: changed where it is.)
                    Err(_) => stayed = stayed.saturating_add(1),
                }
            }
            self.event_account = was;
        }
        let p = self.pim_mut(account);
        // What was there gives way, its item on the server kept: changed there, not made twice.
        // Each occurrence its own, as Exchange has them. A file with some occurrences alone ("this
        // one changed") changes those, and the series stays.
        let whole: HashSet<&str> =
            items.iter().filter(|(_, parts)| parts.iter().any(|e| e.recurrence_id.is_none())).map(|(uid, _)| uid.as_str()).collect();
        let mut kept: HashMap<(String, Option<i64>), (String, String)> = HashMap::new();
        p.events.retain(|e| {
            let goes = whole.contains(e.event.uid.as_str()) && here.get(&e.event.uid).is_some_and(|c| *c == e.calendar);
            if goes {
                kept.entry((e.event.uid.clone(), e.event.recurrence_id)).or_insert_with(|| (e.href.clone(), e.etag.clone()));
            }
            !goes
        });
        let whole: HashSet<String> = whole.into_iter().map(str::to_string).collect();
        let mut remote = false;
        for (uid, parts) in items {
            let calendar = here.get(&uid).cloned().unwrap_or_else(|| chosen.unwrap_or(&default).to_string());
            for event in parts {
                if !whole.contains(&uid) {
                    remote |= put_occurrence(p, &calendar, event);
                    continue;
                }
                let (href, etag) = kept.remove(&(uid.clone(), event.recurrence_id)).unwrap_or_default();
                let dirty = calendar != LOCAL;
                remote |= dirty;
                p.events.push(StoredEvent { calendar: calendar.clone(), href, etag, event, dirty });
            }
        }
        self.after_pim_change(account, remote);
        Ok((stayed, older))
    }
}
