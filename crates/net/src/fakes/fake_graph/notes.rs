//! The fake's sticky notes (issue #600), as live mailboxes were seen to answer for them: the
//! `notes` folder isn't listed and answers 404 for itself, while its messages are read and made
//! as any folder's; a text comes back as HTML, and a colour only when it alone is asked for.

use super::*;

/// The colour's property, as Graph names it back: in its own case.
const COLOR: &str = "Integer {0006200e-0000-0000-c000-000000000046} Id 0x8b00";

impl Data {
    /// A note in the mailbox: its id.
    pub fn note(&mut self, html: &str, color: Option<u8>) -> String {
        let id = self.id("SN");
        let note = json!({
            "id": id, "changeKey": "ck1", "subject": "", "body": {"contentType": "html", "content": html},
            "lastModifiedDateTime": "2026-12-01T10:00:00Z", "color": color, "attachments": [],
        });
        self.notes.get_or_insert_default().push(note);
        id
    }

    /// `/me/mailFolders/notes/messages`.
    pub(super) fn notes_folder(&mut self, method: &str, input: &Value, path: &str, query: &str, base: &str) -> Answer {
        let Some(notes) = &self.notes else { return error(404, "ErrorItemNotFound", "The specified object was not found in the store.") };
        if method == "GET" {
            let expand = crate::oauth::unpct(query);
            let color = expand.contains("0x8B00") && !expand.contains(" or ");
            let list = notes.iter().filter(|n| !self.notes_unlisted.contains(&s(n, "id"))).map(|n| {
                let mut n = n.clone();
                if let Some(c) = n["color"].as_u64().filter(|_| color) {
                    n["singleValueExtendedProperties"] = json!([{"id": COLOR, "value": c.to_string()}]);
                }
                n
            });
            return self.page(list.collect(), path, query, base);
        }
        let props = input["singleValueExtendedProperties"].as_array().cloned().unwrap_or_default();
        let prop = |id: &str| props.iter().find(|p| p["id"] == id).and_then(|p| p["value"].as_str()).map(str::to_string);
        if prop("String 0x001A").as_deref() != Some("IPM.StickyNote") {
            return self.refuse("a note made without a note's class: it's a message, which no app shows as a note".into());
        }
        let content = input["body"]["content"].as_str().unwrap_or_default();
        // As Exchange makes HTML of a text: a run of spaces is kept by ones that don't break.
        let text = content.replace('&', "&amp;").replace('<', "&lt;").replace("  ", "&nbsp; ").replace("\r\n", "<br>\r\n");
        let html = input["body"]["contentType"] == "html";
        let page = if html { content.to_string() } else { format!("<html><head></head><body><div class=\"PlainText\">{text}</div></body></html>") };
        let color = prop("Integer {0006200E-0000-0000-C000-000000000046} Id 0x8B00").and_then(|v| v.parse().ok());
        let id = self.note(&page, color);
        if std::mem::take(&mut self.notes_answer_lost) {
            return error(504, "GatewayTimeout", "");
        }
        answer(201, &json!({"id": id, "changeKey": "ck1"}))
    }

    /// `/me/messages/{id}…` of a note.
    pub(super) fn on_note(&mut self, method: &str, parts: &[&str], input: &Value) -> Answer {
        let at = |d: &Data, id: &str| d.notes.iter().flatten().position(|n| n["id"] == id);
        match (method, parts) {
            ("DELETE", ["me", "messages", id]) if self.notes_kept.iter().any(|k| k == id) => error(503, "ServiceUnavailable", ""),
            ("DELETE", ["me", "messages", id]) => match at(self, id) {
                Some(i) => {
                    self.notes.get_or_insert_default().remove(i);
                    (204, Vec::new(), "text/plain")
                }
                None => not_found(),
            },
            ("GET", ["me", "messages", id, "attachments"]) => match at(self, id) {
                Some(i) => ok(json!({ "value": self.notes.iter().flatten().nth(i).map(|n| n["attachments"].clone()) })),
                None => not_found(),
            },
            ("POST", ["me", "messages", _, "attachments"]) if self.notes_take_no_files > 0 => {
                error(self.notes_take_no_files, "ErrorMessageSizeExceeded", "too big")
            }
            ("POST", ["me", "messages", id, "attachments"]) => match at(self, id) {
                Some(i) => {
                    if let Some(files) = self.notes.as_mut().and_then(|n| n.get_mut(i)).and_then(|n| n["attachments"].as_array_mut()) {
                        files.push(input.clone());
                    }
                    answer(201, &json!({"id": "A1"}))
                }
                None => not_found(),
            },
            _ => not_found(),
        }
    }
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}
