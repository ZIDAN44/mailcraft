//! The fake's calendars and contacts: the account's own, and others' calendars shared with it.

use super::*;

impl Data {
    /// `/me/calendars…`, `/me/events…` and `/me/contacts…`: calendars and their events,
    /// events changed or deleted (this mailbox's own only, as Graph's `/me/events`), a series'
    /// occurrences, reminders answered, contacts; To Do's lists and tasks, two a page.
    pub(super) fn on_pim(&mut self, method: &str, parts: &[&str], input: &Value, (path, query, base): (&str, &str, &str)) -> Answer {
        if self.tasks_forbidden && matches!(parts, ["me", "todo", ..]) {
            return forbidden();
        }
        if matches!(parts, ["me", "todo", ..])
            && (self.headers.iter().any(|(name, value)| name.eq_ignore_ascii_case("Prefer") && !value.is_empty()) || query.contains("$select="))
        {
            return error(400, "InvalidRequest", "To Do requests don't take Outlook mail preferences or this select");
        }
        match (method, parts) {
            // Not an id of Graph's at all: one starting `MALFORMED`.
            ("DELETE", ["me", "events" | "contacts", id]) if id.starts_with("MALFORMED") => error(400, "ErrorInvalidIdMalformed", "Id is malformed."),
            ("GET", ["me", "calendars"]) => {
                if self.calendars_forbidden {
                    return error(503, "ServiceUnavailable", "calendar discovery failed");
                }
                let hex = |id: &str| self.colors.iter().find(|(c, _)| c == id).map_or("", |(_, h)| h.as_str());
                let list: Vec<Value> =
                    self.calendars.iter().map(|(id, name)| json!({"id": id, "name": name, "canEdit": true, "hexColor": hex(id)})).collect();
                ok(json!({ "value": list }))
            }
            ("GET", ["me", "calendars", cal, "events"]) => {
                let list: Vec<Value> = self.events.iter().filter(|e| e["calendar"] == *cal).cloned().collect();
                ok(json!({ "value": list }))
            }
            ("POST", ["me", "calendars", cal, "events"]) => self.new_event(input, cal),
            // A series' occurrence: changed on its own, it's one of the series' changed ones.
            ("PATCH", ["me", "events", id]) if self.instances.iter().any(|(_, l)| l.iter().any(|o| o["id"] == *id)) => {
                let Some(o) = self.instances.iter_mut().flat_map(|(_, l)| l.iter_mut()).find(|o| o["id"] == *id) else { return not_found() };
                if input.get("recurrence").is_some() {
                    return error(400, "ErrorInvalidPropertyRequest", "an occurrence has no recurrence of its own");
                }
                merge(o, input);
                o["type"] = json!("exception");
                o["changeKey"] = json!("ck-occurrence");
                ok(o.clone())
            }
            // `/me/events` reaches only this mailbox's own events, as Graph's does.
            ("PATCH", ["me", "events", id]) => {
                match self.events.iter_mut().find(|e| e["id"] == *id && !e["calendar"].as_str().unwrap_or("").starts_with("user:")) {
                    Some(e) => {
                        merge(e, input);
                        e["changeKey"] = json!("ck2");
                        ok(e.clone())
                    }
                    None => not_found(),
                }
            }
            // A series' occurrence: taken out of it, and named among those it has lost.
            ("DELETE", ["me", "events", id]) if self.delete_instance(id) => (204, Vec::new(), "text/plain"),
            ("DELETE", ["me", "events", id]) => {
                self.events.retain(|e| e["id"] != *id || e["calendar"].as_str().unwrap_or("").starts_with("user:"));
                (204, Vec::new(), "text/plain")
            }
            // One event by its id: a series' master names the occurrences it has lost, and those
            // changed on their own, then alone.
            ("GET", ["me", "events", id]) => {
                let Some(mut e) = self.events.iter().find(|e| e["id"] == *id && !e["calendar"].as_str().unwrap_or("").starts_with("user:")).cloned()
                else {
                    // One occurrence of a series, by its own id.
                    let one = self.instances.iter().flat_map(|(_, l)| l).find(|o| o["id"] == *id).cloned();
                    return one.map_or_else(not_found, ok);
                };
                if e.get("recurrence").is_some_and(|r| !r.is_null()) {
                    let lost: Vec<&String> = self.cancelled.iter().filter(|(s, _)| s == id).map(|(_, o)| o).collect();
                    e["cancelledOccurrences"] = json!(lost);
                    let changed = self.instances.iter().filter(|(s, _)| s == id).flat_map(|(_, l)| l).filter(|o| o["type"] == "exception");
                    e["exceptionOccurrences"] = json!(changed.cloned().collect::<Vec<_>>());
                }
                ok(e)
            }
            ("GET", ["me", "contacts"]) => ok(json!({ "value": self.contacts })),
            ("POST", ["me", "contacts"]) => {
                let id = self.id("CT");
                let mut c = input.clone();
                c["id"] = json!(id);
                c["changeKey"] = json!("ck1");
                self.contacts.push(c.clone());
                answer(201, &c)
            }
            ("DELETE", ["me", "contacts", id]) => {
                if !self.contacts.iter().any(|c| c["id"] == *id) {
                    return not_found();
                }
                self.contacts.retain(|c| c["id"] != *id);
                (204, Vec::new(), "text/plain")
            }
            ("GET", ["me", "events", id, "instances"]) if param(query, "startDateTime").is_some() && param(query, "endDateTime").is_some() => {
                // Those starting in the window asked for, as Graph lists them.
                let at = |k: &str| param(query, k).and_then(|v| mailcraft_jmap::utc_date(&crate::oauth::unpct(&v)));
                let (from, to) = (at("startDateTime"), at("endDateTime"));
                let start = |o: &Value| o["start"]["dateTime"].as_str().and_then(mailcraft_jmap::utc_date);
                let within = |o: &Value| from.is_none_or(|f| start(o) >= Some(f)) && to.is_none_or(|t| start(o) < Some(t));
                let list =
                    self.instances.iter().find(|(series, _)| series == id).map(|(_, l)| l.iter().filter(|o| within(o)).cloned().collect::<Vec<_>>());
                list.map_or_else(not_found, |l| ok(json!({ "value": l })))
            }
            ("POST", ["me", "events", id, action @ ("accept" | "tentativelyAccept" | "decline")]) => self.answer_meeting(action, id, input),
            ("POST", ["me", "events", id, action @ ("dismissReminder" | "snoozeReminder")]) => {
                let known = self.events.iter().any(|e| e["id"] == *id) || self.instances.iter().flat_map(|(_, l)| l).any(|o| o["id"] == *id);
                if !known {
                    return not_found();
                }
                self.reminders.push(((*action).to_string(), (*id).to_string(), input.clone()));
                (202, Vec::new(), "text/plain")
            }
            ("GET", ["me", "todo", "lists"]) => {
                let known = |id: &str| self.well_known_lists.iter().find(|(l, _)| l == id).map_or("none", |(_, k)| k.as_str());
                let lists =
                    self.task_lists.iter().map(|(id, name)| json!({"id": id, "displayName": name, "isOwner": true, "wellknownListName": known(id)}));
                self.page(lists.collect(), path, query, base)
            }
            ("POST", ["me", "todo", "lists"]) => {
                let id = self.id("TL");
                let name = input.get("displayName").and_then(Value::as_str).unwrap_or("").to_string();
                self.task_lists.push((id.clone(), name.clone()));
                answer(201, &json!({"id": id, "displayName": name}))
            }
            ("GET", ["me", "todo", "lists", list, "tasks"]) => {
                self.page(self.tasks.iter().filter(|t| t["list"] == *list).cloned().collect(), path, query, base)
            }
            ("GET", ["me", "todo", "lists", list, "tasks", id]) => {
                self.tasks.iter().find(|t| t["list"] == *list && t["id"] == *id).map_or_else(not_found, |t| ok(t.clone()))
            }
            ("POST", ["me", "todo", "lists", list, "tasks"]) => {
                if !self.task_lists.iter().any(|(id, _)| id == list) {
                    return not_found();
                }
                let id = self.id("TD");
                let mut task = todo::made(input);
                task["id"] = json!(id);
                task["list"] = json!(list);
                task["@odata.etag"] = json!("t1");
                task["lastModifiedDateTime"] = json!("2026-10-20T12:00:00Z");
                self.tasks.push(task.clone());
                answer(201, &task)
            }
            ("PATCH", ["me", "todo", "lists", _, "tasks", _]) if self.todo_repeats_down && input["recurrence"].is_object() => {
                error(500, "generalException", "not now")
            }
            ("PATCH", ["me", "todo", "lists", list, "tasks", id]) => {
                let Some(task) = self.tasks.iter_mut().find(|t| t["list"] == *list && t["id"] == *id) else {
                    return not_found();
                };
                let second = todo::changed(task, input);
                task["@odata.etag"] = json!("t2");
                task["lastModifiedDateTime"] = json!("2026-10-20T13:00:00Z");
                let now = task.clone();
                if let Some(mut second) = second {
                    second["id"] = json!(self.id("TD"));
                    self.tasks.push(second);
                }
                ok(now)
            }
            ("DELETE", ["me", "todo", "lists", list, "tasks", id]) => {
                let before = self.tasks.len();
                self.tasks.retain(|t| t["list"] != *list || t["id"] != *id);
                if before == self.tasks.len() { not_found() } else { (204, Vec::new(), "text/plain") }
            }
            _ => not_found(),
        }
    }

    /// `/users/{address}/…`: someone else's calendar, read when shared, changed when they allow
    /// it.
    pub(super) fn on_others(&mut self, method: &str, who: &str, parts: &[&str], input: &Value) -> Answer {
        let who = who.replace("%40", "@").to_ascii_lowercase();
        let Some(edit) = self.others.iter().find(|(e, _)| *e == who).map(|(_, e)| *e) else {
            return error(404, "ErrorItemNotFound", "");
        };
        let cal = format!("user:{who}");
        match (method, parts.get(2..).unwrap_or_default()) {
            ("GET", ["calendar"]) => ok(json!({"id": cal, "canEdit": edit})),
            ("GET", ["calendar", "events"]) => {
                ok(json!({"value": self.events.iter().filter(|e| e["calendar"] == cal.as_str()).cloned().collect::<Vec<_>>()}))
            }
            (_, _) if !edit => error(403, "ErrorAccessDenied", "Access is denied."),
            ("POST", ["calendar", "events"]) => self.new_event(input, &cal),
            ("PATCH", ["events", id]) => match self.events.iter_mut().find(|e| e["id"] == *id && e["calendar"] == cal.as_str()) {
                Some(e) => {
                    merge(e, input);
                    ok(e.clone())
                }
                None => not_found(),
            },
            ("DELETE", ["events", id]) => {
                self.events.retain(|e| !(e["id"] == *id && e["calendar"] == cal.as_str()));
                (204, Vec::new(), "text/plain")
            }
            _ => not_found(),
        }
    }

    /// `getSchedule` (issue #140): each person's times taken over the window asked, in UTC, or
    /// why there are none. Refused whole past 62 days or with no one asked, as Graph does.
    pub(super) fn schedule(&mut self, input: &Value) -> Answer {
        self.schedule_asks.push(input.clone());
        let at = |k: &str| input.get(k).and_then(|t| t.get("dateTime")).and_then(Value::as_str).unwrap_or("").to_string();
        let (start, end) = (at("startTime"), at("endTime"));
        let utc = ["startTime", "endTime"].iter().all(|k| input[*k]["timeZone"] == "UTC");
        let people: Vec<String> =
            input["schedules"].as_array().map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
        let span = mailcraft_jmap::utc_date(&end).zip(mailcraft_jmap::utc_date(&start)).map(|(e, s)| e - s);
        if !utc || people.is_empty() || span.is_none_or(|s| s <= 0 || s > 62 * 86_400) {
            return error(400, "ErrorInvalidParameter", "the fake refuses the window or the schedules");
        }
        let list: Vec<Value> = people
            .iter()
            .map(|who| {
                let is = |a: &str| a.eq_ignore_ascii_case(who);
                let known = self.schedules.iter().any(|(a, _)| is(a)) || self.others.iter().any(|(a, _)| is(a)) || self.directory.iter().any(|(_, a)| is(a));
                if !known {
                    return json!({"scheduleId": who, "error": {"message": "The recipient wasn't found.", "responseCode": "ErrorMailRecipientNotFound"}});
                }
                let items: Vec<Value> = self
                    .schedules
                    .iter()
                    .filter(|(a, it)| is(a) && it["start"]["dateTime"].as_str().unwrap_or("") < end.as_str() && it["end"]["dateTime"].as_str().unwrap_or("") > start.as_str())
                    .map(|(_, it)| it.clone())
                    .collect();
                let mut v = json!({"scheduleId": who, "availabilityView": "", "scheduleItems": items});
                // When they work, as Graph writes it (issue #185).
                if let Some((_, hours)) = self.working_hours.iter().find(|(a, _)| is(a)) {
                    v["workingHours"] = hours.clone();
                }
                v
            })
            .collect();
        ok(json!({ "value": list }))
    }

    /// The user's answer to the meeting `id` (a series, one event, or one occurrence), as Graph
    /// takes it: kept as its `responseStatus`, and one declined goes from the calendar. A meeting
    /// that's the user's own (organized by them) takes none: Graph refuses it, and the client
    /// never asks.
    fn answer_meeting(&mut self, action: &str, id: &str, input: &Value) -> Answer {
        let response = match action {
            "accept" => "accepted",
            "tentativelyAccept" => "tentativelyAccepted",
            _ => "declined",
        };
        let own = |e: &Value| e["calendar"].as_str().is_none_or(|c| !c.starts_with("user:"));
        let events = self.events.iter_mut().filter(|e| own(e));
        let Some(e) = events.chain(self.instances.iter_mut().flat_map(|(_, l)| l.iter_mut())).find(|e| e["id"] == id) else {
            return not_found();
        };
        if e["isOrganizer"] == true || e["responseStatus"]["response"] == "organizer" {
            return self.refuse(format!("{action} of the user's own meeting {id}"));
        }
        e["responseStatus"] = json!({"response": response});
        self.answered.push((action.to_string(), id.to_string(), input.clone()));
        if action == "decline" && !self.delete_instance(id) {
            self.events.retain(|e| e["id"] != id);
        }
        (202, Vec::new(), "text/plain")
    }

    /// Delete the occurrence `id` from its series, if it's one: it's named among those the series
    /// has lost, by its day as the series started it.
    fn delete_instance(&mut self, id: &str) -> bool {
        for (series, list) in &mut self.instances {
            if let Some(n) = list.iter().position(|o| o["id"] == id) {
                let o = list.remove(n);
                let started = o["originalStart"].as_str().or_else(|| o["start"]["dateTime"].as_str()).unwrap_or_default();
                let lost = format!("OID.{series}.{}", started.get(..10).unwrap_or_default());
                self.cancelled.push((series.clone(), lost));
                return true;
            }
        }
        false
    }

    /// An event made in calendar `cal` from what was posted, given its id, iCalendar uid and
    /// first change key: 201 with it.
    fn new_event(&mut self, input: &Value, cal: &str) -> Answer {
        let id = self.id("EV");
        let mut e = input.clone();
        e["id"] = json!(id);
        e["iCalUId"] = json!(format!("ical-{id}"));
        e["changeKey"] = json!("ck1");
        e["calendar"] = json!(cal);
        self.events.push(e.clone());
        answer(201, &e)
    }
}

/// A PATCH's fields over what is stored, each replaced whole.
pub(super) fn merge(stored: &mut Value, patch: &Value) {
    for (k, v) in patch.as_object().cloned().unwrap_or_default() {
        stored[k.as_str()] = v;
    }
}
