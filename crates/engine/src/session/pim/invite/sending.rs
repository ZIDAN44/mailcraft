//! The meeting mail sent (iMIP, RFC 6047): the user's answer to the organizer, and the
//! organizer's invitations, updates and cancellations.

use super::*;

impl Session {
    /// Send the organizer the user's answer.
    pub(super) fn send_reply(&mut self, account: &str, event: &CalEvent, stat: &str) -> Result<(), CmdError> {
        let Some(organizer) = event.organizer.clone().filter(|o| addr::is_valid_email(&o.email)) else { return Ok(()) };
        let config = self.account(account).map(|a| a.config.clone()).unwrap_or_default();
        // Answered from the address that was invited, when it's one of the account's others
        // and its own wasn't (issue #81): from the account's own, the organizer's program saw
        // an answer for one guest sent by someone else, and took none of it.
        let own_invited = event.attendees.iter().any(|a| a.email.eq_ignore_ascii_case(&config.email));
        let invited =
            event.attendees.iter().filter(|_| !own_invited).find_map(|a| config.identity(&a.email)).map(|i| i.email.clone()).unwrap_or_default();
        let sender = config.sender(&invited);
        // One's own meeting (organised from the address this would come from): no one to answer.
        if organizer.email.eq_ignore_ascii_case(&sender.email) || organizer.email.eq_ignore_ascii_case(&config.email) {
            return Ok(());
        }
        let me = (sender.name.clone(), sender.email.clone());
        let mine = self.my_addresses();
        let mut reply = event.clone();
        // The user's answer, and whom they handed their place to (RFC 5546 §3.2.2.3: the new
        // guest goes with it, the organizer's copy takes them in).
        reply.attendees.retain(|a| is_mine(&a.email, &mine) || (stat == "DELEGATED" && is_mine(&a.delegated_from, &mine)));
        if reply.attendees.is_empty() {
            reply.attendees.push(Attendee { email: me.1.clone(), name: me.0.clone(), partstat: stat.into(), rsvp: false, ..Default::default() });
        }
        reply.description.clear();
        // The user's alarms are their own: each goes whole (its lines left after a lone `BEGIN`
        // taken out would end a component never begun).
        ical::set_reminder(&mut reply, None);
        // In the window's language (issue #235).
        let w = &self.mail_words;
        let (head, said) = match stat {
            "ACCEPTED" => (&w.accepted, &w.accepted_body),
            "TENTATIVE" => (&w.tentative, &w.tentative_body),
            "DELEGATED" => (&w.delegated, &w.declined_body),
            _ => (&w.declined, &w.declined_body),
        };
        let who = if me.0.is_empty() { me.1.clone() } else { me.0.clone() };
        let summary = event.summary.as_str();
        let to_whom = reply.attendees.iter().find(|a| is_mine(&a.delegated_from, &mine)).filter(|_| stat == "DELEGATED");
        let body = match to_whom {
            Some(d) => {
                let delegate = if d.name.is_empty() { &d.email } else { &d.name };
                MailWords::fill(&w.delegated_answer_body, &[("who", &who), ("delegate", delegate), ("summary", summary)])
            }
            None => MailWords::fill(said, &[("who", &who), ("summary", summary)]),
        };
        let to = vec![EmailAddress::new(organizer.name.clone(), organizer.email.clone())];
        let subject = MailWords::fill(head, &[("summary", summary)]);
        self.send_itip(account, Itip { from: &invited, to, method: "REPLY", events: &[reply], subject: &subject, body: &body })
    }

    /// The address that organises `event`, when that's one of the account's others; else none.
    fn organized_from(&self, event: &CalEvent, account: &str) -> String {
        let config = self.account(account).map(|a| &a.config);
        event.organizer.as_ref().and_then(|o| config?.identity(&o.email)).map(|i| i.email.clone()).unwrap_or_default()
    }

    /// The guests of one of the user's events that are mailed about it. The organizer isn't
    /// invited to their own meeting; another of the account's addresses that's a guest (a list
    /// the user also sends as) is.
    pub(crate) fn guests_mailed(&self, event: &CalEvent, account: &str) -> Vec<EmailAddress> {
        let config = self.account(account).map(|a| a.config.clone()).unwrap_or_default();
        let me = config.sender(&self.organized_from(event, account)).email;
        // A room on a calendar server that schedules is the server's to book (issue #293): it's
        // stored for the server to invite, never mailed.
        let server_books = self.meeting_route(account, &event.uid) == crate::Route::Wait;
        event
            .attendees
            .iter()
            .filter(|a| !(server_books && a.is_room()))
            .filter(|a| !a.email.eq_ignore_ascii_case(&me) && !a.email.eq_ignore_ascii_case(&config.email) && addr::is_valid_email(&a.email))
            .map(|a| EmailAddress::new(a.name.clone(), a.email.clone()))
            .collect()
    }

    /// Invite the guests of one of the user's events (`REQUEST`), tell them of a change
    /// (`UPDATE`, sent as a `REQUEST` that says it's an update), or that it's off (`CANCEL`, with
    /// the user's own words when they gave some: the event's notes then). In the window's
    /// language (issue #235).
    pub fn send_invitations(&mut self, event: &CalEvent, account: &str, method: &str) -> Result<usize, CmdError> {
        let update = method == "UPDATE";
        let method = if update { "REQUEST" } else { method };
        let from = self.organized_from(event, account);
        let to = self.guests_mailed(event, account);
        if to.is_empty() {
            return Ok(0);
        }
        let mut e = event.clone();
        let w = &self.mail_words;
        let summary = event.summary.as_str();
        let when = w.time(event.start, &self.clock);
        let (subject, body) = if method == "CANCEL" {
            e.status = "CANCELLED".into();
            let (subject, mut body) = if event.recurrence_id.is_some() {
                // One occurrence of a series: which one, or it read as the whole series called off.
                let v = [("summary", summary), ("when", when.as_str())];
                (MailWords::fill(&w.cancelled_on, &v), MailWords::fill(&w.cancelled_on_body, &v))
            } else {
                (MailWords::fill(&w.cancelled, &[("summary", summary)]), MailWords::fill(&w.cancelled_body, &[("summary", summary)]))
            };
            // What the user wrote when asked to send it.
            if !event.description.trim().is_empty() {
                body.push_str("\n\n");
                body.push_str(&event.description);
            }
            (subject, body)
        } else {
            let head = if update { &w.updated } else { &w.invitation };
            let lines = w.when_where(&when, &event.location);
            (MailWords::fill(head, &[("summary", summary)]), format!("{summary}\n{lines}\n\n{}", event.description))
        };
        let n = to.len();
        // A series sent as a whole goes with its changed occurrences (RFC 5546 §3.2.2): a guest's
        // calendar takes the whole series as the message has it, and dropped those it left out.
        let mut events = vec![e];
        if method == "REQUEST"
            && event.recurrence_id.is_none()
            && (event.rrule.is_some() || !event.rdates.is_empty())
            && let Some(p) = self.pim.get(account)
        {
            let changed = p.events.iter().filter(|x| {
                x.event.uid == event.uid && x.event.recurrence_id.is_some() && x.event.status != "CANCELLED" && !p.is_theirs(&x.calendar)
            });
            events.extend(changed.map(|x| x.event.clone()));
        }
        self.send_itip(account, Itip { from: &from, to, method, events: &events, subject: &subject, body: &body })?;
        Ok(n)
    }

    /// Send a message carrying a calendar (`text/calendar; method=…`, RFC 6047) from `account`.
    pub(super) fn send_itip(&mut self, account: &str, m: Itip) -> Result<(), CmdError> {
        let Itip { from, to, method, events, subject, body } = m;
        // From an account that can't send, the answer stays unsent, and the user is told (it was
        // filed in a data file's Sent Items as if it had gone).
        if let Some(b) = self.send_block(account) {
            self.notice(format!("{subject}: not sent ({})", b.reason()), true);
            return Ok(());
        }
        let acc = self.account(account).ok_or_else(|| CmdError::Failed("the account is gone".into()))?;
        let from = acc.config.sender(from);
        let local = acc.is_local();
        let sent_folder = acc.folder(FolderRole::Sent).map(|f| f.path.clone());
        let ics = ical::write(events, Some(method), self.clock.now);
        let mut d = mime::Draft {
            to,
            subject: subject.to_string(),
            body: body.to_string(),
            // Inline beside the text, as iMIP says (RFC 6047 §2.4): Exchange shows a calendar
            // attached as a file only as a file, with no meeting and no buttons to answer.
            calendar: Some(mime::OutCalendar { method: method.to_string(), data: ics }),
            ..Default::default()
        };
        // The organisation's disclaimer, as under every message written (issue #245).
        self.add_disclaimer(&from.email, &mut d);
        let now = self.clock.now;
        let mid = mime::new_message_id(&from.email, now, self.random());
        let raw = mime::build(&d, &from, now, &mid).map_err(CmdError::Failed)?;
        if local {
            if let Some(folder) = &sent_folder {
                self.file_locally(account, folder, &raw, true)?;
            }
            return Ok(());
        }
        let id = self.fresh_id();
        self.jobs.push(Job::Send { account: account.to_string(), id, raw, from: from.email.clone(), recipients: d.recipients(), sent_folder });
        Ok(())
    }
}

/// A message carrying a calendar, to send.
pub(super) struct Itip<'a> {
    /// The account's address it's from: one of its others; empty, its own.
    pub(super) from: &'a str,
    pub(super) to: Vec<EmailAddress>,
    /// What it asks or answers (`REQUEST`, `CANCEL`, `REPLY`).
    pub(super) method: &'a str,
    pub(super) events: &'a [CalEvent],
    pub(super) subject: &'a str,
    pub(super) body: &'a str,
}
