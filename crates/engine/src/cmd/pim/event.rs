//! An event as a command's params give it (the event form's fields).

use super::*;

/// The most guests a meeting is saved with: Exchange's three lists, each read up to 500.
const GUESTS_MAX: usize = 1500;

/// An event from command params, starting from `e` (what's not given stays).
pub(crate) fn event_from(s: &Session, v: &Value, mut e: mailcraft_model::ical::CalEvent) -> Result<mailcraft_model::ical::CalEvent, CmdError> {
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
        // As many as Exchange's lists are read with (500 each): cut to fewer, those past the cut
        // were taken off the meeting on the server too.
        if people.len() > GUESTS_MAX {
            return Err(CmdError::Params(format!("at most {GUESTS_MAX} guests")));
        }
        // Those of them invited as optional, for guests it hasn't yet.
        let optional: Vec<String> = p::str(v, "optional")
            .map(|l| mailcraft_model::addr::parse_list(l).map_err(|bad| CmdError::Params(format!("not an email address: {bad}"))))
            .transpose()?
            .unwrap_or_default()
            .into_iter()
            .map(|a| a.email.to_ascii_lowercase())
            .collect();
        let before = std::mem::take(&mut e.attendees);
        e.attendees = people
            .into_iter()
            .map(|a| {
                let known = before.iter().find(|b| b.email.eq_ignore_ascii_case(&a.email));
                // A room or equipment stays one; one a server listed is invited as one (issue
                // #293), for that server to answer for it.
                let cutype = known.map(|k| k.cutype.clone()).filter(|c| !c.is_empty()).or_else(|| s.room_kind(&a.email).map(str::to_string));
                mailcraft_model::ical::Attendee {
                    partstat: known.map_or_else(|| "NEEDS-ACTION".to_string(), |k| k.partstat.clone()),
                    rsvp: known.is_none_or(|k| k.rsvp),
                    cutype: cutype.unwrap_or_default(),
                    // An optional guest stays one when the meeting is saved again (issue #429).
                    optional: known.map_or_else(|| optional.contains(&a.email.to_ascii_lowercase()), |k| k.optional),
                    role: known.map(|k| k.role.clone()).unwrap_or_default(),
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
        mailcraft_model::ical::choose_show_as(&mut e, show);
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
