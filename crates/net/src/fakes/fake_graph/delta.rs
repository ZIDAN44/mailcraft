//! The fake's delta queries (`/messages/delta`, issue #460): a round says what changed in a
//! folder since the round its link came from, as Graph does: messages new or changed (each
//! whole), those gone (`@removed`), in pages, ending with the link to ask next. What a round saw
//! is kept, and compared with the folder as it is now: every change shows, however it was made.

use std::collections::HashMap;

use super::*;

/// What a round saw of its folder: its messages as it said them, with their extended properties
/// (a reminder snoozed changes a message, though no round says them), by id, and what it was
/// asked (its folder, from when on): its link asks the same.
pub(super) struct Seen {
    folder: String,
    since: Option<String>,
    messages: HashMap<String, (Value, Vec<(String, String)>)>,
}

impl Data {
    /// `GET …/mailFolders/{id}/messages/delta`: a first round (`$filter=receivedDateTime ge`,
    /// the only one Graph takes), a round from a delta link (`$deltatoken`), or a round's next
    /// page (`$skiptoken`); pages as big as `odata.maxpagesize` asks, 50 at most (Graph's own:
    /// 10).
    pub(super) fn delta(&mut self, id: &str, path: &str, query: &str, base: &str) -> Answer {
        if self.delta_refused {
            return error(400, "BadRequest", "Unsupported query.");
        }
        // As Microsoft 365 answers a delta query asking for extended properties.
        if self.asked_props {
            return error(400, "BadRequest", "Parsing OData Select and Expand failed: Value cannot be null. (Parameter 'initialState')");
        }
        if let Some(page) = param(query, "$skiptoken") {
            return self.delta_page(&page, path, base);
        }
        let Some(folder) = self.resolve(id) else { return not_found() };
        let (since, before) = match param(query, "$deltatoken") {
            Some(token) => {
                if std::mem::take(&mut self.delta_gone) {
                    let status = self.delta_gone_status.unwrap_or(410);
                    return error(status, "SyncStateNotFound", "The sync state generation is not found.");
                }
                let Some(seen) = token.parse::<usize>().ok().and_then(|n| self.delta_seen.get(n)) else {
                    return error(400, "SyncStateInvalid", "The delta token is not valid.");
                };
                if seen.folder != folder {
                    return self.refuse(format!("a delta link asked of another folder: {path}"));
                }
                (seen.since.clone(), Some(seen.messages.clone()))
            }
            None => {
                let since = match param(query, "$filter").map(|f| crate::oauth::unpct(&f)) {
                    None => None,
                    Some(f) => match f.strip_prefix("receivedDateTime ge ") {
                        Some(at) => Some(at.to_string()),
                        None => return self.refuse(format!("a delta query filtered by more than when mail came: {f}")),
                    },
                };
                if param(query, "$orderby").is_some() || param(query, "$search").is_some() {
                    return self.refuse(format!("a delta query in an order, or searched: {query}"));
                }
                (since, None)
            }
        };
        let now: HashMap<String, (Value, Vec<(String, String)>)> = self
            .messages
            .iter()
            .filter(|m| m.folder == folder && since.as_ref().is_none_or(|s| m.received.as_str() >= s.as_str()))
            .map(|m| (m.id.clone(), (self.message_json(m), m.props.clone())))
            .collect();
        let before = before.unwrap_or_default();
        let mut said: Vec<Value> = now.iter().filter(|(id, m)| before.get(*id) != Some(*m)).map(|(_, (m, _))| m.clone()).collect();
        // Newest first, so a test can tell; Graph says them in no order of its own.
        said.sort_by(|a, b| b["receivedDateTime"].as_str().cmp(&a["receivedDateTime"].as_str()));
        let mut gone: Vec<&String> = before.keys().filter(|id| !now.contains_key(*id)).collect();
        gone.sort();
        said.extend(gone.into_iter().map(|id| json!({"id": id, "@removed": {"reason": "deleted"}})));
        self.delta_seen.push(Seen { folder, since, messages: now });
        let link = format!("{base}{path}?$deltatoken={}", self.delta_seen.len() - 1);
        self.delta_pages.push((said, link));
        self.delta_page(&format!("{}-0", self.delta_pages.len() - 1), path, base)
    }

    /// A page of a delta round being read (`$skiptoken`: the round, and how far into it).
    fn delta_page(&mut self, page: &str, path: &str, base: &str) -> Answer {
        let at = page.split_once('-').and_then(|(round, at)| Some((round.parse::<usize>().ok()?, at.parse::<usize>().ok()?)));
        let Some((said, link)) = at.and_then(|(round, _)| self.delta_pages.get(round)) else {
            return error(400, "BadRequest", "The skip token is not valid.");
        };
        let (round, from) = at.unwrap_or_default();
        let asked = self.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("prefer")).flat_map(|(_, v)| v.split(','));
        let size = asked.filter_map(|p| p.trim().strip_prefix("odata.maxpagesize=")?.parse::<usize>().ok()).next().unwrap_or(10).clamp(1, 50);
        let mut v = json!({ "value": said.iter().skip(from).take(size).cloned().collect::<Vec<_>>() });
        if from + size < said.len() {
            v["@odata.nextLink"] = json!(format!("{base}{path}?$skiptoken={round}-{}", from + size));
        } else {
            v["@odata.deltaLink"] = json!(link);
        }
        ok(v)
    }
}
