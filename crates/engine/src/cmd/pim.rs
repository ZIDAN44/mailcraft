//! Commands: calendar, people and notes.

use super::*;

use crate::session::pim::{Edge, MAX_SECONDS};

mod card;
mod event;
pub(super) mod ldap;
mod replaced;
mod told;
pub(super) use card::card_from;
use card::picture_kept;
pub(super) use event::event_from;
pub use replaced::Replaced;
pub use told::Told;

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        // Calendar and People
        CommandSpec::new("view.module", "Mail, Calendar, People, Tasks or Notes", "Navigation", |s, v| {
            set_module(s, module_named(v)?)
        }).agents_free(MOVES)
        .params(r#"{"name": "mail"|"calendar"|"people"|"tasks"|"notes"}"#),
        CommandSpec::new("view.moduleWindow", "Calendar, People, Tasks or Notes in a window", "Navigation", |s, v| {
            module_window(s, module_named(v)?, p::bool(v, "on").unwrap_or(true))
        })
        // An agent asks: a window opened takes the keyboard from what the user is typing in.
        .asks()
        .params(r#"{"name": "calendar"|"people"|"tasks"|"notes", "on"?: bool (false closes its window)}"#),
        // Outlook's keys for its modules: Ctrl+1 Mail, Ctrl+2 Calendar, Ctrl+3 People, Ctrl+5 Notes
        // (Ctrl+4, Tasks: `cmd/tasks.rs`).
        CommandSpec::new("view.mail", "Mail", "Navigation", |s, _| set_module(s, crate::Module::Mail)).agents_free(MOVES).key("Mod+1"),
        CommandSpec::new("view.calendar", "Calendar", "Navigation", |s, _| set_module(s, crate::Module::Calendar)).agents_free(MOVES).key("Mod+2"),
        CommandSpec::new("view.people", "People", "Navigation", |s, _| set_module(s, crate::Module::People)).agents_free(MOVES).key("Mod+3"),
        CommandSpec::new("view.notes", "Notes", "Navigation", |s, _| set_module(s, crate::Module::Notes)).agents_free(MOVES).key("Mod+5"),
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
        }).agents_free(MOVES)
        .params(r#"{"mode": "day"|"workWeek"|"week"|"month"|"schedule"}"#),
        CommandSpec::new("calendar.goto", "Go to a date", "Calendar › Go to", |s, v| s.cal_goto(p::str(v, "date"), p::i64(v, "step").unwrap_or(0))).agents_free(MOVES)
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
        }).agents_free(READS)
        .params(r#"{"from"?: date or date-time, "to"?: …} (default: what the calendar shows)"#),
        // Issue #186: the next (or previous) time everyone shown is free, as Outlook's AutoPick.
        CommandSpec::new("calendar.findFree", "Next free time", "Calendar › Home", |s, v| s.find_free_time(p::u64(v, "minutes"), p::bool(v, "back").unwrap_or(false))).agents_free(MOVES)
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
        }).on_shown_account()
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
        }).on_shown_account()
        .params(r#"{"attendees": "a@x, Name <b@y>", "start": "YYYY-MM-DDTHH:MM" (from then on), "minutes": number, "account"?: string, "uid"?: string (the meeting being moved: its own time isn't taken)}"#),
        // Issue #293: the rooms and equipment the account's server lists, to invite as guests.
        CommandSpec::new("event.rooms", "Rooms", "Calendar › Event", |s, v| {
            let account = account_param(s, v)?;
            if !s.lists_rooms(&account) {
                return Err(CmdError::Disabled("this account's server lists no rooms".into()));
            }
            s.want_rooms(&account);
            let listed = |rooms: &[mailcraft_model::pim::rooms::Room]| serde_json::to_value(rooms).unwrap_or_default();
            Ok(match s.rooms_of(&account) {
                crate::RoomsState::Asking => json!({"account": account, "asking": true}),
                crate::RoomsState::Known(rooms) => json!({"account": account, "rooms": listed(rooms)}),
                crate::RoomsState::Failed(why) => json!({"account": account, "error": why}),
            })
        }).on_shown_account()
        .params(r#"{"account"?: string} (asks its server; call again for what came; a room's address invited in "attendees" goes as a room)"#),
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
        }).agents_free(READS)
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
        }).on_shown_account()
        .params(r#"{"summary": string, "start": "YYYY-MM-DD[THH:MM]", "end"?: …, "allDay"?: bool, "location"?: string, "description"?: string, "repeat"?: "daily"|"weekly"|"monthly"|"yearly"|RRULE, "attendees"?: "a@x, Name <b@y>" (invited by mail), "optional"?: "b@y" (those of them who needn't come), "categories"?: [string] | "Work, Clients" (colour it as those categories), "reminder"?: minutes before | "none", "reminders"?: [minutes before, …] (each, at most ten; [] none: in place of "reminder"), "privacy"?: "public"|"private"|"confidential" (show time only), "showAs"?: "free"|"workingElsewhere"|"tentative"|"busy"|"oof", "onlineMeeting"?: a saved room's name | true (the first room) | false (take it out) | {"url": string, "name"?, "code"?, "details"?, "labels"?: {"heading"?, "join"?, "code"?}}, "account"?: string, "calendar"?: string (id or name)}"#)
        .asks(),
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
        }).agents_free(READS)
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
        .params(r#"{"uid": string, "account"?: string (whose copy, when two of the user's accounts have one), "occurrence"?: unix seconds (that occurrence of a series alone, by when the series starts it), "calendar"?: string (another calendar of its account, by id or name: the event moves there, a series whole), … the fields of event.create to change}"#)
        // Or what the user wrote in it replaced or cleared, with no Undo (found in the
        // twenty-third review: a guest-less event's, a guest's own copy too).
        .asks(),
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
        .params(r#"{"uid": string, "account"?: string (whose copy, when two of the user's accounts have one), "by": seconds later (below 0: earlier; an all-day event by whole days), "occurrence"?: unix seconds (that occurrence of a series alone; a series moves only so), "edge"?: "start"|"end" (that end alone moves: the event made longer or shorter)} (not a meeting someone else organized)"#)
        .asks(),
        CommandSpec::new("event.delete", "Delete event", "Calendar › Event", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            let before = s.find_event(&uid).map(|(a, e)| (a.to_string(), e.event.clone(), e.href.clone()));
            // Decided before it's gone: a server that schedules hears of it first.
            let route = before.as_ref().map(|(a, _, _)| s.meeting_route(a, &uid));
            // That occurrence as it is (moved, with other guests), when it's one of a series.
            let occurrence = p::i64(v, "occurrence");
            let of_series = occurrence.filter(|_| repeats(s, &uid));
            let one = of_series.and_then(|at| s.occurrence_event(&uid, at));
            let r = s.delete_event(&uid, occurrence)?;
            // Taken out of it already: they were told then.
            if of_series.is_some() && one.is_none() {
                return Ok(r);
            }
            // The guests told unless asked not to (issue #235: as Outlook, the window asks first),
            // with the user's own words when they wrote some.
            let notify = p::bool(v, "notify") != Some(false);
            let version = before.as_ref().map(|(_, e, _)| e.sequence).unwrap_or_default();
            // One occurrence off: the guests are told of that one.
            if let Some((account, mut e, href)) = before.map(|(a, e, href)| (a, one.unwrap_or(e), href))
                && let Some(route) = route
                && notify
                && organized_by_me(s, &e)
            {
                e.description = p::str(v, "message").map(|m| m.chars().take(10_000).collect()).unwrap_or_default();
                e.sequence = e.sequence.max(version).saturating_add(1);
                // The whole meeting waits for its item to be deleted; one occurrence, for the
                // series to be stored without it.
                let href = if e.recurrence_id.is_some() { String::new() } else { href };
                // Graph deletes one occurrence as the whole meeting, and tells the guests itself.
                s.tell_guests(&account, &e, "CANCEL", route, &href)?;
            }
            Ok(r)
        })
        // An occurrence it hasn't is refused before an agent's is asked about.
        .checks(|s, v| {
            let Some((uid, at)) = p::str(v, "uid").zip(p::i64(v, "occurrence")) else { return Ok(()) };
            s.has_occurrence(p::str(v, "account"), uid, at)
        })
        .params(r#"{"uid": string, "account"?: string (whose copy, when two of the user's accounts have one), "occurrence"?: unix seconds (only that occurrence), "notify"?: bool (the guests of one's own meeting told: default true; Exchange, through Graph, tells them itself), "message"?: string (said in the cancellation)}"#)
        // Gone for good, with no Undo, guests or not (found in the twenty-third review).
        .asks(),
        CommandSpec::new("invite.respond", "Answer the invitation", "Reading pane › Invitation", |s, v| {
            s.respond_to_invite(p::req_str(v, "answer")?)
        })
        .on_open_message()
            .params(r#"{"answer": "accepted"|"tentative"|"declined", "key"?: string (the invitation's message, the one open)}"#)
            .when(has_reading)
            .asks(),
        CommandSpec::new("invite.apply", "Update the calendar", "Reading pane › Invitation", |s, _| {
            s.apply_invite()
        })
        .on_open_message()
        .params(r#"{"key"?: string (the message open)} (an answer from a guest, or a cancellation)"#)
        .when(has_reading),
        // A new time proposed for a meeting (issue #238): by a guest, taken or turned down by its
        // organizer.
        CommandSpec::new("invite.propose", "Propose new time", "Reading pane › Invitation", |s, v| {
            let uid = match p::str(v, "uid") {
                Some(u) => u.to_string(),
                None => s.invited_to()?,
            };
            let at = p::i64(v, "occurrence");
            let (_, current, _, _) = s.proposed_meeting(&uid, at)?;
            if v.get("start").is_none() {
                return Err(CmdError::Params("`start` is required".into()));
            }
            let proposal = event_from(s, v, current)?;
            s.propose_time(&uid, at, &proposal, p::str(v, "answer"))
        })
        .params(r#"{"start": string|number, "end"?: string|number (else as long as the meeting), "uid"?: string (a meeting in the calendar; else the open invitation's), "key"?: string (the invitation's message, the one open), "account"?: string (whose invitation or copy, when two of the user's accounts have one; else the open invitation's), "answer"?: "tentative"|"declined", "occurrence"?: number (when a series' occurrence starts, as the series has it: that one alone)}"#)
        .on_open_message()
        .asks(),
        // A meeting the user is invited to, forwarded to someone else (issue #234). One that would
        // be refused is refused before an agent's is asked about (issue #469).
        CommandSpec::new("invite.forward", "Forward meeting", "Reading pane › Invitation", |s, v| {
            let (account, uid, at) = passed_meeting(s, v)?;
            s.forward_meeting(account, &uid, p::req_str(v, "to")?, at)
        })
        .params(r#"{"to": string (addresses, as a recipient box has them), "uid"?: string (a meeting in the calendar; else the open invitation's), "key"?: string (the invitation's message, the one open), "account"?: string (whose invitation or copy, when two of the user's accounts have one; else the open invitation's), "occurrence"?: number (when a series' occurrence starts, as the series has it: that one alone)}"#)
        .on_open_message()
        .checks(|s, v| {
            let (account, uid, at) = passed_meeting(s, v)?;
            s.forward_plan(account, &uid, p::req_str(v, "to")?, at).map(|_| ())
        })
        .asks(),
        // Someone else goes in the user's place (issue #254).
        CommandSpec::new("invite.delegate", "Delegate meeting", "Reading pane › Invitation", |s, v| {
            let (account, uid, at) = passed_meeting(s, v)?;
            s.delegate_meeting(account, &uid, p::req_str(v, "to")?, at)
        })
        .params(r#"{"to": string (one address, as a recipient box has it), "uid"?: string (a meeting in the calendar; else the open invitation's), "key"?: string (the invitation's message, the one open), "account"?: string (whose invitation or copy, when two of the user's accounts have one; else the open invitation's), "occurrence"?: number (when a series' occurrence starts, as the series has it: that one alone)}"#)
        .on_open_message()
        .asks(),
        // Invitations already in the Inbox when the account came (issue #237).
        CommandSpec::new("invite.findWaiting", "Invitations in the Inbox", "Calendar › Home", |s, v| {
            let account = account_param(s, v)?;
            let (found, reading) = s.waiting_invitations(&account);
            let found: Vec<Value> = found
                .iter()
                .map(|w| json!({"key": w.key.to_id(), "uid": w.uid, "summary": w.summary, "start": w.start, "end": w.end, "organizer": w.organizer}))
                .collect();
            Ok(json!({"found": found, "reading": reading}))
        }).on_shown_account()
        .params(r#"{"account"?: string} (the meetings waiting for an answer in its Inbox and not in the calendar; "reading": messages still to be read for them)"#)
        .when(has_mail_account),
        CommandSpec::new("invite.placeWaiting", "Put in the calendar", "Calendar › Home › Invitations in the Inbox", |s, v| {
            let keys: Vec<mailcraft_model::MessageKey> =
                v.get("keys").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter_map(mailcraft_model::MessageKey::from_id).collect()).unwrap_or_default();
            if keys.is_empty() {
                return Err(CmdError::Params("`keys`: the invitations' messages".into()));
            }
            Ok(json!({"placed": s.place_waiting_invitations(&keys)}))
        })
        .params(r#"{"keys": [string] (the messages' keys, as invite.findWaiting gives them): their meetings into the calendar, unanswered}"#),
        CommandSpec::new("invite.acceptProposal", "Accept proposal", "Reading pane › Invitation", |s, _| {
            s.accept_proposal()
        })
        .on_open_message()
            .params(r#"{"key"?: string (the proposal's message, the one open)} (a guest's proposal of a new time, in the open message: the meeting moves, and every guest is told)"#)
            .when(has_reading)
            .asks(),
        CommandSpec::new("invite.declineProposal", "Decline proposal", "Reading pane › Invitation", |s, _| {
            s.decline_proposal()
        })
        .on_open_message()
            .params(r#"{"key"?: string (the proposal's message, the one open)} (a guest's proposal of a new time, in the open message: they're told)"#)
            .when(has_reading)
            .asks(),
        CommandSpec::new("event.respond", "Answer an invitation", "Calendar › Event", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            match p::i64(v, "occurrence") {
                Some(at) => s.respond_to_occurrence(&uid, at, p::req_str(v, "answer")?),
                None => s.respond_to_event(&uid, p::req_str(v, "answer")?),
            }
        })
        .params(r#"{"uid": string, "account"?: string (whose copy, when two of the user's accounts have one), "answer": "accepted"|"tentative"|"declined", "occurrence"?: unix seconds (that occurrence of a series alone)}"#)
        .asks(),
        CommandSpec::new("calendar.setDefault", "Use as default calendar", "Calendar › Calendars", |s, v| {
            s.set_default_calendar(p::str(v, "account"), p::str(v, "calendar").unwrap_or_default())
        }).on_shown_account()
        .params(r#"{"account"?: string, "calendar": string (id or name; "" for the account's own)}"#),
        CommandSpec::new("calendar.reminders", "Turn off reminders", "Calendar › Calendars", |s, v| {
            s.set_calendar_reminds(p::req_str(v, "account")?, p::req_str(v, "calendar")?, p::bool(v, "on"))
        })
        .params(r#"{"account": string, "calendar": string (id or name), "on"?: bool (default: the other way; false: none of its events reminds here)}"#),
        CommandSpec::new("calendar.moveLocal", "Move events to the server's calendar", "Calendar › Calendars", |s, v| {
            s.move_local_events(p::str(v, "account"), p::str(v, "calendar"))
        }).on_shown_account()
        .params(r#"{"account"?: string, "calendar"?: string (id or name; default: the account's default calendar)}"#)
        // A meeting stored on the server may have it mail its guests (Exchange's does; found in
        // the twenty-sixth review: unasked).
        .asks(),
        CommandSpec::new("calendar.keepLocal", "Keep events on this computer", "Calendar › Calendars", |s, v| s.keep_local_events(p::str(v, "account"))).on_shown_account()
            .params(r#"{"account"?: string}"#),
        CommandSpec::new("contact.list", "People", "People", |s, v| {
            let q = p::str(v, "query").unwrap_or_default();
            Ok(json!(s.people(q).iter().map(|x| json!({"uid": x.card.uid, "name": x.card.display(), "emails": x.card.emails, "phones": x.card.phones, "org": x.card.org, "title": x.card.title, "account": x.account})).collect::<Vec<_>>()))
        }).agents_free(READS)
        .params(r#"{"query"?: string}"#),
        CommandSpec::new("contact.addressBook", "Address book", "Message › Names", |s, v| {
            let source = p::str(v, "source").map_or_else(|| s.prefs.address_book.clone(), str::to_string);
            let list = s.address_book(&source, p::str(v, "query").unwrap_or_default());
            Ok(json!(list.iter().map(|a| json!({"name": a.name, "email": a.email})).collect::<Vec<_>>()))
        })
        .key("Mod+Shift+B")
        .params(r#"{"query"?: string, "source"?: "all" | "people" | "directory" | "directory:<id>" (an LDAP one) | "book:<account>:<book id>" (default: the one it opens with)}"#),
        CommandSpec::new("contact.searchDirectory", "Search the directory", "Message › Names › Address book", |s, v| {
            let q = p::req_str(v, "query")?;
            let source = p::str(v, "source").map_or("all", str::trim);
            if !s.has_address_book(source) {
                return Err(CmdError::Params(format!("no address book `{source}`")));
            }
            let people = s.look_up_from(source, q, p::bool(v, "all").unwrap_or(false));
            let (pending, errors) = s.address_book_waits(source, q);
            Ok(json!({
                "people": people.iter().map(|a| json!({"name": a.name, "email": a.email})).collect::<Vec<_>>(),
                "pending": pending,
                "errors": errors,
                "more": s.address_book_more(source, q).is_some(),
            }))
        })
        .when(|s| {
            s.directories()
                .is_empty()
                .then_some("there's no directory to search: an Exchange account has its organisation's, and others are added in File › Options › Mail")
        })
        .params(r#"{"query": string, "source"?: "all" | "directory" (the organisation's) | "directory:<id>" (an LDAP one) (default: "all"), "all"?: bool (every person an LDAP directory has for it, up to 1000, not the first 100: `more` says there are others)}"#),
        CommandSpec::new("contact.allowDirectory", "Allow searching the directory", "Message › Names › Address book", |s, v| {
            s.allow_directory(p::str(v, "account"))
        })
        .params(r#"{"account"?: string (default: each Exchange Online account waiting for permission)}"#)
        .asks(),
        CommandSpec::new("contact.refreshDirectory", "Refresh address books", "Message › Names › Address book", |s, _| s.refresh_directory())
            .when(|s| {
                (s.directories().is_empty() && !s.accounts.iter().any(|a| a.config.ews.is_some() || a.config.graph.is_some()))
                    .then_some("address books are refreshed from an Exchange account or a directory")
            }),
        CommandSpec::new("contact.defaultBook", "Address book to open with", "Message › Names › Address book", |s, v| {
            let source = p::req_str(v, "source")?.trim().to_string();
            if !s.has_address_book(&source) {
                return Err(CmdError::Params(format!("no address book `{source}`")));
            }
            s.prefs.address_book = source;
            Ok(json!({"source": s.prefs.address_book}))
        }).setting("address_book")
        .params(r#"{"source": "all" | "people" | "directory" | "directory:<id>" (an LDAP one) | "book:<account>:<book id>"}"#),
        CommandSpec::new("contact.create", "New contact", "People › New contact", |s, v| {
            picture_kept(s, contact_account(s, p::str(v, "account"), None).as_deref(), None, v)?;
            let c = card_from(v, mailcraft_model::vcard::Card::default())?;
            let account = contact_account(s, p::str(v, "account"), None);
            s.create_card(account.as_deref(), c)
        }).on_shown_account()
        // A card's address counts as someone the user writes to, so mail to and from one that
        // imitates another isn't held or warned of: an agent's is asked about (found in the
        // eighteenth review: unasked).
        .asks()
        .params(
            r#"{"name": string, "prefix"?: string, "given"?: string, "middle"?: string, "family"?: string, "suffix"?: string, "nickname"?: string, "emails"?: [string] | "a, b", "phones"?: [string | {"value": string, "kind"?: "work"|"home"|"cell"|"fax"|"pager"}], "addresses"?: [{"kind"?: "work"|"home", "street"?, "city"?, "region"?, "postcode"?, "country"?}], "webPages"?: [string | {"value": string, "kind"?: "work"|"home"}], "ims"?: [string | {"value": string, "kind"?: "work"|"home"}], "birthday"?: "YYYY-MM-DD" | "", "anniversary"?: "YYYY-MM-DD" | "", "org"?: string, "department"?: string, "title"?: string, "profession"?: string, "categories"?: [string] | "a, b", "note"?: string, "photo"?: "data:image/png;base64,…" | "", "account"?: string}"#,
        ),
        CommandSpec::new("contact.update", "Edit contact", "People › Contact", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            let current = s.find_person(&uid).map(|x| x.card.clone()).ok_or_else(|| CmdError::Params(format!("no contact `{uid}`")))?;
            picture_kept(s, None, Some(&uid), v)?;
            let c = card_from(v, current)?;
            s.update_card(&uid, |x| *x = c)
        })
        .params(r#"{"uid": string, … the fields of contact.create to change}"#)
        // An address put on a card someone trusts, as `contact.create`; or what the user wrote
        // replaced or cleared, with no Undo (found in the twenty-second review).
        .asks(),
        CommandSpec::new("contact.delete", "Delete contact", "People › Contact", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            s.delete_card(&uid)
        })
        .params(r#"{"uid": string}"#)
        // Gone for good, from the server too: no Undo (found in the eighteenth review: unasked).
        .asks(),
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
            let account = contact_account(s, None, account.as_deref());
            s.create_card(account.as_deref(), card)
        }).on_shown_account()
        .on_open_message()
        // The sender's address, as `contact.create`.
        .asks()
        .params(r#"{"key"?: string (the message open)}"#)
        .when(has_reading),
        CommandSpec::new("calendar.openShared", "Open shared calendar", "Calendar", |s, v| s.open_shared_calendars(p::str(v, "account"), p::req_str(v, "email")?)).on_shown_account()
            .params(r#"{"email": string (whose calendar; several as in a recipient box), "account"?: string (an Exchange account, or one whose CalDAV server schedules: their free/busy time; else the first)}"#),
        CommandSpec::new("calendar.closeShared", "Close shared calendar", "Calendar", |s, v| s.close_shared_calendar(p::req_str(v, "email")?))
            .params(r#"{"email": string}"#)
            // It leaves its groups too, and a group left with no one goes: with no Undo, as
            // `calendar.groupDelete` (found in the twenty-sixth review).
            .asks(),
        // Calendar groups (issue #140), as Outlook's.
        CommandSpec::new("calendar.groupCreate", "New calendar group", "Calendar › Calendar groups", |s, v| {
            s.calendar_group_create(p::str(v, "account"), p::req_str(v, "name")?, p::req_str(v, "members")?)
        }).on_shown_account()
        .params(r#"{"name": string, "members": string (addresses, as in a recipient box; added to a group of that name), "account"?: string}"#),
        CommandSpec::new("calendar.groupDelete", "Delete calendar group", "Calendar › Calendar groups", |s, v| {
            s.calendar_group_delete(p::str(v, "account"), p::req_str(v, "name")?)
        }).on_shown_account()
        .params(r#"{"name": string, "account"?: string}"#)
        // What the user set up, gone with no Undo (found in the twenty-sixth review: unasked).
        .asks(),
        CommandSpec::new("calendar.groupShow", "Show or hide a calendar group", "Calendar › Calendar groups", |s, v| {
            s.calendar_group_show(p::str(v, "account"), p::req_str(v, "name")?, p::bool(v, "shown").unwrap_or(true))
        }).on_shown_account()
        .params(r#"{"name": string, "shown"?: bool (default true), "account"?: string}"#),
        CommandSpec::new("calendar.subscribe", "Subscribe to a calendar", "Calendar", |s, v| {
            s.subscribe_calendar(p::str(v, "account"), p::req_str(v, "url")?, p::str(v, "name"))
        }).on_shown_account()
        .params(r#"{"url": string (an iCal or webcal:// link), "name"?: string, "account"?: string (else the one on screen)}"#)
        .asks(),
        CommandSpec::new("calendar.unsubscribe", "Remove a subscribed calendar", "Calendar", |s, v| s.unsubscribe_calendar(p::req_str(v, "calendar")?))
            .params(r#"{"calendar": string (its id, or its link)}"#)
            // As `calendar.groupDelete`: its link may be known nowhere else.
            .asks(),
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
        }).agents_free(READS)
        .params(r#"{"query"?: string}"#),
        CommandSpec::new("note.create", "New note", "Notes", |s, v| {
            let color = p::u64(v, "color").and_then(|c| u8::try_from(c).ok());
            s.create_note(p::str(v, "account"), p::str(v, "text").unwrap_or(""), color)
        }).on_shown_account()
        .params(r#"{"text"?: string, "color"?: 0|1|2|3|4 (blue, green, pink, yellow, white), "account"?: string}"#),
        CommandSpec::new("note.update", "Edit note", "Notes", |s, v| {
            let color = p::u64(v, "color").and_then(|c| u8::try_from(c).ok());
            s.update_note(p::req_str(v, "uid")?, p::str(v, "text"), color)
        })
        .params(r#"{"uid": string, "text"?: string, "color"?: 0|1|2|3|4}"#)
        // What the user wrote replaced or cleared, with no Undo (found in the twenty-second review).
        .asks(),
        CommandSpec::new("note.delete", "Delete note", "Notes", |s, v| s.delete_note(p::req_str(v, "uid")?))
            .params(r#"{"uid": string}"#)
            // As `contact.delete`.
            .asks(),
        CommandSpec::new("note.saveFile", "Save note's file", "Notes", save_note_file)
            .params(r#"{"uid": string, "index": number (its place among the note's files), "path": string, "open"?: bool (saved to be opened by another app: never a file that runs code)}"#)
            .asks(),
    ]
}

impl Session {
    /// The addresses `command` (`contact.create`, `contact.update`, `contact.fromMessage`) with
    /// `params` would put on a card that it hasn't now, and the card's name: a card's addresses
    /// count as people the user writes to, so mail to or from one that imitates another's isn't
    /// held or warned of, and it's offered first as they type (found in the eighteenth review:
    /// an agent's card for a lookalike domain silenced the checks). `None`: none.
    pub fn contact_addresses_added(&self, command: &str, params: &Value) -> Option<(String, Vec<String>)> {
        let (before, after) = match command {
            "contact.create" => (Vec::new(), card_from(params, mailcraft_model::vcard::Card::default()).ok()?),
            "contact.update" => {
                let current = self.find_person(params.get("uid").and_then(Value::as_str)?)?.card.clone();
                (current.emails.iter().map(|e| e.value.trim().to_ascii_lowercase()).collect(), card_from(params, current).ok()?)
            }
            "contact.fromMessage" => {
                let from = self.reading.as_ref()?.parsed.as_ref()?.from.clone();
                let email = from.email.trim().to_ascii_lowercase();
                let known = self.people(&email).iter().any(|x| x.card.emails.iter().any(|e| e.value.eq_ignore_ascii_case(&email)));
                let name = if from.name.trim().is_empty() { email.clone() } else { from.name.clone() };
                return (!known && !email.is_empty()).then(|| (name, vec![email]));
            }
            _ => return None,
        };
        let mut added: Vec<String> = Vec::new();
        for e in &after.emails {
            let e = e.value.trim().to_ascii_lowercase();
            if !e.is_empty() && !before.contains(&e) && !added.contains(&e) {
                added.push(e);
            }
        }
        (!added.is_empty()).then(|| (after.display(), added))
    }
}

/// The user organizes this event and it has guests to tell.
pub(super) fn organized_by_me(s: &Session, e: &mailcraft_model::ical::CalEvent) -> bool {
    !e.attendees.is_empty() && s.organizes(e)
}

/// The meeting a forward or a delegation passes on: whose invitation or copy (`account`, when
/// named), its uid (the open invitation's when not named), and the occurrence named.
fn passed_meeting<'a>(s: &Session, v: &'a Value) -> Result<(Option<&'a str>, String, Option<i64>), CmdError> {
    let uid = match p::str(v, "uid") {
        Some(u) => u.to_string(),
        None => {
            // For what it checks before an agent's is asked about, which nothing looked at yet.
            open_is(s, v)?;
            s.invited_to()?
        }
    };
    Ok((p::str(v, "account"), uid, v.get("occurrence").and_then(Value::as_i64)))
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
    s.find_event(uid).is_some_and(|(_, e)| e.event.repeats())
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
/// never a program, and the system is told it came from elsewhere.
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

/// The account a new contact goes to: `named`; else `from`'s or the one shown, or the one whose
/// address book is listed when theirs isn't ([`Session::account_for_contact`]).
fn contact_account(s: &Session, named: Option<&str>, from: Option<&str>) -> Option<String> {
    match named {
        Some(a) => Some(a.to_string()),
        None => s.account_or_shown(from).ok().map(|a| s.account_for_contact(a)),
    }
}

/// The module `name` names.
fn module_named(v: &Value) -> Result<crate::Module, CmdError> {
    match p::req_str(v, "name")? {
        "mail" => Ok(crate::Module::Mail),
        "calendar" => Ok(crate::Module::Calendar),
        "people" => Ok(crate::Module::People),
        "notes" => Ok(crate::Module::Notes),
        "tasks" => Ok(crate::Module::Tasks),
        other => Err(CmdError::Params(format!("unknown module `{other}`"))),
    }
}
