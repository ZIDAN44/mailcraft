//! A meeting's guests as Exchange keeps them (issue #522): its lists of people invited, those who
//! needn't come, and rooms. They were never written: guests taken off a meeting here came back at
//! the next read, and a meeting made here lost its own. Nobody is mailed by the server for it:
//! MailCraft tells the guests itself.

use super::*;

/// The lists, in the order EWS wants them.
pub(super) const LISTS: [&str; 3] = ["RequiredAttendees", "OptionalAttendees", "Resources"];

/// The list a guest is in.
fn list_of(a: &Attendee) -> &'static str {
    match a {
        a if a.is_room() => "Resources",
        a if a.optional => "OptionalAttendees",
        _ => "RequiredAttendees",
    }
}

/// A guest as EWS takes one.
fn guest_xml(name: &str, email: &str) -> String {
    let name = if name.trim().is_empty() { String::new() } else { format!("<t:Name>{}</t:Name>", esc(name.trim())) };
    let email = if email.trim().is_empty() { String::new() } else { format!("<t:EmailAddress>{}</t:EmailAddress>", esc(email.trim())) };
    format!("<t:Attendee><t:Mailbox>{name}{email}</t:Mailbox></t:Attendee>")
}

/// Whether the meeting `e` is of the mailbox whose addresses `whose` are: its guests are that
/// mailbox's to say.
fn organized_by(e: &CalEvent, whose: &[&str]) -> bool {
    e.organizer.as_ref().is_some_and(|o| whose.iter().any(|w| !w.is_empty() && o.email.eq_ignore_ascii_case(w)))
}

/// The guests of `e`, to make the meeting with them; nothing for one with none, or that someone
/// else organizes.
pub(super) fn all(e: &CalEvent, whose: &[&str]) -> String {
    if !organized_by(e, whose) {
        return String::new();
    }
    let mut x = String::new();
    for list in LISTS {
        let guests: String =
            e.attendees.iter().filter(|a| list_of(a) == list && a.email.contains('@')).map(|a| guest_xml(&a.name, &a.email)).collect();
        if !guests.is_empty() {
            x.push_str(&format!("<t:{list}>{guests}</t:{list}>"));
        }
    }
    x
}

/// One the server lists, as it has them: their name, address and its kind (`RoutingType`: a
/// colleague gone from the organisation is named by Exchange's own `EX` address), and what kind
/// of mailbox it is. Written back as an address of the internet's, Exchange refused the change.
fn as_listed(x: &El) -> Option<String> {
    let m = x.find("Mailbox")?;
    let part = |name: &str| {
        let v = text(m, name);
        if v.trim().is_empty() { String::new() } else { format!("<t:{name}>{}</t:{name}>", esc(v.trim())) }
    };
    Some(format!(
        "<t:Attendee><t:Mailbox>{}{}{}{}</t:Mailbox></t:Attendee>",
        part("Name"),
        part("EmailAddress"),
        part("RoutingType"),
        part("MailboxType")
    ))
}

/// What to change of the guests of `theirs` (the server's copy) for them to be those of `e`, as
/// updates of it, with the fields' names: only lists with someone put in or taken out. Those who
/// stay stay as the server has them, as do those it names by no address (never shown here).
/// Nothing for a meeting someone else organizes.
///
/// Those put in here go in whatever the server did meanwhile. Those taken out here go only when
/// the server's copy is the one read (`as_read`): changed since (a guest's answer changes it),
/// one missing here may have been put in there, from Outlook, and stays. Whether any stayed so.
pub(super) fn changes(e: &CalEvent, theirs: &El, whose: &[&str], as_read: bool) -> (String, Vec<&'static str>, bool) {
    let (mut updates, mut names, mut stayed) = (String::new(), Vec::new(), false);
    if !organized_by(e, whose) {
        return (updates, names, stayed);
    }
    for list in LISTS {
        let here: Vec<&Attendee> = e.attendees.iter().filter(|a| list_of(a) == list && a.email.contains('@')).collect();
        let there: Vec<&El> = theirs.child(list).map(|l| l.children("Attendee").collect()).unwrap_or_default();
        let same = |email: &str, a: &Attendee| a.email.trim().eq_ignore_ascii_case(email.trim());
        // Those past the first read ([`appointment`]) aren't known here, so not taken out.
        let wanted = |(n, x): &(usize, &&El)| *n >= MAX_GUESTS || person(x).is_none_or(|p| here.iter().any(|a| same(&p.email, a)));
        let kept: Vec<&El> = there.iter().enumerate().filter(|g| !as_read || wanted(g)).map(|(_, x)| *x).collect();
        stayed |= !as_read && there.iter().enumerate().any(|g| !wanted(&g));
        let added: Vec<&&Attendee> = here.iter().filter(|a| !there.iter().any(|x| person(x).is_some_and(|p| same(&p.email, a)))).collect();
        if kept.len() == there.len() && added.is_empty() {
            continue;
        }
        names.push(list);
        let field = format!("<t:FieldURI FieldURI=\"calendar:{list}\"/>");
        if kept.is_empty() && added.is_empty() {
            updates.push_str(&format!("<t:DeleteItemField>{field}</t:DeleteItemField>"));
            continue;
        }
        // The whole list, if only to put someone in: grommunio takes EWS's way of adding to one
        // (`AppendToItemField`) without a word, and adds nobody.
        let guests: String = kept.iter().filter_map(|x| as_listed(x)).chain(added.iter().map(|a| guest_xml(&a.name, &a.email))).collect();
        updates.push_str(&format!("<t:SetItemField>{field}<t:CalendarItem><t:{list}>{guests}</t:{list}></t:CalendarItem></t:SetItemField>"));
    }
    (updates, names, stayed)
}
