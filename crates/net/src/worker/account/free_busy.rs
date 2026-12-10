//! An account's worker: colleagues' free/busy times (issue #140), for their calendars shared
//! with it for those alone: Exchange's availability service, on premises or Online; a CalDAV
//! server's that schedules (issue #242, RFC 6638). And the rooms the server lists, whose times
//! are asked for in the same way (issue #293). And the user's own work time, which those times
//! follow: the mailbox's (Exchange), or the calendar server's (RFC 7953).

use mailcraft_model::pim::free_busy::FreeBusyAnswer;
use mailcraft_model::pim::work_hours::WorkHours;

use super::*;

/// People asked about in one job at most (a job asks for the calendars shown, a handful).
const PEOPLE_MAX: usize = 200;
/// Why a calendar server's work time isn't read or set.
const KEEPS_NONE: &str = "this account's server keeps no work time";

impl Worker {
    /// When `people`'s calendars are taken between `from` and `to`: said in
    /// [`Event::FreeBusy`], an answer each, why there's none on each when it failed.
    pub(crate) fn free_busy(&mut self, mut people: Vec<String>, from: i64, to: i64) {
        people.truncate(PEOPLE_MAX);
        // Exchange answers over the mail connection; any other account's calendar server is asked
        // straight away (issue #242), with no mail connection to make or wait for.
        let exchange = self.acc.graph.is_some() || self.acc.ews.is_some();
        let ready = if exchange { self.connected_for_job().map_err(NetError::No) } else { Ok(()) };
        let r = ready.and_then(|()| match &self.conn {
            Some(Conn::Ews(c)) => c.availability(&people, from, to),
            Some(Conn::Graph(c)) => c.availability(&people, from, to),
            _ => self.dav_free_busy(&people, from, to),
        });
        let answers = r.unwrap_or_else(|e| {
            log::info!("{}: free/busy times: {e}", self.acc.id);
            let why = e.to_string();
            people.into_iter().map(|email| FreeBusyAnswer { email, error: Some(why.clone()), ..Default::default() }).collect()
        });
        self.sink.emit(Event::FreeBusy { account: self.id(), from, to, answers });
    }

    /// The work time the account's server keeps, first set to `set` when given and the server's
    /// is still as `seen` (`None`: it had none): said in [`Event::WorkTime`], with whether it was
    /// written. Exchange's over the mail connection; any other account's calendar server is asked
    /// straight away, as for free/busy times.
    pub(crate) fn work_time(&mut self, request: u64, set: Option<&WorkHours>, seen: Option<&WorkHours>) {
        let exchange = self.acc.graph.is_some() || self.acc.ews.is_some();
        let r = if exchange {
            self.connected_for_job().map_err(NetError::Closed).and_then(|()| match self.conn.as_ref() {
                Some(c) => c.work_time(set.map(|s| (s, seen))),
                None => Err(NetError::Closed("the account isn't connected".into())),
            })
        } else {
            self.dav_work_time(set, seen)
        };
        let (work, error, written) = match r {
            Ok((work, written)) => (work, None, written),
            Err(NetError::No(said)) if !said.trim().is_empty() => (None, Some(said), false),
            Err(e) => (None, Some(e.to_string()), false),
        };
        self.sink.emit(Event::WorkTime { account: self.id(), request, work, error, written });
    }

    /// The work time the account's calendar server keeps on the user's scheduling inbox, first
    /// set to `set` when given: read first, and written only while it's still as `seen` (else
    /// what's there is said, unwritten); never over one MailCraft can't hold (that error said
    /// instead); not set again once the server refused to keep one.
    fn dav_work_time(&mut self, set: Option<&WorkHours>, seen: Option<&WorkHours>) -> Result<(Option<WorkHours>, bool)> {
        let pim: mailcraft_model::pim::Pim = self.store.load_account_doc(&self.acc.id, mailcraft_model::pim::PIM_DOC).unwrap_or_default();
        let Some(home) = pim.caldav_home.filter(|h| !h.is_empty()) else {
            return Err(NetError::No(KEEPS_NONE.into()));
        };
        let dav = self.dav_client()?;
        let r = self.work_time_at(&dav, &home, set, seen);
        self.dav_digest = dav.digest();
        r
    }

    fn work_time_at(
        &mut self,
        dav: &crate::dav::Dav,
        home: &str,
        set: Option<&WorkHours>,
        seen: Option<&WorkHours>,
    ) -> Result<(Option<WorkHours>, bool)> {
        let Some(inbox) = dav.inbox(home)? else { return Err(NetError::No(KEEPS_NONE.into())) };
        let now = now();
        let (there, uid) = dav.work_time(home, &inbox, now)?.unzip();
        // Changed there since it was read (`WorkHours::same`: a zone by its name, whatever the
        // year): what's there now, not written over.
        let Some(work) = set.filter(|_| match (&there, seen) {
            (None, None) => true,
            (Some(a), Some(b)) => a.same(b),
            _ => false,
        }) else {
            return Ok((there, false));
        };
        if self.work_time_refused {
            return Err(NetError::No(KEEPS_NONE.into()));
        }
        match dav.set_work_time(home, &inbox, work, uid.flatten().as_deref(), now)? {
            Ok(()) => Ok((dav.work_time(home, &inbox, now)?.map(|(w, _)| w), true)),
            // SOGo says it schedules, then refuses the property (forbidden, or not allowed):
            // not asked again.
            Err(status @ (403 | 405)) => {
                self.work_time_refused = true;
                Err(NetError::No(format!("the calendar server doesn't keep a work time (HTTP {status})")))
            }
            // Anything else (a 500, a conflict, a multistatus that says nothing) may pass: tried
            // again with the next read.
            Err(status) => Err(NetError::No(format!("the calendar server didn't keep the work time (HTTP {status})"))),
        }
    }

    /// The meeting rooms and equipment the account's server lists (issue #293), said in
    /// [`Event::Rooms`]: Exchange's room lists (EWS); a CalDAV server's principals of those
    /// kinds. Exchange Online through Graph lists its rooms only to an app allowed to read the
    /// organisation's places (`Place.Read.All`), which MailCraft isn't: none, and why.
    pub(crate) fn find_rooms(&mut self) {
        let exchange = self.acc.graph.is_some() || self.acc.ews.is_some();
        let ready = if exchange { self.connected_for_job().map_err(NetError::No) } else { Ok(()) };
        let r = ready.and_then(|()| match &self.conn {
            Some(Conn::Ews(c)) => c.rooms(),
            Some(Conn::Graph(_)) => Err(NetError::No("Exchange Online lists its rooms only to apps allowed to read its places".into())),
            _ => self.dav_rooms(),
        });
        let (rooms, error) = match r {
            Ok(rooms) => (mailcraft_model::pim::rooms::tidy(rooms), None),
            Err(e) => {
                log::info!("{}: rooms: {e}", self.acc.id);
                (Vec::new(), Some(e.to_string()))
            }
        };
        self.sink.emit(Event::Rooms { account: self.id(), rooms, error });
    }

    /// The rooms and equipment the account's calendar server lists (issue #293), found from
    /// where the user's calendars are.
    fn dav_rooms(&mut self) -> Result<Vec<mailcraft_model::pim::rooms::Room>> {
        let pim: mailcraft_model::pim::Pim = self.store.load_account_doc(&self.acc.id, mailcraft_model::pim::PIM_DOC).unwrap_or_default();
        let Some(home) = pim.caldav_home.filter(|h| !h.is_empty()) else {
            return Err(NetError::No("this account's calendar server isn't known: its rooms can't be asked for".into()));
        };
        let dav = self.dav_client()?;
        let r = dav.rooms(&home);
        self.dav_digest = dav.digest();
        r
    }

    /// `people`'s free/busy times from the account's calendar server (issue #242): asked of the
    /// user's scheduling outbox, found from where their calendars are (the engine asks only once
    /// a sync found that).
    fn dav_free_busy(&mut self, people: &[String], from: i64, to: i64) -> Result<Vec<FreeBusyAnswer>> {
        let pim: mailcraft_model::pim::Pim = self.store.load_account_doc(&self.acc.id, mailcraft_model::pim::PIM_DOC).unwrap_or_default();
        let Some(home) = pim.caldav_home.filter(|h| !h.is_empty()) else {
            return Err(NetError::No("this account's calendar server isn't known: its colleagues' free/busy time can't be asked".into()));
        };
        let dav = self.dav_client()?;
        let r = dav.outbox(&home).and_then(|outbox| match outbox {
            Some(outbox) => dav.free_busy(&outbox, &self.acc.email, people, from, to, now()),
            None => Err(NetError::No("this calendar server doesn't give colleagues' free/busy time".into())),
        });
        self.dav_digest = dav.digest();
        r
    }
}
