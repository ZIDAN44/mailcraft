//! Invitations as they arrive: into the calendar as tentative before they're answered (issue
//! #20), in the account's calendar on its server once that's known (issue #30).
//!
//! An account's calendars are found after its mail (the first sync, or again when the user gives
//! the calendar server's address), so an invitation can arrive before there's anywhere on the
//! server to put it. It's held until the account's calendars are found, then put there; one
//! that waited too long (the server is slow, refuses, or is never reached) goes to the calendar
//! on this computer, and moves to the server's calendar once there is one. Nothing is lost
//! either way: held invitations are kept with the calendar (`pim.json`), not just in memory.

use mailcraft_model::pim::{HeldInvite, LOCAL, is_server_calendar};

use super::*;

/// Most arrived messages of an account waiting for their bodies to be looked at for an invitation.
pub(crate) const MAX_ARRIVED_INVITES: usize = 200;
/// Most invitations held per account; more are put in the calendar on this computer at once.
pub(super) const MAX_HELD: usize = 200;
/// The largest invitation held (its calendar is kept as text until it's put in the calendar).
pub(super) const MAX_HELD_ICS: usize = 256 << 10;
/// Most bytes of invitations held per account (they are kept in the calendar's file).
const MAX_HELD_BYTES: usize = 2 << 20;
/// How long an invitation waits for the account's calendars to be found before it goes to the
/// calendar on this computer (it moves to the server's once that's found).
pub(crate) const HOLD_SECS: i64 = 180;
/// Most invitations remembered as put on this computer to move later.
const MAX_PLACED: usize = 1000;

impl Session {
    /// New mail that may hold an invitation (issue #20), or a guest's answer to the user's
    /// meeting (issue #236): looked at now when its body is here, else when it comes.
    pub(crate) fn invitations_arrived(&mut self, arrived: &[Summary]) {
        if !self.prefs.tentative_invites && !self.prefs.record_answers {
            return;
        }
        // The oldest first: a list has its newest first, and a full one keeps those that came last.
        for m in arrived.iter().rev() {
            if self.readable_raw(&m.key).is_some() {
                self.take_invitation(&m.key, None);
            } else if !self.arrived_invites.contains(&m.key) {
                // The account's oldest makes room: kept from one start to the next, a full list
                // would otherwise take nothing in again.
                let of = |k: &MessageKey| k.account == m.key.account;
                if self.arrived_invites.iter().filter(|k| of(k)).count() >= MAX_ARRIVED_INVITES
                    && let Some(oldest) = self.arrived_invites.iter().position(of)
                {
                    self.arrived_invites.remove(oldest);
                }
                self.arrived_invites.push(m.key.clone());
            }
        }
    }

    /// An arrived message's body came: its invitation, if it has one, into the calendar. Read from
    /// `raw` where it's at hand: a rule may have moved the message since, its body with it.
    pub(crate) fn invitation_body(&mut self, key: &MessageKey, raw: Option<&[u8]>) {
        if let Some(i) = self.arrived_invites.iter().position(|k| k == key) {
            self.arrived_invites.remove(i);
            self.take_invitation(key, raw.map(<[u8]>::to_vec));
            self.keep_arrived(&key.account);
        }
    }

    /// Arrived messages of `account`'s `folder` waiting for their bodies whose bodies the sync has
    /// downloaded since, looked at now (issue #473: a guest's answer waited for Record the answer).
    /// A sync shows a folder's new mail before it downloads its newest bodies (issue #357), and
    /// says nothing of each one it downloads, only that the folder changed again.
    pub(crate) fn invitations_downloaded(&mut self, account: &str, folder: &str) {
        let Some(store) = self.store.clone() else { return };
        let ready: Vec<MessageKey> =
            self.arrived_invites.iter().filter(|k| k.account == account && k.folder == folder && store.has_body(k)).cloned().collect();
        for key in ready {
            self.invitation_body(&key, None);
        }
    }

    /// Whether an account's calendars are still to be found (issue #30): it has a server that
    /// is asked for them (CalDAV, Exchange), and hasn't answered yet. An OAuth account without
    /// a calendar sign-in of its own is never asked, so never waits.
    pub fn calendars_pending(&self, account: &str) -> bool {
        let Some(a) = self.account(account) else { return false };
        let c = &a.config;
        let asked = c.graph.is_some() || c.ews.is_some() || c.oauth.is_none() || c.dav.as_ref().is_some_and(|d| d.username.is_some());
        c.has_server() && asked && self.pim.get(account).is_none_or(|p| p.dav_checked.is_none())
    }

    /// An arrived invitation into the calendar; held while the account's calendars are still to
    /// be found (issue #30). Only an invitation or a cancellation is held (a calendar sent for
    /// reading, or a guest's answer, has nothing to put in the calendar), and only so much of
    /// them: past that, one goes to the calendar on this computer at once (it moves to the
    /// server's later), so the calendar's file stays small. `raw` is its source, `None` for what
    /// the cache has. Whether anything changed.
    pub(crate) fn take_invitation(&mut self, key: &MessageKey, raw: Option<Vec<u8>>) -> bool {
        let Some((ics, sender)) = self.message_ics(key, raw) else { return false };
        // A guest's answer to the user's meeting: recorded as it comes (issue #236).
        let cal = self.calendar_of(&ics);
        if cal.method.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("REPLY")) {
            return self.take_answer(key, &cal, &sender);
        }
        if !self.prefs.tentative_invites {
            return false;
        }
        let account = key.account.clone();
        let invitation = || matches!(ical::parse_in(&ics, self.clock.local_zone()).method.as_deref(), Some("REQUEST" | "CANCEL"));
        if self.calendars_pending(&account) && ics.len() <= MAX_HELD_ICS && invitation() {
            let now = self.clock.now;
            let p = self.pim_mut(&account);
            if p.held.iter().any(|h| &h.key == key) {
                return false;
            }
            let bytes = p.held.iter().map(|h| h.ics.len()).fold(ics.len(), usize::saturating_add);
            if p.held.len() < MAX_HELD && bytes <= MAX_HELD_BYTES {
                p.held.push(HeldInvite { key: key.clone(), since: now, ics, from: sender });
                self.save_pim(&account);
                return false;
            }
        }
        self.take_calendar(&account, &ics, &sender)
    }

    /// Put an account's held invitations in its calendar, in the order they came: all of them
    /// (its calendars were found), or those that waited long enough.
    pub(crate) fn release_held(&mut self, account: &str, all: bool) {
        let now = self.clock.now;
        let gone = self.account(account).is_none();
        let Some(p) = self.pim.get_mut(account) else { return };
        if p.held.is_empty() {
            return;
        }
        // The account was removed: nowhere to put them.
        if gone {
            p.held.clear();
            return;
        }
        let (due, kept): (Vec<HeldInvite>, Vec<HeldInvite>) =
            std::mem::take(&mut p.held).into_iter().partition(|h| all || now.saturating_sub(h.since) >= HOLD_SECS);
        p.held = kept;
        if due.is_empty() {
            return;
        }
        self.save_pim(account);
        if !self.prefs.tentative_invites {
            return;
        }
        for h in due {
            self.take_calendar(account, &h.ics, &h.from);
        }
    }

    /// A meeting the user dealt with (answered or cancelled) in its message while its
    /// invitations were held: those held, no newer than the version dealt with, are let go, so
    /// a declined or cancelled meeting doesn't come back as tentative once the calendars are
    /// found. A newer update still goes in, to be seen.
    pub(super) fn forget_held(&mut self, account: &str, uid: &str, dealt: &[CalEvent]) {
        let zone = self.clock.local_zone();
        let Some(p) = self.pim.get_mut(account).filter(|p| !p.held.is_empty()) else { return };
        let before = p.held.len();
        p.held.retain(|h| {
            let cal = ical::parse_in(&h.ics, zone);
            let parts: Vec<&CalEvent> = cal.events.iter().filter(|e| e.uid == uid).collect();
            // The series dealt with covers its occurrences; an occurrence covers only itself.
            let covered = |e: &CalEvent| dealt.iter().any(|d| d.recurrence_id.is_none() || d.recurrence_id == e.recurrence_id);
            parts.is_empty() || parts.iter().any(|e| !covered(e) || newer_than(e, dealt))
        });
        if p.held.len() != before {
            self.save_pim(account);
        }
    }

    /// Invitations that waited too long for their account's calendars: into the calendar on
    /// this computer (called from [`Session::tick`]; cheap when nothing waits).
    pub(crate) fn held_invitations_due(&mut self) {
        let now = self.clock.now;
        let due: Vec<String> =
            self.pim.iter().filter(|(_, p)| p.held.iter().any(|h| now.saturating_sub(h.since) >= HOLD_SECS)).map(|(a, _)| a.clone()).collect();
        for a in due {
            self.release_held(&a, false);
        }
    }

    /// The user's answers to the invitations MailCraft put on this computer (uid, answer), those
    /// answered.
    pub(crate) fn answered_here(&self, account: &str) -> Vec<(String, String)> {
        let mine = self.my_addresses();
        let Some(p) = self.pim.get(account) else { return Vec::new() };
        p.placed
            .iter()
            .filter_map(|uid| {
                let answer = p
                    .events
                    .iter()
                    .filter(|e| &e.event.uid == uid && e.calendar == LOCAL)
                    .flat_map(|e| e.event.attendees.iter())
                    .find(|a| is_mine(&a.email, &mine))
                    .map(|a| a.partstat.clone())
                    .filter(|a| !a.is_empty() && !a.eq_ignore_ascii_case("NEEDS-ACTION"))?;
                Some((uid.clone(), answer))
            })
            .collect()
    }

    /// The account's calendars were just found or synced (issue #30): invitations MailCraft put
    /// on this computer meanwhile move to its calendar on the server; one the server has
    /// already (CalDAV scheduling put it there) keeps the server's copy, with the answer given
    /// here (`answered`, read before the sync's copy took its place). Those held go in now.
    pub(crate) fn calendars_found(&mut self, account: &str, answered: &[(String, String)]) {
        let mine = self.my_addresses();
        let me = self.account(account).map(|a| a.config.email.clone()).unwrap_or_default();
        let p = self.pim_mut(account);
        let before = (p.placed.len(), p.events.len(), p.calendars.len());
        let mut remote = false;
        if let Some(target) = p.server_calendar().filter(|_| !p.placed.is_empty()).map(|c| c.id.clone()) {
            // In the user's own calendar there: a colleague's copy of the meeting (a calendar
            // subscribed to in SOGo) isn't the one to answer in, nor one to write to.
            let own = p.own_server_calendars();
            for uid in std::mem::take(&mut p.placed) {
                let on_server = p.events.iter().any(|e| e.event.uid == uid && own.contains(&e.calendar));
                if on_server {
                    p.events.retain(|e| !(e.event.uid == uid && e.calendar == LOCAL));
                    // Still unanswered there: the answer given here.
                    if let Some((_, stat)) = answered.iter().find(|(u, _)| *u == uid) {
                        for e in p.events.iter_mut().filter(|e| e.event.uid == uid && own.contains(&e.calendar)) {
                            let unanswered = e
                                .event
                                .attendees
                                .iter()
                                .filter(|a| is_mine(&a.email, &mine))
                                .all(|a| a.partstat.is_empty() || a.partstat.eq_ignore_ascii_case("NEEDS-ACTION"));
                            if unanswered {
                                set_answer(&mut e.event, &mine, &me, stat);
                                e.dirty = true;
                                remote = true;
                            }
                        }
                    }
                    continue;
                }
                for e in p.events.iter_mut().filter(|e| e.event.uid == uid && e.calendar == LOCAL) {
                    e.calendar = target.clone();
                    e.href.clear();
                    e.etag.clear();
                    e.dirty = true;
                    remote = true;
                }
            }
            drop_empty_local(p);
        }
        // Still on this computer (no calendar on the server can take them): kept to move later.
        let left: Vec<String> = p.events.iter().filter(|e| e.calendar == LOCAL).map(|e| e.event.uid.clone()).collect();
        p.placed.retain(|u| left.contains(u));
        if remote || before != (p.placed.len(), p.events.len(), p.calendars.len()) {
            self.after_pim_change(account, remote);
        }
        self.release_held(account, true);
    }

    /// Whether `account`'s calendar is on Exchange (on premises through EWS, or Microsoft 365
    /// through Graph), whose server puts the invitations it delivers in the calendar itself.
    pub(crate) fn exchange_places_invites(&self, account: &str) -> bool {
        self.account(account).is_some_and(|a| a.config.ews.is_some() || a.config.graph.is_some())
    }

    /// An invitation put on this computer for an account with a server (its calendar there not
    /// found yet): remembered, to move there once it is.
    pub(super) fn placed_here(&mut self, account: &str, calendar: &str, uid: &str) {
        if calendar != LOCAL || self.account(account).is_none_or(AccountState::is_local) {
            return;
        }
        let p = self.pim_mut(account);
        if !p.placed.iter().any(|u| u == uid) && p.placed.len() < MAX_PLACED {
            p.placed.push(uid.to_string());
        }
    }

    /// An invitation that arrived, into the calendar before it's answered, as Outlook shows one
    /// (issue #20): a new one tentative (the user's answer `NEEDS-ACTION`), in the account's
    /// calendar, and on its server so other clients see it; an update from its organizer to one
    /// not answered yet replaces it, and one to an answered meeting changes it keeping the answer;
    /// a cancellation takes out one not answered and marks an answered one cancelled (out of the
    /// calendar's view, and so of the user's time, either way). Nothing is
    /// sent: the organizer hears only the user's own answer. One the server put in the calendar
    /// already (CalDAV scheduling) isn't added twice. Whether anything changed.
    pub(super) fn take_calendar(&mut self, account: &str, ics: &str, sender: &str) -> bool {
        let cal = self.calendar_of(ics);
        // Exchange puts an invitation in the calendar itself as it's delivered, and changes or
        // cancels it there as its organizer does, as Outlook finds it (issue #364): a copy made
        // here beside the server's had the meeting in the calendar twice. Its calendar is read
        // again instead, so the server's copy shows soon.
        if self.exchange_places_invites(account) {
            let job = Job::SyncDav { account: account.to_string() };
            if !self.jobs.contains(&job) {
                self.jobs.push(job);
            }
            // Cancelled or changed by its organizer before the answer to it was given (issue #385).
            self.drop_awaited_for(account, &cal, sender);
            return false;
        }
        let Some(uid) = meeting_of(&cal).map(str::to_string).filter(|u| !u.trim().is_empty()) else { return false };
        let mine = self.my_addresses();
        // The user's own meeting (a copy to themselves): theirs already.
        if cal.events.iter().any(|e| e.organizer.as_ref().is_some_and(|o| is_mine(&o.email, &mine))) {
            return false;
        }
        if self.invite_problem(account, &cal, sender).is_some() {
            return false;
        }
        let events: Vec<CalEvent> = cal.events.clone();
        let copy = self.stored_parts(&uid);
        // The current copy's calendar: where an occurrence of its own goes.
        let its = copy.as_ref().and_then(|(_, parts)| parts.first()).map(|e| e.calendar.clone());
        // The user's answer to a part of that copy: its own, else the series' (found in
        // GHSA-j6hp-9m89-5m2c's thirty-eighth review: whichever came first, a colleague's too, so
        // one occurrence declined was accepted again as its organizer changed it).
        let now: Vec<CalEvent> = copy.as_ref().map(|(_, p)| current_parts(p).into_iter().map(|e| e.event.clone()).collect()).unwrap_or_default();
        let answer_to = |at: Option<i64>| {
            let part = |at: Option<i64>| now.iter().find(move |s| s.recurrence_id == at);
            let given = |s: &CalEvent| s.attendees.iter().find(|a| is_mine(&a.email, &mine)).map(|a| a.partstat.clone());
            part(at).and_then(given).or_else(|| part(None).and_then(given))
        };
        let stored = copy.map(|(a, parts)| (a.to_string(), self.tentative_copy(&parts)));
        match (cal.method.as_deref(), stored) {
            (Some("REQUEST"), None) => {
                let me = self.account(account).map(|a| a.config.email.clone()).unwrap_or_default();
                let p = self.pim_mut(account);
                let calendar = p.default_calendar().map(|c| c.id.clone()).unwrap_or_else(|| LOCAL.into());
                let mut remote = false;
                for mut e in events {
                    set_answer(&mut e, &mine, &me, "NEEDS-ACTION");
                    e.attendees.iter_mut().filter(|a| is_mine(&a.email, &mine)).for_each(|a| a.rsvp = true);
                    remote |= put_occurrence(p, &calendar, e);
                }
                // The user's copy now: a colleague's of the same meeting isn't shown beside it.
                let theirs = p.theirs();
                p.events.retain(|e| !(e.event.uid == uid && theirs.contains(&e.calendar)));
                self.placed_here(account, &calendar, &uid);
                self.after_pim_change(account, remote);
                true
            }
            (Some("REQUEST"), Some((account, unanswered))) => {
                // An update: only when newer than what's there (invite_problem said so; the same
                // version, as the server or another copy of the mail put it, changes nothing).
                let p = self.pim_mut(&account);
                let newer = events
                    .iter()
                    .any(|m| p.events.iter().filter(|s| s.event.uid == uid && s.event.recurrence_id == m.recurrence_id).all(|s| newer(m, &s.event)));
                if !newer {
                    return false;
                }
                let me = self.account(&account).map(|a| a.config.email.clone()).unwrap_or_default();
                let p = self.pim_mut(&account);
                // A new occurrence goes where the series is, as it's current (found in
                // GHSA-j6hp-9m89-5m2c's thirty-seventh review: where the first copy was).
                let calendar = its.unwrap_or_else(|| LOCAL.into());
                let mut remote = false;
                for mut e in events {
                    // The user's answer stays, unless there's none yet.
                    let kept = answer_to(e.recurrence_id).filter(|_| !unanswered).unwrap_or_else(|| "NEEDS-ACTION".into());
                    set_answer(&mut e, &mine, &me, &kept);
                    remote |= put_occurrence(p, &calendar, e);
                }
                self.after_pim_change(&account, remote);
                true
            }
            (Some("CANCEL"), Some((account, unanswered))) => {
                let cancelled: Vec<Option<i64>> = events.iter().map(|e| e.recurrence_id).collect();
                let p = self.pim_mut(&account);
                let mut remote = false;
                if unanswered {
                    // Never answered: gone, as if it hadn't come.
                    remote |= cancel_parts(p, &uid, &cancelled);
                } else {
                    // Answered: marked cancelled, on the server too, as other calendars show it; the
                    // calendar here leaves cancelled meetings out, so its time is free.
                    let whole = cancelled.iter().any(Option::is_none);
                    for e in p.events.iter_mut().filter(|e| e.event.uid == uid && (whole || cancelled.contains(&e.event.recurrence_id))) {
                        e.event.status = "CANCELLED".into();
                        e.dirty |= e.calendar != LOCAL;
                        remote |= e.calendar != LOCAL;
                    }
                }
                self.after_pim_change(&account, remote);
                true
            }
            _ => false,
        }
    }
}

/// The calendar on this computer goes once it holds nothing and the server has calendars (as a
/// sync leaves it when there's nothing in it).
pub(crate) fn drop_empty_local(p: &mut Pim) {
    let server = p.calendars.iter().any(|c| is_server_calendar(&c.id));
    if server && !p.events.iter().chain(&p.twins).any(|e| e.calendar == LOCAL) {
        p.calendars.retain(|c| c.id != LOCAL);
    }
}
