//! What's known of a calendar from its last read (issue #388), so that a change there reads only
//! what changed: the server lists every item with its change key, and those whose key is the one
//! they were read with are taken from what's kept here. Read whole, a calendar took forty seconds
//! on the reporter's server, for one appointment made elsewhere.

use std::collections::HashMap;

use super::reading::{RECURRENCE, Read, listed, read_items};
use super::*;

/// Each calendar's items as last read, by its id: their ids and change keys. It's of this run
/// alone: the first read after a start is whole.
#[derive(Clone, Debug, Default)]
pub struct Known {
    calendars: HashMap<String, HashMap<String, String>>,
    /// The user's own calendar as it was then ([`calendar_mark`]).
    mark: Option<String>,
    /// Of the items listed in this pass, how many were read, and how many there were.
    pub(crate) read: (usize, usize),
}

impl Known {
    /// Whether the user's own calendar isn't as it was last read: one small request, for a change
    /// the server never told. `false` when it was never read, or the server won't say.
    pub fn calendar_changed(&self, c: &Client) -> bool {
        self.mark.as_ref().is_some_and(|was| calendar_mark(c).is_some_and(|now| now != *was))
    }

    /// The user's own calendar, about to be read: noted as it is before that.
    pub(super) fn mark_calendar(&mut self, c: &Client) {
        self.mark = calendar_mark(c);
    }
}

/// What tells the user's calendar changed: how many items it has, and the one changed last.
fn calendar_mark(c: &Client) -> Option<String> {
    let m = c
        .call_one(
            "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape></m:ItemShape>\
             <m:IndexedPageItemView MaxEntriesReturned=\"1\" Offset=\"0\" BasePoint=\"Beginning\"/>\
             <m:SortOrder><t:FieldOrder Order=\"Descending\"><t:FieldURI FieldURI=\"item:LastModifiedTime\"/></t:FieldOrder></m:SortOrder>\
             <m:ParentFolderIds><t:DistinguishedFolderId Id=\"calendar\"/></m:ParentFolderIds></m:FindItem>",
        )
        .inspect_err(|e| log::info!("the calendar's last change isn't said: {e}"))
        .ok()?;
    let root = m.child("RootFolder")?;
    let (id, key) = id_and_key(root.child("Items").and_then(|i| i.kids.first()).and_then(|i| i.child("ItemId")));
    Some(format!("{} {id} {key}", root.attr("TotalItemsInView").unwrap_or_default()))
}

/// The events of `calendar` (its folder `parent`, an EWS folder id element), as [`stored_events`]
/// has them for `me`: those the server hasn't changed since `known` as they're kept in `pim`, the
/// rest read.
pub(super) fn read_events(
    c: &Client,
    (calendar, parent): (&str, &str),
    me: &[&str],
    pim: &Pim,
    known: &mut Known,
) -> Result<(Read, Vec<StoredEvent>)> {
    let items = listed(c, parent)?;
    let before = known.calendars.remove(calendar).unwrap_or_default();
    let mut parts: HashMap<&str, Vec<&StoredEvent>> = HashMap::new();
    for e in pim.events.iter().chain(&pim.twins).filter(|e| e.calendar == calendar) {
        parts.entry(e.event.uid.as_str()).or_default().push(e);
    }
    let series = |e: &&&StoredEvent| e.event.recurrence_id.is_none();
    let by_item: HashMap<&str, &str> = parts.iter().flat_map(|(uid, p)| p.iter().filter(series).map(|e| (e.href.as_str(), *uid))).collect();
    // An item as it was: its event kept as the server had it, its changed occurrences with it.
    let as_it_was = |id: &str, key: &str| -> Option<&Vec<&StoredEvent>> {
        let p = parts.get(by_item.get(id)?)?;
        let mut whole = p.iter().filter(series);
        let e = whole.next()?;
        // One uid, or an item, of several: told apart by all of them together
        // ([`mailcraft_model::pim::separate_shared_uids`]).
        let alone = whole.next().is_none() && !e.event.uid.contains(&format!("/{}", e.event.start));
        (!key.is_empty() && before.get(id).is_some_and(|k| k == key) && e.etag == key && alone && p.iter().all(|e| !e.dirty)).then_some(p)
    };
    let mut events: Vec<StoredEvent> = Vec::new();
    let mut ask: Vec<String> = Vec::new();
    for (id, key) in &items {
        match as_it_was(id, key) {
            Some(p) => events.extend(p.iter().map(|e| (*e).clone())),
            None => ask.push(id.clone()),
        }
    }
    known.read = (known.read.0.saturating_add(ask.len()), known.read.1.saturating_add(items.len()));
    let mut read = read_items(c, &ask, RECURRENCE)?;
    events.extend(stored_events(std::mem::take(&mut read.items), calendar, me));
    // A series one of whose changed occurrences couldn't be read is read again next time.
    let now = items.into_iter().filter(|(id, _)| !read.in_part.contains(id)).collect();
    known.calendars.insert(calendar.to_string(), now);
    Ok((read, events))
}
