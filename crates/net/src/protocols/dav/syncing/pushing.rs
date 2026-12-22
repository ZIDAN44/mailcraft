//! What changed here, sent to the server: deletions, events, cards and tasks.

use std::collections::BTreeMap;

use mailcraft_model::pim::Tombstone;

use super::answers::{answers_more, unanswered};
use super::*;

impl Run<'_> {
    /// Deletions made here. One the server doesn't allow (SOGo's roles) is given up and the
    /// event read again, so it's back as it is there; so is one changed there since it was
    /// read (412: another device's change, or a task moved to another list meanwhile), said so.
    /// It was tried again at every sync, with the same version, refused each time.
    ///
    /// A deletion goes only while its own part's server is known: a contact's while the contacts'
    /// home is, an event's or task's while the calendars' is. One server may hold both, and a part
    /// not found there (or refused, Google's) waits until it's found again.
    pub(super) fn push_deletions(&self, out: &mut DavSync, refetch: &mut Vec<String>) -> Result<()> {
        let known = (out.caldav_home.is_some(), out.carddav_home.is_some());
        for t in self.pim.deleted.iter().filter(|t| self.ours(&t.href) && self.part_known(&t.href, known)) {
            let removed = match t.guest_uid.as_str() {
                "" => self.dav.remove(&t.href, &t.etag),
                uid => self.remove_quietly(t, uid),
            };
            match removed {
                Ok(Ok(())) => out.deleted.push(t.href.clone()),
                Ok(Err(Refused::Forbidden)) => {
                    out.errors.push(format!("the server doesn't allow deleting {}", t.href.rsplit('/').next().unwrap_or_default()));
                    out.deleted.push(t.href.clone());
                    refetch.push(t.href.clone());
                }
                Ok(Err(Refused::Changed)) => {
                    out.errors
                        .push(format!("{} changed on the server meanwhile, so it wasn't deleted", t.href.rsplit('/').next().unwrap_or_default()));
                    out.deleted.push(t.href.clone());
                    refetch.push(t.href.clone());
                }
                Ok(Err(r)) => out.errors.push(r.to_string()),
                // Google refusing the token this server (a sign-in that granted the calendars and
                // not the contacts, or the other way): kept to delete, said once, and the rest
                // syncs; what's refused is then dropped as when it isn't found.
                Err(e) => match self.dav.permission_refused(&e) {
                    Some(why) => {
                        if !out.errors.contains(&why) {
                            out.errors.push(why);
                        }
                    }
                    None if matches!(e, NetError::Auth(_)) => return Err(e),
                    None => out.errors.push(e.to_string()),
                },
            }
        }
        Ok(())
    }

    /// Whether the server of the part an item at `href` is in is known this sync (`known`: the
    /// calendars', the contacts'; see [`Run::push_deletions`]); an item of no collection kept here
    /// goes as before.
    fn part_known(&self, href: &str, (calendars, contacts): (bool, bool)) -> bool {
        let under = |id: &str| !id.is_empty() && href.starts_with(id);
        if self.pim.books.iter().any(|b| under(&b.id)) {
            return contacts;
        }
        if self.pim.calendars.iter().any(|c| under(&c.id)) || self.pim.task_lists.iter().any(|l| under(&l.id)) {
            return calendars;
        }
        true
    }

    /// Changes made here, per item (an event with its changed instances), in the calendar it's
    /// in (a colleague's copy of the same meeting isn't part of it). Each item's parts are
    /// gathered in one pass, in the order the items are kept.
    pub(super) fn push_events(&self, out: &mut DavSync, refetch: &mut Vec<String>) -> Result<()> {
        let mut items: BTreeMap<(&str, &str), Vec<&StoredEvent>> = BTreeMap::new();
        for e in self.pim.events.iter().filter(|e| e.calendar != LOCAL) {
            items.entry((e.event.uid.as_str(), e.calendar.as_str())).or_default().push(e);
        }
        for ((uid, calendar), parts) in items {
            if parts.iter().any(|e| e.dirty) {
                self.push_event(uid, calendar, &parts, out, refetch)?;
            }
        }
        Ok(())
    }

    /// One changed item: stored, or what's done when the server holds it already, or refuses it.
    fn push_event(&self, uid: &str, calendar: &str, parts: &[&StoredEvent], out: &mut DavSync, refetch: &mut Vec<String>) -> Result<()> {
        let Some(master) = parts.iter().find(|e| e.event.recurrence_id.is_none()).or_else(|| parts.first()) else { return Ok(()) };
        let url = if master.href.is_empty() {
            format!("{}/{}", master.calendar.trim_end_matches('/'), resource_name(uid, "ics"))
        } else {
            master.href.clone()
        };
        if !self.ours(&url) {
            return Ok(());
        }
        let etag = (!master.href.is_empty()).then_some(master.etag.as_str());
        // A new meeting the calendar may have already: SOGo puts a meeting in the calendar of
        // each of its users invited itself, under the organizer's item name (MailCraft's names
        // it by its uid too), before the invitation's mail is taken in here; and it stores a new
        // item over one of the same name, though asked not to (If-None-Match). Looked for first.
        // One the server names on another server isn't written to: its password would go there.
        let found = match master.href.is_empty() && master.event.organizer.is_some() {
            true => match the_servers(self.dav, calendar, uid, self.local) {
                Err(e @ NetError::Auth(_)) => return Err(e),
                found => found.ok().flatten().filter(|f| self.ours(&f.0)),
            },
            false => None,
        };
        // Who sends this meeting's invitations or answers (see `ical::scheduling`). A copy found
        // that MailCraft put there (on another computer) is one the server never had, too.
        let none_found = found.as_ref().is_none_or(|(.., theirs)| theirs.iter().any(ical::is_guest_copy));
        let mut role = Role::of(&self.at, self.pim, parts, self.schedules, none_found);
        // Not answered yet: on the server too (issue #537), for the server to send the answer
        // when it's given in another program.
        if role == Role::GuestCopy && !answered(&self.at, parts) {
            role = Role::Unanswered;
        }
        let events: Vec<CalEvent> = parts.iter().map(|p| role.prepare(&p.event)).collect();
        let data = ical::write_for_server(&events, self.now);
        // Moved here to another calendar (issue #279): moved there first, then stored over.
        let (url, etag) = match self.moving(calendar, master) {
            None => (url, etag.map(str::to_string)),
            Some(to) if !self.ours(&to) => {
                out.errors.push(format!("{}: its calendar isn't on the server it's on, so it wasn't moved", master.event.summary));
                return Ok(());
            }
            Some(to) => match self.dav.relocate(&master.href, &to, &master.etag) {
                // Moved, its etag not said nor read: the server's copy is taken, read again.
                Ok(Ok(tag)) if tag.is_empty() => {
                    for p in parts {
                        out.pushed_events.push(StoredEvent { href: to.clone(), etag: String::new(), dirty: false, ..(*p).clone() });
                    }
                    refetch.push(to);
                    return Ok(());
                }
                // Moved, nothing else changed: as it is there (stored over, Nextcloud would send
                // the guests the meeting again).
                Ok(Ok(tag)) if self.as_there(calendar, &to, parts) => {
                    for p in parts {
                        out.pushed_events.push(StoredEvent { href: to.clone(), etag: tag.clone(), dirty: false, ..(*p).clone() });
                    }
                    return Ok(());
                }
                Ok(Ok(tag)) => (to, Some(tag)),
                // Changed there since it was read: as a change refused for that.
                Ok(Err(r @ Refused::Changed)) => return self.refused(role, master, parts, r, out, refetch),
                Err(e @ NetError::Auth(_)) => return Err(e),
                // Refused (a server that moves nothing, or not between these calendars): an event
                // copied there, then deleted here. Not a meeting: a server that schedules takes a
                // second item of it as a new invitation (Stalwart sends the guests one), so it
                // stays where it is, said, the server's copy read again.
                _ if parts.iter().any(|p| !p.event.attendees.is_empty()) => {
                    out.errors.push(format!("{}: the server won't move a meeting to another calendar, so it stays in its own", master.event.summary));
                    theirs_kept(uid, master.href.clone(), out, refetch);
                    return Ok(());
                }
                _ => return self.copied(&to, master, parts, &data, out),
            },
        };
        // Stored over the calendar's own copy (its address and etag).
        let over = |(href, tag): (String, String)| self.store_over(role, calendar, &href, &tag, &events).map(|r| r.map(|t| (href, t)));
        let stored = match found.map(|f| over_theirs(f, parts, master.event.sequence)) {
            Some(Err(href)) => {
                theirs_kept(uid, href, out, refetch);
                return Ok(());
            }
            Some(Ok(found)) => over(found),
            None if !master.href.is_empty() => over((url.clone(), etag.unwrap_or_default())),
            None => match self.dav.store(&url, CALENDAR_DATA, &data, None) {
                // A new one the calendar has already, under another name (409, "Event UID
                // already in use"), or under this one (412 to `If-None-Match`, issue #447: a
                // meeting a server put in the calendar of a guest who's one of its users, under
                // the name MailCraft gives it, and that wasn't found by its uid; each sync said
                // "changed on the server meanwhile", and the answer never got there): the same.
                Ok(Err(r @ (Refused::UidTaken | Refused::Changed))) => {
                    let found = match r {
                        Refused::Changed => holding(self.dav, calendar, std::slice::from_ref(&url), uid, self.local),
                        _ => the_servers(self.dav, calendar, uid, self.local),
                    };
                    match found {
                        Ok(Some(f)) if self.ours(&f.0) => match over_theirs(f, parts, master.event.sequence) {
                            Err(href) => {
                                theirs_kept(uid, href, out, refetch);
                                return Ok(());
                            }
                            Ok(found) => over(found),
                        },
                        Ok(_) => Ok(Err(r)),
                        Err(e) => Err(e),
                    }
                }
                r => r.map(|r| r.map(|t| (url.clone(), t))),
            },
        };
        match stored {
            Ok(Ok((href, new))) => {
                if role.guests() {
                    out.guest_copies.push(uid.to_string());
                }
                for p in parts {
                    out.pushed_events.push(StoredEvent { href: href.clone(), etag: new.clone(), dirty: false, ..(*p).clone() });
                }
            }
            Ok(Err(r @ (Refused::Forbidden | Refused::Changed))) if !master.href.is_empty() => {
                self.refused(role, master, parts, r, out, refetch)?;
            }
            Ok(Err(r)) => out.errors.push(format!("{}: {r}", master.event.summary)),
            Err(e @ NetError::Auth(_)) => return Err(e),
            Err(e) => {
                // Stored halfway, it's still MailCraft's to answer for.
                if role.guests() {
                    out.guest_copies.push(uid.to_string());
                }
                out.errors.push(format!("{}: {e}", master.event.summary));
            }
        }
        Ok(())
    }

    /// Store `events` over the item at `href` (its version `etag`). A guest's copy MailCraft
    /// answers for, on SOGo, goes there without its guests first ([`Run::without_guests`]).
    pub(super) fn store_over(
        &self,
        role: Role,
        calendar: &str,
        href: &str,
        etag: &str,
        events: &[CalEvent],
    ) -> Result<std::result::Result<String, Refused>> {
        let data = ical::write_for_server(events, self.now);
        let mut etag = etag.to_string();
        if role.guests() && is_sogo(href) {
            match self.without_guests(calendar, href, &etag, events)? {
                Ok(tag) => etag = tag,
                Err(r) => return Ok(Err(r)),
            }
            // The server's copy has no guests now: refused, it's not one to take in place of
            // the user's, which stays changed here and goes again at the next sync.
            return match self.dav.store(href, CALENDAR_DATA, &data, Some(&etag))? {
                Err(r) => Err(NetError::No(r.to_string())),
                stored => Ok(stored),
            };
        }
        self.dav.store(href, CALENDAR_DATA, &data, Some(&etag))
    }

    /// The guest's copy at `href` stored over with no organizer and no guests, and its version
    /// then. SOGo mails the organizer itself for any answer changed in a copy it has, and for one
    /// deleted, whatever `SCHEDULE-AGENT` and `Schedule-Reply` say (seen on Mailcow); not for a
    /// copy that was no meeting just before. So the answer MailCraft mails is the only one. Left
    /// so by a sync cut off in between, it's gone on with.
    fn without_guests(&self, calendar: &str, href: &str, etag: &str, events: &[CalEvent]) -> Result<std::result::Result<String, Refused>> {
        let Some(uid) = events.first().map(|e| e.uid.as_str()) else { return Ok(Err(Refused::Changed)) };
        let bare: Vec<CalEvent> =
            events.iter().map(|e| CalEvent { organizer: None, attendees: Vec::new(), client_scheduled: false, ..Role::Plain.prepare(e) }).collect();
        let there = || holding(self.dav, calendar, &[href.to_string()], uid, self.local);
        match self.dav.store(href, CALENDAR_DATA, &ical::write_for_server(&bare, self.now), Some(etag))? {
            Ok(tag) if !tag.is_empty() => Ok(Ok(tag)),
            // Its version not said: read.
            Ok(_) => Ok(there()?.map(|f| f.1).ok_or(Refused::Changed)),
            Err(Refused::Changed) => {
                Ok(there()?.filter(|f| f.3.iter().all(|e| e.organizer.is_none() && e.attendees.is_empty())).map(|f| f.1).ok_or(Refused::Changed))
            }
            Err(r) => Ok(Err(r)),
        }
    }

    /// Delete the user's own copy of someone else's meeting (`uid`) that MailCraft put there and
    /// answers for: the server tells the organizer nothing of it.
    fn remove_quietly(&self, t: &Tombstone, uid: &str) -> Result<std::result::Result<(), Refused>> {
        if !is_sogo(&t.href) {
            return self.dav.remove_unanswered(&t.href, &t.etag);
        }
        // Where it is on the server: the calendar it was moved to here since may be another.
        let folder = t.href.rsplit_once('/').map_or("", |(c, _)| c);
        let there = !t.calendar.is_empty() && t.href.starts_with(&format!("{}/", t.calendar.trim_end_matches('/')));
        let calendar = if there { t.calendar.as_str() } else { folder };
        // The server's own copy, as it's to have its uid and its times: gone already, nothing's left.
        let Some((_, etag, _, events)) = holding(self.dav, calendar, std::slice::from_ref(&t.href), uid, self.local)? else {
            return self.dav.remove(&t.href, &t.etag);
        };
        // Changed there since it was read, and still a meeting: as a deletion refused for that.
        if !t.etag.is_empty() && etag != t.etag && events.iter().any(|e| e.organizer.is_some()) {
            return Ok(Err(Refused::Changed));
        }
        match self.without_guests(calendar, &t.href, &etag, &events)? {
            Ok(tag) => {
                let removed = self.dav.remove(&t.href, &tag)?;
                // Not allowed: the whole meeting again, as it comes back here.
                if removed.is_err() {
                    let _ = self.dav.store(&t.href, CALENDAR_DATA, &ical::write_for_server(&events, self.now), Some(&tag))?;
                }
                Ok(removed)
            }
            Err(r) => Ok(Err(r)),
        }
    }

    /// Whether the item at `href` holds these parts as they are here: read and compared, as the
    /// sync reads it (so one moved and changed in nothing else isn't stored over).
    fn as_there(&self, calendar: &str, href: &str, parts: &[&StoredEvent]) -> bool {
        let Ok(got) = self.dav.multiget(Kind::Calendars, calendar, &[href.to_string()]) else { return false };
        let Some((_, _, data)) = got.into_iter().next() else { return false };
        let read = ical::parse_in(&data, self.local).events;
        read.len() == parts.len() && parts.iter().all(|p| read.contains(&p.event))
    }

    /// Where an item moved here to another calendar goes (issue #279): under its name in
    /// `calendar`, when it's stored in another one.
    fn moving(&self, calendar: &str, master: &StoredEvent) -> Option<String> {
        let collection = format!("{}/", calendar.trim_end_matches('/'));
        if master.href.is_empty() || master.href.starts_with(&collection) {
            return None;
        }
        let name = master.href.trim_end_matches('/').rsplit('/').next().filter(|n| !n.is_empty())?;
        Some(format!("{collection}{name}"))
    }

    /// A move of an event (not a meeting) the server refused: a copy stored in the other calendar
    /// (`to`), then the item where it was deleted. Not stored there: said, and tried again at the
    /// next sync.
    fn copied(&self, to: &str, master: &StoredEvent, parts: &[&StoredEvent], data: &str, out: &mut DavSync) -> Result<()> {
        let what = &master.event.summary;
        let tag = match self.dav.store(to, CALENDAR_DATA, data, None) {
            Ok(Ok(tag)) => tag,
            Err(e @ NetError::Auth(_)) => return Err(e),
            Ok(Err(r)) => {
                out.errors.push(format!("{what}: not moved to its calendar ({r})"));
                return Ok(());
            }
            Err(e) => {
                out.errors.push(format!("{what}: not moved to its calendar ({e})"));
                return Ok(());
            }
        };
        match self.dav.remove(&master.href, &master.etag) {
            Ok(Ok(())) => {}
            Err(e @ NetError::Auth(_)) => return Err(e),
            Ok(Err(r)) => out.errors.push(format!("{what}: its copy in the calendar it was in wasn't deleted ({r})")),
            Err(e) => out.errors.push(format!("{what}: its copy in the calendar it was in wasn't deleted ({e})")),
        }
        for p in parts {
            out.pushed_events.push(StoredEvent { href: to.to_string(), etag: tag.clone(), dirty: false, ..(*p).clone() });
        }
        Ok(())
    }

    /// Contacts changed here.
    pub(super) fn push_cards(&self, out: &mut DavSync, refetch: &mut Vec<String>) -> Result<()> {
        for c in self.pim.cards.iter().filter(|c| c.dirty && c.book != LOCAL) {
            let url =
                if c.href.is_empty() { format!("{}/{}", c.book.trim_end_matches('/'), resource_name(&c.card.uid, "vcf")) } else { c.href.clone() };
            if !self.ours(&url) {
                continue;
            }
            let data = vcard::write(&c.card);
            let etag = (!c.href.is_empty()).then_some(c.etag.as_str());
            let stored = match self.dav.store(&url, CARD_DATA, &data, etag) {
                Ok(Err(Refused::Changed)) => self.card_changed_there(c, &url, &data, out, refetch),
                // Not the user's to change after all: given up, as an event's change is.
                Ok(Err(r @ Refused::Forbidden)) if !c.href.is_empty() => {
                    out.errors.push(format!("{}: {r}; the server's copy is kept", c.card.display()));
                    theirs_kept(&c.card.uid, url, out, refetch);
                    continue;
                }
                r => r.map(Some),
            };
            match stored {
                Ok(Some(Ok(new))) => out.pushed_cards.push(StoredCard { href: url, etag: new, dirty: false, ..c.clone() }),
                Ok(Some(Err(r))) => out.errors.push(format!("{}: {r}", c.card.display())),
                Ok(None) => {}
                Err(e @ NetError::Auth(_)) => return Err(e),
                Err(e) => out.errors.push(format!("{}: {e}", c.card.display())),
            }
        }
        Ok(())
    }

    /// A contact changed here whose item at `url` isn't the one this change was made to (412).
    /// It was sent again with the same version, refused each time, at every sync (found for issue
    /// #508). Deleted there since: stored again, as it was changed after. New here and there
    /// already (stored by a sync whose answer never came): stored over. Changed there too: the
    /// server's copy is kept, as an event's is, and said (`None`: nothing stored).
    fn card_changed_there(
        &self,
        c: &StoredCard,
        url: &str,
        data: &str,
        out: &mut DavSync,
        refetch: &mut Vec<String>,
    ) -> Result<Option<std::result::Result<String, Refused>>> {
        let there = self.dav.multiget(Kind::Contacts, &c.book, &[url.to_string()])?.into_iter().next();
        let Some((_, tag, theirs)) = there else {
            return self.dav.store(url, CARD_DATA, data, None).map(Some);
        };
        if c.href.is_empty() && vcard::parse(&theirs).iter().any(|t| t.uid == c.card.uid) {
            return self.dav.store(url, CARD_DATA, data, Some(&tag)).map(Some);
        }
        // The very version it was made to, refused all the same: nothing changed there to take
        // in its place, so the change stays here, and is said.
        if c.href.is_empty() || tag == c.etag {
            return Ok(Some(Err(Refused::Changed)));
        }
        out.errors.push(format!("{}: {}; the server's copy is kept", c.card.display(), Refused::Changed));
        theirs_kept(&c.card.uid, url.to_string(), out, refetch);
        Ok(None)
    }
}

impl Run<'_> {
    /// Tasks changed here, each in its task list (issue #201): a `VTODO` item of its own. One
    /// the server refuses for good (a list the user may only read), or that changed there
    /// meanwhile (412), gives way to the server's copy, read again in this sync.
    pub(super) fn push_tasks(&self, out: &mut DavSync, refetch: &mut Vec<String>) -> Result<()> {
        for t in self.pim.tasks.iter().filter(|t| t.dirty && !t.list.is_empty() && !t.partial) {
            let url =
                if t.href.is_empty() { format!("{}/{}", t.list.trim_end_matches('/'), resource_name(&t.task.uid, "ics")) } else { t.href.clone() };
            if !self.ours(&url) {
                continue;
            }
            let etag = (!t.href.is_empty()).then_some(t.etag.as_str());
            let data = ical::write_calendar(&[], std::slice::from_ref(&t.task), self.now);
            let what = if t.task.title.trim().is_empty() { "a task".to_string() } else { t.task.title.clone() };
            match self.dav.store(&url, CALENDAR_DATA, &data, etag) {
                Ok(Ok(new)) => out.pushed_tasks.push(StoredTask { href: url, etag: new, dirty: false, ..t.clone() }),
                Ok(Err(r @ (Refused::Forbidden | Refused::Changed))) if !t.href.is_empty() => {
                    out.errors.push(format!("{what}: {r}"));
                    theirs_kept(&t.task.uid, t.href.clone(), out, refetch);
                }
                // New, and there's one by that name already: this task stored by a sync the
                // engine hadn't taken in yet (a real Radicale, two syncs one after the other). It's
                // read in this sync, and the engine sends the change over it, not again as new.
                Ok(Err(Refused::Changed)) => refetch.push(url),
                Ok(Err(r)) => out.errors.push(format!("{what}: {r}")),
                Err(e @ NetError::Auth(_)) => return Err(e),
                Err(e) => out.errors.push(format!("{what}: {e}")),
            }
        }
        Ok(())
    }
}

/// Who sends a meeting's invitations or answers, for the copy stored on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// The server doesn't schedule: nothing is said.
    Plain,
    /// The user's own meeting on a server that schedules: MailCraft does
    /// (`SCHEDULE-AGENT=CLIENT`).
    Organizer,
    /// The user's own copy of someone else's meeting, put on the server by MailCraft (the server
    /// never had it): MailCraft answers, and the copy is marked as such.
    GuestCopy,
    /// The same not answered yet: marked, but the server sends the answer when it's given in
    /// another program (a phone, the server's web pages), as MailCraft isn't asked then.
    Unanswered,
    /// Anything else as it is: a meeting the server put in the calendar is answered there, and
    /// the server takes the answer on.
    AsItIs,
}

impl Role {
    /// `none_found`: no copy of a new meeting was found on the server (one it put there itself).
    fn of(at: &Where, pim: &Pim, parts: &[&StoredEvent], schedules: bool, none_found: bool) -> Role {
        let Some(master) = parts.iter().find(|e| e.event.recurrence_id.is_none()).or_else(|| parts.first()) else { return Role::Plain };
        if !schedules || !at.mails {
            return Role::Plain;
        }
        let Some(organizer) = master.event.organizer.as_ref() else { return Role::AsItIs };
        if at.is_me(&organizer.email) {
            return if parts.iter().any(|p| !p.event.attendees.is_empty()) { Role::Organizer } else { Role::AsItIs };
        }
        let marked = pim.guest_copies.contains(&master.event.uid) || parts.iter().any(|p| ical::is_guest_copy(&p.event));
        if none_found && (marked || master.href.is_empty()) { Role::GuestCopy } else { Role::AsItIs }
    }

    /// Whether it's a guest's copy MailCraft put there.
    pub(super) fn guests(self) -> bool {
        matches!(self, Role::GuestCopy | Role::Unanswered)
    }

    /// The copy to store.
    pub(super) fn prepare(self, e: &CalEvent) -> CalEvent {
        let mut e = e.clone();
        match self {
            Role::Plain => e.client_scheduled = false,
            Role::Organizer => e.client_scheduled = true,
            Role::GuestCopy => {
                e.client_scheduled = true;
                ical::mark_guest_copy(&mut e);
            }
            Role::Unanswered => {
                e.client_scheduled = false;
                ical::mark_guest_copy(&mut e);
            }
            Role::AsItIs => {}
        }
        e
    }
}

/// Whether an address is SOGo's (its calendars are under `/SOGo/dav/`).
fn is_sogo(url: &str) -> bool {
    url.contains("/SOGo/")
}

/// Whether the user has answered a meeting (any part of it).
fn answered(at: &Where, parts: &[&StoredEvent]) -> bool {
    parts.iter().flat_map(|p| p.event.attendees.iter()).any(|a| at.is_me(&a.email) && !unanswered(&a.partstat))
}

/// The calendar's own item with this uid: its address, etag, newest `SEQUENCE` and events.
fn the_servers(dav: &Dav, calendar: &str, uid: &str, local: mailcraft_model::zone::Zone) -> Result<Option<(String, String, u32, Vec<CalEvent>)>> {
    let found = dav.find_uid(calendar, uid)?;
    holding(dav, calendar, &found, uid, local)
}

/// Of the items at `hrefs` in the calendar, the first that holds the meeting with this uid, as
/// [`the_servers`] gives it.
fn holding(
    dav: &Dav,
    calendar: &str,
    hrefs: &[String],
    uid: &str,
    local: mailcraft_model::zone::Zone,
) -> Result<Option<(String, String, u32, Vec<CalEvent>)>> {
    // As the server stores it: a uid kept here as its sender wrote it has what a server leaves out.
    let stored = ical::stored_uid(uid);
    for (href, etag, data) in dav.multiget(Kind::Calendars, calendar, hrefs)? {
        let events: Vec<CalEvent> = ical::parse_in(&data, local).events.into_iter().filter(|e| ical::stored_uid(&e.uid) == stored).collect();
        if let Some(sequence) = events.iter().map(|e| e.sequence).max() {
            return Ok(Some((href, etag, sequence, events)));
        }
    }
    Ok(None)
}

/// A new item the calendar holds already (`found`: [`the_servers`]): stored over it (its
/// address and etag) when it has an answer given here that the server's lacks; otherwise, as
/// when the server's is a newer version, the server's comes in its place (its address in `Err`).
/// Stored over, an answer given since on another device was undone.
fn over_theirs(found: (String, String, u32, Vec<CalEvent>), parts: &[&StoredEvent], sequence: u32) -> std::result::Result<(String, String), String> {
    let (href, tag, theirs_sequence, theirs) = found;
    if theirs_sequence > sequence || !parts.iter().any(|p| answers_more(&p.event, &theirs)) { Err(href) } else { Ok((href, tag)) }
}
