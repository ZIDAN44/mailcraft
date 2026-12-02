//! EWS: distribution groups (issues #320, #321), who's in one as `ExpandDL` gives them. A group
//! has no calendar of its own (Exchange says "No mailbox with such guid"): its people's are
//! opened instead, as Outlook does; and in a message's To, a group can be replaced by its people.

use mailcraft_model::pim::GroupMember;

use super::*;

/// The most people kept of one group's answer, and of a group with the groups inside it.
pub const GROUP_MAX: usize = 500;
/// The most groups inside a group followed (each asked of the server once).
const NESTED_MAX: usize = 50;
/// The longest address asked about.
const ADDRESS_MAX: usize = 320;
/// Most groups (and those that aren't) kept on a connection.
const GROUPS_KEPT: usize = 500;

/// What the server says of a group's people for an address that isn't a group's: no such group
/// (Exchange and grommunio), or no such mailbox.
const NOT_A_GROUP: [&str; 3] = ["ErrorNameResolutionNoResults", "ErrorNonExistentMailbox", "ErrorNameResolutionMultipleResults"];

/// Whether a member's type (`MailboxType`) is a group: the organisation's, or one of the user's
/// own contact groups.
fn is_group(kind: &str) -> bool {
    matches!(kind, "PublicDL" | "PrivateDL")
}

impl Client {
    /// The people in the group `address`, as the server lists them (a group inside it as one of
    /// them, marked so): `None` when there's no group by that address (a person's, or no one's).
    pub fn group_members(&self, address: &str) -> Result<Option<Vec<GroupMember>>> {
        let address = address.trim();
        if address.is_empty() || address.len() > ADDRESS_MAX || !address.contains('@') {
            return Ok(None);
        }
        let doc = self.call(&format!("<m:ExpandDL><m:Mailbox><t:EmailAddress>{}</t:EmailAddress></m:Mailbox></m:ExpandDL>", esc(address)))?;
        members_in(&doc)
    }

    /// Everyone in the group `address`, the groups inside it in their people's place (each group
    /// asked about once: one inside itself, or inside a group inside it, isn't gone round again),
    /// at most [`GROUP_MAX`] people: `None` when it isn't a group. Kept for the connection: a
    /// calendar that can't be read is asked about at each sync.
    pub(crate) fn group_people(&self, address: &str) -> Result<Option<Vec<GroupMember>>> {
        let key = address.trim().to_ascii_lowercase();
        if let Some(known) = self.groups.borrow().get(&key) {
            return Ok(known.clone());
        }
        let Some(first) = self.group_members(&key)? else {
            let mut kept = self.groups.borrow_mut();
            if kept.len() < GROUPS_KEPT {
                kept.insert(key, None);
            }
            return Ok(None);
        };
        let mut seen: Vec<String> = vec![key.clone()];
        let mut waiting: std::collections::VecDeque<GroupMember> = first.into();
        let mut people: Vec<GroupMember> = Vec::new();
        let mut asked = 0usize;
        while let Some(m) = waiting.pop_front() {
            if people.len() >= GROUP_MAX {
                break;
            }
            let email = m.email.to_ascii_lowercase();
            if seen.contains(&email) {
                continue;
            }
            seen.push(email.clone());
            if !m.group {
                people.push(m);
                continue;
            }
            // A group inside it: its people in its place (one the server can't expand is left
            // out, as it has no calendar either).
            if asked >= NESTED_MAX {
                continue;
            }
            asked += 1;
            match self.group_members(&email) {
                Ok(Some(inner)) => waiting.extend(inner),
                Ok(None) => {}
                Err(e) => log::info!("a group inside {key}: {e}"),
            }
        }
        let found = Some(people);
        let mut kept = self.groups.borrow_mut();
        if kept.len() < GROUPS_KEPT {
            kept.insert(key, found.clone());
        }
        Ok(found)
    }
}

/// The people an `ExpandDL` answer lists, each once, at most [`GROUP_MAX`]: `None` when it says
/// there's no group by that address.
pub fn members_in(doc: &El) -> Result<Option<Vec<GroupMember>>> {
    let Some(m) = messages(doc).first().copied() else { return Err(NetError::Protocol("an empty answer".into())) };
    if m.attr("ResponseClass") == Some("Error") {
        let code = m.text_of("ResponseCode").unwrap_or("");
        if NOT_A_GROUP.contains(&code) {
            return Ok(None);
        }
        check_message(m)?;
    }
    let mut found = Vec::new();
    if let Some(list) = m.find("DLExpansion") {
        found.extend(list.children("Mailbox"));
    }
    let mut out: Vec<GroupMember> = Vec::new();
    for b in found {
        let email = b.text_of("EmailAddress").map(str::trim).unwrap_or("");
        // An Exchange address (`/o=…`) or none: not someone mail can be written to from here.
        if !email.contains('@') || email.starts_with('/') || email.len() > ADDRESS_MAX || email.contains(char::is_control) {
            continue;
        }
        if out.iter().any(|x| x.email.eq_ignore_ascii_case(email)) {
            continue;
        }
        let name: String = b.text_of("Name").map(str::trim).unwrap_or("").chars().filter(|c| !c.is_control()).take(256).collect();
        let kind = b.text_of("MailboxType").unwrap_or("");
        out.push(GroupMember { name, email: email.to_string(), group: is_group(kind), person: matches!(kind, "" | "Mailbox" | "User" | "Unknown") });
        if out.len() >= GROUP_MAX {
            break;
        }
    }
    Ok(Some(out))
}
