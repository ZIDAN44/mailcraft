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
mod awaited;
#[cfg(test)]
pub(crate) use awaited::ANSWER_AGAIN;
mod accepted;
mod backlog;
mod counter;
mod delegate;
mod fit;
mod forward;
mod kept;
mod notices;
mod occurrence;
mod parts;
mod sending;
mod tidy;
mod words;

#[cfg(test)]
pub(crate) use arrival::HOLD_SECS;
pub(crate) use arrival::{MAX_ARRIVED_INVITES, drop_empty_local};
use awaited::Missing;
pub use backlog::{WaitingInvite, WaitingSearch};
pub use counter::{PassedOn, proposals_allowed};
pub use fit::{Fit, InviteDay};
pub use forward::forwarding_allowed;
pub use notices::Route;
pub(super) use parts::occurrence_placed;
pub(crate) use parts::{cancel_parts, delete_items, drop_occurrence, exceptions_full, occurrences_only, put_occurrence};
use sending::Itip;
pub use tidy::AnsweredInvites;
pub(crate) use tidy::WaitingTidy;
pub use words::{MailWords, PRINT_WORDS, PrintWords};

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
    /// A guest's answer or proposal, for a meeting someone else organizes.
    NotOrganizer,
    /// Its events are of more than one meeting ([`meeting_of`]).
    SeveralMeetings,
}

impl InviteProblem {
    /// What to tell the user (the interface translates it).
    pub fn reason(self) -> &'static str {
        match self {
            Self::NotFromOrganizer => "This update wasn't sent by the meeting's organizer, so it can't change your calendar.",
            Self::NotFromGuest => "This answer wasn't sent by the guest it's from, so it can't be recorded.",
            Self::OutOfDate => "This invitation is out of date: your calendar has a newer version.",
            Self::NotOrganizer => "You don't organize this meeting, so this message can't change your calendar.",
            Self::SeveralMeetings => "This message is about more than one meeting, so it can't be answered or change your calendar.",
        }
    }
}

/// Whether a calendar is a message between a meeting's organizer and its guests (iTIP, RFC 5546),
/// not one sent to read (`PUBLISH`, or no method), which may hold a whole calendar.
fn is_scheduling(cal: &ICalendar) -> bool {
    matches!(cal.method.as_deref(), Some("REQUEST" | "REPLY" | "CANCEL" | "COUNTER" | "DECLINECOUNTER"))
}

/// The meeting such a message is about: the one `UID` all its events have (RFC 5546, section
/// 3.2: one a message). `None` when they have several. Whoever looks for it asks here: who may
/// send the message is asked of this meeting, its card shows it, and what's done is done to it.
pub(crate) fn meeting_of(cal: &ICalendar) -> Option<&str> {
    let uid = cal.events.first()?.uid.as_str();
    cal.events.iter().all(|e| e.uid == uid).then_some(uid)
}

/// Its event, of that meeting: the series' (or the only one), else the first occurrence's.
fn event_of(cal: &ICalendar) -> Option<&CalEvent> {
    meeting_of(cal)?;
    cal.events.iter().find(|e| e.recurrence_id.is_none()).or_else(|| cal.events.first())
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

/// Whether the calendar's copy of an event is what the message says: its organizer's, at its
/// times, and of its version, unless the server tells none (`unsaid`).
fn as_it_says(msg: &CalEvent, stored: &CalEvent, unsaid: bool) -> bool {
    let organizer = msg.organizer.as_ref().zip(stored.organizer.as_ref()).is_some_and(|(a, b)| same_address(&a.email, &b.email));
    organizer && (unsaid || msg.sequence == stored.sequence) && (msg.start, msg.end, msg.all_day) == (stored.start, stored.end, stored.all_day)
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
            // A data file's account has the file's name for an address.
            .filter(|a| !a.is_data_file())
            .flat_map(|a| a.config.addresses().chain([a.config.username.as_str()]))
            .map(|e| e.trim().to_ascii_lowercase())
            .filter(|e| e.contains('@'))
            .collect()
    }

    /// The addresses of the account `id` (lower case): its own, its aliases' and its user name,
    /// as [`Session::guest_in`] goes by (issue #469: a meeting organized by another of the
    /// user's accounts was refused as this one's own). Every account's for a data file's account
    /// (its address the file's name) or one not known, as [`Session::my_addresses`].
    pub(crate) fn addresses_in(&self, id: &str) -> Vec<String> {
        match self.accounts.iter().find(|a| a.config.id == id).filter(|a| !a.is_data_file()) {
            Some(a) => {
                a.config.addresses().chain([a.config.username.as_str()]).map(|e| e.trim().to_ascii_lowercase()).filter(|e| e.contains('@')).collect()
            }
            None => self.my_addresses(),
        }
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
        let cal = self.calendar_of(&ics);
        (!cal.events.is_empty()).then_some((cal, from))
    }

    /// The calendar file `ics` of a message. Of one that schedules a meeting, each part of it (the
    /// series, or an occurrence) once: the first, which is the one shown, not another given after
    /// it, which the calendar would take in its place.
    fn calendar_of(&self, ics: &str) -> ICalendar {
        let mut cal = ical::parse_in(ics, self.clock.local_zone());
        if is_scheduling(&cal) {
            let mut seen = std::collections::HashSet::new();
            cal.events.retain(|e| seen.insert((e.uid.clone(), e.recurrence_id)));
        }
        cal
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

    /// The account holding an event (the series or any occurrence of it), and its parts there,
    /// the current copy's first ([`current_first`]).
    fn stored_parts(&self, uid: &str) -> Option<(&str, Vec<&StoredEvent>)> {
        self.pim_in_order(self.event_account.as_deref()).into_iter().find_map(|(a, p)| {
            // Not a colleague's copy of the meeting (a calendar of theirs the user subscribed
            // to in SOGo, or one they may only read): the user's own is answered and updated.
            let parts: Vec<&StoredEvent> = p.events.iter().filter(|e| e.event.uid == uid && !p.is_theirs(&e.calendar)).collect();
            (!parts.is_empty()).then(|| (a, current_first(parts)))
        })
    }

    /// [`Session::stored_parts`], in `account`'s calendars alone when it's named (another of the
    /// user's accounts may have its own copy: the organizer's, issue #469).
    fn stored_parts_in(&self, account: Option<&str>, uid: &str) -> Option<(&str, Vec<&StoredEvent>)> {
        let Some(account) = account else { return self.stored_parts(uid) };
        let (a, p) = self.pim.get_key_value(account)?;
        let parts: Vec<&StoredEvent> = p.events.iter().filter(|e| e.event.uid == uid && !p.is_theirs(&e.calendar)).collect();
        (!parts.is_empty()).then(|| (a.as_str(), current_first(parts)))
    }

    /// The meeting `uid` as `account` has it, else as any of the user's accounts does.
    fn copy_for(&self, account: Option<&str>, uid: &str) -> Option<(&str, Vec<&StoredEvent>)> {
        self.stored_parts_in(account, uid).or_else(|| self.stored_parts(uid))
    }

    /// Why the calendar in a message (from `sender`, come to the account `came_to`) can't be taken
    /// in, if it can't.
    fn invite_problem(&self, came_to: &str, cal: &ICalendar, sender: &str) -> Option<InviteProblem> {
        self.invite_problem_in(came_to, None, cal, sender)
    }

    /// [`Session::invite_problem`], of an invitation that came to `account`: told by its copy of
    /// the meeting, when it has one, as it's answered there. Another of the user's accounts may
    /// have another version (found in GHSA-j6hp-9m89-5m2c's thirty-fourth review: told by the
    /// first's, or the one a command named, the question said one version and another went).
    fn invite_problem_in(&self, came_to: &str, account: Option<&str>, cal: &ICalendar, sender: &str) -> Option<InviteProblem> {
        let Some(uid) = meeting_of(cal) else {
            return (is_scheduling(cal) && !cal.events.is_empty()).then_some(InviteProblem::SeveralMeetings);
        };
        let msg: Vec<&CalEvent> = cal.events.iter().collect();
        match cal.method.as_deref() {
            // A guest's answer: from them, to the user's own meeting (or one not in the calendar).
            Some("REPLY") => {
                if !msg.iter().any(|e| e.attendees.iter().any(|a| same_address(&a.email, sender))) {
                    return Some(InviteProblem::NotFromGuest);
                }
                (self.recorded_copy(came_to, uid).is_none() && self.stored_parts(uid).is_some()).then_some(InviteProblem::NotOrganizer)
            }
            // A proposal of a new time (issue #238): for the user's own meeting, from one of its
            // guests (one not on the list proposes nothing), for the meeting as it is now.
            Some("COUNTER") => {
                // The copy it's taken in ([`Session::organized_copy`]), as it is now.
                let Some((_, parts)) = self.organized_copy(came_to, uid) else {
                    return self.stored_parts(uid).map(|_| InviteProblem::NotOrganizer);
                };
                let parts = current_parts(&parts);
                let master = parts.first()?;
                let guest = master.event.attendees.iter().any(|a| same_address(&a.email, sender))
                    && msg.iter().any(|e| e.attendees.iter().any(|a| same_address(&a.email, sender)));
                if !guest {
                    return Some(InviteProblem::NotFromGuest);
                }
                // One occurrence's, against that occurrence as it is (moved on its own, it's a
                // version ahead of the series, issue #471).
                let now =
                    |m: &CalEvent| parts.iter().find(|s| m.recurrence_id.is_some() && s.event.recurrence_id == m.recurrence_id).unwrap_or(master);
                msg.iter().any(|m| m.sequence < now(m).event.sequence).then_some(InviteProblem::OutOfDate)
            }
            // The organizer turning down the user's proposal: from them only.
            Some("DECLINECOUNTER") => {
                let (_, parts) = self.stored_parts(uid)?;
                (!organized_by(&parts, sender)).then_some(InviteProblem::NotFromOrganizer)
            }
            Some("REQUEST" | "CANCEL") => {
                // A new invitation can come from anyone; what's in the calendar changes only
                // from its organizer, and only for something newer.
                let (_, parts) = self.copy_for(account, uid)?;
                let master = parts.iter().find(|e| e.event.recurrence_id.is_none()).or_else(|| parts.first())?;
                // The very invitation put there as tentative when it arrived (issue #20), not
                // answered yet: answering it changes nothing else, whoever sent it (a calendar
                // service sends for the organizer, and could send it before it was there). A
                // newer version, or a cancellation, still has to come from the organizer.
                let same_version = cal.method.as_deref() == Some("REQUEST")
                    && self.tentative_copy(&parts)
                    && msg.iter().all(|m| parts.iter().any(|s| s.event.recurrence_id == m.recurrence_id && same_version(m, &s.event)));
                if !same_version && !organized_by(&parts, sender) {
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
        if !is_scheduling(&cal) {
            return None;
        }
        // (Of several meetings, the first: shown with why nothing can be done with it.)
        let event = event_of(&cal).or_else(|| cal.events.first())?.clone();
        let mine = self.my_addresses();
        // The copy in the account the invitation came to: another of the user's may have its
        // own (the organizer's, issue #469), which a guest's answer or proposal is for.
        let its = match method.as_str() {
            "REPLY" => self.recorded_copy(&r.key.account, &event.uid),
            "COUNTER" => self.organized_copy(&r.key.account, &event.uid),
            _ => None,
        };
        let its = its.or_else(|| self.stored_parts_in(Some(&r.key.account), &event.uid));
        let parts = its.map(|(_, p)| current_parts(&p)).unwrap_or_default();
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
            .filter(|a| !a.eq_ignore_ascii_case("NEEDS-ACTION"))
            // Answered, and waiting for the server's copy (issue #385).
            .or_else(|| self.awaited_answer(&r.key.account, &event).filter(|_| method == "REQUEST"))
            .unwrap_or_else(|| "NEEDS-ACTION".into());
        // The guest the answer is from: the one its sender is, in the event that's taken in.
        // (The first guest named stood in when the sender wasn't one of them: an answer that
        // named the sender only in another part of the meeting set someone else's.)
        let answers = matches!(method.as_str(), "REPLY" | "COUNTER");
        let replier = answers.then(|| event.attendees.iter().find(|a| same_address(&a.email, &sender)).cloned()).flatten();
        let problem =
            self.answer_problem(&r.key.account, &cal, &sender).or_else(|| (answers && replier.is_none()).then_some(InviteProblem::NotFromGuest));
        let recorded = if method == "COUNTER" {
            stored.as_ref().is_some_and(|s| s.start == event.start && s.end == event.end)
        } else {
            replier.as_ref().is_some_and(|who| {
                stored.as_ref().is_some_and(|s| s.attendees.iter().any(|a| same_address(&a.email, &who.email) && a.partstat == who.partstat))
            })
        };
        // A proposal taken is newer in the calendar for having been taken, not out of date.
        let problem = problem.filter(|p| !(recorded && method == "COUNTER" && *p == InviteProblem::OutOfDate));
        // Passed on by a guest, what's answered is the calendar's meeting: that's shown.
        let kept = (method == "REQUEST" && problem.is_none()).then(|| self.kept_for(&r.key.account, &cal, &event.uid, &sender)).flatten();
        let event = kept.and_then(|k| k.into_iter().next()).map_or(event, |(_, e)| e);
        let (delegable, handed_to, handed_by) = self.handed(&method, &event, stored.as_ref().unwrap_or(&event), &r.key.account);
        Some(Invite { method, event, answer, in_calendar: !parts.is_empty(), replier, recorded, problem, delegable, handed_to, handed_by })
    }

    /// Answer the invitation in the open message: the event goes into the calendar (or out of
    /// it, when declined) and the organizer gets the answer. An invitation to some occurrences
    /// of a series changes those occurrences only.
    pub fn respond_to_invite(&mut self, answer: &str) -> CmdResult {
        self.respond_open(answer, Missing::Await)
    }

    /// [`Session::respond_to_invite`], the server's copy of the meeting not here (`missing`).
    fn respond_open(&mut self, answer: &str, missing: Missing) -> CmdResult {
        let stat = partstat(answer).ok_or_else(|| CmdError::Params(format!("`{answer}`: answer accepted, tentative or declined")))?;
        let key = self.reading.as_ref().map(|r| r.key.clone()).ok_or_else(|| CmdError::Disabled("open the invitation first".into()))?;
        let none = || CmdError::Disabled("this message has no invitation".into());
        let (ics, sender) = self.message_ics(&key, None).ok_or_else(none)?;
        let cal = Some(self.calendar_of(&ics)).filter(|c| !c.events.is_empty()).ok_or_else(none)?;
        if cal.method.as_deref() != Some("REQUEST") {
            return Err(CmdError::Disabled("this message isn't an invitation".into()));
        }
        let invite = mailcraft_model::pim::HeldInvite { key, since: self.clock.now, ics, from: sender.clone() };
        self.respond_with(invite, cal, &sender, stat, missing)
    }

    /// Answer (`stat`) the invitation `cal` from `sender`, that came in the message `invite`.
    fn respond_with(&mut self, invite: mailcraft_model::pim::HeldInvite, cal: ICalendar, sender: &str, stat: &str, missing: Missing) -> CmdResult {
        let key = invite.key.clone();
        if let Some(p) = self.answer_problem(&key.account, &cal, sender) {
            return Err(CmdError::Disabled(p.reason().into()));
        }
        let account = key.account.clone();
        let me = self.account(&account).map(|a| a.config.email.clone()).unwrap_or_default();
        let mine = self.my_addresses();
        let uid = meeting_of(&cal).map(str::to_string).ok_or_else(|| CmdError::Disabled(InviteProblem::SeveralMeetings.reason().into()))?;
        // The user's own copy (not a colleague's of the same meeting, in a calendar of theirs), in
        // the account answering: another of the user's accounts may have its own (the organizer's,
        // issue #469), whose calendar and place on its server aren't this one's.
        let existing: Vec<StoredEvent> =
            self.stored_parts_in(Some(&account), &uid).map(|(_, parts)| parts.into_iter().cloned().collect()).unwrap_or_default();
        // On Exchange the answer is given on the server's copy of the meeting (issue #364): one
        // made here before that copy is read would be the meeting twice. It's read again first.
        // So too for the series, where the calendar has an occurrence of it alone.
        if missing != Missing::Go && self.exchange_places_invites(&account) && self.copy_missing(&account, &cal, &uid) {
            if missing == Missing::Await {
                return self.await_copy(invite, &uid, stat);
            }
            self.servers_copy_first(&account)?;
        }
        // Sent by someone other than the organizer (a guest passing it on, a service for the
        // organizer): what the calendar has of it stays, only the user's answer changes.
        if let Some(kept) = self.kept_for(&account, &cal, &uid, sender) {
            let whole = cal.events.iter().any(|e| e.uid == uid && e.recurrence_id.is_none());
            return self.answer_as_kept(&key, &uid, kept, whole, stat);
        }
        let mut events: Vec<CalEvent> = cal.events;
        for e in &mut events {
            // The same version the calendar has, stamped earlier: what the calendar has stays.
            if let Some(kept) = existing.iter().find(|x| x.event.recurrence_id == e.recurrence_id && older(e, &x.event)) {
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

    /// An error, and its calendar read again, when `account`'s server puts a meeting the calendar
    /// doesn't have yet there itself.
    fn servers_copy_first(&mut self, account: &str) -> Result<(), CmdError> {
        if !self.exchange_places_invites(account) {
            return Ok(());
        }
        let job = Job::SyncDav { account: account.to_string() };
        if !self.jobs.contains(&job) {
            self.jobs.push(job);
        }
        Err(CmdError::Disabled("the meeting is still being read from the server's calendar: answer it in a moment".into()))
    }

    /// Answer an invitation already in the calendar (from the event form).
    pub fn respond_to_event(&mut self, uid: &str, answer: &str) -> CmdResult {
        // Where the user has it themself, before one with a colleague's copy alone (refused).
        let own = self.own_series(self.event_account.as_deref(), uid).map(|(a, _)| a);
        let account =
            own.or_else(|| self.find_event(uid).map(|(a, _)| a)).map(str::to_string).ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?;
        self.respond_in(&account, uid, answer)
    }

    /// Answer the invitation `uid` as `account` has it in its calendar.
    fn respond_in(&mut self, account: &str, uid: &str, answer: &str) -> CmdResult {
        let stat = partstat(answer).ok_or_else(|| CmdError::Params(format!("`{answer}`: answer accepted, tentative or declined")))?;
        let account = account.to_string();
        let me = self.account(&account).map(|a| a.config.email.clone()).unwrap_or_default();
        let mine = self.my_addresses();
        let mut answered = Vec::new();
        // The current copy first: its version is the one the organizer is answered for, as a
        // proposal is made for it (found in GHSA-j6hp-9m89-5m2c's thirty-sixth review).
        let copy: Vec<StoredEvent> =
            self.stored_parts_in(Some(&account), uid).map(|(_, parts)| parts.into_iter().cloned().collect()).unwrap_or_default();
        let p = self.pim_mut(&account);
        // In the user's own calendar: a colleague's copy (one the user may only read) isn't
        // theirs to answer in, and the server would refuse it.
        let theirs = p.theirs();
        if !p.events.iter().any(|e| e.event.uid == uid && !theirs.contains(&e.calendar)) {
            return Err(CmdError::Params("this calendar can't be changed".into()));
        }
        let mut remote = false;
        for e in p.events.iter_mut().filter(|e| e.event.uid == uid && !theirs.contains(&e.calendar)) {
            set_answer(&mut e.event, &mine, &me, stat);
            answered.push(e.event.clone());
            remote |= e.calendar != LOCAL;
            e.dirty |= e.calendar != LOCAL;
        }
        let master = copy.first().filter(|e| e.event.recurrence_id.is_none()).map(|e| {
            let mut master = e.event.clone();
            set_answer(&mut master, &mine, &me, stat);
            master
        });
        self.after_pim_change(&account, remote);
        let mut moved = 0;
        if let Some(m) = master {
            let calendar = copy.first().map(|e| e.calendar.clone()).unwrap_or_default();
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

    /// The meeting the open message is about, for a command that names none.
    pub(crate) fn invited_to(&self) -> Result<String, CmdError> {
        let inv = self.invite().ok_or_else(|| CmdError::Disabled("open the invitation first".into()))?;
        match inv.problem {
            Some(p @ InviteProblem::SeveralMeetings) => Err(CmdError::Disabled(p.reason().into())),
            _ => Ok(inv.event.uid),
        }
    }

    /// Take in an answer from a guest, or a cancellation from the organizer, in the open message.
    pub fn apply_invite(&mut self) -> CmdResult {
        let key = self.reading.as_ref().map(|r| r.key.clone()).ok_or_else(|| CmdError::Disabled("open the invitation first".into()))?;
        let (cal, sender) = self.message_invitation(&key).ok_or_else(|| CmdError::Disabled("this message has no invitation".into()))?;
        let inv = self.invite().ok_or_else(|| CmdError::Disabled("this message has no invitation".into()))?;
        let uid = self.invited_to()?;
        // The version taken in: newer invitations to the meeting stay in the Inbox (issue #31).
        let taken: Vec<CalEvent> = cal.events.clone();
        let reply = inv.method == "REPLY";
        let copy = if reply { self.recorded_copy(&key.account, &uid) } else { self.stored_parts(&uid) };
        let Some(account) = copy.map(|(a, _)| a.to_string()) else {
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
                "REPLY" => {
                    let why = self.invite_problem(&key.account, &cal, &sender).map_or("the event isn't in your calendar", InviteProblem::reason);
                    Err(CmdError::Disabled(why.into()))
                }
                _ => Err(CmdError::Disabled("answer the invitation instead".into())),
            };
        };
        if let Some(p) = self.invite_problem(&key.account, &cal, &sender) {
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
}

/// A meeting's parts in an account's calendars, its current copy's first: where two of the
/// calendars have it, the copy whose series has the highest `SEQUENCE` (the first of two as new).
/// That series, then its calendar's occurrences, then the rest, as they were. Whatever is said,
/// sent or judged of the meeting is of the first found, so of one copy (found in
/// GHSA-j6hp-9m89-5m2c's thirty-sixth review: each place chose its own).
fn current_first(mut parts: Vec<&StoredEvent>) -> Vec<&StoredEvent> {
    let series = parts.iter().copied().filter(|e| e.event.recurrence_id.is_none());
    let Some(current) = series.reduce(|a, b| if b.event.sequence > a.event.sequence { b } else { a }) else { return parts };
    parts.sort_by_key(|e| (!std::ptr::eq(*e, current), e.calendar != current.calendar));
    parts
}

/// What a meeting is now, of its `parts` with the current copy's first ([`current_first`]): each
/// part once, the newest. Beside the series, another calendar's occurrence only when it's as new
/// as that series: an older one is changed from what the meeting was.
fn current_parts<'a>(parts: &[&'a StoredEvent]) -> Vec<&'a StoredEvent> {
    let series = parts.first().copied().filter(|e| e.event.recurrence_id.is_none());
    let is_now = |e: &StoredEvent| series.is_none_or(|s| e.calendar == s.calendar || e.event.sequence >= s.event.sequence);
    let mut now: Vec<&StoredEvent> = Vec::new();
    let mut at = std::collections::HashMap::new();
    for e in parts.iter().copied().filter(|e| is_now(e)) {
        let i = *at.entry(e.event.recurrence_id).or_insert(now.len());
        match now.get_mut(i) {
            Some(kept) if e.event.sequence > kept.event.sequence => *kept = e,
            Some(_) => {}
            None => now.push(e),
        }
    }
    now
}

/// The occurrence `at` of a meeting as it is now ([`current_parts`]): its own part, else made
/// from the series. With the calendar it's in.
fn current_occurrence(parts: &[&StoredEvent], at: i64) -> Option<(String, CalEvent)> {
    let now = current_parts(parts);
    if let Some(own) = now.iter().find(|e| e.event.recurrence_id == Some(at)) {
        return Some((own.calendar.clone(), own.event.clone()));
    }
    let series = now.first().filter(|e| e.event.recurrence_id.is_none())?;
    Some((series.calendar.clone(), forward::occurrence_made(&series.event, at)?))
}

/// Whether `who` organizes the meeting, by every copy of its series there is (by its first
/// occurrence, when the calendar has some of those alone).
fn organized_by(parts: &[&StoredEvent], who: &str) -> bool {
    let by = |e: &&StoredEvent| e.event.organizer.as_ref().is_some_and(|o| same_address(&o.email, who));
    parts.first().is_some_and(by) && parts.iter().filter(|e| e.event.recurrence_id.is_none()).all(by)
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
