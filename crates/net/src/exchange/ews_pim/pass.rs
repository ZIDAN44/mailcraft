//! A sync of the calendars and contacts done a step at a time: what changed here sent, then each
//! calendar and address book read. Between two steps the account's mail can be looked at (issue
//! #145: a pass took two to four minutes with two shared calendars, and new mail waited for it).

use super::known::Known;
use super::reading::SharedCalendar;
use super::*;
use crate::ews::PimFolder;
use mailcraft_model::pim::{LOCAL, is_web_calendar};

/// Where a pass is.
enum Step {
    /// What changed here, sent.
    Push,
    /// The account's own calendar.
    Calendar,
    /// The calendars of others, still to read (the next one's place in the list: its colour).
    Shared(Vec<SharedCalendar>, usize),
    Contacts,
    Public,
    Done,
}

/// A sync of the calendars and contacts, a step at a time ([`Pass::step`]).
pub struct Pass {
    out: DavSync,
    calendars: Vec<CalendarInfo>,
    books: Vec<BookInfo>,
    step: Step,
    /// Colleagues found sharing their free/busy time alone lately ([`Pass::sharing_times_alone`]).
    alone: Vec<String>,
    /// The mailbox's own folders alone that this pass reads ([`Pass::of`]); `None`: everything.
    only: Option<Vec<PimFolder>>,
    /// Those of them read so far.
    read: Vec<PimFolder>,
    /// Those read already, to read again before the next step ([`Pass::again`]).
    again: Vec<PimFolder>,
    /// Whether what was sent has been told ([`Pass::sent`]).
    told: bool,
    /// The calendars as last read ([`Pass::knowing`]), and as this pass read them.
    known: Known,
    /// What's left of the bytes of contacts' pictures this pass reads, in every folder.
    pictures: super::photo::Budget,
}

impl Pass {
    /// A pass at `now` (the time it says the calendars were checked).
    pub fn new(now: i64) -> Pass {
        let out = DavSync { caldav_home: Some("ews".into()), carddav_home: Some("ews".into()), checked: now, ..Default::default() };
        Pass {
            out,
            calendars: Vec::new(),
            books: Vec::new(),
            step: Step::Push,
            alone: Vec::new(),
            only: None,
            read: Vec::new(),
            again: Vec::new(),
            told: false,
            known: Known::default(),
            pictures: super::photo::budget(),
        }
    }

    /// A pass that sends what changed here and reads only `folders` of the mailbox's own (issue
    /// #388): the server said those changed. Every calendar of others, the public folders and the
    /// mailbox's other folders are left as they are: a change made in OWA waited a whole pass, a
    /// minute and more on a mailbox with shared calendars, and the next change noticed meanwhile
    /// started another.
    pub fn of(now: i64, folders: &[PimFolder]) -> Pass {
        Pass { only: Some(folders.to_vec()), ..Pass::new(now) }
    }

    /// The pass with the calendars `known` from the last one's reads ([`Pass::known`]): only what
    /// changed there since is read (issue #388).
    pub fn knowing(mut self, known: Known) -> Pass {
        self.known = known;
        self.known.read = (0, 0);
        self
    }

    /// What the next pass may know of the calendars, this one done.
    pub fn known(self) -> Known {
        self.known
    }

    /// Whether this pass reads `f`.
    fn reads(&self, f: PimFolder) -> bool {
        self.only.as_ref().is_none_or(|o| o.contains(&f))
    }

    /// The server said `folders` changed while this pass was under way (or Send / Receive was
    /// asked, issue #388): those it read already are read again before its next step, so the
    /// change comes with it, not with another pass after. Those it can't take (not its to read,
    /// or read with its last step) are given back for a pass of their own.
    pub fn again(&mut self, folders: &[PimFolder]) -> Vec<PimFolder> {
        let mut left = Vec::new();
        for &f in folders {
            let early = matches!(f, PimFolder::Calendar | PimFolder::Contacts);
            if !self.reads(f) || (self.read.contains(&f) && !early) || matches!(self.step, Step::Done) {
                left.push(f);
            } else if self.read.contains(&f) && !self.again.contains(&f) {
                self.again.push(f);
            }
        }
        left
    }

    /// What this pass sent to the server, once it's sent, and once (issue #385): the engine takes
    /// it then, not at the end of the pass, a minute and more on, so an answered invitation
    /// leaves the Inbox as soon as Exchange has the answer, as in Outlook. A change the server
    /// refused isn't in it: whether its answer was given is read back with the pass.
    pub fn sent(&mut self) -> Option<DavSync> {
        if self.told || matches!(self.step, Step::Push) {
            return None;
        }
        self.told = true;
        let out = &self.out;
        let refused = |uid: &str| out.refused.iter().any(|r| r == uid);
        let pushed_events: Vec<StoredEvent> = out.pushed_events.iter().filter(|e| !refused(&e.event.uid)).cloned().collect();
        if pushed_events.is_empty() && out.pushed_cards.is_empty() && out.deleted.is_empty() && out.left_behind.is_empty() {
            return None;
        }
        Some(DavSync {
            caldav_home: out.caldav_home.clone(),
            carddav_home: out.carddav_home.clone(),
            checked: out.checked,
            pushed_events,
            pushed_cards: out.pushed_cards.clone(),
            deleted: out.deleted.clone(),
            left_behind: out.left_behind.clone(),
            sent_only: true,
            ..Default::default()
        })
    }

    /// Read `f` again, in place of what this pass read of it before.
    fn read_again(&mut self, c: &Client, pim: &Pim, f: PimFolder) -> Result<()> {
        let out = &mut self.out;
        match f {
            PimFolder::Calendar => {
                out.events.retain(|e| e.calendar != CALENDAR);
                out.synced_calendars.retain(|id| id != CALENDAR);
                self.calendars.retain(|x| x.id != CALENDAR);
                self.calendars.insert(0, read_calendar(c, pim, &mut self.known, out)?);
            }
            PimFolder::Contacts => {
                // The pictures it read are at hand, of contacts that are as they were then.
                let (before, others) = std::mem::take(&mut out.cards).into_iter().partition::<Vec<StoredCard>, _>(|k| k.book == CONTACTS);
                out.cards = others;
                out.synced_books.retain(|id| id != CONTACTS);
                self.books.retain(|b| b.id != CONTACTS);
                self.books.insert(0, read_contacts(c, &[&before, &pim.cards], out, &self.pictures)?);
            }
            PimFolder::Tasks | PimFolder::Notes => {}
        }
        Ok(())
    }

    /// The pass with `people` (addresses, in lower case) found sharing their free/busy time alone
    /// lately: their calendars are taken as that, not asked for again (issue #208).
    pub fn sharing_times_alone(mut self, people: Vec<String>) -> Pass {
        self.alone = people;
        self
    }

    /// One step: `Some` with what was read once the last is done. A server that can't be reached
    /// stops the pass (an error), so nothing read before is dropped for want of an answer; one
    /// folder it refuses keeps what was read of it before and doesn't hold up the others (issue
    /// #9: the address books stayed as they were whenever the calendar failed).
    pub fn step(&mut self, c: &Client, pim: &Pim) -> Result<Option<DavSync>> {
        // What changed meanwhile in a folder read already (issue #388).
        if !self.again.is_empty() {
            let f = self.again.remove(0);
            self.read_again(c, pim, f)?;
            return Ok(None);
        }
        let only = self.only.is_some();
        let (calendar, contacts, notes, tasks) =
            (self.reads(PimFolder::Calendar), self.reads(PimFolder::Contacts), self.reads(PimFolder::Notes), self.reads(PimFolder::Tasks));
        let out = &mut self.out;
        self.step = match std::mem::replace(&mut self.step, Step::Done) {
            Step::Push => {
                push_deletions(c, pim, out);
                push_events(c, pim, out);
                // Reminders dismissed or snoozed here (issue #40).
                reminders::answer_all(c, pim, out);
                push_cards(c, pim, out);
                Step::Calendar
            }
            Step::Calendar => {
                if calendar {
                    self.calendars.push(read_calendar(c, pim, &mut self.known, out)?);
                    self.read.push(PimFolder::Calendar);
                }
                // Others' calendars change in their mailboxes, which a pass of the user's own
                // folders doesn't read.
                Step::Shared(if only { Vec::new() } else { reading::shared_calendars(c, pim) }, 0)
            }
            Step::Shared(mut left, n) if !left.is_empty() => {
                let next = left.remove(0);
                let alone = self.alone.iter().any(|e| e.eq_ignore_ascii_case(&next.0));
                read_shared_calendar(c, next, n, alone, (pim, &mut self.known), out, &mut self.calendars);
                Step::Shared(left, n.saturating_add(1))
            }
            Step::Shared(..) => {
                // None left: on to the contacts, now.
                if contacts {
                    self.books.push(read_contacts(c, &[&pim.cards], out, &self.pictures)?);
                    self.read.push(PimFolder::Contacts);
                }
                Step::Contacts
            }
            Step::Contacts => {
                if !only {
                    read_public(c, pim, out, &mut self.calendars, &mut self.books, &self.pictures);
                }
                Step::Public
            }
            Step::Public => {
                // Notes (Outlook's sticky notes): what changed here goes up, then the folder is
                // read again.
                if notes {
                    push_notes(c, pim, out);
                    read_notes(c, out);
                    self.read.push(PimFolder::Notes);
                }
                // Tasks (issue #161), the same way.
                if tasks {
                    push_tasks(c, pim, out);
                    read_tasks(c, out);
                    self.read.push(PimFolder::Tasks);
                }
                Step::Done
            }
            Step::Done => Step::Done,
        };
        if !matches!(self.step, Step::Done) {
            return Ok(None);
        }
        let mut out = std::mem::take(&mut self.out);
        if only {
            // The calendars and address books not read stay as they are, with what they hold:
            // only those read are merged (`synced_calendars`, `synced_books`).
            let read: Vec<String> = self.calendars.iter().map(|x| x.id.clone()).collect();
            let kept = pim.calendars.iter().filter(|x| x.id != LOCAL && !is_web_calendar(&x.id) && !read.contains(&x.id));
            self.calendars.extend(kept.cloned());
            let read: Vec<String> = self.books.iter().map(|b| b.id.clone()).collect();
            self.books.extend(pim.books.iter().filter(|b| b.id != LOCAL && !read.contains(&b.id)).cloned());
        }
        out.calendars = Some(std::mem::take(&mut self.calendars));
        out.books = Some(std::mem::take(&mut self.books));
        mailcraft_model::pim::separate_shared_uids(&mut out.events);
        Ok(Some(out))
    }
}

/// The calendars of `people` just opened, read on their own (issue #208: they came with the
/// next whole pass, minutes later on a big mailbox): each as a pass reads it, in its colour (its
/// place among those opened), marked as theirs alone ([`DavSync::people_only`]). One no longer
/// open is left out. Each is asked for, as they were just opened (by hand, or in a group).
pub fn read_people(c: &Client, pim: &Pim, people: &[String], now: i64) -> DavSync {
    let mut out = DavSync { checked: now, people_only: true, ..Default::default() };
    let mut calendars = Vec::new();
    for email in people {
        let Some(n) = pim.shared.iter().position(|e| e == email) else { continue };
        read_shared_calendar(c, (email.clone(), email.clone(), true), n, false, (pim, &mut Known::default()), &mut out, &mut calendars);
    }
    out.calendars = Some(calendars);
    mailcraft_model::pim::separate_shared_uids(&mut out.events);
    out
}

/// Send what changed here, then read the calendar and contacts again: a [`Pass`] whole (the
/// tests'; the worker goes a step at a time).
#[cfg(test)]
pub fn sync(c: &Client, pim: &Pim, now: i64) -> Result<DavSync> {
    let mut pass = Pass::new(now);
    // Each step moves the pass on: it ends after as many as it has (a bound all the same).
    for _ in 0..100_000 {
        if let Some(out) = pass.step(c, pim)? {
            return Ok(out);
        }
    }
    Err(NetError::Protocol("the calendars and contacts never finished".into()))
}
