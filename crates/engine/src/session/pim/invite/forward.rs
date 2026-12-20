//! Forwarding a meeting the user is invited to (issue #234), as Outlook's Forward: the
//! organizer's invitation goes to someone else as an invitation (same meeting, same version,
//! the organizer's still), with them among its guests, so their program shows it with its
//! buttons. The user's own answer and copy stay as they are; the new guest's answer goes to the
//! organizer, whose copy offers to add them (issue #236). An organizer who doesn't want it
//! forwarded says so (`X-MICROSOFT-DONOTFORWARDMEETING`), and it isn't. Whose meeting it is goes
//! by the account forwarding it (issue #469): another of the user's accounts may organize it, or
//! be who it's forwarded to.

use super::*;

/// The most people a meeting is forwarded to at once.
const MAX_FORWARD: usize = 100;

/// Whether the organizer lets `e` be forwarded (Outlook's "Allow forwarding").
pub fn forwarding_allowed(e: &CalEvent) -> bool {
    !e.extra.iter().any(|l| {
        l.split_once(':')
            .is_some_and(|(k, v)| k.trim().eq_ignore_ascii_case("X-MICROSOFT-DONOTFORWARDMEETING") && v.trim().eq_ignore_ascii_case("TRUE"))
    })
}

/// The occurrence `at` of `series` with no changes of its own, as its part.
pub(super) fn occurrence_made(series: &CalEvent, at: i64) -> Option<CalEvent> {
    ical::is_occurrence(series, at).then(|| {
        let len = series.end.saturating_sub(series.start);
        let one = CalEvent { rrule: None, rdates: Vec::new(), exdates: Vec::new(), ..series.clone() };
        CalEvent { recurrence_id: Some(at), start: at, end: at.saturating_add(len), ..one }
    })
}

/// A meeting's forward as it's sent: from which account and address, to whom, what.
pub(crate) struct ForwardPlan {
    account: String,
    from: String,
    to: Vec<EmailAddress>,
    events: Vec<CalEvent>,
    subject: String,
    body: String,
    /// The occurrence forwarded alone.
    occurrence: Option<i64>,
}

impl Session {
    /// Forward the meeting `uid` (the invitation in the open message, or one in the calendar) to
    /// `to` (addresses, as typed in a recipient box): all of it, or its occurrence `at` alone
    /// (when it repeats), as a delegation can be. `account`: whose invitation or copy it is
    /// ([`Session::newest_meeting_in`]).
    pub fn forward_meeting(&mut self, account: Option<&str>, uid: &str, to: &str, at: Option<i64>) -> CmdResult {
        let plan = self.forward_plan(account, uid, to, at)?;
        let n = plan.to.len();
        let itip = Itip { from: &plan.from, to: plan.to, method: "REQUEST", events: &plan.events, subject: &plan.subject, body: &plan.body };
        self.send_itip(&plan.account, itip)?;
        Ok(serde_json::json!({"uid": uid, "forwarded": n, "occurrence": plan.occurrence}))
    }

    /// What [`Session::forward_meeting`] sends, or why it doesn't: nothing changed, so an agent's
    /// forward that would be refused is refused before the window asks about it (issue #469).
    pub(crate) fn forward_plan(&self, account: Option<&str>, uid: &str, to: &str, at: Option<i64>) -> Result<ForwardPlan, CmdError> {
        let people = addr::parse_list(to).map_err(|bad| CmdError::Params(format!("`{bad}` isn't an address")))?;
        if people.is_empty() {
            return Err(CmdError::Params("say who to forward it to".into()));
        }
        if people.len() > MAX_FORWARD {
            return Err(CmdError::Params(format!("a meeting is forwarded to {MAX_FORWARD} people at most")));
        }
        let (account, master, _) = self.newest_meeting_in(account, uid).ok_or_else(|| CmdError::Params(format!("no meeting `{uid}`")))?;
        // This account's addresses: another of the user's may organize it, or be forwarded it.
        let mine = self.addresses_in(&account);
        // The user's own meeting goes to someone more too, as Outlook's does (issue #518): its
        // guests hear nothing, and the list stays as it is. One with no guests is an appointment:
        // it has no one's invitation to send.
        let own = match &master.organizer {
            Some(o) => is_mine(&o.email, &mine),
            None => true,
        };
        if own && (master.organizer.is_none() || master.attendees.is_empty()) {
            return Err(CmdError::Disabled("an appointment without guests isn't forwarded: invite someone in its form".into()));
        }
        // (Its organizer's own say is for the others.)
        if !own && !forwarding_allowed(&master) {
            return Err(CmdError::Disabled("the organizer doesn't let this meeting be forwarded".into()));
        }
        let at = at.filter(|_| master.repeats());
        let mut events = self.forwarded_parts(&account, &master, at)?;
        let first = events.first().cloned().unwrap_or_else(|| master.clone());
        let new: Vec<&EmailAddress> = people.iter().filter(|p| !is_mine(&p.email, &mine)).collect();
        for e in &mut events {
            for p in &new {
                if !e.attendees.iter().any(|a| same_address(&a.email, &p.email)) {
                    e.attendees.push(Attendee {
                        email: p.email.clone(),
                        name: p.name.clone(),
                        partstat: "NEEDS-ACTION".into(),
                        rsvp: true,
                        ..Default::default()
                    });
                }
            }
            // The user's reminders are their own.
            ical::set_reminder(e, None);
        }
        let config = self.account(&account).map(|a| a.config.clone()).unwrap_or_default();
        let own_invited = master.attendees.iter().any(|a| a.email.eq_ignore_ascii_case(&config.email));
        // The organizer's goes from the address they organize it by.
        let organizing = master.organizer.as_ref().filter(|_| own).and_then(|o| config.identity(&o.email)).map(|i| i.email.clone());
        let invited = organizing.unwrap_or_else(|| {
            master.attendees.iter().filter(|_| !own_invited).find_map(|a| config.identity(&a.email)).map(|i| i.email.clone()).unwrap_or_default()
        });
        let sender = config.sender(&invited);
        let who = if sender.name.is_empty() { sender.email.clone() } else { sender.name.clone() };
        // When the occurrence forwarded is, for one alone; in the window's language (issue #235).
        let w = &self.mail_words;
        let lines = w.when_where(&w.time(first.start, &self.clock), &first.location);
        let organizer = master.organizer.as_ref().map(|o| if o.name.is_empty() { o.email.clone() } else { o.name.clone() }).unwrap_or_default();
        let said = MailWords::fill(&w.forwarded_body, &[("who", &who), ("organizer", &organizer)]);
        // The user's own is their invitation: nothing to say of whose it is.
        let said = if own { String::new() } else { format!("{said}\n\n") };
        let body = format!("{said}{}\n{lines}\n\n{}", master.summary, master.description);
        let subject = MailWords::fill(&w.forward, &[("summary", &master.summary)]);
        let to: Vec<EmailAddress> = new.into_iter().cloned().collect();
        if to.is_empty() {
            return Err(CmdError::Params("say who to forward it to (not yourself)".into()));
        }
        Ok(ForwardPlan { account, from: invited, to, events, subject, body, occurrence: at })
    }

    /// What a forward of `master` (`account`'s, [`Session::newest_meeting_in`]) sends of it: the
    /// meeting as the organizer sent it, its changed occurrences with it, from the calendar when
    /// it's there, else the invitation's. One occurrence (issue #234: the whole series went for
    /// one day): that occurrence's own part alone, as the calendar has it, or made from the
    /// invitation's series when it isn't answered yet, as Outlook forwards it.
    pub(super) fn forwarded_parts(&self, account: &str, master: &CalEvent, at: Option<i64>) -> Result<Vec<CalEvent>, CmdError> {
        let uid = master.uid.as_str();
        let no_occurrence = |at| CmdError::Params(format!("the series has no occurrence at {at}"));
        Ok(match (at, self.stored_parts_in(Some(account), uid)) {
            (Some(at), Some((_, parts))) => vec![current_occurrence(&parts, at).ok_or_else(|| no_occurrence(at))?.1],
            (Some(at), None) => vec![occurrence_made(master, at).ok_or_else(|| no_occurrence(at))?],
            (None, Some((_, parts))) if parts.iter().any(|p| p.event.recurrence_id.is_none() && p.event.sequence >= master.sequence) => {
                current_parts(&parts).into_iter().map(|p| p.event.clone()).collect()
            }
            (None, _) => vec![master.clone()],
        })
    }
}
