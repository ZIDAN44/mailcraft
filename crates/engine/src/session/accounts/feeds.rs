//! News feeds (RSS and Atom, issue #543), as Outlook's RSS Feeds folder: each followed by its
//! address and kept as a folder of a local account of their own, its items as messages. Read
//! again every hour or as seldom as the feed asks, at once on Refresh, and with Send / Receive
//! for all accounts. Nothing here talks to the network ([`Job::FetchFeed`]).

use mailcraft_model::feed::{FEEDS_ACCOUNT, FeedRead, FeedSubscription, MAX_FEEDS, feed_link, host_of};
use mailcraft_model::hash::fnv1a;

use super::*;

mod filing;
mod refusing;

/// The feeds followed, kept with their account.
const FEEDS_DOC: &str = "feeds.json";
/// The largest list of them read back.
const FEEDS_DOC_MAX: u64 = 4 << 20;
/// After a failed read, tried again this much later.
const RETRY: i64 = 3600;
/// A read not answered in this long isn't waited for: the feed can be asked for again.
const ANSWERED_BY: i64 = 300;
/// The longest name a folder takes from its feed's title, in characters.
const NAME_MAX: usize = 60;

/// The feeds followed.
#[derive(Debug, Default)]
pub(crate) struct Feeds {
    list: Vec<FeedSubscription>,
    /// Those being read, and since when.
    reading: HashMap<String, i64>,
    /// The number each was last asked for with, and the last one given.
    asked: HashMap<String, u64>,
    last_asked: u64,
    /// The list couldn't be read back: never saved over.
    unread: bool,
}

impl AccountState {
    /// The account that holds the news feeds.
    pub fn is_feeds(&self) -> bool {
        self.config.feeds
    }
}

impl Session {
    /// The feeds followed, in the order they were added.
    pub fn feeds(&self) -> &[FeedSubscription] {
        &self.feeds.list
    }

    /// The accounts that are the user's: every one but the feeds' own.
    pub fn mail_accounts(&self) -> impl Iterator<Item = &AccountState> {
        self.accounts.iter().filter(|a| !a.is_feeds())
    }

    /// Whether there's an account of the user's own, to write mail from and keep events in.
    pub fn has_mail_account(&self) -> bool {
        self.mail_accounts().next().is_some()
    }

    /// The account that holds the feeds, once one is followed.
    pub fn feeds_account(&self) -> Option<&str> {
        self.accounts.iter().find(|a| a.is_feeds()).map(|a| a.config.id.as_str())
    }

    /// The feed whose items `folder` of `account` holds.
    pub fn feed_of(&self, account: &str, folder: &str) -> Option<&FeedSubscription> {
        self.account(account).filter(|a| a.is_feeds())?;
        self.feeds.list.iter().find(|f| f.folder == folder)
    }

    /// Whether message `key` is an item of a feed (one deleted, in Deleted Items, too).
    pub fn is_feed_item(&self, key: &MessageKey) -> bool {
        self.account(&key.account).is_some_and(AccountState::is_feeds)
    }

    /// The page on the web the feed's item `key` is of, when it gives one.
    pub fn feed_page(&self, key: &MessageKey) -> Option<String> {
        if self.is_feed_item(key) { mime::feed::page_link(&self.body_raw(key)?) } else { None }
    }

    /// The number of a feed's last read ([`Event::FeedFetched`] has it).
    pub fn feed_asked(&self, id: &str) -> Option<u64> {
        self.feeds.asked.get(id).copied()
    }

    /// Whether a feed is being read now.
    pub fn feed_reading(&self, id: &str) -> bool {
        self.feeds.reading.contains_key(id)
    }

    /// The feeds as they were kept.
    pub(super) fn load_feeds(&mut self) {
        let Some(account) = self.feeds_account().map(str::to_string) else { return };
        let Some(store) = &self.store else { return };
        match store.load_account_doc_at_most::<Vec<FeedSubscription>>(&account, FEEDS_DOC, FEEDS_DOC_MAX) {
            Ok(list) => self.feeds.list = list,
            Err(e) => {
                self.feeds.unread = true;
                self.notice(format!("your news feeds couldn't be read, so they aren't kept up to date: {e}"), true);
            }
        }
    }

    fn save_feeds(&mut self) {
        let Some(account) = self.feeds_account().map(str::to_string) else { return };
        if self.feeds.unread {
            return;
        }
        if let Some(store) = &self.store
            && let Err(e) = store.save_account_doc(&account, FEEDS_DOC, &self.feeds.list)
        {
            self.notice(format!("your news feeds couldn't be saved: {e}"), true);
        }
    }

    /// Follow the feed at `url`, its folder called `name` (else what the feed calls itself, once
    /// read; its host until then); read at once.
    pub fn add_feed(&mut self, url: &str, name: Option<&str>) -> CmdResult {
        let link =
            feed_link(url).ok_or_else(|| CmdError::Params(format!("not a feed's address: {}", url.trim().chars().take(80).collect::<String>())))?;
        if self.org.require_encryption && link.to_ascii_lowercase().starts_with("http://") {
            return Err(CmdError::Params(crate::session::organisation::ENCRYPTION_REQUIRED.into()));
        }
        // An AI agent's, the feeds kept from it: nothing of them is said, or added to.
        if self.feeds_account().is_some_and(|a| !self.reaches(a)) {
            return Err(CmdError::Disabled("the news feeds are kept from AI agents".into()));
        }
        if self.feeds.unread {
            return Err(CmdError::Failed("your news feeds couldn't be read, so none can be added".into()));
        }
        if let Some(f) = self.feeds.list.iter().find(|f| f.url == link) {
            log::info!("a feed followed already: {}", f.id);
            return Err(CmdError::Params("you follow that feed already".into()));
        }
        if self.feeds.list.len() >= MAX_FEEDS {
            return Err(CmdError::Params(format!("at most {MAX_FEEDS} feeds can be followed")));
        }
        let name = name.map(str::trim).filter(|n| !n.is_empty());
        // The name checked before an account is made for it.
        let given = name.map(|n| self.feed_folder_called(n, None)).transpose()?;
        let account = match self.feeds_account() {
            Some(a) => a.to_string(),
            None => self.make_feeds_account()?,
        };
        let folder = given.unwrap_or_else(|| self.free_feed_folder(host_of(&link), None));
        self.apply_op(&account, Op::CreateFolder { path: folder.clone() });
        if self.folder(&account, &folder).is_none() {
            self.drop_empty_feeds_account(&account);
            return Err(CmdError::Failed("the feed's folder couldn't be made".into()));
        }
        // Its own for good: one removed and followed again is another, its items' ids too.
        let id = format!("{:016x}", fnv1a(format!("{link}\0{}\0{}", self.clock.now, self.feeds.list.len()).as_bytes()));
        self.feeds.list.push(FeedSubscription { id: id.clone(), url: link, folder: folder.clone(), named: name.is_some(), ..Default::default() });
        self.fetch_feed(&account, &id);
        self.save_feeds();
        if self.view == View::Empty {
            self.open_view(View::Folder { account: account.clone(), folder: folder.clone() });
        }
        Ok(serde_json::json!({"feed": id, "account": account, "folder": folder}))
    }

    /// The account that holds the feeds made, with the Deleted Items its items go to.
    fn make_feeds_account(&mut self) -> Result<String, CmdError> {
        let store = self.store.clone().ok_or_else(|| CmdError::Failed("there is nowhere to keep it".into()))?;
        let id = self.new_account_id();
        let deleted = Folder { account: id.clone(), path: "Deleted Items".into(), role: FolderRole::Trash, selectable: true, ..Default::default() };
        store.save_folders(&id, std::slice::from_ref(&deleted)).map_err(|e| CmdError::Failed(e.to_string()))?;
        let config = AccountConfig {
            id: id.clone(),
            name: FEEDS_ACCOUNT.into(),
            // Shown where an account's address would be; never an address, so never "me".
            email: FEEDS_ACCOUNT.into(),
            color: u8::try_from(self.accounts.len() % usize::from(ACCOUNT_COLORS)).unwrap_or(0),
            feeds: true,
            ..Default::default()
        };
        self.accounts.push(AccountState {
            config,
            folders: vec![deleted],
            status: SyncStatus::Offline,
            quota: None,
            vacation: VacationState::Unknown,
            server_rules: Default::default(),
            shared_refused: Vec::new(),
        });
        self.feeds = Feeds::default();
        self.save_accounts();
        Ok(id)
    }

    /// The feeds' account gone again when it holds none.
    fn drop_empty_feeds_account(&mut self, account: &str) {
        if self.feeds.list.is_empty() {
            let _ = self.drop_account(account, Leaves::Nothing);
        }
    }

    /// The feeds' account goes after every other: the first account is the user's mail.
    pub(super) fn feeds_go_last(&mut self) {
        self.accounts.sort_by_key(AccountState::is_feeds);
    }

    /// The path of a feed's folder called `name`; an error when it can't be called that, or
    /// another folder is (but `own`).
    fn feed_folder_called(&self, name: &str, own: Option<&str>) -> Result<String, CmdError> {
        let path = mailcraft_model::child_path(None, None, name).map_err(CmdError::Params)?;
        let same = |p: &str| p.to_lowercase() == path.to_lowercase() && Some(p) != own;
        let taken = self.accounts.iter().filter(|a| a.is_feeds()).flat_map(|a| &a.folders).any(|f| same(&f.path));
        if taken || ["inbox", "deleted items"].contains(&path.to_lowercase().as_str()) {
            return Err(CmdError::Params(format!("there is already a folder called {}", name.trim())));
        }
        Ok(path)
    }

    /// A folder for a feed that calls itself `title`: what of it a folder can be called, with a
    /// number when another is called that (but `own`).
    fn free_feed_folder(&self, title: &str, own: Option<&str>) -> String {
        let kept: String = title.chars().map(|c| if c.is_control() || matches!(c, '*' | '%') { ' ' } else { c }).collect();
        let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
        let kept: String = kept.chars().take(NAME_MAX).collect();
        let base = match kept.trim() {
            "" | "." | ".." => "Feed",
            k => k,
        };
        let numbered = (2..=MAX_FEEDS + 2).map(|n| format!("{base} ({n})"));
        std::iter::once(base.to_string())
            .chain(numbered)
            .find_map(|n| self.feed_folder_called(&n, own).ok())
            .unwrap_or_else(|| format!("Feed {}", self.clock.now))
    }

    /// The feed `feed` names: its id, its address, or its folder.
    pub fn feed_named(&self, feed: &str) -> Result<&FeedSubscription, CmdError> {
        let none = || CmdError::Params(format!("you follow no feed `{}`", feed.chars().take(80).collect::<String>()));
        // An AI agent's: in an account it sees.
        if !self.feeds_account().is_some_and(|a| self.reaches(a)) {
            return Err(none());
        }
        let link = feed_link(feed);
        self.feeds.list.iter().find(|f| f.id == feed || f.folder == feed || Some(&f.url) == link.as_ref()).ok_or_else(none)
    }

    /// Call a feed's folder `name`.
    pub fn rename_feed(&mut self, feed: &str, name: &str) -> CmdResult {
        let (id, from) = self.feed_named(feed).map(|f| (f.id.clone(), f.folder.clone()))?;
        let to = self.feed_folder_called(name, Some(&from))?;
        self.move_feed_folder(&id, &from, &to)?;
        if let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) {
            f.named = true;
        }
        self.save_feeds();
        Ok(serde_json::json!({"feed": id, "renamed": to}))
    }

    /// A feed's folder renamed, the feed with it.
    fn move_feed_folder(&mut self, id: &str, from: &str, to: &str) -> Result<(), CmdError> {
        let account = self.feeds_account().map(str::to_string).unwrap_or_default();
        if from == to {
            return Ok(());
        }
        self.apply_op(&account, Op::RenameFolder { from: from.to_string(), to: to.to_string() });
        if self.folder(&account, to).is_none() {
            return Err(CmdError::Failed("the feed's folder couldn't be renamed".into()));
        }
        if let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) {
            f.folder = to.to_string();
        }
        Ok(())
    }

    /// Stop following a feed: its folder goes with its items, and the feeds' account with the
    /// last of them.
    pub fn remove_feed(&mut self, feed: &str) -> CmdResult {
        let (id, folder, url) = self.feed_named(feed).map(|f| (f.id.clone(), f.folder.clone(), f.url.clone()))?;
        let account = self.feeds_account().map(str::to_string).unwrap_or_default();
        self.feeds.list.retain(|f| f.id != id);
        self.feeds.reading.remove(&id);
        if self.feeds.list.is_empty() && !self.feeds.unread {
            self.drop_account(&account, Leaves::Nothing)?;
        } else {
            self.save_feeds();
            if self.folder(&account, &folder).is_some() {
                self.apply_op(&account, Op::DeleteFolder { path: folder });
            }
            if let Some(store) = &self.store
                && let Err(e) = store.remove_account_doc(&account, &filing::seen_doc(&id))
            {
                log::warn!("a feed's list of items couldn't be removed: {e}");
            }
        }
        Ok(serde_json::json!({"removed": id, "url": url}))
    }

    /// The account and what's known of its feeds forgotten: removed as an account is.
    pub(super) fn forget_feeds(&mut self) {
        self.feeds = Feeds::default();
    }

    /// Read a feed again now, or all of them; how many.
    pub fn refresh_feeds(&mut self, feed: Option<&str>) -> Result<usize, CmdError> {
        let ids: Vec<String> = match feed {
            Some(f) => vec![self.feed_named(f)?.id.clone()],
            None => self.feeds.list.iter().map(|f| f.id.clone()).collect(),
        };
        let Some(account) = self.feeds_account().filter(|a| self.reaches(a)).map(str::to_string) else { return Ok(0) };
        for id in &ids {
            self.fetch_feed(&account, id);
        }
        self.save_feeds();
        Ok(ids.len())
    }

    /// Feeds due to be read again (each frame: cheap when none is). None while working offline.
    pub(crate) fn feeds_due(&mut self) {
        if self.feeds.list.is_empty() || self.prefs.work_offline {
            return;
        }
        let now = self.clock.now;
        // One nothing came of (its answer lost) isn't being read for good.
        self.feeds.reading.retain(|_, at| *at <= now && now.saturating_sub(*at) < ANSWERED_BY);
        let due: Vec<String> = self
            .feeds
            .list
            .iter()
            .filter(|f| !self.feeds.reading.contains_key(&f.id))
            .filter(|f| {
                let wait = if f.error.is_some() || f.fetched < f.tried { RETRY } else { f.interval() };
                // Tried "in the future": the clock was set back; don't wait for it.
                f.tried > now || now.saturating_sub(f.tried) >= wait
            })
            .map(|f| f.id.clone())
            .collect();
        let Some(account) = self.feeds_account().filter(|_| !due.is_empty()).map(str::to_string) else { return };
        for id in &due {
            self.fetch_feed(&account, id);
        }
        self.save_feeds();
    }

    /// Ask for a feed to be read, noting when; one being read isn't asked for twice.
    fn fetch_feed(&mut self, account: &str, id: &str) {
        let now = self.clock.now;
        if self.feeds.reading.get(id).is_some_and(|at| *at <= now && now.saturating_sub(*at) < ANSWERED_BY) {
            return;
        }
        let encrypted_only = self.org.require_encryption;
        self.feeds.last_asked += 1;
        self.feeds.asked.insert(id.to_string(), self.feeds.last_asked);
        let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) else { return };
        f.tried = now;
        // Followed before the organisation asked for encryption: not read, and it says why.
        if encrypted_only && f.url.to_ascii_lowercase().starts_with("http://") {
            f.error = Some(crate::session::organisation::ENCRYPTION_REQUIRED.into());
            return;
        }
        let job = Job::FetchFeed {
            account: account.to_string(),
            feed: f.source(),
            etag: f.etag.clone(),
            modified: f.modified.clone(),
            asked: self.feeds.last_asked,
        };
        self.feeds.reading.insert(id.to_string(), now);
        self.jobs.push(job);
    }

    /// What reading a feed came to: its new items filed, those that changed put in place of what
    /// was kept. A failure keeps them all, and says why.
    pub(crate) fn apply_feed(&mut self, account: &str, id: &str, asked: u64, read: FeedRead) {
        // One removed, or followed at another address, since it was asked for.
        if self.feeds_account() != Some(account) || self.feed_asked(id) != Some(asked) || !self.feeds.list.iter().any(|f| f.id == id) {
            return;
        }
        self.feeds.reading.remove(id);
        let now = self.clock.now;
        let first = self.feeds.list.iter().any(|f| f.id == id && f.fetched == 0 && f.error.is_none());
        let mut version = None;
        let failed = match read {
            FeedRead::Failed { error } => Some(error),
            FeedRead::Unchanged => None,
            // (Neither is asked of the user yet.)
            FeedRead::Page { .. } => Some(mime::feed::NotAFeed::WebPage.why().into()),
            FeedRead::SignIn { .. } => Some(FeedRead::refusal(401)),
            FeedRead::Read { feed, etag, modified } => {
                self.name_from_feed(id, &feed.title);
                match self.file_feed(account, id, &feed) {
                    Err(e) => Some(format!("its items couldn't be kept: {e}")),
                    Ok(left) => {
                        // With something of it still to be taken, it's asked for whole again.
                        version = Some(if left { Default::default() } else { (etag, modified) });
                        feed.damaged.then(|| "the feed is damaged: only the items before that were read".to_string())
                    }
                }
            }
        };
        let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) else { return };
        if failed.is_none() || version.is_some() {
            f.fetched = now.max(f.tried);
        }
        if let Some(v) = version {
            (f.etag, f.modified) = v;
        }
        f.error = failed.clone();
        if let (Some(e), true) = (failed, first) {
            self.notice(e, true);
        }
        self.save_feeds();
    }

    /// A feed read for the first time names its folder, unless the user did.
    fn name_from_feed(&mut self, id: &str, title: &str) {
        let Some(from) = self.feeds.list.iter().find(|f| f.id == id && f.fetched == 0 && !f.named).map(|f| f.folder.clone()) else { return };
        if title.trim().is_empty() {
            return;
        }
        let to = self.free_feed_folder(title, Some(&from));
        if let Err(e) = self.move_feed_folder(id, &from, &to) {
            log::warn!("a feed keeps its host's name: {e}");
        }
    }
}
