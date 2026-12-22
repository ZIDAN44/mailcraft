//! Who sends a meeting's invitations and answers when its calendar's server could send them
//! itself (CalDAV scheduling, RFC 6638): MailCraft does, so each guest gets one invitation and the
//! organizer one answer, wherever they are, whatever the server's settings (Mailcow's SOGo mails
//! them, a stock SOGo mails nobody outside, Stalwart mails everyone).
//!
//! On a server that schedules, MailCraft's copy of the user's own meeting says
//! `SCHEDULE-AGENT=CLIENT` on the organizer (SOGo reads that one) and on every guest (Stalwart,
//! Nextcloud and Cyrus read those): the server then mails nobody, though SOGo still puts the
//! meeting in the calendars of its own users. A meeting changed in SOGo's web pages loses the
//! organizer's `SCHEDULE-AGENT`, and SOGo mails that change itself.
//!
//! A guest's copy MailCraft puts in the calendar itself, of a meeting the server never had (an
//! invitation from elsewhere), carries a mark of its own ([`GUEST_COPY`]), which the user's other
//! computers know it by. Not answered yet, it says no `SCHEDULE-AGENT`, so an answer given in
//! another program there is the server's to send (issue #537); answered here, it says
//! `SCHEDULE-AGENT=CLIENT`: the server sends no answer for it, MailCraft does. SOGo mails the
//! organizer for an answer changed in a copy it has, or for one deleted, whatever the copy and
//! the request say, so there the copy is first stored without its organizer and guests
//! (`net`'s `dav/syncing/pushing.rs`): changed from that, it mails nothing.
//!
//! A meeting the server put in the calendar itself (a colleague's on the same server) is answered
//! there, and the server takes the answer to the organizer: by mail, or in the organizer's
//! calendar.

use super::*;

/// Whether the guests of a meeting would hear nothing new going from `a` to `b` (issue #102): what
/// changed, if anything, is the user's own, as Outlook keeps it: its reminder, its categories,
/// how it shows the user's time, and the version stamps. A meeting saved so is saved without
/// telling them, and keeps its version (`SEQUENCE`, RFC 5546 §2.1.4).
pub fn same_for_guests(a: &CalEvent, b: &CalEvent) -> bool {
    let theirs = |e: &CalEvent| {
        let mut e = e.clone();
        set_reminder(&mut e, None);
        drop_show_as(&mut e);
        e.categories.clear();
        (e.sequence, e.dtstamp) = (0, 0);
        e
    };
    theirs(a) == theirs(b)
}

/// Whether going from `old` to `new` moves the meeting: its start, its end, all day or not, or how
/// it repeats. Its guests answered for another time, so they're asked again (issue #470), as
/// Outlook asks them; RFC 5546 §2.1.4 has the organizer set their answers back so for such a
/// change. Its title, notes or place changed alone keep their answers.
pub fn moved_for_guests(old: &CalEvent, new: &CalEvent) -> bool {
    old.start != new.start || old.end != new.end || old.all_day != new.all_day || old.rrule != new.rrule || old.rdates != new.rdates
}

/// Each guest of `e` asked to answer again (`PARTSTAT=NEEDS-ACTION`, `RSVP=TRUE`), the meeting
/// having moved ([`moved_for_guests`]): all but the organizer's own place (`own` says which
/// addresses are) and those who handed theirs on, whose delegate is asked instead.
pub fn ask_guests_again(e: &mut CalEvent, own: impl Fn(&str) -> bool) {
    for a in e.attendees.iter_mut().filter(|a| !own(&a.email) && !a.partstat.eq_ignore_ascii_case("DELEGATED")) {
        a.partstat = "NEEDS-ACTION".into();
        a.rsvp = true;
    }
}

/// The line that marks a guest's own copy of a meeting, put in the calendar by MailCraft from
/// the invitation's mail (the server never had the meeting, so answers to it go by mail).
pub const GUEST_COPY: &str = "X-MAILCRAFT-GUEST-COPY";

/// `SCHEDULE-AGENT=CLIENT` (any case, quoted or not).
pub(super) fn schedule_agent_client(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().trim_matches('"').eq_ignore_ascii_case("CLIENT"))
}

/// A `SCHEDULE-STATUS` saying the server delivered the message, or will (1.x pending, 2.x
/// delivered; RFC 6638 §3.2.9). Several codes may be listed.
pub(super) fn server_delivered(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim_matches('"').split(',').any(|c| matches!(c.trim().as_bytes().first(), Some(b'1' | b'2'))))
}

/// Whether a raw line is the mark of a guest's own copy.
pub(super) fn is_guest_copy_line(raw: &str) -> bool {
    let name = raw.split([':', ';']).next().unwrap_or("");
    name.trim().eq_ignore_ascii_case(GUEST_COPY)
}

/// Whether this is a guest's own copy of a meeting that MailCraft put in the calendar.
pub fn is_guest_copy(e: &CalEvent) -> bool {
    e.extra.iter().any(|l| is_guest_copy_line(l))
}

/// Mark a guest's own copy of a meeting (once).
pub fn mark_guest_copy(e: &mut CalEvent) {
    if !is_guest_copy(e) {
        e.extra.push(format!("{GUEST_COPY}:TRUE"));
    }
}
