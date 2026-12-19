//! What an AI agent's command acts on that its params don't hold: as it was when the user was
//! asked, told from as it is when they allow it (GHSA-j6hp-9m89-5m2c, found in the
//! twenty-seventh review: what a question said was worked out once, and few commands were tied
//! to anything).

use mailcraft_model::MessageKey;
use serde_json::{Value, json};

use crate::Session;

impl Session {
    /// What `command` with `params` acts on, by what it is: the message being written, for every
    /// command on it; the change Undo puts back, by its place (two can read alike); the event,
    /// task, note or contact named, whole; the reminders due, where none is named; the message
    /// Undo Send takes back; the Outbox's messages, each row's by what it is, and those Send now
    /// sends; the version of a meeting passed on; and an account's settings. Another, or the same one changed since, reads
    /// otherwise. Nothing in it changes by itself.
    pub fn acted_on_digest(&self, command: &str, params: &Value) -> String {
        let text = |k: &str| params.get(k).and_then(Value::as_str).filter(|v| !v.trim().is_empty());
        let id = params.get("id").and_then(Value::as_u64);
        let writing: Vec<Option<String>> = match command {
            "compose.activate" => vec![id.and_then(|id| self.writing_digest(id))],
            "compose.keepAll" => self.all_composes().map(|c| self.writing_digest(c.id)).collect(),
            c if self.registry().get(c).is_some_and(|c| c.acts_on_message()) => {
                vec![self.compose.as_ref().and_then(|c| self.writing_digest(c.id))]
            }
            _ => Vec::new(),
        };
        let undo = (command == "edit.undo").then_some((self.undo_given, self.undo.len()));
        let held = (command == "outbox.undoSend").then(|| self.undo_hold(id).map(|h| h.id));
        let reminders = (command.starts_with("reminders.") && text("key").is_none())
            .then(|| self.due_reminders(self.clock.now).into_iter().map(|r| r.key).collect::<Vec<_>>());
        // A row of the Outbox is another message once one above it goes (found in the
        // twenty-ninth review: Send now on a row sent whichever was there by then).
        let keys = params.get("keys").and_then(Value::as_array).into_iter().flatten().chain(params.get("key"));
        let named: Vec<MessageKey> = keys.filter_map(Value::as_str).filter_map(MessageKey::from_id).collect();
        let open = || self.reading.as_ref().map(|r| r.key.clone());
        let rows = named.iter().cloned().chain((command == "outbox.edit" && named.is_empty()).then(open).flatten());
        let rows: Vec<_> = rows.filter(|k| k.folder == crate::session::OUTBOX).map(|k| self.outbox_entry(&k).map(|(a, i)| (a, i.id))).collect();
        let going = (command == "outbox.send").then(|| self.outbox_going(named.first()).into_iter().map(|g| (g.account, g.id)).collect::<Vec<_>>());
        let meeting = self.meeting_passed_on(command, params);
        // An invitation answered is, where the calendar has its meeting, that one's answer.
        let answered = (command == "invite.respond").then(|| self.invite()).flatten().map(|i| i.event.uid);
        let uid = text("uid").or(meeting.as_ref().map(|m| m.meeting.uid.as_str())).or(answered.as_deref());
        let account = text("account").filter(|_| command.starts_with("account.")).and_then(|a| self.account(a)).map(|a| &a.config);
        json!([writing, undo, held, reminders, rows, going, meeting, account, uid.map(|uid| self.items_as_kept(uid))]).to_string()
    }

    /// Every event, task, note and contact here called `uid`, as it's kept: not where the server
    /// has it, which a sync changes by itself.
    fn items_as_kept(&self, uid: &str) -> Vec<String> {
        let mut out = Vec::new();
        for (account, p) in &self.pim {
            let mut add = |item: Value| out.push(format!("{account} {item}"));
            p.events.iter().filter(|e| e.event.uid == uid).for_each(|e| add(json!([e.calendar, e.event])));
            p.tasks.iter().filter(|t| t.task.uid == uid).for_each(|t| add(json!(t.task)));
            p.notes.iter().filter(|n| n.note.uid == uid).for_each(|n| add(json!(n.note)));
            p.cards.iter().filter(|c| c.card.uid == uid).for_each(|c| add(json!([c.book, c.card])));
        }
        // The accounts come in no order of their own.
        out.sort_unstable();
        out
    }
}
