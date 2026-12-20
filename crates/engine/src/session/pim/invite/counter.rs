//! Proposing a new time for a meeting (issue #238, iTIP's `COUNTER` and `DECLINECOUNTER`,
//! RFC 5546 §3.2.7 and §3.2.8), as Outlook's Propose New Time: a guest sends the organizer the
//! time they'd rather have; the organizer takes it (the meeting moves, and every guest is told)
//! or turns it down (the guest is told). An organizer who doesn't take proposals says so
//! (`X-MICROSOFT-DISALLOW-COUNTER`), and none is sent them.

use super::*;

/// Whether the organizer takes proposals for `e` (Outlook's "Allow new time proposals").
pub fn proposals_allowed(e: &CalEvent) -> bool {
    !e.extra.iter().any(|l| {
        l.split_once(':').is_some_and(|(k, v)| k.trim().eq_ignore_ascii_case("X-MICROSOFT-DISALLOW-COUNTER") && v.trim().eq_ignore_ascii_case("TRUE"))
    })
}

/// A meeting passed on, or proposed another time for, as it's sent ([`Session::meeting_passed_on`]).
#[derive(Clone, Debug, serde::Serialize)]
pub struct PassedOn {
    /// Whose invitation or copy it is.
    pub account: String,
    pub meeting: CalEvent,
    /// The occurrence of it that goes alone, by when the series has it.
    pub occurrence: Option<i64>,
    /// What goes: that occurrence, or the meeting with its changed occurrences. None when the
    /// command would be refused.
    pub sent: Vec<CalEvent>,
}

impl Session {
    /// Propose `proposal`'s time for the meeting the user is invited to (its uid: the invitation
    /// in the open message, or `uid`'s in the calendar), and, with `answer`, answer it so too
    /// (Outlook proposes with Tentative or Decline). With `at`, a series' occurrence, for that one
    /// alone, as the calendar has it.
    pub fn propose_time(&mut self, uid: &str, at: Option<i64>, proposal: &CalEvent, answer: Option<&str>) -> CmdResult {
        let stat = answer.map(|a| partstat(a).ok_or_else(|| CmdError::Params(format!("`{a}`: answer tentative or declined")))).transpose()?;
        let (account, meeting, open, at) = self.proposed_meeting(uid, at)?;
        // This account's addresses: another of the user's may organize it (issue #469).
        let mine = self.addresses_in(&account);
        let Some(organizer) = meeting.organizer.clone().filter(|o| addr::is_valid_email(&o.email) && !is_mine(&o.email, &mine)) else {
            return Err(CmdError::Disabled("only a meeting someone else organizes takes a proposal".into()));
        };
        if !proposals_allowed(&meeting) {
            return Err(CmdError::Disabled("the organizer doesn't take proposals for a new time".into()));
        }
        if proposal.end < proposal.start || (proposal.start == meeting.start && proposal.end == meeting.end) {
            return Err(CmdError::Params("propose a time other than the meeting's".into()));
        }
        // Answered first, when asked: the proposal says the answer too (the open invitation's,
        // when it's the version proposed for).
        if let Some(a) = answer {
            if let Some(at) = at {
                // In that account's copy, as below.
                let named = self.event_account.replace(account.clone());
                let answered = self.respond_to_occurrence(uid, at, a);
                self.event_account = named;
                answered?;
            } else if open {
                self.respond_open(a, Missing::Refuse)?;
            } else {
                // That account's copy: another of the user's may have one too, its own to
                // answer (found in GHSA-j6hp-9m89-5m2c's twenty-ninth review).
                self.respond_in(&account, uid, a)?;
            }
        }
        let config = self.account(&account).map(|a| a.config.clone()).unwrap_or_default();
        // From the address that was invited (issue #81), as an answer is.
        let own_invited = meeting.attendees.iter().any(|a| a.email.eq_ignore_ascii_case(&config.email));
        let invited =
            meeting.attendees.iter().filter(|_| !own_invited).find_map(|a| config.identity(&a.email)).map(|i| i.email.clone()).unwrap_or_default();
        let sender = config.sender(&invited);
        let mut counter = meeting.clone();
        counter.start = proposal.start;
        counter.end = proposal.end;
        counter.all_day = proposal.all_day;
        let current = meeting.attendees.iter().find(|a| is_mine(&a.email, &mine)).map(|a| a.partstat.clone());
        let stat = stat.map(str::to_string).or(current).unwrap_or_else(|| "NEEDS-ACTION".into());
        counter.attendees =
            vec![Attendee { email: sender.email.clone(), name: sender.name.clone(), partstat: stat, rsvp: false, ..Default::default() }];
        counter.description.clear();
        ical::set_reminder(&mut counter, None);
        let who = if sender.name.is_empty() { sender.email.clone() } else { sender.name.clone() };
        // In the window's language (issue #235).
        let w = &self.mail_words;
        let when = w.time(proposal.start, &self.clock);
        let subject = MailWords::fill(&w.proposed, &[("summary", &meeting.summary)]);
        let body = MailWords::fill(&w.proposed_body, &[("who", &who), ("summary", &meeting.summary), ("when", &when)]);
        let to = vec![EmailAddress::new(organizer.name.clone(), organizer.email.clone())];
        self.send_itip(&account, Itip { from: &invited, to, method: "COUNTER", events: &[counter], subject: &subject, body: &body })?;
        Ok(serde_json::json!({"proposed": proposal.start, "uid": uid, "occurrence": at}))
    }

    /// The meeting a time is proposed for: `uid`'s newest version ([`Session::newest_meeting`]),
    /// or its occurrence `at` alone when it repeats. Whose it is, whether it's the open
    /// invitation's, and that occurrence.
    pub(crate) fn proposed_meeting(&self, uid: &str, at: Option<i64>) -> Result<(String, CalEvent, bool, Option<i64>), CmdError> {
        let (account, meeting, open) = self.newest_meeting(uid).ok_or_else(|| CmdError::Params(format!("no meeting `{uid}`")))?;
        let Some(at) = at.filter(|_| meeting.repeats()) else { return Ok((account, meeting, open, None)) };
        let one = self.forwarded_parts(&account, &meeting, Some(at))?.into_iter().next().unwrap_or(meeting);
        Ok((account, one, false, Some(at)))
    }

    /// The meeting `uid` as a proposal or a forward is made of: its newest version, the calendar's copy or
    /// the invitation in the open message when that's newer (an update not answered yet: a
    /// proposal for the version before was out of date to the organizer). The account, the
    /// meeting, and whether it's the open invitation's.
    pub fn newest_meeting(&self, uid: &str) -> Option<(String, CalEvent, bool)> {
        self.newest_meeting_in(self.event_account.as_deref(), uid)
    }

    /// [`Session::newest_meeting`], `account`'s: the one named, else the open invitation's when
    /// it's this meeting (one out of date, when its account has the meeting), else the first with
    /// it in its calendar. Two of the user's accounts may each have a copy, one organizing it
    /// (issue #469): the copy and the invitation are that account's alone.
    pub fn newest_meeting_in(&self, account: Option<&str>, uid: &str) -> Option<(String, CalEvent, bool)> {
        let reading = self.reading.as_ref().map(|r| r.key.account.clone());
        let invite = self.invite().filter(|i| i.method == "REQUEST" && i.event.uid == uid);
        let its = invite.as_ref().filter(|i| i.problem.is_none() || i.in_calendar).and(reading.clone());
        let whose = account.map(str::to_string).or(its);
        let open = invite.filter(|i| i.problem.is_none() && whose == reading).map(|i| i.event);
        let stored =
            self.stored_parts_in(whose.as_deref(), uid).and_then(|(a, parts)| Some((a.to_string(), current_parts(&parts).first()?.event.clone())));
        match (stored, open) {
            (Some((a, s)), Some(o)) if o.sequence > s.sequence => Some((a, o, true)),
            // The series, where the calendar has an occurrence of it alone.
            (Some((a, s)), Some(o)) if o.sequence == s.sequence && o.recurrence_id.is_none() && s.recurrence_id.is_some() => Some((a, o, true)),
            (Some((a, s)), _) => Some((a, s, false)),
            (None, Some(o)) => Some((reading.unwrap_or_default(), o, true)),
            (None, None) => None,
        }
    }

    /// The meeting `command` with `params` passes on or proposes a time for, as it's sent: the open
    /// invitation's version or the calendar's, whichever is newer, and whose (found in GHSA-j6hp-9m89-5m2c's
    /// thirty-second review: the question said one, and the other went; in the thirty-third, the
    /// same of one occurrence, moved or renamed, or another account's).
    pub fn meeting_passed_on(&self, command: &str, params: &serde_json::Value) -> Option<PassedOn> {
        if !matches!(command, "invite.propose" | "invite.forward" | "invite.delegate") {
            return None;
        }
        let text = |k: &str| params.get(k).and_then(serde_json::Value::as_str);
        let uid = text("uid").map(str::to_string).or_else(|| self.invite().map(|i| i.event.uid))?;
        let (account, meeting, open) = self.newest_meeting_in(text("account"), &uid)?;
        let at = params.get("occurrence").and_then(serde_json::Value::as_i64).filter(|_| meeting.repeats());
        let sent = match command {
            // A time is proposed for an occurrence alone as it's forwarded alone.
            "invite.forward" => self.forwarded_parts(&account, &meeting, at).unwrap_or_default(),
            "invite.propose" if at.is_some() => self.forwarded_parts(&account, &meeting, at).unwrap_or_default(),
            "invite.delegate" => self.delegated_parts(&account, &meeting, open, at),
            _ => vec![meeting.clone()],
        };
        // Of all of it, the series, or the first when only some occurrences go.
        let whole = sent.iter().find(|e| e.recurrence_id.is_none()).or(sent.first()).filter(|_| at.is_none()).cloned();
        Some(PassedOn { account, meeting: whole.unwrap_or(meeting), occurrence: at, sent })
    }

    /// Take the proposal in the open message: the meeting moves to its time, and every guest is
    /// sent the meeting as it is now. A proposal for one occurrence of a series moves that
    /// occurrence alone, and its guests are sent it (issue #471). Its mail goes where an answered
    /// invitation's does (#31).
    pub fn accept_proposal(&mut self) -> CmdResult {
        let (account, uid, proposal, _) = self.open_proposal()?;
        let key = self.reading.as_ref().map(|r| r.key.clone());
        let at = proposal.recurrence_id;
        let (calendar, before) = self.proposed_for(&account, &uid, at)?;
        let change = |e: &mut CalEvent| {
            e.start = proposal.start;
            e.end = proposal.end;
            e.all_day = proposal.all_day;
        };
        match before.recurrence_id {
            Some(_) => self.change_occurrence(&account, &calendar, &before, change)?,
            None => self.change_event(&account, &calendar, &before, change)?,
        };
        // A version ahead, it's the current one still.
        if let Some((_, stored)) = self.proposed_for(&account, &uid, at).ok().filter(|(_, e)| e.sequence != before.sequence) {
            let route = self.route_in(&account, &calendar);
            self.tell_guests(&account, &stored, "UPDATE", route, "")?;
        }
        // Answered, the proposal leaves the Inbox as an answered invitation does (issue #238);
        // that message alone, another guest's is theirs to read. Where it is, which may be another
        // account than the meeting's.
        let its = key.as_ref().map_or(account.as_str(), |k| k.account.as_str());
        let moved = self.tidy_meeting_mail(its, &uid, &[], None, &[], key.as_ref());
        Ok(serde_json::json!({"uid": uid, "start": proposal.start, "end": proposal.end, "moved": moved}))
    }

    /// Turn down the proposal in the open message: its guest is told (`DECLINECOUNTER`), and the
    /// meeting stays as it is. Its mail goes where an answered invitation's does (#31).
    pub fn decline_proposal(&mut self) -> CmdResult {
        let (account, uid, proposal, guest) = self.open_proposal()?;
        let key = self.reading.as_ref().map(|r| r.key.clone());
        // For one occurrence: the no is for that one (issue #471).
        let (_, meeting) = self.proposed_for(&account, &uid, proposal.recurrence_id)?;
        let config = self.account(&account).map(|a| a.config.clone()).unwrap_or_default();
        let from = meeting.organizer.as_ref().and_then(|o| config.identity(&o.email)).map(|i| i.email.clone()).unwrap_or_default();
        let mut declined = meeting.clone();
        declined.attendees = vec![guest.clone()];
        declined.description.clear();
        ical::set_reminder(&mut declined, None);
        let w = &self.mail_words;
        let subject = MailWords::fill(&w.proposal_declined, &[("summary", &meeting.summary)]);
        let body = MailWords::fill(&w.proposal_declined_body, &[("summary", &meeting.summary)]);
        let to = vec![EmailAddress::new(guest.name.clone(), guest.email.clone())];
        self.send_itip(&account, Itip { from: &from, to, method: "DECLINECOUNTER", events: &[declined], subject: &subject, body: &body })?;
        // That message alone: another guest's proposal for the same meeting is still to answer.
        let its = key.as_ref().map_or(account.as_str(), |k| k.account.as_str());
        let moved = self.tidy_meeting_mail(its, &uid, &[], None, &[], key.as_ref());
        Ok(serde_json::json!({"uid": uid, "declined": guest.email, "moved": moved}))
    }

    /// The meeting the open message proposes another time for, as it is in the calendar: whose
    /// it is, and the guest who proposed it.
    pub(crate) fn proposed_to(&self) -> Result<(String, CalEvent, Attendee), CmdError> {
        let (account, uid, proposal, guest) = self.open_proposal()?;
        let (_, meeting) = self.proposed_for(&account, &uid, proposal.recurrence_id)?;
        Ok((account, meeting, guest))
    }

    /// The meeting a proposal for `uid` (its occurrence `at` alone) is for, as `account` has it now
    /// ([`Session::organized_copy`]'s), and its calendar (found in GHSA-j6hp-9m89-5m2c's
    /// thirty-seventh review: judged by the current copy, it was taken in the first).
    fn proposed_for(&self, account: &str, uid: &str, at: Option<i64>) -> Result<(String, CalEvent), CmdError> {
        let parts = self.stored_parts_in(Some(account), uid).map(|(_, p)| p).unwrap_or_default();
        let series = parts.first().copied().filter(|e| e.event.recurrence_id.is_none());
        let whole = |e: &StoredEvent| (e.calendar.clone(), e.event.clone());
        let found = match (at, series) {
            (None, _) => series.map(whole),
            // One that doesn't repeat is its own only occurrence.
            (Some(at), Some(s)) if !s.event.repeats() => Some(s).filter(|s| s.event.start == at).map(whole),
            (Some(at), _) => current_occurrence(&parts, at),
        };
        found.ok_or_else(|| CmdError::Params(format!("no meeting `{uid}`")))
    }

    /// The proposal in the open message, when it can be taken or turned down: the account, the
    /// meeting, the time proposed and the guest who proposed it.
    fn open_proposal(&self) -> Result<(String, String, CalEvent, Attendee), CmdError> {
        let inv = self.invite().filter(|i| i.method == "COUNTER").ok_or_else(|| CmdError::Disabled("this message proposes no new time".into()))?;
        if let Some(p) = inv.problem {
            return Err(CmdError::Disabled(p.reason().into()));
        }
        let guest = inv.replier.clone().ok_or_else(|| CmdError::Disabled(InviteProblem::NotFromGuest.reason().into()))?;
        let came_to = self.reading.as_ref().map(|r| r.key.account.as_str()).unwrap_or_default();
        let account = self
            .organized_copy(came_to, &inv.event.uid)
            .map(|(a, _)| a.to_string())
            .ok_or_else(|| CmdError::Disabled("the meeting isn't in your calendar".into()))?;
        Ok((account, inv.event.uid.clone(), inv.event, guest))
    }
}
