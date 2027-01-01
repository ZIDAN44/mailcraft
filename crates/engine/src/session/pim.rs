//! Calendar and People: each account's events and contacts, kept in its cache (`pim.json`) with
//! its notes and tasks. Accounts whose server offers CalDAV / CardDAV sync them (see `net::dav`);
//! the others, and the sample mailbox, keep a calendar and an address book on this computer.

use mailcraft_model::dates::{civil_from_days, day_string, days_from_civil, weekday_index};
use mailcraft_model::ical::{self, CalEvent};
use mailcraft_model::pim::{CalendarInfo, LOCAL, Pim, StoredCard, StoredEvent, Tombstone};
use mailcraft_model::vcard::Card;

use super::*;

pub use mailcraft_model::pim::PIM_DOC;

mod agenda;
pub use agenda::{AgendaItem, CALENDAR_COLORS, CalColor, side_by_side};
pub mod directory;
pub use directory::ldap::{
    LDAP_CERTIFICATE_ENCRYPTED, LDAP_CERTIFICATE_NEEDED, LDAP_NAME_NEEDED, LDAP_OTHERS_MAX, LDAP_PASSWORD_NEEDED, LDAP_USER_NEEDED, LdapCheck,
};
pub use directory::{Directory, RoomsState};
mod find;
pub use find::{EVENT_HITS_MAX, EventHit, EventWhen};
mod free_busy;
mod free_time;
pub use free_time::FREE_LENGTHS;
#[cfg(test)]
pub(crate) use free_time::{NONE_YET, NOT_COME, UNKNOWN_FREE};
mod groups;
pub(crate) use free_busy::TimesUnknown;
pub use free_busy::{FreeBusyKept, FreeBusyState, GuestTimes};
pub mod invite;
mod local;
pub use local::{CalendarWay, LocalEvents, LocalMove};
mod moving;
pub use moving::Edge;
mod reminders;
mod series;
mod sync;
mod tasks;
pub use tasks::{ListedTask, SUBTASK_DEPTH_MAX, TASKS_CALENDAR, TaskHeading, TaskLine, TaskRef, TasksOrder, TasksView};
mod todo;
pub use todo::{TODO_BAR_SPLIT, TODO_BAR_WIDTH, TodoBar, TodoGroup, TodoItem, TodoMail, TodoWhat};
pub mod web;
mod work_time;

/// An account's calendar a command names (issue #280): by its id, else by its name in any case
/// (`Persönlich` is `PERSÖNLICH`), the spaces around it aside. `None` when none has it; an error
/// when the name is two calendars', so neither is picked.
pub(crate) fn calendar_named<'a>(p: &'a Pim, c: &str) -> Result<Option<&'a CalendarInfo>, CmdError> {
    if let Some(x) = p.calendars.iter().find(|x| x.id == c) {
        return Ok(Some(x));
    }
    let wanted = c.trim().to_lowercase();
    let mut named = p.calendars.iter().filter(|x| x.name.trim().to_lowercase() == wanted);
    match (named.next(), named.next()) {
        (Some(_), Some(_)) => Err(CmdError::Params(format!("more than one calendar is called `{c}`: give its id"))),
        (x, _) => Ok(x),
    }
}

/// The part of the app on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Module {
    #[default]
    Mail,
    Calendar,
    People,
    /// Outlook's Notes.
    Notes,
    /// Outlook's Tasks.
    Tasks,
}

/// How much of the calendar is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CalMode {
    Day,
    /// Monday to Friday.
    WorkWeek,
    #[default]
    Week,
    Month,
    /// A day's hours across, a row for each calendar shown (Outlook's Schedule view, issue
    /// #141): when several people are free together.
    Schedule,
}

/// A reminder whose time has come (File › Reminders, as Outlook's Reminders window lists them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueReminder {
    /// Names it for snoozing and dismissing: `<account>|<uid>|<occurrence>`.
    pub key: String,
    pub account: String,
    pub uid: String,
    pub occurrence: i64,
    pub summary: String,
    pub location: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// When it was due (its start, less its reminder; or the end of a snooze).
    pub due: i64,
    /// A task's reminder ([`Session::task_reminders`]): `uid` is the task's.
    pub task: bool,
    /// A flagged message's reminder (gap 9): the message (one of its copies), its follow-up id
    /// the `uid`.
    pub message: Option<MessageKey>,
}

/// A person in an address book, borrowed from it: a card can carry its picture and files
/// (megabytes of base64), and the People module lists everyone on every frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Person<'a> {
    pub account: &'a str,
    pub book: &'a str,
    pub card: &'a Card,
    /// Its place among its account's cards (`Pim::cards`), to find it again without a search.
    pub at: usize,
}

impl Session {
    pub(crate) fn load_pim(&mut self) {
        let Some(store) = self.store.clone() else { return };
        let mut unread = Vec::new();
        // (Not the news feeds': nothing is planned or kept there.)
        for a in self.accounts.iter().filter(|a| !a.is_feeds()) {
            let mut p: Pim = match store.load_account_doc(&a.config.id, PIM_DOC) {
                Ok(p) => p,
                Err(e) => {
                    log::warn!("{}: calendar and contacts couldn't be read: {e}", a.config.id);
                    unread.push(a.config.id.clone());
                    Pim::default()
                }
            };
            // Kept before an event's other copies were (`Pim::twins`): every calendar is read once.
            if !std::mem::replace(&mut p.twins_read, true) {
                p.calendars.iter_mut().for_each(|c| c.ctag.clear());
            }
            p.ensure_defaults();
            self.show_accepted(&a.config.id, &mut p);
            self.pim.insert(a.config.id.clone(), p);
        }
        if !unread.is_empty() {
            self.notice("Calendar and contacts couldn't be read: changes to them won't be saved", true);
        }
        self.pim_unread.extend(unread);
    }

    pub(crate) fn save_pim(&mut self, account: &str) {
        self.drop_contacts();
        self.pim_revision = self.pim_revision.wrapping_add(1);
        // What couldn't be read isn't written over with what's shown in its place.
        if self.pim_unread.contains(account) {
            return;
        }
        let (Some(store), Some(p)) = (&self.store, self.pim.get(account)) else { return };
        if let Err(e) = store.save_account_doc(account, PIM_DOC, p) {
            self.notice(format!("calendar and contacts could not be saved: {e}"), true);
        }
    }

    /// An account's calendars and address books (made on first use).
    pub fn pim_mut(&mut self, account: &str) -> &mut Pim {
        self.pim.entry(account.to_string()).or_insert_with(|| {
            let mut p = Pim::default();
            p.ensure_defaults();
            p
        })
    }

    /// The account a command acts on: the one it names (`wanted`), which must be one, else the
    /// one on screen, else the first. The rule each command taking an `account` follows (copies
    /// of it took any name, or refused with other words).
    pub(crate) fn account_or_shown(&self, wanted: Option<&str>) -> Result<String, CmdError> {
        match wanted {
            Some(a) if self.account(a).is_some() => Ok(a.to_string()),
            Some(a) => Err(CmdError::Params(format!("no account `{a}`"))),
            None => self.current_account().map(|a| a.config.id.clone()).ok_or_else(|| CmdError::Disabled("add an account first".into())),
        }
    }

    /// The account command `id` acts on when it names none: for a folder's, an account's or a
    /// data file's, the one on screen, even the news feeds' (Empty Deleted Items there emptied
    /// the user's mailbox's instead: found in review); for what's made or planned, one of the
    /// user's own ([`Session::current_account`]).
    pub fn account_for(&self, id: &str) -> Option<&AccountState> {
        let as_shown = ["account.", "autoArchive.", "dataFile.", "file.addToFolder", "folder."].iter().any(|p| id.starts_with(p));
        if as_shown { self.shown_account().or_else(|| self.accounts.first()) } else { self.current_account() }
    }

    /// The event (master, not an instance) with a uid, and its account: the copy of the account
    /// the command running names (its `account`), when two of the user's accounts each have one.
    pub fn find_event(&self, uid: &str) -> Option<(&str, &StoredEvent)> {
        self.find_event_in(self.event_account.as_deref(), uid)
    }

    /// The event with a uid in `account` when it has it, else the first account's that has it,
    /// in the accounts' order: a meeting one of the user's accounts organizes and another is
    /// invited to is in both, each copy its own (issue #429).
    pub fn find_event_in(&self, account: Option<&str>, uid: &str) -> Option<(&str, &StoredEvent)> {
        self.pim_in_order(account)
            .into_iter()
            .find_map(|(a, p)| p.events.iter().find(|e| e.event.uid == uid && e.event.recurrence_id.is_none()).map(|e| (a, e)))
    }

    /// Each account's calendars and address books, `first`'s first, then in the accounts' order
    /// (the map's own order changes from run to run), then any left, by name.
    pub(crate) fn pim_in_order(&self, first: Option<&str>) -> Vec<(&str, &Pim)> {
        // For an AI agent's command, one named that isn't an account's: none, never every other
        // account's in its place (found in the twelfth review: `" B"` named, account A's copy of
        // an event was deleted). The user's own goes on to the first that has it, as before.
        if self.for_agent.get() && first.is_some_and(|f| self.account(f).is_none() && !self.pim.contains_key(f)) {
            return Vec::new();
        }
        let mut out: Vec<(&str, &Pim)> = Vec::with_capacity(self.pim.len());
        let ids = first.into_iter().chain(self.accounts.iter().map(|a| a.config.id.as_str()));
        for id in ids {
            if let Some((a, p)) = self.pim.get_key_value(id)
                && self.reaches(a)
                && !out.iter().any(|(x, _)| *x == a.as_str())
            {
                out.push((a.as_str(), p));
            }
        }
        let mut rest: Vec<(&str, &Pim)> =
            self.pim.iter().map(|(a, p)| (a.as_str(), p)).filter(|(a, _)| self.reaches(a) && !out.iter().any(|(x, _)| x == a)).collect();
        rest.sort_by(|x, y| x.0.cmp(y.0));
        out.extend(rest);
        out
    }

    pub(crate) fn new_uid(&mut self) -> String {
        let n = self.fresh_id();
        format!("{:016x}-{n}@mailcraft", self.seed)
    }

    /// Add an event; returns its uid. Events in a server calendar are sent there.
    pub fn create_event(&mut self, account: Option<&str>, calendar: Option<&str>, mut e: CalEvent) -> CmdResult {
        let account = self.account_or_shown(account)?;
        check_event(&e)?;
        if e.uid.trim().is_empty() {
            e.uid = self.new_uid();
        }
        let p = self.pim_mut(&account);
        let cal = match calendar {
            Some(c) => calendar_named(p, c)?.ok_or_else(|| CmdError::Params(format!("no calendar `{c}`")))?,
            None => p.default_calendar().ok_or_else(|| CmdError::Disabled("no calendar to add to".into()))?,
        };
        if cal.read_only {
            return Err(CmdError::Params(format!("{} can't be changed", cal.name)));
        }
        let id = cal.id.clone();
        let uid = e.uid.clone();
        p.events.retain(|x| x.event.uid != uid);
        p.events.push(StoredEvent { calendar: id.clone(), href: String::new(), etag: String::new(), event: e, dirty: id != LOCAL });
        self.after_pim_change(&account, id != LOCAL);
        Ok(serde_json::json!({"uid": uid, "account": account}))
    }

    /// Change an event (all of its occurrences).
    pub fn update_event(&mut self, uid: &str, change: impl FnOnce(&mut CalEvent)) -> CmdResult {
        let (account, stored) =
            self.find_event(uid).map(|(a, e)| (a.to_string(), e.clone())).ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?;
        self.change_event(&account, &stored.calendar, &stored.event, change)
    }

    /// [`Session::update_event`], of the event `old` as it was found in `account`'s `calendar`
    /// (which may have another copy of it).
    fn change_event(&mut self, account: &str, calendar: &str, old: &CalEvent, change: impl FnOnce(&mut CalEvent)) -> CmdResult {
        let uid = old.uid.as_str();
        let guest = self.guest_in(account, old);
        let mine = self.addresses_in(account);
        let p = self.pim_mut(account);
        if p.calendars.iter().any(|c| c.id == calendar && c.read_only) {
            return Err(CmdError::Params("this calendar can't be changed".into()));
        }
        // Only its time came (SOGo's copy for a colleague who may see no more): saving it would
        // write that copy over the owner's event, which may be in a calendar the user can change.
        if mailcraft_model::ical::details_hidden(old) {
            return Err(CmdError::Params("only this event's time can be seen: it can't be changed".into()));
        }
        let mut e = old.clone();
        change(&mut e);
        check_event(&e)?;
        // Saved unchanged: nothing to write, and no new version for the guests (issue #102).
        if e == *old {
            return Ok(serde_json::json!({"uid": uid}));
        }
        // Only what's the user's own changed (its reminder, how it shows their time): the same
        // version, so the guests aren't asked again. A guest's copy keeps its organizer's version
        // whatever its guest changed (issue #429): a higher one would have the organizer's next
        // update refused as older.
        if !ical::same_for_guests(old, &e) && !guest {
            e.sequence = e.sequence.saturating_add(1);
        }
        // Moved, the organizer's meeting asks its guests to answer again (issue #470).
        let own = |a: &str| invite::is_mine(a, &mine);
        if !guest && ical::moved_for_guests(old, &e) {
            ical::ask_guests_again(&mut e, own);
        }
        let remote = calendar != LOCAL;
        let occurrences = series::carry_occurrences(p, calendar, uid, old, &mut e, (!guest).then_some(&own));
        if let Some(stored) = p.events.iter_mut().find(|x| x.calendar == calendar && x.event == *old) {
            stored.event = e;
            stored.dirty |= remote;
        }
        self.after_pim_change(account, remote || occurrences);
        Ok(serde_json::json!({"uid": uid}))
    }

    /// Refused when `account`'s event `uid` has no occurrence at `at` (when the series starts
    /// it; one that doesn't repeat has itself). One taken out already counts: it's gone.
    pub(crate) fn has_occurrence(&self, account: Option<&str>, uid: &str, at: i64) -> Result<(), CmdError> {
        let gone = self.find_event_in(account, uid).is_some_and(|(_, e)| e.event.exdates.contains(&at));
        if gone || self.occurrence_event_in(account, uid, at).is_some() {
            return Ok(());
        }
        Err(CmdError::Params(format!("no occurrence of `{uid}` at {at}")))
    }

    /// Delete an event, or one occurrence of a recurring one (`occurrence`: its start).
    pub fn delete_event(&mut self, uid: &str, occurrence: Option<i64>) -> CmdResult {
        let (account, calendar) =
            self.find_event(uid).map(|(a, e)| (a.to_string(), e.calendar.clone())).ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?;
        // One it hasn't is none of its occurrences: never the whole event in its place (found in
        // GHSA-j6hp-9m89-5m2c's twenty-ninth review: a series of dates alone went whole).
        if let Some(at) = occurrence {
            self.has_occurrence(self.event_account.as_deref(), uid, at)?;
        }
        let series = self.find_event(uid).is_some_and(|(_, e)| e.event.repeats());
        let p = self.pim_mut(&account);
        // As changing it: not in a calendar that's read-only (someone else's, one subscribed to).
        if p.calendars.iter().any(|c| c.id == calendar && c.read_only) {
            return Err(CmdError::Params("this calendar can't be changed".into()));
        }
        // A series that keeps as many occurrences taken out as it can: this one would stay, so
        // it isn't said to be deleted (nor its guests told it's off).
        if let Some(at) = occurrence
            && series
            && super::invite::exceptions_full(p, uid, at)
        {
            return Err(CmdError::Failed("too many occurrences of this series are deleted to delete another: delete the series".into()));
        }
        // As declining or a cancellation takes them out: a changed occurrence that's an item of
        // its own on the server is deleted there, and each item once.
        let remote = match occurrence {
            Some(at) if series => {
                let remote = super::invite::drop_occurrence(p, uid, at);
                if let Some(m) = p.events.iter_mut().find(|e| e.event.uid == uid && e.event.recurrence_id.is_none()) {
                    m.event.sequence = m.event.sequence.saturating_add(1);
                }
                remote
            }
            _ => {
                // (Its parts in this calendar: another's copy is another item, someone else's maybe.)
                let its = |e: &StoredEvent| e.event.uid == uid && e.calendar == calendar;
                let gone: Vec<StoredEvent> = p.events.iter().filter(|e| its(e)).cloned().collect();
                p.events.retain(|e| !its(e));
                super::invite::delete_items(p, &gone)
            }
        };
        self.after_pim_change(&account, remote);
        Ok(serde_json::json!({"deleted": uid}))
    }

    /// Save, and ask for a sync when the server has something to learn (once: a second sync
    /// asked for meanwhile would start before the first one's results are merged, and send its
    /// new items again).
    pub(crate) fn after_pim_change(&mut self, account: &str, remote: bool) {
        series::settle_copies(self.pim_mut(account));
        self.save_pim(account);
        let job = Job::SyncDav { account: account.to_string() };
        if remote && self.account(account).is_some_and(|a| a.config.has_server()) && !self.jobs.contains(&job) {
            self.jobs.push(job);
        }
    }

    // ----- people -----

    /// Everyone in the address books matching a search (their notes too), by name.
    pub fn people(&self, query: &str) -> Vec<Person<'_>> {
        let q = mailcraft_model::vcard::CardSearch::new(query);
        // An agent's: the accounts it sees alone (found in review: a contact list exported to its
        // path had a hidden account's people).
        let mut out: Vec<Person<'_>> = self
            .pim
            .iter()
            .filter(|(a, _)| self.reaches(a))
            .flat_map(|(a, p)| {
                p.cards.iter().enumerate().filter(|(_, c)| c.card.matches_with_notes(&q)).map(|(at, c)| Person {
                    account: a,
                    book: &c.book,
                    card: &c.card,
                    at,
                })
            })
            .collect();
        out.sort_by_cached_key(|p| p.card.display().to_lowercase());
        out
    }

    /// The words of the user's own names and their contacts' (Riley, Moreno, Okafor…): spelled
    /// right as they're written, not underlined in a signature or a greeting.
    pub fn name_words(&self) -> std::collections::BTreeSet<String> {
        let names =
            self.accounts.iter().map(|a| a.config.name.as_str()).chain(self.pim.values().flat_map(|p| p.cards.iter().map(|c| c.card.name.as_str())));
        names
            .flat_map(|n| n.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '-'))
            .map(|w| w.trim_matches(|c: char| c == '\'' || c == '-'))
            .filter(|w| w.chars().count() > 1)
            .map(str::to_string)
            .collect()
    }

    /// The contact someone is saved as, by their address (of several, the first by name, as
    /// [`Session::people`] lists them). The reading pane asks it of each name above a message
    /// on every frame: searching the address book for each took milliseconds.
    pub fn contact_by_address(&self, email: &str) -> Option<&Card> {
        self.contact_in(email, &|_| true)
    }

    /// [`Session::contact_by_address`] in the address books of the accounts `keep` says alone.
    pub(crate) fn contact_in(&self, email: &str, keep: &dyn Fn(&str) -> bool) -> Option<&Card> {
        let email = email.trim();
        if email.is_empty() {
            return None;
        }
        let has = |c: &&Card| c.emails.iter().any(|e| e.value.eq_ignore_ascii_case(email));
        let mut found = self.pim.iter().filter(|(a, _)| keep(a)).flat_map(|(_, p)| p.cards.iter().map(|c| &c.card)).filter(has);
        let first = found.next()?;
        Some(found.fold(first, |best, c| if c.display().to_lowercase() < best.display().to_lowercase() { c } else { best }))
    }

    pub fn find_person(&self, uid: &str) -> Option<Person<'_>> {
        self.pim.iter().filter(|(a, _)| self.reaches(a)).find_map(|(a, p)| {
            p.cards.iter().enumerate().find(|(_, c)| c.card.uid == uid).map(|(at, c)| Person { account: a, book: &c.book, card: &c.card, at })
        })
    }

    /// Add someone; returns their uid.
    pub fn create_card(&mut self, account: Option<&str>, mut card: Card) -> CmdResult {
        let account = self.account_or_shown(account)?;
        check_card(&card)?;
        if card.uid.trim().is_empty() {
            card.uid = self.new_uid();
        }
        let p = self.pim_mut(&account);
        let book = p.default_book().map(|b| b.id.clone()).ok_or_else(|| CmdError::Disabled("no address book to add to".into()))?;
        let uid = card.uid.clone();
        p.cards.retain(|c| c.card.uid != uid);
        p.cards.push(StoredCard { book: book.clone(), href: String::new(), etag: String::new(), card, dirty: book != LOCAL });
        self.after_pim_change(&account, book != LOCAL);
        Ok(serde_json::json!({"uid": uid, "account": account}))
    }

    /// Whether a contact's picture is kept with its card (issue #307): one on this computer, in a
    /// CardDAV address book, which takes the whole card, or in an on-premises Exchange account's
    /// contacts, which have it as the file Outlook attaches; not in a Microsoft 365 account's,
    /// sent to Graph field by field without one, where a picture set here would be gone at the
    /// next sync. `uid`: the contact's; `None`, a new one in `account` (or the
    /// account shown).
    pub fn keeps_contact_picture(&self, account: Option<&str>, uid: Option<&str>) -> bool {
        let (account, here) = match uid.and_then(|u| self.find_person(u)) {
            Some(p) => (Some(p.account.to_string()), p.book == LOCAL),
            None => (self.account_or_shown(account).ok(), false),
        };
        here || account.and_then(|a| self.pim.get(&a)).is_none_or(|p| p.carddav_home.as_deref() != Some("graph"))
    }

    /// Whether a person is in an address book that can't be changed here (an organisation's
    /// shared contacts).
    pub fn person_read_only(&self, uid: &str) -> bool {
        self.pim.values().any(|p| p.cards.iter().any(|c| c.card.uid == uid && p.books.iter().any(|b| b.id == c.book && b.read_only)))
    }

    pub fn update_card(&mut self, uid: &str, change: impl FnOnce(&mut Card)) -> CmdResult {
        let account = self.find_person(uid).map(|p| p.account.to_string()).ok_or_else(|| CmdError::Params(format!("no contact `{uid}`")))?;
        if self.person_read_only(uid) {
            return Err(CmdError::Disabled("this contact is in a shared address book that can't be changed here".into()));
        }
        let p = self.pim_mut(&account);
        let exchange = p.carddav_home.as_deref() == Some("ews");
        let Some(c) = p.cards.iter_mut().find(|c| c.card.uid == uid) else { return Err(CmdError::Params(format!("no contact `{uid}`"))) };
        let mut card = c.card.clone();
        change(&mut card);
        check_card(&card)?;
        // An Exchange contact's picture taken away: said, or the one on the server is kept.
        let pictured = |c: &Card| mailcraft_mime::vcard_photo(&c.extra).is_some() || c.extra.iter().any(|l| mailcraft_model::pim::is_picture_note(l));
        if exchange && c.book != LOCAL && pictured(&c.card) && !pictured(&card) {
            card.extra.push(mailcraft_model::pim::PICTURE_REMOVED.into());
        }
        c.card = card;
        let remote = c.book != LOCAL;
        c.dirty |= remote;
        self.after_pim_change(&account, remote);
        Ok(serde_json::json!({"uid": uid}))
    }

    pub fn delete_card(&mut self, uid: &str) -> CmdResult {
        let account = self.find_person(uid).map(|p| p.account.to_string()).ok_or_else(|| CmdError::Params(format!("no contact `{uid}`")))?;
        if self.person_read_only(uid) {
            return Err(CmdError::Disabled("this contact is in a shared address book that can't be changed here".into()));
        }
        let p = self.pim_mut(&account);
        let mut remote = false;
        for c in p.cards.iter().filter(|c| c.card.uid == uid && !c.href.is_empty()) {
            remote = true;
            p.deleted.push(Tombstone { href: c.href.clone(), etag: c.etag.clone(), ..Default::default() });
        }
        p.cards.retain(|c| c.card.uid != uid);
        self.after_pim_change(&account, remote);
        Ok(serde_json::json!({"deleted": uid}))
    }
}

/// A note with the account it's in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRef<'a> {
    pub account: &'a str,
    pub note: &'a mailcraft_model::pim::Note,
    /// Its place among its account's notes (`Pim::notes`), to find it again without a search.
    pub at: usize,
}

impl Session {
    // ----- other people's calendars -----

    /// Open someone else's calendar from an Exchange account (Outlook's Open Calendar › From
    /// Address Book): read with the account's own, read-only, once the server shows it. From an
    /// account whose CalDAV server schedules, their free/busy time (issue #242).
    pub fn open_shared_calendar(&mut self, account: Option<&str>, email: &str) -> CmdResult {
        let account = self.people_account(account)?;
        let email = email.trim().to_ascii_lowercase();
        let ok =
            mailcraft_model::addr::parse_list(&email).is_ok_and(|l| l.len() == 1 && l.first().is_some_and(|a| a.email.eq_ignore_ascii_case(&email)));
        if !ok {
            return Err(CmdError::Params(format!("not an email address: {email}")));
        }
        let mine = self.account(&account).is_some_and(|a| a.config.email.eq_ignore_ascii_case(&email));
        if mine {
            return Err(CmdError::Params("that's this account's own calendar".into()));
        }
        let p = self.pim_mut(&account);
        let new = !p.shared.contains(&email);
        if new {
            if p.shared.len() >= 50 {
                return Err(CmdError::Params("at most 50 other calendars can be open".into()));
            }
            p.shared.push(email.clone());
        }
        self.read_people(&account, if new { vec![email.clone()] } else { Vec::new() });
        Ok(serde_json::json!({"account": account, "calendar": mailcraft_model::pim::shared_calendar_id(&email)}))
    }

    /// Close someone else's calendar: it and its events go from this computer. An AI agent's: one
    /// open in an account it sees (found in the twenty-sixth review).
    pub fn close_shared_calendar(&mut self, email: &str) -> CmdResult {
        let email = email.trim().to_ascii_lowercase();
        let id = mailcraft_model::pim::shared_calendar_id(&email);
        let account = self
            .pim
            .iter()
            .filter(|(a, _)| self.reaches(a))
            .find(|(_, p)| p.shared.contains(&email) || p.calendars.iter().any(|c| c.id == id))
            .map(|(a, _)| a.clone());
        let Some(account) = account else { return Err(CmdError::Params(format!("no calendar of {email} is open"))) };
        let p = self.pim_mut(&account);
        p.shared.retain(|e| *e != email);
        // Out of its groups too (issue #140); a group left with no one goes.
        for g in &mut p.groups {
            g.members.retain(|e| *e != email);
        }
        p.groups.retain(|g| !g.members.is_empty());
        p.calendars.retain(|c| c.id != id);
        p.events.retain(|e| e.calendar != id);
        self.forget_gone_group_folds(&account);
        self.after_pim_change(&account, false);
        Ok(serde_json::json!({"closed": email}))
    }

    // ----- notes -----

    /// Every note matching a search (in its text), the most recently changed first.
    pub fn notes(&self, query: &str) -> Vec<NoteRef<'_>> {
        let q = query.trim().to_lowercase();
        let mut out: Vec<NoteRef> = self
            .pim
            .iter()
            .flat_map(|(a, p)| {
                p.notes.iter().enumerate().filter(|(_, n)| q.is_empty() || n.note.text.to_lowercase().contains(&q)).map(|(at, n)| NoteRef {
                    account: a,
                    note: &n.note,
                    at,
                })
            })
            .collect();
        // A note's title is its first line, compared without case.
        let title = |n: &NoteRef<'_>| n.note.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_lowercase();
        match self.prefs.notes_order {
            super::NotesOrder::Modified => out.sort_by(|a, b| b.note.modified.cmp(&a.note.modified).then_with(|| a.note.uid.cmp(&b.note.uid))),
            super::NotesOrder::Title => out.sort_by_cached_key(|n| (title(n), n.note.uid.clone())),
            super::NotesOrder::Color => out.sort_by_cached_key(|n| (n.note.color, title(n), n.note.uid.clone())),
        }
        out
    }

    fn note_account(&self, uid: &str) -> Result<String, CmdError> {
        // An AI agent's command finds none of an account kept from agents, as people (found in
        // the eighth review: it changed, deleted and saved their notes by their uid).
        self.pim
            .iter()
            .filter(|(a, _)| self.reaches(a))
            .find(|(_, p)| p.notes.iter().any(|n| n.note.uid == uid))
            .map(|(a, _)| a.clone())
            .ok_or_else(|| CmdError::Params(format!("no note `{uid}`")))
    }

    /// Notes go to the server only where it keeps them: the Notes folder of an Exchange mailbox,
    /// Microsoft 365's and Outlook.com's too (issue #600).
    fn notes_sync(&self, account: &str) -> bool {
        self.account(account).is_some_and(|a| !a.is_local() && (a.config.ews.is_some() || a.config.graph.is_some()))
    }

    /// A new note; returns its uid.
    pub fn create_note(&mut self, account: Option<&str>, text: &str, color: Option<u8>) -> CmdResult {
        let account = self.account_or_shown(account)?;
        let note = mailcraft_model::pim::Note {
            uid: self.new_uid(),
            text: cap_note(text),
            color: color.unwrap_or(mailcraft_model::pim::NOTE_YELLOW).min(mailcraft_model::pim::NOTE_COLORS - 1),
            modified: self.clock.now,
            files: Vec::new(),
        };
        let uid = note.uid.clone();
        let remote = self.notes_sync(&account);
        let p = self.pim_mut(&account);
        if p.notes.len() >= MAX_NOTES {
            return Err(CmdError::Params(format!("an account keeps at most {MAX_NOTES} notes")));
        }
        p.notes.push(mailcraft_model::pim::StoredNote { note, dirty: remote, ..Default::default() });
        self.after_pim_change(&account, remote);
        Ok(serde_json::json!({"uid": uid, "account": account}))
    }

    /// Change a note's text or colour.
    pub fn update_note(&mut self, uid: &str, text: Option<&str>, color: Option<u8>) -> CmdResult {
        let account = self.note_account(uid)?;
        let remote = self.notes_sync(&account);
        let now = self.clock.now;
        let p = self.pim_mut(&account);
        let Some(n) = p.notes.iter_mut().find(|n| n.note.uid == uid) else { return Err(CmdError::Params(format!("no note `{uid}`"))) };
        let before = n.note.clone();
        if let Some(t) = text {
            n.note.text = cap_note(t);
        }
        if let Some(c) = color {
            n.note.color = c.min(mailcraft_model::pim::NOTE_COLORS - 1);
        }
        if n.note == before {
            return Ok(serde_json::json!({"uid": uid, "changed": false}));
        }
        n.note.modified = now;
        n.dirty |= remote;
        self.after_pim_change(&account, remote);
        Ok(serde_json::json!({"uid": uid}))
    }

    /// A note's file `index` (in [`Note::kept_files`]'s order): its name and bytes.
    ///
    /// [`Note::kept_files`]: mailcraft_model::pim::Note::kept_files
    pub fn note_file(&self, uid: &str, index: usize) -> Result<(String, Vec<u8>), CmdError> {
        let note = self
            .pim
            .iter()
            .filter(|(a, _)| self.reaches(a))
            .flat_map(|(_, p)| &p.notes)
            .find(|n| n.note.uid == uid)
            .ok_or_else(|| CmdError::Params(format!("no note `{uid}`")))?;
        let files = note.note.kept_files();
        let f = files.get(index).ok_or_else(|| CmdError::Params(format!("the note has no file {index}")))?;
        let data = mailcraft_mime::decode_base64(f.base64).ok_or_else(|| CmdError::Failed(format!("{} couldn't be read", f.file_name())))?;
        Ok((mailcraft_mime::sanitize_filename(f.file_name()), data))
    }

    pub fn delete_note(&mut self, uid: &str) -> CmdResult {
        let account = self.note_account(uid)?;
        let p = self.pim_mut(&account);
        let mut remote = false;
        for n in p.notes.iter().filter(|n| n.note.uid == uid && !n.href.is_empty()) {
            remote = true;
            p.deleted.push(Tombstone { href: n.href.clone(), etag: n.etag.clone(), ..Default::default() });
        }
        p.notes.retain(|n| n.note.uid != uid);
        self.after_pim_change(&account, remote);
        Ok(serde_json::json!({"deleted": uid}))
    }
}

/// Most notes an account keeps, and most characters in one.
const MAX_NOTES: usize = 5_000;
const MAX_NOTE_CHARS: usize = 100_000;

fn cap_note(text: &str) -> String {
    text.chars().take(MAX_NOTE_CHARS).collect()
}

pub(crate) fn check_event(e: &CalEvent) -> Result<(), CmdError> {
    if e.summary.trim().is_empty() {
        return Err(CmdError::Params("give the event a title".into()));
    }
    if e.end < e.start {
        return Err(CmdError::Params("the event ends before it starts".into()));
    }
    if e.end.saturating_sub(e.start) > 366 * 86_400 {
        return Err(CmdError::Params("an event can last a year at most".into()));
    }
    Ok(())
}

fn check_card(c: &Card) -> Result<(), CmdError> {
    if c.display().trim().is_empty() {
        return Err(CmdError::Params("give the contact a name or an address".into()));
    }
    for e in &c.emails {
        if !addr::is_valid_email(e.value.trim()) {
            return Err(CmdError::Params(format!("`{}` is not an email address", e.value)));
        }
    }
    Ok(())
}

/// Unix seconds a time given to a command must stay within, either side of 1970 (about 12,000
/// years): a calendar's sums with times past it overflow.
pub(crate) const MAX_SECONDS: i64 = 400_000_000_000;

/// A local date (`YYYY-MM-DD`, all day) or date and time (`YYYY-MM-DDTHH:MM`, seconds after it
/// or not, a space for the `T` or not), or Unix seconds, as (Unix seconds, all day), read in
/// `clock`'s time zone; all-day dates come back at UTC midnight (as events keep them).
pub fn parse_local(s: &str, clock: &Clock) -> Option<(i64, bool)> {
    let s = s.trim();
    if let Ok(n) = s.parse::<i64>() {
        return (-MAX_SECONDS..MAX_SECONDS).contains(&n).then_some((n, false));
    }
    let num = |a: usize, b: usize| s.get(a..b).filter(|x| x.bytes().all(|c| c.is_ascii_digit())).and_then(|x| x.parse::<i64>().ok());
    let (y, m, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    if s.get(4..5) != Some("-") || s.get(7..8) != Some("-") || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let day = days_from_civil(y, u32::try_from(m).ok()?, u32::try_from(d).ok()?);
    if s.len() == 10 {
        return Some((day * 86_400, true));
    }
    if !matches!(s.get(10..11), Some("T" | " ")) {
        return None;
    }
    let (h, mi) = (num(11, 13)?, num(14, 16)?);
    if h > 23 || mi > 59 || s.get(13..14) != Some(":") {
        return None;
    }
    // Seconds may follow; nothing else (`13:30 PM` is no time, not half past one).
    match s.len() {
        16 => {}
        19 if s.get(16..17) == Some(":") && num(17, 19).is_some_and(|sec| sec < 60) => {}
        _ => return None,
    }
    Some((clock.utc(day * 86_400 + h * 3600 + mi * 60), false))
}
