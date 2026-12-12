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

impl Session {
    /// Propose `proposal`'s time for the meeting the user is invited to (its uid: the invitation
    /// in the open message, or `uid`'s in the calendar), and, with `answer`, answer it so too
    /// (Outlook proposes with Tentative or Decline).
    pub fn propose_time(&mut self, uid: &str, proposal: &CalEvent, answer: Option<&str>) -> CmdResult {
        let stat = answer.map(|a| partstat(a).ok_or_else(|| CmdError::Params(format!("`{a}`: answer tentative or declined")))).transpose()?;
        let (account, meeting, open) = self.newest_meeting(uid).ok_or_else(|| CmdError::Params(format!("no meeting `{uid}`")))?;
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
            if open {
                self.respond_to_invite(a)?;
            } else {
                self.respond_to_event(uid, a)?;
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
        Ok(serde_json::json!({"proposed": proposal.start, "uid": uid}))
    }

    /// The meeting `uid` as a proposal or a forward is made of: its newest version, the calendar's copy or
    /// the invitation in the open message when that's newer (an update not answered yet: a
    /// proposal for the version before was out of date to the organizer). The account, the
    /// meeting, and whether it's the open invitation's.
    pub fn newest_meeting(&self, uid: &str) -> Option<(String, CalEvent, bool)> {
        self.newest_meeting_in(None, uid)
    }

    /// [`Session::newest_meeting`], `account`'s: the one named, else the open invitation's when
    /// it's this meeting, else the first with it in its calendar. Two of the user's accounts may
    /// each have a copy, one organizing it (issue #469): the copy and the invitation are that
    /// account's alone.
    pub fn newest_meeting_in(&self, account: Option<&str>, uid: &str) -> Option<(String, CalEvent, bool)> {
        let reading = self.reading.as_ref().map(|r| r.key.account.clone());
        let open = self.invite().filter(|i| i.method == "REQUEST" && i.event.uid == uid && i.problem.is_none()).map(|i| i.event);
        let whose = account.map(str::to_string).or_else(|| open.as_ref().and(reading.clone()));
        let open = open.filter(|_| whose.is_none() || whose == reading);
        let stored = self.stored_parts_in(whose.as_deref(), uid).and_then(|(a, parts)| {
            let master = parts.iter().find(|e| e.event.recurrence_id.is_none()).or_else(|| parts.first())?;
            Some((a.to_string(), master.event.clone()))
        });
        match (stored, open) {
            (Some((a, s)), Some(o)) if o.sequence > s.sequence => Some((a, o, true)),
            (Some((a, s)), _) => Some((a, s, false)),
            (None, Some(o)) => Some((reading.unwrap_or_default(), o, true)),
            (None, None) => None,
        }
    }

    /// Take the proposal in the open message: the meeting moves to its time, and every guest is
    /// sent the meeting as it is now. A proposal for one occurrence of a series moves that
    /// occurrence alone, and its guests are sent it (issue #471). Its mail goes where an answered
    /// invitation's does (#31).
    pub fn accept_proposal(&mut self) -> CmdResult {
        let (account, uid, proposal, _) = self.open_proposal()?;
        let key = self.reading.as_ref().map(|r| r.key.clone());
        let at = proposal.recurrence_id;
        let current = |s: &Self| match at {
            Some(at) => s.occurrence_event(&uid, at),
            None => s.find_event(&uid).map(|(_, e)| e.event.clone()),
        };
        let before = current(self).map(|e| e.sequence).unwrap_or_default();
        let change = |e: &mut CalEvent| {
            e.start = proposal.start;
            e.end = proposal.end;
            e.all_day = proposal.all_day;
        };
        match at {
            Some(at) => self.update_occurrence(&uid, at, change)?,
            None => self.update_event(&uid, change)?,
        };
        if let Some(stored) = current(self).filter(|e| e.sequence != before) {
            let route = self.meeting_route(&account, &uid);
            self.tell_guests(&account, &stored, "UPDATE", route, "")?;
        }
        // Answered, the proposal leaves the Inbox as an answered invitation does (issue #238);
        // that message alone, another guest's is theirs to read.
        let moved = self.tidy_meeting_mail(&account, &uid, &[], None, &[], key.as_ref());
        Ok(serde_json::json!({"uid": uid, "start": proposal.start, "end": proposal.end, "moved": moved}))
    }

    /// Turn down the proposal in the open message: its guest is told (`DECLINECOUNTER`), and the
    /// meeting stays as it is. Its mail goes where an answered invitation's does (#31).
    pub fn decline_proposal(&mut self) -> CmdResult {
        let (account, uid, proposal, guest) = self.open_proposal()?;
        let key = self.reading.as_ref().map(|r| r.key.clone());
        // For one occurrence: the no is for that one (issue #471).
        let meeting = match proposal.recurrence_id {
            Some(at) => self.occurrence_event(&uid, at),
            None => self.find_event(&uid).map(|(_, e)| e.event.clone()),
        };
        let Some(meeting) = meeting else {
            return Err(CmdError::Params(format!("no meeting `{uid}`")));
        };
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
        let moved = self.tidy_meeting_mail(&account, &uid, &[], None, &[], key.as_ref());
        Ok(serde_json::json!({"uid": uid, "declined": guest.email, "moved": moved}))
    }

    /// The proposal in the open message, when it can be taken or turned down: the account, the
    /// meeting, the time proposed and the guest who proposed it.
    fn open_proposal(&self) -> Result<(String, String, CalEvent, Attendee), CmdError> {
        let inv = self.invite().filter(|i| i.method == "COUNTER").ok_or_else(|| CmdError::Disabled("this message proposes no new time".into()))?;
        if let Some(p) = inv.problem {
            return Err(CmdError::Disabled(p.reason().into()));
        }
        let guest = inv.replier.clone().ok_or_else(|| CmdError::Disabled(InviteProblem::NotFromGuest.reason().into()))?;
        let account = self
            .stored_parts(&inv.event.uid)
            .map(|(a, _)| a.to_string())
            .ok_or_else(|| CmdError::Disabled("the meeting isn't in your calendar".into()))?;
        Ok((account, inv.event.uid.clone(), inv.event, guest))
    }
}
