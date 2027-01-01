//! The session: making, renaming, moving and deleting folders.

use std::collections::VecDeque;

use super::*;

impl Session {
    /// The account's hierarchy delimiter (from any folder that has one).
    pub(crate) fn delimiter(&self, account: &str) -> Option<char> {
        self.account(account).and_then(|a| a.folders.iter().find_map(|f| f.delimiter))
    }

    /// Where top-level folders go: the account's root folder (issue #353, its settings' Root
    /// folder path), else `INBOX` on servers that keep every folder under it (`INBOX.Sent`,
    /// `INBOX.Projects`), else the server's top.
    pub(crate) fn top_parent(&self, account: &str) -> Option<String> {
        let a = self.account(account)?;
        let d = self.delimiter(account)?;
        match a.config.root_folder.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
            Some(r) => {
                let r = mailcraft_model::utf7::encode(r);
                Some(r.strip_suffix(d).unwrap_or(&r).to_string()).filter(|r| !r.is_empty())
            }
            None => mailcraft_model::inbox_root(&a.folders),
        }
    }

    pub(crate) fn parent_of(path: &str, delimiter: Option<char>) -> Option<&str> {
        delimiter.and_then(|d| path.rsplit_once(d)).map(|(p, _)| p)
    }

    /// Whether two folders belong to one mailbox (`None`: the account's own).
    fn one_mailbox(a: Option<&str>, b: Option<&str>) -> bool {
        match (a, b) {
            (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
            (None, None) => true,
            _ => false,
        }
    }

    /// A user folder (not Inbox or another special folder) that exists, for changing.
    pub(crate) fn user_folder(&self, account: &str, path: &str) -> Result<Folder, CmdError> {
        if self.account(account).is_none() {
            return Err(CmdError::Params(format!("no account `{account}`")));
        }
        let f = self.folder(account, path).cloned().ok_or_else(|| CmdError::Params(format!("no folder `{path}`")))?;
        self.import_holds(account)?;
        if f.is_fixed() {
            return Err(CmdError::Failed(format!("{} can't be renamed, moved or deleted", f.display_name())));
        }
        Ok(f)
    }

    /// Create a folder called `name` inside `parent` (`None`: at the top).
    pub fn create_folder(&mut self, account: &str, parent: Option<&str>, name: &str) -> CmdResult {
        if self.account(account).is_none() {
            return Err(CmdError::Params(format!("no account `{account}`")));
        }
        self.import_holds(account)?;
        if self.feeds_account() == Some(account) {
            return self.make_feed_group(parent, name);
        }
        if let Some(p) = parent
            && self.folder(account, p).is_none()
        {
            return Err(CmdError::Params(format!("no folder `{p}`")));
        }
        let parent = parent.map(str::to_string).or_else(|| self.top_parent(account));
        let path = mailcraft_model::child_path(parent.as_deref(), self.delimiter(account), name).map_err(CmdError::Params)?;
        if self.folder(account, &path).is_some() {
            return Err(CmdError::Params(format!("there is already a folder called {}", name.trim())));
        }
        self.apply_op(account, Op::CreateFolder { path: path.clone() });
        Ok(serde_json::json!({ "created": path }))
    }

    /// Rename a folder (it stays where it is).
    pub fn rename_folder(&mut self, account: &str, path: &str, name: &str) -> CmdResult {
        if let Some(feed) = self.feed_of(account, path).map(|f| f.id.clone()) {
            return self.rename_feed(&feed, name);
        }
        if self.feeds_account() == Some(account) {
            return self.rename_feed_group(path, name);
        }
        let f = self.user_folder(account, path)?;
        let d = f.delimiter.or(self.delimiter(account));
        let to = mailcraft_model::child_path(Self::parent_of(path, d), d, name).map_err(CmdError::Params)?;
        if to == path {
            return Ok(serde_json::json!({ "renamed": to }));
        }
        if self.folder(account, &to).is_some() {
            return Err(CmdError::Params(format!("there is already a folder called {}", name.trim())));
        }
        self.apply_op(account, Op::RenameFolder { from: path.to_string(), to: to.clone() });
        Ok(serde_json::json!({ "renamed": to }))
    }

    /// Move a folder inside another (`None`: to the top).
    pub fn move_folder(&mut self, account: &str, path: &str, parent: Option<&str>) -> CmdResult {
        if self.feeds_account() == Some(account) {
            return self.move_feed(path, parent);
        }
        let f = self.user_folder(account, path)?;
        let d = f.delimiter.or(self.delimiter(account));
        let d = d.ok_or_else(|| CmdError::Failed("this server has no subfolders".into()))?;
        // A folder of a shared mailbox can't move into the account's other mailbox's folders:
        // the server refuses the move, and the folder comes back at the next sync.
        let there = match parent {
            Some(p) => self.folder(account, p).ok_or_else(|| CmdError::Params(format!("no folder `{p}`")))?.mailbox.clone(),
            None => None,
        };
        if !Self::one_mailbox(f.mailbox.as_deref(), there.as_deref()) {
            return Err(CmdError::Params("a folder can't be moved between mailboxes".into()));
        }
        let parent = match parent {
            Some(p) => {
                if mailcraft_model::is_within(p, path, Some(d)) {
                    return Err(CmdError::Params("a folder can't be moved into itself".into()));
                }
                Some(p.to_string())
            }
            None => self.top_parent(account),
        };
        let leaf = path.rsplit(d).next().unwrap_or(path);
        let to = match &parent {
            Some(p) => format!("{p}{d}{leaf}"),
            None => leaf.to_string(),
        };
        if to == path {
            return Ok(serde_json::json!({ "moved": to }));
        }
        if self.folder(account, &to).is_some() {
            return Err(CmdError::Params(format!("there is already a folder called {} there", f.display_name())));
        }
        self.apply_op(account, Op::RenameFolder { from: path.to_string(), to: to.clone() });
        Ok(serde_json::json!({ "moved": to }))
    }

    /// Delete a folder: into Deleted Items, or for good when it is already there (or
    /// `permanent`, or there is no Deleted Items folder). Subfolders go with it.
    pub fn delete_folder(&mut self, account: &str, path: &str, permanent: bool) -> CmdResult {
        if let Some(feed) = self.feed_of(account, path).map(|f| f.id.clone()) {
            return self.remove_feed(&feed);
        }
        if self.feeds_account() == Some(account) {
            return self.remove_feed_group(path);
        }
        let f = self.user_folder(account, path)?;
        let d = f.delimiter.or(self.delimiter(account));
        let trash = self.account(account).and_then(|a| match f.mailbox.as_deref() {
            // A shared mailbox's folder goes into that mailbox's own Deleted Items, not the
            // account's: it can't be moved between mailboxes any more than it can be renamed
            // into one (`None` when that mailbox's isn't listed: deleted for good, then).
            Some(mb) => a
                .folders
                .iter()
                .find(|t| t.mailbox_role == FolderRole::Trash && t.mailbox.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(mb)))
                .map(|t| t.path.clone()),
            None => a.folder(FolderRole::Trash).map(|t| t.path.clone()),
        });
        let in_trash = trash.as_deref().is_some_and(|t| mailcraft_model::is_within(path, t, d));
        if let (Some(trash), Some(d), false, false) = (&trash, d, in_trash, permanent) {
            // Like deleting mail: the folder waits in Deleted Items.
            let leaf = path.rsplit(d).next().unwrap_or(path);
            let mut to = format!("{trash}{d}{leaf}");
            let mut n = 2;
            while self.folder(account, &to).is_some() {
                to = format!("{trash}{d}{leaf} ({n})");
                n += 1;
            }
            self.apply_op(account, Op::RenameFolder { from: path.to_string(), to: to.clone() });
            // Undone as a message deleted is, so it needn't be asked about first.
            self.remember(Undo::Folder { account: account.to_string(), from: to.clone(), to: path.to_string() });
            return Ok(serde_json::json!({ "moved": to }));
        }
        // Deepest first: servers refuse to delete a folder that still has children.
        let mut doomed: Vec<String> = self
            .account(account)
            .map(|a| a.folders.iter().filter(|x| mailcraft_model::is_within(&x.path, path, d)).map(|x| x.path.clone()).collect())
            .unwrap_or_default();
        doomed.sort_by_key(|p| std::cmp::Reverse(p.len()));
        let n = doomed.len();
        for p in doomed {
            self.apply_op(account, Op::DeleteFolder { path: p });
        }
        Ok(serde_json::json!({ "deleted": n }))
    }

    /// Favorites as shown: the user's list, or the defaults.
    pub fn favorites(&self) -> Vec<FolderRef> {
        match &self.prefs.favorites {
            Some(list) => list.iter().filter(|r| self.folder(&r.account, &r.folder).is_some()).cloned().collect(),
            None if self.mail_accounts().count() == 1 => self
                .mail_accounts()
                .next()
                .map(|a| {
                    [FolderRole::Inbox, FolderRole::Sent, FolderRole::Drafts]
                        .iter()
                        .filter_map(|r| a.folder(*r))
                        .map(|f| FolderRef { account: a.config.id.clone(), folder: f.path.clone() })
                        .collect()
                })
                .unwrap_or_default(),
            None => Vec::new(),
        }
    }

    /// The folder chosen to keep its mail unread in the reading pane that `account`'s `folder` is
    /// in, or is (issue #203).
    pub fn unread_folder_of(&self, account: &str, folder: &str) -> Option<&FolderRef> {
        let delimiter = self.delimiter(account);
        self.prefs.unread_folders.iter().find(|f| f.account == account && mailcraft_model::is_within(folder, &f.folder, delimiter))
    }

    /// Whether the reading pane marks a folder's mail read, with the folders within it (`on:
    /// None` switches it). Off on a folder above it, it can't be on here alone: that folder's is
    /// changed. Turned off here, the folders within it that were are this one's now.
    pub fn set_marks_read_when_shown(&mut self, account: &str, folder: &str, on: Option<bool>) -> CmdResult {
        if self.folder(account, folder).is_none() {
            return Err(CmdError::Params(format!("no folder `{folder}` in account `{account}`")));
        }
        let own = FolderRef { account: account.to_string(), folder: folder.to_string() };
        let off_here = self.prefs.unread_folders.contains(&own);
        let on = on.unwrap_or(off_here);
        if on {
            if !off_here && let Some(above) = self.unread_folder_of(account, folder) {
                return Err(CmdError::Params(format!("`{folder}` is within `{}`, whose mail is left unread: turn it on there", above.folder)));
            }
            self.prefs.unread_folders.retain(|f| *f != own);
        } else if !off_here {
            let delimiter = self.delimiter(account);
            self.prefs.unread_folders.retain(|f| f.account != account || !mailcraft_model::is_within(&f.folder, folder, delimiter));
            self.prefs.unread_folders.push(own);
        }
        Ok(serde_json::json!({ "on": on }))
    }

    /// Whether the folder pane counts all of a folder's mail rather than its unread: Drafts', as
    /// Outlook does, unless chosen the other way in its properties (issue #527).
    pub fn counts_all(&self, f: &Folder) -> bool {
        let recounted = self.prefs.recounted_folders.iter().any(|r| r.account == f.account && r.folder == f.path);
        (f.look() == FolderRole::Drafts) != recounted
    }

    /// Have the folder pane count all of a folder's mail, or its unread.
    pub fn set_counts_all(&mut self, account: &str, folder: &str, all: bool) -> CmdResult {
        let Some(f) = self.folder(account, folder) else {
            return Err(CmdError::Params(format!("no folder `{folder}` in account `{account}`")));
        };
        if self.counts_all(f) != all {
            let own = FolderRef { account: account.to_string(), folder: folder.to_string() };
            match self.prefs.recounted_folders.iter().position(|r| *r == own) {
                Some(at) => drop(self.prefs.recounted_folders.remove(at)),
                None => self.prefs.recounted_folders.push(own),
            }
        }
        Ok(serde_json::json!({ "counts": if all { "all" } else { "unread" } }))
    }

    /// Show every account's folder of a role together in Favorites (All Inboxes, All Sent…), or
    /// take it off, which Undo puts back (`on: None` toggles).
    pub fn set_all_favorite(&mut self, which: Favorite, on: Option<bool>) -> CmdResult {
        let shown = match &which {
            Favorite::All(role) => self.prefs.all_of_mut(*role),
            Favorite::Folder { .. } => None,
        };
        let Some(shown) = shown else { return Err(CmdError::Params("Favorites has no such row".into())) };
        let was = *shown;
        *shown = on.unwrap_or(!was);
        let on = *shown;
        if was && !on {
            self.remember(Undo::Favorite(which));
        } else if on {
            // Back already: nothing left to undo.
            self.undo.retain(|u| *u != Undo::Favorite(which.clone()));
        }
        Ok(serde_json::json!({ "on": on, "removed": was && !on }))
    }

    /// What was taken off Favorites put back.
    fn favorite_back(&mut self, what: Favorite) -> CmdResult {
        match what {
            Favorite::All(role) => {
                if let Some(shown) = self.prefs.all_of_mut(role) {
                    *shown = true;
                }
            }
            Favorite::Folder { folder, at } => {
                if self.folder(&folder.account, &folder.folder).is_none() {
                    return Err(CmdError::Failed("the folder isn't there any more, so it can't be put back in Favorites".into()));
                }
                let mut list = self.favorites();
                if !list.contains(&folder) {
                    list.insert(at.min(list.len()), folder);
                    self.prefs.favorites = Some(list);
                }
            }
        }
        Ok(serde_json::json!({ "undone": "favorite" }))
    }

    /// Add a folder to Favorites or take it off, which Undo puts back (`on: None` toggles).
    pub fn set_favorite(&mut self, account: &str, folder: &str, on: Option<bool>) -> CmdResult {
        if self.folder(account, folder).is_none() {
            return Err(CmdError::Params(format!("no folder `{folder}` in account `{account}`")));
        }
        let mut list = self.favorites();
        let r = FolderRef { account: account.to_string(), folder: folder.to_string() };
        let at = list.iter().position(|x| *x == r);
        let on = on.unwrap_or(at.is_none());
        let removed = at.filter(|_| !on);
        if on {
            // Back already: nothing left to undo.
            self.undo.retain(|u| !matches!(u, Undo::Favorite(Favorite::Folder { folder, .. }) if *folder == r));
            if at.is_none() {
                list.push(r);
            }
        } else if let Some(at) = removed {
            list.retain(|x| *x != r);
            self.remember(Undo::Favorite(Favorite::Folder { folder: r, at }));
        }
        self.prefs.favorites = Some(list);
        Ok(serde_json::json!({ "on": on, "removed": removed.is_some() }))
    }

    /// Count a local account's folders again (`only` these, or all of them). One whose list
    /// can't be read keeps its counts (not 0).
    pub(crate) fn recount_local(&mut self, account: &str, only: Option<&[String]>) {
        let counts = self.count_local(account, only);
        // Local accounts have no server to report counts: keep them on disk. Only the counts, in
        // the list as it is there (written only when they differ): an import adds its folders
        // to it as they finish, and the list held here may not have them yet. Compared with
        // the disk, not with the list here, which a flag change has counted already. Written on
        // the store's thread for marks, after the marks before them: a durable commit of a data
        // file, it waited in the window's frame for those marks' commits (seconds, now and then,
        // on a 38 GB file); a list on disk with none of them is written whole (`marks_kept`).
        let Some(store) = &self.store else { return };
        store.count_later(account, counts);
    }

    /// Count `only` (all the account's folders when `None`) and set the counts in the account's
    /// list here: the counts, to keep on disk.
    pub(crate) fn count_local(&mut self, account: &str, only: Option<&[String]>) -> Vec<(String, u32, u32)> {
        let paths: Vec<String> = match only {
            Some(list) => list.to_vec(),
            None => self.account(account).map(|a| a.folders.iter().map(|f| f.path.clone()).collect()).unwrap_or_default(),
        };
        let mut counts = Vec::new();
        for p in paths {
            // One whose read marks wait to be written is counted with them, by the marks' thread.
            if let Err(e) = self.load_cached(account, &p) {
                if !mailboxes::read_soon(&e) {
                    log::warn!("{account}: a folder isn't counted: {e}");
                }
                continue;
            }
            let st = self.folder_state(account, &p);
            counts.push((p, st.unread(), u32::try_from(st.messages.len()).unwrap_or(u32::MAX)));
        }
        if let Some(a) = self.account_mut(account) {
            for (p, unread, total) in &counts {
                if let Some(f) = a.folders.iter_mut().find(|f| f.path == *p) {
                    f.unread = *unread;
                    f.total = *total;
                }
            }
        }
        counts
    }

    /// What came of the read marks the store kept behind the window ([`Store::mark_later`]): one
    /// that couldn't be kept is said, and its folders read again as the disk has them; an account
    /// whose folder list on disk had none of the folders counted gets the window's written whole.
    pub(crate) fn marks_kept(&mut self) {
        let Some(store) = self.store.clone() else { return };
        for after in store.take_marks_failed() {
            match after {
                MarksAfter::Failed { account, folders, message } => {
                    self.notice(message, true);
                    // A folder list not written (no folders) isn't counted again: that would
                    // write it again, and fail again, every frame.
                    let recount = !folders.is_empty();
                    for folder in folders {
                        self.apply(Event::FolderChanged { account: account.clone(), folder });
                    }
                    if recount {
                        self.recount_local(&account, None);
                    }
                }
                // Written on the marks' thread too: a failure comes back as one with no folders.
                MarksAfter::Unlisted { account } => {
                    if let Some(a) = self.account(&account).filter(|a| !a.folders.is_empty()) {
                        store.save_folders_later(&account, a.folders.clone());
                    }
                }
            }
        }
        // Folders not read while their marks were being written: read now they're written, the
        // list built again when it shows them; one that changed on disk meanwhile as it would
        // have been then.
        if self.marks_deferred.is_empty() {
            return;
        }
        let written: Vec<((String, String), bool)> =
            self.marks_deferred.iter().filter(|((a, f), _)| !store.marks_waiting_for(a, Some(f))).map(|(k, c)| (k.clone(), *c)).collect();
        if written.is_empty() {
            return;
        }
        for (k, _) in &written {
            self.marks_deferred.remove(k);
        }
        for ((a, f), _) in written.iter().filter(|(_, changed)| *changed) {
            self.folder_changed(a, f);
        }
        let shown = self.view_folders();
        if self.search.is_none() && written.iter().any(|(k, changed)| !changed && shown.contains(k)) {
            self.refresh_list();
        }
    }

    /// The message to show after `gone` leave the list: the next row down, else the one above,
    /// as the rows are shown (pinned ones first, a conversation one row). By the list's own
    /// order, deleting a message jumped up to a pinned one, or into the conversation above.
    pub(crate) fn successor(&self, gone: &[MessageKey]) -> Option<MessageKey> {
        let gone: HashSet<&MessageKey> = gone.iter().collect();
        if let Some(last) = gone.iter().filter_map(|k| self.msg_row_of(k)).max() {
            let stays = |p: usize| self.row_key(p).filter(|k| !gone.contains(k));
            // Its own row first: a conversation that loses one message is still there.
            let next = stays(last).or_else(|| (last + 1..self.row_count()).find_map(stays)).or_else(|| (0..last).rev().find_map(stays));
            if next.is_some() {
                return next.cloned();
            }
        }
        let last = self.list.iter().rposition(|m| gone.contains(&m.key))?;
        self.list
            .iter()
            .skip(last + 1)
            .find(|m| !gone.contains(&m.key))
            .or_else(|| self.list.iter().take(last).rev().find(|m| !gone.contains(&m.key)))
            .map(|m| m.key.clone())
    }

    /// Move the selection to a folder of the same role in each message's account (Archive,
    /// Deleted Items, Junk), or to an explicit folder.
    pub fn move_selection(&mut self, target: MoveTarget) -> CmdResult {
        let sel = self.selected_shared();
        if sel.is_empty() {
            return Err(CmdError::Disabled("no message selected".into()));
        }
        let next = self.successor(&self.selection.clone());
        let by_account = keys_by_account(sel.iter().map(|m| m.key.clone()));
        // A data file's import writes its account's lists (and goes on writing them).
        for a in by_account.keys() {
            self.import_holds(a)?;
        }
        let mut moved = 0usize;
        // Each account's destination, checked for all of them before anything moves (the first
        // account's mail was moved, and the selection left on it, when the second's was refused).
        let mut plan: Vec<(String, String, Vec<MessageKey>)> = Vec::new();
        for (a, keys) in by_account {
            // Each message's destination: by role, the one near it ([`Session::role_folder_near`]).
            let mut dests: BTreeMap<String, Vec<MessageKey>> = BTreeMap::new();
            for k in keys {
                let dest = match &target {
                    MoveTarget::Folder(f) => Some(f.clone()),
                    MoveTarget::Role(r) => self.role_folder_near(&a, &k.folder, *r),
                };
                let Some(dest) = dest else {
                    let what = match target {
                        MoveTarget::Role(r) => r.label().unwrap_or("that folder"),
                        MoveTarget::Folder(_) => "that folder",
                    };
                    return Err(CmdError::Failed(format!("this account has no {what} folder")));
                };
                dests.entry(dest).or_default().push(k);
            }
            for (dest, keys) in dests {
                if self.folder(&a, &dest).is_none() {
                    return Err(CmdError::Params(format!("no folder `{dest}`")));
                }
                for k in &keys {
                    self.feed_item_goes_to(k, &dest)?;
                }
                plan.push((a.clone(), dest, keys));
            }
        }
        let mut moves: Vec<(String, String, Vec<(String, String)>)> = Vec::new();
        let done = (|| -> Result<(), CmdError> {
            for (a, dest, keys) in plan {
                let keys: Vec<MessageKey> = keys.into_iter().filter(|k| k.folder != dest).collect();
                moved += keys.len();
                if !keys.is_empty() {
                    // Undo finds them again by Message-ID (those without one can't come back).
                    let back: Vec<(String, String)> = keys
                        .iter()
                        .filter_map(|k| self.summary(k).filter(|m| !m.message_id.is_empty()).map(|m| (m.message_id.clone(), k.folder.clone())))
                        .collect();
                    // One that didn't happen (a local store error) has nothing to undo, and the
                    // selection stays on it.
                    self.apply_op_checked(&a, Op::Move { keys, to: dest.clone() }).map_err(CmdError::Failed)?;
                    if !back.is_empty() {
                        moves.push((a.clone(), dest, back));
                    }
                }
            }
            Ok(())
        })();
        // One Undo for all of it (All Inboxes: one per account took a Ctrl+Z each), kept even
        // when a later account's move failed in the store.
        if !moves.is_empty() {
            self.moved_at = self.clock.now;
            self.remember(Undo::Move { moves });
        }
        done?;
        // All of it there already (Archive pressed in Archive): nothing moved, and the one open
        // stays open (it gave way to the next all the same).
        if moved == 0 {
            return Ok(serde_json::json!({ "moved": 0 }));
        }
        self.after_removal(next);
        Ok(serde_json::json!({ "moved": moved }))
    }

    /// The folder of role `r` (Deleted Items, say) a message in `folder` goes to. In the account's
    /// online archive (a mailbox of the account's own address): the archive's own Deleted Items,
    /// as Outlook's, or none when it isn't known (what's deleted there isn't taken out of the
    /// archive); for the roles the archive hasn't (Archive, Junk Email), the account's. Elsewhere,
    /// a shared mailbox's folders too, the account's.
    pub fn role_folder_near(&self, account: &str, folder: &str, r: FolderRole) -> Option<String> {
        let acc = self.account(account)?;
        let own = acc.config.email.as_str();
        let archive = acc.folders.iter().find(|f| f.path == folder).and_then(|f| f.mailbox.as_deref()).filter(|m| m.eq_ignore_ascii_case(own));
        if let Some(mb) = archive
            && let Some(t) = acc.folders.iter().find(|t| t.mailbox_role == r && t.mailbox.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(mb)))
        {
            return Some(t.path.clone());
        }
        if archive.is_some() && r == FolderRole::Trash {
            return None;
        }
        acc.folder(r).map(|f| f.path.clone())
    }

    /// Whether message `k` is in the Deleted Items it would be deleted into (the account's, or in
    /// the online archive the archive's): deleted again, it's deleted for good.
    pub fn in_deleted_items(&self, k: &MessageKey) -> bool {
        self.role_folder_near(&k.account, &k.folder, FolderRole::Trash).is_some_and(|t| t == k.folder)
    }

    /// Delete permanently.
    pub fn expunge_selection(&mut self) -> CmdResult {
        let sel = self.selected_shared();
        if sel.is_empty() {
            return Err(CmdError::Disabled("no message selected".into()));
        }
        let next = self.successor(&self.selection.clone());
        let by_account = keys_by_account(sel.iter().map(|m| m.key.clone()));
        // Gone from an account its import writes, it would come back as the import goes on.
        for a in by_account.keys() {
            self.import_holds(a)?;
        }
        let n = sel.len();
        for (a, keys) in by_account {
            self.apply_op(&a, Op::Expunge { keys });
        }
        self.after_removal(next);
        Ok(serde_json::json!({ "deleted": n }))
    }

    pub(crate) fn after_removal(&mut self, next: Option<MessageKey>) {
        // An AI agent's takes nothing from under the user: what they have open stays open, and
        // nothing is opened for them (found in the twenty-eighth review). A message read under
        // `is:unread` has left the list, and is open still.
        let open = self.reading.as_ref().map(|r| r.key.clone());
        if self.for_agent.get() && open.is_none_or(|k| self.listed(&k) || !self.gone_from_folder(&k)) {
            self.selection.clear();
            self.focus = None;
            return;
        }
        // In its own window: the main window goes on as it was ([`Session::stand_back`]).
        if self.window_acted_on().is_some() {
            self.selection.clear();
            return;
        }
        self.reading = None;
        self.selection.clear();
        self.focus = None;
        if let Some(k) = next
            && self.list.iter().any(|m| m.key == k)
        {
            // Show the next message, but don't mark it read just because something was deleted.
            self.show_message(&k, false);
        }
    }

    /// Set or clear a flag on the selection (`on: None` toggles, following the first message).
    /// Flagged again or cleared, a follow-up marked complete no longer is.
    pub fn flag_selection(&mut self, flag: Flag, on: Option<bool>) -> CmdResult {
        let sel = self.selected_shared();
        let first = sel.first().ok_or_else(|| CmdError::Disabled("no message selected".into()))?;
        let current = flag.get(&first.flags);
        let on = on.unwrap_or(!current);
        if flag == Flag::Flagged {
            return self.flag_messages(&sel, on);
        }
        self.mark_selection(&sel, on, |m| flag.get(&m.flags), |keys, on| Op::SetFlag { keys, flag, on });
        Ok(serde_json::json!({ "on": on, "count": sel.len() }))
    }

    /// Put a mark on `sel` or take it off (`on`), each account's in one change, in the
    /// accounts' order: `has` says whether a message has it, `op` is the change for some keys.
    /// One Undo puts back the ones that changed.
    pub(crate) fn mark_selection(
        &mut self,
        sel: &[SharedSummary],
        on: bool,
        has: impl Fn(&Summary) -> bool,
        op: impl Fn(Vec<MessageKey>, bool) -> Op,
    ) {
        let changed = keys_by_account(sel.iter().filter(|m| has(m) != on).map(|m| m.key.clone()));
        if !changed.is_empty() {
            self.remember(Undo::Ops { ops: changed.into_iter().map(|(a, keys)| (a, vec![op(keys, !on)])).collect() });
        }
        for (a, keys) in keys_by_account(sel.iter().map(|m| m.key.clone())) {
            self.apply_op(&a, op(keys, on));
        }
    }

    pub(crate) fn remember(&mut self, u: Undo) {
        self.undo.push(u);
        self.undo_given = self.undo_given.wrapping_add(1);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
    }

    /// Put the last change back (Undo). An AI agent's puts back none in an account kept from
    /// agents, and leaves it to be undone (found in the twenty-fourth review: the user's own
    /// change there, put back by an agent's Undo).
    pub fn undo_last(&mut self) -> CmdResult {
        if let Some(u) = self.undo.last()
            && Self::undo_accounts(u).iter().any(|a| !self.reaches(a))
        {
            return Err(CmdError::Disabled("the last change is in an account kept from AI agents".into()));
        }
        let u = self.undo.pop().ok_or_else(|| CmdError::Disabled("nothing to undo".into()))?;
        match u {
            Undo::Ops { ops } => {
                for (account, ops) in ops {
                    for op in ops {
                        self.apply_op(&account, op);
                    }
                }
                Ok(serde_json::json!({ "undone": "changes" }))
            }
            Undo::FollowUp { ops, days } => {
                for (account, ops) in ops {
                    for op in ops {
                        self.apply_op(&account, op);
                    }
                }
                self.follow_up_back(days);
                Ok(serde_json::json!({ "undone": "changes" }))
            }
            Undo::Move { moves } => {
                // Each account's put back; one that can't be yet is kept to be tried again.
                let (mut n, mut again, mut failed) = (0, Vec::new(), None);
                for (account, to, back) in moves {
                    match self.move_back(&account, &to, &back) {
                        Ok(k) => n += k,
                        Err((e, keep)) => {
                            if keep {
                                again.push((account, to, back));
                            }
                            failed.get_or_insert(e);
                        }
                    }
                }
                if !again.is_empty() {
                    self.undo.push(Undo::Move { moves: again });
                }
                match failed {
                    Some(e) if n == 0 => Err(e),
                    _ => Ok(serde_json::json!({ "undone": "move", "count": n })),
                }
            }
            Undo::Folder { account, from, to } => self.folder_back(&account, &from, &to),
            Undo::Subject { key, subject } => self.subject_back(key, subject),
            Undo::Favorite(what) => self.favorite_back(what),
        }
    }

    /// The accounts a change kept for Undo is in.
    fn undo_accounts(u: &Undo) -> Vec<&str> {
        match u {
            Undo::Move { moves } => moves.iter().map(|(a, ..)| a.as_str()).collect(),
            Undo::Ops { ops } | Undo::FollowUp { ops, .. } => ops.iter().map(|(a, _)| a.as_str()).collect(),
            Undo::Folder { account, .. } => vec![account.as_str()],
            Undo::Subject { key, .. } => vec![key.account.as_str()],
            Undo::Favorite(crate::session::Favorite::Folder { folder, .. }) => vec![folder.account.as_str()],
            Undo::Favorite(_) => Vec::new(),
        }
    }

    /// A folder deleted into Deleted Items (now at `from`) put back where it was (`to`): not once
    /// it has gone from there, or something else has its place, or the folder it was in is gone.
    fn folder_back(&mut self, account: &str, from: &str, to: &str) -> CmdResult {
        let Some(f) = self.folder(account, from) else {
            return Err(CmdError::Failed("the folder isn't in Deleted Items any more, so it can't be put back".into()));
        };
        let d = f.delimiter.or(self.delimiter(account));
        if self.folder(account, to).is_some() {
            return Err(CmdError::Failed("another folder has its place now, so it can't be put back".into()));
        }
        if let Some((parent, _)) = d.and_then(|d| to.rsplit_once(d))
            && self.folder(account, parent).is_none()
        {
            return Err(CmdError::Failed("the folder it was in is gone, so it can't be put back".into()));
        }
        self.import_holds(account)?;
        self.apply_op(account, Op::RenameFolder { from: from.to_string(), to: to.to_string() });
        Ok(serde_json::json!({ "undone": "folder", "folder": to }))
    }

    /// The mail moved from `account`'s folders to `to` put back where each came from, found there
    /// by its Message-ID (`back`); how many. Refused, with whether to keep it to try again.
    fn move_back(&mut self, account: &str, to: &str, back: &[(String, String)]) -> Result<usize, (CmdError, bool)> {
        self.import_holds(account).map_err(|e| (e, true))?;
        self.folders_ready(&[(account.to_string(), to.to_string())]).map_err(|e| (e, true))?;
        // Where each one is now: the destination's messages with that Message-ID, by it (each
        // was looked for in the whole folder: 5,000 back from 55,000 took 0.4 s). Of two with
        // one id, each goes back once, the first listed first.
        let mut here: HashMap<String, VecDeque<MessageKey>> = HashMap::new();
        for m in &self.folder_state(account, to).messages {
            here.entry(m.message_id.clone()).or_default().push_back(m.key.clone());
        }
        let mut by_folder: std::collections::BTreeMap<String, Vec<MessageKey>> = std::collections::BTreeMap::new();
        let mut used = 0usize;
        for (id, from) in back {
            if let Some(k) = here.get_mut(id).and_then(VecDeque::pop_front) {
                used += 1;
                by_folder.entry(from.clone()).or_default().push(k);
            }
        }
        if by_folder.is_empty() {
            // Not there yet (the server is still moving them, and the folder they go to is read
            // after): try again in a moment. For a couple of minutes after the move; a server
            // account's, as a move on this computer is done at once.
            let server = self.account(account).is_some_and(|a| !a.is_local());
            if server && self.clock.now.saturating_sub(self.moved_at) < 120 {
                return Err((CmdError::Failed("still being moved; try Undo again in a moment".into()), true));
            }
            // Gone from there since (deleted for good, moved on, the folder emptied): nothing to
            // put back, and what was done before it can be undone. Kept to be tried again, it
            // stood in the way of every Undo after.
            return Err((CmdError::Failed("the mail isn't where it was moved to any more, so it can't be put back".into()), false));
        }
        let n = used;
        for (from, keys) in by_folder {
            self.apply_op(account, Op::Move { keys, to: from });
        }
        Ok(n)
    }
}

/// Message keys by their account, the accounts in order (the changes made to each go out so).
pub(crate) fn keys_by_account(keys: impl IntoIterator<Item = MessageKey>) -> BTreeMap<String, Vec<MessageKey>> {
    let mut out: BTreeMap<String, Vec<MessageKey>> = BTreeMap::new();
    for k in keys {
        out.entry(k.account.clone()).or_default().push(k);
    }
    out
}
