//! The user's answer to a meeting in their own Exchange calendar, given as Exchange's own: a
//! response object (`AcceptItem`, `TentativelyAcceptItem`, `DeclineItem`) on the server's copy
//! (a series', or one occurrence's), sent and a copy saved, as Outlook answers. The server then
//! mails the organizer and keeps the answer on its copy, where Outlook on the web, phones and the
//! organizer's tracking see it. Mailed by MailCraft alone, that copy stayed unanswered, and the
//! next sync could take the answer here back.

use super::*;

/// What [`answer`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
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
fn own_place<'a>(e: &'a CalEvent, me: &[&str]) -> Option<&'a mailcraft_model::ical::Attendee> {
    let mine = |email: &str| me.iter().any(|m| !m.is_empty() && email.eq_ignore_ascii_case(m));
    if e.organizer.as_ref().is_some_and(|o| mine(&o.email)) {
        return None;
    }
    e.attendees.iter().find(|a| mine(&a.email))
}

/// Whether the user declined the meeting `e` here.
pub(super) fn declined(e: &CalEvent, me: &[&str]) -> bool {
    own_place(e, me).is_some_and(|a| a.partstat == "DECLINED")
}

/// Give the answer the user (`me`, their addresses) has in `e` on the server's copy `theirs`, when
/// that copy has another (`MyResponseType`). The user's own meeting has none to give.
pub(super) fn answer(c: &Client, e: &CalEvent, theirs: &El, me: &[&str]) -> Result<Answer> {
    let Some(own) = own_place(e, me) else { return Ok(Answer::Nothing) };
    let (object, said) = match own.partstat.as_str() {
        "ACCEPTED" => ("AcceptItem", "Accept"),
        "TENTATIVE" => ("TentativelyAcceptItem", "Tentative"),
        "DECLINED" => ("DeclineItem", "Decline"),
        _ => return Ok(Answer::Nothing),
    };
    match theirs.text_of("MyResponseType").map(str::trim) {
        Some(now) if now == said => return Ok(Answer::Nothing),
        Some("Organizer") | None => return Ok(Answer::Unanswerable),
        Some(_) => {}
    }
    let (id, key) = id_and_key(theirs.child("ItemId"));
    if id.is_empty() {
        return Ok(Answer::Unanswerable);
    }
    c.call_one(&format!(
        "<m:CreateItem MessageDisposition=\"SendAndSaveCopy\"><m:Items><t:{object}>\
         <t:ReferenceItemId Id=\"{}\" ChangeKey=\"{}\"/></t:{object}></m:Items></m:CreateItem>",
        esc(&id),
        esc(&key)
    ))?;
    Ok(if object == "DeclineItem" { Answer::Declined } else { Answer::Given })
}
