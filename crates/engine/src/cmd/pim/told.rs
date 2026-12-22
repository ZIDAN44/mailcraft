//! Whom an event's or an invitation's command mails besides doing what it says, for an AI
//! agent's question to name them (GHSA-j6hp-9m89-5m2c, found in the twenty-eighth review: a
//! meeting deleted, changed or moved mailed its guests, and the question never said so). Worked
//! out from the copy the run picks, by what it checks.

use mailcraft_model::EmailAddress;
use mailcraft_model::ical::{self, Attendee, CalEvent};
use mailcraft_model::pim::StoredEvent;

use super::*;
use crate::session::invite::Route;

/// Who a command mails, as it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// Guests of the user's own meeting.
    Guests(Vec<EmailAddress>),
    /// Whoever organizes the meeting the user is invited to.
    Organizer(EmailAddress),
    /// The people a reaction goes to.
    People(Vec<EmailAddress>),
}

impl Session {
    /// Whom `command` with `params` mails, beside anyone its params name. `None`: no one, or it
    /// wouldn't run.
    pub fn told_by(&self, command: &str, params: &Value) -> Option<Told> {
        let uid = p::str(params, "uid");
        let account = p::str(params, "account");
        let occurrence = p::i64(params, "occurrence");
        let guests = |account: &str, e: &CalEvent| {
            let to = self.guests_mailed(e, account);
            (!to.is_empty()).then_some(Told::Guests(to))
        };
        match command {
            "event.create" => {
                let account = account_param(self, params).ok()?;
                guests(&account, &event_from(self, params, CalEvent::default()).ok()?)
            }
            // Changed as the run changes it: only what's the guests' to know is sent them.
            "event.update" | "event.move" => {
                let (owner, stored) = self.find_event_in(account, uid?)?;
                let before = match occurrence.filter(|_| stored.event.repeats()) {
                    Some(at) => self.occurrence_event_in(account, uid?, at)?,
                    None => stored.event.clone(),
                };
                let after = if command == "event.update" {
                    event_from(self, params, before.clone()).ok()?
                } else {
                    let by = p::i64(params, "by")?;
                    CalEvent { start: before.start.saturating_add(by), end: before.end.saturating_add(by), ..before.clone() }
                };
                // A server that tells them calls it off for those no longer in it too.
                let off = self.server_schedules(owner, stored);
                let tells = !ical::same_for_guests(&before, &after)
                    && !self.guest_in(owner, &before)
                    && (organized_by_me(self, &after) || off && organized_by_me(self, &before));
                let mut all = after;
                if off {
                    let gone = |b: &Attendee| !all.attendees.iter().any(|a| a.email.eq_ignore_ascii_case(&b.email));
                    let gone: Vec<Attendee> = before.attendees.iter().filter(|b| gone(b)).cloned().collect();
                    all.attendees.extend(gone);
                }
                tells.then(|| guests(owner, &all)).flatten()
            }
            "event.delete" => {
                let (owner, stored) = self.find_event_in(account, uid?)?;
                let route = self.meeting_route(owner, uid?);
                // That occurrence as it is, when it's one of a series.
                let at = occurrence.filter(|_| stored.event.repeats());
                let event = match at {
                    Some(at) => self.occurrence_event_in(account, uid?, at)?,
                    None => stored.event.clone(),
                };
                // A guest's own copy gone, a server that tells the organizer says they won't come
                // (found in the twenty-ninth review). Graph tells of none but the organizer's.
                let graph = self.account(owner).is_some_and(|a| a.config.graph.is_some());
                if self.guest_in(owner, &event) {
                    let says = self.server_schedules(owner, stored) && !stored.href.is_empty() && !graph;
                    return says.then(|| self.organizer_told(owner, &event)).flatten();
                }
                // A server that tells them itself does whatever `notify` says.
                let tells = (p::bool(params, "notify") != Some(false) || route == Route::Server) && organized_by_me(self, &event);
                // Never sent its invitation, it's called off with no word to anyone.
                let unsent = route == Route::Wait
                    && at.is_none()
                    && stored.href.is_empty()
                    && self.pim.get(owner).is_some_and(|p| p.notices.iter().any(|n| Some(n.uid.as_str()) == uid && n.method == "REQUEST"));
                (tells && !unsent).then(|| guests(owner, &event)).flatten()
            }
            "event.respond" => {
                let (owner, answered) = self.event_answered(account, uid?, occurrence)?;
                self.organizer_told(&owner, &answered)
            }
            "invite.respond" => {
                let owner = self.reading.as_ref().map(|r| r.key.account.clone())?;
                self.organizer_told(&owner, &self.invite()?.event)
            }
            "invite.propose" | "invite.delegate" => {
                let uid = uid.map(str::to_string).or_else(|| self.invited_to().ok())?;
                let (owner, meeting, _) = self.newest_meeting_in(account, &uid)?;
                self.organizer_told(&owner, &meeting)
            }
            "invite.acceptProposal" => {
                let (owner, meeting, _) = self.proposed_to().ok()?;
                guests(&owner, &meeting)
            }
            "invite.declineProposal" => {
                let (_, _, guest) = self.proposed_to().ok()?;
                Some(Told::Guests(vec![EmailAddress::new(guest.name, guest.email)]))
            }
            "mail.react" => self.reaction_to(parse_key(params), p::str(params, "emoji")?).ok().map(Told::People),
            _ => None,
        }
    }

    /// Whether the server `stored` is on tells the other people in the meeting of what's done
    /// to it there: it schedules, and the meeting isn't marked as MailCraft's to tell of.
    fn server_schedules(&self, account: &str, stored: &StoredEvent) -> bool {
        // The user's copy MailCraft put there of a meeting from elsewhere goes without a word.
        let uid = &stored.event.uid;
        if mailcraft_model::ical::is_guest_copy(&stored.event) || self.pim.get(account).is_some_and(|p| p.guest_copies.contains(uid)) {
            return false;
        }
        match self.meeting_route(account, &stored.event.uid) {
            Route::Server => true,
            Route::Wait => !stored.event.client_scheduled,
            Route::Now => false,
        }
    }

    /// Who organizes `e`, when an answer to it from `account` is mailed them.
    fn organizer_told(&self, account: &str, e: &CalEvent) -> Option<Told> {
        let own = self.account(account).map(|a| a.config.email.clone()).unwrap_or_default();
        let organizer = e.organizer.as_ref().filter(|o| !o.email.trim().is_empty() && !o.email.eq_ignore_ascii_case(&own))?;
        Some(Told::Organizer(EmailAddress::new(organizer.name.clone(), organizer.email.clone())))
    }
}
