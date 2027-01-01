//! What each of the agents' tools ([`AGENT_TOOLS`]) reads: the accounts, a folder's mail, a search,
//! messages, the calendar, the tasks and the people.

use super::fitting::{Page, cut, fitting, in_room, with_next};
use super::*;

mod mail;
mod messages;

/// The most events one answer lists.
const EVENTS_MAX: usize = 1000;
/// The most tasks one answer lists.
const TASKS_MAX: usize = 500;
/// The longest a span of days asked for the calendar may be.
const DAYS_MAX: i64 = 366;
/// The most people one answer lists.
const PEOPLE_MAX: usize = 50;
/// The most characters one item of an answer gives of a name, a title or an address, and of its
/// recipients.
const NAME_CHARS: usize = 500;
/// The most characters of an event's or a task's id: a longer one is none a program gives.
const UID_CHARS: usize = 1000;
/// The most of an event's or a task's notes.
const NOTES_CHARS: usize = 4000;
const RECIPIENTS_CHARS: usize = 1000;
/// The most guests an event lists.
const GUESTS_MAX: usize = 200;
/// The most folders waiting to be synced an account's status names.
const WAITING_MAX: usize = 20;

/// A number argument within `0..=most`, else `default`.
fn count(args: &Value, name: &str, default: usize, most: usize) -> usize {
    args.get(name).and_then(Value::as_u64).map_or(default, |n| usize::try_from(n).unwrap_or(most).min(most))
}

/// The folder of `folders` at `path`.
fn by_path<'a>(folders: &'a [mailcraft_model::Folder], path: &str) -> Option<&'a mailcraft_model::Folder> {
    folders.iter().find(|f| f.path == path)
}

fn text<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// A message's summary as agents read it, `folder` as its folder is called.
fn summary_json(m: &Summary, folder: &str, clock: &mailcraft_model::dates::Clock) -> Value {
    json!({
        "key": m.key.to_id(),
        "account": m.key.account,
        "folder": m.key.folder,
        "folderName": folder,
        "date": m.date,
        "when": mailcraft_model::dates::full_time(m.date, clock),
        "from": cut(&m.from.to_string(), NAME_CHARS),
        "to": cut(&mailcraft_model::addr::format_list(&m.to), RECIPIENTS_CHARS),
        "cc": cut(&mailcraft_model::addr::format_list(&m.cc), RECIPIENTS_CHARS),
        "subject": cut(&m.subject, NAME_CHARS),
        "preview": cut(&m.preview, NAME_CHARS),
        "unread": !m.flags.seen,
        "flagged": m.flags.flagged,
        "attachments": m.has_attachments,
    })
}

impl Session {
    /// Begin what the agents' tool `tool` reads with `args`: what's in memory is read at once;
    /// mail, which can take longer than a frame may, is [`AgentWork`].
    pub fn agent_read_begin(&mut self, tool: &str, args: &Value) -> AgentReading {
        let work = match tool {
            "list_messages" => self.agent_messages(args),
            "search_mail" => self.agent_search(args),
            "read_message" => self.agent_message(args),
            "read_messages" => self.agent_messages_read(args),
            "everything_with" => self.agent_person(args),
            _ => return AgentReading::Read(self.agent_read_here(tool, args)),
        };
        work.unwrap_or_else(|e| AgentReading::Read(Err(e)))
    }

    fn agent_read_here(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        match tool {
            "list_accounts" => self.agent_accounts(args),
            "list_events" => self.agent_events(args),
            "list_tasks" => Ok(self.agent_tasks(args)),
            "find_people" => {
                let q = text(args, "query").ok_or("say whom to look for")?;
                let limit = count(args, "limit", 10, PEOPLE_MAX);
                // Nothing asked of a directory's server. With an account kept from agents, those
                // only it knows of (its mail, its address book) aren't told of, nor its
                // organisation's directory: the most asked for, then those the others know.
                let kept = !self.prefs.agents_hidden.is_empty();
                let mut people = self.suggest_contacts_here(q, if kept { PEOPLE_MAX } else { limit }, !kept);
                if kept {
                    let known = self.agent_known_people();
                    people.retain(|c| known.contains(&c.address.email.trim().to_lowercase()));
                    people.truncate(limit);
                }
                let people = people.iter().map(|c| json!({"name": cut(&c.address.name, NAME_CHARS), "email": cut(&c.address.email, NAME_CHARS)}));
                Ok(json!(in_room(people, &mut TEXT_MAX.clone(), true)))
            }
            other => Err(format!("no tool `{other}`")),
        }
    }

    /// The accounts agents read, or the one asked for, each with its folders: they share the
    /// answer's room between them, and an account with more says how many and where they start.
    fn agent_accounts(&mut self, args: &Value) -> Result<Value, String> {
        let one = text(args, "account").map(str::to_string);
        let offset = count(args, "offset", 0, usize::MAX);
        if let Some(id) = &one {
            self.agent_account(id)?;
        } else if offset > 0 {
            return Err("say the account whose folders to go on with too".into());
        }
        let Value::Array(mut list) = self.run("account.list", &json!({})).map_err(|e| e.to_string())? else { return Ok(json!([])) };
        list.retain(|a| a["account"].as_str().is_some_and(|id| self.agent_sees(id) && one.as_ref().is_none_or(|one| one == id)));
        let mut room = TEXT_MAX;
        let accounts = list.len();
        for (n, a) in list.iter_mut().enumerate() {
            if let Some(waiting) = a.pointer_mut("/status/waiting").and_then(Value::as_array_mut) {
                waiting.truncate(WAITING_MAX);
            }
            let folders = a.get_mut("folders").and_then(Value::as_array_mut).map(std::mem::take).unwrap_or_default();
            let total = folders.len();
            // What the accounts before it left is shared by those after.
            let share = room.checked_div(accounts.saturating_sub(n)).unwrap_or(room);
            let mut left = share;
            let given = in_room(folders.into_iter().skip(offset), &mut left, true);
            room = room.saturating_sub(share.saturating_sub(left));
            let next = offset.saturating_add(given.len());
            a["folders"] = json!(given);
            if next < total {
                a["foldersLeftOut"] = json!(total.saturating_sub(next));
                a["nextOffset"] = json!(next);
            }
        }
        Ok(json!(list))
    }

    /// A message's summary as agents read it.
    pub(crate) fn agent_summary(&self, m: &Summary) -> Value {
        summary_json(m, &self.agent_folder_name(&m.key.account, &m.key.folder), &self.clock)
    }

    /// What the folder at `path` of `account` is called.
    fn agent_folder_name(&self, account: &str, path: &str) -> String {
        self.account(account).and_then(|a| by_path(&a.folders, path)).map(|f| f.display_name()).unwrap_or_default()
    }

    /// The addresses the accounts agents read know of, lower-case: their address books', and
    /// their Inbox's and Sent Items' (senders and recipients), as far as those are on this
    /// computer. Every folder of every account would be too much to load for one look-up.
    fn agent_known_people(&mut self) -> std::collections::HashSet<String> {
        let mut known = std::collections::HashSet::new();
        for (a, p) in &self.pim {
            if self.agent_sees(a) {
                known.extend(p.cards.iter().flat_map(|c| c.card.emails.iter().map(|e| e.value.trim().to_lowercase())));
            }
        }
        let folders: Vec<(String, String)> = self
            .accounts
            .iter()
            .filter(|a| self.agent_sees(&a.config.id))
            .flat_map(|a| {
                [mailcraft_model::FolderRole::Inbox, mailcraft_model::FolderRole::Sent]
                    .into_iter()
                    .filter_map(|role| a.folder(role).map(|f| (a.config.id.clone(), f.path.clone())))
            })
            .collect();
        for (a, f) in folders {
            for m in &self.folder_state(&a, &f).messages {
                known.extend(std::iter::once(&m.from).chain(&m.to).chain(&m.cc).map(|x| x.email.trim().to_lowercase()));
            }
        }
        known
    }

    /// The account `id` names, when agents read it; else as if there were none.
    fn agent_account(&self, id: &str) -> Result<&crate::AccountState, String> {
        self.account(id).filter(|_| self.agent_sees(id)).ok_or_else(|| format!("no account `{id}`"))
    }

    fn agent_events(&mut self, args: &Value) -> Result<Value, String> {
        let day = |name: &str| -> Result<Option<i64>, String> {
            text(args, name)
                .map(|d| mailcraft_model::dates::read_day(d, self.clock.style.order).ok_or_else(|| format!("{name}: `{d}` isn't a day (YYYY-MM-DD)")))
                .transpose()
        };
        let today = self.clock.local_day(self.clock.now);
        let first = day("from")?.unwrap_or(today);
        let last = day("to")?.unwrap_or_else(|| first.saturating_add(6));
        if last < first || last.saturating_sub(first) >= DAYS_MAX {
            return Err("from one day to another, a year at most".into());
        }
        let (from, to) = (self.local_midnight(first), self.local_midnight(last.saturating_add(1)));
        let mine = self.my_addresses();
        let (limit, offset) = (count(args, "limit", EVENTS_MAX, EVENTS_MAX), count(args, "offset", 0, usize::MAX));
        let seen: Vec<_> = self.agenda_ticked_or_not(from, to).into_iter().filter(|i| !i.task && self.agent_sees(&i.account)).collect();
        let total = seen.len();
        let event_json = |i: crate::AgendaItem| {
            let stored = self.pim.get(&i.account).and_then(|p| {
                p.events
                    .iter()
                    .find(|e| e.event.uid == i.uid && e.event.recurrence_id == Some(i.occurrence))
                    .or_else(|| p.events.iter().find(|e| e.event.uid == i.uid && e.event.recurrence_id.is_none()))
            });
            let calendar = self.pim.get(&i.account).and_then(|p| p.calendars.iter().find(|c| c.id == i.calendar)).map(|c| c.name.clone());
            let mut v = json!({
                "uid": cut(&i.uid, UID_CHARS),
                "account": i.account,
                "calendar": cut(&calendar.unwrap_or_else(|| i.calendar.clone()), NAME_CHARS),
                "calendarId": i.calendar,
                "title": cut(&i.summary, NAME_CHARS),
                "location": cut(&i.location, NAME_CHARS),
                "start": i.start,
                "end": i.end,
                "when": mailcraft_model::dates::full_time(i.start, &self.clock),
                "allDay": i.all_day,
                "recurring": i.recurring,
                "occurrence": i.occurrence,
                "status": cut(&i.status, NAME_CHARS),
                "showAs": format!("{:?}", i.show_as),
                "busyOnly": i.busy_only,
            });
            if let Some(e) = stored.map(|s| &s.event).filter(|_| !i.busy_only) {
                v["organizer"] = json!(e.organizer.as_ref().map(|o| cut(&o.email, NAME_CHARS)));
                v["guests"] = json!(
                    e.attendees
                        .iter()
                        .take(GUESTS_MAX)
                        .map(
                            |a| json!({"email": cut(&a.email, NAME_CHARS), "name": cut(&a.name, NAME_CHARS), "answer": cut(&a.partstat, NAME_CHARS)})
                        )
                        .collect::<Vec<_>>()
                );
                if e.attendees.len() > GUESTS_MAX {
                    v["guestsLeftOut"] = json!(e.attendees.len().saturating_sub(GUESTS_MAX));
                }
                v["yourAnswer"] =
                    json!(e.attendees.iter().find(|a| mine.iter().any(|m| m.eq_ignore_ascii_case(&a.email))).map(|a| cut(&a.partstat, NAME_CHARS)));
                v["notes"] = json!(cut(&e.description, NOTES_CHARS));
            }
            v
        };
        let (events, next) = fitting(seen.into_iter(), total, (limit, offset), event_json);
        let mut answer = with_next(json!({"from": from, "to": to, "total": total, "events": events}), next);
        let unknown: Vec<Value> =
            self.free_busy_unknown(from, to).into_iter().filter(|u| self.agent_sees(&u.account)).map(times_unknown_json).collect();
        if !unknown.is_empty() {
            answer["timesNotKnown"] = json!(unknown);
        }
        Ok(answer)
    }

    fn agent_tasks(&self, args: &Value) -> Value {
        let done = args.get("done").and_then(Value::as_bool).unwrap_or(false);
        let mut seen = self.tasks_in_any_view(text(args, "query").unwrap_or(""));
        seen.retain(|t| (done || !t.task.is_done()) && self.agent_sees(t.account));
        let total = seen.len();
        let page = (count(args, "limit", TASKS_MAX, TASKS_MAX), count(args, "offset", 0, usize::MAX));
        let (tasks, next) = fitting(seen.into_iter(), total, page, |t| {
            json!({
                "uid": cut(&t.task.uid, UID_CHARS),
                "account": t.account,
                "list": cut(t.list, NAME_CHARS),
                "title": cut(&t.task.title, NAME_CHARS),
                "due": t.task.due,
                "done": t.task.is_done(),
                "notes": cut(&t.task.notes, NOTES_CHARS),
            })
        });
        with_next(json!({"total": total, "tasks": tasks}), next)
    }
}

/// A colleague's calendar some of whose times aren't known, as `list_events` says it.
fn times_unknown_json(u: crate::session::TimesUnknown) -> Value {
    let mut v = json!({"account": u.account, "calendar": u.name, "calendarId": u.calendar, "person": u.person});
    if let Some((from, to, at)) = u.known {
        v["known"] = json!({"from": from, "to": to, "asOf": at});
    }
    if let Some(why) = u.error {
        v["why"] = json!(why);
    }
    v
}
