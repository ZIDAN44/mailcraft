//! An event copied to a new one (issue #539), as Outlook's Ctrl+drag and Copy: the form of a new
//! event with everything filled in, its day and guests to change, nothing stored or sent until
//! it's saved. The user's own meeting keeps its guests, their answers begun again; someone
//! else's is an appointment of the user's own, inviting no one.

use super::*;
use mailcraft_engine::AgendaItem;

/// The form of a new event with what the open form `f` has in it, typed or stored: its
/// occurrence alone when that's what's open, else the series with how it repeats.
pub fn copied(s: &Session, f: &EventForm) -> EventForm {
    let new = EventForm::new(s, None);
    let mine = my_addresses(s);
    let own = f.can_invite && !f.is_guest();
    // Its own calendar when it takes new events, else where a new one goes.
    let calendar = f.calendars.get(f.calendar).and_then(|(a, c, _)| new.calendars.iter().position(|(b, d, _)| a == b && c == d));
    let guests: Vec<_> = mailcraft_engine::model::addr::parse_list(&f.guests)
        .unwrap_or_default()
        .into_iter()
        .filter(|a| own && !mine.contains(&a.email.to_ascii_lowercase()))
        .collect();
    let mut out = EventForm {
        calendar: calendar.unwrap_or(new.calendar),
        summary: f.summary.clone(),
        location: f.location.clone(),
        description: f.description.clone(),
        date: f.date.clone(),
        start: f.start.clone(),
        end_date: f.end_date.clone(),
        end: f.end.clone(),
        all_day: f.all_day,
        reminder: f.reminder,
        more_reminders: f.more_reminders.clone(),
        privacy: f.privacy,
        show_as: f.show_as,
        categories: f.categories.clone(),
        all_categories: f.all_categories.clone(),
        guests: mailcraft_engine::model::addr::format_field(&guests),
        rooms: if own { f.rooms.clone() } else { Vec::new() },
        optional: if own {
            f.attendees.iter().filter(|g| g.optional).map(|g| g.email.clone()).chain(f.optional.iter().cloned()).collect()
        } else {
            Vec::new()
        },
        links: f.links.clone(),
        join: f.join.clone(),
        ..new
    };
    if !f.this_occurrence {
        out.repeat = f.repeat.clone();
        out.pattern = f.pattern.clone();
        out.until_text = f.until_text.clone();
    }
    // An online meeting is the same room's; one not of the user's rooms stays in the notes.
    if own && let Some(url) = &f.meeting.current {
        out.meeting.current = Some(url.clone());
        out.meeting.change = out.meeting.rooms.iter().find(|r| r.url == *url).cloned().map(Some);
    }
    out
}

/// The menu item that turns the window of `f` into a copy of it: a new event, as it is there, what
/// was typed too; the event itself stays as it's stored.
pub(in super::super) fn item(ui: &mut Ui, s: &Session, f: &mut EventForm) {
    if ui.button(tl!("Copy to new event")).clicked() {
        *f = copied(s, f);
        ui.close();
    }
}

/// The form of a copy of the event `it`, dragged by `by` seconds with Ctrl held: of a repeating
/// one, the occurrence dragged alone, as a drag moves it.
pub fn dragged(s: &Session, it: &AgendaItem, by: i64) -> Option<EventForm> {
    let account = Some(it.account.as_str());
    let from = if it.recurring {
        EventForm::open_occurrence(s, account, &it.uid, it.occurrence)
    } else {
        EventForm::open(s, account, &it.uid, it.occurrence)
    }?;
    let mut f = copied(s, &from);
    if f.all_day {
        let days = by.div_euclid(86_400);
        let on = |d: &str| pattern::form_day(d).map(|n| dates::day_string(n.saturating_add(days)));
        (f.date, f.end_date) = (on(&f.date)?, on(&f.end_date)?);
    } else {
        let (start, end) = (it.start.saturating_add(by), it.end.saturating_add(by));
        (f.date, f.start) = (local_date(start, s), local_time(start, s));
        (f.end_date, f.end) = (local_date(end, s), local_time(end, s));
    }
    Some(f)
}
