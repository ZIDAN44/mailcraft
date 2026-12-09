//! An event, a contact, a task, the people and the tasks listed, and the calendar's days on
//! paper (issue #329), as the open message is: a PDF, printed or saved. MailCraft's own words
//! are in the window's language ([`crate::PrintWords::word`]), its dates as MailCraft writes
//! them for text that leaves the window.

use mailcraft_model::dates;
use mailcraft_model::ical::{Attendee, CalEvent};
use mailcraft_model::pim::{TaskPriority, TaskStatus};
use mailcraft_model::vcard::Card;
use mailcraft_print as print;

use super::*;
use crate::AgendaItem;

/// The light grey a list's lines are drawn in, the shade of its heading, the grey of what's
/// said of something under it.
const LINE: [u8; 3] = [0xC8, 0xC8, 0xC8];
const SHADE: [u8; 3] = [0xEE, 0xEE, 0xEE];
const DIM: [u8; 3] = [0x5F, 0x5F, 0x5F];
/// Most people, tasks, guests or events one PDF lists (the rest are left out).
const MAX_ROWS: usize = 5_000;
/// The longest span of days the calendar prints.
pub(crate) const MAX_DAYS: i64 = 366;
/// The size of an event in a day's box, the days printed as the view shows them.
const SMALL: f32 = 8.0;

fn run(text: impl Into<String>) -> print::Run {
    print::Run { text: text.into(), ..Default::default() }
}

fn bold(text: impl Into<String>) -> print::Run {
    print::Run { bold: true, ..run(text) }
}

/// A cell of a list: these lines, a line under it.
fn cell(lines: Vec<Vec<print::Run>>) -> print::Cell {
    print::Cell {
        blocks: vec![print::Block::Text(lines)],
        padding: Some([3.0, 4.0, 3.0, 4.0]),
        borders: [None, None, Some(print::Line { width: 0.5, color: LINE }), None],
        ..Default::default()
    }
}

/// A table across the page, its columns from the right in a document that reads so.
fn table(mut rows: Vec<Vec<print::Cell>>, rtl: bool) -> print::Block {
    if rtl {
        rows.iter_mut().for_each(|r| r.reverse());
    }
    print::Block::Table(print::Table { rows, width: Some(print::Width::Percent(100.0)), ..Default::default() })
}

/// A list: its heading row, then a row for each.
fn list(heading: Vec<String>, rows: Vec<Vec<print::Run>>, rtl: bool) -> print::Block {
    let mut all: Vec<Vec<print::Cell>> = Vec::with_capacity(rows.len() + 1);
    all.push(heading.into_iter().map(|h| print::Cell { background: Some(SHADE), ..cell(vec![vec![bold(h)]]) }).collect());
    all.extend(rows.into_iter().map(|r| r.into_iter().map(|run| cell(vec![vec![run]])).collect()));
    table(all, rtl)
}

/// A name and an address as a header writes them: `Ann <ann@x>`, or the one there is.
fn who(name: &str, email: &str) -> String {
    match (name.trim(), email.trim()) {
        ("", e) => e.to_string(),
        (n, "") => n.to_string(),
        (n, e) => format!("{n} <{e}>"),
    }
}

/// The name in a template of a name and a value (`Organizer: {name}` → `Organizer`): filled
/// with nothing, without the colon and spaces it then ends with.
fn label_of(template: &str) -> String {
    let filled = crate::MailWords::fill(template, &[("name", ""), ("names", "")]);
    filled.trim().trim_end_matches([':', '：', '\u{A0}', ' ']).trim().to_string()
}

impl Session {
    /// A word of MailCraft's own, in the window's language.
    fn word(&self, english: &str) -> String {
        (self.mail_words.print.word)(english)
    }

    /// A local day as the reading pane writes one (`Mon 2026-11-30`), in the window's language.
    pub(super) fn print_day(&self, day: i64) -> String {
        (self.mail_words.date)(&dates::day_text(day, &self.clock))
    }

    /// A time of day (`09:30`, `9:30 AM`), in the window's language.
    pub(super) fn print_hm(&self, t: i64) -> String {
        (self.mail_words.date)(&dates::hm(t, &self.clock))
    }

    /// The PDF of a document of MailCraft's own, in the fonts the window gives.
    pub fn pdf_of(&self, doc: &print::Doc) -> Vec<u8> {
        let fallbacks: Vec<&[u8]> = self.print_fallbacks.iter().map(|f| (**f).as_ref()).collect();
        let fonts = self.print_fonts.as_ref().map(|(r, b)| print::Fonts { regular: r, bold: b.as_deref(), fallbacks: &fallbacks, typefaces: &[] });
        print::pdf(doc, fonts)
    }

    /// A document with this title, header (lines with nothing to say left out), text and
    /// blocks, in the window's language.
    fn print_doc(&self, title: &str, header: Vec<(String, String)>, body: &str, blocks: Vec<print::Block>) -> print::Doc {
        let w = &self.mail_words.print;
        print::Doc {
            title: if title.trim().is_empty() { self.word("(no title)") } else { title.to_string() },
            header: header.into_iter().filter(|(_, v)| !v.trim().is_empty()).collect(),
            cut: w.cut.clone(),
            body: body.to_string(),
            blocks,
            rtl: w.rtl,
            paper: self.print_paper,
            ..Default::default()
        }
    }

    /// How a rule repeats, in words, when it's one of the plain ones (`FREQ=WEEKLY`).
    fn repeats(&self, rule: Option<&str>) -> String {
        let freq = rule.and_then(|r| r.split(';').find_map(|p| p.trim().to_ascii_uppercase().strip_prefix("FREQ=").map(str::to_string)));
        match freq.as_deref() {
            Some("DAILY") => self.word("Every day"),
            Some("WEEKLY") => self.word("Every week"),
            Some("MONTHLY") => self.word("Every month"),
            Some("YEARLY") => self.word("Every year"),
            _ => String::new(),
        }
    }

    /// A guest with their answer: `Bo Lee <bo@x> · Accepted`.
    fn guest(&self, a: &Attendee, all: &[Attendee]) -> String {
        let mut name = who(&a.name, &a.email);
        if !a.delegated_to.is_empty() {
            let to =
                all.iter().find(|d| d.email.eq_ignore_ascii_case(&a.delegated_to)).map_or_else(|| a.delegated_to.clone(), |d| who(&d.name, &d.email));
            name = crate::MailWords::fill(&self.word("{name} (delegated to {delegate})"), &[("name", &name), ("delegate", &to)]);
        }
        let answer = match a.partstat.to_ascii_uppercase().as_str() {
            "ACCEPTED" => self.word("Accepted"),
            "TENTATIVE" => self.word("Tentative"),
            "DECLINED" => self.word("Declined"),
            "DELEGATED" => return name,
            _ => self.word("No answer yet"),
        };
        format!("{name} · {answer}")
    }

    /// An event's details as printed (issue #329): its title; when it starts and ends (its days,
    /// all day), how it repeats, where, who organises it and who's asked with each one's answer,
    /// its calendar and categories; then its notes. `v`, event.update's params: the event `uid`
    /// (its `occurrence` alone, with its own changes), with the fields given changed as its open
    /// form has them, unsaved (Outlook prints what the form shows); none, a new one of these fields.
    pub fn event_doc(&self, v: &Value) -> Result<print::Doc, CmdError> {
        let found = match p::str(v, "uid") {
            Some(uid) => Some((uid, self.find_event(uid).ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?)),
            None => None,
        };
        let base = match (found, p::i64(v, "occurrence")) {
            (Some((uid, _)), Some(at)) => {
                self.occurrence_event(uid, at).ok_or_else(|| CmdError::Params(format!("`{uid}` has no occurrence at {at}")))?
            }
            (Some((_, (_, stored))), None) => stored.event.clone(),
            (None, _) => CalEvent::default(),
        };
        let e = super::super::pim::event_from(self, v, base)?;
        // How it repeats: its own rule, else (an occurrence alone) its series'.
        let rule = e.rrule.clone().or_else(|| found.and_then(|(_, (_, stored))| stored.event.rrule.clone()));
        let account = p::str(v, "account").or(found.map(|(_, (a, _))| a));
        let calendar = p::str(v, "calendar").or(found.map(|(_, (_, stored))| stored.calendar.as_str()));
        let mut header = Vec::new();
        if e.all_day {
            // Its days, kept as UTC midnights.
            let first = e.start.div_euclid(86_400);
            let last = e.end.saturating_sub(1).div_euclid(86_400).max(first);
            let days = if last > first { format!("{} – {}", self.print_day(first), self.print_day(last)) } else { self.print_day(first) };
            header.push((self.word("All day"), days));
        } else {
            header.push((self.word("Starts"), self.mail_words.time(e.start, &self.clock)));
            header.push((self.word("Ends"), self.mail_words.time(e.end, &self.clock)));
        }
        header.push((self.word("Repeats"), self.repeats(rule.as_deref())));
        header.push((self.word("Location"), e.location.clone()));
        if let Some(o) = &e.organizer {
            header.push((label_of(&self.word("Organizer: {name}")), who(&o.name, &o.email)));
        }
        let guests: Vec<String> = e.attendees.iter().take(MAX_ROWS).map(|a| self.guest(a, &e.attendees)).collect();
        header.push((label_of(&self.word("Attendees: {names}")), guests.join("\n")));
        // Its calendar, by id or name (as event.update names one).
        let calendar = account
            .and_then(|a| self.pim.get(a))
            .and_then(|p| p.calendars.iter().find(|c| calendar.is_some_and(|x| c.id == x || c.name == x)))
            .map(|c| c.name.clone());
        // The calendar MailCraft names, in the window's language.
        let calendar = calendar.map(|c| if c == "Calendar" { self.word("Calendar") } else { c });
        header.push((self.word("Calendar"), calendar.unwrap_or_default()));
        header.push((self.word("Categories"), e.categories.join(", ")));
        Ok(self.print_doc(&e.summary, header, &e.description, Vec::new()))
    }

    /// What a contact's number is, as Outlook names it.
    fn phone_kind(&self, kind: &str) -> String {
        self.word(match kind {
            "work" | "voice" => "Business",
            "home" => "Home",
            "cell" | "mobile" => "Mobile",
            "fax" => "Fax",
            "pager" => "Pager",
            "" => "Phone",
            _ => "Other",
        })
    }

    /// A contact's details as printed (issue #329): their name; company and job title, their
    /// addresses, numbers, postal addresses and birthday; then the notes.
    /// `v`, contact.update's params: the contact `uid` with the fields given changed (unsaved);
    /// none, a new one of these fields.
    pub fn contact_doc(&self, v: &Value) -> Result<print::Doc, CmdError> {
        let base = match p::str(v, "uid") {
            Some(uid) => self.find_person(uid).ok_or_else(|| CmdError::Params(format!("no contact `{uid}`")))?.card.clone(),
            None => Card::default(),
        };
        let c = &super::super::pim::card_from(v, base)?;
        let mut header = vec![
            (self.word("Nickname"), c.nickname()),
            (self.word("Company"), c.org.clone()),
            (self.word("Department"), c.department.clone()),
            (self.word("Job title"), c.title.clone()),
            (self.word("Profession"), c.role()),
        ];
        header.extend(c.emails.iter().map(|e| (self.word("Email"), e.value.clone())));
        header.extend(c.phones.iter().map(|ph| (self.phone_kind(&ph.kind), ph.value.clone())));
        header.extend(c.urls().into_iter().map(|u| (self.word("Web page"), u.value)));
        header.extend(c.ims().into_iter().map(|u| (self.word("IM address"), u.value)));
        for a in c.addresses.iter().filter(|a| !a.is_empty()) {
            let kind = self.word(match a.kind.as_str() {
                "work" => "Business",
                "home" => "Home",
                _ => "Other",
            });
            let place = format!("{} {}", a.postcode.trim(), a.city.trim());
            let lines: Vec<&str> = [a.street.trim(), place.trim(), a.region.trim(), a.country.trim()].into_iter().filter(|x| !x.is_empty()).collect();
            header.push((kind, lines.join("\n")));
        }
        let birthday = mailcraft_model::vcard::birthday_of(&c.birthday).unwrap_or_else(|| c.birthday.clone());
        header.push((self.word("Birthday"), birthday));
        header.push((self.word("Anniversary"), c.anniversary()));
        header.push((self.word("Categories"), c.categories().join(", ")));
        Ok(self.print_doc(&c.display(), header, &c.note, Vec::new()))
    }

    /// People as a list, as printed (issue #329): each one's name, company, first address and
    /// first number; `uids` in their order, everyone when it's empty.
    pub fn people_doc(&self, uids: &[String]) -> print::Doc {
        let everyone = self.people("");
        let people: Vec<&Card> = if uids.is_empty() {
            everyone.iter().map(|p| p.card).collect()
        } else {
            uids.iter().filter_map(|u| everyone.iter().find(|p| &p.card.uid == u).map(|p| p.card)).collect()
        };
        let first = |v: &[mailcraft_model::vcard::Typed]| v.first().map(|x| x.value.clone()).unwrap_or_default();
        let rows =
            people.iter().take(MAX_ROWS).map(|c| vec![bold(c.display()), run(c.org.clone()), run(first(&c.emails)), run(first(&c.phones))]).collect();
        let heading = ["Name", "Company", "Email", "Phone"].map(|h| self.word(h)).to_vec();
        self.print_doc(&self.word("Contacts"), Vec::new(), "", vec![list(heading, rows, self.mail_words.print.rtl)])
    }

    fn status_word(&self, s: TaskStatus) -> String {
        self.word(match s {
            TaskStatus::NotStarted => "Not started",
            TaskStatus::InProgress => "In progress",
            TaskStatus::Completed => "Completed",
            TaskStatus::Waiting => "Waiting on someone else",
            TaskStatus::Deferred => "Deferred",
        })
    }

    fn priority_word(&self, p: TaskPriority) -> String {
        self.word(match p {
            TaskPriority::High => "High",
            TaskPriority::Normal => "Normal",
            TaskPriority::Low => "Low",
        })
    }

    /// A task's day (kept as its UTC midnight), as a day is written.
    fn task_day(&self, t: Option<i64>) -> String {
        t.map(|t| self.print_day(mailcraft_model::pim::task_day(t).div_euclid(86_400))).unwrap_or_default()
    }

    /// A task's details as printed (issue #329): its title; start and due dates, status (how far
    /// along, under way), priority, reminder, how it repeats and categories; then its notes.
    /// `v`, task.update's params: the task `uid` with the fields given changed as its open form
    /// has them (unsaved); none, a new one of these fields.
    pub fn task_doc(&self, v: &Value) -> Result<print::Doc, CmdError> {
        let base = match p::str(v, "uid") {
            Some(uid) => self.find_task(uid).ok_or_else(|| CmdError::Params(format!("no task `{uid}`")))?.task,
            None => mailcraft_model::pim::Task::default(),
        };
        let t = &super::super::tasks::task_from(self, v, base)?;
        let mut status = self.status_word(t.status);
        if t.status == TaskStatus::InProgress && t.percent > 0 {
            let done = crate::MailWords::fill(&self.word("{n}% complete"), &[("n", &t.percent.min(100).to_string())]);
            status = format!("{status} · {done}");
        }
        let header = vec![
            (self.word("Start date"), self.task_day(t.start)),
            (self.word("Due date"), self.task_day(t.due)),
            (self.word("Status"), status),
            (self.word("Priority"), self.priority_word(t.priority)),
            (self.word("Reminder"), t.reminder.map(|at| self.mail_words.time(at, &self.clock)).unwrap_or_default()),
            (self.word("Repeats"), self.repeats(t.rrule.as_deref())),
            (self.word("Categories"), t.categories.join(", ")),
        ];
        Ok(self.print_doc(&t.title, header, &t.notes, Vec::new()))
    }

    /// The task list as printed (issue #329): as it's listed, those a search finds (`query`) in
    /// the order chosen, done ones struck through, each with its due date, status, priority and
    /// categories.
    pub fn tasks_doc(&self, query: &str) -> print::Doc {
        let rows = self
            .tasks(query)
            .iter()
            .take(MAX_ROWS)
            .map(|l| {
                let t = l.task;
                let title = if t.title.trim().is_empty() { self.word("(no title)") } else { t.title.clone() };
                vec![
                    print::Run { strike: t.is_done(), ..run(title) },
                    run(self.task_day(t.due)),
                    run(self.status_word(t.status)),
                    run(self.priority_word(t.priority)),
                    run(t.categories.join(", ")),
                ]
            })
            .collect();
        let heading = ["Subject", "Due date", "Status", "Priority", "Categories"].map(|h| self.word(h)).to_vec();
        self.print_doc(&self.word("Tasks"), Vec::new(), "", vec![list(heading, rows, self.mail_words.print.rtl)])
    }

    /// The local days `from` up to `to` as printed (issue #329), as a list: each day with
    /// something on it, its events in order with their times and places (Outlook's Calendar
    /// Details). `shown`: as the views show them instead, a box for each day under its date,
    /// side by side (a day, a work week, a week) or a week to a row (a month).
    pub fn calendar_doc(&self, from: i64, to: i64, shown: bool) -> print::Doc {
        let to = to.clamp(from.saturating_add(1), from.saturating_add(MAX_DAYS));
        let items: Vec<AgendaItem> =
            self.agenda(self.local_midnight(from), self.local_midnight(to)).into_iter().filter(|i| !i.task).take(MAX_ROWS).collect();
        let title = if shown && to - from > 7 {
            // A month as it's shown: its name, as the month view's heading.
            let (year, month, _) = dates::civil_from_days(from + (to - from) / 2);
            let name = (self.mail_words.date)(dates::month_short(month));
            crate::MailWords::fill(&self.word("{month} {year}"), &[("month", &name), ("year", &year.to_string())])
        } else if to - from == 1 {
            self.print_day(from)
        } else {
            format!("{} – {}", self.print_day(from), self.print_day(to - 1))
        };
        // What's on a day: what starts before it ends and ends after it starts (a moment on it too).
        let on = |day: i64| -> Vec<&AgendaItem> {
            let (start, end) = (self.local_midnight(day), self.local_midnight(day + 1));
            items.iter().filter(|i| i.start < end && (i.end > start || i.start >= start)).collect()
        };
        let block = if shown { self.days_shown(from, to, &on) } else { self.days_listed(from, to, &on) };
        self.print_doc(&title, Vec::new(), "", vec![block])
    }

    pub(super) fn event_title(&self, i: &AgendaItem) -> String {
        if i.summary.trim().is_empty() { self.word("(no title)") } else { i.summary.clone() }
    }

    /// Each day with something on it: a heading, then its events, each its times beside its
    /// title and place.
    fn days_listed<'a>(&self, from: i64, to: i64, on: &dyn Fn(i64) -> Vec<&'a AgendaItem>) -> print::Block {
        let mut rows: Vec<Vec<print::Cell>> = Vec::new();
        for day in from..to {
            let events = on(day);
            if events.is_empty() {
                continue;
            }
            rows.push(vec![print::Cell { span: 2, background: Some(SHADE), ..cell(vec![vec![bold(self.print_day(day))]]) }]);
            for i in events {
                let when = if i.all_day { self.word("All day") } else { format!("{} – {}", self.print_hm(i.start), self.print_hm(i.end)) };
                let mut what = vec![vec![bold(self.event_title(i))]];
                if !i.location.trim().is_empty() {
                    what.push(vec![print::Run { color: Some(DIM), ..run(i.location.clone()) }]);
                }
                rows.push(vec![print::Cell { width: Some(print::Width::Pt(110.0)), ..cell(vec![vec![run(when)]]) }, cell(what)]);
            }
        }
        table(rows, self.mail_words.print.rtl)
    }

    /// The days as the views show them: a month's weeks a row each under the weekdays' names,
    /// each day a box with its date over its events; a day or a week with their hours
    /// ([`Session::days_with_hours`]).
    fn days_shown<'a>(&self, from: i64, to: i64, on: &dyn Fn(i64) -> Vec<&'a AgendaItem>) -> print::Block {
        let n = to - from;
        if n <= 7 {
            return self.days_with_hours(from, to, on);
        }
        let weeks = n > 7;
        let columns = if weeks { 7 } else { n.max(1) };
        // A week's box is as tall as the page has room for; a month's, a sixth of that.
        let tall = if weeks { 88.0 } else { 560.0 };
        // The month shown: its days in full, the days around it faint.
        let month = dates::civil_from_days(from + n / 2).1;
        let line = Some(print::Line { width: 0.5, color: LINE });
        let boxed = |lines: Vec<Vec<print::Run>>| print::Cell {
            blocks: vec![print::Block::Text(lines)],
            width: Some(print::Width::Percent(100.0 / columns as f32)),
            padding: Some([3.0, 3.0, 3.0, 3.0]),
            borders: [line; 4],
            ..Default::default()
        };
        let mut rows: Vec<Vec<print::Cell>> = Vec::new();
        if weeks {
            rows.push(
                (from..from + columns)
                    .map(|d| print::Cell { background: Some(SHADE), ..boxed(vec![vec![bold((self.mail_words.date)(dates::weekday_short(d)))]]) })
                    .collect(),
            );
        }
        for first in (from..to).step_by(usize::try_from(columns).unwrap_or(7)) {
            let mut row = Vec::new();
            for d in first..(first + columns).min(to) {
                let (_, m, day) = dates::civil_from_days(d);
                let heading = if weeks { day.to_string() } else { self.print_day(d) };
                let mut lines = vec![vec![print::Run { color: (weeks && m != month).then_some(DIM), ..bold(heading) }]];
                for i in on(d) {
                    let at = if i.all_day { String::new() } else { format!("{} ", self.print_hm(i.start)) };
                    lines.push(vec![
                        print::Run { size: Some(SMALL), color: Some(DIM), ..run(at) },
                        print::Run { size: Some(SMALL), ..run(self.event_title(i)) },
                    ]);
                }
                row.push(print::Cell { height: Some(tall), ..boxed(lines) });
            }
            rows.push(row);
        }
        table(rows, self.mail_words.print.rtl)
    }
}

/// The PDF of `doc` written to the params' `path`.
fn write(s: &Session, v: &Value, doc: &print::Doc) -> CmdResult {
    let path = p::req_str(v, "path")?;
    let bytes = s.pdf_of(doc);
    std::fs::write(path, &bytes).map_err(|e| CmdError::Failed(format!("{path}: {e}")))?;
    Ok(json!({"saved": path, "bytes": bytes.len()}))
}

/// A day from the params (`YYYY-MM-DD`), else `or`.
fn day(v: &Value, k: &str, or: i64) -> Result<i64, CmdError> {
    match p::str(v, k) {
        None => Ok(or),
        Some(x) => dates::read_day(x, dates::DateOrder::Iso).ok_or_else(|| CmdError::Params(format!("`{x}` is not a date (YYYY-MM-DD)"))),
    }
}

/// Saving an event, a contact, a task, people, the tasks or the calendar's days as a PDF: what
/// Print does in Calendar, People and Tasks, through the PDF it hands to the printer.
pub(in crate::cmd) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("event.exportPdf", "Save event as PDF", "Calendar › Event › Print", |s, v| {
            let doc = s.event_doc(v)?;
            write(s, v, &doc)
        })
        .params(r#"{"uid"?: string, "occurrence"?: number (an occurrence's start, Unix seconds), "path": string, … the fields of event.update, as its form has them, not saved}"#)
        .asks(),
        CommandSpec::new("contact.exportPdf", "Save contact as PDF", "People › Print", |s, v| {
            let doc = s.contact_doc(v)?;
            write(s, v, &doc)
        })
        .params(r#"{"uid"?: string, "path": string, … the fields of contact.update, not saved}"#)
        .asks(),
        CommandSpec::new("people.exportPdf", "Save people as PDF", "People › Print", |s, v| {
            let uids: Vec<String> =
                v.get("uids").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
            let doc = s.people_doc(&uids);
            write(s, v, &doc)
        })
        .params(r#"{"uids"?: [string] (in this order; none: everyone), "path": string}"#)
        .asks(),
        CommandSpec::new("task.exportPdf", "Save task as PDF", "Tasks › Task › Print", |s, v| {
            let doc = s.task_doc(v)?;
            write(s, v, &doc)
        })
        .params(r#"{"uid"?: string, "path": string, … the fields of task.update, as its form has them, not saved}"#)
        .asks(),
        CommandSpec::new("tasks.exportPdf", "Save tasks as PDF", "Tasks › Print", |s, v| {
            let doc = s.tasks_doc(p::str(v, "query").unwrap_or_default());
            write(s, v, &doc)
        })
        .params(r#"{"query"?: string, "path": string}"#)
        .asks(),
        CommandSpec::new("calendar.exportPdf", "Save calendar as PDF", "Calendar › Print", |s, v| {
            let (first, end) = s.cal_days();
            let from = day(v, "from", first)?;
            let last = day(v, "to", end - 1)?;
            if last < from {
                return Err(CmdError::Params("`to` is before `from`".into()));
            }
            let shown = match p::str(v, "style") {
                None | Some("list") => false,
                Some("shown") => true,
                Some(x) => return Err(CmdError::Params(format!("`{x}` is not a style (list, shown)"))),
            };
            let doc = s.calendar_doc(from, last.saturating_add(1), shown);
            write(s, v, &doc)
        })
        .params(
            r#"{"from"?: "YYYY-MM-DD", "to"?: "YYYY-MM-DD" (the last day; default: the days on screen), "style"?: "list" | "shown", "path": string}"#,
        )
        .asks(),
    ]
}
