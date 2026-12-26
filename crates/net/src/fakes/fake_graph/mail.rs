//! The fake's mail: folders, messages, sending and automatic replies, and JSON batches.

use super::*;

impl Data {
    /// `POST /$batch`: each request answered in turn (its own `Prefer` heeded), past the
    /// concurrency cap a 429.
    pub(super) fn batch(&mut self, input: &Value, base: &str) -> Answer {
        let mut out = Vec::new();
        let asks = |r: &Value, id: &Option<String>| {
            id.as_ref().is_some_and(|id| {
                r["url"].as_str().and_then(|u| u.split('?').next()).is_some_and(|u| u.split('/').any(|part| crate::oauth::unpct(part) == *id))
            })
        };
        if input["requests"].as_array().is_some_and(|all| all.iter().any(|r| asks(r, &self.batch_down))) {
            return error(500, "InternalServerError", "");
        }
        for (i, r) in input["requests"].as_array().cloned().unwrap_or_default().into_iter().enumerate() {
            if self.at_once.is_some_and(|n| i >= n) {
                let mut refused = serde_json::Map::new();
                refused.insert("id".into(), r["id"].clone());
                refused.insert("status".into(), json!(429));
                refused.insert("headers".into(), json!({ "retry-after": 1 }));
                refused.insert("body".into(), json!({"error": {"code": "TooManyRequests"}}));
                out.push(Value::Object(refused));
                continue;
            }
            if asks(&r, &self.refused_in_batch) {
                out.push(json!({"id": r["id"], "status": 403, "body": {"error": {"code": "ErrorAccessDenied"}}}));
                continue;
            }
            // Graph reads Prefer from each batch entry's own headers.
            let prefer = r.pointer("/headers/Prefer").and_then(Value::as_str).unwrap_or_default();
            self.asked_immutable = asks_immutable(prefer);
            let b = serde_json::to_vec(&r["body"]).unwrap_or_default();
            let (status, rb, _) = self.route(r["method"].as_str().unwrap_or("GET"), r["url"].as_str().unwrap_or("/"), &b, base);
            let rbody: Value = serde_json::from_slice(&rb).unwrap_or(Value::Null);
            out.push(json!({"id": r["id"], "status": status, "body": rbody}));
        }
        ok(json!({ "responses": out }))
    }

    /// `/me/mailFolders…`: folders listed (paged), made, renamed, moved and deleted, and the
    /// messages in one.
    pub(super) fn on_mail_folders(&mut self, method: &str, parts: &[&str], input: &Value, path: &str, query: &str, base: &str) -> Answer {
        match (method, parts) {
            ("GET", ["me", "mailFolders"]) => {
                // A shared mailbox's (asked for through `/users/{who}/…`) sit under its own
                // root, not the account's one; never two mailboxes' at once in the folders held.
                self.page(
                    self.folders.iter().filter(|f| f.parent == ROOT || f.parent.starts_with(SHARED_ROOT)).map(|f| self.folder_json(f)).collect(),
                    path,
                    query,
                    base,
                )
            }
            ("POST", ["me", "mailFolders"]) => {
                let id = self.folder(input["displayName"].as_str().unwrap_or("?"), None, None);
                ok(json!({ "id": id }))
            }
            ("GET", ["me", "mailFolders", id]) => match self.resolve(id) {
                Some(id) => {
                    let f = self.folders.iter().find(|f| f.id == id).cloned();
                    f.map_or_else(not_found, |f| ok(self.folder_json(&f)))
                }
                None => not_found(),
            },
            ("PATCH", ["me", "mailFolders", id]) => match self.folders.iter_mut().find(|f| f.id == *id) {
                Some(f) => {
                    f.name = input["displayName"].as_str().unwrap_or(&f.name).to_string();
                    ok(json!({ "id": id }))
                }
                None => not_found(),
            },
            ("DELETE", ["me", "mailFolders", id]) => {
                let id = id.to_string();
                self.folders.retain(|f| f.id != id);
                self.messages.retain(|m| m.folder != id);
                (204, Vec::new(), "text/plain")
            }
            ("GET", ["me", "mailFolders", id, "childFolders"]) => {
                let list = self.folders.iter().filter(|f| f.parent == *id).map(|f| self.folder_json(f)).collect();
                self.page(list, path, query, base)
            }
            ("POST", ["me", "mailFolders", id, "childFolders"]) => {
                let id = self.folder(input["displayName"].as_str().unwrap_or("?"), Some(id), None);
                ok(json!({ "id": id }))
            }
            ("POST", ["me", "mailFolders", id, "move"]) => {
                let dest = input["destinationId"].as_str().unwrap_or_default().to_string();
                let dest = if dest == "msgfolderroot" { ROOT.to_string() } else { dest };
                match self.folders.iter_mut().find(|f| f.id == *id) {
                    Some(f) => {
                        f.parent = dest;
                        ok(json!({ "id": id }))
                    }
                    None => not_found(),
                }
            }
            ("GET", ["me", "mailFolders", id, "messages"]) => self.messages_in(id, path, query, base),
            ("GET", ["me", "mailFolders", id, "messages", "delta"]) => self.delta(id, path, query, base),
            _ => not_found(),
        }
    }

    /// A folder's messages, newest first, `$top` a page (`@odata.nextLink`, with `$skip`, for
    /// the rest): those a search's words find, or meeting read and flag conditions.
    fn messages_in(&mut self, id: &str, path: &str, query: &str, base: &str) -> Answer {
        let Some(id) = self.resolve(id) else { return not_found() };
        let mut list: Vec<&Msg> = self.messages.iter().filter(|m| m.folder == id).collect();
        if let Some(o) = param(query, "$orderby")
            && o != "receivedDateTime%20desc"
        {
            return self.refuse(format!("messages asked for in another order than the newest first: {o}"));
        }
        // A search: its words (KQL, the whole in quotes), or read and flag conditions.
        if let Some(s) = param(query, "$search") {
            let s = crate::oauth::unpct(&s);
            let inner = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(&s).replace("\\\"", "\"");
            list.retain(|m| words_match(&inner, &m.raw));
        }
        if let Some(f) = param(query, "$filter") {
            let f = crate::oauth::unpct(&f);
            for cond in f.split(" and ") {
                match cond {
                    "isRead eq false" => list.retain(|m| !m.read),
                    "isRead eq true" => list.retain(|m| m.read),
                    "flag/flagStatus eq 'flagged'" => list.retain(|m| m.flagged),
                    "flag/flagStatus ne 'flagged'" => list.retain(|m| !m.flagged),
                    "hasAttachments eq true" => list.clear(),
                    c if c.starts_with("internetMessageId eq ") => {
                        let id = c.trim_start_matches("internetMessageId eq ").trim_matches('\'').to_string();
                        list.retain(|m| format!("<{}>", mailcraft_mime::written_message_id(&m.raw)) == id);
                    }
                    // When it came (issue #179): its time as Graph writes it compares as text.
                    c if c.starts_with("receivedDateTime ge ") => {
                        let at = c.trim_start_matches("receivedDateTime ge ");
                        list.retain(|m| m.received.as_str() >= at);
                    }
                    c if c.starts_with("receivedDateTime lt ") => {
                        let at = c.trim_start_matches("receivedDateTime lt ");
                        list.retain(|m| m.received.as_str() < at);
                    }
                    _ => {}
                }
            }
        }
        list.sort_by(|a, b| b.received.cmp(&a.received));
        // `$top` a page, `@odata.nextLink` (with `$skip`) for the rest.
        let top: usize = param(query, "$top").and_then(|t| t.parse().ok()).unwrap_or(10);
        let skip: usize = param(query, "$skip").and_then(|s| s.parse().ok()).unwrap_or(0);
        let more = list.len() > skip.saturating_add(top);
        let short = if skip == 0 { self.short_first_page } else { 0 };
        let mut list: Vec<Value> = list.into_iter().skip(skip).take(top).map(|m| self.message_json(m)).collect();
        for m in list.iter_mut().rev().take(short) {
            m["id"] = Value::Null;
        }
        let mut v = json!({ "value": list });
        if more {
            let rest: String = query.split('&').filter(|kv| !kv.starts_with("$skip=")).collect::<Vec<_>>().join("&");
            v["@odata.nextLink"] = json!(format!("{base}{path}?{rest}&$skip={}", skip + top));
        }
        ok(v)
    }

    /// `/me/messages…`: a draft made from MIME; a message read (with its files' list), changed,
    /// moved, deleted, or its source.
    pub(super) fn on_messages(&mut self, method: &str, parts: &[&str], input: &Value, body: &[u8], query: &str) -> Answer {
        match (method, parts) {
            ("POST", ["me", "messages"]) => {
                let raw = unbase64(body);
                let drafts = self.resolve("drafts").unwrap_or_default();
                let id = self.deliver(&drafts, &raw, true, "2030-01-01T00:00:00Z");
                if let Some(m) = self.messages.iter_mut().find(|m| m.id == id) {
                    m.draft = true;
                }
                ok(json!({ "id": id, "parentFolderId": drafts }))
            }
            // With its body and files' list (a message's text first, issue #24).
            // As Graph: `contentId` is a file's own, not every attachment's.
            ("GET", ["me", "messages", _])
                if query.contains("$expand=attachments")
                    && query.split([',', '(', ')', '&']).any(|f| f == "contentId" || (self.no_cast_select && f.ends_with("/contentId"))) =>
            {
                error(
                    400,
                    "BadRequest",
                    "Parsing OData Select and Expand failed: Could not find a property named 'contentId' on type 'microsoft.graph.attachment'.",
                )
            }
            ("GET", ["me", "messages", id]) if query.contains("$expand=attachments") => match self.message(id) {
                Some(m) => {
                    // A file's `contentId` only when it's asked for, as Graph gives what's selected.
                    let content_id = query.contains("fileAttachment/contentId");
                    let mut v = self.message_json(m);
                    let p = mailcraft_mime::parse(&m.raw);
                    v["body"] = json!({"contentType": "text", "content": p.as_ref().map(|p| p.text.clone())});
                    v["attachments"] = json!(p
                        .map(|p| p
                            .attachments
                            .iter()
                            .map(|a| json!({"@odata.type": "#microsoft.graph.fileAttachment", "name": a.name, "contentType": a.mime, "size": a.size, "isInline": a.inline, "contentId": a.content_id.as_ref().filter(|_| content_id)}))
                            .collect::<Vec<_>>())
                        .unwrap_or_default());
                    ok(v)
                }
                None => not_found(),
            },
            ("GET", ["me", "messages", id]) => self.message(id).map_or_else(not_found, |m| ok(self.message_json(m))),
            ("PATCH", ["me", "messages", _]) if self.unchangeable => error(500, "ErrorInternalServerError", "can't change it"),
            ("PATCH", ["me", "messages", _]) if self.patch_conflicts > 0 => {
                self.patch_conflicts -= 1;
                error(
                    412,
                    "ErrorIrresolvableConflict",
                    "The send or update operation could not be performed because the change key passed in the request does not match the current change key for the item.",
                )
            }
            ("PATCH", ["me", "messages", _]) if input.get("subject").is_some() && self.subject_refused == Some(403) => {
                error(403, "ErrorAccessDenied", "Access is denied. Check credentials and try again.")
            }
            ("PATCH", ["me", "messages", _]) if input.get("subject").is_some() && self.subject_refused.is_some() => {
                error(400, "ErrorInvalidPropertyUpdateSentMessage", "Update operation is invalid for property of a sent message.")
            }
            ("PATCH", ["me", "messages", id]) => match self.messages.iter_mut().find(|m| m.id == plain_id(id)) {
                Some(m) => {
                    if let Some(r) = input["isRead"].as_bool() {
                        m.read = r;
                    }
                    // Its subject, as Exchange keeps it (255 characters at most).
                    if let Some(subject) = input["subject"].as_str() {
                        if subject.chars().count() > 255 {
                            return error(400, "ErrorPropertyValidation", "the subject is too long");
                        }
                        m.raw = mailcraft_mime::with_subject(&m.raw, subject);
                    }
                    if let Some(names) = input["categories"].as_array() {
                        m.categories = names.iter().filter_map(Value::as_str).map(str::to_string).collect();
                    }
                    if let Some(f) = input["flag"]["flagStatus"].as_str() {
                        m.flagged = f == "flagged";
                        m.complete = f == "complete";
                    }
                    if let Some(due) = input["flag"].get("dueDateTime") {
                        m.due = due["dateTime"].as_str().map(str::to_string);
                    }
                    for p in input["singleValueExtendedProperties"].as_array().into_iter().flatten() {
                        let (Some(id), Some(value)) = (p["id"].as_str(), p["value"].as_str()) else { continue };
                        m.props.retain(|(i, _)| !i.eq_ignore_ascii_case(id));
                        m.props.push((id.to_string(), value.to_string()));
                    }
                    ok(json!({ "id": id }))
                }
                None => not_found(),
            },
            ("DELETE", ["me", "messages", id]) => {
                let id = plain_id(id).to_string();
                let both = std::mem::take(&mut self.both_go);
                self.messages.retain(|m| m.id != id && !both);
                (204, Vec::new(), "text/plain")
            }
            ("POST", ["me", "messages", id, "move"]) => {
                let dest = input["destinationId"].as_str().and_then(|d| self.resolve(d));
                match (dest, self.messages.iter_mut().find(|m| m.id == plain_id(id))) {
                    (Some(d), Some(m)) => {
                        m.folder = d;
                        let like = m.clone();
                        if let Some(received) = self.twin.take() {
                            let id = self.id("M");
                            self.messages.push(Msg { id, received, ..like });
                        }
                        ok(json!({ "id": id }))
                    }
                    _ => not_found(),
                }
            }
            ("GET", ["me", "messages", id, "$value"]) if self.unreadable.iter().any(|u| u == plain_id(id)) => {
                error(500, "ErrorInternalServerError", "can't read it")
            }
            ("GET", ["me", "messages", id, "$value"]) => match self.message(id) {
                Some(m) => (200, m.raw.clone(), "text/plain"),
                None => not_found(),
            },
            _ => not_found(),
        }
    }

    /// `POST /me/sendMail`: refused for a recipient that isn't there, else sent and filed in
    /// Sent Items (a moment later, when set to).
    pub(super) fn send_mail(&mut self, body: &[u8]) -> Answer {
        let raw = unbase64(body);
        if String::from_utf8_lossy(&raw).contains("nobody@") {
            return error(400, "ErrorInvalidRecipients", "no such recipient");
        }
        if self.file_late {
            self.late.push((std::time::Instant::now() + std::time::Duration::from_secs(1), raw.clone(), self.now_mailbox.clone()));
        } else {
            let sent = self.resolve("sentitems").unwrap_or_default();
            self.deliver(&sent, &raw, true, "2030-01-01T00:00:00Z");
        }
        self.sent.push(raw);
        (202, Vec::new(), "text/plain")
    }

    /// `/me/outlook/masterCategories`: the user's list of categories, read, and one put in it (a
    /// name there already is refused).
    pub(super) fn on_master_categories(&mut self, method: &str, input: &Value) -> Answer {
        if method == "GET" {
            let list: Vec<Value> = self.master.iter().map(|(n, c)| json!({"id": n, "displayName": n, "color": c})).collect();
            return ok(json!({ "value": list }));
        }
        let (Some(name), Some(color)) = (input["displayName"].as_str(), input["color"].as_str()) else {
            return error(400, "ErrorInvalidRequest", "");
        };
        if self.master.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            return error(409, "ErrorDuplicateCategory", "A category with that name is there");
        }
        self.master.push((name.to_string(), color.to_string()));
        ok(json!({ "displayName": name, "color": color }))
    }

    /// The mailbox's own `workingHours`, as Graph gives them.
    fn own_working_hours(&self) -> Value {
        if self.own_hours.is_null() {
            return json!({
                "daysOfWeek": ["monday", "tuesday", "wednesday", "thursday", "friday"],
                "startTime": "08:00:00.0000000",
                "endTime": "17:00:00.0000000",
                "timeZone": {"name": "UTC"}
            });
        }
        self.own_hours.clone()
    }

    /// `/me/mailboxSettings…`: the automatic replies and the work time, read and set.
    pub(super) fn on_mailbox_settings(&mut self, method: &str, parts: &[&str], input: &Value) -> Answer {
        match (method, parts) {
            ("GET", ["me", "mailboxSettings", "automaticRepliesSetting"]) => ok(self.replies.clone()),
            ("GET", ["me", "mailboxSettings", "workingHours"]) => ok(self.own_working_hours()),
            ("PATCH", ["me", "mailboxSettings"]) if input.get("workingHours").is_some() => {
                // What's given replaces what was, as Graph does; an end before the start refused.
                let mut w = self.own_working_hours();
                for (k, v) in input["workingHours"].as_object().into_iter().flatten() {
                    w[k.as_str()] = v.clone();
                }
                // A time of day, as Graph's `Edm.TimeOfDay` is: 24:00 isn't one.
                if ["startTime", "endTime"].iter().any(|k| w[*k].as_str().is_none_or(|t| t.get(..2).is_none_or(|h| h > "23"))) {
                    return error(400, "ErrorInvalidRequest", "Cannot convert the literal to the expected type 'Edm.TimeOfDay'.");
                }
                if w["startTime"].as_str() >= w["endTime"].as_str() {
                    return error(400, "ErrorInvalidTimeSettings", "Start time should occur before end time.");
                }
                // Days come back in lower case, as Graph gives them.
                let days: Vec<Value> =
                    w["daysOfWeek"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|d| json!(d.to_ascii_lowercase())).collect();
                w["daysOfWeek"] = json!(days);
                self.own_hours = w;
                ok(json!({}))
            }
            ("PATCH", ["me", "mailboxSettings"]) => {
                let r = input["automaticRepliesSetting"].clone();
                if r["internalReplyMessage"].as_str() == Some("refuse") {
                    return error(400, "", "refused");
                }
                self.replies = r;
                ok(json!({}))
            }
            _ => not_found(),
        }
    }
}
