//! Merging what a CalDAV / CardDAV sync found into what the account keeps.
//!
//! Every lookup goes through a set built once (an item looked for in every list for each one
//! the server sent took 0.64 s for a calendar of 20,000 events, on the window's thread).

use std::collections::HashSet;

use mailcraft_model::pim::{LOCAL, StoredCard, StoredEvent};

use super::*;

impl Session {
    /// An Exchange account's events that came with no zone, in the computer's (issue #365):
    /// Exchange names the zone each was made in, and one that names none (made by a program
    /// that gave none) was taken as UTC, its series an hour off once summer time started or
    /// ended. The sync with those, when there are any.
    fn in_computers_zone(&self, account: &str, sync: &mailcraft_model::pim::DavSync) -> Option<mailcraft_model::pim::DavSync> {
        let exchange = self.account(account).is_some_and(|a| a.config.ews.is_some() || a.config.graph.is_some());
        let unzoned = |e: &StoredEvent| !e.event.all_day && e.event.tzid.is_empty();
        if !exchange || !sync.events.iter().any(unzoned) {
            return None;
        }
        let zone = self.clock.zone.and_then(|z| z.name())?;
        let mut sync = sync.clone();
        for e in sync.events.iter_mut().filter(|e| unzoned(e)) {
            e.event.tzid = zone.to_string();
        }
        Some(sync)
    }

    /// Merge what a CalDAV / CardDAV sync found. Changes made here since stay (and go to the
    /// server next time); everything else follows the server.
    pub fn apply_dav(&mut self, account: &str, sync: &mailcraft_model::pim::DavSync) {
        if sync.people_only {
            self.apply_people(account, sync);
            return;
        }
        let zoned;
        let sync = match self.in_computers_zone(account, sync) {
            Some(z) => {
                zoned = z;
                &zoned
            }
            None => sync,
        };
        let accepted;
        let sync = match self.with_accepted(account, sync) {
            Some(a) => {
                accepted = a;
                &accepted
            }
            None => sync,
        };
        // The answers given here to invitations put on this computer, before the server's copy
        // of the same meeting (CalDAV scheduling) takes their place (issue #30).
        let answered = self.answered_here(account);
        let p = self.pim_mut(account);
        // Taken in: the next sync may start (it waits for this, saved below).
        p.dav_pass = p.dav_pass.max(sync.pass);
        // Task lists asked for, tried (made, and read with the others; or said why not).
        p.new_task_lists.retain(|n| !sync.made_task_lists.contains(n));
        p.caldav_home = sync.caldav_home.clone().or_else(|| Some(String::new()));
        p.carddav_home = sync.carddav_home.clone().or_else(|| Some(String::new()));
        (p.caldav_found_at, p.carddav_found_at) = (sync.caldav_found_at.clone(), sync.carddav_found_at.clone());
        if !sync.certificate_refused.is_empty() {
            p.dav_checked = None;
        } else if !sync.homes_kept || p.dav_checked.is_none() {
            p.dav_checked = Some(sync.checked);
        }
        if let Some(schedules) = sync.auto_schedule {
            p.auto_schedule = schedules;
        }
        if let Some(default) = &sync.default_calendar {
            p.server_default = Some(default.clone());
            p.server_default_at = Some(sync.checked);
        } else if sync.default_calendar_failed {
            // Asked again next time, not kept as known until the calendars change again.
            p.server_default = None;
        }
        let deleted: HashSet<&str> = sync.deleted.iter().map(String::as_str).collect();
        p.deleted.retain(|t| !deleted.contains(t.href.as_str()));
        // Copies a change left on the server as the connection was lost: deleted at the next sync.
        for href in &sync.left_behind {
            if !p.deleted.iter().any(|t| &t.href == href) {
                p.deleted.push(mailcraft_model::pim::Tombstone { href: href.clone(), ..Default::default() });
            }
        }
        let told: HashSet<(&str, i64)> = sync.answered.iter().map(|(uid, at)| (uid.as_str(), *at)).collect();
        p.reminder_answers.retain(|a| !told.contains(&(a.uid.as_str(), a.occurrence)));
        // Answers the server couldn't give on its copy (Exchange's, the user's own there): mailed.
        for (uid, at) in &sync.mail_answers {
            for n in p.notices.iter_mut().filter(|n| n.method == "REPLY" && &n.uid == uid && n.event.recurrence_id == *at) {
                n.by_mail = true;
            }
        }
        let kept: HashSet<&str> = sync.kept.iter().map(String::as_str).collect();
        // Changes the server refused for good (SOGo's roles): its copy, read again in this
        // sync, comes back in their place.
        let refused: HashSet<&str> = sync.refused.iter().map(String::as_str).collect();
        for e in p.events.iter_mut().filter(|e| refused.contains(e.event.uid.as_str())) {
            e.dirty = false;
        }
        for c in p.cards.iter_mut().filter(|c| !c.href.is_empty() && refused.contains(c.card.uid.as_str())) {
            c.dirty = false;
        }
        // A changed occurrence made here that the server never stored (Exchange refusing a field
        // of it, issue #312): no copy of it comes back, and it stayed, as if stored, for good.
        p.events.retain(|e| {
            !(refused.contains(e.event.uid.as_str())
                && e.href.is_empty()
                && e.event.recurrence_id.is_some()
                && mailcraft_model::pim::is_server_calendar(&e.calendar))
        });
        for uid in &sync.guest_copies {
            if !p.guest_copies.contains(uid) {
                p.guest_copies.push(uid.clone());
            }
        }
        // What was stored: its address and version, and no longer to send (unless it changed
        // again meanwhile).
        for x in &sync.pushed_events {
            // Deleted here while it was being stored (issue #317): the item stored is deleted,
            // with the version just stored, as a task's is. A new event has no item to delete
            // until then, and an event moved had the version before: it stayed on the server,
            // and came back at the next read. One whose item holds another part still here (a
            // series kept in one item, one occurrence of it deleted) is written again instead.
            let going = !x.href.is_empty() && p.deleted.iter().any(|g| g.href == x.href);
            // The one stored, wherever it is by now: never the copy another calendar has of it,
            // which is the event once the one stored was deleted (found in review: it took the
            // other's place on the server).
            let its = |e: &StoredEvent| {
                e.event.uid == x.event.uid
                    && e.event.recurrence_id == x.event.recurrence_id
                    && (e.href.is_empty() || e.href == x.href || e.calendar == x.calendar || (e.dirty && !going))
            };
            if !x.href.is_empty() && !p.events.iter().any(|e| e.href == x.href || its(e)) {
                match p.deleted.iter_mut().find(|g| g.href == x.href) {
                    Some(g) => g.etag = x.etag.clone(),
                    None => {
                        let guest_uid = if sync.guest_copies.contains(&x.event.uid) { x.event.uid.clone() } else { String::new() };
                        p.deleted.push(mailcraft_model::pim::Tombstone {
                            href: x.href.clone(),
                            etag: x.etag.clone(),
                            calendar: x.calendar.clone(),
                            guest_uid,
                        })
                    }
                }
                continue;
            }
            for e in p.events.iter_mut().filter(|e| its(e)) {
                e.href = x.href.clone();
                e.etag = x.etag.clone();
                // Moved to another calendar while it was stored (issue #279): where it's stored
                // now, still to be moved.
                if e.calendar != x.calendar && mailcraft_model::pim::is_server_calendar(&e.calendar) {
                    e.dirty = true;
                    continue;
                }
                // Stored in another calendar (a new event goes to the server's default one).
                e.calendar = x.calendar.clone();
                e.dirty &= e.event != x.event;
            }
        }
        let renamed = occurrences_follow(p, &sync.events);
        let mut unsent = !renamed.is_empty();
        // Notes stored on the server: their item there, and no longer to send.
        for x in &sync.pushed_notes {
            for n in p.notes.iter_mut().filter(|n| n.note.uid == x.note.uid) {
                n.href = x.href.clone();
                n.etag = x.etag.clone();
                n.dirty &= n.note != x.note;
            }
            // Deleted while it was being stored, as a task is (issue #521).
            if !p.notes.iter().any(|n| n.note.uid == x.note.uid || n.href == x.href) {
                still_to_delete(p, &x.href, &x.etag);
            }
        }
        // The server's notes, by their item there; those changed here (and those never sent)
        // stay, and those deleted here since it was read don't come back.
        if let Some(server) = &sync.notes {
            let tombstones = still_going(p);
            // A note stays the one it was here, with its files (an imported one's, which the
            // server isn't given): one made here took the uid of its item there while it was
            // still being written on, and what was typed since couldn't be saved.
            let mut was: HashMap<String, (String, Vec<String>)> = p
                .notes
                .iter_mut()
                .filter(|n| !n.dirty && !n.href.is_empty())
                .map(|n| (n.href.clone(), (n.note.uid.clone(), std::mem::take(&mut n.note.files))))
                .collect();
            p.notes.retain(|n| n.dirty || n.href.is_empty());
            // Made here before the server kept them, as the tasks: sent now. Those imported from
            // a data file stay on this computer, as its other items do.
            for n in p.notes.iter_mut().filter(|n| n.href.is_empty() && !n.dirty && !n.note.uid.starts_with("pst-")) {
                n.dirty = true;
                unsent = true;
            }
            let mut here: HashSet<String> = p.notes.iter().filter(|n| !n.href.is_empty()).map(|n| n.href.clone()).collect();
            for x in server.iter().filter(|x| !tombstones.contains(&item(&x.href))) {
                if x.href.is_empty() || here.insert(x.href.clone()) {
                    let mut x = x.clone();
                    if let Some((uid, files)) = was.remove(&x.href) {
                        (x.note.uid, x.note.files) = (uid, files);
                    }
                    p.notes.push(x);
                }
            }
        }
        // Tasks (issue #161), as the notes: those stored on the server have their item there and
        // are no longer to send; the server's read again take the place of the rest, those
        // changed here (and those never sent) staying.
        for x in &sync.pushed_tasks {
            // In the list it was stored in (a copy of the same task in another list is another
            // item; Exchange's are in none).
            let mut found = false;
            for t in p.tasks.iter_mut().filter(|t| t.task.uid == x.task.uid && t.list == x.list) {
                t.href = x.href.clone();
                t.etag = x.etag.clone();
                t.dirty &= t.task != x.task;
                found = true;
            }
            // Moved to another list, or deleted, while it was being stored: the item stored is
            // deleted, with the version just stored (the one before is refused, 412); without
            // that, it came back as a task of its own at the next read of that list, Exchange's
            // too (issue #521).
            if !found && !p.tasks.iter().any(|t| !t.href.is_empty() && t.href == x.href) {
                still_to_delete(p, &x.href, &x.etag);
            }
        }
        // CalDAV task lists (issue #201), as calendars are.
        if let Some(lists) = &sync.task_lists {
            merge_task_lists(p, lists, sync, &kept, &refused);
        }
        if let Some(server) = &sync.tasks {
            // One deleted here since this sync read the server (issue #521), its copy read before
            // the deletion went: it came back, not done, until a later sync.
            let tombstones = still_going(p);
            p.tasks.retain(|t| t.dirty || t.href.is_empty());
            // Made here before the server kept them (or while it couldn't be reached): sent now.
            for t in p.tasks.iter_mut().filter(|t| t.href.is_empty() && !t.dirty) {
                t.dirty = true;
                unsent = true;
            }
            let mut here: HashSet<String> = p.tasks.iter().filter(|t| !t.href.is_empty()).map(|t| t.href.clone()).collect();
            for x in server.iter().filter(|x| !tombstones.contains(&item(&x.href))) {
                if x.href.is_empty() || here.insert(x.href.clone()) {
                    p.tasks.push(x.clone());
                }
            }
        }
        for x in &sync.pushed_cards {
            for c in p.cards.iter_mut().filter(|c| c.card.uid == x.card.uid) {
                c.href = x.href.clone();
                c.etag = x.etag.clone();
                c.book = x.book.clone();
                c.dirty &= c.card != x.card;
            }
        }
        if let Some(server) = &sync.calendars {
            // The calendar on this computer goes once the server has calendars, unless it holds
            // events (they stay there), or none of the server's can be written to (issue #61).
            let keep_local = server.iter().all(|c| c.read_only) || p.events.iter().chain(&p.twins).any(|e| e.calendar == LOCAL);
            let mut list: Vec<mailcraft_model::pim::CalendarInfo> = server.clone();
            if keep_local && let Some(l) = p.calendars.iter().find(|c| c.id == LOCAL) {
                list.push(l.clone());
            }
            // Calendars subscribed to by their links aren't the server's: they stay (issue #7).
            list.extend(p.calendars.iter().filter(|c| mailcraft_model::pim::is_web_calendar(&c.id)).cloned());
            // So do those of people opened since this sync began, read on their own (issue
            // #208): it doesn't know of them, and they went until the next one.
            let on_list: HashSet<String> = list.iter().map(|c| c.id.clone()).collect();
            list.extend(p.calendars.iter().filter(|c| !on_list.contains(&c.id) && opened_by_hand(&p.shared, &c.id)).cloned());
            let listed: HashSet<String> = list.iter().map(|c| c.id.clone()).collect();
            p.events.retain(|e| e.calendar == LOCAL || listed.contains(&e.calendar) || e.dirty);
            p.twins.retain(|e| e.calendar == LOCAL || listed.contains(&e.calendar));
            // A colour chosen for a calendar that's gone goes with it (issue #337).
            p.chosen_colors.retain(|id, _| listed.contains(id));
            // The user's own copy of a meeting comes before a colleague's: SOGo lists the
            // calendars the user subscribed to in their home, and a meeting both are in is in
            // both, under one uid (a real Mailcow, issue #30). Taken one for the other, the
            // user's copy (the one to answer in) was gone. Their own calendars are read first,
            // so a copy gone from them doesn't keep the colleague's out.
            let web = |e: &StoredEvent| mailcraft_model::pim::is_web_calendar(&e.calendar);
            // A colleague's is one listed as theirs, or one of the server's the user may only
            // read (a server that doesn't say whose it is), as where an invitation is put takes
            // it (`Pim::is_theirs`): taken out there, it would come back here.
            // Where one calendar is the user's before the others (Google's), all the others are so.
            let theirs = |c: &mailcraft_model::pim::CalendarInfo| {
                let after = sync.own_calendar.as_ref().is_some_and(|own| *own != c.id && c.id != LOCAL);
                (c.foreign || c.read_only || after) && !mailcraft_model::pim::is_web_calendar(&c.id)
            };
            let foreign_ids: HashSet<&str> = list.iter().filter(|c| theirs(c)).map(|c| c.id.as_str()).collect();
            let foreign = |id: &str| foreign_ids.contains(id);
            let mine = |e: &StoredEvent| !foreign(&e.calendar) && !web(e);
            let part = |e: &StoredEvent| (e.event.uid.clone(), e.event.recurrence_id);
            // An event with no guests in another of the calendars too (a holiday list put in
            // several, issue #569) shows in each: its other copies are kept apart, as what's done
            // to an event is done to the one copy. A meeting's other copy is a guest's: not shown.
            let twin = |e: &StoredEvent| e.event.attendees.is_empty() && !e.dirty && !e.href.is_empty();
            let events = as_kept(&p.events, &sync.events);
            // Deleted here since this sync read the server (issue #317): its copy, read before
            // the deletion went, isn't taken in; the deletion goes with the next sync. It came
            // back until a later one.
            let tombstones = still_going(p);
            let mut order: Vec<&String> = sync.synced_calendars.iter().collect();
            order.sort_by_key(|c| foreign(c));
            for cal in order {
                p.events.retain(|e| &e.calendar != cal || e.dirty || e.href.is_empty() || kept.contains(e.href.as_str()));
                // (One unchanged there isn't sent again: it stays, as the events do.)
                p.twins.retain(|e| &e.calendar != cal || kept.contains(e.href.as_str()));
                // The user's own copies of each part, and the uids changed here (they stay as
                // they are), as they are now: the calendars before this one are merged.
                let own: HashSet<(String, Option<i64>)> = p.events.iter().chain(events.iter()).filter(|e| mine(e)).map(part).collect();
                let changed_here: HashSet<&str> =
                    p.events.iter().filter(|e| e.dirty && !renamed.contains(&e.event.uid)).map(|e| e.event.uid.as_str()).collect();
                // What the server sent for this calendar takes the place of what's here of the
                // same part (the last it sent of one, if it sent one twice).
                let mut taken: Vec<&StoredEvent> = Vec::new();
                let mut parts: HashSet<(String, Option<i64>)> = HashSet::new();
                for x in events.iter().filter(|x| &x.calendar == cal && !tombstones.contains(&item(&x.href))).rev() {
                    if foreign(&x.calendar) && own.contains(&part(x)) {
                        p.twins.extend(twin(x).then(|| x.clone()));
                        continue;
                    }
                    if !changed_here.contains(x.event.uid.as_str()) && parts.insert(part(x)) {
                        taken.push(x);
                    }
                }
                let stays = |e: &StoredEvent| web(e) || e.dirty || !parts.contains(&part(e));
                p.twins.extend(p.events.iter().filter(|e| !stays(e) && &e.calendar != cal && twin(e)).cloned());
                p.events.retain(stays);
                p.events.extend(taken.into_iter().rev().cloned());
            }
            // A colleague's copy read before the user's own came (or was put here) goes now.
            let own_uids: std::collections::HashSet<String> = p.events.iter().filter(|e| mine(e)).map(|e| e.event.uid.clone()).collect();
            let stays = |e: &StoredEvent| !(foreign(&e.calendar) && own_uids.contains(&e.event.uid));
            p.twins.extend(p.events.iter().filter(|e| !stays(e) && twin(e)).cloned());
            p.events.retain(stays);
            // One whose other copy went (its calendar closed, say) is the event now.
            super::series::settle_copies(p);
            p.calendars = list;
        }
        if let Some(server) = &sync.books {
            // As the calendar: a Nextcloud user who never opened its web page has only its
            // read-only address books (the organisation's accounts, those recently contacted), and
            // new contacts had nowhere to go (issue #61).
            let keep_local = server.iter().all(|b| b.read_only) || p.cards.iter().any(|c| c.book == LOCAL);
            let mut list: Vec<mailcraft_model::pim::BookInfo> = server.clone();
            if keep_local && let Some(l) = p.books.iter().find(|b| b.id == LOCAL) {
                list.push(l.clone());
            }
            let listed: HashSet<String> = list.iter().map(|b| b.id.clone()).collect();
            p.cards.retain(|c| c.book == LOCAL || listed.contains(&c.book) || c.dirty);
            // As the events: one still to be deleted on the server isn't taken in.
            let tombstones = still_going(p);
            for book in &sync.synced_books {
                p.cards.retain(|c| &c.book != book || c.dirty || c.href.is_empty() || kept.contains(c.href.as_str()));
                // As the events: what the server sent takes the place of the same contact
                // here, unless it was changed here (the last it sent of one).
                let changed_here: HashSet<&str> = p.cards.iter().filter(|c| c.dirty).map(|c| c.card.uid.as_str()).collect();
                let mut taken: Vec<&StoredCard> = Vec::new();
                let mut uids: HashSet<&str> = HashSet::new();
                for x in sync.cards.iter().filter(|x| &x.book == book && !tombstones.contains(&item(&x.href))).rev() {
                    if !changed_here.contains(x.card.uid.as_str()) && uids.insert(x.card.uid.as_str()) {
                        taken.push(x);
                    }
                }
                p.cards.retain(|c| !uids.contains(c.card.uid.as_str()));
                p.cards.extend(taken.into_iter().rev().cloned());
            }
            p.books = list;
        }
        p.ensure_defaults();
        for e in sync.errors.iter().take(3) {
            self.notice(format!("calendars, contacts and tasks: {e}"), true);
        }
        self.save_pim(account);
        // Tasks kept here alone go to the server's default task list, as Exchange's go to its
        // Tasks folder (issue #201).
        let p = self.pim_mut(account);
        if let Some(to) = p.default_task_list().map(|l| l.id.clone()) {
            for t in p.tasks.iter_mut().filter(|t| t.list.is_empty() && t.href.is_empty()) {
                t.list = to.clone();
                t.dirty = true;
                unsent = true;
            }
            self.save_pim(account);
        }
        // Tasks made before the server kept them go there now, not at the next pass.
        if unsent {
            self.after_pim_change(account, true);
        }
        // Meeting messages waiting for the server (see `invite::notices`), and answered
        // invitations waiting to go out of the way.
        self.after_dav_sync(account);
        self.tidy_after_sync(account, sync);
        // Invitations put on this computer meanwhile move to the server's calendar, those held
        // go in (issue #30).
        self.calendars_found(account, &answered);
        // Answers given before the server's copy of their meeting was here (issue #385), once the
        // calendar it goes to was read: not on what a pass sends before it reads, nor a pass
        // that read other things.
        let own = self.pim.get(account).and_then(|p| p.server_calendar()).map(|c| c.id.clone());
        if !sync.sent_only && own.is_some_and(|id| sync.synced_calendars.contains(&id) || sync.unchanged_calendars.contains(&id)) {
            self.give_awaited(account);
        }
        // Groups opened as someone's calendar: their people's instead (issue #320).
        self.open_found_groups(account, &sync.groups);
    }
}

impl Session {
    /// The calendars of people just opened, read on their own (issue #208): theirs taken in as
    /// a whole sync takes them, everything else left as it is. One closed again meanwhile isn't
    /// brought back; an event changed here stays.
    fn apply_people(&mut self, account: &str, sync: &mailcraft_model::pim::DavSync) {
        let p = self.pim_mut(account);
        let open = p.shared.clone();
        for c in sync.calendars.iter().flatten().filter(|c| opened_by_hand(&open, &c.id)) {
            match p.calendars.iter_mut().find(|x| x.id == c.id) {
                Some(x) => *x = c.clone(),
                None => p.calendars.push(c.clone()),
            }
        }
        for id in sync.synced_calendars.iter().filter(|id| opened_by_hand(&open, id)) {
            let changed_here: HashSet<(String, Option<i64>)> =
                p.events.iter().filter(|e| &e.calendar == id && e.dirty).map(|e| (e.event.uid.clone(), e.event.recurrence_id)).collect();
            p.events.retain(|e| &e.calendar != id || e.dirty);
            let theirs = sync.events.iter().filter(|e| &e.calendar == id && !changed_here.contains(&(e.event.uid.clone(), e.event.recurrence_id)));
            p.events.extend(theirs.cloned());
        }
        for e in sync.errors.iter().take(3) {
            self.notice(format!("calendars and contacts: {e}"), true);
        }
        self.save_pim(account);
        // Groups opened as someone's calendar: their people's instead (issue #320).
        self.open_found_groups(account, &sync.groups);
    }
}

/// The item at `href`, however its address is written: MailCraft stores an event at
/// `…/id@mailcraft.ics`, and a server may list it as `…/id%40mailcraft.ics` (Radicale). Its parts,
/// so an encoded slash isn't one between folders.
fn item(href: &str) -> Vec<Vec<u8>> {
    href.split('/').map(mailcraft_model::mailto::percent_decode_bytes).collect()
}

/// The items deleted here and still to go from the server ([`item`]).
fn still_going(p: &Pim) -> HashSet<Vec<Vec<u8>>> {
    p.deleted.iter().map(|t| item(&t.href)).collect()
}

/// The item `href` a sync just stored, deleted here meanwhile: deleted on the server by the next
/// one, with the version just stored (`etag`; the one before is refused).
fn still_to_delete(p: &mut mailcraft_model::pim::Pim, href: &str, etag: &str) {
    if href.is_empty() {
        return;
    }
    match p.deleted.iter_mut().find(|g| g.href == href) {
        Some(g) => g.etag = etag.to_string(),
        None => p.deleted.push(mailcraft_model::pim::Tombstone { href: href.into(), etag: etag.into(), ..Default::default() }),
    }
}

/// What a sync found of the CalDAV task lists (issue #201), merged as calendars' events are:
/// the lists as the server has them; for each read in full, the server's tasks in place of
/// what's here, unless changed here (and sent next time); a task the server refused for good
/// gives way to its copy. One changed here in a list that's gone goes to the default list.
fn merge_task_lists(
    p: &mut mailcraft_model::pim::Pim,
    lists: &[mailcraft_model::pim::TaskList],
    sync: &mailcraft_model::pim::DavSync,
    kept: &HashSet<&str>,
    refused: &HashSet<&str>,
) {
    // Not one moved to another list since: it has no item there yet, and is still to be made.
    for t in p.tasks.iter_mut().filter(|t| !t.list.is_empty() && !t.href.is_empty() && refused.contains(t.task.uid.as_str())) {
        t.dirty = false;
    }
    let listed: HashSet<&str> = lists.iter().map(|l| l.id.as_str()).collect();
    p.tasks.retain(|t| t.list.is_empty() || listed.contains(t.list.as_str()) || t.dirty);
    p.task_lists = lists.to_vec();
    let fallback = p.default_task_list().map(|l| l.id.clone()).unwrap_or_default();
    for t in p.tasks.iter_mut().filter(|t| !t.list.is_empty() && !listed.contains(t.list.as_str())) {
        t.list = fallback.clone();
        t.href.clear();
        t.etag.clear();
    }
    let tombstones: HashSet<&str> = p.deleted.iter().map(|t| t.href.as_str()).collect();
    for list in &sync.synced_task_lists {
        // Changed here and not yet stored, though the server has it in this list (stored by a
        // sync taken in after this one began): its item there, to send the change over it.
        for t in p.tasks.iter_mut().filter(|t| &t.list == list && t.dirty && t.href.is_empty()) {
            if let Some(x) = sync.list_tasks.iter().find(|x| &x.list == list && x.task.uid == t.task.uid) {
                t.href = x.href.clone();
                t.etag = x.etag.clone();
            }
        }
        p.tasks.retain(|t| &t.list != list || t.dirty || t.href.is_empty() || kept.contains(t.href.as_str()));
        // Changed here in this list: a copy of the same task in another list is another item.
        let changed_here: HashSet<String> = p.tasks.iter().filter(|t| t.dirty && &t.list == list).map(|t| t.task.uid.clone()).collect();
        let mut taken: Vec<&mailcraft_model::pim::StoredTask> = Vec::new();
        let mut uids: HashSet<&str> = HashSet::new();
        for x in sync.list_tasks.iter().filter(|x| &x.list == list && !tombstones.contains(x.href.as_str())).rev() {
            if !changed_here.contains(&x.task.uid) && uids.insert(x.task.uid.as_str()) {
                taken.push(x);
            }
        }
        p.tasks.retain(|t| !(&t.list == list && uids.contains(t.task.uid.as_str())));
        p.tasks.extend(taken.into_iter().rev().cloned());
    }
}

/// Whether a calendar is that of someone opened here by hand (Open shared calendar, a calendar
/// group), still open.
fn opened_by_hand(shared: &[String], calendar: &str) -> bool {
    mailcraft_model::pim::shared_calendar_owner(calendar).is_some_and(|e| shared.iter().any(|s| s == e))
}

/// The events a server sent, each under the uid kept here for it. A meeting's uid is kept as
/// its organizer wrote it, and a server stores it without the characters a line can't hold
/// (`ical::stored_uid`): its copy is that meeting's, not another one beside it, and an answer
/// still names the uid the organizer looks for. Nearly always the server's, as they are.
fn as_kept<'a>(here: &[StoredEvent], server: &'a [StoredEvent]) -> std::borrow::Cow<'a, [StoredEvent]> {
    let odd = |uid: &str| uid.contains(|c| !ical::allowed(c));
    let kept: std::collections::HashMap<String, &str> =
        here.iter().filter(|e| odd(&e.event.uid)).map(|e| (ical::stored_uid(&e.event.uid), e.event.uid.as_str())).collect();
    if kept.is_empty() {
        return std::borrow::Cow::Borrowed(server);
    }
    let mut server = server.to_vec();
    for e in &mut server {
        if let Some(uid) = kept.get(&e.event.uid) {
            e.event.uid = (*uid).to_string();
        }
    }
    std::borrow::Cow::Owned(server)
}

/// A series just stored that the server names by a uid of its own (Exchange does): its changed
/// occurrences still to send take that uid, as they go to the server by their series. Under the
/// old one they had none any more, and were never sent (found testing issue #506 on grommunio).
/// The uids taken, of series that have nothing else to send.
fn occurrences_follow(p: &mut mailcraft_model::pim::Pim, server: &[StoredEvent]) -> HashSet<String> {
    let waiting = |e: &StoredEvent| e.dirty && e.href.is_empty() && e.event.recurrence_id.is_some() && e.calendar != LOCAL;
    let old: HashSet<&str> = p.events.iter().filter(|e| waiting(e)).map(|e| e.event.uid.as_str()).collect();
    let mut renamed = HashSet::new();
    if old.is_empty() {
        return renamed;
    }
    let series = |e: &&StoredEvent| e.event.recurrence_id.is_none() && !e.href.is_empty() && !e.event.uid.is_empty();
    let theirs: std::collections::HashMap<&str, &str> = server.iter().filter(series).map(|e| (e.href.as_str(), e.event.uid.as_str())).collect();
    // The old uid and the calendar: the new uid.
    let mut to: std::collections::HashMap<(String, String), String> = std::collections::HashMap::new();
    for e in p.events.iter().filter(series).filter(|e| !e.dirty && old.contains(e.event.uid.as_str())) {
        if let Some(uid) = theirs.get(e.href.as_str()).filter(|uid| **uid != e.event.uid) {
            to.insert((e.event.uid.clone(), e.calendar.clone()), (*uid).to_string());
        }
    }
    if to.is_empty() {
        return renamed;
    }
    for e in &mut p.events {
        if let Some(uid) = to.get(&(e.event.uid.clone(), e.calendar.clone())) {
            e.event.uid.clone_from(uid);
            renamed.insert(uid.clone());
        }
    }
    renamed
}
