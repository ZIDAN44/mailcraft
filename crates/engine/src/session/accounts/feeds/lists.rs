//! The feeds as a list other readers take, and theirs taken here (OPML), the groups with them.

use std::collections::HashSet;

use mailcraft_model::feed::{ListedFeed, MAX_GROUPS_DEEP};

use super::groups::{IN, leaf};
use super::*;

impl Session {
    /// Follow the feeds the OPML file `bytes` lists, in its groups. How many were added, were
    /// followed already, and were left out (past [`MAX_FEEDS`], or not to be read here).
    pub fn import_feeds(&mut self, bytes: &[u8]) -> CmdResult {
        self.can_follow()?;
        let listed = mime::feed::read_opml(bytes).map_err(|e| CmdError::Failed(e.why().into()))?;
        let mut followed: HashSet<String> = self.feeds.list.iter().map(|f| f.url.clone()).collect();
        let mut groups: HashSet<String> = self.feed_groups().map(|f| f.path.clone()).collect();
        let mut paths = self.feed_paths(None);
        let (mut folders, mut added) = (Vec::new(), Vec::new());
        let (mut already, mut left) = (0usize, 0usize);
        for f in listed {
            let url = feed_link(&f.url).filter(|u| !self.feed_in_the_clear(u));
            let Some(url) = url.filter(|u| followed.len() < MAX_FEEDS || followed.contains(u)) else {
                left += 1;
                continue;
            };
            if followed.contains(&url) {
                already += 1;
                continue;
            }
            let mut group: Option<String> = None;
            for name in f.groups.iter().take(MAX_GROUPS_DEEP) {
                let (path, new) = paths.group(&mut groups, group.as_deref(), name);
                if new {
                    folders.push((path.clone(), false));
                }
                group = Some(path);
            }
            let named = !f.name.trim().is_empty();
            let folder = paths.take(group.as_deref(), if named { &f.name } else { host_of(&url) });
            folders.push((folder.clone(), true));
            let id = self.new_feed_id(&url, followed.len());
            added.push(FeedSubscription { id, url: url.clone(), folder, site: f.site, named, ..Default::default() });
            followed.insert(url);
        }
        let n = added.len();
        if n > 0 {
            let account = self.feeds_account_made()?;
            if let Err(e) = self.make_feed_folders(folders) {
                self.drop_empty_feeds_account(&account);
                return Err(e);
            }
            self.feeds.list.extend(added);
            self.save_feeds();
            if self.view == View::Empty {
                self.open_view(self.default_view());
            }
            // Never read, so due now.
            self.feeds_due();
        }
        Ok(serde_json::json!({"added": n, "already": already, "leftOut": left}))
    }

    /// The feeds followed as an OPML file, in the folder pane's order, and how many. Without the
    /// user names they're signed in to with: a list is for handing on.
    pub fn feeds_file(&self) -> Result<(String, usize), CmdError> {
        let account = self.accounts.iter().find(|a| a.is_feeds()).filter(|a| self.reaches(&a.config.id));
        let folders = account.map(|a| self.pane_folders(a)).unwrap_or_default();
        let listed: Vec<ListedFeed> = folders
            .iter()
            .filter_map(|x| self.feeds.list.iter().find(|f| f.folder == x.path))
            .map(|f| {
                let mut groups: Vec<String> = f.folder.split(IN).map(leaf).collect();
                let name = groups.pop().unwrap_or_default();
                ListedFeed { url: f.url.clone(), name, site: f.site.clone(), groups }
            })
            .collect();
        if listed.is_empty() {
            return Err(CmdError::Failed("you follow no feed".into()));
        }
        Ok((mime::feed::write_opml(FEEDS_ACCOUNT, &listed), listed.len()))
    }
}
