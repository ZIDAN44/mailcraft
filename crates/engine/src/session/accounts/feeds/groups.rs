//! Groups of feeds: folders of the feeds' account that hold feeds and other groups, never items
//! of their own. A feed's folder is in the group it's in, so its path says which.

use std::collections::HashSet;

use mailcraft_model::feed::MAX_GROUPS_DEEP;
use mailcraft_model::{child_path, is_within, utf7};

use super::*;

/// What parts a group's path from what's in it.
pub(super) const IN: char = '/';
/// Where items put off wait.
pub const SNOOZED_ITEMS: &str = "Snoozed";
/// The names the feeds' account keeps for its own folders, at its top.
const KEPT: [&str; 3] = ["inbox", "deleted items", "snoozed"];

/// `title` as a folder's name: on one line, without what a path or a pattern is made of.
fn sound(title: &str) -> String {
    let kept: String = title
        .chars()
        .map(|c| match c {
            // As a JMAP mailbox's name shows it.
            '/' => '∕',
            '*' | '%' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let kept: String = kept.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NAME_MAX).collect();
    match kept.trim() {
        "" | "." | ".." => "Feed".into(),
        k => k.into(),
    }
}

/// The path a folder called `name` in `group` has; the error that it can't be called that.
fn path_in(group: Option<&str>, name: &str) -> Result<String, CmdError> {
    let path = child_path(group, Some(IN), &name.trim().replace(IN, "∕")).map_err(CmdError::Params)?;
    if group.is_none() && KEPT.contains(&folded(&path).as_str()) { Err(taken(name)) } else { Ok(path) }
}

fn taken(name: &str) -> CmdError {
    CmdError::Params(format!("there is already a folder called {}", name.trim()))
}

fn too_deep() -> CmdError {
    CmdError::Params("groups can't go any deeper".into())
}

/// How many names a path is of.
fn depth(path: &str) -> usize {
    path.split(IN).count()
}

/// The name at the end of a path, as it's shown.
pub(super) fn leaf(path: &str) -> String {
    utf7::decode(path.rsplit(IN).next().unwrap_or(path))
}

/// A path as it's told from others: its names read, in lower case. (Written, letters that aren't
/// ASCII are in base64, where case tells one from another.)
fn folded(path: &str) -> String {
    utf7::decode(path).to_lowercase()
}

/// The paths folders of the feeds' account have, and those about to be made, [`folded`]: two
/// never differ by case alone.
pub(super) struct Paths(HashSet<String>);

impl Paths {
    fn has(&self, path: &str) -> bool {
        self.0.contains(&folded(path))
    }

    /// The paths `base`, a name a folder can have, has in `group`: its own, then with a number.
    fn names(&self, group: Option<&str>, base: String) -> impl Iterator<Item = String> {
        let group = group.map(str::to_string);
        // One of these is free: there are more of them than paths.
        let tries = u32::try_from(self.0.len() + KEPT.len()).unwrap_or(u32::MAX).saturating_add(2);
        std::iter::once(base.clone()).chain((2..=tries).map(move |n| format!("{base} ({n})"))).filter_map(move |n| path_in(group.as_deref(), &n).ok())
    }

    /// A path in `group` for what calls itself `title`, with a number when another has it; taken
    /// from now on.
    pub(super) fn take(&mut self, group: Option<&str>, title: &str) -> String {
        let path = self.names(group, sound(title)).find(|p| !self.has(p)).unwrap_or_else(|| sound(title));
        self.0.insert(folded(&path));
        path
    }

    /// [`Paths::take`] for a folder that has its `name` already, which stays whole.
    fn keep(&mut self, group: Option<&str>, name: &str) -> String {
        let free = self.names(group, name.to_string()).find(|p| !self.has(p));
        match free {
            Some(path) => {
                self.0.insert(folded(&path));
                path
            }
            None => self.take(group, name),
        }
    }

    /// The group called `title` in `group`: the one among `groups` (numbered, where a feed has
    /// its name), or its path to make (`true`).
    pub(super) fn group(&mut self, groups: &mut HashSet<String>, group: Option<&str>, title: &str) -> (String, bool) {
        for path in self.names(group, sound(title)) {
            let path = folded(&path);
            if let Some(g) = groups.iter().find(|g| folded(g) == path) {
                return (g.clone(), false);
            }
            if !self.0.contains(&path) {
                break;
            }
        }
        let path = self.take(group, title);
        groups.insert(path.clone());
        (path, true)
    }
}

impl Session {
    /// The feeds' account's folders, or none.
    fn feed_folders(&self) -> &[Folder] {
        self.accounts.iter().find(|a| a.is_feeds()).map_or(&[], |a| &a.folders)
    }

    /// The groups of feeds.
    pub fn feed_groups(&self) -> impl Iterator<Item = &Folder> {
        self.feed_folders().iter().filter(|f| !f.selectable)
    }

    /// Whether `folder` of `account` is a group of feeds.
    pub fn is_feed_group(&self, account: &str, folder: &str) -> bool {
        self.feeds_account() == Some(account) && self.feed_groups().any(|f| f.path == folder)
    }

    /// The paths taken in the feeds' account, but `own`.
    pub(super) fn feed_paths(&self, own: Option<&str>) -> Paths {
        Paths(self.feed_folders().iter().map(|f| f.path.as_str()).filter(|p| Some(*p) != own).map(folded).collect())
    }

    /// The path of a folder called `name` in `group`; an error when it can't be called that, or
    /// another there is (but `own`).
    pub(super) fn feed_folder_called(&self, group: Option<&str>, name: &str, own: Option<&str>) -> Result<String, CmdError> {
        let path = path_in(group, name)?;
        if self.feed_paths(own).has(&path) { Err(taken(name)) } else { Ok(path) }
    }

    /// The group at the path `group`; none for the top.
    pub(super) fn feed_group_named<'a>(&self, group: Option<&'a str>) -> Result<Option<&'a str>, CmdError> {
        match group.filter(|g| !g.is_empty()) {
            None => Ok(None),
            Some(g) if self.feed_groups().any(|f| f.path == g) => Ok(Some(g)),
            Some(g) => Err(CmdError::Params(format!("no group of feeds `{}`", g.chars().take(80).collect::<String>()))),
        }
    }

    /// Folders made in the feeds' account, all in one write: each a feed's, or (`false`) a group.
    pub(super) fn make_feed_folders(&mut self, folders: Vec<(String, bool)>) -> Result<(), CmdError> {
        let failed = |e: String| CmdError::Failed(format!("the feeds' folders couldn't be saved: {e}"));
        let store = self.store.clone().ok_or_else(|| failed("there is nowhere to keep them".into()))?;
        let Some(a) = self.accounts.iter_mut().find(|a| a.is_feeds()) else { return Err(failed("there are no feeds".into())) };
        let account = a.config.id.clone();
        let new = |(path, selectable)| Folder { account: account.clone(), path, delimiter: Some(IN), selectable, ..Default::default() };
        let mut all = a.folders.clone();
        all.extend(folders.into_iter().map(new));
        mailcraft_model::arrange_folders(&mut all, None, false);
        store.save_folders(&account, &all).map_err(|e| failed(e.to_string()))?;
        a.folders = all;
        self.mail_changed();
        self.search_folders_changed(&account);
        Ok(())
    }

    /// A new group called `name`, in `parent` or at the top.
    pub(crate) fn make_feed_group(&mut self, parent: Option<&str>, name: &str) -> CmdResult {
        let parent = self.feed_group_named(parent)?;
        if parent.map_or(0, depth) >= MAX_GROUPS_DEEP {
            return Err(too_deep());
        }
        if self.feed_groups().count() >= MAX_FEEDS {
            return Err(CmdError::Params("no more groups can be made".into()));
        }
        let path = self.feed_folder_called(parent, name, None)?;
        self.make_feed_folders(vec![(path.clone(), false)])?;
        Ok(serde_json::json!({ "created": path }))
    }

    /// Whether `path` is a feed's folder, a group, or one whose feed is gone (the list of them
    /// damaged): the account's own can't be changed.
    fn feed_folder_to_change(&self, path: &str) -> Result<(), CmdError> {
        let f = self.feed_folders().iter().find(|f| f.path == path).ok_or_else(|| CmdError::Params(format!("no folder `{path}`")))?;
        if !f.is_fixed() && path != SNOOZED_ITEMS {
            return Ok(());
        }
        Err(CmdError::Failed(format!("{} can't be renamed, moved or deleted", f.display_name())))
    }

    /// Call a group `name`.
    pub(crate) fn rename_feed_group(&mut self, path: &str, name: &str) -> CmdResult {
        self.feed_folder_to_change(path)?;
        let to = self.feed_folder_called(Self::parent_of(path, Some(IN)), name, Some(path))?;
        self.move_feed_folder(path, &to)?;
        Ok(serde_json::json!({ "renamed": to }))
    }

    /// Move a feed, or a group with all in it, into `group` (`None`: out of every one).
    pub(crate) fn move_feed(&mut self, path: &str, group: Option<&str>) -> CmdResult {
        self.feed_folder_to_change(path)?;
        let group = self.feed_group_named(group)?;
        if group.is_some_and(|g| is_within(g, path, Some(IN))) {
            return Err(CmdError::Params("a group can't be moved into itself".into()));
        }
        // How deep the groups go in it, itself among them.
        let within = self.feed_groups().filter(|f| is_within(&f.path, path, Some(IN)));
        let own = within.map(|f| depth(&f.path).saturating_sub(depth(path)) + 1).max().unwrap_or(0);
        if group.map_or(0, depth) + own > MAX_GROUPS_DEEP {
            return Err(too_deep());
        }
        let to = self.feed_folder_called(group, &leaf(path), Some(path))?;
        self.move_feed_folder(path, &to)?;
        Ok(serde_json::json!({ "moved": to }))
    }

    /// Take a group away: what's in it goes to where it was. (Or a folder no feed has.)
    pub(crate) fn remove_feed_group(&mut self, path: &str) -> CmdResult {
        self.feed_folder_to_change(path)?;
        let up = Self::parent_of(path, Some(IN)).map(str::to_string);
        let in_it = |f: &&Folder| Self::parent_of(&f.path, Some(IN)) == Some(path);
        let inside: Vec<String> = self.feed_folders().iter().filter(in_it).map(|f| f.path.clone()).collect();
        for from in &inside {
            let to = self.feed_paths(None).keep(up.as_deref(), &leaf(from));
            self.move_feed_folder(from, &to)?;
        }
        let account = self.feeds_account().map(str::to_string).unwrap_or_default();
        self.apply_op(&account, Op::DeleteFolder { path: path.to_string() });
        Ok(serde_json::json!({ "removed": path, "movedOut": inside.len() }))
    }

    /// The folder items put off wait in, made when it isn't there.
    pub(crate) fn snoozed_items_folder(&mut self) -> Result<String, CmdError> {
        if !self.feed_folders().iter().any(|f| f.path == SNOOZED_ITEMS) {
            self.make_feed_folders(vec![(SNOOZED_ITEMS.into(), true)])?;
        }
        Ok(SNOOZED_ITEMS.into())
    }

    /// A folder of the feeds' account renamed or moved: the feeds in it are found there.
    pub(crate) fn feeds_follow_folder(&mut self, account: &str, from: &str, to: &str) {
        if self.feeds_account() != Some(account) {
            return;
        }
        for f in &mut self.feeds.list {
            if let Some(new) = mailcraft_model::rebase_path(&f.folder, from, to, Some(IN)) {
                f.folder = new;
            }
        }
        self.save_feeds();
    }
}
