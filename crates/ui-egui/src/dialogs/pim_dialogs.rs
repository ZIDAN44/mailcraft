//! The event, task and contact forms.

use crate::menus::Choices as _;
use egui::{Color32, Margin, RichText, Sense, Ui, vec2};
use mailcraft_engine::Session;
use mailcraft_engine::model::dates;
use serde_json::{Value, json};

use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};
use crate::{Action, widgets};

pub mod calendars;
mod contact;
mod date_pick;
pub(crate) mod follow_up;
mod form;
mod guests;
mod labels;
mod meeting;
mod online_meeting;
pub(crate) use online_meeting::labels as meeting_labels;
mod pattern;
mod reading;
mod reminders;
pub(crate) use date_pick::{date_field, pattern as date_pattern, set_today};
#[cfg(test)]
pub(crate) use labels::{CONTACT_FORM_LABELS, ICON_FORM_LABELS, LABEL_W_MAX};
pub(crate) use labels::{ICON_W, label_column};
pub(crate) use pattern::form_day as pattern_day;
mod repeat;
mod showing;
mod snooze;
mod task;
pub(crate) use contact::picture_for_contact;
pub use contact::{ContactForm, contact};
pub use follow_up::{FollowUpForm, follow_up};
use form::{
    CHOICE_W, FIELD_H, NOTES_MAX_H, area, field, footer_rule, form_header, form_header_photo, form_row, link_label, note_lines, notes, title_field,
};
pub use guests::{Guest, NameAsk};
pub use meeting::{CancelForm, PassForm, Passing, ProposeForm, WaitingForm, cancel, copy_dragged, pass, propose, waiting};
pub use online_meeting::MeetingState;
#[cfg(test)]
pub(crate) use online_meeting::{add as online_meeting_add, remove as online_meeting_remove};
pub use repeat::Repeat;
use repeat::repeat_row;
use showing::writable_calendars;
pub(crate) use snooze::subject_of;
pub use snooze::{SnoozeForm, snooze};
use task::category_chips;
pub use task::{TaskForm, status_label, task};

/// A new event's reminder (Outlook's default for appointments).
pub const DEFAULT_REMINDER: i64 = 15;
/// The reminders offered, in minutes before the start (Outlook's list).
pub const REMINDER_CHOICES: [i64; 18] = [0, 5, 10, 15, 30, 60, 120, 180, 240, 480, 720, 1080, 1440, 2880, 4320, 5760, 10080, 20160];

/// A reminder as the list shows it: `None`, `15 minutes`, `2 hours`, `1 day`, `2 weeks`.
pub fn reminder_label(m: Option<i64>) -> String {
    match m {
        None => tl!("None").to_string(),
        Some(m) if m >= 10080 && m % 10080 == 0 => {
            if m == 10080 {
                tl!("1 week").to_string()
            } else {
                tf!("{n} weeks", n = m / 10080)
            }
        }
        Some(m) if m >= 1440 && m % 1440 == 0 => {
            if m == 1440 {
                tl!("1 day").to_string()
            } else {
                tf!("{n} days", n = m / 1440)
            }
        }
        Some(m) if m >= 60 && m % 60 == 0 => {
            if m == 60 {
                tl!("1 hour").to_string()
            } else {
                tf!("{n} hours", n = m / 60)
            }
        }
        Some(m) => {
            if m == 1 {
                tl!("1 minute").to_string()
            } else {
                tf!("{n} minutes", n = m)
            }
        }
    }
}

/// An event being added or edited.
#[derive(Clone, Debug, Default)]
pub struct EventForm {
    /// `None`: a new event.
    pub uid: Option<String>,
    /// The occurrence opened (its start), for deleting just that one.
    pub occurrence: Option<i64>,
    pub recurring: bool,
    /// Opened as that occurrence on its own (issue #241): saved, deleted and answered, it alone.
    pub this_occurrence: bool,
    /// The calendars that can take it: (account, calendar id, name).
    pub calendars: Vec<(String, String, String)>,
    pub calendar: usize,
    /// The calendar an event opened was in (`None`: a new one): another picked moves it there
    /// (issue #279).
    pub calendar_was: Option<String>,
    pub summary: String,
    pub location: String,
    pub description: String,
    /// Local `YYYY-MM-DD`, and times as typed (shown on the clock File › Options sets).
    pub date: String,
    pub start: String,
    pub end_date: String,
    pub end: String,
    pub all_day: bool,
    /// Its times are shown on a 12-hour clock (File › Options).
    pub hours12: bool,
    /// Its days are shown and typed in this order (File › Options › Dates, issue #162).
    pub dates: dates::DateOrder,
    pub repeat: Repeat,
    /// How it repeats, when the form can show the rule (issue #103): sent in place of `repeat`.
    pub pattern: Option<mailcraft_engine::model::ical::Pattern>,
    /// The series' last day as typed (`YYYY-MM-DD`).
    pub until_text: String,
    /// Its length in minutes, from its start and end as typed: a new start keeps it (issue #103).
    pub length: Option<i64>,
    /// Its reminder, in minutes before it starts (`None`: none).
    pub reminder: Option<i64>,
    /// Its other reminders (issue #224: Google's calendar gives an event several), the earliest
    /// first.
    pub more_reminders: Vec<i64>,
    /// The accounts whose calendars keep one reminder an event (Exchange's).
    pub one_reminder: Vec<String>,
    /// Who sees what of it, and how it shows its time (issue #32).
    pub privacy: mailcraft_engine::model::ical::Privacy,
    pub show_as: mailcraft_engine::model::ical::ShowAs,
    pub organizer: Option<String>,
    /// Its guests and their answers, as it was opened.
    pub attendees: Vec<Guest>,
    /// The guests, as typed (`Name <address>, …`): editable on the user's own events.
    pub guests: String,
    /// Their box: the people suggested as a name is typed (issue #253).
    pub guest_box: crate::look::people_box::PeopleBox,
    /// Names Check Names found several people for, to pick from; and the directory's answers it
    /// waits for, when it waits.
    pub name_asks: Vec<NameAsk>,
    pub names_pending: Option<u64>,
    /// The addresses (lower case) of the rooms and equipment among its guests as it was opened
    /// (issue #293).
    pub rooms: Vec<String>,
    /// The addresses invited as optional, in a copy of a meeting (issue #539).
    pub optional: Vec<String>,
    /// The user can change the guests (a new event, or one they organize).
    pub can_invite: bool,
    /// The user was invited and hasn't answered.
    pub needs_reply: bool,
    /// The user's answer among its guests (`ACCEPTED`, `NEEDS-ACTION`…; empty: not a guest).
    pub my_answer: String,
    /// The user's own place among its guests (their address there; empty: not a guest).
    pub my_place: String,
    /// The account whose copy it is (empty: a new one), named to the commands: two of the
    /// user's accounts may each have one, one organizing it, the other invited (issue #429).
    pub account: String,
    /// Someone else's meeting the user is a guest of, as the engine has it
    /// (`Session::guest_in`): only what's theirs changes ([`EventForm::is_guest`]).
    pub guest: bool,
    /// A meeting that can be forwarded: someone else's, which they let be (issue #234), or the
    /// user's own (issue #518).
    pub can_forward: bool,
    /// Someone else's meeting the user is a guest of, whose organizer takes proposals of a new
    /// time (issue #519).
    pub can_propose: bool,
    /// Someone else's meeting the user is a guest of: their place can be handed on (issue #254).
    pub can_delegate: bool,
    /// The user's own meeting with guests, whose cancellation MailCraft sends: deleting it asks
    /// how they're told (issue #235). Exchange, through Graph, sends its own.
    pub asks_cancel: bool,
    pub read_only: bool,
    /// Shown to read (issue #429): a meeting opens so, as Outlook opens one; Edit (or a
    /// double-click) opens the form.
    pub reading: bool,
    /// Its categories, and every category there is (name, colour) to pick from.
    pub categories: Vec<String>,
    pub all_categories: Vec<(String, u8)>,
    /// The web addresses in its place and notes, and the one that joins it online (Teams, Zoom…):
    /// shown as links to open, as the notes box can't open them.
    pub links: Vec<String>,
    pub join: Option<String>,
    /// The notes shown to read, their links to open, rather than in the box that edits them:
    /// an invitation's (issue #1), or any with links.
    pub reading_notes: bool,
    /// Its online meeting (issue #25): the rooms to add, and what Save asks.
    pub meeting: MeetingState,
    /// The Scheduling Assistant opened (issue #277), in the form's place (issue #525); the guests and day whose times were asked
    /// for last; what Next free time said.
    pub assist: bool,
    pub assist_asked: Option<(String, i64)>,
    pub assist_note: Option<String>,
    pub error: Option<String>,
}

fn local_date(t: i64, s: &Session) -> String {
    dates::day_string(s.clock.local_day(t))
}

/// A local time as its box shows it, on the clock File › Options sets (gap 9).
fn local_time(t: i64, s: &Session) -> String {
    let c = dates::civil(t, &s.clock);
    crate::i18n::time_box(c.hour, c.minute, s.clock.style)
}

/// A time as typed, as the commands take it (`HH:MM`); one that doesn't read is passed on as
/// typed, for the command to refuse.
pub(crate) fn time_param(typed: &str) -> String {
    crate::i18n::read_time(typed).map_or_else(|| typed.trim().to_string(), |(h, m)| format!("{h:02}:{m:02}"))
}

/// A box to type a time in, `hour` o'clock shown in it while it's empty: wide enough for
/// `12:30 PM` on a 12-hour clock.
fn time_field(ui: &mut Ui, value: &mut String, hour: u32, hours12: bool) -> egui::Response {
    time_field_hinted(ui, value, (hour, 0), dates::DateStyle { hours12, ..dates::DateStyle::default() })
}

/// A box to type a time in, `(hour, minute)` shown in it while it's empty, on `style`'s clock.
pub(crate) fn time_field_hinted(ui: &mut Ui, value: &mut String, (hour, minute): (u32, u32), style: dates::DateStyle) -> egui::Response {
    let hint = crate::i18n::time_box(hour, minute, style);
    field(ui, value, &hint, if style.hours12 { 96.0 } else { 70.0 })
}

impl EventForm {
    /// A new event at `at` (an hour long), or at the next full hour.
    pub fn new(s: &Session, at: Option<i64>) -> EventForm {
        let start = at.unwrap_or_else(|| (s.clock.now / 3600 + 1) * 3600);
        let calendars = writable_calendars(s, None);
        let current = s.current_account().map(|a| a.config.id.clone()).unwrap_or_default();
        // The account's default calendar (issue #30: the one chosen, else its own rather than a
        // colleague's listed first), as an event made without the form goes to.
        let default = s.pim.get(&current).and_then(|p| p.default_calendar()).map(|c| c.id.clone());
        EventForm {
            calendar: calendars
                .iter()
                .position(|c| c.0 == current && default.as_ref() == Some(&c.1))
                .or_else(|| calendars.iter().position(|c| c.0 == current))
                // The account's isn't listed (issue #496): the first other account's own.
                .or_else(|| calendars.iter().position(|c| s.pim.get(&c.0).and_then(|p| p.default_calendar()).is_some_and(|d| d.id == c.1)))
                .unwrap_or(0),
            calendars,
            date: local_date(start, s),
            start: local_time(start, s),
            end_date: local_date(start + 3600, s),
            end: local_time(start + 3600, s),
            hours12: s.clock.style.hours12,
            dates: s.clock.style.order,
            can_invite: true,
            can_forward: false,
            all_categories: all_categories(s, &[]),
            // As Outlook sets a new appointment's reminder.
            reminder: Some(DEFAULT_REMINDER),
            one_reminder: reminders::one_reminder(s),
            meeting: MeetingState::new(s, None),
            ..Default::default()
        }
    }

    /// A new event from `from` to `to` with `guests` invited, in `calendar` (account, id) when
    /// it can take one, else in that account's default: the Schedule view's (issue #141), for a
    /// time chosen across people's calendars; the calendar's, for half hours dragged over in it
    /// (issue #212).
    pub fn between(s: &Session, (from, to): (i64, i64), calendar: Option<(&str, &str)>, guests: &[String]) -> EventForm {
        let mut f = EventForm::new(s, Some(from));
        let to = to.max(from.saturating_add(60));
        f.end_date = local_date(to, s);
        f.end = local_time(to, s);
        if let Some((account, id)) = calendar {
            let default = s.pim.get(account).and_then(|p| p.default_calendar()).map(|c| c.id.clone());
            let at = |want: &str| f.calendars.iter().position(|(a, c, _)| a == account && c == want);
            if let Some(i) = at(id).or_else(|| default.as_deref().and_then(at)) {
                f.calendar = i;
            }
        }
        let guests: Vec<mailcraft_engine::model::EmailAddress> = guests.iter().map(|e| mailcraft_engine::model::EmailAddress::new("", e)).collect();
        f.guests = mailcraft_engine::model::addr::format_field(&guests);
        f
    }

    /// An existing event, opened at one of its occurrences: a series as a whole. `account`'s
    /// copy, when it has one (the first account's with it otherwise).
    pub fn open(s: &Session, account: Option<&str>, uid: &str, occurrence: i64) -> Option<EventForm> {
        let e = &s.find_event_in(account, uid)?.1.event;
        EventForm::of(s, account, uid, occurrence, e, false)
    }

    /// One occurrence of a series, opened on its own (issue #241, as Outlook's "this
    /// occurrence"): its own time and details, and no repeat of its own.
    pub fn open_occurrence(s: &Session, account: Option<&str>, uid: &str, at: i64) -> Option<EventForm> {
        let e = s.occurrence_event_in(account, uid, at)?;
        EventForm::of(s, account, uid, at, &e, true)
    }

    /// The form for `e`, the event `uid` (its series, or its occurrence `occurrence` alone).
    fn of(
        s: &Session,
        account: Option<&str>,
        uid: &str,
        occurrence: i64,
        e: &mailcraft_engine::model::ical::CalEvent,
        this_occurrence: bool,
    ) -> Option<EventForm> {
        let (account, stored) = s.find_event_in(account, uid)?;
        let calendars = writable_calendars(s, Some(&stored.calendar));
        let read_only = s.pim.get(account).is_some_and(|p| p.calendars.iter().any(|c| c.id == stored.calendar && c.read_only));
        // A recurring event is edited as a series: its first occurrence's dates.
        let (start, end) = if e.all_day { (s.clock.utc(e.start), s.clock.utc(e.end - 86_400)) } else { (e.start, e.end) };
        let mine = my_addresses(s);
        // A guest of it in this account (issue #429), whichever of the user's accounts organizes
        // it; their answer is this account's.
        let guest = s.guest_in(account, e);
        let here: Vec<String> = s
            .account(account)
            .map(|a| a.config.addresses().chain([a.config.username.as_str()]).map(|x| x.trim().to_ascii_lowercase()).collect())
            .unwrap_or_default();
        // As an address is written in a recipient box (a name with a comma quoted), so that the
        // guests read back as they were.
        let written = |a: &mailcraft_engine::model::ical::Attendee| mailcraft_engine::model::EmailAddress::new(&a.name, &a.email).to_string();
        let shown = |a: &mailcraft_engine::model::ical::Attendee| if a.name.is_empty() { a.email.clone() } else { a.name.clone() };
        let links = e.links();
        let pattern = e.rrule.as_deref().and_then(|r| mailcraft_engine::model::ical::Pattern::read(r, s.clock.local_day(start)));
        let reminders = mailcraft_engine::model::ical::reminders_minutes(e);
        let until_text = match pattern.as_ref().map(|p| p.end) {
            Some(mailcraft_engine::model::ical::PatternEnd::Until(d)) => dates::day_string(d),
            _ => String::new(),
        };
        Some(EventForm {
            uid: Some(uid.to_string()),
            occurrence: Some(occurrence),
            recurring: e.rrule.is_some(),
            this_occurrence,
            calendar: calendars.iter().position(|c| c.0 == account && c.1 == stored.calendar).unwrap_or(0),
            calendar_was: Some(stored.calendar.clone()),
            calendars,
            summary: e.summary.clone(),
            location: e.location.clone(),
            description: e.description.clone(),
            date: local_date(start, s),
            start: local_time(start, s),
            end_date: local_date(end, s),
            end: local_time(end, s),
            all_day: e.all_day,
            hours12: s.clock.style.hours12,
            dates: s.clock.style.order,
            reminder: reminders.first().copied(),
            more_reminders: reminders.get(1..).unwrap_or_default().to_vec(),
            one_reminder: reminders::one_reminder(s),
            privacy: mailcraft_engine::model::ical::privacy(e),
            show_as: mailcraft_engine::model::ical::show_as(e),
            repeat: pattern.as_ref().map_or_else(|| Repeat::from_rrule(e.rrule.as_deref()), pattern::repeat_of),
            pattern,
            until_text,
            length: None,
            organizer: e.organizer.as_ref().map(written),
            attendees: e
                .attendees
                .iter()
                .map(|a| {
                    let to = e.attendees.iter().find(|d| d.email.eq_ignore_ascii_case(&a.delegated_to)).filter(|d| !d.name.is_empty());
                    Guest {
                        name: shown(a),
                        email: a.email.clone(),
                        answer: a.partstat.clone(),
                        delegate: to.map_or_else(|| a.delegated_to.clone(), shown),
                        optional: a.optional,
                        cutype: a.cutype.clone(),
                    }
                })
                .collect(),
            // A guest's answer is this account's (another of the user's may be invited too).
            needs_reply: e
                .attendees
                .iter()
                .any(|a| (if guest { &here } else { &mine }).contains(&a.email.to_ascii_lowercase()) && a.partstat == "NEEDS-ACTION"),
            my_answer: reading::my_answer(if guest { &here } else { &mine }, e),
            my_place: reading::my_place(if guest { &here } else { &mine }, e),
            account: account.to_string(),
            guest,
            // A separator after the last, as after the others: each is a chip, none still being
            // typed (issue #378).
            guests: mailcraft_engine::model::addr::format_field(
                &e.attendees.iter().map(|a| mailcraft_engine::model::EmailAddress::new(&a.name, &a.email)).collect::<Vec<_>>(),
            ),
            rooms: e.attendees.iter().filter(|a| a.is_room()).map(|a| a.email.to_ascii_lowercase()).collect(),
            can_invite: !guest && e.organizer.as_ref().is_none_or(|o| mine.contains(&o.email.to_ascii_lowercase())),
            can_forward: if guest || e.organizer.as_ref().is_some_and(|o| !mine.contains(&o.email.to_ascii_lowercase())) {
                mailcraft_engine::forwarding_allowed(e)
            } else {
                e.organizer.is_some() && !e.attendees.is_empty()
            },
            can_propose: guest && mailcraft_engine::proposals_allowed(e),
            can_delegate: guest && e.attendees.iter().any(|a| here.contains(&a.email.to_ascii_lowercase())) && s.delegates_from(account),
            asks_cancel: !guest
                && e.organizer.as_ref().is_none_or(|o| mine.contains(&o.email.to_ascii_lowercase()))
                && !e.attendees.is_empty()
                && s.meeting_route(account, &e.uid) != mailcraft_engine::Route::Server,
            reading_notes: read_only || !links.is_empty(),
            links,
            join: s.join_link(e),
            meeting: MeetingState::new(s, Some(e)),
            read_only,
            // A meeting opens to read (issue #429): someone else's, or the user's own with guests;
            // so does one that can't be changed. An appointment of the user's own opens to its
            // form, as Outlook's does: it's mostly opened to be changed, and the form shows it all.
            // (Someone else's appointment, with no guests, in a calendar shared to change, is an
            // appointment: its form.)
            reading: read_only || guest || e.attendees.iter().any(|a| !mine.contains(&a.email.to_ascii_lowercase())),
            categories: e.categories.clone(),
            all_categories: all_categories(s, &e.categories),
            error: None,
            ..Default::default()
        })
    }

    /// What Save sends: a guest's own part alone (issue #429), the rest left as its organizer
    /// has it; else the whole form ([`EventForm::params`]).
    pub(crate) fn save_params(&self) -> Value {
        let mut p = self.changed_params();
        // The copy opened, of an event in two calendars (issue #569).
        if self.uid.is_some()
            && let Some(c) = &self.calendar_was
        {
            p["shownIn"] = json!(c);
        }
        p
    }

    fn changed_params(&self) -> Value {
        if self.is_guest() {
            let mut p = json!({
                "account": self.account,
                "uid": self.uid,
                "description": self.description,
                "reminders": self.reminder.into_iter().chain(self.more_reminders.iter().copied()).collect::<Vec<i64>>(),
                "categories": self.categories,
                "privacy": self.privacy.code(),
                "showAs": self.show_as.code(),
            });
            if self.this_occurrence {
                p["occurrence"] = json!(self.occurrence);
            }
            // Kept in another of its account's calendars (issue #279): the guest's to choose.
            if let Some(c) = self.calendar_moved() {
                p["calendar"] = json!(c);
            }
            return p;
        }
        let mut p = self.params();
        // Its guests as they were: not sent, so those a sync brought while it was open (a guest
        // put in from Outlook) stay; sent, they were taken off again (found reviewing #522).
        if self.uid.is_some()
            && !self.guests_changed()
            && let Some(o) = p.as_object_mut()
        {
            o.remove("attendees");
        }
        p
    }

    /// Whether the guests typed aren't those it opened with.
    fn guests_changed(&self) -> bool {
        let set = |l: Vec<String>| l.into_iter().map(|e| e.trim().to_ascii_lowercase()).collect::<std::collections::BTreeSet<_>>();
        let typed = mailcraft_engine::model::addr::parse_list(&self.guests).map(|l| set(l.into_iter().map(|a| a.email).collect()));
        typed.is_err() || typed.ok() != Some(set(self.attendees.iter().map(|g| g.email.clone()).collect()))
    }

    /// Another of its account's calendars picked for it, to move it to.
    fn calendar_moved(&self) -> Option<&str> {
        let was = self.calendar_was.as_ref()?;
        let (_, c, _) = self.calendars.get(self.calendar)?;
        (c != was && self.calendars.iter().any(|x| &x.1 == was)).then_some(c.as_str())
    }

    /// The whole form as the commands take it (printed as it is, compared with what's stored).
    pub(crate) fn params(&self) -> Value {
        let (start, end) = if self.all_day {
            (self.date.trim().to_string(), self.end_date.trim().to_string())
        } else {
            (format!("{}T{}", self.date.trim(), time_param(&self.start)), format!("{}T{}", self.end_date.trim(), time_param(&self.end)))
        };
        let mut p = json!({
            "summary": self.summary.trim(),
            "location": self.location.trim(),
            "description": self.description,
            "start": start,
            "end": end,
            "allDay": self.all_day,
            "repeat": pattern::repeat_param(self),
            "reminders": self.reminder.into_iter().chain(self.more_reminders.iter().copied()).collect::<Vec<i64>>(),
            "categories": self.categories,
            "privacy": self.privacy.code(),
            "showAs": self.show_as.code(),
        });
        if self.can_invite {
            p["attendees"] = json!(self.guests.trim());
            if !self.optional.is_empty() {
                p["optional"] = json!(self.optional.join(", "));
            }
        }
        online_meeting::param(self, &mut p);
        // That occurrence alone: no rule of its own to say.
        if self.this_occurrence
            && let Some(at) = self.occurrence
        {
            p["occurrence"] = json!(at);
            if let Some(o) = p.as_object_mut() {
                o.remove("repeat");
            }
        }
        match &self.uid {
            Some(u) => {
                p["uid"] = json!(u);
                p["account"] = json!(self.account);
                // Another of its account's calendars picked: moved there (issue #279).
                if let Some(c) = self.calendar_moved() {
                    p["calendar"] = json!(c);
                }
            }
            None => {
                if let Some((a, c, _)) = self.calendars.get(self.calendar) {
                    p["account"] = json!(a);
                    p["calendar"] = json!(c);
                }
            }
        }
        p
    }
}

/// The user's addresses, in lower case: each account's, its aliases too, and its user name when
/// that's an address (as the engine's `Session::organizes` and `guest_in` take them, issue #429).
pub(crate) fn my_addresses(s: &Session) -> Vec<String> {
    s.accounts
        .iter()
        .flat_map(|a| a.config.addresses().chain([a.config.username.as_str()]))
        .map(|x| x.trim().to_ascii_lowercase())
        .filter(|x| x.contains('@'))
        .collect()
}

/// The categories to pick from (name, colour): the ones made in MailCraft, and any an event
/// already has from elsewhere.
fn all_categories(s: &Session, has: &[String]) -> Vec<(String, u8)> {
    let mut out: Vec<(String, u8)> = s.prefs.categories.iter().map(|c| (c.name.clone(), c.color)).collect();
    for c in has {
        if !out.iter().any(|(n, _)| n.eq_ignore_ascii_case(c)) {
            out.push((c.clone(), s.category_color_of(c)));
        }
    }
    out
}

fn partstat_label(p: &str) -> &'static str {
    match p {
        "ACCEPTED" => "Accepted",
        "DECLINED" => "Declined",
        "TENTATIVE" => "Tentative",
        "DELEGATED" => "Delegated",
        _ => "No answer yet",
    }
}

/// A date and time as typed, in minutes on the local clock (`None`: not one yet). An all-day
/// event's is its date's midnight.
pub(crate) fn typed_moment(date: &str, time: &str, all_day: bool) -> Option<i64> {
    let day = pattern::form_day(date)?;
    let (h, m) = if all_day { (0, 0) } else { crate::i18n::read_time(time)? };
    Some(day.saturating_mul(1440).saturating_add(i64::from(h) * 60 + i64::from(m)))
}

/// The end keeps the event's length when its start is changed (issue #103): moving a half-hour
/// meeting by half an hour left it no time, or an hour. `before`: the start before this frame's
/// typing. An end changed by hand gives it its new length.
pub(crate) fn end_follows_start(f: &mut EventForm, before: Option<i64>) {
    let start = typed_moment(&f.date, &f.start, f.all_day);
    let end = typed_moment(&f.end_date, &f.end, f.all_day);
    match (start, f.length) {
        (Some(s), Some(len)) if start != before => {
            let to = s.saturating_add(len);
            f.end_date = dates::day_string(to.div_euclid(1440));
            if !f.all_day {
                let minute = to.rem_euclid(1440);
                let style = dates::DateStyle { hours12: f.hours12, ..dates::DateStyle::default() };
                f.end = crate::i18n::time_box(u32::try_from(minute / 60).unwrap_or(0), u32::try_from(minute % 60).unwrap_or(0), style);
            }
        }
        _ => {
            if let (Some(s), Some(e)) = (start, end) {
                f.length = Some(e.saturating_sub(s));
            }
        }
    }
}

pub fn event(ui: &mut Ui, f: &mut EventForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    if f.reading {
        return reading::view(ui, s, t, f, acts);
    }
    ui.set_width(crate::dialogs::form_width(ui, crate::sizes::DIALOG_L));
    form_header(ui, t, Ok(Icon::Calendar), if f.uid.is_some() { "Event" } else { "New event" });
    // What's needed less in a toolbar over it (issue #429): Delete, Show as, the reminder,
    // Private, Print.
    reading::form_bar(ui, s, t, f, acts);
    // The Scheduling Assistant is a page of it, as a tab in Outlook (issue #525).
    if f.assist && f.can_invite && !f.read_only && !f.is_guest() && !f.all_day {
        guests::assistant_page(ui, s, t, f, acts);
        return form_buttons(ui, t, f, acts);
    }
    // An online meeting (Teams, Zoom…): Join, as Outlook has it, read-only calendar or not.
    if let Some(url) = f.join.clone() {
        if ui.add(egui::Button::new(RichText::new(tl!("Join meeting")).color(t.on_accent).strong()).fill(t.accent)).on_hover_text(&url).clicked() {
            acts.push(Action::OpenUrl(url));
        }
        ui.add_space(8.0);
    }
    // Someone else's meeting: its organizer's part read, the guest's own to change (issue #429).
    let guest = f.is_guest();
    ui.add_enabled_ui(!f.read_only, |ui| {
        if guest {
            reading::fixed_rows(ui, s, t, f);
        } else {
            when_rows(ui, t, f);
        }
        reminders::more_rows(ui, t, f);
        if !guest {
            guests::location_row(ui, s, t, f, acts);
            online_meeting::row(ui, f, t, acts);
        }
        // Categories colour it in the calendar (Outlook's Categorize on an appointment).
        if !f.all_categories.is_empty() {
            form_row(ui, t, true, Some(Icon::Tag), "Categories", |ui| {
                category_chips(ui, t, &f.all_categories, &mut f.categories);
            });
        }
        if f.can_invite {
            guests::row(ui, t, f, acts);
            guests::scheduling(ui, s, t, f, acts);
        }
        // A guest's too: which of their calendars keeps it is theirs (issue #279).
        showing::calendar_row(ui, s, t, f);
    });
    event_rest(ui, s, t, f, acts)
}

/// The form's title, when it is on one line (issue #429: its date, both times and All day, the
/// end's day too when it ends on another; an all-day one's first and last days), and how it
/// repeats.
fn when_rows(ui: &mut Ui, t: &Tokens, f: &mut EventForm) {
    title_field(ui, &mut f.summary);
    when_row(ui, t, f);
    // One occurrence on its own has no repeat of its own (issue #241).
    if !f.this_occurrence {
        repeat_row(ui, t, "event-repeat", &mut f.repeat);
        pattern::follow_choice(f, date_pick::first_day(ui.ctx()));
        pattern::rows(ui, t, f);
    }
}

/// When it is, on one line.
fn when_row(ui: &mut Ui, t: &Tokens, f: &mut EventForm) {
    let start_before = typed_moment(&f.date, &f.start, f.all_day);
    // Its end's day once it ends on another, or doesn't end after it starts (an end typed
    // before the start: its day is what's wrong, or what's meant).
    let end_day = match (start_before, typed_moment(&f.end_date, &f.end, f.all_day)) {
        _ if f.all_day => true,
        (Some(s), Some(e)) => f.end_date.trim() != f.date.trim() || e <= s,
        _ => f.end_date.trim() != f.date.trim(),
    };
    form_row(ui, t, true, Some(Icon::Clock), "When", |ui| {
        let layout = crate::bidi::row_from_start(egui::Align::Center).with_main_wrap(true);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), FIELD_H), layout, |ui| {
            date_pick::date_field(ui, t, "event-start", &mut f.date, f.dates, None);
            if !f.all_day {
                time_field(ui, &mut f.start, 9, f.hours12);
            }
            ui.label(RichText::new("–").color(t.dim));
            if !f.all_day {
                time_field(ui, &mut f.end, 10, f.hours12);
            }
            if end_day {
                date_pick::date_field(ui, t, "event-end", &mut f.end_date, f.dates, None);
            }
            ui.add_space(6.0);
            ui.checkbox(&mut f.all_day, tl!("All day"));
        });
    });
    end_follows_start(f, start_before);
}

/// The form under its fields: the guests by their answers, the notes, the answer, what else can
/// be done with it, and its buttons. Whether it stays open.
fn event_rest(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) -> bool {
    // Its guests by their answers, above the notes (issue #384): read, so not dimmed with the
    // fields of a calendar that can't be changed.
    guests::answers(ui, s, t, f);
    ui.add_enabled_ui(!f.read_only, |ui| {
        if !f.reading_notes {
            // Tall notes scroll in their box: the dialog keeps its buttons on screen.
            egui::ScrollArea::vertical().id_salt("event-notes").max_height(NOTES_MAX_H).show(ui, |ui| {
                area(ui, &mut f.description, tl!("Notes"), 4);
            });
        }
    });
    if f.reading_notes {
        ui.add_space(4.0);
        notes(ui, t, &f.description, acts);
        // As tall as the answer's buttons under it (a small one was half their height, #428).
        if !f.read_only && ui.button(tl!("Edit notes")).clicked() {
            f.reading_notes = false;
        }
    }
    // The notes' links, to open (the box above only edits them): a Teams invitation's "Join the
    // meeting now", a document, a dial-in page.
    if !f.links.is_empty() && !f.reading_notes {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tl!("Links:")).color(t.dim).small());
            for url in &f.links {
                if ui.link(RichText::new(link_label(url, 48)).small()).on_hover_text(url).clicked() {
                    acts.push(Action::OpenUrl(url.clone()));
                }
            }
        });
    }
    if f.recurring {
        ui.add_space(4.0);
        ui.label(RichText::new(tl!("Changes apply to every occurrence.")).color(t.faint).small());
    } else if f.this_occurrence {
        ui.add_space(4.0);
        ui.label(RichText::new(tl!("Changes apply to this occurrence alone.")).color(t.faint).small());
    }
    // With guests, the organizer heads their list above.
    if let Some(o) = f.organizer.as_ref().filter(|_| f.attendees.is_empty()) {
        ui.add_space(4.0);
        ui.label(RichText::new(tf!("Organizer: {name}", name = o)).color(t.dim).small());
    }
    // A guest's answer, as it stands, can be changed (issue #429): not only while there's none.
    // Not in a calendar the user may only read: a colleague's copy isn't theirs to answer in.
    if (f.needs_reply || (f.is_guest() && !f.my_answer.is_empty()))
        && !f.read_only
        && let Some(uid) = &f.uid
    {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let said = if f.needs_reply { tl!("Your answer:") } else { reading::answer_text(&f.my_answer) };
            ui.label(RichText::new(said).color(t.text));
            for (label, code) in [("Accept", "accepted"), ("Tentative", "tentative"), ("Decline", "declined")] {
                if ui.button(tl!(label)).clicked() {
                    let mut p = json!({"account": f.account, "uid": uid, "answer": code});
                    if f.this_occurrence {
                        p["occurrence"] = json!(f.occurrence);
                    }
                    acts.push(Action::Submit("event.respond", p));
                }
            }
        });
    }
    // Forwarding someone else's meeting (issue #234) and delegating one's place (#254) are the
    // meeting's as it's read (issue #429: its toolbar and ⋯), where it opens; they were buttons
    // under each other here.
    form_buttons(ui, t, f, acts)
}

/// What went wrong saving it, and its buttons. Whether it stays open.
fn form_buttons(ui: &mut Ui, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) -> bool {
    if let Some(e) = &f.error {
        ui.add_space(6.0);
        crate::dialogs::field_error(ui, t, e);
    }
    footer_rule(ui, t);
    let mut keep = true;
    let (mut saved, mut cancel) = (false, false);
    // An invitation may come with no title, and a guest can't give it one: theirs saves without.
    let ready = !f.summary.trim().is_empty() || f.is_guest();
    let read_only = f.read_only;
    crate::dialogs::button_row(ui, |ui| {
        cancel = widgets::secondary(ui, if read_only { "Close" } else { "Cancel" }).clicked();
        saved = !read_only && widgets::primary_button(ui, "Save", t, ready).clicked();
    });
    if saved {
        f.error = None;
        acts.push(Action::Submit(if f.uid.is_some() { "event.update" } else { "event.create" }, f.save_params()));
    }
    if cancel {
        keep = false;
    }
    keep
}
