//! The meeting rooms and equipment an account's server lists (issue #293), as Outlook's Room
//! Finder lists Exchange's: asked for when a meeting's form wants them, kept as the directory's
//! searches are ([`FOUND_FOR`] seconds, [`NONE_FOR`] for none or a failure). A room is invited as
//! a guest the server answers for (`CUTYPE=ROOM`), its free/busy times asked for as a person's.

use mailcraft_model::pim::rooms::Room;

use super::*;

/// An answer not come in this long (the account gone, a lost job): asked again.
const WAIT_MAX: i64 = 120;

/// What one account's server listed of its rooms.
#[derive(Clone, Debug, Default)]
pub struct RoomsKnown {
    pub rooms: Vec<Room>,
    pub error: Option<String>,
    /// When it answered (`None` while it's being asked), and when it was asked.
    pub at: Option<i64>,
    asked: i64,
}

/// What's known of an account's rooms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomsState<'a> {
    /// Asked for, not come yet.
    Asking,
    Known(&'a [Room]),
    /// None could be had: why.
    Failed(&'a str),
}

impl Session {
    /// Whether `account`'s server can list rooms to invite: Exchange on premises (EWS), and a
    /// calendar server that schedules (a room answers its invitations itself there). Exchange
    /// Online lists them only to an app allowed to read its places, which MailCraft isn't.
    pub fn lists_rooms(&self, account: &str) -> bool {
        let Some(a) = self.account(account) else { return false };
        a.config.ews.is_some()
            || (a.config.graph.is_none()
                && self.pim.get(account).is_some_and(|p| p.auto_schedule && p.caldav_home.as_deref().is_some_and(|h| !h.is_empty())))
    }

    /// Ask `account`'s server for its rooms, unless what it said is fresh or it's being asked.
    pub fn want_rooms(&mut self, account: &str) {
        if !self.lists_rooms(account) {
            return;
        }
        let now = self.clock.now;
        let fresh = self.directory.rooms.get(account).is_some_and(|k| match k.at {
            None => now < k.asked.saturating_add(WAIT_MAX),
            Some(at) => now - at < if k.error.is_some() || k.rooms.is_empty() { NONE_FOR } else { FOUND_FOR },
        });
        if fresh {
            return;
        }
        let k = self.directory.rooms.entry(account.to_string()).or_default();
        // What was listed stays shown while it's asked again.
        k.at = None;
        k.asked = now;
        self.jobs.push(Job::FindRooms { account: account.to_string() });
    }

    /// What's known of `account`'s rooms.
    pub fn rooms_of(&self, account: &str) -> RoomsState<'_> {
        match self.directory.rooms.get(account) {
            Some(k) if k.at.is_some() => match &k.error {
                Some(e) => RoomsState::Failed(e),
                None => RoomsState::Known(&k.rooms),
            },
            Some(k) if !k.rooms.is_empty() => RoomsState::Known(&k.rooms),
            _ => RoomsState::Asking,
        }
    }

    /// The kind (`ROOM`, `RESOURCE`) of a room or equipment some account's server listed at
    /// `email`; `None` for anyone else.
    pub fn room_kind(&self, email: &str) -> Option<&str> {
        let email = email.trim();
        self.directory.rooms.values().flat_map(|k| k.rooms.iter()).find(|r| r.email.eq_ignore_ascii_case(email)).map(|r| r.cutype.as_str())
    }

    /// The rooms `account`'s server listed came in, or why they didn't: kept (a failure keeps
    /// those listed before, as the directory's searches do, but says why).
    pub(crate) fn rooms_answered(&mut self, account: &str, rooms: Vec<Room>, error: Option<String>) {
        let k = self.directory.rooms.entry(account.to_string()).or_default();
        if error.is_none() {
            k.rooms = mailcraft_model::pim::rooms::tidy(rooms);
        }
        k.error = error;
        k.at = Some(self.clock.now);
        self.directory.rev = self.directory.rev.wrapping_add(1);
    }
}
