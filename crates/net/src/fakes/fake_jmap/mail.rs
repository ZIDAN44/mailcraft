//! The fake's mail methods: `Mailbox/get|set` and `Email/query|get|set|import`.

use super::*;

impl Data {
    /// `Mailbox/get`: those asked for, or all; failing while it's set to.
    pub(super) fn mailbox_get(&mut self, name: &str, want: Option<Vec<String>>) -> (String, Value) {
        if self.fail_mailbox_get > 0 {
            self.fail_mailbox_get -= 1;
            return ("error".into(), json!({"type": "serverUnavailable"}));
        }
        // All of them at once are too many past its maxObjectsInGet too, as Stalwart has it (#580).
        if want.as_ref().map_or(self.mailboxes.len(), Vec::len) > MAX_GET {
            return ("error".into(), json!({"type": "requestTooLarge", "description": "The number of ids requested by the client is too large."}));
        }
        let list: Vec<Value> =
            self.mailboxes.iter().filter(|m| want.as_ref().is_none_or(|w| w.contains(&m.id))).map(|m| self.mailbox_json(m)).collect();
        (name.into(), json!({"accountId": ACCOUNT, "state": "s", "list": list, "notFound": []}))
    }

    /// The mailboxes' `queryState`: another whenever one comes or goes.
    fn mailbox_state(&self) -> String {
        self.mailboxes.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(".")
    }

    /// `Mailbox/query`: the ids, a page of them.
    pub(super) fn mailbox_query(&mut self, name: &str, args: &Value) -> (String, Value) {
        let limit = args["limit"].as_u64().unwrap_or(1000) as usize;
        let position = args["position"].as_u64().unwrap_or(0) as usize;
        // The children first: a page can hold them without the folder they're in.
        let ids: Vec<&str> = self.mailboxes.iter().rev().skip(position).take(limit).map(|m| m.id.as_str()).collect();
        let answer =
            json!({"accountId": ACCOUNT, "queryState": self.mailbox_state(), "ids": ids, "position": position, "total": self.mailboxes.len()});
        // Another program at work on the folders meanwhile.
        if self.fewer_mailboxes > 0 {
            self.fewer_mailboxes -= 1;
            self.mailboxes.pop();
        }
        if self.swapped_mailboxes > 0 {
            self.swapped_mailboxes -= 1;
            self.mailboxes.pop();
            let n = self.mailboxes.len();
            self.mailbox(&format!("Made {n}"), None, None);
            self.mailboxes.rotate_right(1);
        }
        (name.into(), answer)
    }

    /// `Mailbox/set`: mailboxes made, renamed or moved, and destroyed with the mail only in them.
    pub(super) fn mailbox_set(&mut self, name: &str, args: &Value) -> (String, Value) {
        let mut created = Map::new();
        for (k, v) in args.get("create").and_then(Value::as_object).cloned().unwrap_or_default() {
            let id = self.mailbox(v["name"].as_str().unwrap_or("?"), v["parentId"].as_str(), None);
            created.insert(k, json!({"id": id}));
        }
        let mut not_updated = Map::new();
        for (id, v) in args.get("update").and_then(Value::as_object).cloned().unwrap_or_default() {
            match self.mailboxes.iter_mut().find(|m| m.id == id) {
                Some(m) => {
                    m.name = v["name"].as_str().unwrap_or(&m.name).to_string();
                    m.parent = v["parentId"].as_str().map(str::to_string);
                }
                None => {
                    not_updated.insert(id, json!({"type": "notFound"}));
                }
            }
        }
        for id in args.get("destroy").and_then(Value::as_array).cloned().unwrap_or_default() {
            let id = id.as_str().unwrap_or_default().to_string();
            self.mailboxes.retain(|m| m.id != id);
            for e in &mut self.emails {
                e.mailboxes.remove(&id);
            }
            self.emails.retain(|e| !e.mailboxes.is_empty());
        }
        (name.into(), json!({"accountId": ACCOUNT, "created": created, "notUpdated": not_updated}))
    }

    /// `Email/query`: the ids of what meets the filter, newest first, a page of them.
    pub(super) fn email_query(&self, name: &str, args: &Value) -> (String, Value) {
        let mut found: Vec<&Em> = self.emails.iter().filter(|e| self.matches(e, &args["filter"])).collect();
        found.sort_by(|a, b| b.received.cmp(&a.received));
        let limit = args["limit"].as_u64().unwrap_or(1000) as usize;
        let position = args["position"].as_u64().unwrap_or(0) as usize;
        let gone = self.still_listed.iter().map(String::as_str);
        let ids: Vec<&str> = found.iter().map(|e| e.id.as_str()).chain(gone).skip(position).take(limit).collect();
        let mut answer = json!({"accountId": ACCOUNT, "queryState": "q", "ids": ids, "position": position});
        if args["calculateTotal"] == Value::Bool(true) {
            answer["total"] = json!(found.len());
        }
        (name.into(), answer)
    }

    pub(super) fn email_get(&self, name: &str, want: Option<Vec<String>>) -> (String, Value) {
        let want = want.unwrap_or_default();
        // As a server refuses more than its maxObjectsInGet (RFC 8620 §5.1).
        if want.len() > MAX_GET {
            return ("error".into(), json!({"type": "requestTooLarge"}));
        }
        let list: Vec<Value> = want.iter().filter_map(|id| self.email(id)).map(|e| self.email_json(e)).collect();
        // Asked of none: the state alone, as it's to be when mail is put.
        let state = if want.is_empty() { format!("s{}", self.emails.len()) } else { "s".into() };
        (name.into(), json!({"accountId": ACCOUNT, "state": state, "list": list}))
    }

    /// `Email/set`: keywords and mailboxes patched on or off, emails destroyed.
    pub(super) fn email_set(&mut self, name: &str, args: &Value) -> (String, Value) {
        if let Some(max_set) = self.max_set {
            let updated = args["update"].as_object().map_or(0, Map::len);
            let destroyed = args["destroy"].as_array().map_or(0, Vec::len);
            if updated + destroyed > max_set {
                return ("error".into(), json!({"type": "requestTooLarge"}));
            }
        }
        let mut not_updated = Map::new();
        for (id, patch) in args.get("update").and_then(Value::as_object).cloned().unwrap_or_default() {
            let Some(e) = self.emails.iter_mut().find(|e| e.id == id) else {
                not_updated.insert(id, json!({"type": "notFound"}));
                continue;
            };
            for (path, v) in patch.as_object().cloned().unwrap_or_default() {
                let (field, key) = path.split_once('/').unwrap_or((&path, ""));
                let set = if field == "keywords" { &mut e.keywords } else { &mut e.mailboxes };
                if v == Value::Bool(true) {
                    set.insert(key.to_string());
                } else {
                    set.remove(key);
                }
            }
        }
        let mut destroy = Vec::new();
        let mut not_destroyed = Map::new();
        for id in args["destroy"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if self.keep.iter().any(|kept| kept == id) {
                not_destroyed.insert(id.into(), json!({"type": "forbidden"}));
            } else if self.email(id).is_none() {
                not_destroyed.insert(id.into(), json!({"type": "notFound"}));
            } else {
                destroy.push(id);
            }
        }
        let both = !destroy.is_empty() && std::mem::take(&mut self.both_go);
        self.emails.retain(|e| !destroy.contains(&e.id.as_str()) && !both);
        (name.into(), json!({"accountId": ACCOUNT, "notUpdated": not_updated, "destroyed": destroy, "notDestroyed": not_destroyed}))
    }

    /// `Email/import`: emails made from blobs uploaded.
    pub(super) fn email_import(&mut self, name: &str, args: &Value) -> (String, Value) {
        if args.get("ifInState").and_then(Value::as_str).is_some_and(|s| s != format!("s{}", self.emails.len())) {
            return ("error".into(), json!({"type": "stateMismatch"}));
        }
        let mut created = Map::new();
        for (k, v) in args.get("emails").and_then(Value::as_object).cloned().unwrap_or_default() {
            let blob = v["blobId"].as_str().unwrap_or_default().to_string();
            if let Some(has) = self.emails.iter().find(|e| self.one_of_each && self.blobs.get(&e.blob) == self.blobs.get(&blob)) {
                let refused = json!({"type": "alreadyExists", "existingId": has.id});
                return (name.into(), json!({"accountId": ACCOUNT, "notCreated": {k: refused}}));
            }
            let id = self.id("E");
            let keys = |f: &str| v[f].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
            self.emails.push(Em {
                id: id.clone(),
                blob: blob.clone(),
                mailboxes: keys("mailboxIds"),
                keywords: keys("keywords"),
                received: v["receivedAt"].as_str().unwrap_or("2030-01-01T00:00:00Z").into(),
            });
            if let Some(twin) = self.twin.take() {
                let like = self.emails.last().cloned();
                self.emails.extend(like.map(|e| Em { id: twin.clone(), ..e }));
                if self.renames {
                    for (e, own) in self.emails.iter_mut().rev().zip([twin, "M".to_string()]) {
                        self.blobs.insert(format!("{own}-blob"), self.blobs.get(&blob).cloned().unwrap_or_default());
                        e.blob = format!("{own}-blob");
                    }
                    if let Some(e) = self.emails.iter_mut().find(|e| e.id == id) {
                        e.id = format!("{id}-renamed");
                    }
                    created.insert(k, json!({"id": id, "blobId": "M-blob"}));
                    continue;
                }
            }
            created.insert(k, json!({"id": id, "blobId": blob}));
        }
        (name.into(), json!({"accountId": ACCOUNT, "created": created}))
    }
}
