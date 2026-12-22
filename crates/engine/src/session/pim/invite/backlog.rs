//! Invitations already in the Inbox when an account comes (issue #237): its first look at the
//! Inbox takes nothing in as arriving, so meetings waiting for an answer there never reached the
//! calendar. They're found when asked (offered, not done unasked: one the user deleted from the
//! calendar on purpose can't be told apart): meetings still to come, not in the calendar, not
//! called off by a later message, not answered already (the user's answer in Sent), each in its
//! newest version. Those picked go into the calendar unanswered, as an invitation arriving does
//! (issue #20), with no answer sent.

use std::collections::{HashMap, HashSet};

use super::*;

/// How far back the Inbox is looked through, and at most how many of its messages.
const LOOK_BACK: i64 = 180 * 86_400;
const MAX_LOOKED: usize = 2_000;
/// The most messages asked for at once to be read (their text not on this computer yet).
const MAX_FETCH: usize = 200;

/// An invitation waiting in the Inbox, not in the calendar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingInvite {
    pub key: MessageKey,
    pub uid: String,
    pub summary: String,
    pub start: i64,
    pub end: i64,
    pub organizer: String,
}

/// A look through the Inboxes for invitations waiting ([`Session::search_waiting`]), going on a
/// step at a time.
#[derive(Clone, Debug, Default)]
pub struct WaitingSearch {
    accounts: Vec<AccountLook>,
    /// The messages asked for, to read them, and how many of them since the last look again.
    asked: HashSet<MessageKey>,
    asking: usize,
    /// How many messages there are to look at in all.
    total: usize,
}

/// One account's part of it.
#[derive(Clone, Debug, Default)]
struct AccountLook {
    /// Its messages still to look at, the next one last.
    left: Vec<(Mail, MessageKey)>,
    /// Those of the Inbox not on this computer yet.
    unread: Vec<MessageKey>,
    /// The meetings answered, those the Inbox invites to (each in its newest version, with its
    /// message), and those called off, by the newest version that was.
    answered: HashSet<String>,
    requests: HashMap<String, (CalEvent, MessageKey)>,
    cancels: HashMap<String, u32>,
}

/// Which folder a message looked at is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mail {
    Sent,
    Inbox,
}

impl WaitingSearch {
    /// How many messages of the Inboxes aren't on this computer yet, asked for to be read.
    pub fn reading(&self) -> usize {
        self.accounts.iter().map(|a| a.unread.len()).sum()
    }

    /// How far it has come, in thousandths.
    pub fn permille(&self) -> u16 {
        let left: usize = self.accounts.iter().map(|a| a.left.len()).sum();
        let done = self.total.saturating_sub(left).saturating_mul(1000);
        done.checked_div(self.total).and_then(|p| u16::try_from(p).ok()).map_or(1000, |p| p.min(1000))
    }

    /// Whether nothing is left to look at but what's still to be read.
    pub fn looked(&self) -> bool {
        self.accounts.iter().all(|a| a.left.is_empty())
    }

    /// The messages that weren't on this computer, to be looked at again: the rest (Sent among
    /// them) isn't read a second time.
    pub fn look_again(&mut self) {
        self.asking = 0;
        for a in &mut self.accounts {
            a.left.extend(a.unread.drain(..).map(|key| (Mail::Inbox, key)));
        }
        self.total = self.accounts.iter().map(|a| a.left.len()).sum();
    }

    /// The invitations found so far that wait for an answer at `now`, soonest first: to come,
    /// not called off, not answered.
    pub fn found(&self, now: i64) -> Vec<WaitingInvite> {
        let mut found: Vec<WaitingInvite> = self
            .accounts
            .iter()
            .flat_map(|a| a.requests.values().map(move |r| (a, r)))
            .filter(|(a, (e, _))| {
                let to_come = e.end > now || e.rrule.is_some() || !e.rdates.is_empty();
                let called_off = a.cancels.get(&e.uid).is_some_and(|c| *c >= e.sequence);
                to_come && !called_off && !a.answered.contains(&e.uid)
            })
            .map(|(_, (e, key))| WaitingInvite {
                key: key.clone(),
                uid: e.uid.clone(),
                summary: e.summary.clone(),
                start: e.start,
                end: e.end,
                organizer: e.organizer.as_ref().map(|o| if o.name.is_empty() { o.email.clone() } else { o.name.clone() }).unwrap_or_default(),
            })
            .collect();
        found.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.uid.cmp(&b.uid)));
        found
    }
}

impl Session {
    /// The invitations waiting in `account`'s Inbox, soonest first, and how many of its messages
    /// are still to be read for them (asked for now), looked through to the end at once.
    pub fn waiting_invitations(&mut self, account: &str) -> (Vec<WaitingInvite>, usize) {
        let mut search = self.search_waiting(&[account.to_string()]);
        self.look_for_waiting(&mut search, || true);
        (search.found(self.clock.now), search.reading())
    }

    /// Start looking through these accounts' mail for the invitations waiting: nothing is read
    /// yet ([`Session::look_for_waiting`]).
    pub fn search_waiting(&mut self, accounts: &[String]) -> WaitingSearch {
        let mut search = WaitingSearch::default();
        for account in accounts {
            let path = |s: &Session, role| s.account(account).and_then(|a| a.folder(role)).map(|f| f.path.clone());
            let Some(inbox) = path(self, FolderRole::Inbox) else { continue };
            let mut look = AccountLook { left: self.recent_mail(account, &inbox), ..AccountLook::default() };
            // The meetings the user answered already, by their answers in Sent, looked through
            // first (taken from the end): an invitation found is one still waiting.
            if let Some(sent) = path(self, FolderRole::Sent) {
                look.left.extend(self.recent_mail(account, &sent).into_iter().map(|(_, key)| (Mail::Sent, key)));
            }
            search.total += look.left.len();
            search.accounts.push(look);
        }
        search
    }

    /// A folder's newest mail, to be taken from the end: what's known to be a meeting's (issue
    /// #424) first, as its invitations show soonest, then the rest, newest first (mail cached
    /// before that was noted doesn't say).
    fn recent_mail(&mut self, account: &str, folder: &str) -> Vec<(Mail, MessageKey)> {
        let since = self.clock.now.saturating_sub(LOOK_BACK);
        let mut m: Vec<(i64, bool, MessageKey)> = self
            .folder_state(account, folder)
            .messages
            .iter()
            .filter(|m| m.when() >= since && !m.flags.deleted)
            .map(|m| (m.when(), !m.meeting.is_none(), m.key.clone()))
            .collect();
        m.sort_by_key(|(when, ..)| std::cmp::Reverse(*when));
        m.truncate(MAX_LOOKED);
        m.sort_by_key(|(when, meeting, _)| (*meeting, *when));
        m.into_iter().map(|(.., key)| (Mail::Inbox, key)).collect()
    }

    /// Look through more of it, a message at a time while `more` says so (each may be read from
    /// the disk: issue #538, all of them at once froze the window for seconds). Whether any is
    /// left. Messages of the Inbox not on this computer are asked for, a few hundred at a time.
    pub fn look_for_waiting(&mut self, search: &mut WaitingSearch, mut more: impl FnMut() -> bool) -> bool {
        let mine = self.my_addresses();
        for look in &mut search.accounts {
            while let Some((mail, key)) = look.left.last().cloned() {
                if !more() {
                    return true;
                }
                look.left.pop();
                match (self.body_raw(&key), mail) {
                    (Some(raw), Mail::Sent) => self.note_answer(look, &key, raw),
                    (Some(raw), Mail::Inbox) => self.note_invitation(look, &key, raw, &mine),
                    // Sent isn't fetched for this.
                    (None, Mail::Sent) => {}
                    (None, Mail::Inbox) => {
                        if search.asking < MAX_FETCH && search.asked.len() < MAX_LOOKED && search.asked.insert(key.clone()) {
                            search.asking += 1;
                            self.jobs.push(Job::FetchBody { key: key.clone() });
                        }
                        look.unread.push(key);
                    }
                }
            }
        }
        false
    }

    /// A meeting answered already, by the user's answer in Sent.
    fn note_answer(&self, look: &mut AccountLook, key: &MessageKey, raw: Vec<u8>) {
        if let Some((ics, _)) = self.message_ics(key, Some(raw)) {
            let cal = ical::parse_in(&ics, self.clock.local_zone());
            if cal.method.as_deref() == Some("REPLY") {
                look.answered.extend(cal.events.into_iter().map(|e| e.uid));
            }
        }
    }

    /// A message of the Inbox: an invitation someone else sent to a meeting the calendar hasn't
    /// got, or one called off.
    fn note_invitation(&self, look: &mut AccountLook, key: &MessageKey, raw: Vec<u8>, mine: &[String]) {
        let Some((ics, _)) = self.message_ics(key, Some(raw)) else { return };
        let cal = self.calendar_of(&ics);
        let Some(e) = event_of(&cal) else { return };
        match cal.method.as_deref() {
            Some("CANCEL") if e.recurrence_id.is_none() => {
                let seq = look.cancels.entry(e.uid.clone()).or_insert(e.sequence);
                *seq = (*seq).max(e.sequence);
            }
            Some("REQUEST") => {
                let newer = look.requests.get(&e.uid).is_none_or(|(o, _)| (e.sequence, e.dtstamp) > (o.sequence, o.dtstamp));
                let theirs = e.organizer.as_ref().is_some_and(|o| !is_mine(&o.email, mine));
                if newer && theirs && self.stored_parts(&e.uid).is_none() {
                    look.requests.insert(e.uid.clone(), (e.clone(), key.clone()));
                }
            }
            _ => {}
        }
    }

    /// Put the invitations of these messages into the calendar, unanswered and with no answer
    /// sent: how many went in.
    pub fn place_waiting_invitations(&mut self, keys: &[MessageKey]) -> usize {
        let mut placed = 0;
        for key in keys.iter().take(MAX_LOOKED) {
            if let Some((ics, sender)) = self.message_ics(key, None)
                && self.take_calendar(&key.account, &ics, &sender)
            {
                placed += 1;
            }
        }
        placed
    }
}
