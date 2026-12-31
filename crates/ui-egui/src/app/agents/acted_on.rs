//! What an agent's question says a command acts on where its params name it by a key alone, or
//! not at all: the change Undo puts back, the reminders dismissed, a mailbox moved.

use serde_json::Value;

use super::SHOWN;
use super::settings::followed_up;
use super::shown::{people, shown, whole};
use crate::*;
use mailcraft_engine::model::job::Op;
use mailcraft_engine::model::{FolderRole, MessageKey, Summary};
use mailcraft_engine::{Favorite, Undo};

/// A message, by its subject and who it's from.
pub(super) fn message_line(m: &Summary) -> String {
    let from = if m.from.name.is_empty() { m.from.email.as_str() } else { m.from.name.as_str() };
    tf!("Message: “{subject}”, from {from}", subject = shown(&m.subject), from = shown(from))
}

impl MailApp {
    /// The message `key` names, wherever it is: a row of the Outbox too, whatever is shown.
    pub(super) fn described_key(&self, key: &MessageKey) -> Option<String> {
        let s = &self.session;
        s.known_summary(key).map(message_line).or_else(|| s.outbox_summary(key).as_ref().map(message_line))
    }

    /// The messages a command names (`named`, their keys): the first by what they are, and how many
    /// more (found in the eighth review: past the fifth, nothing said there were). For one that
    /// takes mail of any folder, where they are too, each folder of those only counted among them:
    /// what isn't in the list in front of the user could be taken for what is. Said under the message
    /// it's of, in the same line of the question: a notification has room for the first three, and
    /// where a move goes to is after them.
    pub(super) fn described_named(&self, command: &str, named: &[&str]) -> Vec<String> {
        let s = &self.session;
        let anywhere = mailcraft_engine::agents::KEYS_ANYWHERE.contains(&command);
        let keys: Vec<MessageKey> = named.iter().filter_map(|k| MessageKey::from_id(k)).collect();
        let place = |k: &MessageKey| {
            let account = s.account(&k.account).filter(|_| anywhere)?;
            let folder = s.folder(&k.account, &k.folder)?;
            // As the folder pane has them: Deleted Items, whatever its server calls it.
            let named = if folder.role == FolderRole::Other {
                crate::dialogs::path_label(&folder.path, folder.delimiter)
            } else {
                crate::i18n::folder(folder)
            };
            let owner = crate::panes::feeds::heading(account).unwrap_or_else(|| account.shown_name().to_string());
            Some(tf!("Inside {folder} ({account})", folder = whole(&named), account = whole(&owner)))
        };
        let one_place = keys.iter().all(|k| keys.first().is_some_and(|f| (&f.account, &f.folder) == (&k.account, &k.folder)));
        let under = |line: String, place: Option<String>| place.map_or_else(|| line.clone(), |p| format!("{line}\n{p}"));
        let mut out: Vec<String> = Vec::new();
        for k in keys.iter().take(SHOWN) {
            out.extend(self.described_key(k).map(|m| under(m, place(k).filter(|_| !one_place))));
        }
        if named.len() > SHOWN {
            out.push(tf!("And {count} more", count = named.len() - SHOWN));
            let mut said = std::collections::HashSet::new();
            out.extend(keys.iter().skip(SHOWN).filter(|k| said.insert((&k.account, &k.folder))).filter_map(place));
        } else if one_place && let Some(last) = out.pop() {
            // All of one folder: said once, under the last.
            out.push(under(last, keys.first().and_then(place)));
        }
        out
    }

    /// The occurrence of the event `uid` that starts at `at` in its series, as it is: moved or
    /// renamed, it isn't as the series has it (found in the twenty-ninth review).
    pub(super) fn described_occurrence(&self, command: &str, account: Option<&str>, uid: &str, at: i64) -> Vec<String> {
        let s = &self.session;
        let when = |t: i64| crate::i18n::date(&mailcraft_engine::model::dates::full_time(t, &s.clock));
        vec![match s.occurrence_named(command, account, uid, at) {
            Some(e) => tf!("This occurrence: “{name}”, {when}", name = shown(&e.summary), when = when(e.start)),
            None => tf!("This occurrence: {when}", when = when(at)),
        }]
    }

    /// What goes of a meeting passed on besides its name: the one occurrence that goes alone, as
    /// it is, or its changed ones, which go with it.
    pub(super) fn described_parts(&self, p: &mailcraft_engine::PassedOn) -> Vec<String> {
        let when = |t: i64| crate::i18n::date(&mailcraft_engine::model::dates::full_time(t, &self.session.clock));
        if let Some(at) = p.occurrence {
            return vec![match p.sent.first() {
                Some(e) => tf!("This occurrence: “{name}”, {when}", name = shown(&e.summary), when = when(e.start)),
                None => tf!("This occurrence: {when}", when = when(at)),
            }];
        }
        let others: Vec<_> = p.sent.iter().filter(|e| e.recurrence_id != p.meeting.recurrence_id).collect();
        let named = |e: &&mailcraft_engine::model::ical::CalEvent| tf!("Event: “{name}”, {when}", name = shown(&e.summary), when = when(e.start));
        let mut out: Vec<String> = others.iter().take(SHOWN).map(named).collect();
        if others.len() > SHOWN {
            out.push(tf!("And {count} more", count = others.len() - SHOWN));
        }
        out
    }

    /// The messages Send now in the Outbox sends (found in the twenty-ninth review: asked
    /// about with no word of them, or by the raw key of one).
    fn described_outbox(&self, key: Option<&str>) -> Vec<String> {
        let s = &self.session;
        let going = s.outbox_going(key.and_then(MessageKey::from_id).as_ref());
        let mut out = Vec::new();
        for g in going.iter().take(SHOWN) {
            out.push(tf!("Subject: “{subject}”", subject = shown(&g.subject)));
            let some = |who: &str| (!who.trim().is_empty()).then(|| people(who));
            out.extend(some(&g.to).map(|who| tf!("To: {who}", who = who)));
            out.extend(some(&g.cc).map(|who| tf!("Cc: {names}", names = who)));
            out.extend(some(&g.bcc).map(|who| tf!("Bcc: {names}", names = who)));
            if let Some(at) = g.held_until {
                let when = crate::i18n::date(&mailcraft_engine::model::dates::full_time(at, &s.clock));
                out.push(tf!("It was to wait until {when}", when = when));
            }
        }
        if going.len() > SHOWN {
            out.push(tf!("And {count} more", count = going.len() - SHOWN));
        }
        out
    }

    pub(super) fn described_acted_on(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        match command {
            "edit.undo" => self.described_undo(),
            "outbox.send" => self.described_outbox(text("key")),
            // With no key, every one due.
            "reminders.dismiss" | "reminders.snooze" => {
                let due = s.due_reminders(s.clock.now);
                let named: Vec<_> = due.iter().filter(|r| text("key").is_none_or(|k| r.key == k)).collect();
                let mut out: Vec<String> = named.iter().take(SHOWN).map(|r| tf!("Reminder: {name}", name = whole(&r.summary))).collect();
                if named.len() > SHOWN {
                    out.push(tf!("And {count} more", count = named.len() - SHOWN));
                }
                out
            }
            "folderPane.move" => {
                let (account, shared) = text("key").map(|k| k.split_once('|').map_or((k, None), |(a, m)| (a, Some(m)))).unwrap_or_default();
                let mut out: Vec<String> = shared.map(|m| tf!("Shared mailbox: {address}", address = whole(m))).into_iter().collect();
                out.extend(s.account(account).map(|a| tf!("Account: {email}", email = shown(&a.config.email))));
                out
            }
            // The message it switches to.
            "compose.activate" => self.described_message(command, params),
            // Which way it goes, as the run has it: by the first one named.
            "mail.toggleRead" => {
                let first = params.get("keys").and_then(|k| k.get(0)).and_then(Value::as_str).and_then(MessageKey::from_id);
                let seen = first.and_then(|k| s.known_summary(&k).map(|m| m.flags.seen));
                seen.map(|seen| tf!("Action: {action}", action = tl!(if seen { "Mark unread" } else { "Mark read" }))).into_iter().collect()
            }
            // Its flag taken off, unless it's given one (the other way isn't how this one goes).
            "mail.flag" => followed_up(params),
            "todo.flag" if !followed_up(params).is_empty() => followed_up(params),
            "todo.flag" => {
                let on = params.get("on").and_then(Value::as_bool).unwrap_or(false);
                vec![tf!("Action: {action}", action = if on { tl!("Flag") } else { tl!("Unflag") })]
            }
            _ => Vec::new(),
        }
    }

    /// Whom it mails besides: a meeting's guests or organizer, whom a reaction goes to (found in
    /// the twenty-eighth review: a meeting deleted or moved mailed its guests, never said).
    pub(super) fn described_told(&self, command: &str, params: &Value) -> Vec<String> {
        use mailcraft_engine::cmd::Told;
        use mailcraft_engine::model::EmailAddress;
        let who = |to: &[EmailAddress]| people(&to.iter().map(EmailAddress::to_string).collect::<Vec<_>>().join("; "));
        match self.session.as_agent().told_by(command, params) {
            Some(Told::Guests(to)) => vec![tf!("Its guests are told by mail: {who}", who = who(&to))],
            Some(Told::Organizer(to)) => vec![tf!("The organizer is told by mail: {who}", who = who(&[to]))],
            Some(Told::People(to)) => vec![tf!("To: {who}", who = who(&to))],
            None => Vec::new(),
        }
    }

    /// The change Undo puts back: the last, which may be the user's own.
    fn described_undo(&self) -> Vec<String> {
        let s = self.session.as_agent();
        let Some(last) = s.undo.last() else { return Vec::new() };
        let messages = |keys: Vec<&MessageKey>| {
            let mut seen: Vec<&MessageKey> = Vec::new();
            for k in keys {
                if seen.len() > SHOWN * 200 {
                    break;
                }
                if !seen.contains(&k) {
                    seen.push(k);
                }
            }
            let mut out: Vec<String> = seen.iter().take(SHOWN).filter_map(|k| s.known_summary(k)).map(message_line).collect();
            if seen.len() > SHOWN {
                out.push(tf!("And {count} more", count = seen.len() - SHOWN));
            }
            out
        };
        match last {
            Undo::Move { moves } => {
                let count: usize = moves.iter().map(|(_, _, messages)| messages.len()).sum();
                let mut out = vec![tf!("Messages moved back to where they were: {count}", count = count)];
                for (_, now, messages) in moves.iter().take(SHOWN) {
                    let mut to: Vec<String> = messages.iter().map(|(_, to)| whole(to)).collect();
                    to.sort_unstable();
                    to.dedup();
                    to.truncate(SHOWN);
                    out.push(format!("{} → {}", whole(now), to.join(", ")));
                }
                out
            }
            Undo::Ops { ops } | Undo::FollowUp { ops, .. } => {
                let mut out = vec![tl!("Flags, categories and read marks put back as they were").to_string()];
                let keys = ops.iter().flat_map(|(_, ops)| ops).flat_map(op_keys).collect();
                out.extend(messages(keys));
                out
            }
            Undo::Folder { to, .. } => vec![tf!("Folder put back: {folder}", folder = whole(to))],
            Undo::Subject { key, subject } => {
                let mut out = messages(vec![key]);
                out.push(tf!("Subject: “{subject}”", subject = whole(subject)));
                out
            }
            Undo::Favorite(f) => {
                let name = match f {
                    Favorite::All(role) => match role {
                        FolderRole::Sent => tl!("All Sent"),
                        FolderRole::Trash => tl!("All Deleted Items"),
                        FolderRole::Junk => tl!("All Junk Email"),
                        _ => tl!("All Inboxes"),
                    }
                    .to_string(),
                    Favorite::Folder { folder, .. } => whole(&folder.folder),
                };
                vec![tf!("Put back in Favorites: {name}", name = name)]
            }
        }
    }
}

/// The messages a change is of.
fn op_keys(op: &Op) -> Vec<&MessageKey> {
    match op {
        Op::SetFlag { keys, .. } | Op::SetFollowUp { keys, .. } | Op::SetReminder { keys, .. } | Op::SetKeyword { keys, .. } => keys.iter().collect(),
        Op::SetSubject { key, .. } => vec![key],
        _ => Vec::new(),
    }
}
