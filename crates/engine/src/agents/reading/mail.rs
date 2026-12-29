//! `list_messages`, `search_mail` and `everything_with`: which mail there is.

use mailcraft_model::summary::SharedSummary;

use super::*;
use crate::session::{AgentFound, PersonActivity, query_awaits};

/// How many messages of an answer to give, and from which on.
type Page = (usize, usize);

/// The most conversations with a person one answer gives, and of each its newest messages.
const THREADS_MAX: usize = 100;
const THREAD_MAX: usize = 50;
/// The most files, links and meetings, each.
const ITEMS_MAX: usize = 200;
/// The most people beside them.
const PEERS_MAX: usize = 100;

fn page(args: &Value) -> Page {
    (count(args, "limit", 50, MESSAGES_MAX), count(args, "offset", 0, usize::MAX))
}

impl Session {
    fn agent_page<'a>(&self, list: impl Iterator<Item = &'a SharedSummary>, (limit, offset): Page) -> Vec<Value> {
        list.skip(offset).take(limit).map(|m| self.agent_summary(m)).collect()
    }

    pub(super) fn agent_messages(&mut self, args: &Value) -> Result<AgentReading, String> {
        let account = match text(args, "account") {
            Some(a) => self.agent_account(a)?,
            None => self.accounts.iter().find(|a| self.agent_sees(&a.config.id)).ok_or("no accounts yet")?,
        };
        let id = account.config.id.clone();
        let path = match text(args, "folder") {
            Some(f) => by_path(&account.folders, f).map(|f| f.path.clone()).ok_or_else(|| format!("no folder `{f}` in {id}"))?,
            None => account.folder(mailcraft_model::FolderRole::Inbox).map(|f| f.path.clone()).ok_or("the account has no Inbox")?,
        };
        if let Some(why) = self.agent_cant_read(&id) {
            return Err(format!("`{id}` can't be read now: {why}"));
        }
        let page = page(args);
        let (store, mut folder) = (self.store.clone(), self.folders_aside([(id, path)]));
        Ok(self.agent_work(move |_| {
            let mut read = folder.pop().map(|mut f| (f.list(store.as_ref()), f.account, f.folder));
            if let Some((Some(list), ..)) = &mut read {
                list.retain(|m| !m.flags.deleted);
                list.sort_by_key(|m| std::cmp::Reverse(m.date));
            }
            Box::new(move |s| {
                let Some((Some(list), account, folder)) = read else { return Err("the folder couldn't be read".into()) };
                Ok(json!({"account": account, "folder": folder, "total": list.len(), "messages": s.agent_page(list.iter(), page)}))
            })
        }))
    }

    pub(super) fn agent_search(&mut self, args: &Value) -> Result<AgentReading, String> {
        let query = text(args, "query").ok_or("say what to search for")?;
        let mut not_searched = Vec::new();
        let folders: Vec<(String, String)> = match (text(args, "account"), text(args, "folder")) {
            (None, Some(_)) => return Err("say the folder's account too".into()),
            (Some(a), folder) => {
                let account = self.agent_account(a)?;
                if let Some(why) = self.agent_cant_read(a) {
                    return Err(format!("`{a}` can't be read now: {why}"));
                }
                match folder {
                    Some(f) => {
                        let folder = by_path(&account.folders, f).ok_or_else(|| format!("no folder `{f}` in {a}"))?;
                        vec![(a.to_string(), folder.path.clone())]
                    }
                    None => account.folders.iter().filter(|f| f.selectable).map(|f| (a.to_string(), f.path.clone())).collect(),
                }
            }
            (None, None) => {
                let mut all = self.scope_folders(crate::SearchScope::All);
                all.retain(|(a, _)| self.agent_sees(a));
                not_searched = self.agent_left_out();
                all.retain(|(a, _)| self.agent_cant_read(a).is_none());
                all
            }
        };
        let (page, query) = (page(args), query.to_string());
        let answer = move |s: &mut Session, found: &AgentFound| {
            let mut answer = json!({
                "query": query,
                "found": found.hits.len(),
                "messages": s.agent_page(found.hits.iter(), page),
                "textsRead": found.texts_read,
                "textsNotRead": found.left.len(),
                "notDownloaded": found.not_downloaded,
            });
            let unread = found.unread.iter().map(|(account, folder)| json!({"account": account, "folder": folder, "why": "it couldn't be read"}));
            let not_searched: Vec<Value> = not_searched.iter().cloned().chain(unread).collect();
            if !not_searched.is_empty() {
                answer["notSearched"] = json!(not_searched);
            }
            if !found.not_understood.is_empty() {
                answer["notUnderstood"] = json!(found.not_understood);
            }
            Ok(answer)
        };
        match self.agent_search_begin(text(args, "query").unwrap_or_default(), folders)? {
            Ok(kept) => Ok(AgentReading::Read(answer(self, &kept))),
            Err(search) => Ok(self.agent_work(move |go_on| {
                let found = search.run(go_on);
                Box::new(move |s| {
                    let found = s.agent_search_end(found);
                    answer(s, &found)
                })
            })),
        }
    }

    /// The accounts agents read whose mail can't be now, each with why.
    fn agent_left_out(&self) -> Vec<Value> {
        let ids = self.accounts.iter().map(|a| a.config.id.as_str()).filter(|a| self.agent_sees(a));
        ids.filter_map(|a| self.agent_cant_read(a).map(|why| json!({"account": a, "why": why}))).collect()
    }

    pub(super) fn agent_person(&mut self, args: &Value) -> Result<AgentReading, String> {
        let email = text(args, "email").ok_or("say whose (their address)")?.to_string();
        if !mailcraft_model::addr::is_valid_email(&email) {
            return Err(format!("`{email}` isn't an address"));
        }
        let query = match text(args, "query") {
            Some(text) => {
                let (query, mut left_out) = self.agent_query(text)?;
                if query_awaits(&query) {
                    left_out.push("`is:awaiting` isn't looked for here: ask search_mail".into());
                }
                Some((text.to_string(), query, left_out))
            }
            None => None,
        };
        let not_searched = self.agent_left_out();
        // From the accounts agents read alone, before any limit or a message met twice is left out.
        let work = self.person_work(&email, &|a| self.agent_sees(a) && self.agent_cant_read(a).is_none(), true);
        Ok(self.agent_work(move |go_on| {
            let all = work.run(go_on);
            let p = match &query {
                Some((text, q, _)) => all.refined(text, q),
                None => all,
            };
            let not_understood = query.map(|(.., left_out)| left_out).unwrap_or_default();
            Box::new(move |s| {
                let mut answer = s.agent_person_answer(&email, &p, not_searched);
                if !not_understood.is_empty() {
                    answer["notUnderstood"] = json!(not_understood);
                }
                Ok(answer)
            })
        }))
    }

    fn agent_person_answer(&self, email: &str, p: &PersonActivity, not_searched: Vec<Value>) -> Value {
        let threads: Vec<Value> = p
            .threads
            .iter()
            .take(THREADS_MAX)
            .map(|t| {
                let messages = self.agent_page(t.messages.iter(), (THREAD_MAX, 0));
                let mut v = json!({"subject": t.subject, "latest": t.latest, "messages": messages});
                if t.messages.len() > THREAD_MAX {
                    v["messagesLeftOut"] = json!(t.messages.len().saturating_sub(THREAD_MAX));
                }
                v
            })
            .collect();
        let mut answer = json!({
            "email": email,
            "messages": p.message_count(),
            "conversations": threads,
            "files": p.files.iter().take(ITEMS_MAX).map(|f| json!({"name": f.name, "size": f.size, "key": f.key.to_id(), "index": f.index, "date": f.date, "fromThem": f.from_them})).collect::<Vec<_>>(),
            "links": p.links.iter().take(ITEMS_MAX).map(|l| json!({"url": l.url, "key": l.key.to_id(), "date": l.date})).collect::<Vec<_>>(),
            "meetings": p.meetings.iter().take(ITEMS_MAX).map(|m| json!({"uid": m.uid, "title": m.summary, "start": m.start, "theirs": m.theirs})).collect::<Vec<_>>(),
            "people": p.people.iter().take(PEERS_MAX).map(|x| json!({"name": x.name, "email": x.email})).collect::<Vec<_>>(),
        });
        // What an answer looking whole doesn't have, said.
        let left_out: serde_json::Map<String, Value> = [
            ("conversations", p.threads.len(), THREADS_MAX),
            ("files", p.files.len(), ITEMS_MAX),
            ("links", p.links.len(), ITEMS_MAX),
            ("meetings", p.meetings.len(), ITEMS_MAX),
            ("people", p.people.len(), PEERS_MAX),
        ]
        .into_iter()
        .filter(|(_, all, most)| all > most)
        .map(|(name, all, most)| (name.to_string(), json!(all.saturating_sub(most))))
        .collect();
        for (name, said, is) in [
            ("leftOut", !left_out.is_empty(), json!(left_out)),
            ("textsNotRead", p.not_read > 0, json!(p.not_read)),
            ("notDownloaded", p.not_downloaded > 0, json!(p.not_downloaded)),
            ("olderLeftOut", p.cut_short, json!(true)),
            ("notSearched", !not_searched.is_empty(), json!(not_searched)),
        ] {
            if said {
                answer[name] = is;
            }
        }
        answer
    }
}
