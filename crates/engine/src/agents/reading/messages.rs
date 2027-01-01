//! `read_message` and `read_messages`: messages read whole, by their keys.

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use mailcraft_model::dates::Clock;
use mailcraft_model::summary::SharedSummary;

use super::*;
use crate::session::FolderAside;
use crate::store::Store;

/// The most message ids of a conversation one message's answer lists (its last: the nearest).
pub(super) const REFERENCES_MAX: usize = 50;
/// The most files it lists, and the most characters of each header's people and of an id.
const FILES_MAX: usize = 200;
const PEOPLE_CHARS: usize = 20_000;
const ID_CHARS: usize = 1000;
/// The most characters its keys hold together: far more than twenty messages' take.
const KEYS_CHARS_MAX: usize = 20_000;

/// The last [`REFERENCES_MAX`] of a message's references.
fn nearest(references: &[String]) -> &[String] {
    references.get(references.len().saturating_sub(REFERENCES_MAX)..).unwrap_or_default()
}

/// Where a message's source is.
enum Source {
    /// Here: a file opened.
    Here(Arc<[u8]>),
    /// In the Outbox: its account and its id there.
    Outbox(String, u64),
    Cache,
}

/// A message to read.
struct Asked {
    key: MessageKey,
    source: Source,
    /// Its folder as it's named, for one not downloaded.
    folder: String,
}

/// Messages to read, on any thread.
struct Reading {
    store: Option<Store>,
    clock: Clock,
    /// The lists of the folders they're in.
    folders: HashMap<(String, String), FolderAside>,
    /// Those asked for, by key.
    lists: HashMap<(String, String), HashMap<MessageKey, SharedSummary>>,
}

impl Session {
    pub(super) fn agent_message(&mut self, args: &Value) -> Result<AgentReading, String> {
        let id = text(args, "key").ok_or("say which message (its key)")?.to_string();
        let asked = self.agent_asked(&id)?;
        let mut reading = self.agent_messages_aside(std::iter::once(&asked.key));
        Ok(self.agent_work(move |_| {
            let read = reading.read(&id, &asked);
            Box::new(|_| read)
        }))
    }

    /// The messages `keys` name, in that order, each once (however its key is spelt) and as
    /// `read_message` reads it: one that can't be read is its key and why, beside the others.
    /// They hold [`TEXT_MAX`] characters between them, recipients, files' names and what can't
    /// be read too (a message can have any number): the first message is read whatever it holds,
    /// and from the first one that no longer fits, the keys left are `notRead`.
    pub(super) fn agent_messages_read(&mut self, args: &Value) -> Result<AgentReading, String> {
        let keys = args.get("keys").and_then(Value::as_array).filter(|k| !k.is_empty()).ok_or("say which messages (their keys)")?;
        if keys.len() > KEYS_MAX {
            return Err(format!("at most {KEYS_MAX} messages in one call, not {}", keys.len()));
        }
        // What can't be read and what's left say their keys again: of any length, so would the answer be.
        if keys.iter().map(|k| k.to_string().chars().count()).sum::<usize>() > KEYS_CHARS_MAX {
            return Err(format!("the keys are too long: at most {KEYS_CHARS_MAX} characters together"));
        }
        let (mut asked, mut seen) = (Vec::new(), HashSet::new());
        for k in keys {
            let id = k.as_str().map(str::trim).filter(|s| !s.is_empty());
            if id.is_some_and(|id| !seen.insert(MessageKey::from_id(id).map_or_else(|| id.to_string(), |k| k.to_id()))) {
                continue;
            }
            let message = id.ok_or_else(|| "say which message (its key)".to_string()).and_then(|id| Ok((id.to_string(), self.agent_asked(id)?)));
            asked.push((id.map_or_else(|| k.clone(), |id| json!(id)), message));
        }
        let mut reading = self.agent_messages_aside(asked.iter().filter_map(|(_, m)| m.as_ref().ok()).map(|(_, a)| &a.key));
        Ok(self.agent_work(move |go_on| {
            let (mut messages, mut not_read) = (Vec::new(), Vec::new());
            let (mut spent, mut read_one) = (0usize, false);
            for (key, message) in asked {
                if !not_read.is_empty() || (read_one && !go_on()) {
                    not_read.push(key);
                    continue;
                }
                let read = message.and_then(|(id, asked)| reading.read(&id, &asked));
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
            Box::new(move |_| Ok(answer))
        }))
    }

    /// The message `id` names, when agents may read it.
    fn agent_asked(&self, id: &str) -> Result<Asked, String> {
        let key = MessageKey::from_id(id).ok_or_else(|| format!("`{id}` isn't a message's key"))?;
        if !self.agent_sees(&key.account) {
            return Err(format!("no message `{id}`"));
        }
        if let Some(why) = self.agent_cant_read(&key.account) {
            return Err(format!("`{id}` can't be read now: {why}"));
        }
        let source = if let Some(f) = self.opened_files.iter().find(|f| f.key == key) {
            Source::Here(f.raw.clone())
        } else if let Some((account, item)) = self.outbox_entry(&key) {
            Source::Outbox(account, item.id)
        } else {
            Source::Cache
        };
        let folder = self.agent_folder_name(&key.account, &key.folder);
        Ok(Asked { key, source, folder })
    }

    /// What reading the messages `keys` name takes of the session.
    fn agent_messages_aside<'a>(&self, keys: impl Iterator<Item = &'a MessageKey>) -> Reading {
        let at: HashSet<(String, String)> = keys.map(|k| (k.account.clone(), k.folder.clone())).collect();
        let folders = self.folders_aside(at).into_iter().map(|f| ((f.account.clone(), f.folder.clone()), f)).collect();
        Reading { store: self.store.clone(), clock: self.clock, folders, lists: HashMap::new() }
    }
}

impl Reading {
    /// The summary of the message `key`, as its folder's list has it.
    fn summary(&mut self, key: &MessageKey) -> Option<SharedSummary> {
        let at = (key.account.clone(), key.folder.clone());
        if let Some(mut folder) = self.folders.remove(&at) {
            let list = folder.list(self.store.as_ref()).unwrap_or_default();
            self.lists.insert(at.clone(), list.into_iter().map(|m| (m.key.clone(), m)).collect());
        }
        self.lists.get(&at)?.get(key).cloned()
    }

    fn source(&self, asked: &Asked) -> Option<Arc<[u8]>> {
        let store = self.store.as_ref();
        match &asked.source {
            Source::Here(raw) => Some(raw.clone()),
            Source::Outbox(account, id) => store?.outbox_raw(account, *id).map(Arc::from),
            Source::Cache => store?.read_body(&asked.key).map(Arc::from),
        }
    }

    /// The message `id` names, as agents read it.
    fn read(&mut self, id: &str, asked: &Asked) -> Result<Value, String> {
        let summary = self.summary(&asked.key);
        let Some(raw) = self.source(asked) else {
            let s = summary.ok_or_else(|| format!("no message `{id}`"))?;
            let mut v = summary_json(&s, &asked.folder, &self.clock);
            v["downloaded"] = json!(false);
            let id = |id: &String| cut(id, ID_CHARS);
            v["messageId"] = json!(id(&s.message_id));
            // Microsoft 365's list of a folder doesn't have these two: left out, as an answer
            // there would read as the start of a conversation.
            if !s.in_reply_to.is_empty() || !s.references.is_empty() {
                v["inReplyTo"] = json!(id(&s.in_reply_to));
                v["references"] = json!(nearest(&s.references).iter().map(id).collect::<Vec<_>>());
            }
            return Ok(v);
        };
        // One a parser trips on is told beside the others.
        let parsed = catch_unwind(AssertUnwindSafe(|| mailcraft_mime::parse_seen(&raw))).ok().flatten();
        let (m, seen) = parsed.ok_or("the message couldn't be read")?;
        let mut body: String = seen.text.chars().take(TEXT_MAX).collect();
        if seen.text.chars().nth(TEXT_MAX).is_some() {
            body.push_str("\n[…]");
        }
        let people = |list: &[mailcraft_model::EmailAddress]| cut(&mailcraft_model::addr::format_list(list), PEOPLE_CHARS);
        let id = |id: &String| cut(id, ID_CHARS);
        let mut answer = json!({
            "key": asked.key.to_id(),
            "downloaded": true,
            "from": cut(&m.from.to_string(), RECIPIENTS_CHARS),
            "to": people(&m.to),
            "cc": people(&m.cc),
            "bcc": people(&m.bcc),
            "replyTo": people(&m.reply_to),
            "date": m.date,
            "when": mailcraft_model::dates::full_time(m.date, &self.clock),
            "subject": cut(&m.subject, RECIPIENTS_CHARS),
            "messageId": id(&m.message_id),
            "inReplyTo": id(&m.in_reply_to),
            "references": nearest(&m.references).iter().map(id).collect::<Vec<_>>(),
            "text": body,
            "attachments": m.attachments.iter().take(FILES_MAX).map(|a| json!({"index": a.index, "name": cut(&a.name, NAME_CHARS), "mime": cut(&a.mime, NAME_CHARS), "size": a.size})).collect::<Vec<_>>(),
            "unread": summary.is_some_and(|s| !s.flags.seen),
        });
        if m.attachments.len() > FILES_MAX {
            answer["attachmentsLeftOut"] = json!(m.attachments.len().saturating_sub(FILES_MAX));
        }
        // Said how many, never which: what's hidden is what an attack on an agent is written in.
        if seen.hidden_words > 0 {
            answer["hiddenWords"] = json!(seen.hidden_words);
        }
        if seen.unsure {
            answer["hiddenUnsure"] = json!(true);
        }
        if seen.not_shown {
            answer["textNotShown"] = json!(true);
        }
        Ok(answer)
    }
}
