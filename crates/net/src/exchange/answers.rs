//! The user's answer to a meeting in their own Exchange calendar, as both transports give it on
//! the server's copy (EWS's response objects, Graph's `accept`, `tentativelyAccept` and
//! `decline`): whose place in the meeting is the user's, and what giving it came to.

use mailcraft_model::ical::{Attendee, CalEvent};

/// What giving the user's answer on the server's copy did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Nothing to answer: no answer of the user's here, or the server's copy has it already.
    Nothing,
    /// Accepted or tentatively accepted there.
    Given,
    /// Declined there: the server takes a declined meeting, or occurrence, out of the calendar.
    Declined,
    /// The server's copy isn't a meeting the user is invited to (one put in the calendar from the
    /// invitation's mail is the user's own there): the answer is for MailCraft to mail.
    Unanswerable,
}

/// The user's (`me`, their addresses) own place among `e`'s guests, unless the meeting is theirs.
pub(crate) fn own_place<'a>(e: &'a CalEvent, me: &[&str]) -> Option<&'a Attendee> {
    let mine = |email: &str| me.iter().any(|m| !m.is_empty() && email.eq_ignore_ascii_case(m));
    if e.organizer.as_ref().is_some_and(|o| mine(&o.email)) {
        return None;
    }
    e.attendees.iter().find(|a| mine(&a.email))
}

/// Whether the user declined the meeting `e` here.
pub(crate) fn declined(e: &CalEvent, me: &[&str]) -> bool {
    own_place(e, me).is_some_and(|a| a.partstat == "DECLINED")
}
