//! Answers given to an invitation before its meeting is in the calendar (issue #385). Exchange
//! puts the meeting there itself and answers on that copy (issue #364), which may take a while to
//! be read: the answer was refused ("answer it in a moment"), and one clicked and left was never
//! given. It's kept, and given once the copy is here.

use mailcraft_model::pim::{AwaitedAnswer, HeldInvite};

use super::arrival::{MAX_HELD, MAX_HELD_ICS};
use super::*;

/// What's said of an answer that waited for a meeting changed meanwhile: it isn't given.
pub const ANSWER_AGAIN: &str = "The meeting changed before your answer could be given: answer its latest invitation";

/// How long the server's copy is waited for, the calendar read meanwhile: then Exchange isn't
/// putting it there (a mailbox told not to), and the answer is given as where no server does.
const AWAIT_SECS: i64 = 600;

/// How an answer goes where the server's copy of the meeting isn't here.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Missing {
    /// It's refused for now.
    Refuse,
    /// It's kept until the copy is read.
    Await,
    /// It's given without one: it was waited for.
    Go,
}

impl Session {
    /// Keep the answer `stat` to the invitation `invite` until the server's copy is read, which
    /// is asked for. One given before to the same meeting gives way.
    pub(super) fn await_copy(&mut self, invite: HeldInvite, uid: &str, stat: &str) -> CmdResult {
        let account = invite.key.account.clone();
        if invite.ics.len() > MAX_HELD_ICS {
            return self.servers_copy_first(&account).map(|()| Value::Null);
        }
        let parts = |cal: &ICalendar| cal.events.iter().map(|e| (e.uid.clone(), e.recurrence_id)).collect::<Vec<_>>();
        let its = parts(&self.calendar_of(&invite.ics));
        let before = std::mem::take(&mut self.pim_mut(&account).awaited);
        let mut rest: Vec<AwaitedAnswer> = before.into_iter().filter(|a| parts(&self.calendar_of(&a.invite.ics)) != its).collect();
        // (Never near as many: the oldest are let go.)
        let extra = rest.len().saturating_sub(MAX_HELD - 1);
        rest.drain(..extra);
        rest.push(AwaitedAnswer { invite, answer: stat.to_string() });
        self.pim_mut(&account).awaited = rest;
        // What's shown says the answer now.
        self.after_pim_change(&account, false);
        let _ = self.servers_copy_first(&account);
        Ok(serde_json::json!({"answer": stat, "uid": uid, "waiting": true}))
    }

    /// The answer waiting for the server's copy of the meeting `event` in `account`.
    pub(super) fn awaited_answer(&self, account: &str, event: &CalEvent) -> Option<String> {
        let awaited = &self.pim.get(account)?.awaited;
        let names = |a: &&AwaitedAnswer| {
            let cal = self.calendar_of(&a.invite.ics);
            event_of(&cal).is_some_and(|e| e.uid == event.uid && e.recurrence_id == event.recurrence_id)
        };
        awaited.iter().find(names).map(|a| a.answer.clone())
    }

    /// The user's calendar was read: the answers waiting for a copy that's here now are given on
    /// it, and those that waited too long without one. One whose meeting the server has at
    /// another time than the invitation answered isn't given (it would put it back to that time,
    /// as the answer is the message's): the user is asked to answer again.
    pub(crate) fn give_awaited(&mut self, account: &str) {
        let Some(p) = self.pim.get_mut(account).filter(|p| !p.awaited.is_empty()) else { return };
        let now = self.clock.now;
        for a in std::mem::take(&mut p.awaited) {
            let cal = self.calendar_of(&a.invite.ics);
            let Some(uid) = meeting_of(&cal).map(str::to_string) else { continue };
            let here = !self.copy_missing(account, &cal, &uid);
            if !here && now.saturating_sub(a.invite.since) < AWAIT_SECS {
                self.pim_mut(account).awaited.push(a);
                continue;
            }
            if here && self.moved_since(account, &cal, &uid) {
                self.notice(ANSWER_AGAIN, true);
                continue;
            }
            // Another's meeting under that uid: not what was answered.
            let organizer = |e: Option<&CalEvent>| e.and_then(|e| e.organizer.as_ref()).map(|o| without_mailto(&o.email).to_ascii_lowercase());
            let theirs = self.stored_parts_in(Some(account), &uid).map(|(_, parts)| organizer(parts.first().map(|e| &e.event)));
            let given = if theirs.is_some_and(|o| o != organizer(event_of(&cal))) {
                Err(CmdError::Disabled(InviteProblem::NotFromOrganizer.reason().into()))
            } else {
                let (key, from) = (a.invite.key.clone(), a.invite.from.clone());
                self.respond_with(a.invite, cal, &from, &a.answer, Missing::Go)
                    .inspect(|_| log::info!("{}: an answer that waited given", key.account))
            };
            if let Err(e) = given {
                self.notice(e.to_string(), true);
            }
        }
        self.save_pim(account);
    }

    /// Whether a part of the meeting `cal` invites to is at another time in `account`'s
    /// calendar, the organizer's change read there.
    fn moved_since(&self, account: &str, cal: &ICalendar, uid: &str) -> bool {
        let Some((_, parts)) = self.stored_parts_in(Some(account), uid) else { return false };
        let when = |e: &CalEvent| (e.start, e.end, e.all_day);
        cal.events
            .iter()
            .filter(|e| e.uid == uid)
            .any(|e| parts.iter().find(|p| p.event.recurrence_id == e.recurrence_id).is_some_and(|p| when(&p.event) != when(e)))
    }

    /// A meeting message `cal` from `sender` arrived for an Exchange account: a cancellation by
    /// its organizer, or a newer invitation, drops an answer waiting for its copy (the first has
    /// nothing to answer, the second is answered anew); another's message changes nothing, as
    /// only the organizer cancels or changes a meeting.
    pub(super) fn drop_awaited_for(&mut self, account: &str, cal: &ICalendar, sender: &str) {
        let Some(uid) = meeting_of(cal).map(str::to_string) else { return };
        let Some(msg) = cal.events.iter().find(|e| e.uid == uid && e.recurrence_id.is_none()) else { return };
        let cancel = match cal.method.as_deref() {
            Some("CANCEL") => true,
            Some("REQUEST") => false,
            _ => return,
        };
        let Some(p) = self.pim.get(account).filter(|p| !p.awaited.is_empty()) else { return };
        let by_organizer = |e: &CalEvent| e.organizer.as_ref().is_some_and(|o| same_address(&o.email, sender));
        let ends = |a: &AwaitedAnswer| {
            let held = self.calendar_of(&a.invite.ics);
            let Some(was) = held.events.iter().find(|e| e.uid == uid && e.recurrence_id.is_none()) else { return false };
            let organizer = was.organizer.as_ref().zip(msg.organizer.as_ref()).is_some_and(|(a, b)| same_address(&a.email, &b.email));
            let newer = (msg.sequence, msg.dtstamp) > (was.sequence, was.dtstamp);
            organizer && by_organizer(msg) && if cancel { (msg.sequence, msg.dtstamp) >= (was.sequence, was.dtstamp) } else { newer }
        };
        let (gone, kept): (Vec<AwaitedAnswer>, Vec<AwaitedAnswer>) = p.awaited.clone().into_iter().partition(|a| ends(a));
        if gone.is_empty() {
            return;
        }
        self.pim_mut(account).awaited = kept;
        if !cancel {
            self.notice(ANSWER_AGAIN, true);
        }
        self.save_pim(account);
    }

    /// Whether the server's copy of the meeting `cal` invites to isn't in `account`'s calendar:
    /// none of it, or not the series it invites to.
    pub(super) fn copy_missing(&self, account: &str, cal: &ICalendar, uid: &str) -> bool {
        let Some((_, parts)) = self.stored_parts_in(Some(account), uid) else { return true };
        let has_series = parts.iter().any(|e| e.event.recurrence_id.is_none());
        !has_series && cal.events.iter().any(|e| e.uid == uid && e.recurrence_id.is_none())
    }
}
