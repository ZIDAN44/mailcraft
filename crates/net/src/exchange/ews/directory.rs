//! The organisation's directory (Outlook's Global Address List): asked each time, never kept
//! here, so people added on the server are found as soon as it knows them (issue #9).

use super::*;

/// Most people one search returns (Exchange itself stops at 100).
pub const DIRECTORY_MAX: usize = 100;
/// Longest search sent.
const MAX_QUERY: usize = 256;

impl Client {
    /// Everyone in the directory matching `query` (a name's or an address's start, as Exchange's
    /// ambiguous name resolution matches): (name, address). None found is an empty list, not an
    /// error.
    pub fn search_directory(&self, query: &str) -> Result<Vec<(String, String)>> {
        Ok(self.search_directory_full(query)?.into_iter().map(|p| (p.name, p.email)).collect())
    }

    /// [`Client::search_directory`] with each one's job title and department, as the full
    /// contact data asked for gives them (issue #213).
    pub fn search_directory_full(&self, query: &str) -> Result<Vec<mailcraft_model::DirectoryPerson>> {
        let q: String = query.trim().chars().filter(|c| !c.is_control()).take(MAX_QUERY).collect();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let doc = self.call(&format!(
            "<m:ResolveNames ReturnFullContactData=\"true\" SearchScope=\"ActiveDirectory\"><m:UnresolvedEntry>{}</m:UnresolvedEntry></m:ResolveNames>",
            esc(&q)
        ))?;
        let Some(m) = messages(&doc).first().copied() else { return Err(NetError::Protocol("an empty answer".into())) };
        // Several found is a warning with the list; none, an error that only says so.
        if m.attr("ResponseClass") == Some("Error") {
            return match m.text_of("ResponseCode") {
                Some("ErrorNameResolutionNoResults") => Ok(Vec::new()),
                _ => check_message(m).map(|()| Vec::new()),
            };
        }
        let mut found = Vec::new();
        m.all("Resolution", &mut found);
        let mut out: Vec<mailcraft_model::DirectoryPerson> = Vec::new();
        for r in found {
            let Some(b) = r.child("Mailbox") else { continue };
            let address = b.text_of("EmailAddress").map(str::trim).unwrap_or("");
            // An Exchange address (`/o=…`) can't be written to from here.
            if !address.contains('@') || address.starts_with('/') || address.len() > 320 {
                continue;
            }
            if out.iter().any(|p| p.email.eq_ignore_ascii_case(address)) {
                continue;
            }
            let field = |name: &str| -> String {
                let v = r.child("Contact").and_then(|c| c.text_of(name)).map(str::trim).unwrap_or("");
                v.chars().filter(|c| !c.is_control()).take(256).collect()
            };
            out.push(mailcraft_model::DirectoryPerson {
                name: directory_name(r),
                email: address.to_string(),
                title: field("JobTitle"),
                department: field("Department"),
                ..Default::default()
            });
            if out.len() >= DIRECTORY_MAX {
                break;
            }
        }
        Ok(out)
    }
}

/// Most room lists whose rooms are asked for.
const ROOM_LISTS_MAX: usize = 20;

impl Client {
    /// The organisation's meeting rooms (issue #293), as Outlook's Room Finder lists them: the
    /// rooms of each of its room lists (`GetRoomLists`, then `GetRooms`). None when it keeps no
    /// room lists; a list that can't be read is passed over.
    pub fn rooms(&self) -> Result<Vec<mailcraft_model::pim::rooms::Room>> {
        let doc = self.call("<m:GetRoomLists/>")?;
        let r = doc.find("GetRoomListsResponse").ok_or_else(|| NetError::Protocol("no answer to GetRoomLists".into()))?;
        check_message(r)?;
        let lists: Vec<String> = addresses_in(r.find("RoomLists"), "Address").into_iter().map(|(_, a)| a).take(ROOM_LISTS_MAX).collect();
        let mut out = Vec::new();
        for list in lists {
            let r = self.call(&format!("<m:GetRooms><m:RoomList><t:EmailAddress>{}</t:EmailAddress></m:RoomList></m:GetRooms>", esc(&list)));
            let rooms = r.and_then(|doc| {
                let r = doc.find("GetRoomsResponse").ok_or_else(|| NetError::Protocol("no answer to GetRooms".into()))?;
                check_message(r)?;
                Ok(addresses_in(r.find("Rooms"), "Id"))
            });
            match rooms {
                Ok(rooms) => {
                    out.extend(rooms.into_iter().map(|(name, email)| mailcraft_model::pim::rooms::Room { email, name, cutype: "ROOM".into() }))
                }
                Err(e) => log::info!("rooms of {list}: {e}"),
            }
            if out.len() >= mailcraft_model::pim::rooms::ROOMS_MAX {
                break;
            }
        }
        Ok(out)
    }
}

/// The (name, address) of each `kind` element (an `Address`, a room's `Id`) under `list`: an
/// Exchange address (`/o=…`) left out, as it can't be written to.
fn addresses_in(list: Option<&El>, kind: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    if let Some(l) = list {
        l.all(kind, &mut found);
    }
    found
        .into_iter()
        .filter_map(|a| {
            let email = a.text_of("EmailAddress").map(str::trim).filter(|e| e.contains('@') && !e.starts_with('/') && e.len() <= 320)?;
            let name: String = a.text_of("Name").unwrap_or("").chars().filter(|c| !c.is_control()).take(256).collect();
            Some((name.trim().to_string(), email.to_string()))
        })
        .take(mailcraft_model::pim::rooms::ROOMS_MAX)
        .collect()
}

/// Most names kept of the directory's answers on a connection.
const NAMES_KEPT: usize = 500;

impl Client {
    /// The name the directory gives `email`, asked once on a connection (issue #222: a colleague's
    /// calendar opened here was labelled with their address); `None` when it has none for that
    /// very address, or can't be asked (that isn't asked again on the connection either).
    pub(crate) fn directory_name_of(&self, email: &str) -> Option<String> {
        let key = email.trim().to_ascii_lowercase();
        if let Some(known) = self.names.borrow().get(&key) {
            return known.clone();
        }
        let found = self
            .search_directory(&key)
            .ok()
            .and_then(|people| people.into_iter().find(|(_, a)| a.eq_ignore_ascii_case(&key)).map(|(n, _)| n).filter(|n| !n.trim().is_empty()));
        let mut names = self.names.borrow_mut();
        if names.len() < NAMES_KEPT {
            names.insert(key, found.clone());
        }
        found
    }
}

/// A person's name as the directory keeps it: the contact's display name, or its given name and
/// surname, before the mailbox's name, which some servers fill with the alias (`john.doe`, issue
/// #9). The contact comes with the full data asked for; without one, the mailbox's name.
pub(crate) fn directory_name(resolution: &El) -> String {
    let text = |el: Option<&El>, name: &str| el.and_then(|e| e.text_of(name)).map(str::trim).unwrap_or("").to_string();
    let contact = resolution.child("Contact");
    let mut name = text(contact, "DisplayName");
    if name.is_empty() {
        name = [text(contact, "GivenName"), text(contact, "Surname")].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    }
    if name.is_empty() {
        name = text(resolution.child("Mailbox"), "Name");
    }
    name.chars().filter(|c| !c.is_control()).take(256).collect()
}
