//! Reading a folder's items whole: the appointments of a calendar, the people of a contacts
//! folder, the notes; and each of the folders a sync reads again: the account's calendar,
//! the shared calendars, its contacts, the public folders' and its notes.

use mailcraft_model::pim::FoundGroup;

use super::known::{Known, read_events};
use super::*;

/// The account's calendar, read again (what's as it was, from what's kept: [`Known`]): its
/// events, and how it's named.
pub(super) fn read_calendar(c: &Client, pim: &Pim, known: &mut Known, out: &mut DavSync) -> Result<CalendarInfo> {
    known.mark_calendar(c);
    match read_events(c, (CALENDAR, &calendar_folder(None)), &c.own_addresses(), pim, known) {
        Ok((read, events)) => {
            read.say(out, "Calendar");
            out.events.extend(events);
            out.synced_calendars.push(CALENDAR.into());
        }
        // A mailbox without the folder has no calendar. One the server won't give is said, not
        // only logged: a calendar that stays empty says why (issue #80).
        Err(NetError::No(e)) if e.starts_with(crate::ews::GONE) => log::info!("calendar: {e}"),
        Err(NetError::No(e)) => out.errors.push(format!("Calendar: {e}")),
        Err(e) => return Err(e),
    }
    // Named as the server names it, in the mailbox's language ("Agenda"), as Outlook shows it.
    let own = folder_name(c, "calendar").unwrap_or_else(|| "Calendar".into());
    Ok(CalendarInfo { id: CALENDAR.into(), name: own, color: 0, read_only: false, ctag: String::new(), ..Default::default() })
}

/// A calendar of someone else's to read: their address, its name, and whether it was opened by
/// hand (Open shared calendar) rather than with their shared mailbox.
pub(super) type SharedCalendar = (String, String, bool);

/// Other people's calendars opened here (Open shared calendar), then the calendars of the
/// shared mailboxes the account opens (Outlook lists a shared mailbox's calendar with its
/// mail). The shared mailboxes are those the folder listing before found (it's asked again
/// when there was none).
pub(super) fn shared_calendars(c: &Client, pim: &Pim) -> Vec<SharedCalendar> {
    let opened: Vec<SharedCalendar> = pim.shared.iter().map(|e| (e.clone(), e.clone(), true)).collect();
    let mailboxes: Vec<SharedCalendar> = c
        .listed_shared_mailboxes()
        .into_iter()
        .filter(|m| !pim.shared.iter().any(|e| e.eq_ignore_ascii_case(&m.address)))
        .map(|m| (m.address, m.name, false))
        .collect();
    opened.into_iter().chain(mailboxes).collect()
}

/// One of [`shared_calendars`] (the `n`th: its colour), read: their mailbox's calendar folder,
/// the delegate permissions they gave deciding whether it can be read, and whether changed.
/// `alone`: it was found shared for its free/busy time alone lately, and isn't asked for again.
pub(super) fn read_shared_calendar(
    c: &Client,
    (email, name, asked): SharedCalendar,
    n: usize,
    alone: bool,
    (pim, known): (&Pim, &mut Known),
    out: &mut DavSync,
    calendars: &mut Vec<CalendarInfo>,
) {
    let id = mailcraft_model::pim::shared_calendar_id(&email);
    let parent = calendar_folder(Some(&email));
    let mut can_edit = false;
    let mut free_busy = false;
    // Each ask about a colleague's calendar that isn't shared took a second on a big Exchange,
    // at every pass and for each person of a calendar group made (issue #208): one found shared
    // for its times alone lately is taken as that, as it was.
    let read = if asked && alone { None } else { Some(c.in_mailbox(&email, || read_shared(c, (&id, &parent), &email, pim, known))) };
    // A distribution group's address, opened as someone's calendar (issue #320): a group has no
    // calendar ("No mailbox with such guid" on Exchange, refused on grommunio), so its people's
    // are opened instead (the engine does, from `groups`); not a calendar of its own, nor an
    // error. Not asked of one Exchange says isn't found: that's a colleague's calendar shared for
    // their free/busy time alone (#138), one ask each as #208 keeps them, not a group's.
    if asked
        && let Some(Err(e)) = &read
        && !crate::ews::gone(e)
        && let Some(group) = found_group(c, &email, e)
    {
        out.groups.push(group);
        return;
    }
    match read {
        None => {
            free_busy = true;
            out.synced_calendars.push(id.clone());
        }
        Some(Ok((read, events, may_change))) => {
            // Editable when the folder's rights say so, or (some servers say nothing useful
            // about another mailbox's folder) when its events do, as Outlook finds by trying.
            // Asked once it's read: one that can't be read can't be changed either.
            let folder_rights = c.in_mailbox(&email, || may_edit(c, &parent));
            can_edit = *folder_rights.as_ref().unwrap_or(&false) || may_change;
            if !can_edit && let Err(e) = &folder_rights {
                log::info!("{email}'s calendar rights: {e}");
            }
            read.say(out, &name);
            out.events.extend(events);
            out.synced_calendars.push(id.clone());
        }
        // One asked for by hand says why it's missing; a shared mailbox whose calendar
        // isn't shared with the account just has none here. Exchange says it isn't found when
        // it's shared for free/busy time alone, as a company's usually are (issue #138), and
        // refuses it when it's shared for subject and place too (#140): it's shown by those
        // times, asked for apart, and says why if there are none.
        Some(Err(e)) if asked && (crate::ews::gone(&e) || crate::ews::denied(&e)) => {
            log::info!("{email}'s calendar: free/busy time alone ({e})");
            free_busy = true;
            out.synced_calendars.push(id.clone());
        }
        Some(Err(e)) if asked => out.errors.push(format!("{email}'s calendar: {e}")),
        Some(Err(e)) => {
            log::info!("shared mailbox {email}: no calendar ({e})");
            return;
        }
    }
    // One opened by hand by their address: their name, as the directory gives it (issue #222).
    let name = if asked && name.eq_ignore_ascii_case(&email) { c.directory_name_of(&email).unwrap_or(name) } else { name };
    calendars.push(CalendarInfo {
        id,
        name,
        color: u8::try_from((n + 1) % 8).unwrap_or(0),
        read_only: !can_edit || free_busy,
        ctag: String::new(),
        free_busy,
        ..Default::default()
    });
}

/// Someone else's calendar (`id`, its folder `parent`) as [`read_events`] reads it, and whether
/// its events may be changed, by the items' own rights: those read now, else one of those kept
/// asked again (a right taken away changes no item, so none is read again for it; taken as it
/// was, the calendar stayed editable here, and every change was refused).
fn read_shared(c: &Client, (id, parent): (&str, &str), email: &str, pim: &Pim, known: &mut Known) -> Result<(Read, Vec<StoredEvent>, bool)> {
    let (read, events) = read_events(c, (id, parent), &[email], pim, known)?;
    let may_change = match events.iter().find(|e| !e.href.is_empty()) {
        _ if read.events > 0 => read.may_change,
        Some(one) => read_items(c, std::slice::from_ref(&one.href), "")
            .map(|r| r.may_change)
            .unwrap_or_else(|_| pim.calendars.iter().any(|x| x.id == id && !x.read_only)),
        None => false,
    };
    Ok((read, events, may_change))
}

/// The group `email` is, when its calendar couldn't be read for `why` (a refusal, not a server
/// out of reach) and the server lists people in it: everyone in it, and its name as the
/// directory gives it. A server that can't say is taken as saying it isn't one.
fn found_group(c: &Client, email: &str, why: &NetError) -> Option<FoundGroup> {
    if !matches!(why, NetError::No(_)) {
        return None;
    }
    let members = match c.group_people(email) {
        Ok(found) => found?,
        Err(e) => {
            log::info!("{email}: whether it's a group: {e}");
            return None;
        }
    };
    log::info!("{email} is a group of {} people: their calendars instead", members.len());
    Some(FoundGroup { address: email.to_string(), name: c.directory_name_of(email).unwrap_or_default(), members })
}

/// The account's contacts, read again: its people, with their pictures, and how the folder's
/// named. A picture isn't read again for a contact the server hasn't changed since (its change
/// key is the same): the one kept is put back.
pub(super) fn read_contacts(c: &Client, cards: &[&[StoredCard]], out: &mut DavSync, budget: &photo::Budget) -> Result<BookInfo> {
    match items(c, "contacts") {
        Ok(read) => {
            read.say(out, "Contacts");
            // The pictures at hand, of contacts that are as they were.
            let known = pictures_at_hand(cards, CONTACTS, "contact:", &read.items);
            let read = read.with_pictures(c, known, budget);
            for it in &read.items {
                if let Some(mut card) = card_of(it) {
                    read.give_picture(&mut card, it);
                    let etag = change_key(it);
                    out.cards.push(StoredCard { book: CONTACTS.into(), href: format!("contact:{}", card.uid), etag, card, dirty: false });
                }
            }
            out.synced_books.push(CONTACTS.into());
        }
        Err(NetError::No(e)) if e.starts_with(crate::ews::GONE) => log::info!("contacts: {e}"),
        Err(NetError::No(e)) => out.errors.push(format!("Contacts: {e}")),
        Err(e) => return Err(e),
    }
    let own = folder_name(c, "contacts").unwrap_or_else(|| "Contacts".into());
    Ok(BookInfo { id: CONTACTS.into(), name: own, read_only: false, ctag: String::new() })
}

/// A contact's change key: what tells it was changed on the server.
fn change_key(it: &El) -> String {
    it.child("ItemId").and_then(|i| i.attr("ChangeKey")).unwrap_or("").to_string()
}

/// The pictures kept in `book`'s `cards` (their href `prefix` and the contact's id) of the contacts
/// among `items` that the server hasn't changed since (the same change key), and those known not
/// to be one a card keeps: not read again.
fn pictures_at_hand(cards: &[&[StoredCard]], book: &str, prefix: &str, items: &[El]) -> photo::Pictures {
    let mut known = photo::Pictures::default();
    for it in items {
        let Some(id) = it.child("ItemId").and_then(|i| i.attr("Id")) else { continue };
        let (href, key) = (format!("{prefix}{id}"), change_key(it));
        // Only while the server's contact has a picture (one taken off it, as one never attached,
        // isn't shown from here).
        if !photo::has_picture(it) {
            continue;
        }
        let Some(kept) =
            cards.iter().flat_map(|c| c.iter()).find(|k| k.book == book && k.href == href && k.etag == key && !k.dirty && !photo::unread(k))
        else {
            continue;
        };
        if let Some(data) = mailcraft_mime::vcard_photo(&kept.card.extra) {
            known.found.insert(id.to_string(), data);
        } else if kept.card.extra.iter().any(|l| l == photo::UNREADABLE) {
            known.unreadable.insert(id.to_string());
        }
    }
    known
}

impl Read {
    /// The picture read for `card`'s contact (`it`) put in it; when its contact has one that
    /// isn't in it, the card says so ([`photo::ON_SERVER`], [`photo::UNREADABLE`]).
    pub(super) fn give_picture(&self, card: &mut Card, it: &El) {
        if let Some(data) = self.pictures.found.get(&card.uid)
            && let Some(kind) = photo::kind_of(data)
        {
            card.set_photo(Some((kind, data)));
        } else if photo::has_picture(it) {
            let note = if self.pictures.unreadable.contains(&card.uid) { photo::UNREADABLE } else { photo::ON_SERVER };
            card.extra.push(note.to_string());
        }
    }
}

/// The organisation's shared contacts and calendars kept as public folders (on-premises
/// Exchange): read-only, as Outlook shows them under Public Folders. A server without public
/// folders has none. Found in the tree the folder listing before walked, when there was one.
pub(super) fn read_public(
    c: &Client,
    pim: &Pim,
    out: &mut DavSync,
    calendars: &mut Vec<CalendarInfo>,
    books: &mut Vec<BookInfo>,
    budget: &photo::Budget,
) {
    let list = match c.public_pim_folders() {
        Ok(list) => list,
        // A server with public folders that won't list them says why; one without has none.
        Err(e) => {
            if c.public_hierarchy_mailbox().is_some() {
                out.errors.push(format!("Public folders: {e}"));
            } else {
                log::info!("no public contacts or calendars: {e}");
            }
            return;
        }
    };
    // Said in the log, found or not: what a "where are my shared contacts?" needs.
    let contacts = list.iter().filter(|f| f.class.starts_with("IPF.Contact")).count();
    log::info!("public folders: {contacts} address books, {} calendars", list.len() - contacts);
    for (n, f) in list.into_iter().take(MAX_PUBLIC_PIM).enumerate() {
        let (id, name, class) = (f.id, f.path, f.class);
        let key = format!("public:{id}");
        let extra = if class.starts_with("IPF.Contact") { photo::FILES } else { RECURRENCE };
        let pictures = class.starts_with("IPF.Contact").then_some(budget);
        let found = match public_items(c, pim, &id, f.replica.as_deref(), f.total, extra, pictures) {
            Ok(read) => {
                read.say(out, &name);
                read
            }
            Err(e) => {
                out.errors.push(format!("{name}: {e}"));
                continue;
            }
        };
        if pictures.is_some() {
            for it in &found.items {
                if let Some(mut card) = card_of(it) {
                    found.give_picture(&mut card, it);
                    let etag = change_key(it);
                    out.cards.push(StoredCard { book: key.clone(), href: format!("public:{}", card.uid), etag, card, dirty: false });
                }
            }
            books.push(BookInfo { id: key.clone(), name, read_only: true, ctag: String::new() });
            out.synced_books.push(key);
        } else {
            out.events.extend(stored_events(found.items, &key, &[]).map(|e| StoredEvent { etag: String::new(), ..e }));
            calendars.push(CalendarInfo {
                id: key.clone(),
                name,
                color: u8::try_from((n + 3) % 8).unwrap_or(0),
                server_color: None,
                read_only: true,
                ctag: String::new(),
                foreign: false,
                free_busy: false,
            });
            out.synced_calendars.push(key);
        }
    }
}

/// The notes (Outlook's sticky notes), read again. A mailbox without a Notes folder keeps notes
/// on this computer.
pub(super) fn read_notes(c: &Client, out: &mut DavSync) {
    match notes_there(c) {
        Ok(there) => {
            crate::exchange::versions_read(&mut out.pushed_notes, &there);
            out.notes = Some(there);
        }
        Err(e) => log::info!("no Notes folder: {e}"),
    }
}

pub(super) fn notes_there(c: &Client) -> Result<Vec<mailcraft_model::pim::StoredNote>> {
    Ok(items(c, "notes")?.items.iter().filter_map(note_of).collect())
}

/// An appointment's recurrence, asked for by name: only of a calendar's items. Asked of a
/// contact or a note, Exchange answers that the property isn't one of theirs, for each of them.
pub(super) const RECURRENCE: &str = "<t:FieldURI FieldURI=\"calendar:Recurrence\"/>";

/// A folder's items as read, and what the server said of those it wouldn't give.
#[derive(Default)]
pub(super) struct Read {
    pub(super) items: Vec<El>,
    /// The pictures of the contacts among them (by contact id), when they were asked for
    /// ([`Read::with_pictures`]).
    pub(super) pictures: photo::Pictures,
    /// Whether any of them may be changed ([`item_may_change`]), and how many there were.
    pub(super) may_change: bool,
    pub(super) events: usize,
    /// The series some of whose changed occurrences weren't given, by their ids.
    pub(super) in_part: std::collections::HashSet<String>,
    /// How many the server refused (not those gone since they were listed), and why the first.
    refused: usize,
    why: String,
}

impl Read {
    /// The contacts' pictures read too, those of `known` (contacts as they were, their picture at
    /// hand) put back and not asked for again.
    pub(super) fn with_pictures(mut self, c: &Client, known: photo::Pictures, budget: &photo::Budget) -> Read {
        self.pictures = photo::read_pictures(c, &self.items, &known, budget);
        self.pictures.found.extend(known.found);
        self.pictures.unreadable.extend(known.unreadable);
        self
    }

    /// Say, with the sync's other errors, that some of `folder`'s items couldn't be read: they
    /// were left out without a word, and a calendar could come out empty that way (issue #80).
    pub(super) fn say(&self, out: &mut DavSync, folder: &str) {
        if self.refused > 0 {
            log::warn!("{folder}: {} items not read: {}", self.refused, self.why);
            let items = if self.refused == 1 { "1 item".to_string() } else { format!("{} items", self.refused) };
            out.errors.push(format!("{folder}: {items} couldn't be read ({})", self.why));
        }
    }
}

/// Every item of a distinguished folder, with all its properties (bodies as text).
pub(super) fn items(c: &Client, folder: &str) -> Result<Read> {
    let extra = match folder {
        "calendar" => RECURRENCE,
        "contacts" => photo::FILES,
        "notes" => NOTE_COLOR,
        "tasks" => TASK_FIELDS,
        _ => "",
    };
    items_in(c, &format!("<t:DistinguishedFolderId Id=\"{folder}\"/>"), extra)
}

/// Every item of a folder (given as its EWS folder id element), with all its properties and
/// those `extra` names (field URIs).
pub(super) fn items_in(c: &Client, parent: &str, extra: &str) -> Result<Read> {
    let ids: Vec<String> = listed(c, parent)?.into_iter().map(|(id, _)| id).collect();
    read_items(c, &ids, extra)
}

/// A folder's items as the server lists them: each one's id and change key.
pub(super) fn listed(c: &Client, folder: &str) -> Result<Vec<(String, String)>> {
    let mut ids: Vec<(String, String)> = Vec::new();
    let mut offset = 0;
    loop {
        let m = c.call_one(&format!(
            "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape></m:ItemShape>\
             <m:IndexedPageItemView MaxEntriesReturned=\"500\" Offset=\"{offset}\" BasePoint=\"Beginning\"/>\
             <m:ParentFolderIds>{folder}</m:ParentFolderIds></m:FindItem>"
        ))?;
        let Some(rf) = m.child("RootFolder") else { break };
        let page: Vec<(String, String)> = rf
            .child("Items")
            .map(|i| i.kids.iter().map(|k| id_and_key(k.child("ItemId"))).filter(|(id, _)| !id.is_empty()).collect())
            .unwrap_or_default();
        let n = page.len();
        ids.extend(page);
        offset += n;
        if n == 0 || rf.attr("IncludesLastItemInRange").is_none_or(|v| v == "true") || ids.len() >= MAX_ITEMS {
            break;
        }
    }
    Ok(ids)
}

/// The items `ids`, with all their properties and those `extra` names.
pub(super) fn read_items(c: &Client, ids: &[String], extra: &str) -> Result<Read> {
    let mut read = Read::default();
    for chunk in ids.chunks(BATCH) {
        let list = crate::ews::item_ids(chunk);
        let doc = c.call(&format!(
            "<m:GetItem><m:ItemShape><t:BaseShape>AllProperties</t:BaseShape><t:BodyType>Text</t:BodyType>\
             <t:AdditionalProperties><t:FieldURI FieldURI=\"item:EffectiveRights\"/>{extra}</t:AdditionalProperties></m:ItemShape>\
             <m:ItemIds>{list}</m:ItemIds></m:GetItem>"
        ))?;
        for m in crate::ews::into_messages(doc) {
            if m.attr("ResponseClass") == Some("Error") {
                // One deleted since the folder was listed is simply gone; a series whose every
                // occurrence was deleted, which Exchange won't give, has nothing to show (issue
                // #229: it was said at every start).
                let code = m.text_of("ResponseCode").unwrap_or("");
                if code == "ErrorRecurrenceHasNoOccurrence" {
                    log::info!("a series with no occurrences left, not shown");
                } else if code != "ErrorItemNotFound" {
                    if read.refused == 0 {
                        read.why = m.text_of("MessageText").unwrap_or(code).trim().chars().take(200).collect();
                    }
                    read.refused += 1;
                }
                continue;
            }
            if let Some(items) = m.kids.into_iter().find(|k| k.name == "Items") {
                read.items.extend(items.kids);
            }
        }
    }
    // A calendar's: its series' changed occurrences too (issue #204).
    if extra.contains(RECURRENCE) {
        read.in_part = with_changed_occurrences(c, &mut read.items, extra)?;
    }
    read.may_change = read.items.iter().any(item_may_change);
    read.events = read.items.len();
    Ok(read)
}

/// The changed occurrences of the series among `items` (moved, cancelled, given a subject or an
/// answer of their own), read and put with them, each with the start its series gave it
/// (`OriginalStart`, from the series' `ModifiedOccurrences`), which names it. A listing gives a
/// series alone, and the changes made to one occurrence were lost: it stayed at the series'
/// usual time, a cancelled one too (issue #204). One the server won't give is left to its
/// series, as it was. Returns the series that has any of those.
pub(super) fn with_changed_occurrences(c: &Client, items: &mut Vec<El>, extra: &str) -> Result<std::collections::HashSet<String>> {
    let mut in_part = std::collections::HashSet::new();
    // One a server listed with its series is read once.
    let listed: std::collections::HashSet<&str> = items.iter().filter_map(|it| it.child("ItemId")?.attr("Id")).collect();
    let mut original: Vec<(String, String, String)> = Vec::new();
    for it in items.iter().filter(|it| it.text_of("CalendarItemType") == Some("RecurringMaster")) {
        let Some(changed) = it.child("ModifiedOccurrences") else { continue };
        let (series, _) = id_and_key(it.child("ItemId"));
        for o in changed.children("Occurrence").take(MAX_EXDATES) {
            if let (Some(id), Some(start)) = (o.child("ItemId").and_then(|i| i.attr("Id")), o.text_of("OriginalStart"))
                && !listed.contains(id)
            {
                original.push((id.to_string(), start.trim().to_string(), series.clone()));
            }
        }
        if original.len() >= MAX_ITEMS {
            break;
        }
    }
    original.truncate(MAX_ITEMS);
    for chunk in original.chunks(BATCH) {
        let ids: Vec<String> = chunk.iter().map(|(id, ..)| id.clone()).collect();
        let asked = c.call(&format!(
            "<m:GetItem><m:ItemShape><t:BaseShape>AllProperties</t:BaseShape><t:BodyType>Text</t:BodyType>\
             <t:AdditionalProperties><t:FieldURI FieldURI=\"item:EffectiveRights\"/>{extra}</t:AdditionalProperties></m:ItemShape>\
             <m:ItemIds>{}</m:ItemIds></m:GetItem>",
            crate::ews::item_ids(&ids)
        ));
        // Refused as a whole: the series keep their usual times, as before; the calendar is
        // read all the same. A connection lost is the calendar's failure.
        let doc = match asked {
            Ok(doc) => doc,
            Err(e @ (NetError::Protocol(_) | NetError::No(_) | NetError::Bad(_))) => {
                log::info!("changed occurrences not read: {e}");
                in_part.extend(original.iter().map(|(.., series)| series.clone()));
                return Ok(in_part);
            }
            Err(e) => return Err(e),
        };
        for (m, (_, start, series)) in crate::ews::into_messages(doc).into_iter().zip(chunk) {
            if m.attr("ResponseClass") == Some("Error") {
                log::info!("a changed occurrence not read: {}", m.text_of("MessageText").unwrap_or("").trim());
                in_part.insert(series.clone());
                continue;
            }
            let Some(list) = m.kids.into_iter().find(|k| k.name == "Items") else { continue };
            for mut it in list.kids.into_iter().filter(|it| it.text_of("CalendarItemType") == Some("Exception")) {
                if it.child("OriginalStart").is_none() {
                    it.kids.push(El { name: "OriginalStart".into(), text: start.clone(), ..Default::default() });
                }
                items.push(it);
            }
        }
    }
    Ok(in_part)
}

/// A public folder's items. On Exchange 2013 and later its content is kept in a public folder
/// mailbox, and reading it is routed there (asked for by the GUID the folder names); a server
/// that answers without that (older ones, a single public folder mailbox) is asked plainly
/// first.
pub(super) fn public_items(
    c: &Client,
    pim: &Pim,
    id: &str,
    replica: Option<&str>,
    total: u32,
    extra: &str,
    pictures: Option<&photo::Budget>,
) -> Result<Read> {
    let folder = format!("<t:FolderId Id=\"{}\"/>", esc(id));
    // A contacts folder's pictures are read where its items were: in the same mailbox.
    let read = || {
        let read = items_in(c, &folder, extra)?;
        let Some(budget) = pictures else { return Ok(read) };
        let known = pictures_at_hand(&[&pim.cards], &format!("public:{id}"), "public:", &read.items);
        Ok(read.with_pictures(c, known, budget))
    };
    let plain = read();
    let Some(guid) = replica else { return plain };
    match plain {
        Ok(read) if !read.items.is_empty() || total == 0 => Ok(read),
        plain => match c.public_folder_mailbox(guid) {
            Ok(mailbox) => c.routed_to(&mailbox, read),
            Err(e) => {
                log::info!("public folder mailbox {guid}: {e}");
                plain
            }
        },
    }
}
