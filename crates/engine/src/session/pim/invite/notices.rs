//! Meeting messages and a calendar server that schedules (RFC 6638; see `ical::scheduling`).
//!
//! MailCraft stays the one that mails invitations, changes, cancellations and answers, so each
//! guest gets one and the organizer one answer wherever they are; the server is told to send
//! none (`SCHEDULE-AGENT=CLIENT`). On such a server they wait for it ([`Notice`]): an
//! invitation or change goes with the version the server stored (SOGo raises its `SEQUENCE`, and
//! the copy it puts in a colleague's calendar is that version), a cancellation once the server
//! deleted the meeting (so a guest taking it in doesn't delete a copy the server still keeps, and
//! answer "declined" through it). A guest's answer to a meeting the server put in the calendar
//! itself (a colleague's on the same server) is the server's to take on, as it does whatever it's
//! told; one to a meeting MailCraft put there from the invitation's mail is mailed.
//!
//! Exchange (EWS, and Microsoft 365 through Graph) gives the user's answer to a meeting in their
//! own calendar there itself, and mails it to the organizer: MailCraft gives it with the copy,
//! and mails only what it can't.
//!
//! Microsoft Graph sends the invitations of a meeting stored there itself: MailCraft doesn't. Nor
//! does an account with calendars and contacts only (issue #61), which has no mail to send them
//! with: on a server that schedules, the server sends them and the answers.

use mailcraft_model::pim::{EWS_CALENDAR, MAX_NOTICES, Notice, is_server_calendar};

use super::*;

/// How a meeting message goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// By mail, now.
    Now,
    /// By mail, once the calendar server has the change (a [`Notice`]).
    Wait,
    /// Not by MailCraft: the server sends it.
    Server,
}

impl Session {
    /// How the messages of the user's meeting `uid` in `account` go (its copy as it is now).
    pub fn meeting_route(&self, account: &str, uid: &str) -> Route {
        let Some(p) = self.pim.get(account) else { return Route::Now };
        let mut calendars = p.events.iter().filter(|e| e.event.uid == uid && !p.is_theirs(&e.calendar)).map(|e| e.calendar.as_str());
        let Some(calendar) = calendars.next() else { return Route::Now };
        self.route_in(account, calendar)
    }

    /// [`Session::meeting_route`], of the copy in `calendar`.
    pub(super) fn route_in(&self, account: &str, calendar: &str) -> Route {
        if self.account(account).is_some_and(|a| a.config.graph.is_some()) && calendar != LOCAL {
            return Route::Server;
        }
        self.calendar_route(account, calendar)
    }

    /// How meeting messages about a copy in this calendar go.
    fn calendar_route(&self, account: &str, calendar: &str) -> Route {
        let schedules = self.pim.get(account).is_some_and(|p| p.auto_schedule) && is_server_calendar(calendar);
        match schedules {
            true if self.account(account).is_some_and(|a| a.config.is_calendar_only()) => Route::Server,
            true => Route::Wait,
            false => Route::Now,
        }
    }

    /// Tell the guests of the user's meeting of it (`REQUEST`) or that it's off (`CANCEL`), as
    /// its route says. A cancellation waits for the server to delete `href` (empty: nothing
    /// stored there). Returns how many guests are told (or will be).
    pub fn tell_guests(&mut self, account: &str, event: &CalEvent, method: &str, route: Route, href: &str) -> Result<usize, CmdError> {
        let me = self.account(account).map(|a| a.config.email.to_ascii_lowercase()).unwrap_or_default();
        let guests = event.attendees.iter().filter(|a| !a.email.eq_ignore_ascii_case(&me) && addr::is_valid_email(&a.email)).count();
        match route {
            Route::Server => Ok(0),
            // Called off before the server had it: the invitation still waiting goes too, and the
            // guests, never invited, hear nothing.
            Route::Wait if method == "CANCEL" && href.is_empty() && event.recurrence_id.is_none() => {
                let p = self.pim_mut(account);
                let never_sent = p.notices.iter().any(|n| n.uid == event.uid && n.method == "REQUEST");
                // Its updates waiting too: the guests never had it.
                p.notices.retain(|n| !(n.uid == event.uid && matches!(n.method.as_str(), "REQUEST" | "UPDATE")) || !never_sent);
                self.save_pim(account);
                if never_sent { Ok(0) } else { self.send_invitations(event, account, method) }
            }
            Route::Wait => {
                let n = Notice { uid: event.uid.clone(), method: method.into(), event: event.clone(), href: href.into(), ..Default::default() };
                self.add_notice(account, n);
                Ok(guests)
            }
            Route::Now => self.send_invitations(event, account, method),
        }
    }

    /// Send the organizer the user's answer: now, or once the server has it, when the copy is in
    /// a calendar of a server that schedules (`calendar`). `copy` is the user's copy as it was
    /// before the answer: a declined one is deleted (its item on the server, if any).
    pub(super) fn answer_organizer(
        &mut self,
        account: &str,
        calendar: &str,
        copy: &[StoredEvent],
        event: &CalEvent,
        stat: &str,
    ) -> Result<(), CmdError> {
        let deleted = stat == "DECLINED"
            && event.recurrence_id.is_none()
            && !self.pim.get(account).is_some_and(|p| p.events.iter().any(|e| e.event.uid == event.uid));
        let href = if deleted { copy.iter().find(|e| !e.href.is_empty()).map(|e| e.href.clone()).unwrap_or_default() } else { String::new() };
        // Never stored there: nothing to wait for, and nobody but MailCraft tells the organizer.
        let nothing_stored = deleted && href.is_empty();
        // Exchange (EWS, Graph) gives an answer to a meeting in the account's own calendar itself,
        // as Outlook gives it there (on its copy, sent with the copy), and mails the organizer:
        // MailCraft doesn't, beside it. One with no copy there (never stored, or deleted) is
        // mailed now; one its copy can't take (the user's own there) once the sync says so
        // (`DavSync::mail_answers`).
        if matches!(stat, "ACCEPTED" | "TENTATIVE" | "DECLINED") && self.answers_on_server(account, calendar) {
            if deleted || !copy.iter().any(|e| !e.href.is_empty()) {
                return self.send_reply(account, event, stat);
            }
            let n = Notice { uid: event.uid.clone(), method: "REPLY".into(), answer: stat.into(), event: event.clone(), ..Default::default() };
            self.add_notice(account, n);
            return Ok(());
        }
        match self.calendar_route(account, calendar) {
            // The server answers for an account with no mail (it has the answer in the copy).
            Route::Server => return Ok(()),
            Route::Now => return self.send_reply(account, event, stat),
            Route::Wait if nothing_stored => return self.send_reply(account, event, stat),
            Route::Wait => {}
        }
        let by_mail =
            copy.iter().any(|e| ical::is_guest_copy(&e.event)) || self.pim.get(account).is_some_and(|p| p.guest_copies.contains(&event.uid));
        let n = Notice { uid: event.uid.clone(), method: "REPLY".into(), answer: stat.into(), event: event.clone(), href, by_mail };
        self.add_notice(account, n);
        Ok(())
    }

    /// Whether the server answers meetings in `account`'s `calendar` itself ([`Self::answer_organizer`]):
    /// an Exchange (EWS) account's own calendar, or one of a Microsoft 365 (Graph) account's own
    /// (not a colleague's opened there).
    pub(super) fn answers_on_server(&self, account: &str, calendar: &str) -> bool {
        let Some(a) = self.account(account) else { return false };
        match (&a.config.graph, &a.config.ews) {
            (Some(_), _) => is_server_calendar(calendar),
            (None, Some(_)) => calendar == EWS_CALENDAR,
            (None, None) => false,
        }
    }

    /// Keep a message to send once the server has the change: the newest of each kind only.
    fn add_notice(&mut self, account: &str, n: Notice) {
        let p = self.pim_mut(account);
        if n.method != "CANCEL" {
            p.notices.retain(|x| !(x.uid == n.uid && x.method == n.method && x.event.recurrence_id == n.event.recurrence_id));
        }
        p.notices.push(n);
        if p.notices.len() > MAX_NOTICES {
            let extra = p.notices.len() - MAX_NOTICES;
            p.notices.drain(..extra);
        }
        self.save_pim(account);
    }

    /// After a sync of the account's calendars: the guest copies MailCraft put there learnt, and
    /// the messages whose change the server now has, sent.
    pub(crate) fn after_dav_sync(&mut self, account: &str) {
        let Some(p) = self.pim.get_mut(account) else { return };
        let marked: Vec<String> = p.events.iter().filter(|e| ical::is_guest_copy(&e.event)).map(|e| e.event.uid.clone()).collect();
        for uid in marked {
            if !p.guest_copies.contains(&uid) {
                p.guest_copies.push(uid);
            }
        }
        let events = &p.events;
        let notices = &p.notices;
        p.guest_copies.retain(|u| events.iter().any(|e| &e.event.uid == u) || notices.iter().any(|n| &n.uid == u));
        if p.notices.is_empty() {
            return;
        }
        let theirs = p.theirs();
        let mut ready: Vec<(Notice, Option<CalEvent>)> = Vec::new();
        let mut waiting: Vec<Notice> = Vec::new();
        for n in std::mem::take(&mut p.notices) {
            let parts: Vec<&StoredEvent> = p.events.iter().filter(|e| e.event.uid == n.uid && !theirs.contains(&e.calendar)).collect();
            let pending = parts.iter().any(|e| e.dirty || (e.href.is_empty() && e.calendar != LOCAL))
                || (!n.href.is_empty() && p.deleted.iter().any(|t| t.href == n.href));
            if pending {
                waiting.push(n);
            } else {
                let master = parts.iter().find(|e| e.event.recurrence_id.is_none()).or_else(|| parts.first()).map(|e| e.event.clone());
                // An update of one occurrence: that occurrence as stored, not the series (issue
                // #235: its mail named the series' start, and sent the guests the whole series).
                let own = n
                    .event
                    .recurrence_id
                    .filter(|_| matches!(n.method.as_str(), "REQUEST" | "UPDATE"))
                    .and_then(|at| parts.iter().find(|e| e.event.recurrence_id == Some(at)).map(|e| e.event.clone()));
                ready.push((n, own.or(master)));
            }
        }
        p.notices = waiting;
        let guest_copies = p.guest_copies.clone();
        self.save_pim(account);
        for (n, stored) in ready {
            // A message that can't go (the account gone) isn't kept: it would never go.
            let _ = self.send_notice(account, n, stored, &guest_copies);
        }
    }

    /// Send a message whose change the server has: `stored` is the meeting as stored now.
    fn send_notice(&mut self, account: &str, n: Notice, stored: Option<CalEvent>, guest_copies: &[String]) -> Result<usize, CmdError> {
        match n.method.as_str() {
            // The version the server stored, unless the server mailed the guests itself after all
            // (it says it delivered them: one that doesn't do as `SCHEDULE-AGENT` asks). Gone
            // meanwhile, it isn't sent.
            "REQUEST" | "UPDATE" => match stored {
                Some(s) if !s.server_delivered => self.send_invitations(&s, account, &n.method),
                _ => Ok(0),
            },
            "CANCEL" => {
                let mut e = n.event;
                // One occurrence off: as new as the series the server keeps.
                if let Some(s) = &stored {
                    e.sequence = e.sequence.max(s.sequence);
                }
                self.send_invitations(&e, account, "CANCEL")
            }
            "REPLY" => {
                let by_mail = n.by_mail || guest_copies.contains(&n.uid) || stored.as_ref().is_some_and(ical::is_guest_copy);
                if by_mail {
                    self.send_reply(account, &n.event, &n.answer)?;
                    Ok(1)
                } else {
                    Ok(0)
                }
            }
            _ => Ok(0),
        }
    }
}
