//! What an agent's question says of the message being written, when what the user wrote in it
//! would go (GHSA-j6hp-9m89-5m2c, found in the twentieth review): thrown away, replaced or
//! emptied, a file of theirs taken out; or messages no longer saved as they're written. And (in
//! the twenty-first) a message of theirs taken back out of the Outbox, which isn't sent; (in the
//! twenty-second) what they wrote in a note, task or contact, replaced or cleared; (in the
//! twenty-fourth) whom their message goes to or from, where replies go, its read receipt, when
//! it goes and its files, each as it was and as it would be; (in the twenty-fifth) a recipient
//! picked in a name's place, and what goes into it: messages, a picture, pasted text, a
//! template or a signature.

use serde_json::Value;

use super::shown::{people, person, shown, whole};
use crate::*;

impl MailApp {
    /// What the user wrote that the command lets go of: the message, its subject and text,
    /// each field it replaces as it is and as it would be, the file it takes out.
    pub(super) fn described_writing(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        if command == "options.saveDrafts" {
            if params.get("minutes").and_then(Value::as_u64) != Some(0) {
                return Vec::new();
            }
            return vec![tl!("Messages you're writing are no longer saved in Drafts as you write").to_string()];
        }
        if matches!(command, "note.update" | "task.update" | "task.regroup" | "contact.update" | "event.update") {
            return s.text_replaced(command, params).iter().flat_map(|r| Self::described_field(command, r)).collect();
        }
        if command == "outbox.undoSend" || command == "outbox.edit" {
            let taken = if command == "outbox.undoSend" {
                s.undo_hold(params.get("id").and_then(Value::as_u64)).map(|h| (h.compose.subject.clone(), h.compose.to.clone()))
            } else {
                let key = text("key").and_then(mailcraft_engine::model::MessageKey::from_id).or_else(|| s.reading.as_ref().map(|r| r.key.clone()));
                key.and_then(|k| s.outbox_summary(&k)).map(|m| (m.subject.clone(), mailcraft_engine::model::addr::format_field(&m.to)))
            };
            let Some((subject, to)) = taken else { return Vec::new() };
            return vec![
                tf!("Subject: “{subject}”", subject = shown(&subject)),
                tf!("To: {who}", who = people(&to)),
                tl!("Not sent: it comes back to be written").to_string(),
            ];
        }
        let Some(c) = s.compose.as_ref() else { return Vec::new() };
        match command {
            "compose.close" if params.get("save").and_then(Value::as_bool) != Some(false) => {
                // One to be encrypted is kept in Drafts only encrypted, else on this computer.
                let kept = match (s.kept_here(c), s.draft_refused(c)) {
                    (true, true) => {
                        tl!("With no certificate or key to encrypt it with, it isn't saved in Drafts: it's kept on this computer if you save it.")
                    }
                    (true, false) => tl!("The message is kept in Drafts, encrypted, if you save it."),
                    (false, _) => tl!("Closed, and kept in Drafts"),
                };
                vec![tf!("Subject: “{subject}”", subject = shown(&c.subject)), kept.to_string()]
            }
            "compose.discard" | "compose.close" => vec![
                tf!("Subject: “{subject}”", subject = shown(&c.subject)),
                tf!("Text: {text}", text = whole(&c.body)),
                tl!("Thrown away with what you wrote in it: it can't be undone").to_string(),
            ],
            "compose.update" => {
                let changes = s.compose_changes(params);
                let fields = [("to", &c.to), ("cc", &c.cc), ("bcc", &c.bcc), ("subject", &c.subject), ("body", &c.body), ("replyTo", &c.reply_to)];
                let mut out = Vec::new();
                for (k, now) in fields {
                    // Said as it was and as it would be, below.
                    if changes.contains(&k) {
                        continue;
                    }
                    let Some(new) = text(k).filter(|new| !now.trim().is_empty() && new != now) else { continue };
                    out.extend(Self::replaced(now, new));
                }
                for k in changes {
                    let (was, now) = self.how_it_goes(c, k, params);
                    out.push(tf!("Was: {text}", text = was));
                    out.push(tf!("Now: {text}", text = now));
                }
                out
            }
            "compose.attach" => {
                let given = text("name").or_else(|| text("path").map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p))).unwrap_or_default();
                let names: Vec<String> = c.attachments.iter().map(|f| whole(&f.name)).collect();
                let files = |names: &[String]| {
                    let list = if names.is_empty() { tl!("None").to_string() } else { names.join(", ") };
                    tf!("Files: {names}", names = list)
                };
                let mut after = names.clone();
                after.push(whole(given));
                vec![tf!("Was: {text}", text = files(&names)), tf!("Now: {text}", text = files(&after))]
            }
            "compose.pickName" => {
                let field = text("field").unwrap_or_default();
                let now = match field {
                    "to" => &c.to,
                    "cc" => &c.cc,
                    "bcc" => &c.bcc,
                    _ => return Vec::new(),
                };
                let person = mailcraft_engine::model::EmailAddress {
                    name: text("name").unwrap_or_default().to_string(),
                    email: text("email").unwrap_or_default().to_string(),
                };
                let Some(after) = mailcraft_engine::model::addr::check_names::pick(now, text("typed").unwrap_or_default(), &person) else {
                    return Vec::new();
                };
                let box_ = |v: &str| {
                    let who = if v.trim().is_empty() { tl!("None").to_string() } else { people(v) };
                    match field {
                        "to" => tf!("To: {who}", who = who),
                        "cc" => tf!("Cc: {names}", names = who),
                        _ => tf!("Bcc: {names}", names = who),
                    }
                };
                vec![tf!("Was: {text}", text = box_(now)), tf!("Now: {text}", text = box_(&after))]
            }
            "compose.attachMessages" => {
                let keys: Vec<mailcraft_engine::model::MessageKey> = match params.get("keys").and_then(Value::as_array) {
                    Some(list) => list.iter().filter_map(Value::as_str).filter_map(mailcraft_engine::model::MessageKey::from_id).collect(),
                    None => s.selection.clone(),
                };
                let subject = |k| s.known_summary(k).map(|m| m.subject.clone()).or_else(|| s.outbox_summary(k).map(|m| m.subject));
                let names: Vec<String> = keys.iter().filter_map(subject).map(|m| shown(&m)).collect();
                vec![tf!("Messages attached: {names}", names = names.join("; "))]
            }
            "compose.insertPicture" => {
                let given = text("name").or_else(|| text("path").map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p))).unwrap_or_default();
                vec![tf!("Goes into your message: {text}", text = whole(given))]
            }
            "compose.pasteHtml" => {
                let html = text("html").unwrap_or_default();
                let (pasted, _) = mailcraft_engine::mime::rich::from_rich(&mailcraft_engine::mime::html_to_rich(html));
                vec![tf!("Goes into your message: {text}", text = whole(&pasted))]
            }
            "compose.insertTemplate" => match s.template(text("title").unwrap_or_default()) {
                Some(t) => vec![tf!("Goes into your message: {text}", text = whole(&t.parts().0))],
                None => Vec::new(),
            },
            "compose.insertSignature" => match s.signature_to_insert(text("name")) {
                Some(g) => vec![tf!("Goes into your message: {text}", text = whole(&mailcraft_engine::Session::signature_text(Some(&g), true)))],
                None => Vec::new(),
            },
            "compose.removeAttachment" => {
                let at = params.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
                at.and_then(|i| c.attachments.get(i)).map(|f| tf!("File taken out: {name}", name = whole(&f.name))).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// That the message is no longer to be encrypted with what the command changes, or isn't
    /// and an agent was given text of one that was: it's saved in Drafts in clear.
    pub(super) fn described_encryption(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        match s.encryption_lost(command, params) {
            Some(mailcraft_engine::Reach::Missing { who, .. }) => {
                vec![tf!("Not encrypted any more: there's no certificate or OpenPGP key for {names}", names = whole(&who.join(", ")))]
            }
            Some(_) => vec![tl!("Not encrypted any more").to_string()],
            None if s.agents_text_in_clear(command, params) => {
                vec![tl!("An AI agent has seen an encrypted message, and this one isn't encrypted").to_string()]
            }
            None => Vec::new(),
        }
    }

    /// How message `c` goes, as `compose.update`'s param `k` would change it: as it is, and as
    /// it would be with `params`.
    fn how_it_goes(&self, c: &mailcraft_engine::Compose, k: &str, params: &Value) -> (String, String) {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let list = |v: &str| if v.trim().is_empty() { tl!("None").to_string() } else { people(v) };
        let own = |account: &str| s.account(account).map(|a| a.config.new_mail_from().to_string()).unwrap_or_default();
        let sender = |from: &str, account: &str| if from.trim().is_empty() { own(account) } else { from.trim().to_string() };
        let when = |at: Option<i64>| match at {
            Some(at) => tf!("Sent no sooner than {when}", when = crate::i18n::date(&mailcraft_engine::model::dates::full_time(at, &s.clock))),
            None => tl!("Sent at once").to_string(),
        };
        let receipt = |on: bool| if on { tl!("A read receipt is asked for") } else { tl!("No read receipt is asked for") }.to_string();
        match k {
            "to" => (tf!("To: {who}", who = list(&c.to)), tf!("To: {who}", who = list(&text("to")))),
            "cc" => (tf!("Cc: {names}", names = list(&c.cc)), tf!("Cc: {names}", names = list(&text("cc")))),
            "bcc" => (tf!("Bcc: {names}", names = list(&c.bcc)), tf!("Bcc: {names}", names = list(&text("bcc")))),
            "replyTo" => (tf!("Replies go to: {who}", who = list(&c.reply_to)), tf!("Replies go to: {who}", who = list(&text("replyTo")))),
            "from" | "account" => {
                let account = params.get("account").and_then(Value::as_str).unwrap_or(&c.account);
                let from = params.get("from").and_then(Value::as_str).unwrap_or(if account == c.account { &c.from } else { "" });
                (tf!("From: {who}", who = person(&sender(&c.from, &c.account))), tf!("From: {who}", who = person(&sender(from, account))))
            }
            "readReceipt" => (receipt(c.read_receipt), receipt(params.get("readReceipt").and_then(Value::as_bool).unwrap_or(c.read_receipt))),
            "sendAfter" => (when(c.send_after), when(params.get("sendAfter").and_then(Value::as_i64).filter(|at| *at > 0))),
            _ => (String::new(), String::new()),
        }
    }

    /// What the user wrote, `was`, and what goes in its place.
    pub(super) fn replaced(was: &str, now: &str) -> [String; 2] {
        let with = if now.trim().is_empty() { tl!("Nothing goes in its place").to_string() } else { tf!("With: {text}", text = whole(now)) };
        [tf!("Replaces what you wrote: {text}", text = whole(was)), with]
    }
}
