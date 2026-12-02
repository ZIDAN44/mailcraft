//! The user's answer to a meeting in their own calendar on Exchange Online, given as Outlook
//! gives it there: Graph's `accept`, `tentativelyAccept` or `decline` on the server's copy (the
//! series', or one occurrence's instance). The server then mails the organizer and keeps the
//! answer on its copy, where Outlook on the web, phones and the organizer's tracking see it, and
//! takes a declined one out of the calendar. Mailed by MailCraft alone, that copy stayed
//! unanswered, and the next sync took the answer here back.

use crate::exchange::answers::own_place;
pub(super) use crate::exchange::answers::{Answer, declined};

use super::*;

/// Give the answer the user (`me`, their addresses) has in `e` on Graph's copy `id` in
/// `calendar`, when that copy has another (its `responseStatus`). The user's own meeting has none
/// to give; a copy that is the user's own there (organized by them, as one put in the calendar
/// from the invitation's mail is) can't take one.
pub(super) fn answer(c: &Client, calendar: &str, id: &str, e: &CalEvent, me: &[&str]) -> Result<Answer> {
    let Some(own) = own_place(e, me) else { return Ok(Answer::Nothing) };
    let (action, said) = match own.partstat.as_str() {
        "ACCEPTED" => ("accept", "accepted"),
        "TENTATIVE" => ("tentativelyAccept", "tentativelyAccepted"),
        "DECLINED" => ("decline", "declined"),
        _ => return Ok(Answer::Nothing),
    };
    let path = format!("{}/events/{}", owner_path(calendar), seg(id));
    let theirs = c.get(&format!("{path}?$select=responseStatus,isOrganizer,responseRequested"))?;
    let now = theirs.get("responseStatus").map(|r| s(r, "response")).unwrap_or_default();
    if theirs.get("isOrganizer").and_then(Value::as_bool) == Some(true) || now == "organizer" {
        return Ok(Answer::Unanswerable);
    }
    if now == said {
        return Ok(Answer::Nothing);
    }
    // An organizer who asked for no answers gets none, as Outlook sends none: it's kept there.
    let send = theirs.get("responseRequested").and_then(Value::as_bool) != Some(false);
    c.post(&format!("{path}/{action}"), &json!({ "sendResponse": send }))?;
    Ok(if action == "decline" { Answer::Declined } else { Answer::Given })
}

/// The user's own answer in `event`, made from Graph's `v`: its `responseStatus` (an attendee's
/// copy may say nothing of the user's own place among its guests).
pub(super) fn own_answer(event: &mut CalEvent, v: &Value, me: &[&str]) {
    let partstat = match v.get("responseStatus").map(|r| s(r, "response")).as_deref() {
        Some("accepted" | "organizer") => "ACCEPTED",
        Some("tentativelyAccepted") => "TENTATIVE",
        Some("declined") => "DECLINED",
        _ => return,
    };
    for a in event.attendees.iter_mut().filter(|a| me.iter().any(|m| !m.is_empty() && a.email.eq_ignore_ascii_case(m))) {
        a.partstat = partstat.to_string();
    }
}
