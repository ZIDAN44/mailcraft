//! An account's calendar on this computer and its calendars on the server (issue #30): which
//! one new events and invitations go to (the Default calendar), moving what was kept on this
//! computer before the server's were found, and moving an event to another of the account's
//! calendars (issue #279).

use mailcraft_model::pim::{CalendarInfo, LOCAL, is_server_calendar};

use super::*;

/// Events on this computer that could go to the account's calendar on its server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalEvents {
    /// How many (a series with its changed occurrences counts once).
    pub count: usize,
    /// Where they'd go.
    pub calendar: CalendarInfo,
}

/// What moving an account's events on this computer to its server would do
/// ([`Session::local_move`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalMove {
    pub account: String,
    /// Where they'd go.
    pub calendar: CalendarInfo,
    /// The events moved (a series with its changed occurrences is one).
    pub uids: Vec<String>,
    /// How many stay, the server having them already.
    pub kept: usize,
}

/// How to show a calendar that can't be read the way its account is connected (issue #420).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarWay {
    /// Outlook.com or Microsoft 365 over IMAP, whose sign-in is for mail alone: Microsoft Graph.
    Graph,
    /// Gmail with an app password, which Google takes for mail alone: the calendar's private
    /// address, subscribed to.
    PrivateAddress,
}

impl Session {
    /// The way to show `account`'s calendar, when it can't be read as the account is connected:
    /// the calendar was empty, and nothing said why. `None` once it's shown, or the user hid this
    /// ([`Session::keep_local_events`]).
    pub fn calendar_way(&self, account: &str) -> Option<CalendarWay> {
        let a = self.account(account).filter(|a| !a.is_local() && !a.config.is_calendar_only())?;
        let c = &a.config;
        if c.dav.is_some() || self.pim.get(account).is_some_and(|p| p.keep_here || p.calendars.iter().any(|x| is_server_calendar(&x.id))) {
            return None;
        }
        if self.can_use_graph(account) {
            return Some(CalendarWay::Graph);
        }
        // In its private address, Google names the calendar by the account's own.
        let name = format!("/{}/", c.email.trim().to_lowercase().replace('@', "%40"));
        let shown = |url: &str| {
            let url = url.to_lowercase().replace('@', "%40");
            url.starts_with("https://calendar.google.com/") && url.contains(&name)
        };
        let google = c.oauth.is_none() && c.ews.is_none() && c.jmap.is_none() && mailcraft_model::google_mail(&c.email, &c.imap.host);
        (google && !self.pim.values().flat_map(|p| &p.subscribed).any(|w| shown(&w.url))).then_some(CalendarWay::PrivateAddress)
    }

    /// The events on an account's calendar on this computer that could move to its calendar on
    /// the server, offered as "Move N events to …" until they're moved or the user keeps them
    /// here.
    pub fn local_events(&self, account: &str) -> Option<LocalEvents> {
        if self.account(account).is_none_or(AccountState::is_local) {
            return None;
        }
        let p = self.pim.get(account)?;
        if p.keep_here {
            return None;
        }
        let calendar = p.server_calendar()?.clone();
        let mut uids: Vec<&str> = p.events.iter().filter(|e| e.calendar == LOCAL).map(|e| e.event.uid.as_str()).collect();
        uids.sort_unstable();
        uids.dedup();
        (!uids.is_empty()).then_some(LocalEvents { count: uids.len(), calendar })
    }

    /// What [`Session::move_local_events`] would move, and where to.
    pub fn local_move(&self, account: Option<&str>, calendar: Option<&str>) -> Result<LocalMove, CmdError> {
        let account = self.account_or_shown(account)?;
        if self.account(&account).is_some_and(AccountState::is_local) {
            return Err(CmdError::Disabled("this account's calendar is on this computer only".into()));
        }
        let none = mailcraft_model::pim::Pim::default();
        let p = self.pim.get(&account).unwrap_or(&none);
        let target = match calendar.map(str::trim).filter(|c| !c.is_empty()) {
            Some(c) => super::calendar_named(p, c)?.ok_or_else(|| CmdError::Params(format!("no calendar `{c}`")))?,
            None => p.server_calendar().ok_or_else(|| CmdError::Disabled("this account has no calendar on its server yet".into()))?,
        };
        if !is_server_calendar(&target.id) || target.read_only {
            return Err(CmdError::Params(format!("`{}` isn't a calendar on the server that can be added to", target.name)));
        }
        let target = target.clone();
        let mut uids: Vec<String> = p.events.iter().filter(|e| e.calendar == LOCAL).map(|e| e.event.uid.clone()).collect();
        uids.sort_unstable();
        uids.dedup();
        let all = uids.len();
        // Already in one of the user's own (not in a colleague's calendar listed with them).
        let own = p.own_server_calendars();
        uids.retain(|uid| !p.events.iter().any(|e| e.event.uid == *uid && own.contains(&e.calendar)));
        let kept = all.saturating_sub(uids.len());
        Ok(LocalMove { account, calendar: target, uids, kept })
    }

    /// The meetings among what's moved that have guests other than the user: each one's title,
    /// start and guests' addresses (every occurrence's, changed on its own or not).
    pub fn local_move_meetings(&self, m: &LocalMove) -> Vec<(String, i64, Vec<String>)> {
        let mine = self.my_addresses();
        let Some(p) = self.pim.get(&m.account) else { return Vec::new() };
        let meeting = |uid: &String| {
            let parts: Vec<_> = p.events.iter().filter(|e| e.event.uid == *uid && e.calendar == LOCAL).collect();
            let first = parts.iter().find(|e| e.event.recurrence_id.is_none()).or(parts.first())?;
            let mut guests: Vec<String> = Vec::new();
            for a in parts.iter().flat_map(|e| &e.event.attendees) {
                let email = a.email.trim().to_ascii_lowercase();
                if !mine.contains(&email) && !guests.contains(&email) {
                    guests.push(email);
                }
            }
            (!guests.is_empty()).then(|| (first.event.summary.clone(), first.event.start, guests))
        };
        m.uids.iter().filter_map(meeting).collect()
    }

    /// Move the events on an account's calendar on this computer to one of its calendars on the
    /// server (the default one unless told), to be stored there at the next sync. One the server
    /// has already (the same uid) stays here, not to be doubled.
    pub fn move_local_events(&mut self, account: Option<&str>, calendar: Option<&str>) -> CmdResult {
        let LocalMove { account, calendar: target, uids, kept } = self.local_move(account, calendar)?;
        let moved = uids.len();
        let p = self.pim_mut(&account);
        for uid in uids {
            for e in p.events.iter_mut().filter(|e| e.event.uid == uid && e.calendar == LOCAL) {
                e.calendar = target.id.clone();
                e.href.clear();
                e.etag.clear();
                e.dirty = true;
            }
        }
        let left: Vec<String> = p.events.iter().filter(|e| e.calendar == LOCAL).map(|e| e.event.uid.clone()).collect();
        p.placed.retain(|u| left.contains(u));
        crate::session::invite::drop_empty_local(p);
        self.after_pim_change(&account, moved > 0);
        Ok(serde_json::json!({"account": account, "calendar": target.id, "moved": moved, "kept": kept}))
    }

    /// Move an event, a series with its changed occurrences, to another calendar of its account
    /// (`calendar`: its id or name; issue #279). On the server it's moved there at the next sync
    /// (a WebDAV MOVE, which tells no guest or organizer anything), or stored there if it's on
    /// this computer; one taken off the server to this computer is deleted there, and so a
    /// meeting isn't, as its guests or organizer would hear of it. Exchange's calendars aren't
    /// moved between yet.
    pub fn move_event_to(&mut self, uid: &str, calendar: &str) -> CmdResult {
        let (account, from) =
            self.find_event(uid).map(|(a, e)| (a.to_string(), e.calendar.clone())).ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?;
        let p = self.pim_mut(&account);
        let to = super::calendar_named(p, calendar)?.ok_or_else(|| CmdError::Params(format!("no calendar `{calendar}`")))?.clone();
        if to.id == from {
            return Ok(serde_json::json!({"uid": uid, "account": account, "calendar": to.id, "moved": false}));
        }
        // Each a calendar of the account's own (on this computer, or its server's), that can be
        // changed: not one subscribed to by its link, nor a colleague's opened by their address.
        let usable = |id: &str| id == LOCAL || is_server_calendar(id);
        let read_only = |id: &str| p.calendars.iter().any(|c| c.id == id && c.read_only);
        if !usable(&to.id) || to.read_only {
            return Err(CmdError::Params(format!("`{}` can't be added to", to.name)));
        }
        if !usable(&from) || read_only(&from) {
            return Err(CmdError::Params("this event's calendar can't be changed".into()));
        }
        let caldav = p.caldav_home.as_deref().is_some_and(|h| !h.is_empty());
        if !caldav && (is_server_calendar(&to.id) || is_server_calendar(&from)) {
            return Err(CmdError::Disabled("moving an event to another calendar isn't done on this account's server yet".into()));
        }
        let parts: Vec<StoredEvent> = p.events.iter().filter(|e| e.event.uid == uid && e.calendar == from).cloned().collect();
        if parts.iter().any(|e| mailcraft_model::ical::details_hidden(&e.event)) {
            return Err(CmdError::Params("only this event's time can be seen: it can't be moved".into()));
        }
        if to.id == LOCAL && parts.iter().any(|e| !e.href.is_empty() && !e.event.attendees.is_empty()) {
            return Err(CmdError::Params("a meeting stays on the server: deleted there, its guests or organizer would be told".into()));
        }
        // Off the server: deleted there.
        let remote = if to.id == LOCAL { super::invite::delete_items(p, &parts) } else { true };
        for e in p.events.iter_mut().filter(|e| e.event.uid == uid && e.calendar == from) {
            e.calendar = to.id.clone();
            if to.id == LOCAL || from == LOCAL {
                e.href.clear();
                e.etag.clear();
            }
            // Kept where it's stored on the server, to be moved from there.
            e.dirty = to.id != LOCAL;
        }
        p.placed.retain(|u| u != uid || to.id == LOCAL);
        self.after_pim_change(&account, remote);
        Ok(serde_json::json!({"uid": uid, "account": account, "calendar": to.id, "moved": true}))
    }

    /// Keep an account's calendar on this computer as it is: moving its events isn't offered
    /// again.
    pub fn keep_local_events(&mut self, account: Option<&str>) -> CmdResult {
        let account = self.account_or_shown(account)?;
        self.pim_mut(&account).keep_here = true;
        self.save_pim(&account);
        Ok(serde_json::json!({"account": account}))
    }

    /// The calendar an account's new events and invitations go to (Default calendar); empty
    /// for the one MailCraft picks (the account's own on its server).
    pub fn set_default_calendar(&mut self, account: Option<&str>, calendar: &str) -> CmdResult {
        let account = self.account_or_shown(account)?;
        let calendar = calendar.trim();
        let p = self.pim_mut(&account);
        if calendar.is_empty() {
            p.chosen_calendar = None;
        } else {
            let c = super::calendar_named(p, calendar)?.ok_or_else(|| CmdError::Params(format!("no calendar `{calendar}`")))?;
            if c.read_only || mailcraft_model::pim::is_web_calendar(&c.id) {
                return Err(CmdError::Params(format!("`{}` can't be added to", c.name)));
            }
            // Only one of the account's own on its server, as the calendar pane offers: what's
            // put on this computer moves to the server's once it's found, so choosing it here
            // wouldn't hold, and someone else's calendar isn't one to fill unasked.
            if !is_server_calendar(&c.id) {
                return Err(CmdError::Params(format!("`{}` isn't one of the account's calendars on its server", c.name)));
            }
            p.chosen_calendar = Some(c.id.clone());
        }
        let chosen = p.default_calendar().map(|c| c.id.clone());
        self.save_pim(&account);
        Ok(serde_json::json!({"account": account, "calendar": chosen}))
    }
}

/// The calendar and address book a mail account has on this computer when its server keeps
/// neither (issue #496): with an account beside it that does keep them on its server, an empty
/// one is only one more row. Whatever is put in it lists it again.
impl Session {
    /// Whether `account` has no calendar but an empty one on this computer, while another has
    /// its own on a server (or it's at a server of contacts alone, beside another account).
    pub(crate) fn unused_calendar(&self, account: &str) -> bool {
        self.prefs.hide_empty_local
            && self.pim.get(account).is_some_and(|p| matches!(&p.calendars[..], [c] if c.id == LOCAL) && p.events.is_empty() && p.tasks.is_empty())
            && (self.at_dav_server(account) || self.pim.iter().any(|(a, p)| a != account && !p.own_server_calendars().is_empty()))
    }

    /// As [`Session::unused_calendar`], for its address book.
    fn unused_book(&self, account: &str) -> bool {
        self.prefs.hide_empty_local
            && self.pim.get(account).is_some_and(|p| matches!(&p.books[..], [b] if b.id == LOCAL) && p.cards.is_empty())
            && (self.at_dav_server(account) || self.pim.iter().any(|(a, p)| a != account && own_server_book(p)))
    }

    /// Whether `account` is a calendars and contacts one whose server was looked at, with a mail
    /// account beside it (whose own is listed when no server keeps one): what its server doesn't
    /// keep, it wasn't added for.
    fn at_dav_server(&self, account: &str) -> bool {
        self.account(account).is_some_and(|a| a.config.is_calendar_only())
            && self.pim.get(account).is_some_and(|p| p.dav_checked.is_some())
            && self.accounts.iter().any(|a| !a.config.is_calendar_only() && self.pim.contains_key(&a.config.id))
    }

    /// Each account's address books listed, in the accounts' order.
    pub fn listed_books(&self) -> impl Iterator<Item = (&AccountState, &mailcraft_model::pim::BookInfo)> {
        self.accounts
            .iter()
            .filter(|a| !self.unused_book(&a.config.id))
            .filter_map(|a| self.pim.get(&a.config.id).map(|p| (a, p)))
            .flat_map(|(a, p)| p.books.iter().map(move |b| (a, b)))
    }

    /// The account a contact the user makes without choosing one goes to: `account`, unless its
    /// address book isn't listed; then the first that keeps its own on a server. An AI agent's
    /// goes where it was allowed to.
    pub(crate) fn account_for_contact(&self, account: String) -> String {
        if self.for_agent.get() || !self.unused_book(&account) {
            return account;
        }
        let home = self.accounts.iter().map(|a| &a.config.id).find(|a| self.pim.get(*a).is_some_and(own_server_book));
        home.cloned().unwrap_or(account)
    }
}

/// Whether new contacts of the account go to an address book on its server.
fn own_server_book(p: &mailcraft_model::pim::Pim) -> bool {
    p.default_book().is_some_and(|b| b.id != LOCAL)
}
