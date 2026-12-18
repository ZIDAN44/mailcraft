//! The session: to the next unread message, and from folder to folder as the folder pane shows
//! them, and the message read scrolled, for keys of the user's own (issue #414).

use super::*;

/// A row of [`Session::rows`] with unread mail: a message's (a conversation's), or a folded
/// heading's.
fn has_unread(row: Option<&Row>) -> bool {
    matches!(row, Some(Row::Message { unread, .. } | Row::Folded { unread, .. }) if *unread > 0)
}

/// What comes after place `at` of `len` (before it, when `back`), going round past the end and
/// stopping short of `at`. From nowhere, all of them.
fn round(at: Option<usize>, len: usize, back: bool) -> Box<dyn Iterator<Item = usize>> {
    match (at, back) {
        (None, false) => Box::new(0..len),
        (None, true) => Box::new((0..len).rev()),
        (Some(at), false) => Box::new((at.saturating_add(1)..len).chain(0..at.min(len))),
        (Some(at), true) => Box::new((0..at.min(len)).rev().chain((at.saturating_add(1)..len).rev())),
    }
}

impl Session {
    /// The next unread message down the list (up it, when `back`), read; past the end, from the
    /// other end again. One under a folded heading shows that heading's mail. With `folders`,
    /// once the list has none, the next folder with unread mail opens on its first.
    pub fn step_unread(&mut self, back: bool, folders: bool) -> CmdResult {
        if let Some(key) = self.unread_in_list(back) {
            self.agent_steps_to(&key)?;
            self.open_message(&key);
            return Ok(serde_json::json!({"key": key.to_id()}));
        }
        let Some(next) = self.unread_folder(back).filter(|_| folders) else {
            return Ok(serde_json::json!({"key": null}));
        };
        let view = serde_json::json!({"account": next.0, "folder": next.1});
        self.open_view(View::Folder { account: next.0, folder: next.1 });
        let mut key = self.unread_in_list(back);
        // All of it on the other of Focused and Other.
        if key.is_none() && self.focus_split() {
            self.focus_other = !self.focus_other;
            self.refresh_list();
            key = self.unread_in_list(back);
        }
        if let Some(key) = &key {
            self.open_message(key);
        }
        Ok(serde_json::json!({"key": key.map(|k| k.to_id()), "opened": view}))
    }

    /// The message in the reading pane scrolled, which the window does as it next draws it.
    pub(crate) fn scroll_reading(&mut self, down: bool, v: &serde_json::Value) -> CmdResult {
        let page = v.get("page").and_then(serde_json::Value::as_bool).unwrap_or(false);
        let Some(r) = &self.reading else { return Err(CmdError::Disabled("open a message first".into())) };
        let by = if down { 1 } else { -1 };
        // With what's asked already and not drawn yet: two presses in a frame are two.
        let (steps, pages) = self.reading_scroll.take().filter(|(k, ..)| *k == r.key).map_or((0, 0), |(_, steps, pages)| (steps, pages));
        self.reading_scroll =
            Some(if page { (r.key.clone(), steps, pages.saturating_add(by)) } else { (r.key.clone(), steps.saturating_add(by), pages) });
        Ok(serde_json::json!({"down": down, "page": page}))
    }

    /// The unread message [`Session::step_unread`] goes to in the list shown.
    fn unread_in_list(&mut self, back: bool) -> Option<MessageKey> {
        let at = self.focus.as_ref().and_then(|k| self.row_index_of(k).or_else(|| self.heading_over(k))).or_else(|| self.on_heading());
        // The rest of the conversation the focus is in first, then the other rows.
        if let (Some(r), Some(focus)) = (at, self.focus.clone())
            && let Some(key) = self.unread_of_row(r, back, Some(&focus))
        {
            return Some(key);
        }
        let mut r = round(at, self.rows().len(), back).find(|r| has_unread(self.rows().get(*r)))?;
        if matches!(self.rows().get(r), Some(Row::Folded { .. })) {
            let heading = r.checked_sub(1)?;
            let name = match self.rows().get(heading)? {
                Row::Header(h) => h.to_string(),
                Row::Group(g) => g.clone(),
                _ => return None,
            };
            self.fold_group(&name, Some(false)).ok()?;
            // Its rows follow it now, up to the next heading.
            let under = |r: &usize| matches!(self.rows().get(*r), Some(Row::Message { .. }));
            let mut rows = (r..self.rows().len()).take_while(under).filter(|r| has_unread(self.rows().get(*r)));
            r = if back { rows.last() } else { rows.next() }?;
        }
        self.unread_of_row(r, back, None)
    }

    /// An unread message of row `r`: of a conversation, the oldest (the newest, when `back`),
    /// or the next one after `from`.
    fn unread_of_row(&self, r: usize, back: bool, from: Option<&MessageKey>) -> Option<MessageKey> {
        let Some(Row::Message { index, .. }) = self.rows().get(r) else { return None };
        let mut members: Vec<usize> = match self.thread_at(*index).filter(|_| self.prefs.conversations) {
            Some(t) => t.messages.clone(),
            None => vec![*index],
        };
        members.sort_by_key(|&i| self.list.get(i).map(|m| (m.when(), i)));
        if back {
            members.reverse();
        }
        let after = from.map_or(0, |k| members.iter().position(|&i| self.list.get(i).is_some_and(|m| m.key == *k)).map_or(members.len(), |p| p + 1));
        members.into_iter().skip(after).filter_map(|i| self.list.get(i)).find(|m| !m.flags.seen).map(|m| m.key.clone())
    }

    /// The next folder with unread mail that counts as new (not Sent, Drafts, Archive, Junk or
    /// Deleted Items), in the folder pane's order, those collapsed away too.
    fn unread_folder(&self, back: bool) -> Option<(String, String)> {
        let tree = self.pane_tree();
        let at = self.place_in(&tree);
        let new = |f: &Folder| f.selectable && f.unread > 0 && matches!(f.look(), FolderRole::Inbox | FolderRole::Other);
        let i = round(at, tree.len(), back).find(|i| tree.get(*i).is_some_and(|(f, _)| new(f)))?;
        tree.get(i).map(|(f, _)| (f.account.clone(), f.path.clone()))
    }

    /// Every mailbox's folders in the order the folder pane has them, and whether each is shown
    /// there (its account, or a folder it's in, isn't collapsed). An AI agent's command steps
    /// through those of accounts it sees alone (found in the tenth review: Next folder, or Next
    /// unread across folders, opened one kept from agents, and its first unread message).
    fn pane_tree(&self) -> Vec<(&Folder, bool)> {
        let mut out = Vec::new();
        for sec in self.mail_sections() {
            let Some(a) = self.account(&sec.account).filter(|_| self.reaches(&sec.account)) else { continue };
            let id = &a.config.id;
            let collapsed = |path: &str| self.prefs.collapsed.contains(&format!("folder:{id}/{path}"));
            let shown = |f: &Folder| !f.ancestors().any(collapsed);
            match sec.mailbox.as_ref().and_then(|top| a.folders.iter().find(|f| f.path == *top)) {
                Some(top) => out.extend(a.folders.iter().filter(|f| f.mailbox == top.mailbox && f.depth() > 0).map(|f| (f, shown(f)))),
                None => {
                    let open = !self.prefs.collapsed.contains(&format!("account:{id}"));
                    out.extend(self.pane_folders(a).into_iter().filter(|f| f.mailbox.is_none()).map(|f| (f, open && shown(f))));
                }
            }
        }
        out
    }

    /// Where the folder open is among `tree`.
    fn place_in(&self, tree: &[(&Folder, bool)]) -> Option<usize> {
        let View::Folder { account, folder } = &self.view else { return None };
        tree.iter().position(|(f, _)| f.account == *account && f.path == *folder)
    }

    /// The folder after the one open in the folder pane (before it, when `back`), opened: one
    /// shown there. At the end it stays; from All Inboxes and the like, the first.
    pub fn step_folder(&mut self, back: bool) -> CmdResult {
        let tree = self.pane_tree();
        let at = self.place_in(&tree);
        let there = |i: &usize| tree.get(*i).is_some_and(|(f, shown)| *shown && f.selectable);
        let to = match (at, back) {
            (Some(at), true) => (0..at).rev().find(there),
            (None, true) => None,
            (at, false) => (at.map_or(0, |at| at.saturating_add(1))..tree.len()).find(there),
        };
        let Some((account, folder)) = to.and_then(|i| tree.get(i)).map(|(f, _)| (f.account.clone(), f.path.clone())) else {
            return Ok(serde_json::json!({"folder": null}));
        };
        let said = serde_json::json!({"account": account, "folder": folder});
        self.open_view(View::Folder { account, folder });
        Ok(said)
    }

    /// The key the folder pane collapses for the folder open: the collapsed folder it's hidden
    /// in, else its own when it has folders in it.
    pub(crate) fn fold_of_open_folder(&self) -> Option<String> {
        let View::Folder { account, folder } = &self.view else { return None };
        let f = self.folder(account, folder)?;
        let key = |path: &str| format!("folder:{account}/{path}");
        if let Some(up) = f.ancestors().map(key).find(|k| self.prefs.collapsed.contains(k)) {
            return Some(up);
        }
        let parent = self.account(account)?.folders.iter().any(|x| x.ancestors().any(|up| up == f.path));
        parent.then(|| key(&f.path))
    }
}
