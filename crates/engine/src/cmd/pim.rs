//! Commands: calendar, people and notes.

use super::*;

use crate::session::pim::{Edge, MAX_SECONDS};

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        // Calendar and People
        CommandSpec::new("view.module", "Mail, Calendar, People, Tasks or Notes", "Navigation", |s, v| {
            let module = match p::req_str(v, "name")? {
                "mail" => crate::Module::Mail,
                "calendar" => crate::Module::Calendar,
                "people" => crate::Module::People,
                "notes" => crate::Module::Notes,
                "tasks" => crate::Module::Tasks,
                other => return Err(CmdError::Params(format!("unknown module `{other}`"))),
            };
            set_module(s, module)
        })
        .params(r#"{"name": "mail"|"calendar"|"people"|"tasks"|"notes"}"#),
        // Outlook's keys for its modules: Ctrl+1 Mail, Ctrl+2 Calendar, Ctrl+3 People, Ctrl+5 Notes
        // (Ctrl+4, Tasks: `cmd/tasks.rs`).
        CommandSpec::new("view.mail", "Mail", "Navigation", |s, _| set_module(s, crate::Module::Mail)).key("Mod+1"),
        CommandSpec::new("view.calendar", "Calendar", "Navigation", |s, _| set_module(s, crate::Module::Calendar)).key("Mod+2"),
        CommandSpec::new("view.people", "People", "Navigation", |s, _| set_module(s, crate::Module::People)).key("Mod+3"),
        CommandSpec::new("view.notes", "Notes", "Navigation", |s, _| set_module(s, crate::Module::Notes)).key("Mod+5"),
        CommandSpec::new("calendar.view", "Day, week or month", "Calendar › View", |s, v| {
            s.cal_mode = match p::req_str(v, "mode")? {
                "day" => crate::CalMode::Day,
                "workWeek" | "workweek" => crate::CalMode::WorkWeek,
                "week" => crate::CalMode::Week,
                "month" => crate::CalMode::Month,
                "schedule" => crate::CalMode::Schedule,
                other => return Err(CmdError::Params(format!("unknown view `{other}`"))),
            };
            s.cal_goto(None, 0)
        })
        .params(r#"{"mode": "day"|"workWeek"|"week"|"month"|"schedule"}"#),
        CommandSpec::new("calendar.goto", "Go to a date", "Calendar › Go to", |s, v| s.cal_goto(p::str(v, "date"), p::i64(v, "step").unwrap_or(0)))
            .params(r#"{"date"?: "YYYY-MM-DD"|"today", "step"?: number (days, weeks or months, as on screen)}"#),
        CommandSpec::new("calendar.events", "Events", "Calendar", |s, v| {
            let (d0, d1) = s.cal_days();
            let from = p::str(v, "from").and_then(|x| parse_local(x, &s.clock)).map_or(s.local_midnight(d0), |(t, all_day)| if all_day { s.clock.utc(t) } else { t });
            let to = p::str(v, "to").and_then(|x| parse_local(x, &s.clock)).map_or(s.local_midnight(d1), |(t, all_day)| if all_day { s.clock.utc(t.saturating_add(86_400)) } else { t });
            let mut items = s.agenda(from, to);
            // What's shown: the work week's days alone, when it skips some (issue #185).
            if p::str(v, "from").is_none() && p::str(v, "to").is_none() {
                let days: Vec<(i64, i64)> = s.cal_day_list().into_iter().map(|d| (s.local_midnight(d), s.local_midnight(d + 1))).collect();
                items.retain(|i| days.iter().any(|(a, b)| i.start < *b && i.end.max(i.start + 1) > *a));
            }
            Ok(json!(items.iter().map(|i| json!({
                "uid": i.uid, "summary": i.summary, "location": i.location, "start": i.start, "end": i.end, "allDay": i.all_day,
                "occurrence": i.occurrence, "recurring": i.recurring, "account": i.account, "calendar": i.calendar,
                "needsReply": i.needs_reply, "status": i.status, "privacy": i.privacy, "showAs": i.show_as, "busyOnly": i.busy_only,
            })).collect::<Vec<_>>()))
        })
        .params(r#"{"from"?: date or date-time, "to"?: …} (default: what the calendar shows)"#),
        // Issue #186: the next (or previous) time everyone shown is free, as Outlook's AutoPick.
        CommandSpec::new("calendar.findFree", "Next free time", "Calendar › Home", |s, v| s.find_free_time(p::u64(v, "minutes"), p::bool(v, "back").unwrap_or(false)))
            .params(r#"{"minutes"?: number (15 to 1440; the last length otherwise), "back"?: bool (the one before)}"#),
        // Issue #277: a meeting's Scheduling Assistant, its guests' times and the next time all
        // of them are free.
        CommandSpec::new("event.scheduling", "Scheduling Assistant", "Calendar › Event", |s, v| {
            let account = account_param(s, v)?;
            let guests = guests_param(v)?;
            let day = p::str(v, "date")
                .and_then(|d| crate::session::pim::parse_local(d, &s.clock))
                .map(|(t, all_day)| if all_day { t.div_euclid(86_400) } else { s.clock.local_day(t) })
                .ok_or_else(|| CmdError::Params("`date` is required (YYYY-MM-DD)".into()))?;
            s.want_guest_times(&account, &guests, day);
            let times: Vec<Value> = guests.iter().map(|g| guest_json(s, &account, g)).collect();
            Ok(json!({"account": account, "guests": times}))
        })
        .params(r#"{"attendees": "a@x, Name <b@y>", "date": "YYYY-MM-DD", "account"?: string (whose server is asked)} (asks their servers; call again for what came)"#),
        CommandSpec::new("event.nextFree", "Next free time for everyone", "Calendar › Event", |s, v| {
            let account = account_param(s, v)?;
            let guests = guests_param(v)?;
            let from = p::str(v, "start")
                .and_then(|d| crate::session::pim::parse_local(d, &s.clock))
                .map(|(t, _)| t)
                .ok_or_else(|| CmdError::Params("`start` is required (YYYY-MM-DDTHH:MM)".into()))?;
            let minutes = p::u64(v, "minutes").filter(|m| (5..=1440).contains(m)).ok_or_else(|| CmdError::Params("`minutes` is 5 to 1440".into()))?;
            let length = i64::try_from(minutes).unwrap_or(30) * 60;
            match s.next_free_with(&account, &guests, from, length, p::str(v, "uid")) {
                Ok(Some(start)) => Ok(json!({"found": true, "start": start, "end": start + length})),
                Ok(None) => Ok(json!({"found": false})),
                Err(why) => Err(CmdError::Failed(why.into())),
            }
        })
        .params(r#"{"attendees": "a@x, Name <b@y>", "start": "YYYY-MM-DDTHH:MM" (from then on), "minutes": number, "account"?: string, "uid"?: string (the meeting being moved: its own time isn't taken)}"#),
        CommandSpec::new("calendar.freeLength", "Meeting length", "Calendar › Home", |s, v| {
            let m = p::u64(v, "minutes").filter(|m| (15..=1440).contains(m)).ok_or_else(|| CmdError::Params("`minutes` is 15 to 1440".into()))?;
            s.prefs.free_time_minutes = u16::try_from(m).unwrap_or(30);
            Ok(json!({"minutes": m}))
        }).setting("free_time_minutes")
        .params(r#"{"minutes": number (15 to 1440: how long a time free for everyone is looked for)}"#),
        // Issue #33: find events in every calendar shown, offline, as the mail search box reads.
        CommandSpec::new("calendar.search", "Search the calendar", "Calendar › Search", |s, v| {
            let when = match p::str(v, "when") {
                Some(w) => crate::EventWhen::from_code(w).ok_or_else(|| CmdError::Params(format!("`{w}` is not all, upcoming or past")))?,
                None => crate::EventWhen::All,
            };
            let limit = p::u64(v, "limit").map_or(200, |n| usize::try_from(n).unwrap_or(usize::MAX)).clamp(1, crate::EVENT_HITS_MAX);
            let hits = s.find_events(p::str(v, "query").unwrap_or_default(), when, p::str(v, "account"), p::str(v, "calendar"), limit)?;
            Ok(json!(hits.iter().map(|h| json!({
                "uid": h.uid, "account": h.account, "calendar": h.calendar, "summary": h.summary, "location": h.location,
                "start": h.start, "end": h.end, "allDay": h.all_day, "occurrence": h.occurrence, "recurring": h.recurring,
                "upcoming": h.upcoming, "categories": h.categories, "privacy": h.privacy, "showAs": h.show_as,
            })).collect::<Vec<_>>()))
        })
        .params(
            r#"{"query": words, "quoted phrases", location:, subject:, notes:, organizer:/from:, attendee:/to:, category:, is:private, is:recurring, after:/before: YYYY-MM-DD, "when"?: "all"|"upcoming"|"past", "account"?: string, "calendar"?: string (id or name; default: every calendar shown), "limit"?: number}"#,
        ),
        CommandSpec::new("event.create", "New event", "Calendar › New event", |s, v| {
            let mut e = event_from(s, v, mailcraft_model::ical::CalEvent::default())?;
            super::meetings::for_all(s, v, &mut e);
            let account = account_param(s, v)?;
            // With guests, the user organizes it.
            if !e.attendees.is_empty() && e.organizer.is_none() {
                let me = s.account(&account).map(|a| (a.config.name.clone(), a.config.email.clone())).unwrap_or_default();
                e.organizer = Some(mailcraft_model::ical::Attendee { email: me.1, name: me.0, partstat: "ACCEPTED".into(), rsvp: false, ..Default::default() });
            }
            let r = s.create_event(Some(&account), p::str(v, "calendar"), e.clone())?;
            if let Some(uid) = r.get("uid").and_then(Value::as_str) {
                e.uid = uid.to_string();
                let route = s.meeting_route(&account, uid);
                s.tell_guests(&account, &e, "REQUEST", route, "")?;
            }
            Ok(r)
        })
        .params(r#"{"summary": string, "start": "YYYY-MM-DD[THH:MM]", "end"?: …, "allDay"?: bool, "location"?: string, "description"?: string, "repeat"?: "daily"|"weekly"|"monthly"|"yearly"|RRULE, "attendees"?: "a@x, Name <b@y>" (invited by mail), "categories"?: [string] | "Work, Clients" (colour it as those categories), "reminder"?: minutes before | "none", "reminders"?: [minutes before, …] (each, at most ten; [] none: in place of "reminder"), "privacy"?: "public"|"private"|"confidential" (show time only), "showAs"?: "free"|"workingElsewhere"|"tentative"|"busy"|"oof", "onlineMeeting"?: a saved room's name | true (the first room) | false (take it out) | {"url": string, "name"?, "code"?, "details"?, "labels"?: {"heading"?, "join"?, "code"?}}, "account"?: string, "calendar"?: string (id or name)}"#)
        .asks_when(mails_guests),
        CommandSpec::new("reminders.list", "Reminders", "File › Reminders", |s, _| {
            let now = s.clock.now;
            Ok(json!(s
                .due_reminders(now)
                .iter()
                .map(|r| json!({
                    "key": r.key, "uid": r.uid, "account": r.account, "summary": r.summary, "location": r.location,
                    "start": r.start, "end": r.end, "allDay": r.all_day, "occurrence": r.occurrence, "due": r.due,
                }))
                .collect::<Vec<_>>()))
        })
        .params("(the reminders due now)"),
        CommandSpec::new("reminders.dismiss", "Dismiss", "Reminders", |s, v| {
            let now = s.clock.now;
            let key = p::str(v, "key");
            if let Some(k) = key
                && !s.due_reminders(now).iter().any(|r| r.key == k)
            {
                return Err(CmdError::Params(format!("no reminder `{k}` is due")));
            }
            let n = s.dismiss_reminders(key, now);
            Ok(json!({ "dismissed": n }))
        })
        .params(r#"{"key"?: string (one reminder; none: every one due)}"#),
        CommandSpec::new("reminders.snooze", "Snooze", "Reminders", |s, v| {
            let now = s.clock.now;
            let key = p::req_str(v, "key")?.to_string();
            let Some(r) = s.due_reminders(now).into_iter().find(|r| r.key == key) else {
                return Err(CmdError::Params(format!("no reminder `{key}` is due")));
            };
            // Minutes from now, or `"beforeStart": n` (n minutes before it starts, as Outlook's
            // "0 minutes before start").
            let until = match (p::i64(v, "minutes"), p::i64(v, "beforeStart")) {
                (Some(m), _) if (1..=mailcraft_model::ical::REMINDER_MAX_MINUTES).contains(&m) => now + m * 60,
                (None, Some(b)) if (0..=mailcraft_model::ical::REMINDER_MAX_MINUTES).contains(&b) && r.start - b * 60 > now => r.start - b * 60,
                (None, Some(_)) => return Err(CmdError::Params("that time has passed".into())),
                _ => return Err(CmdError::Params("`minutes` from 1 to four weeks, or `beforeStart`".into())),
            };
            s.snooze_reminder(&key, until);
            Ok(json!({ "key": key, "until": until }))
        })
        .params(r#"{"key": string, "minutes"?: 1…40320 | "beforeStart"?: minutes before the event starts}"#),
        CommandSpec::new("event.update", "Edit event", "Calendar › Event", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            // To another calendar of its account first (issue #279): the whole item, a series too.
            if let Some(c) = p::str(v, "calendar").map(str::trim).filter(|c| !c.is_empty()) {
                s.move_event_to(&uid, c)?;
            }
            // One occurrence of a series on its own (issue #241).
            if let Some(at) = p::i64(v, "occurrence").filter(|_| repeats(s, &uid)) {
                let current = s.occurrence_event(&uid, at).ok_or_else(|| CmdError::Params(format!("no occurrence of `{uid}` at {at}")))?;
                let before = current.sequence;
                let e = event_from(s, v, current)?;
                let r = s.update_occurrence(&uid, at, |x| *x = e)?;
                tell_of_occurrence(s, &uid, at, before)?;
                return Ok(r);
            }
            let current = s.find_event(&uid).map(|(_, e)| e.event.clone()).ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?;
            let before = current.sequence;
            let e = event_from(s, v, current)?;
            let r = s.update_event(&uid, |x| *x = e)?;
            tell_of_change(s, &uid, before)?;
            Ok(r)
        })
        .params(r#"{"uid": string, "occurrence"?: unix seconds (that occurrence of a series alone, by when the series starts it), "calendar"?: string (another calendar of its account, by id or name: the event moves there, a series whole), … the fields of event.create to change}"#)
        .asks_when(mails_guests),
        // Dragged to another time or day in the calendar (issue #192).
        CommandSpec::new("event.move", "Move event", "Calendar › Event", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            let by = p::i64(v, "by").ok_or_else(|| CmdError::Params("`by` is how many seconds later (or earlier, below 0) it goes".into()))?;
            let occurrence = p::i64(v, "occurrence").filter(|_| repeats(s, &uid));
            // Its start or end alone, its edge dragged (issue #318).
            // Anything else named is refused, not taken for the whole event.
            let edge = match v.get("edge").filter(|e| !e.is_null()) {
                Some(name) => Some(name.as_str().and_then(Edge::named).ok_or_else(|| CmdError::Params("`edge` is \"start\" or \"end\"".into()))?),
                None => None,
            };
            if let Some(at) = occurrence {
                let before = s.occurrence_event(&uid, at).map(|e| e.sequence).ok_or_else(|| CmdError::Params(format!("no occurrence of `{uid}` at {at}")))?;
                let r = s.move_event(&uid, by, occurrence, edge)?;
                tell_of_occurrence(s, &uid, at, before)?;
                return Ok(r);
            }
            let before = s.find_event(&uid).map(|(_, e)| e.event.sequence).ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?;
            let r = s.move_event(&uid, by, None, edge)?;
            tell_of_change(s, &uid, before)?;
            Ok(r)
        })
        .params(r#"{"uid": string, "by": seconds later (below 0: earlier; an all-day event by whole days), "occurrence"?: unix seconds (that occurrence of a series alone; a series moves only so), "edge"?: "start"|"end" (that end alone moves: the event made longer or shorter)} (not a meeting someone else organized)"#)
        .asks_when(mails_guests),
        CommandSpec::new("event.delete", "Delete event", "Calendar › Event", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            let before = s.find_event(&uid).map(|(a, e)| (a.to_string(), e.event.clone(), e.href.clone()));
            // Decided before it's gone: a server that schedules hears of it first.
            let route = before.as_ref().map(|(a, _, _)| s.meeting_route(a, &uid));
            let occurrence = p::i64(v, "occurrence");
            let r = s.delete_event(&uid, occurrence)?;
            // The guests told unless asked not to (issue #235: as Outlook, the window asks first),
            // with the user's own words when they wrote some.
            let notify = p::bool(v, "notify") != Some(false);
            if let Some((account, mut e, href)) = before
                && let Some(route) = route
                && notify
                && organized_by_me(s, &e)
            {
                e.description = p::str(v, "message").map(|m| m.chars().take(10_000).collect()).unwrap_or_default();
                // One occurrence off: the guests are told of that one.
                if let Some(at) = occurrence.filter(|_| e.rrule.is_some()) {
                    let len = e.end.saturating_sub(e.start);
                    e.recurrence_id = Some(at);
                    e.rrule = None;
                    e.start = at;
                    e.end = at.saturating_add(len);
                }
                e.sequence = e.sequence.saturating_add(1);
                // The whole meeting waits for its item to be deleted; one occurrence, for the
                // series to be stored without it.
                let href = if e.recurrence_id.is_some() { String::new() } else { href };
                // Graph's copy can't leave one occurrence out (the series is stored without
                // exceptions), so Graph tells nobody of it: MailCraft does.
                let route = if route == crate::Route::Server && e.recurrence_id.is_some() { crate::Route::Now } else { route };
                s.tell_guests(&account, &e, "CANCEL", route, &href)?;
            }
            Ok(r)
        })
        .params(r#"{"uid": string, "occurrence"?: unix seconds (only that occurrence), "notify"?: bool (the guests of one's own meeting told: default true; Exchange, through Graph, tells them itself), "message"?: string (said in the cancellation)}"#)
        .asks_when(deleting_tells),
        CommandSpec::new("invite.respond", "Answer the invitation", "Reading pane › Invitation", |s, v| s.respond_to_invite(p::req_str(v, "answer")?))
            .params(r#"{"answer": "accepted"|"tentative"|"declined"}"#)
            .when(has_reading)
            .asks(),
        CommandSpec::new("invite.apply", "Update the calendar", "Reading pane › Invitation", |s, _| s.apply_invite())
            .params("(an answer from a guest, or a cancellation)")
            .when(has_reading),
        // A new time proposed for a meeting (issue #238): by a guest, taken or turned down by its
        // organizer.
        CommandSpec::new("invite.propose", "Propose new time", "Reading pane › Invitation", |s, v| {
            let uid = match p::str(v, "uid") {
                Some(u) => u.to_string(),
                None => s.invite().map(|i| i.event.uid).ok_or_else(|| CmdError::Disabled("open the invitation first".into()))?,
            };
            let current = s.newest_meeting(&uid).map(|(_, e, _)| e).ok_or_else(|| CmdError::Params(format!("no meeting `{uid}`")))?;
            if v.get("start").is_none() {
                return Err(CmdError::Params("`start` is required".into()));
            }
            let proposal = event_from(s, v, current)?;
            s.propose_time(&uid, &proposal, p::str(v, "answer"))
        })
        .params(r#"{"start": string|number, "end"?: string|number (else as long as the meeting), "uid"?: string (a meeting in the calendar; else the open invitation's), "answer"?: "tentative"|"declined"}"#)
        .asks(),
        // A meeting the user is invited to, forwarded to someone else (issue #234).
        CommandSpec::new("invite.forward", "Forward meeting", "Reading pane › Invitation", |s, v| {
            let uid = match p::str(v, "uid") {
                Some(u) => u.to_string(),
                None => s.invite().map(|i| i.event.uid).ok_or_else(|| CmdError::Disabled("open the invitation first".into()))?,
            };
            s.forward_meeting(&uid, p::req_str(v, "to")?, v.get("occurrence").and_then(serde_json::Value::as_i64))
        })
        .params(r#"{"to": string (addresses, as a recipient box has them), "uid"?: string (a meeting in the calendar; else the open invitation's), "occurrence"?: number (when a series' occurrence starts, as the series has it: that one alone)}"#)
        .asks(),
        // Someone else goes in the user's place (issue #254).
        CommandSpec::new("invite.delegate", "Delegate meeting", "Reading pane › Invitation", |s, v| {
            let uid = match p::str(v, "uid") {
                Some(u) => u.to_string(),
                None => s.invite().map(|i| i.event.uid).ok_or_else(|| CmdError::Disabled("open the invitation first".into()))?,
            };
            s.delegate_meeting(&uid, p::req_str(v, "to")?, v.get("occurrence").and_then(serde_json::Value::as_i64))
        })
        .params(r#"{"to": string (one address, as a recipient box has it), "uid"?: string (a meeting in the calendar; else the open invitation's), "occurrence"?: number (when a series' occurrence starts, as the series has it: that one alone)}"#)
        .asks(),
        // Invitations already in the Inbox when the account came (issue #237).
        CommandSpec::new("invite.findWaiting", "Invitations in the Inbox", "Calendar › Home", |s, v| {
            let account = account_param(s, v)?;
            let (found, reading) = s.waiting_invitations(&account, &mut Default::default());
            let found: Vec<Value> = found
                .iter()
                .map(|w| json!({"key": w.key.to_id(), "uid": w.uid, "summary": w.summary, "start": w.start, "end": w.end, "organizer": w.organizer}))
                .collect();
            Ok(json!({"found": found, "reading": reading}))
        })
        .params(r#"{"account"?: string} (the meetings waiting for an answer in its Inbox and not in the calendar; "reading": messages still to be read for them)"#)
        .when(has_account),
        CommandSpec::new("invite.placeWaiting", "Put in the calendar", "Calendar › Home › Invitations in the Inbox", |s, v| {
            let keys: Vec<mailcraft_model::MessageKey> =
                v.get("keys").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter_map(mailcraft_model::MessageKey::from_id).collect()).unwrap_or_default();
            if keys.is_empty() {
                return Err(CmdError::Params("`keys`: the invitations' messages".into()));
            }
            Ok(json!({"placed": s.place_waiting_invitations(&keys)}))
        })
        .params(r#"{"keys": [string] (the messages' keys, as invite.findWaiting gives them): their meetings into the calendar, unanswered}"#),
        CommandSpec::new("invite.acceptProposal", "Accept proposal", "Reading pane › Invitation", |s, _| s.accept_proposal())
            .params("(a guest's proposal of a new time, in the open message: the meeting moves, and every guest is told)")
            .when(has_reading)
            .asks(),
        CommandSpec::new("invite.declineProposal", "Decline proposal", "Reading pane › Invitation", |s, _| s.decline_proposal())
            .params("(a guest's proposal of a new time, in the open message: they're told)")
            .when(has_reading)
            .asks(),
        CommandSpec::new("event.respond", "Answer an invitation", "Calendar › Event", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            match p::i64(v, "occurrence") {
                Some(at) => s.respond_to_occurrence(&uid, at, p::req_str(v, "answer")?),
                None => s.respond_to_event(&uid, p::req_str(v, "answer")?),
            }
        })
        .params(r#"{"uid": string, "answer": "accepted"|"tentative"|"declined", "occurrence"?: unix seconds (that occurrence of a series alone)}"#)
        .asks(),
        CommandSpec::new("calendar.setDefault", "Use as default calendar", "Calendar › Calendars", |s, v| {
            s.set_default_calendar(p::str(v, "account"), p::str(v, "calendar").unwrap_or_default())
        })
        .params(r#"{"account"?: string, "calendar": string (id or name; "" for the account's own)}"#),
        CommandSpec::new("calendar.moveLocal", "Move events to the server's calendar", "Calendar › Calendars", |s, v| {
            s.move_local_events(p::str(v, "account"), p::str(v, "calendar"))
        })
        .params(r#"{"account"?: string, "calendar"?: string (id or name; default: the account's default calendar)}"#),
        CommandSpec::new("calendar.keepLocal", "Keep events on this computer", "Calendar › Calendars", |s, v| s.keep_local_events(p::str(v, "account")))
            .params(r#"{"account"?: string}"#),
        CommandSpec::new("contact.list", "People", "People", |s, v| {
            let q = p::str(v, "query").unwrap_or_default();
            Ok(json!(s.people(q).iter().map(|x| json!({"uid": x.card.uid, "name": x.card.display(), "emails": x.card.emails, "phones": x.card.phones, "org": x.card.org, "title": x.card.title, "account": x.account})).collect::<Vec<_>>()))
        })
        .params(r#"{"query"?: string}"#),
        CommandSpec::new("contact.addressBook", "Address book", "Message › Names", |s, v| {
            let source = p::str(v, "source").map_or_else(|| s.prefs.address_book.clone(), str::to_string);
            let list = s.address_book(&source, p::str(v, "query").unwrap_or_default());
            Ok(json!(list.iter().map(|a| json!({"name": a.name, "email": a.email})).collect::<Vec<_>>()))
        })
        .key("Mod+Shift+B")
        .params(r#"{"query"?: string, "source"?: "all" | "people" | "book:<account>:<book id>" (default: the one it opens with)}"#),
        CommandSpec::new("contact.searchDirectory", "Search the directory", "Message › Names › Address book", |s, v| {
            let q = p::req_str(v, "query")?;
            s.look_up_directory(q, true);
            let people = s.directory_people(q);
            Ok(json!({
                "people": people.iter().map(|a| json!({"name": a.name, "email": a.email})).collect::<Vec<_>>(),
                "pending": s.directory_pending(q),
                "errors": s.directory_errors(q),
            }))
        })
        .when(|s| s.directory_accounts().is_empty().then_some("the organisation directory is searched through an Exchange account"))
        .params(r#"{"query": string}"#),
        CommandSpec::new("contact.allowDirectory", "Allow searching the directory", "Message › Names › Address book", |s, v| {
            s.allow_directory(p::str(v, "account"))
        })
        .params(r#"{"account"?: string (default: each Exchange Online account waiting for permission)}"#)
        .asks(),
        CommandSpec::new("contact.refreshDirectory", "Refresh address books", "Message › Names › Address book", |s, _| s.refresh_directory())
            .when(|s| {
                (!s.accounts.iter().any(|a| a.config.ews.is_some() || a.config.graph.is_some()))
                    .then_some("address books are refreshed from an Exchange account")
            }),
        CommandSpec::new("contact.defaultBook", "Address book to open with", "Message › Names › Address book", |s, v| {
            let source = p::req_str(v, "source")?.trim().to_string();
            if source != "all" && source != "people" && !s.address_books().iter().any(|(b, _, _)| *b == source) {
                return Err(CmdError::Params(format!("no address book `{source}`")));
            }
            s.prefs.address_book = source;
            Ok(json!({"source": s.prefs.address_book}))
        }).setting("address_book")
        .params(r#"{"source": "all" | "people" | "book:<account>:<book id>"}"#),
        CommandSpec::new("contact.create", "New contact", "People › New contact", |s, v| {
            let c = card_from(v, mailcraft_model::vcard::Card::default())?;
            s.create_card(p::str(v, "account"), c)
        })
        .params(
            r#"{"name": string, "emails"?: [string] | "a, b", "phones"?: [string | {"value": string, "kind"?: "work"|"home"|"cell"|"fax"|"pager"}], "addresses"?: [{"kind"?: "work"|"home", "street"?, "city"?, "region"?, "postcode"?, "country"?}], "birthday"?: "YYYY-MM-DD" | "", "org"?: string, "title"?: string, "note"?: string, "account"?: string}"#,
        ),
        CommandSpec::new("contact.update", "Edit contact", "People › Contact", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            let current = s.find_person(&uid).map(|x| x.card.clone()).ok_or_else(|| CmdError::Params(format!("no contact `{uid}`")))?;
            let c = card_from(v, current)?;
            s.update_card(&uid, |x| *x = c)
        })
        .params(r#"{"uid": string, … the fields of contact.create to change}"#),
        CommandSpec::new("contact.delete", "Delete contact", "People › Contact", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            s.delete_card(&uid)
        })
        .params(r#"{"uid": string}"#),
        CommandSpec::new("contact.fromMessage", "Add sender to contacts", "Reading pane", |s, _| {
            let from = s.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.from.clone()).ok_or_else(|| CmdError::Disabled("open a message first".into()))?;
            if let Some(existing) = s.people(&from.email).into_iter().find(|x| x.card.emails.iter().any(|e| e.value.eq_ignore_ascii_case(&from.email))) {
                return Ok(json!({"uid": existing.card.uid, "existing": true}));
            }
            let card = mailcraft_model::vcard::Card {
                name: from.name.clone(),
                emails: vec![mailcraft_model::vcard::Typed { value: from.email.clone(), kind: String::new() }],
                ..Default::default()
            };
            let account = s.reading.as_ref().map(|r| r.key.account.clone());
            s.create_card(account.as_deref(), card)
        })
        .when(has_reading),
        CommandSpec::new("calendar.openShared", "Open shared calendar", "Calendar", |s, v| s.open_shared_calendars(p::str(v, "account"), p::req_str(v, "email")?))
            .params(r#"{"email": string (whose calendar; several as in a recipient box), "account"?: string (an Exchange account, or one whose CalDAV server schedules: their free/busy time; else the first)}"#),
        CommandSpec::new("calendar.closeShared", "Close shared calendar", "Calendar", |s, v| s.close_shared_calendar(p::req_str(v, "email")?))
            .params(r#"{"email": string}"#),
        // Calendar groups (issue #140), as Outlook's.
        CommandSpec::new("calendar.groupCreate", "New calendar group", "Calendar › Calendar groups", |s, v| {
            s.calendar_group_create(p::str(v, "account"), p::req_str(v, "name")?, p::req_str(v, "members")?)
        })
        .params(r#"{"name": string, "members": string (addresses, as in a recipient box; added to a group of that name), "account"?: string}"#),
        CommandSpec::new("calendar.groupDelete", "Delete calendar group", "Calendar › Calendar groups", |s, v| {
            s.calendar_group_delete(p::str(v, "account"), p::req_str(v, "name")?)
        })
        .params(r#"{"name": string, "account"?: string}"#),
        CommandSpec::new("calendar.groupShow", "Show or hide a calendar group", "Calendar › Calendar groups", |s, v| {
            s.calendar_group_show(p::str(v, "account"), p::req_str(v, "name")?, p::bool(v, "shown").unwrap_or(true))
        })
        .params(r#"{"name": string, "shown"?: bool (default true), "account"?: string}"#),
        CommandSpec::new("calendar.subscribe", "Subscribe to a calendar", "Calendar", |s, v| {
            s.subscribe_calendar(p::str(v, "account"), p::req_str(v, "url")?, p::str(v, "name"))
        })
        .params(r#"{"url": string (an iCal or webcal:// link), "name"?: string, "account"?: string (else the one on screen)}"#)
        .asks(),
        CommandSpec::new("calendar.unsubscribe", "Remove a subscribed calendar", "Calendar", |s, v| s.unsubscribe_calendar(p::req_str(v, "calendar")?))
            .params(r#"{"calendar": string (its id, or its link)}"#),
        CommandSpec::new("calendar.refreshSubscribed", "Refresh subscribed calendars", "Calendar", |s, v| {
            s.refresh_web_calendars(p::str(v, "calendar"))
        })
        .params(r#"{"calendar"?: string (one, by its id; else all)}"#),
        CommandSpec::new("note.list", "Notes", "Notes", |s, v| {
            let list: Vec<Value> = s
                .notes(p::str(v, "query").unwrap_or(""))
                .into_iter()
                .map(|n| {
                    let files: Vec<Value> = n.note.kept_files().iter().map(|f| json!({"name": f.file_name(), "type": f.mime, "size": f.size()})).collect();
                    json!({"uid": n.note.uid, "text": n.note.text, "color": n.note.color, "modified": n.note.modified, "account": n.account, "files": files})
                })
                .collect();
            Ok(json!({"notes": list}))
        })
        .params(r#"{"query"?: string}"#),
        CommandSpec::new("note.create", "New note", "Notes", |s, v| {
            let color = p::u64(v, "color").and_then(|c| u8::try_from(c).ok());
            s.create_note(p::str(v, "account"), p::str(v, "text").unwrap_or(""), color)
        })
        .params(r#"{"text"?: string, "color"?: 0|1|2|3|4 (blue, green, pink, yellow, white), "account"?: string}"#),
        CommandSpec::new("note.update", "Edit note", "Notes", |s, v| {
            let color = p::u64(v, "color").and_then(|c| u8::try_from(c).ok());
            s.update_note(p::req_str(v, "uid")?, p::str(v, "text"), color)
        })
        .params(r#"{"uid": string, "text"?: string, "color"?: 0|1|2|3|4}"#),
        CommandSpec::new("note.delete", "Delete note", "Notes", |s, v| s.delete_note(p::req_str(v, "uid")?)).params(r#"{"uid": string}"#),
        CommandSpec::new("note.saveFile", "Save note's file", "Notes", save_note_file)
            .params(r#"{"uid": string, "index": number (its place among the note's files), "path": string, "open"?: bool (saved to be opened by another app: never a file that runs code)}"#)
            .asks(),
    ]
}

/// An event from command params, starting from `e` (what's not given stays).
pub(super) fn event_from(s: &Session, v: &Value, mut e: mailcraft_model::ical::CalEvent) -> Result<mailcraft_model::ical::CalEvent, CmdError> {
    let when = |k: &str| -> Result<Option<(i64, bool)>, CmdError> {
        match p::str(v, k) {
            Some(x) => {
                parse_local(x, &s.clock).map(Some).ok_or_else(|| CmdError::Params(format!("`{x}` is not a date (YYYY-MM-DD or YYYY-MM-DDTHH:MM)")))
            }
            // Unix seconds, within the years a date written out can name (sums with one past
            // them overflowed: a panic in a debug build, a time long past in a release one).
            None => match v.get(k).and_then(Value::as_i64) {
                Some(n) if !(-MAX_SECONDS..MAX_SECONDS).contains(&n) => Err(CmdError::Params(format!("`{k}`: {n} is no time a calendar has"))),
                n => Ok(n.map(|n| (n, false))),
            },
        }
    };
    let length = e.end.saturating_sub(e.start);
    if let Some((t, all_day)) = when("start")? {
        e.start = t;
        e.all_day = p::bool(v, "allDay").unwrap_or(all_day);
        // Moved, it keeps its length (a half-hour meeting became an hour long); a new one, with
        // none yet, is an hour long, or a day.
        let length = if e.all_day {
            length.max(86_400)
        } else if length > 0 {
            length
        } else {
            3600
        };
        e.end = t.saturating_add(length);
    } else if let Some(a) = p::bool(v, "allDay") {
        e.all_day = a;
    }
    if let Some((t, all_day)) = when("end")? {
        // An all-day end date is the last day shown: the event ends the day after.
        e.end = if all_day && e.all_day { t.saturating_add(86_400) } else { t };
    }
    if e.all_day {
        // Times kept in the calendar's file are whatever it holds: none overflows here.
        e.start = e.start.saturating_sub(e.start.rem_euclid(86_400));
        e.end = e.end.saturating_sub(e.end.rem_euclid(86_400)).max(e.start.saturating_add(86_400));
    } else if e.tzid.is_empty()
        && let Some(zone) = s.clock.zone.and_then(|z| z.name())
    {
        // In the user's zone: it repeats at the same time of day there, summer or winter.
        e.tzid = zone.to_string();
    }
    for (k, field) in [("summary", &mut e.summary), ("location", &mut e.location), ("description", &mut e.description)] {
        if let Some(x) = p::str(v, k) {
            *field = x.chars().take(10_000).collect();
        }
    }
    if let Some(list) = p::str(v, "attendees") {
        let people = mailcraft_model::addr::parse_list(list).map_err(|bad| CmdError::Params(format!("not an email address: {bad}")))?;
        let before = std::mem::take(&mut e.attendees);
        e.attendees = people
            .into_iter()
            .take(200)
            .map(|a| {
                let known = before.iter().find(|b| b.email.eq_ignore_ascii_case(&a.email));
                mailcraft_model::ical::Attendee {
                    partstat: known.map_or_else(|| "NEEDS-ACTION".to_string(), |k| k.partstat.clone()),
                    rsvp: known.is_none_or(|k| k.rsvp),
                    email: a.email,
                    name: a.name,
                    ..Default::default()
                }
            })
            .collect();
    }
    if let Some(list) = categories_param(v) {
        e.categories = list;
    }
    // Its reminder: minutes before it starts, or none.
    match v.get("reminder") {
        Some(Value::Null) => mailcraft_model::ical::set_reminder(&mut e, None),
        Some(Value::String(x)) if matches!(x.trim(), "" | "none") => mailcraft_model::ical::set_reminder(&mut e, None),
        Some(x) => match x.as_i64().or_else(|| x.as_str().and_then(|t| t.trim().parse().ok())) {
            // The same as it has: left as it is (written again, it moved in the event's lines,
            // and an event saved unchanged was a change, issue #102).
            Some(m) if mailcraft_model::ical::reminder_minutes(&e) == Some(m) => {}
            Some(m) if (0..=mailcraft_model::ical::REMINDER_MAX_MINUTES).contains(&m) => mailcraft_model::ical::set_reminder(&mut e, Some(m)),
            _ => return Err(CmdError::Params("`reminder` is minutes before it starts (0 to four weeks) or none".into())),
        },
        None => {}
    }
    // Its reminders, each (issue #224: Google's "an hour before and 2 minutes before"), in place
    // of the one `reminder` sets: kept as they are when they're the ones it has.
    if let Some(x) = v.get("reminders") {
        let wrong = || {
            CmdError::Params(format!(
                "`reminders` is a list of at most {} times, minutes before it starts (0 to four weeks)",
                mailcraft_model::ical::REMINDERS_MAX
            ))
        };
        let list = x.as_array().filter(|l| l.len() <= mailcraft_model::ical::REMINDERS_MAX).ok_or_else(wrong)?;
        let minutes = list
            .iter()
            .map(|m| m.as_i64().filter(|m| (0..=mailcraft_model::ical::REMINDER_MAX_MINUTES).contains(m)).ok_or_else(wrong))
            .collect::<Result<Vec<i64>, CmdError>>()?;
        mailcraft_model::ical::set_reminders(&mut e, &minutes);
    }
    // Private, and how it shows its time (issue #32): a classification set elsewhere stays
    // unless one is asked for.
    if let Some(x) = p::str(v, "privacy") {
        let privacy =
            mailcraft_model::ical::Privacy::from_code(x).ok_or_else(|| CmdError::Params(format!("`{x}` is not public, private or confidential")))?;
        mailcraft_model::ical::set_privacy(&mut e, privacy);
    }
    if let Some(x) = p::str(v, "showAs") {
        let show = mailcraft_model::ical::ShowAs::from_code(x)
            .ok_or_else(|| CmdError::Params(format!("`{x}` is not free, workingElsewhere, tentative, busy or oof")))?;
        mailcraft_model::ical::set_show_as(&mut e, show);
    }
    match repeat_param(v)? {
        // No repeat: none of a file's added dates either.
        Some(None) => (e.rrule, e.rdates) = (None, Vec::new()),
        Some(rule) => {
            e.rrule = rule;
            // A last day (the form's "Until"): the end of that day where the event is (issue #103).
            mailcraft_model::ical::until_where_it_is(&mut e);
        }
        None => {}
    }
    super::meetings::apply(s, v, &mut e)?;
    Ok(e)
}

/// A card from command params, starting from `c`.
pub(super) fn card_from(v: &Value, mut c: mailcraft_model::vcard::Card) -> Result<mailcraft_model::vcard::Card, CmdError> {
    let list = |k: &str| -> Option<Vec<String>> {
        match v.get(k)? {
            Value::String(s) => Some(s.split([',', ';', '\n']).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()),
            Value::Array(a) => Some(a.iter().filter_map(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()),
            _ => None,
        }
    };
    // The name as shown, sent back unchanged (the contact form always sends it), keeps its parts.
    if let Some(n) = p::str(v, "name")
        && n.trim() != c.display()
    {
        c.name = n.trim().chars().take(300).collect();
        c.given.clear();
        c.family.clear();
        c.name_rest.clear();
    }
    use mailcraft_model::vcard::{PostalAddress, Typed};
    // A list of values, each a string or {"value", "kind"} (a phone's kind: work, home, cell,
    // fax, pager, or none).
    let typed = |k: &str| -> Option<Vec<Typed>> {
        match v.get(k)? {
            Value::Array(a) => Some(
                a.iter()
                    .filter_map(|x| match x {
                        Value::String(s) => Some(Typed { value: s.trim().to_string(), kind: String::new() }),
                        Value::Object(_) => Some(Typed {
                            value: p::str(x, "value").or_else(|| p::str(x, "number")).unwrap_or_default().trim().to_string(),
                            kind: p::str(x, "kind").unwrap_or_default().trim().to_ascii_lowercase(),
                        }),
                        _ => None,
                    })
                    .filter(|t| !t.value.is_empty())
                    .map(|mut t| {
                        t.value = t.value.chars().take(300).collect();
                        t.kind = t.kind.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(20).collect();
                        t
                    })
                    .collect(),
            ),
            Value::String(_) => list(k).map(|l| l.into_iter().map(|value| Typed { value, kind: String::new() }).collect()),
            _ => None,
        }
    };
    if let Some(e) = typed("emails") {
        // Given as text (the contact form's), an address keeps the kind it had.
        let bare = matches!(v.get("emails"), Some(Value::String(_)))
            || v.get("emails").and_then(Value::as_array).is_some_and(|a| a.iter().all(Value::is_string));
        let had = std::mem::take(&mut c.emails);
        c.emails = e
            .into_iter()
            .take(20)
            .map(|mut t| {
                if bare && let Some(old) = had.iter().find(|o| o.value == t.value) {
                    t.kind.clone_from(&old.kind);
                }
                t
            })
            .collect();
    }
    if let Some(ph) = typed("phones") {
        c.phones = ph.into_iter().take(20).collect();
    }
    if let Some(list) = v.get("addresses").and_then(Value::as_array) {
        let field = |a: &Value, k: &str| p::str(a, k).unwrap_or_default().trim().chars().take(500).collect::<String>();
        c.addresses = list
            .iter()
            .filter(|a| a.is_object())
            .map(|a| PostalAddress {
                kind: field(a, "kind").to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect(),
                street: field(a, "street"),
                city: field(a, "city"),
                region: field(a, "region"),
                postcode: field(a, "postcode"),
                country: field(a, "country"),
            })
            .filter(|a| !a.is_empty())
            .take(10)
            .collect();
    }
    if let Some(b) = p::str(v, "birthday") {
        c.birthday = if b.trim().is_empty() {
            String::new()
        } else {
            mailcraft_model::vcard::birthday_of(b).ok_or_else(|| CmdError::Params(format!("`{b}` is not a date (YYYY-MM-DD)")))?
        };
    }
    for (k, field) in [("org", &mut c.org), ("title", &mut c.title), ("note", &mut c.note)] {
        if let Some(x) = p::str(v, k) {
            *field = x.chars().take(10_000).collect();
        }
    }
    Ok(c)
}

/// The user organizes this event and it has guests to tell.
pub(super) fn organized_by_me(s: &Session, e: &mailcraft_model::ical::CalEvent) -> bool {
    !e.attendees.is_empty() && s.organizes(e)
}

/// Whether an event command with `v` would mail guests (issue #281): someone other than the user
/// in its `attendees`, or the stored event `uid` is a meeting the user organizes, with guests.
/// Attendees that can't be read are taken as guests. With `occurrence`, of a series, that
/// occurrence as it is: its own guests are the ones told.
fn mails_guests(s: &Session, v: &Value) -> bool {
    let mine = s.my_addresses();
    let guest = |email: &str| !mine.contains(&email.trim().to_ascii_lowercase());
    let given = p::str(v, "attendees")
        .is_some_and(|list| mailcraft_model::addr::parse_list(list).map_or(true, |people| people.iter().any(|a| guest(&a.email))));
    let stored = p::str(v, "uid").is_some_and(|uid| {
        let event = match p::i64(v, "occurrence").filter(|_| repeats(s, uid)) {
            Some(at) => s.occurrence_event(uid, at),
            None => s.find_event(uid).map(|(_, e)| e.event.clone()),
        };
        event.is_some_and(|e| organized_by_me(s, &e) && e.attendees.iter().any(|a| guest(&a.email)))
    });
    given || stored
}

/// Whether `event.delete` with `v` mails guests: as [`mails_guests`]. `notify: false` (which only
/// deleting heeds) keeps MailCraft from telling them, not a server that tells them itself:
/// Exchange's, through Graph, or a CalDAV server that schedules a meeting it wasn't told
/// MailCraft does (RFC 6638 §3.2.2: it cancels for the organizer).
fn deleting_tells(s: &Session, v: &Value) -> bool {
    if !mails_guests(s, v) {
        return false;
    }
    let Some((account, e)) = p::str(v, "uid").and_then(|uid| s.find_event(uid)) else { return true };
    p::bool(v, "notify") != Some(false)
        || s.meeting_route(account, &e.event.uid) == crate::Route::Server
        || (s.pim.get(account).is_some_and(|p| p.auto_schedule) && mailcraft_model::pim::is_server_calendar(&e.calendar) && !e.event.client_scheduled)
}

/// The user's own meeting `uid`, changed: the guests hear of a change that's theirs to know, a
/// new version of it (`before`: the version it was; not one saved unchanged, or of the user's
/// own reminder, issue #102).
fn tell_of_change(s: &mut Session, uid: &str, before: u32) -> Result<(), CmdError> {
    if let Some((account, stored)) = s.find_event(uid).map(|(a, e)| (a.to_string(), e.event.clone()))
        && stored.sequence != before
        && organized_by_me(s, &stored)
    {
        let route = s.meeting_route(&account, uid);
        // An update, said so (issue #235: it went as "Invitation:" again).
        s.tell_guests(&account, &stored, "UPDATE", route, "")?;
    }
    Ok(())
}

/// Whether the event `uid` repeats: an occurrence named of one that doesn't is the event itself.
fn repeats(s: &Session, uid: &str) -> bool {
    s.find_event(uid).is_some_and(|(_, e)| e.event.rrule.is_some() || !e.event.rdates.is_empty())
}

/// The user's own meeting `uid` changed at its occurrence `at` alone (issue #241): its guests
/// hear of that occurrence (a `REQUEST` naming it, RFC 5546 §3.2.2), when it's a new version of it
/// (`before`: the version it was).
fn tell_of_occurrence(s: &mut Session, uid: &str, at: i64, before: u32) -> Result<(), CmdError> {
    let Some(account) = s.find_event(uid).map(|(a, _)| a.to_string()) else { return Ok(()) };
    if let Some(e) = s.occurrence_event(uid, at)
        && e.sequence != before
        && organized_by_me(s, &e)
    {
        let route = s.meeting_route(&account, uid);
        s.tell_guests(&account, &e, "UPDATE", route, "")?;
    }
    Ok(())
}

/// Save a note's file where asked, as an attachment is saved: one to be opened by another app is
/// never a program, and Windows is told it came from elsewhere.
fn save_note_file(s: &mut Session, v: &Value) -> CmdResult {
    let uid = p::req_str(v, "uid")?;
    let index = p::u64(v, "index").and_then(|i| usize::try_from(i).ok()).ok_or_else(|| CmdError::Params("`index` is required".into()))?;
    let path = p::req_str(v, "path")?;
    if p::bool(v, "open").unwrap_or(false) {
        super::compose::refuse_runnable(path)?;
    }
    let (_, data) = s.note_file(uid, index)?;
    std::fs::write(path, &data).map_err(|e| CmdError::Failed(format!("{path}: {e}")))?;
    super::compose::mark_from_internet(std::path::Path::new(path), &data);
    Ok(json!({"saved": path, "bytes": data.len()}))
}

/// The `attendees` of a meeting whose times are asked for: their addresses.
fn guests_param(v: &Value) -> Result<Vec<String>, CmdError> {
    let list = p::str(v, "attendees").ok_or_else(|| CmdError::Params("`attendees` is required".into()))?;
    let people = mailcraft_model::addr::parse_list(list).map_err(|bad| CmdError::Params(format!("not an email address: {bad}")))?;
    Ok(people.into_iter().take(100).map(|a| a.email).collect())
}

/// A guest's times as `event.scheduling` answers them.
fn guest_json(s: &Session, account: &str, email: &str) -> Value {
    match s.guest_times(account, email) {
        crate::GuestTimes::Asking => json!({"email": email, "pending": true}),
        crate::GuestTimes::Unknown(e) => json!({"email": email, "error": e}),
        crate::GuestTimes::Known { from, to, busy, .. } => json!({"email": email, "from": from, "to": to, "busy": busy}),
    }
}
