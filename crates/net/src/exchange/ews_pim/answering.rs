//! The user's answer to a meeting in their own Exchange calendar, given as Exchange's own: a
//! response object (`AcceptItem`, `TentativelyAcceptItem`, `DeclineItem`) on the server's copy
//! (a series', or one occurrence's), sent and a copy saved, as Outlook answers. The server then
//! mails the organizer and keeps the answer on its copy, where Outlook on the web, phones and the
//! organizer's tracking see it. Mailed by MailCraft alone, that copy stayed unanswered, and the
//! next sync could take the answer here back.

use super::*;
use crate::exchange::answers::own_place;
pub(super) use crate::exchange::answers::{Answer, declined};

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
