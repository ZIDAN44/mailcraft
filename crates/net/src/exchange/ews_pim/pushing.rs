//! Sending what changed here: deletions, appointments made or changed, contacts and notes
//! (those two made again whole). What the server refuses is said with the sync's errors.

use super::answering::{self, Answer};
use super::*;

/// Delete an item (to Deleted Items). Which of a task's occurrences go is said for every item:
/// Exchange deletes no task without it ("AffectedTaskOccurrences attribute is required for Task
/// items", issue #230), and the others take it.
fn delete(c: &Client, id: &str) -> Result<()> {
    c.call_one(&deletion(&format!("<t:ItemId Id=\"{}\"/>", esc(id)))).map(drop)
}

/// A `DeleteItem` of `target` (an `ItemId`, or an `OccurrenceItemId`), as [`delete`] asks it.
fn deletion(target: &str) -> String {
    format!(
        "<m:DeleteItem DeleteType=\"MoveToDeletedItems\" SendMeetingCancellations=\"SendToNone\" AffectedTaskOccurrences=\"AllOccurrences\"><m:ItemIds>{target}</m:ItemIds></m:DeleteItem>"
    )
}

/// What was deleted here, deleted there (in someone else's calendar when it was in theirs): one
/// the server hasn't any more is deleted too. One whose id the server can't read as an id (a
/// damaged one, or one kept from another kind of account) is said once and not asked again: it
/// was refused, and said, at every sync. Any other refusal (rights, the server busy) is asked
/// again, as it may be taken later.
pub(super) fn push_deletions(c: &Client, pim: &Pim, out: &mut DavSync) {
    for t in &pim.deleted {
        match in_calendar(c, &t.calendar, || delete(c, t.href.trim_start_matches("contact:").trim_start_matches("note:").trim_start_matches("task:")))
        {
            Ok(()) => out.deleted.push(t.href.clone()),
            Err(e) if crate::ews::gone(&e) => out.deleted.push(t.href.clone()),
            Err(e) => {
                if crate::ews::no_such_id(&e) {
                    out.deleted.push(t.href.clone());
                }
                log::warn!("a deletion not sent: {e}");
                out.errors.push(e.to_string());
            }
        }
    }
}

/// The events made or changed here: made in their calendar, or changed field by field (no
/// meeting mail sent). The user's answer to a meeting in their own calendar is given there, as
/// the server's own ([`answering`]); one it can't give is said, for MailCraft to mail.
pub(super) fn push_events(c: &Client, pim: &Pim, out: &mut DavSync) {
    let me = c.own_addresses();
    for e in pim.events.iter().filter(|e| e.dirty) {
        let mine = (e.calendar == CALENDAR).then_some(me.as_slice());
        let fields = event_fields(&e.event);
        let owner = mailcraft_model::pim::shared_calendar_owner(&e.calendar);
        // Whose meetings are the calendar's own to invite to: the account's, or its owner's.
        let whose = owner.map_or_else(|| me.clone(), |o| vec![o]);
        // A changed occurrence made here (issue #241): made from the series' own occurrence on
        // the server (by the series' item and its number), not a new appointment beside it. Its
        // series not on the server yet: it goes once the series is there.
        let occurrence = match e.event.recurrence_id.filter(|_| e.href.is_empty()) {
            Some(at) => match occurrence_of_series(pim, e, at) {
                Some(id) => Some(id),
                None => continue,
            },
            None => None,
        };
        let mut guests_kept = false;
        let r = in_calendar(c, &e.calendar, || {
            if let Some(occurrence) = &occurrence {
                update(c, occurrence, e, &fields, mine, &whose).map(|r| {
                    guests_kept = r.guests_kept;
                    (r.id, r.key, r.answer)
                })
            } else if e.href.is_empty() {
                create(c, &calendar_folder(owner), &e.event, &fields, &whose).map(|(id, key)| (id, key, Answer::Nothing))
            } else {
                update(c, &format!("<t:ItemId Id=\"{}\"/>", esc(&e.href)), e, &fields, mine, &whose)
                    .and_then(|r| {
                        guests_kept = r.guests_kept;
                        // Declined, it's gone from the calendar there: nothing left to take out.
                        if r.answer != Answer::Declined {
                            take_out_occurrences(c, &e.href, &e.event, r.taken_out.as_deref())?;
                        }
                        Ok((r.id, r.key, r.answer))
                    })
                    .map(|(id, key, answer)| (if id.is_empty() { e.href.clone() } else { id }, key, answer))
            }
        });
        // A part of a meeting declined whole here, gone with it on the server: done, not refused
        // at every sync.
        let r = match r {
            Err(x) if crate::ews::gone(&x) && mine.is_some_and(|me| answering::declined(&e.event, me)) => {
                Ok((e.href.clone(), e.etag.clone(), Answer::Declined))
            }
            r => r,
        };
        match r {
            // Someone else's event stays in their calendar.
            Ok((href, etag, answer)) => {
                if guests_kept {
                    out.errors.push(format!("{}: its guests were changed on the server meanwhile; the server's are kept", e.event.summary));
                }
                if answer == Answer::Unanswerable {
                    out.mail_answers.push((e.event.uid.clone(), e.event.recurrence_id));
                }
                out.pushed_events.push(StoredEvent {
                    calendar: if owner.is_some() { e.calendar.clone() } else { CALENDAR.into() },
                    href,
                    etag,
                    event: e.event.clone(),
                    dirty: false,
                });
            }
            // A field the server won't let be set on this item: sent again, it's refused again,
            // at every sync (issue #312). The server's copy, read again in this sync, is kept,
            // and that's said once.
            Err(x) if crate::ews::property_refused(&x) => {
                out.refused.push(e.event.uid.clone());
                out.errors.push(format!("{}: {x}; the server's copy is kept", e.event.summary));
            }
            Err(x) => out.errors.push(format!("{}: {x}", e.event.summary)),
        }
    }
}

/// Make the appointment `e` in `folder`: its id and change key. A meeting the calendar's own
/// (`whose`) goes with its guests (issue #522: they were left out, and gone here at the next read),
/// nobody mailed by the server, and under the uid its invitation was mailed with, which its
/// guests' answers and MailCraft's updates name. A server that won't have a uid given gives its
/// own, as ever.
fn create(c: &Client, folder: &str, e: &CalEvent, fields: &[(&'static str, String)], whose: &[&str]) -> Result<(String, String)> {
    let guests = guests::all(e, whose);
    let make = |uid: &str| {
        let mut body = String::new();
        for (name, x) in fields {
            // In the schema's order: the uid before the times, the guests after the place.
            if *name == "Start" {
                body.push_str(uid);
            }
            body.push_str(x);
            if *name == "Location" {
                body.push_str(&guests);
            }
        }
        c.call_one(&format!(
            "<m:CreateItem SendMeetingInvitations=\"SendToNone\"><m:SavedItemFolderId>{folder}</m:SavedItemFolderId>\
             <m:Items><t:CalendarItem>{body}</t:CalendarItem></m:Items></m:CreateItem>"
        ))
        .map(|m| id_and_key(m.find("ItemId")))
    };
    if guests.is_empty() || e.uid.trim().is_empty() {
        return make("");
    }
    match make(&format!("<t:UID>{}</t:UID>", esc(&e.uid))) {
        Err(x) if crate::ews::property_refused(&x) => make(""),
        made => made,
    }
}

/// Change the appointment `target` (its `ItemId`, or an `OccurrenceItemId`) to `e`: only the
/// fields its copy on the server doesn't have as they are here, as Outlook writes only what was
/// changed. Every field went, those not changed too: an answer or a reminder set here rewrote the
/// series' rule and times, which Exchange won't let be set on some items (issue #312), and a rule
/// set again makes the series anew, without its changed occurrences (grommunio). The
/// server's copy can't be read: every field, as before. Nothing to change: nothing sent. In the
/// user's own calendar (`me`, their addresses), their answer goes first ([`answering`]). The
/// guests of a meeting of the calendar's own (`whose`) go as they are here ([`guests`]).
fn update(c: &Client, target: &str, stored: &StoredEvent, fields: &[(&'static str, String)], me: Option<&[&str]>, whose: &[&str]) -> Result<Updated> {
    let e = &stored.event;
    let theirs = server_copy(c, target);
    let answer = match (me, theirs.as_ref()) {
        (Some(me), Some(t)) => answering::answer(c, e, t, me)?,
        _ => Answer::Nothing,
    };
    // Declined there, it's out of the calendar: nothing left to change.
    if answer == Answer::Declined {
        let (id, key) = id_and_key(theirs.as_ref().and_then(|t| t.child("ItemId")));
        return Ok(Updated { id, key, taken_out: None, answer, guests_kept: false });
    }
    let before = theirs.as_ref().and_then(|t| appointment(t, None));
    let (mut updates, mut names) = event_updates(e, fields, before.as_ref());
    let guests_kept = match theirs.as_ref() {
        Some(t) => {
            // Changed there since it was read here (a guest's answer, or Outlook): a guest put in
            // there isn't taken out for being missing here, and that's said.
            let (_, key) = id_and_key(t.child("ItemId"));
            let as_read = stored.etag.is_empty() || key == stored.etag;
            let (guests, lists, stayed) = guests::changes(e, t, whose, as_read);
            updates.push_str(&guests);
            names.extend(lists);
            stayed
        }
        // Its guests can't be compared: the server's stay as they are, which is said.
        None => !guests::all(e, whose).is_empty(),
    };
    // A rule set again makes the series anew, none of its occurrences taken out.
    let taken_out = before.map(|b| b.exdates).filter(|_| !names.contains(&"Recurrence"));
    if names.is_empty() {
        let (id, key) = id_and_key(theirs.as_ref().and_then(|t| t.child("ItemId")));
        return Ok(Updated { id, key, taken_out, answer, guests_kept });
    }
    c.call_one(&format!(
        "<m:UpdateItem ConflictResolution=\"AlwaysOverwrite\" SendMeetingInvitationsOrCancellations=\"SendToNone\"><m:ItemChanges>\
         <t:ItemChange>{target}<t:Updates>{updates}</t:Updates></t:ItemChange></m:ItemChanges></m:UpdateItem>"
    ))
    .map(|m| {
        let (id, key) = id_and_key(m.find("ItemId"));
        Updated { id, key, taken_out, answer, guests_kept }
    })
    .inspect_err(|x| {
        // What kind of item, and what was sent: the notice says the appointment's title alone.
        let kind = theirs.as_ref().and_then(|t| t.text_of("CalendarItemType")).map_or("unknown", str::trim);
        log::warn!("an appointment's change not sent (a {kind} item; sent {}): {x}", names.join(", "));
    })
}

/// An appointment changed ([`update`]): its id and change key, the occurrences its server copy
/// has taken out after the change (`None`: not known), and what was done with the user's answer.
struct Updated {
    id: String,
    key: String,
    taken_out: Option<Vec<i64>>,
    answer: Answer,
    /// Whether the server's guests stayed, its copy changed there since it was read.
    guests_kept: bool,
}

/// The occurrences taken out of the series `e` here (its `EXDATE`s, a deleted or declined one)
/// that the server's copy still has (`theirs`: those it has taken out; `None`, not known), deleted
/// there as Outlook deletes one occurrence: by the series' item `master` and the occurrence's
/// number (`OccurrenceItemId`). Kept here alone, the next sync brought them back. One the server
/// has taken out already, or that its series doesn't have, has nothing left to do.
fn take_out_occurrences(c: &Client, master: &str, e: &CalEvent, theirs: Option<&[i64]>) -> Result<()> {
    if e.recurrence_id.is_some() || e.rrule.is_none() {
        return Ok(());
    }
    for &at in e.exdates.iter().filter(|at| !theirs.is_some_and(|t| t.contains(at))) {
        let Some(n) = mailcraft_model::ical::occurrence_number(e, at) else { continue };
        let target = format!("<t:OccurrenceItemId RecurringMasterId=\"{}\" InstanceIndex=\"{n}\"/>", esc(master));
        let Some(m) = crate::ews::into_messages(c.call(&deletion(&target))?).into_iter().next() else { continue };
        let done = ["ErrorCalendarOccurrenceIsDeletedFromRecurrence", "ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange"];
        if m.text_of("ResponseCode").is_some_and(|code| done.contains(&code.trim())) {
            continue;
        }
        crate::ews::check_message(&m)?;
    }
    Ok(())
}

/// The appointment `target` as the server has it now (its fields as a sync reads them); `None`
/// when it won't give it.
fn server_copy(c: &Client, target: &str) -> Option<El> {
    let m = c
        .call_one(&format!(
            "<m:GetItem><m:ItemShape><t:BaseShape>AllProperties</t:BaseShape><t:BodyType>Text</t:BodyType>\
             <t:AdditionalProperties>{}</t:AdditionalProperties></m:ItemShape><m:ItemIds>{target}</m:ItemIds></m:GetItem>",
            reading::RECURRENCE
        ))
        .inspect_err(|x| log::info!("an appointment's copy on the server not read before changing it: {x}"))
        .ok()?;
    m.kids.into_iter().find(|k| k.name == "Items")?.kids.into_iter().find(|k| k.name == "CalendarItem")
}

/// The occurrence `at` of the series `e` belongs to, as Exchange names it: the series' item and
/// the occurrence's number in it (`OccurrenceItemId`). `None` while the series has no item there.
fn occurrence_of_series(pim: &Pim, e: &StoredEvent, at: i64) -> Option<String> {
    let master = pim.events.iter().find(|m| m.event.uid == e.event.uid && m.calendar == e.calendar && m.event.recurrence_id.is_none())?;
    if master.href.is_empty() {
        return None;
    }
    let n = mailcraft_model::ical::occurrence_number(&master.event, at)?;
    Some(format!("<t:OccurrenceItemId RecurringMasterId=\"{}\" InstanceIndex=\"{n}\"/>", esc(&master.href)))
}

/// An appointment's changes, field by field, and the fields' names: those `theirs` (the server's
/// copy, when it was read) hasn't as `fields` has them, else all. One that stopped repeating has
/// its rule deleted; a changed occurrence of a series (issue #204) has none of its own to
/// delete, and isn't asked to: the server could refuse the change for it.
pub(super) fn event_updates(e: &CalEvent, fields: &[(&'static str, String)], theirs: Option<&CalEvent>) -> (String, Vec<&'static str>) {
    let now = theirs.map(event_fields);
    let changed = |name: &str, x: &String| !now.as_ref().is_some_and(|now| now.iter().any(|(n, y)| *n == name && y == x));
    // The zone goes with the times or the rule it's of, never alone (issue #312): it says how
    // they're counted, and with neither changed it changes nothing. Exchange refused it
    // alone on a meeting someone else organised ("Set action is invalid for property",
    // `calendar:StartTimeZone`), when its name there wasn't the one MailCraft gives that zone, or
    // the server's copy named none, and the change made here was lost.
    let timed = fields.iter().any(|(n, x)| matches!(*n, "Start" | "End" | "Recurrence") && changed(n, x));
    let mut names = Vec::new();
    let mut updates = String::new();
    for (name, x) in fields {
        if !changed(name, x) || (!timed && matches!(*name, "StartTimeZone" | "EndTimeZone")) {
            continue;
        }
        let uri = if matches!(*name, "Subject" | "Sensitivity" | "Body" | "Categories" | "ReminderIsSet" | "ReminderMinutesBeforeStart") {
            format!("item:{name}")
        } else {
            format!("calendar:{name}")
        };
        updates.push_str(&format!("<t:SetItemField><t:FieldURI FieldURI=\"{uri}\"/><t:CalendarItem>{x}</t:CalendarItem></t:SetItemField>"));
        names.push(*name);
    }
    if e.rrule.is_none() && e.recurrence_id.is_none() && theirs.is_none_or(|t| t.rrule.is_some()) {
        updates.push_str("<t:DeleteItemField><t:FieldURI FieldURI=\"calendar:Recurrence\"/></t:DeleteItemField>");
        names.push("Recurrence");
    }
    (updates, names)
}

/// The contacts made or changed here, made again: a contact's addresses and numbers are
/// simplest replaced whole. The new one is made, with its picture, before the old one goes, so a
/// picture is never only in a contact deleted: one that couldn't be made whole, or whose old one
/// the server refused to delete, is taken away again, the old one stays and the card is sent
/// again at the next sync.
pub(super) fn push_cards(c: &Client, pim: &Pim, out: &mut DavSync) {
    for k in pim.cards.iter().filter(|k| k.dirty) {
        let old = k.href.strip_prefix("contact:");
        let picture = super::photo::card_picture(&k.card);
        // A picture on the server the card hasn't (too big to be read here, or not known of yet)
        // is put back as it was: made again, the contact would lose it. One removed here isn't.
        // Not read, the contact isn't changed.
        let kept = match old {
            Some(old) if picture.is_none() && !k.card.extra.iter().any(|l| l == mailcraft_model::pim::PICTURE_REMOVED) => {
                match super::photo::server_picture(c, old) {
                    Ok(kept) => kept,
                    Err(e) => {
                        out.errors.push(format!("{}: its picture: {e}", k.card.display()));
                        continue;
                    }
                }
            }
            _ => None,
        };
        let r = c.call_one(&format!(
            "<m:CreateItem><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"contacts\"/></m:SavedItemFolderId><m:Items>{}</m:Items></m:CreateItem>",
            contact_xml(&k.card)
        ));
        let (id, mut etag) = match r {
            Ok(m) => id_and_key(m.find("ItemId")),
            Err(x) => {
                out.errors.push(format!("{}: {x}", k.card.display()));
                continue;
            }
        };
        let made = |etag: String| StoredCard { book: CONTACTS.into(), href: format!("contact:{id}"), etag, card: k.card.clone(), dirty: false };
        // Its picture goes up with it, as Outlook attaches it: made again, it would have none.
        let attached = match (&picture, &kept) {
            (Some((kind, data)), _) => Some(super::photo::attach_picture(c, (&id, &etag), kind, data)),
            (None, Some(kept)) => Some(super::photo::attach_kept(c, (&id, &etag), kept)),
            (None, None) => None,
        };
        match attached {
            Some(Ok(key)) => etag = key,
            Some(Err(e)) => {
                // The old one, untouched, keeps its picture.
                let why = format!("{}: its picture: {e}", k.card.display());
                take_back(c, &id, made(etag), None, why, out);
                continue;
            }
            None => {}
        }
        match old.map(|old| delete(c, old)) {
            None | Some(Ok(())) => {}
            Some(Err(e)) if crate::ews::gone(&e) => {}
            // Refused: the old one is there as it was.
            Some(Err(e @ (NetError::No(_) | NetError::Bad(_) | NetError::Auth(_)))) => {
                take_back(c, &id, made(etag), None, format!("{}: {e}", k.card.display()), out);
                continue;
            }
            // Gone or not, nobody knows (the answer was cut off, say): asked. Still there, the new
            // one is taken back, as when refused; unknown still, the new one, whole, stays, and
            // the old one, that may be there beside it, is deleted at the next sync.
            Some(Err(e)) => match old.map(|old| still_there(c, old)) {
                Some(Ok(true)) => {
                    take_back(c, &id, made(etag), old, format!("{}: {e}", k.card.display()), out);
                    continue;
                }
                Some(Ok(false)) | None => {}
                Some(Err(_)) => {
                    log::info!("a contact's copy before a change may still be there: {e}");
                    out.left_behind.extend(old.map(|old| format!("contact:{old}")));
                }
            },
        }
        out.pushed_cards.push(made(etag));
    }
}

/// Whether item `id` is still on the server: `false` once it's gone (deleted).
fn still_there(c: &Client, id: &str) -> Result<bool> {
    let asked = c.call_one(&format!(
        "<m:GetItem><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape></m:ItemShape><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:GetItem>",
        esc(id)
    ));
    match asked {
        Ok(_) => Ok(true),
        Err(e) if crate::ews::gone(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// A contact made again (`made`, contact `id`) that couldn't take the old one's place, taken away
/// again, and `why` said: the old one stays, and the card is sent again at the next sync. One
/// that's still there once it couldn't be taken away stays as the card's, so no other is made at
/// the next sync: two are on the server then, the old one beside it. That's said too, unless the
/// new one is whole and the old one (`old`) can go at the next sync. Whether it's there unknown,
/// it's deleted at the next sync, where the card, as it is still, is made once more.
fn take_back(c: &Client, id: &str, made: StoredCard, old: Option<&str>, why: String, out: &mut DavSync) {
    out.errors.push(why);
    // Gone for good: it was only just made, and would fill Deleted Items each time it's tried.
    let gone = c.call_one(&format!(
        "<m:DeleteItem DeleteType=\"HardDelete\" SendMeetingCancellations=\"SendToNone\" AffectedTaskOccurrences=\"AllOccurrences\">\
         <m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>",
        esc(id)
    ));
    let Err(e) = gone else { return };
    if crate::ews::gone(&e) {
        return;
    }
    match still_there(c, id) {
        Ok(false) => {}
        Ok(true) => {
            match old {
                Some(old) => out.left_behind.push(format!("contact:{old}")),
                None => out.errors.push(format!("{}: a copy is there twice: {e}", made.card.display())),
            }
            out.pushed_cards.push(made);
        }
        Err(_) => {
            log::info!("a contact's new copy may still be there: {e}");
            out.left_behind.push(format!("contact:{id}"));
        }
    }
}

/// The notes made or changed here, made again in the Notes folder, as contacts are. One changed
/// there too stays beside it.
pub(super) fn push_notes(c: &Client, pim: &Pim, out: &mut DavSync) {
    // Asked for only when there's one to compare.
    let there = if pim.notes.iter().any(|n| n.dirty && !n.href.is_empty()) { super::reading::notes_there(c).unwrap_or_default() } else { Vec::new() };
    for n in pim.notes.iter().filter(|n| n.dirty) {
        let changed = there.iter().any(|t| t.href == n.href && crate::exchange::note_changed_there(n, t));
        if !changed
            && let Some(old) = n.href.strip_prefix("note:")
            && let Err(e) = delete(c, old)
            && !crate::ews::gone(&e)
        {
            out.errors.push(format!("{}: {e}", n.note.title()));
            continue;
        }
        let r = c.call_one(&format!(
            "<m:CreateItem><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"notes\"/></m:SavedItemFolderId><m:Items>{}</m:Items></m:CreateItem>",
            note_xml(&n.note)
        ));
        match r {
            Ok(m) => {
                let (id, etag) = id_and_key(m.find("ItemId"));
                out.pushed_notes.push(StoredNote { href: format!("note:{id}"), etag, note: n.note.clone(), dirty: false });
            }
            Err(x) => out.errors.push(format!("{}: {x}", n.note.title())),
        }
    }
}
