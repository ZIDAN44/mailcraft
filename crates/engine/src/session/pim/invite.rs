//! Meeting invitations by mail (iTIP, RFC 5546, over iMIP, RFC 6047): answering one, taking
//! in the answers and cancellations organizers and guests send, and inviting people to the
//! user's own events. Invitations travel as `text/calendar` parts with a `METHOD`.
//!
//! Mail can come from anyone, so a change or cancellation counts only from the event's
//! organizer, an answer only from the guest it speaks for, and an invitation older than the copy
//! in the calendar (a lower `SEQUENCE`, or the same one stamped earlier) changes nothing. One that
//! names occurrences (`RECURRENCE-ID`) without the series changes those occurrences only.

use mailcraft_model::ical::{self, Attendee, CalEvent, ICalendar};
use mailcraft_model::pim::{LOCAL, Pim, StoredEvent, Tombstone};

use super::*;

mod answers;
mod arrival;
mod backlog;
mod counter;
mod delegate;
mod fit;
mod forward;
mod notices;
mod occurrence;
mod tidy;
mod words;

#[cfg(test)]
pub(crate) use arrival::HOLD_SECS;
pub(crate) use arrival::drop_empty_local;
pub use backlog::WaitingInvite;
pub use counter::proposals_allowed;
pub use fit::{Fit, InviteDay};
pub use forward::forwarding_allowed;
pub use notices::Route;
pub use tidy::AnsweredInvites;
pub(crate) use tidy::WaitingTidy;
pub use words::{MailWords, PrintWords};

/// The most occurrences one message can take out of a series.
const MAX_EXDATES: usize = 1000;

/// An invitation (or an answer to one, or a cancellation) in the open message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    /// `REQUEST`, `REPLY`, `CANCEL`, or a guest's proposal of a new time (`COUNTER`) and the
    /// organizer's no to one (`DECLINECOUNTER`, issue #238).
    pub method: String,
    pub event: CalEvent,
    /// The user's answer so far (`NEEDS-ACTION`, `ACCEPTED`…), from their calendar when it's there.
    pub answer: String,
    /// The event is in one of the user's calendars.
    pub in_calendar: bool,
    /// For a reply or a proposal: who answered, and how.
    pub replier: Option<Attendee>,
    /// The calendar has it already: a reply's answer (recorded as it arrived, issue #236), or a
    /// proposal's time (accepted, issue #238: it read as an invitation out of date).
    pub recorded: bool,
    /// Why it can't be taken into the calendar, when it can't.
    pub problem: Option<InviteProblem>,
    /// Someone else's meeting the user is a guest of: their place can be handed on (issue #254).
    pub delegable: bool,
    /// Who the user handed their place to (their answer `DELEGATED`), and who handed theirs to
    /// the user (invited as their delegate).
    pub handed_to: Option<Attendee>,
    pub handed_by: Option<String>,
}

/// Why an invitation can't be taken into the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteProblem {
    /// A change or cancellation sent by someone other than the event's organizer.
    NotFromOrganizer,
    /// An answer sent by someone other than the guest it speaks for.
    NotFromGuest,
    /// Older than the copy in the calendar.
    OutOfDate,
}

impl InviteProblem {
    /// What to tell the user (the interface translates it).
    pub fn reason(self) -> &'static str {
        match self {
            Self::NotFromOrganizer => "This update wasn't sent by the meeting's organizer, so it can't change your calendar.",
            Self::NotFromGuest => "This answer wasn't sent by the guest it's from, so it can't be recorded.",
            Self::OutOfDate => "This invitation is out of date: your calendar has a newer version.",
        }
    }
}

/// The answers a guest can give.
pub fn partstat(answer: &str) -> Option<&'static str> {
    match answer.trim().to_ascii_lowercase().as_str() {
        "accepted" | "accept" => Some("ACCEPTED"),
        "tentative" => Some("TENTATIVE"),
        "declined" | "decline" => Some("DECLINED"),
        _ => None,
    }
}

/// Two addresses are the same person's (`mailto:` and case aside).
fn same_address(one: &str, other: &str) -> bool {
    let one = without_mailto(one);
    if one.is_empty() {
        return false;
    }
    one.eq_ignore_ascii_case(without_mailto(other))
}

/// Whether an attendee or organizer value is one of the user's addresses (`mine`, as
/// [`Session::my_addresses`] gives them): `mailto:` and case aside.
pub(crate) fn is_mine(value: &str, mine: &[String]) -> bool {
    let value = without_mailto(value);
    mine.iter().any(|m| m.eq_ignore_ascii_case(value))
}

/// An occurrence of someone's meeting that the user declined: kept, with their answer, in the
/// organizer's meeting (issue #101), and neither shown in the calendar nor reminded of, as
/// Outlook takes a declined meeting out.
pub(crate) fn declined_occurrence(e: &CalEvent, mine: &[String]) -> bool {
    e.recurrence_id.is_some() && e.attendees.iter().any(|a| is_mine(&a.email, mine) && a.partstat.eq_ignore_ascii_case("DECLINED"))
}

/// An attendee or organizer value as a plain address: trimmed, any `mailto:` (in any case) taken
/// off the front.
fn without_mailto(value: &str) -> &str {
    const SCHEME: &str = "mailto:";
    let value = value.trim();
    let has_scheme = value.get(..SCHEME.len()).is_some_and(|start| start.eq_ignore_ascii_case(SCHEME));
    if has_scheme { value.get(SCHEME.len()..).unwrap_or_default().trim() } else { value }
}

/// The message's version is older than the stored one.
fn older(msg: &CalEvent, stored: &CalEvent) -> bool {
    msg.sequence < stored.sequence || (msg.sequence == stored.sequence && msg.dtstamp > 0 && stored.dtstamp > 0 && msg.dtstamp < stored.dtstamp)
}

/// The message's version is newer than the stored one (a higher `SEQUENCE`, or the same one
/// stamped later).
fn newer(msg: &CalEvent, stored: &CalEvent) -> bool {
    msg.sequence > stored.sequence || (msg.sequence == stored.sequence && msg.dtstamp > stored.dtstamp && stored.dtstamp > 0)
}

/// Whether a part of a meeting in a message is newer than the version dealt with: than the same
/// part of it (the series, or the same occurrence), or, for an occurrence it didn't have, than
/// all of it (an occurrence changed on its own carries a sequence of its own, above the
/// series'). By `SEQUENCE` only: a copy kept in the calendar is stamped (`DTSTAMP`) when it was
/// written there, so its stamp says nothing about the organizer's versions.
fn newer_than(part: &CalEvent, dealt: &[CalEvent]) -> bool {
    match dealt.iter().find(|d| d.recurrence_id == part.recurrence_id) {
        Some(d) => part.sequence > d.sequence,
        None => dealt.iter().map(|d| d.sequence).max().is_some_and(|s| part.sequence > s),
    }
}

/// The same version of an event: its `SEQUENCE`, `DTSTAMP` and organizer.
fn same_version(msg: &CalEvent, stored: &CalEvent) -> bool {
    let organizer = match (&msg.organizer, &stored.organizer) {
        (Some(a), Some(b)) => same_address(&a.email, &b.email),
        (None, None) => true,
        _ => false,
    };
    organizer && msg.sequence == stored.sequence && msg.dtstamp == stored.dtstamp
}

impl Session {
    /// The user's addresses (lower case).
    pub(crate) fn my_addresses(&self) -> Vec<String> {
        self.accounts
            .iter()
            .flat_map(|a| a.config.addresses().chain([a.config.username.as_str()]))
            .map(|e| e.trim().to_ascii_lowercase())
            .filter(|e| e.contains('@'))
            .collect()
    }

    /// The calendar in a message (its `text/calendar` part or `.ics` file), if it has one.
    pub fn message_calendar(&self, key: &MessageKey) -> Option<ICalendar> {
        self.message_invitation(key).map(|(cal, _)| cal)
    }

    /// The calendar in a message, and the address it's from.
    fn message_invitation(&self, key: &MessageKey) -> Option<(ICalendar, String)> {
        self.invitation_in(key, None)
    }

    /// [`Session::message_invitation`], its source `raw` when it's been read already.
    pub(crate) fn invitation_in(&self, key: &MessageKey, raw: Option<Vec<u8>>) -> Option<(ICalendar, String)> {
        let (ics, from) = self.message_ics(key, raw)?;
        let cal = ical::parse_in(&ics, self.clock.local_zone());
        (!cal.events.is_empty()).then_some((cal, from))
    }

    /// The text of the calendar in a message (its `text/calendar` part or `.ics` file), and the
    /// address it's from; its source `raw` when it's been read already.
    /// The open message is looked at as it was parsed to be shown (on the body's thread): one
    /// with no calendar part is neither read nor parsed again. Asked on the window's first frame
    /// of every message, that read and parsed each of them a second time on the window's thread
    /// (149 ms for a 33 MB message, 104 ms for one of 127,000 characters).
    fn message_ics(&self, key: &MessageKey, raw: Option<Vec<u8>>) -> Option<(String, String)> {
        let calendar = |p: &mime::Parsed| {
            p.attachments
                .iter()
                .find(|a| a.mime.to_ascii_lowercase().starts_with("text/calendar") || a.name.to_ascii_lowercase().ends_with(".ics"))
                .map(|a| (a.index, p.from.email.clone()))
        };
        let shown = self.reading.as_ref().filter(|r| &r.key == key && !r.text_first).and_then(|r| r.parsed.as_deref());
        let (raw, (index, from)) = match shown {
            Some(p) => {
                let found = calendar(p)?;
                (self.as_written(key, raw.or_else(|| self.body_raw(key))?).0, found)
            }
            None => {
                let raw = self.as_written(key, raw.or_else(|| self.body_raw(key))?).0;
                let found = calendar(&mime::parse(&raw)?)?;
                (raw, found)
            }
        };
        // Read in the charset the part names: its bytes are as they came.
        Some((mime::attachment_text(&raw, index)?, from))
    }

    /// The account holding an event (the series or any occurrence of it), and its parts there.
    fn stored_parts(&self, uid: &str) -> Option<(&str, Vec<&StoredEvent>)> {
        self.pim.iter().find_map(|(a, p)| {
            // Not a colleague's copy of the meeting (a calendar of theirs the user subscribed
            // to in SOGo, or one they may only read): the user's own is answered and updated.
            let parts: Vec<&StoredEvent> = p.events.iter().filter(|e| e.event.uid == uid && !p.is_theirs(&e.calendar)).collect();
            (!parts.is_empty()).then_some((a.as_str(), parts))
        })
    }

    /// Why the calendar in a message (from `sender`) can't be taken in, if it can't.
    fn invite_problem(&self, cal: &ICalendar, sender: &str) -> Option<InviteProblem> {
        let uid = cal.events.first().map(|e| e.uid.as_str())?;
        let msg: Vec<&CalEvent> = cal.events.iter().filter(|e| e.uid == uid).collect();
        match cal.method.as_deref() {
            Some("REPLY") => (!msg.iter().any(|e| e.attendees.iter().any(|a| same_address(&a.email, sender)))).then_some(InviteProblem::NotFromGuest),
            // A proposal of a new time (issue #238): for the user's own meeting, from one of its
            // guests (one not on the list proposes nothing), for the meeting as it is now.
            Some("COUNTER") => {
                let (_, parts) = self.stored_parts(uid)?;
                let master = parts.iter().find(|e| e.event.recurrence_id.is_none()).or_else(|| parts.first())?;
                let guest = master.event.attendees.iter().any(|a| same_address(&a.email, sender))
                    && msg.iter().any(|e| e.attendees.iter().any(|a| same_address(&a.email, sender)));
                if !guest {
                    return Some(InviteProblem::NotFromGuest);
                }
                msg.iter().any(|m| m.sequence < master.event.sequence).then_some(InviteProblem::OutOfDate)
            }
            // The organizer turning down the user's proposal: from them only.
            Some("DECLINECOUNTER") => {
                let (_, parts) = self.stored_parts(uid)?;
                let master = parts.iter().find(|e| e.event.recurrence_id.is_none()).or_else(|| parts.first())?;
                (!master.event.organizer.as_ref().is_some_and(|o| same_address(&o.email, sender))).then_some(InviteProblem::NotFromOrganizer)
            }
            Some("REQUEST" | "CANCEL") => {
                // A new invitation can come from anyone; what's in the calendar changes only
                // from its organizer, and only for something newer.
                let (_, parts) = self.stored_parts(uid)?;
                let master = parts.iter().find(|e| e.event.recurrence_id.is_none()).or_else(|| parts.first())?;
                // The very invitation put there as tentative when it arrived (issue #20), not
                // answered yet: answering it changes nothing else, whoever sent it (a calendar
                // service sends for the organizer, and could send it before it was there). A
                // newer version, or a cancellation, still has to come from the organizer.
                let same_version = cal.method.as_deref() == Some("REQUEST")
                    && self.tentative_copy(&parts)
                    && msg.iter().all(|m| parts.iter().any(|s| s.event.recurrence_id == m.recurrence_id && same_version(m, &s.event)));
                if !same_version && !master.event.organizer.as_ref().is_some_and(|o| same_address(&o.email, sender)) {
                    return Some(InviteProblem::NotFromOrganizer);
                }
                // An invitation is out of date when the calendar has a later version of the
                // meeting (its SEQUENCE). The same version stamped earlier can still be answered
                // (the calendar keeps what it has): a server that keeps the calendar stamps its
                // copy whenever it writes it (SOGo does, as the organizer's copy changes), so the
                // invitation SOGo mailed was always "older" than the meeting it put there.
                let request = cal.method.as_deref() == Some("REQUEST");
                let stale = msg.iter().any(|m| {
                    parts
                        .iter()
                        .any(|s| s.event.recurrence_id == m.recurrence_id && if request { m.sequence < s.event.sequence } else { older(m, &s.event) })
                });
                // The series' first invitation once the organizer changed one of its occurrences
                // since (issue #101): no newer than the series, it leaves out an occurrence the
                // calendar has in a later version. Answered, it put the series back without that
                // change, as Outlook says such a one is out of date.
                let superseded = request
                    && msg.iter().find(|m| m.recurrence_id.is_none()).is_some_and(|m| {
                        m.sequence <= master.event.sequence
                            && parts.iter().any(|s| {
                                s.event.recurrence_id.is_some()
                                    && s.event.sequence > m.sequence
                                    && !msg.iter().any(|x| x.recurrence_id == s.event.recurrence_id)
                            })
                    });
                (stale || superseded).then_some(InviteProblem::OutOfDate)
            }
            _ => None,
        }
    }

    /// Whether the user hasn't answered these parts of an event: their own answer, wherever it's
    /// given, still `NEEDS-ACTION`.
    fn tentative_copy(&self, parts: &[&StoredEvent]) -> bool {
        let mine = self.my_addresses();
        let answers: Vec<&str> =
            parts.iter().flat_map(|p| p.event.attendees.iter()).filter(|a| is_mine(&a.email, &mine)).map(|a| a.partstat.as_str()).collect();
        !answers.is_empty() && answers.iter().all(|a| a.eq_ignore_ascii_case("NEEDS-ACTION"))
    }

    /// The invitation in the open message.
    pub fn invite(&self) -> Option<Invite> {
        // Its files still coming: asked again once they're here.
        let r = self.reading.as_ref().filter(|r| !r.text_first)?;
        let (cal, sender) = self.message_invitation(&r.key)?;
        let method = cal.method.clone().unwrap_or_else(|| "PUBLISH".into());
        if !matches!(method.as_str(), "REQUEST" | "REPLY" | "CANCEL" | "COUNTER" | "DECLINECOUNTER") {
            return None;
        }
        let event = cal.events.iter().find(|e| e.recurrence_id.is_none()).or_else(|| cal.events.first())?.clone();
        let mine = self.my_addresses();
        let parts = self.stored_parts(&event.uid).map(|(_, p)| p).unwrap_or_default();
        let stored = parts
            .iter()
            .find(|e| e.event.recurrence_id == event.recurrence_id)
            .or_else(|| parts.iter().find(|e| e.event.recurrence_id.is_none()))
            .map(|e| e.event.clone());
        let answer = stored
            .as_ref()
            .unwrap_or(&event)
            .attendees
            .iter()
            .find(|a| is_mine(&a.email, &mine))
            .map(|a| a.partstat.clone())
            .unwrap_or_else(|| "NEEDS-ACTION".into());
        // The guest the answer is from: the one its sender is, in the event that's taken in.
        // (The first guest named stood in when the sender wasn't one of them: an answer that
        // named the sender only in another part of the meeting set someone else's.)
        let answers = matches!(method.as_str(), "REPLY" | "COUNTER");
        let replier = answers.then(|| event.attendees.iter().find(|a| same_address(&a.email, &sender)).cloned()).flatten();
        let problem = self.answer_problem(&cal, &sender).or_else(|| (answers && replier.is_none()).then_some(InviteProblem::NotFromGuest));
        let recorded = if method == "COUNTER" {
            stored.as_ref().is_some_and(|s| s.start == event.start && s.end == event.end)
        } else {
            replier.as_ref().is_some_and(|who| {
                stored.as_ref().is_some_and(|s| s.attendees.iter().any(|a| same_address(&a.email, &who.email) && a.partstat == who.partstat))
            })
        };
        // A proposal taken is newer in the calendar for having been taken, not out of date.
        let problem = problem.filter(|p| !(recorded && method == "COUNTER" && *p == InviteProblem::OutOfDate));
        let (delegable, handed_to, handed_by) = self.handed(&method, &event, stored.as_ref().unwrap_or(&event), &r.key.account);
        Some(Invite { method, event, answer, in_calendar: !parts.is_empty(), replier, recorded, problem, delegable, handed_to, handed_by })
    }

    /// Answer the invitation in the open message: the event goes into the calendar (or out of
    /// it, when declined) and the organizer gets the answer. An invitation to some occurrences
    /// of a series changes those occurrences only.
    pub fn respond_to_invite(&mut self, answer: &str) -> CmdResult {
        let stat = partstat(answer).ok_or_else(|| CmdError::Params(format!("`{answer}`: answer accepted, tentative or declined")))?;
        let key = self.reading.as_ref().map(|r| r.key.clone()).ok_or_else(|| CmdError::Disabled("open the invitation first".into()))?;
        let (cal, sender) = self.message_invitation(&key).ok_or_else(|| CmdError::Disabled("this message has no invitation".into()))?;
        if cal.method.as_deref() != Some("REQUEST") {
            return Err(CmdError::Disabled("this message isn't an invitation".into()));
        }
        if let Some(p) = self.answer_problem(&cal, &sender) {
            return Err(CmdError::Disabled(p.reason().into()));
        }
        let account = key.account.clone();
        let me = self.account(&account).map(|a| a.config.email.clone()).unwrap_or_default();
        let mine = self.my_addresses();
        let uid = cal.events.first().map(|e| e.uid.clone()).unwrap_or_default();
        // The user's own copy (not a colleague's of the same meeting, in a calendar of theirs).
        let existing: Vec<StoredEvent> = self.stored_parts(&uid).map(|(_, parts)| parts.into_iter().cloned().collect()).unwrap_or_default();
        let mut events: Vec<CalEvent> = cal.events.into_iter().filter(|e| e.uid == uid).collect();
        // Sent by someone other than the organizer (a guest passing it on, a service for the
        // organizer): what the calendar has of it stays, only the user's answer changes.
        let passed_on = existing
            .iter()
            .find(|x| x.event.recurrence_id.is_none())
            .and_then(|x| x.event.organizer.as_ref())
            .is_some_and(|o| !same_address(&o.email, &sender));
        for e in &mut events {
            // The same version the calendar has, stamped earlier: what the calendar has stays.
            if let Some(kept) = existing.iter().find(|x| x.event.recurrence_id == e.recurrence_id && (older(e, &x.event) || passed_on)) {
                *e = kept.event.clone();
            }
            set_answer(e, &mine, &me, stat);
        }
        let whole = events.iter().any(|e| e.recurrence_id.is_none());
        // Declined where the server answers (Exchange), its copy stays for it to decline there.
        let delete = stat == "DECLINED" && !existing.iter().any(|e| !e.href.is_empty() && self.answers_on_server(&account, &e.calendar));
        let p = self.pim_mut(&account);
        let calendar =
            existing.first().map(|e| e.calendar.clone()).or_else(|| p.default_calendar().map(|c| c.id.clone())).unwrap_or_else(|| LOCAL.into());
        let mut remote = false;
        let answered: Vec<i64> = events.iter().filter_map(|e| e.recurrence_id).collect();
        if whole {
            // The series: into the calendar, replacing an earlier copy (an updated
            // invitation); out if declined.
            p.events.retain(|e| e.event.uid != uid);
            if delete {
                remote |= delete_items(p, &existing);
            } else {
                for e in &events {
                    let old = existing.iter().find(|x| x.event.recurrence_id == e.recurrence_id);
                    p.events.push(StoredEvent {
                        calendar: calendar.clone(),
                        href: old.map(|o| o.href.clone()).unwrap_or_default(),
                        etag: old.map(|o| o.etag.clone()).unwrap_or_default(),
                        event: e.clone(),
                        dirty: calendar != LOCAL,
                    });
                    remote |= calendar != LOCAL;
                }
            }
        } else {
            // Some occurrences: those change, the series and the others stay. One declined stays
            // too, with the user's answer, as a guest may change only that in the organizer's
            // meeting (RFC 6638 §3.2.2.1): taken out, SOGo refused it (issue #101). The calendar
            // doesn't show it.
            for e in &events {
                remote |= put_occurrence(p, &calendar, e.clone());
            }
        }
        // Put on this computer before the account's calendar on its server was found: moved
        // there once it is (issue #30).
        if existing.is_empty() && stat != "DECLINED" {
            self.placed_here(&account, &calendar, &uid);
        }
        // Answered while held: not to come back as tentative (a declined one) later.
        self.forget_held(&account, &uid, &events);
        self.after_pim_change(&account, remote);
        if let Some(first) = events.first().cloned() {
            self.answer_organizer(&account, &calendar, &existing, &first, stat)?;
        }
        // The invitation, and its earlier versions in the Inbox, out of the way (issue #31): all
        // of the meeting's for an answer to the series, else those naming only these occurrences.
        // Once the server has the answer (issue #101): one it refuses leaves the invitation here.
        let only = (!whole).then_some(answered.as_slice());
        let gone = if whole && delete { existing.as_slice() } else { &[] };
        let moved = self.tidy_when_stored(&account, &uid, only, &events, Some(&key), gone);
        Ok(serde_json::json!({"answer": stat, "uid": uid, "moved": moved}))
    }

    /// Answer an invitation already in the calendar (from the event form).
    pub fn respond_to_event(&mut self, uid: &str, answer: &str) -> CmdResult {
        let stat = partstat(answer).ok_or_else(|| CmdError::Params(format!("`{answer}`: answer accepted, tentative or declined")))?;
        let account = self.find_event(uid).map(|(a, _)| a.to_string()).ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?;
        let me = self.account(&account).map(|a| a.config.email.clone()).unwrap_or_default();
        let mine = self.my_addresses();
        let mut master = None;
        let mut answered = Vec::new();
        let p = self.pim_mut(&account);
        // In the user's own calendar: a colleague's copy (one the user may only read) isn't
        // theirs to answer in, and the server would refuse it.
        let theirs = p.theirs();
        if !p.events.iter().any(|e| e.event.uid == uid && !theirs.contains(&e.calendar)) {
            return Err(CmdError::Params("this calendar can't be changed".into()));
        }
        let mut remote = false;
        let copy: Vec<StoredEvent> = p.events.iter().filter(|e| e.event.uid == uid && !theirs.contains(&e.calendar)).cloned().collect();
        for e in p.events.iter_mut().filter(|e| e.event.uid == uid && !theirs.contains(&e.calendar)) {
            set_answer(&mut e.event, &mine, &me, stat);
            answered.push(e.event.clone());
            remote |= e.calendar != LOCAL;
            e.dirty |= e.calendar != LOCAL;
            if e.event.recurrence_id.is_none() {
                master = Some(e.event.clone());
            }
        }
        self.after_pim_change(&account, remote);
        let mut moved = 0;
        if let Some(m) = master {
            let calendar = copy.iter().find(|e| e.event.recurrence_id.is_none()).map(|e| e.calendar.clone()).unwrap_or_default();
            self.answer_organizer(&account, &calendar, &copy, &m, stat)?;
            // Answered from the calendar: its invitations in the Inbox out of the way too (issue
            // #31), unless it's the user's own meeting.
            let theirs = m.organizer.as_ref().is_some_and(|o| !is_mine(&o.email, &mine));
            if theirs {
                moved = self.tidy_when_stored(&account, uid, None, &answered, None, &[]);
            }
        }
        Ok(serde_json::json!({"answer": stat, "uid": uid, "moved": moved}))
    }

    /// Take in an answer from a guest, or a cancellation from the organizer, in the open message.
    pub fn apply_invite(&mut self) -> CmdResult {
        let key = self.reading.as_ref().map(|r| r.key.clone()).ok_or_else(|| CmdError::Disabled("open the invitation first".into()))?;
        let (cal, sender) = self.message_invitation(&key).ok_or_else(|| CmdError::Disabled("this message has no invitation".into()))?;
        let inv = self.invite().ok_or_else(|| CmdError::Disabled("this message has no invitation".into()))?;
        let uid = inv.event.uid.clone();
        // The version taken in: newer invitations to the meeting stay in the Inbox (issue #31).
        let taken: Vec<CalEvent> = cal.events.iter().filter(|e| e.uid == uid).cloned().collect();
        let Some(account) = self.stored_parts(&uid).map(|(a, _)| a.to_string()) else {
            return match inv.method.as_str() {
                "CANCEL" => {
                    // Not in the calendar (never answered, and taken out as it came): taken in all
                    // the same, so out of the way (issue #31). Its invitation, if held still, isn't
                    // to come in later (issue #30).
                    self.forget_held(&key.account, &uid, &taken);
                    let only = self.cancelled_only(&cal, &uid);
                    let moved = self.tidy_meeting_mail(&key.account, &uid, &["REQUEST", "CANCEL"], only.as_deref(), &taken, Some(&key));
                    Ok(serde_json::json!({"removed": false, "moved": moved}))
                }
                "REPLY" => Err(CmdError::Disabled("the event isn't in your calendar".into())),
                _ => Err(CmdError::Disabled("answer the invitation instead".into())),
            };
        };
        if let Some(p) = self.invite_problem(&cal, &sender) {
            return Err(CmdError::Disabled(p.reason().into()));
        }
        match inv.method.as_str() {
            "CANCEL" => {
                // Cancelled by the organizer: no answer is sent. The whole series, or the
                // occurrences it names.
                let cancelled: Vec<Option<i64>> = cal.events.iter().filter(|e| e.uid == uid).map(|e| e.recurrence_id).collect();
                let remote = cancel_parts(self.pim_mut(&account), &uid, &cancelled);
                self.forget_held(&key.account, &uid, &taken);
                self.after_pim_change(&account, remote);
                // The cancellation, and the meeting's invitations, out of the way (issue #31).
                let only = self.cancelled_only(&cal, &uid);
                let moved = self.tidy_meeting_mail(&key.account, &uid, &["REQUEST", "CANCEL"], only.as_deref(), &taken, Some(&key));
                Ok(serde_json::json!({"removed": true, "moved": moved}))
            }
            "REPLY" => {
                let who = inv.replier.ok_or_else(|| CmdError::Disabled("the answer names no one".into()))?;
                self.record_answer(&account, &uid, inv.event.recurrence_id, &who, &inv.event.attendees);
                self.tidy_reply_mail(&key);
                Ok(serde_json::json!({"recorded": who.partstat}))
            }
            _ => Err(CmdError::Disabled("answer the invitation instead".into())),
        }
    }

    /// The occurrences a cancellation names, when it names some only (`None`: the whole
    /// meeting).
    fn cancelled_only(&self, cal: &ICalendar, uid: &str) -> Option<Vec<i64>> {
        let parts: Vec<Option<i64>> = cal.events.iter().filter(|e| e.uid == uid).map(|e| e.recurrence_id).collect();
        occurrences_only(&parts)
    }

    /// Send the organizer the user's answer.
    fn send_reply(&mut self, account: &str, event: &CalEvent, stat: &str) -> Result<(), CmdError> {
        let Some(organizer) = event.organizer.clone().filter(|o| addr::is_valid_email(&o.email)) else { return Ok(()) };
        let config = self.account(account).map(|a| a.config.clone()).unwrap_or_default();
        // Answered from the address that was invited, when it's one of the account's others
        // and its own wasn't (issue #81): from the account's own, the organizer's program saw
        // an answer for one guest sent by someone else, and took none of it.
        let own_invited = event.attendees.iter().any(|a| a.email.eq_ignore_ascii_case(&config.email));
        let invited =
            event.attendees.iter().filter(|_| !own_invited).find_map(|a| config.identity(&a.email)).map(|i| i.email.clone()).unwrap_or_default();
        let sender = config.sender(&invited);
        // One's own meeting (organised from the address this would come from): no one to answer.
        if organizer.email.eq_ignore_ascii_case(&sender.email) || organizer.email.eq_ignore_ascii_case(&config.email) {
            return Ok(());
        }
        let me = (sender.name.clone(), sender.email.clone());
        let mine = self.my_addresses();
        let mut reply = event.clone();
        // The user's answer, and whom they handed their place to (RFC 5546 §3.2.2.3: the new
        // guest goes with it, the organizer's copy takes them in).
        reply.attendees.retain(|a| is_mine(&a.email, &mine) || (stat == "DELEGATED" && is_mine(&a.delegated_from, &mine)));
        if reply.attendees.is_empty() {
            reply.attendees.push(Attendee { email: me.1.clone(), name: me.0.clone(), partstat: stat.into(), rsvp: false, ..Default::default() });
        }
        reply.description.clear();
        // The user's alarms are their own: each goes whole (its lines left after a lone `BEGIN`
        // taken out would end a component never begun).
        ical::set_reminder(&mut reply, None);
        // In the window's language (issue #235).
        let w = &self.mail_words;
        let (head, said) = match stat {
            "ACCEPTED" => (&w.accepted, &w.accepted_body),
            "TENTATIVE" => (&w.tentative, &w.tentative_body),
            "DELEGATED" => (&w.delegated, &w.declined_body),
            _ => (&w.declined, &w.declined_body),
        };
        let who = if me.0.is_empty() { me.1.clone() } else { me.0.clone() };
        let summary = event.summary.as_str();
        let to_whom = reply.attendees.iter().find(|a| is_mine(&a.delegated_from, &mine)).filter(|_| stat == "DELEGATED");
        let body = match to_whom {
            Some(d) => {
                let delegate = if d.name.is_empty() { &d.email } else { &d.name };
                MailWords::fill(&w.delegated_answer_body, &[("who", &who), ("delegate", delegate), ("summary", summary)])
            }
            None => MailWords::fill(said, &[("who", &who), ("summary", summary)]),
        };
        let to = vec![EmailAddress::new(organizer.name.clone(), organizer.email.clone())];
        let subject = MailWords::fill(head, &[("summary", summary)]);
        self.send_itip(account, Itip { from: &invited, to, method: "REPLY", events: &[reply], subject: &subject, body: &body })
    }

    /// Invite the guests of one of the user's events (`REQUEST`), tell them of a change
    /// (`UPDATE`, sent as a `REQUEST` that says it's an update), or that it's off (`CANCEL`, with
    /// the user's own words when they gave some: the event's notes then). In the window's
    /// language (issue #235).
    pub fn send_invitations(&mut self, event: &CalEvent, account: &str, method: &str) -> Result<usize, CmdError> {
        let update = method == "UPDATE";
        let method = if update { "REQUEST" } else { method };
        let config = self.account(account).map(|a| a.config.clone()).unwrap_or_default();
        // From the address that organises it, when that's one of the account's others. The
        // organizer isn't invited to their own meeting; another of the account's addresses
        // that's a guest (a list the user also sends as) is.
        let from = event.organizer.as_ref().and_then(|o| config.identity(&o.email)).map(|i| i.email.clone()).unwrap_or_default();
        let me = config.sender(&from).email;
        let to: Vec<EmailAddress> = event
            .attendees
            .iter()
            .filter(|a| !a.email.eq_ignore_ascii_case(&me) && !a.email.eq_ignore_ascii_case(&config.email) && addr::is_valid_email(&a.email))
            .map(|a| EmailAddress::new(a.name.clone(), a.email.clone()))
            .collect();
        if to.is_empty() {
            return Ok(0);
        }
        let mut e = event.clone();
        let w = &self.mail_words;
        let summary = event.summary.as_str();
        let when = w.time(event.start, &self.clock);
        let (subject, body) = if method == "CANCEL" {
            e.status = "CANCELLED".into();
            let (subject, mut body) = if event.recurrence_id.is_some() {
                // One occurrence of a series: which one, or it read as the whole series called off.
                let v = [("summary", summary), ("when", when.as_str())];
                (MailWords::fill(&w.cancelled_on, &v), MailWords::fill(&w.cancelled_on_body, &v))
            } else {
                (MailWords::fill(&w.cancelled, &[("summary", summary)]), MailWords::fill(&w.cancelled_body, &[("summary", summary)]))
            };
            // What the user wrote when asked to send it.
            if !event.description.trim().is_empty() {
                body.push_str("\n\n");
                body.push_str(&event.description);
            }
            (subject, body)
        } else {
            let head = if update { &w.updated } else { &w.invitation };
            let lines = w.when_where(&when, &event.location);
            (MailWords::fill(head, &[("summary", summary)]), format!("{summary}\n{lines}\n\n{}", event.description))
        };
        let n = to.len();
        // A series sent as a whole goes with its changed occurrences (RFC 5546 §3.2.2): a guest's
        // calendar takes the whole series as the message has it, and dropped those it left out.
        let mut events = vec![e];
        if method == "REQUEST"
            && event.recurrence_id.is_none()
            && (event.rrule.is_some() || !event.rdates.is_empty())
            && let Some(p) = self.pim.get(account)
        {
            let changed = p.events.iter().filter(|x| {
                x.event.uid == event.uid && x.event.recurrence_id.is_some() && x.event.status != "CANCELLED" && !p.is_theirs(&x.calendar)
            });
            events.extend(changed.map(|x| x.event.clone()));
        }
        self.send_itip(account, Itip { from: &from, to, method, events: &events, subject: &subject, body: &body })?;
        Ok(n)
    }

    /// Send a message carrying a calendar (`text/calendar; method=…`, RFC 6047) from `account`.
    fn send_itip(&mut self, account: &str, m: Itip) -> Result<(), CmdError> {
        let Itip { from, to, method, events, subject, body } = m;
        // From an account that can't send, the answer stays unsent, and the user is told (it was
        // filed in a data file's Sent Items as if it had gone).
        if let Some(b) = self.send_block(account) {
            self.notice(format!("{subject}: not sent ({})", b.reason()), true);
            return Ok(());
        }
        let acc = self.account(account).ok_or_else(|| CmdError::Failed("the account is gone".into()))?;
        let from = acc.config.sender(from);
        let local = acc.is_local();
        let sent_folder = acc.folder(FolderRole::Sent).map(|f| f.path.clone());
        let ics = ical::write(events, Some(method), self.clock.now);
        let mut d = mime::Draft {
            to,
            subject: subject.to_string(),
            body: body.to_string(),
            // Inline beside the text, as iMIP says (RFC 6047 §2.4): Exchange shows a calendar
            // attached as a file only as a file, with no meeting and no buttons to answer.
            calendar: Some(mime::OutCalendar { method: method.to_string(), data: ics }),
            ..Default::default()
        };
        // The organisation's disclaimer, as under every message written (issue #245).
        self.add_disclaimer(&from.email, &mut d);
        let now = self.clock.now;
        let mid = mime::new_message_id(&from.email, now, self.random());
        let raw = mime::build(&d, &from, now, &mid).map_err(CmdError::Failed)?;
        if local {
            if let Some(folder) = &sent_folder {
                self.file_locally(account, folder, &raw, true)?;
            }
            return Ok(());
        }
        let id = self.fresh_id();
        self.jobs.push(Job::Send { account: account.to_string(), id, raw, from: from.email.clone(), recipients: d.recipients(), sent_folder });
        Ok(())
    }
}

/// A message carrying a calendar, to send.
struct Itip<'a> {
    /// The account's address it's from: one of its others; empty, its own.
    from: &'a str,
    to: Vec<EmailAddress>,
    /// What it asks or answers (`REQUEST`, `CANCEL`, `REPLY`).
    method: &'a str,
    events: &'a [CalEvent],
    subject: &'a str,
    body: &'a str,
}

/// Set the user's answer on an event (adding them as a guest when the invitation came through a
/// list or an alias).
fn set_answer(e: &mut CalEvent, mine: &[String], me: &str, stat: &str) {
    let mut found = false;
    for a in e.attendees.iter_mut().filter(|a| is_mine(&a.email, mine)) {
        a.partstat = stat.to_string();
        a.rsvp = false;
        // Answered after handing the place on: the user's own again.
        a.delegated_to.clear();
        found = true;
    }
    if !found && !me.is_empty() {
        e.attendees.push(Attendee { email: me.to_string(), name: String::new(), partstat: stat.to_string(), rsvp: false, ..Default::default() });
    }
    // Issue #32: Outlook sends the guest's copy as tentative; accepted, it shows as busy (or as
    // the organizer meant it to), not tentative for good.
    ical::show_as_answered(e, stat);
}

/// The occurrences `parts` (each a part's `RECURRENCE-ID`) name, when they name occurrences
/// only (`None`: one is the series, so all of it).
pub(crate) fn occurrences_only(parts: &[Option<i64>]) -> Option<Vec<i64>> {
    (!parts.iter().any(Option::is_none)).then(|| parts.iter().flatten().copied().collect())
}

/// Take a cancelled meeting out of the calendar: the whole of it, or the occurrences `parts`
/// name ([`occurrences_only`]). True when the server has something to learn.
pub(crate) fn cancel_parts(p: &mut Pim, uid: &str, parts: &[Option<i64>]) -> bool {
    match occurrences_only(parts) {
        None => {
            let gone: Vec<StoredEvent> = p.events.iter().filter(|e| e.event.uid == uid).cloned().collect();
            p.events.retain(|e| e.event.uid != uid);
            delete_items(p, &gone)
        }
        Some(at) => at.into_iter().fold(false, |remote, at| drop_occurrence(p, uid, at) | remote),
    }
}

/// Delete these parts of an event on the server: each item once. True when the server has
/// something to learn.
pub(crate) fn delete_items(p: &mut Pim, gone: &[StoredEvent]) -> bool {
    let mut remote = false;
    for g in gone.iter().filter(|g| !g.href.is_empty()) {
        if !p.deleted.iter().any(|t| t.href == g.href) {
            p.deleted.push(Tombstone { href: g.href.clone(), etag: g.etag.clone(), calendar: g.calendar.clone() });
        }
        remote = true;
    }
    remote
}

/// Take one occurrence out of a series (declined, or cancelled by the organizer): an exception
/// on the series, and a changed copy of it goes. On the server only that copy's own item is
/// deleted; one it shares with the rest of the series (CalDAV keeps a series in one item) is
/// written again without it. True when the server has something to learn.
pub(crate) fn drop_occurrence(p: &mut Pim, uid: &str, at: i64) -> bool {
    let gone: Vec<StoredEvent> = p.events.iter().filter(|e| e.event.uid == uid && e.event.recurrence_id == Some(at)).cloned().collect();
    p.events.retain(|e| !(e.event.uid == uid && e.event.recurrence_id == Some(at)));
    let mut remote = false;
    for g in gone.iter().filter(|g| !g.href.is_empty()) {
        match p.events.iter_mut().find(|e| e.event.uid == uid && e.href == g.href) {
            Some(rest) => rest.dirty = true,
            None => {
                delete_items(p, std::slice::from_ref(g));
            }
        }
        remote = true;
    }
    if let Some(m) = p.events.iter_mut().find(|e| e.event.uid == uid && e.event.recurrence_id.is_none()) {
        if !m.event.exdates.contains(&at) && m.event.exdates.len() < MAX_EXDATES {
            m.event.exdates.push(at);
        }
        let r = m.calendar != LOCAL;
        m.dirty |= r;
        remote |= r;
    }
    remote
}

/// Whether a series keeps as many occurrences taken out as it can ([`MAX_EXDATES`]), `at` not
/// among them: taking that one out ([`drop_occurrence`]) would leave it in.
pub(crate) fn exceptions_full(p: &Pim, uid: &str, at: i64) -> bool {
    p.events
        .iter()
        .find(|e| e.event.uid == uid && e.event.recurrence_id.is_none())
        .is_some_and(|m| m.event.exdates.len() >= MAX_EXDATES && !m.event.exdates.contains(&at))
}

/// Put one changed occurrence of a series in the calendar, replacing an earlier copy of it (and
/// bringing it back if it had been taken out). True when the server has something to learn.
fn put_occurrence(p: &mut Pim, calendar: &str, e: CalEvent) -> bool {
    let at = e.recurrence_id;
    // Not a colleague's copy of the meeting (one they may only read): that one only goes.
    let old = p.events.iter().find(|x| x.event.uid == e.uid && x.event.recurrence_id == at && !p.is_theirs(&x.calendar)).cloned();
    p.events.retain(|x| !(x.event.uid == e.uid && x.event.recurrence_id == at));
    if let Some(at) = at
        && let Some(m) = p.events.iter_mut().find(|x| x.event.uid == e.uid && x.event.recurrence_id.is_none())
        && m.event.exdates.contains(&at)
    {
        m.event.exdates.retain(|x| *x != at);
        m.dirty |= m.calendar != LOCAL;
    }
    let calendar = old.as_ref().map_or_else(|| calendar.to_string(), |o| o.calendar.clone());
    let remote = calendar != LOCAL;
    p.events.push(StoredEvent {
        href: old.as_ref().map(|o| o.href.clone()).unwrap_or_default(),
        etag: old.map(|o| o.etag).unwrap_or_default(),
        calendar,
        event: e,
        dirty: remote,
    });
    remote
}
