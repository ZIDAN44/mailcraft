//! What each of the agents' tools ([`AGENT_TOOLS`]) reads: the accounts, a folder's mail, a search,
//! messages, the calendar, the tasks and the people.

use super::*;

/// The most events one answer lists.
const EVENTS_MAX: usize = 1000;
/// The most tasks one answer lists.
const TASKS_MAX: usize = 500;
/// The most message ids of a conversation one message's answer lists (its last: the nearest).
const REFERENCES_MAX: usize = 50;
/// The most characters its keys hold together: far more than twenty messages' take.
const KEYS_CHARS_MAX: usize = 20_000;
/// The longest a span of days asked for the calendar may be.
const DAYS_MAX: i64 = 366;
/// The most people one answer lists.
const PEOPLE_MAX: usize = 50;

/// The last [`REFERENCES_MAX`] of a message's references.
fn nearest(references: &[String]) -> &[String] {
    references.get(references.len().saturating_sub(REFERENCES_MAX)..).unwrap_or_default()
}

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

impl Session {
    /// Run the agents' tool `tool` with `args`: what it read, or why it couldn't. An account kept
    /// from agents is left out of all of it, as if it weren't there.
    pub fn agent_read(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        match tool {
            "list_accounts" => {
                let mut v = self.run("account.list", &json!({})).map_err(|e| e.to_string())?;
                if let Value::Array(list) = &mut v {
                    list.retain(|a| a["account"].as_str().is_some_and(|id| self.agent_sees(id)));
                }
                Ok(v)
            }
            "list_messages" => self.agent_messages(args),
            "search_mail" => self.agent_search(args),
            "read_message" => self.agent_message(args),
            "read_messages" => self.agent_messages_read(args),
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
                Ok(json!(people.iter().map(|c| json!({"name": c.address.name, "email": c.address.email})).collect::<Vec<_>>()))
            }
            "everything_with" => self.agent_person(args),
            other => Err(format!("no tool `{other}`")),
        }
    }

    /// A message's summary as agents read it.
    pub(crate) fn agent_summary(&self, m: &Summary) -> Value {
        let folder = self.account(&m.key.account).and_then(|a| by_path(&a.folders, &m.key.folder)).map(|f| f.display_name()).unwrap_or_default();
        json!({
            "key": m.key.to_id(),
            "account": m.key.account,
            "folder": m.key.folder,
            "folderName": folder,
            "date": m.date,
            "when": mailcraft_model::dates::full_time(m.date, &self.clock),
            "from": m.from.to_string(),
            "to": mailcraft_model::addr::format_list(&m.to),
            "cc": mailcraft_model::addr::format_list(&m.cc),
            "subject": m.subject,
            "preview": m.preview,
            "unread": !m.flags.seen,
            "flagged": m.flags.flagged,
            "attachments": m.has_attachments,
        })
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

    fn agent_messages(&mut self, args: &Value) -> Result<Value, String> {
        let account = match text(args, "account") {
            Some(a) => self.agent_account(a)?,
            None => self.accounts.iter().find(|a| self.agent_sees(&a.config.id)).ok_or("no accounts yet")?,
        };
        let id = account.config.id.clone();
        let folder = match text(args, "folder") {
            Some(f) => by_path(&account.folders, f).map(|f| f.path.clone()).ok_or_else(|| format!("no folder `{f}` in {id}"))?,
            None => account.folder(mailcraft_model::FolderRole::Inbox).map(|f| f.path.clone()).ok_or("the account has no Inbox")?,
        };
        let (limit, offset) = (count(args, "limit", 50, MESSAGES_MAX), count(args, "offset", 0, usize::MAX));
        let mut list: Vec<mailcraft_model::summary::SharedSummary> =
            self.folder_state(&id, &folder).messages.iter().filter(|m| !m.flags.deleted).cloned().collect();
        list.sort_by_key(|m| std::cmp::Reverse(m.date));
        let total = list.len();
        let messages: Vec<Value> = list.iter().skip(offset).take(limit).map(|m| self.agent_summary(m)).collect();
        Ok(json!({"account": id, "folder": folder, "total": total, "messages": messages}))
    }

    fn agent_message(&mut self, args: &Value) -> Result<Value, String> {
        self.agent_message_of(text(args, "key").ok_or("say which message (its key)")?)
    }

    /// The messages `keys` name, in that order, each once (however its key is spelt) and as
    /// [`Session::agent_message_of`] reads it: one that can't be read is its key and why, beside
    /// the others. They hold [`TEXT_MAX`] characters between them, recipients, files' names and
    /// what can't be read too (a message can have any number): the first message is read whatever
    /// it holds, and from the first one that no longer fits, the keys left are `notRead`.
    fn agent_messages_read(&mut self, args: &Value) -> Result<Value, String> {
        let keys = args.get("keys").and_then(Value::as_array).filter(|k| !k.is_empty()).ok_or("say which messages (their keys)")?;
        if keys.len() > KEYS_MAX {
            return Err(format!("at most {KEYS_MAX} messages in one call, not {}", keys.len()));
        }
        // What can't be read and what's left say their keys again: of any length, so would the answer be.
        if keys.iter().map(|k| k.to_string().chars().count()).sum::<usize>() > KEYS_CHARS_MAX {
            return Err(format!("the keys are too long: at most {KEYS_CHARS_MAX} characters together"));
        }
        let (mut messages, mut not_read, mut seen) = (Vec::new(), Vec::new(), std::collections::HashSet::new());
        let (mut spent, mut read_one) = (0usize, false);
        for k in keys {
            let id = k.as_str().map(str::trim).filter(|s| !s.is_empty());
            let key = id.map_or_else(|| k.clone(), |id| json!(id));
            if id.is_some_and(|id| !seen.insert(MessageKey::from_id(id).map_or_else(|| id.to_string(), |k| k.to_id()))) {
                continue;
            }
            if !not_read.is_empty() {
                not_read.push(key);
                continue;
            }
            let read = id.ok_or_else(|| "say which message (its key)".to_string()).and_then(|id| self.agent_message_of(id));
            let first = read.is_ok() && !read_one;
            let item = read.unwrap_or_else(|e| json!({"key": key, "error": e}));
            let holds = spent.saturating_add(item.to_string().chars().count());
            if holds > TEXT_MAX && !first {
                not_read.push(key);
                continue;
            }
            spent = holds;
            read_one |= first;
            messages.push(item);
        }
        let mut answer = json!({"messages": messages});
        if !not_read.is_empty() {
            answer["notRead"] = json!(not_read);
        }
        Ok(answer)
    }

    /// The message `id` names, as agents read it.
    fn agent_message_of(&mut self, id: &str) -> Result<Value, String> {
        let key = MessageKey::from_id(id).ok_or_else(|| format!("`{id}` isn't a message's key"))?;
        if !self.agent_sees(&key.account) {
            return Err(format!("no message `{id}`"));
        }
        let summary = self.folder_state(&key.account, &key.folder).messages.iter().find(|m| m.key == key).cloned();
        let Some(raw) = self.body_raw(&key) else {
            let s = summary.ok_or_else(|| format!("no message `{id}`"))?;
            let mut v = self.agent_summary(&s);
            v["downloaded"] = json!(false);
            v["messageId"] = json!(s.message_id);
            // Microsoft 365's list of a folder doesn't have these two: left out, as an answer
            // there would read as the start of a conversation.
            if !s.in_reply_to.is_empty() || !s.references.is_empty() {
                v["inReplyTo"] = json!(s.in_reply_to);
                v["references"] = json!(nearest(&s.references));
            }
            return Ok(v);
        };
        let m = mailcraft_mime::parse(&raw).ok_or("the message couldn't be read")?;
        let mut body: String = m.text.chars().take(TEXT_MAX).collect();
        if m.text.chars().nth(TEXT_MAX).is_some() {
            body.push_str("\n[…]");
        }
        let mut answer = json!({
            "key": key.to_id(),
            "downloaded": true,
            "from": m.from.to_string(),
            "to": mailcraft_model::addr::format_list(&m.to),
            "cc": mailcraft_model::addr::format_list(&m.cc),
            "bcc": mailcraft_model::addr::format_list(&m.bcc),
            "replyTo": mailcraft_model::addr::format_list(&m.reply_to),
            "date": m.date,
            "when": mailcraft_model::dates::full_time(m.date, &self.clock),
            "subject": m.subject,
            "messageId": m.message_id,
            "inReplyTo": m.in_reply_to,
            "references": nearest(&m.references),
            "text": body,
            "attachments": m.attachments.iter().map(|a| json!({"index": a.index, "name": a.name, "mime": a.mime, "size": a.size})).collect::<Vec<_>>(),
            "unread": summary.is_some_and(|s| !s.flags.seen),
        });
        // Said how many, never which: what's hidden is what an attack on an agent is written in.
        if m.hidden_words > 0 {
            answer["hiddenWords"] = json!(m.hidden_words);
        }
        Ok(answer)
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
        let events: Vec<Value> = seen
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|i| {
                let stored = self.pim.get(&i.account).and_then(|p| {
                    p.events
                        .iter()
                        .find(|e| e.event.uid == i.uid && e.event.recurrence_id == Some(i.occurrence))
                        .or_else(|| p.events.iter().find(|e| e.event.uid == i.uid && e.event.recurrence_id.is_none()))
                });
                let calendar = self.pim.get(&i.account).and_then(|p| p.calendars.iter().find(|c| c.id == i.calendar)).map(|c| c.name.clone());
                let mut v = json!({
                    "uid": i.uid,
                    "account": i.account,
                    "calendar": calendar.unwrap_or_else(|| i.calendar.clone()),
                    "calendarId": i.calendar,
                    "title": i.summary,
                    "location": i.location,
                    "start": i.start,
                    "end": i.end,
                    "when": mailcraft_model::dates::full_time(i.start, &self.clock),
                    "allDay": i.all_day,
                    "recurring": i.recurring,
                    "occurrence": i.occurrence,
                    "status": i.status,
                    "showAs": format!("{:?}", i.show_as),
                    "busyOnly": i.busy_only,
                });
                if let Some(e) = stored.map(|s| &s.event).filter(|_| !i.busy_only) {
                    v["organizer"] = json!(e.organizer.as_ref().map(|o| o.email.clone()));
                    v["guests"] =
                        json!(e.attendees.iter().map(|a| json!({"email": a.email, "name": a.name, "answer": a.partstat})).collect::<Vec<_>>());
                    v["yourAnswer"] =
                        json!(e.attendees.iter().find(|a| mine.iter().any(|m| m.eq_ignore_ascii_case(&a.email))).map(|a| a.partstat.clone()));
                    v["notes"] = json!(e.description.chars().take(4000).collect::<String>());
                }
                v
            })
            .collect();
        Ok(json!({"from": from, "to": to, "total": total, "events": events}))
    }

    fn agent_tasks(&self, args: &Value) -> Value {
        let done = args.get("done").and_then(Value::as_bool).unwrap_or(false);
        let tasks: Vec<Value> = self
            .tasks_in_any_view(text(args, "query").unwrap_or(""))
            .into_iter()
            .filter(|t| (done || !t.task.is_done()) && self.agent_sees(t.account))
            .skip(count(args, "offset", 0, usize::MAX))
            .take(count(args, "limit", TASKS_MAX, TASKS_MAX))
            .map(|t| {
                json!({
                    "uid": t.task.uid,
                    "account": t.account,
                    "list": t.list,
                    "title": t.task.title,
                    "due": t.task.due,
                    "done": t.task.is_done(),
                    "notes": t.task.notes.chars().take(4000).collect::<String>(),
                })
            })
            .collect();
        json!(tasks)
    }

    fn agent_search(&mut self, args: &Value) -> Result<Value, String> {
        let query = text(args, "query").ok_or("say what to search for")?;
        let folders: Vec<(String, String)> = match (text(args, "account"), text(args, "folder")) {
            (Some(a), Some(f)) => {
                let account = self.agent_account(a)?;
                let folder = by_path(&account.folders, f).ok_or_else(|| format!("no folder `{f}` in {a}"))?;
                vec![(a.to_string(), folder.path.clone())]
            }
            (Some(a), None) => {
                let account = self.agent_account(a)?;
                account.folders.iter().filter(|f| f.selectable).map(|f| (a.to_string(), f.path.clone())).collect()
            }
            (None, Some(_)) => return Err("say the folder's account too".into()),
            (None, None) => {
                let mut all = self.scope_folders(crate::SearchScope::All);
                all.retain(|(a, _)| self.agent_sees(a));
                all
            }
        };
        let found = self.agent_search_in(query, &folders);
        let (limit, offset) = (count(args, "limit", 50, MESSAGES_MAX), count(args, "offset", 0, usize::MAX));
        let messages: Vec<Value> = found.hits.iter().skip(offset).take(limit).map(|m| self.agent_summary(m)).collect();
        Ok(json!({
            "query": query,
            "found": found.hits.len(),
            "messages": messages,
            "textsRead": found.texts_read,
            "textsNotRead": found.texts_left,
        }))
    }

    fn agent_person(&mut self, args: &Value) -> Result<Value, String> {
        let email = text(args, "email").ok_or("say whose (their address)")?;
        if !mailcraft_model::addr::is_valid_email(email) {
            return Err(format!("`{email}` isn't an address"));
        }
        // From the accounts agents read alone, before any limit or a message met twice is left out.
        let kept = self.prefs.agents_hidden.clone();
        let all = self.person_activity_in(email, &|a| !kept.iter().any(|k| k == a));
        let p = match text(args, "query") {
            Some(q) => all.refined(q),
            None => all,
        };
        let threads: Vec<Value> = p
            .threads
            .iter()
            .take(100)
            .map(|t| json!({"subject": t.subject, "latest": t.latest, "messages": t.messages.iter().take(50).map(|m| self.agent_summary(m)).collect::<Vec<_>>()}))
            .collect();
        Ok(json!({
            "email": email,
            "messages": p.message_count(),
            "conversations": threads,
            "files": p.files.iter().take(200).map(|f| json!({"name": f.name, "size": f.size, "key": f.key.to_id(), "index": f.index, "date": f.date, "fromThem": f.from_them})).collect::<Vec<_>>(),
            "links": p.links.iter().take(200).map(|l| json!({"url": l.url, "key": l.key.to_id(), "date": l.date})).collect::<Vec<_>>(),
            "meetings": p.meetings.iter().take(200).map(|m| json!({"uid": m.uid, "title": m.summary, "start": m.start, "theirs": m.theirs})).collect::<Vec<_>>(),
            "people": p.people.iter().take(100).map(|x| json!({"name": x.name, "email": x.email})).collect::<Vec<_>>(),
        }))
    }
}
