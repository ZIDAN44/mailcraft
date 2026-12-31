//! The session: accounts' folder lists and what's kept of each folder.

use super::opening::FRESH_SECS;
use super::*;

mod across;
mod arriving;
mod aside;
mod echo;
mod folder_copies;
mod folder_order;
mod folding;
mod nav;
mod patch;
mod row_buttons;
mod rows;
mod sent_aside;
pub(crate) use across::{Asked, Transfer};
pub(crate) use arriving::Arriving;
pub(crate) use aside::FolderAside;
pub(crate) use echo::{Echo, Echoes};
pub(crate) use folder_copies::FolderCopy;
pub use folder_copies::FolderCopying;
pub(crate) use folding::FolderFolds;
pub(crate) use nav::{ListNav, NO_ROW, folder_hash, key_hash, key_hash_in};
pub use row_buttons::{ROW_ACTIONS_MAX, RowAction};
pub use rows::{ARRANGE_HEADINGS, Arrange, PINNED_HEADING, Row, arrange_list};
pub(crate) use sent_aside::SentIndex;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListFilter {
    #[default]
    All,
    Unread,
    Flagged,
    Attachments,
    /// Carrying a category.
    Categorized,
    /// Marked high importance by the sender.
    Important,
    /// Sent to the account's address, or copied to it.
    ToMe,
}

impl ListFilter {
    /// The filters shown as tabs above the list.
    pub const ALL: [ListFilter; 4] = [ListFilter::All, ListFilter::Unread, ListFilter::Flagged, ListFilter::Attachments];
    /// Every filter (the Home tab's Filter menu).
    pub const EVERY: [ListFilter; 7] = [
        ListFilter::All,
        ListFilter::Unread,
        ListFilter::Flagged,
        ListFilter::Attachments,
        ListFilter::Categorized,
        ListFilter::Important,
        ListFilter::ToMe,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ListFilter::All => "All",
            ListFilter::Unread => "Unread",
            ListFilter::Flagged => "Flagged",
            ListFilter::Attachments => "Has files",
            ListFilter::Categorized => "Categorized",
            ListFilter::Important => "Important",
            ListFilter::ToMe => "To or Cc me",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ListFilter::All => "all",
            ListFilter::Unread => "unread",
            ListFilter::Flagged => "flagged",
            ListFilter::Attachments => "attachments",
            ListFilter::Categorized => "categorized",
            ListFilter::Important => "important",
            ListFilter::ToMe => "toMe",
        }
    }
}

impl Session {
    pub fn account(&self, id: &str) -> Option<&AccountState> {
        self.accounts.iter().find(|a| a.config.id == id)
    }

    /// How account `id` is named over its calendars and address books: its address, and a
    /// calendar-only account's server too while another account has that address (issue #366:
    /// an Apple ID that is a mail account's address), so the two aren't named the same.
    pub fn account_heading(&self, id: &str) -> String {
        let Some(a) = self.account(id) else { return String::new() };
        let email = &a.config.email;
        let shared = self.accounts.iter().any(|o| o.config.id != id && o.config.email.trim().eq_ignore_ascii_case(email.trim()));
        let dav = a.config.dav.as_ref().filter(|_| shared && a.config.is_calendar_only());
        let url = dav.map(|d| if d.caldav.trim().is_empty() { d.carddav.trim() } else { d.caldav.trim() }).unwrap_or_default();
        let rest = url.split_once("://").map_or(url, |(_, r)| r);
        match rest.split(['/', '?', '#', ':']).next().filter(|h| !h.is_empty()) {
            Some(host) => format!("{email} · {host}"),
            None => email.clone(),
        }
    }

    /// A copy of account `id`'s settings, to change and give to [`Session::update_account`] (or
    /// a job); the error that there's no such account.
    pub(crate) fn config_of(&self, id: &str) -> Result<AccountConfig, CmdError> {
        self.account(id).map(|a| a.config.clone()).ok_or_else(|| CmdError::Params(format!("no account `{id}`")))
    }

    pub(super) fn account_mut(&mut self, id: &str) -> Option<&mut AccountState> {
        self.accounts.iter_mut().find(|a| a.config.id == id)
    }

    pub fn folder(&self, account: &str, path: &str) -> Option<&Folder> {
        self.account(account).and_then(|a| a.folders.iter().find(|f| f.path == path))
    }

    /// What opens at the start: the first account's Inbox, as Outlook opens on its first mailbox
    /// (All Inboxes is a click away in Favorites; the accounts can be put in any order).
    pub(super) fn default_view(&self) -> View {
        match self.accounts.first() {
            // Feeds alone: the first of them.
            Some(a) if a.is_feeds() => match self.pane_folders(a).into_iter().find(|f| f.selectable) {
                Some(f) => View::Folder { account: a.config.id.clone(), folder: f.path.clone() },
                None => View::Empty,
            },
            Some(a) => {
                let folder = a.folder(FolderRole::Inbox).map(|f| f.path.clone()).unwrap_or_else(|| "INBOX".to_string());
                View::Folder { account: a.config.id.clone(), folder }
            }
            None => View::Empty,
        }
    }

    /// The account the view belongs to (or the first one, for unified views and the news feeds,
    /// whose account is nobody's: what's new is never made in it).
    pub fn current_account(&self) -> Option<&AccountState> {
        self.shown_account().filter(|a| !a.is_feeds()).or_else(|| self.mail_accounts().next())
    }

    /// The account whose folder is on screen, the news feeds' too.
    pub(crate) fn shown_account(&self) -> Option<&AccountState> {
        match &self.view {
            View::Folder { account, .. } => self.account(account),
            _ => None,
        }
    }

    /// The role of the folder on screen.
    pub fn view_role(&self) -> Option<FolderRole> {
        match &self.view {
            View::Folder { account, folder } => self.folder(account, folder).map(|f| f.role),
            View::Unified { role } => Some(*role),
            View::Empty | View::Outbox => None,
        }
    }

    /// The view's title for the list header.
    pub fn view_title(&self) -> String {
        if let Some((q, _)) = &self.search {
            return format!("Results for “{q}”");
        }
        match &self.view {
            View::Folder { account, folder } => {
                self.folder(account, folder).map(Folder::display_name).unwrap_or_else(|| mailcraft_model::utf7::decode(folder))
            }
            View::Unified { role } => match role {
                FolderRole::Inbox => "All Inboxes".to_string(),
                r => format!("All {}", r.label().unwrap_or("folders")),
            },
            View::Outbox => "Outbox".to_string(),
            View::Empty => "MailCraft".to_string(),
        }
    }

    /// The cached state of a folder, loaded from disk on first use; empty while it can't be read.
    pub fn folder_state(&mut self, account: &str, folder: &str) -> &FolderState {
        if let Err(e) = self.load_cached(account, folder)
            && !read_soon(&e)
        {
            log::warn!("a folder's list couldn't be read: {e}");
        }
        static EMPTY: std::sync::OnceLock<FolderState> = std::sync::OnceLock::new();
        self.cache.get(&(account.to_string(), folder.to_string())).unwrap_or_else(|| EMPTY.get_or_init(FolderState::default))
    }

    /// Have these folders' lists ready for a command acting on what they hold (moving all of it,
    /// rules over it): one whose read marks are still being written is waited for, as asked for
    /// and rare, not taken for empty ([`Session::folder_state`]), which moved nothing and said
    /// so; one that can't be read now (its data file being compacted) fails the command.
    pub(super) fn folders_ready(&mut self, folders: &[(String, String)]) -> Result<(), CmdError> {
        for (a, f) in folders {
            if !self.cache.contains_key(&(a.clone(), f.clone()))
                && let Some(store) = &self.store
                && store.marks_waiting_for(a, Some(f))
            {
                store.flush_marks_of(a, Some(f));
            }
            if let Err(e) = self.load_cached(a, f) {
                if read_soon(&e) {
                    return Err(CmdError::Disabled(e.to_string()));
                }
                log::warn!("a folder's list couldn't be read: {e}");
            }
        }
        Ok(())
    }

    /// Have a folder's list in the cache. One that can't be read is left out, not kept as empty:
    /// a flag changed in it then saved the empty list over the folder's mail.
    pub(super) fn load_cached(&mut self, account: &str, folder: &str) -> Result<(), mailcraft_store::StoreError> {
        let k = (account.to_string(), folder.to_string());
        if !self.cache.contains_key(&k) {
            // Not read while a compaction has its data file to itself: read once it's given back.
            if self.compaction.exclusive(account) {
                let busy = std::io::Error::new(std::io::ErrorKind::WouldBlock, "this data file is being compacted; it's ready in a moment");
                return Err(mailcraft_store::StoreError::Io { path: account.to_string(), source: busy });
            }
            // Nor while read marks of it wait to be written (marked, then let go of from the
            // cache): the read would wait for their commit in the window's frame, seconds now and
            // then on a big data file. Read once they're written (`marks_kept`).
            if self.store.as_ref().is_some_and(|s| s.marks_waiting_for(account, Some(folder))) {
                self.marks_deferred.entry(k).or_insert(false);
                let busy = std::io::Error::new(std::io::ErrorKind::WouldBlock, "its read marks are being saved; it's ready in a moment");
                return Err(mailcraft_store::StoreError::Io { path: account.to_string(), source: busy });
            }
            let st = match &self.store {
                Some(s) => s.load_folder(account, folder)?,
                None => FolderState::default(),
            };
            self.keep_cached(k, st);
        } else if self.cache_order.last() != Some(&k) {
            self.cache_order.retain(|o| *o != k);
            self.cache_order.push(k);
        }
        Ok(())
    }

    /// Keep a folder's list, read, in the cache (the most recently used).
    pub(super) fn keep_cached(&mut self, k: (String, String), st: FolderState) {
        self.cache.insert(k.clone(), st);
        self.cache_order.retain(|o| *o != k);
        self.cache_order.push(k.clone());
        self.trim_cache(&k);
    }

    /// Keep the cached lists under `cache_limit` summaries: the least recently used folders
    /// go first (read again when wanted), never the ones on screen, those of messages in windows
    /// of their own, those a search reads, nor `keep`. Looking through a big mailbox (the address book, a search of everything) no
    /// longer leaves all of it in memory.
    pub(super) fn trim_cache(&mut self, keep: &(String, String)) {
        let mut total: usize = self.cache.values().map(|st| st.messages.len()).sum();
        if total <= self.cache_limit {
            return;
        }
        let mut shown = self.view_folders();
        shown.extend(self.windows.iter().map(|w| (w.key.account.clone(), w.key.folder.clone())));
        let mut i = 0;
        while total > self.cache_limit && i < self.cache_order.len() {
            let k = self.cache_order.get(i).cloned().unwrap_or_default();
            if k == *keep || shown.contains(&k) || self.search_state.pinned.contains(&k) || self.is_drafts(&k) {
                i += 1;
                continue;
            }
            if let Some(st) = self.cache.remove(&k) {
                total = total.saturating_sub(st.messages.len());
            }
            self.cache_order.remove(i);
        }
    }

    /// Change how many summaries the cache keeps, letting go of what's past it now.
    #[cfg(test)]
    pub(crate) fn set_cache_limit(&mut self, n: usize) {
        self.cache_limit = n;
        self.trim_cache(&(String::new(), String::new()));
    }

    /// A folder changed on disk ([`Event::FolderChanged`]): its list read again, and the list on
    /// screen built again when it shows it. One whose read marks are still being written keeps its
    /// list in memory (the list on screen, the message read and the selection with it) until
    /// they're written: read now, it would wait for their commit, and taken for empty meanwhile,
    /// the reading pane closed (`marks_kept` reads it then).
    pub(super) fn folder_changed(&mut self, account: &str, folder: &str) {
        if self.store.as_ref().is_some_and(|s| s.marks_waiting_for(account, Some(folder))) {
            self.marks_deferred.insert((account.to_string(), folder.to_string()), true);
            return;
        }
        if self.showing_more.as_ref().is_some_and(|(a, f)| a == account && f == folder) {
            self.showing_more = None;
        }
        self.reload_folder(account, folder);
        self.note_new_mail(account, folder);
        self.invitations_downloaded(account, folder);
        self.keep_arrived(account);
        self.follow_up_folder_changed(account, folder);
        self.want_index(account, Some(folder));
        let visible = self.search.is_some() || self.view_folders().iter().any(|(a, f)| a == account && f == folder);
        if visible {
            self.refresh_list();
        }
        if self.reading.as_ref().is_some_and(|r| r.key.account == account && r.key.folder == folder) {
            self.rethread_reading();
        }
    }

    pub(super) fn reload_folder(&mut self, account: &str, folder: &str) {
        let k = (account.to_string(), folder.to_string());
        self.cache.remove(&k);
        self.search_folder_changed(account, folder);
        self.drop_contacts();
    }

    /// Remember what an Inbox holds; unread mail above the last high-water mark is new. The first
    /// look at a folder only sets the mark, so a first sync doesn't announce the backlog. Mail
    /// new in Sent is mail the user sent: the rules for it run (issue #202).
    pub(super) fn note_new_mail(&mut self, account: &str, folder: &str) {
        let role = self.folder(account, folder).map(|f| f.role);
        if !matches!(role, Some(FolderRole::Inbox | FolderRole::Junk | FolderRole::Sent)) {
            return;
        }
        let st = self.folder_state(account, folder);
        let (validity, max) = (st.validity, st.messages.iter().map(|m| m.key.uid).max().unwrap_or(0));
        let k = (account.to_string(), folder.to_string());
        // Its list couldn't be read (its data file being compacted): what's new is worked out
        // when it can, not from an empty list (which would take all of it for new after).
        if !self.cache.contains_key(&k) {
            return;
        }
        // What came in and was read elsewhere, moved or deleted since isn't counted any more.
        if self.came_in.iter().any(|k| k.account == account && k.folder == folder) {
            let unread: std::collections::HashSet<u32> =
                self.folder_state(account, folder).messages.iter().filter(|m| !m.flags.seen).map(|m| m.key.uid).collect();
            self.came_in.retain(|k| k.account != account || k.folder != folder || (k.validity == validity && unread.contains(&k.uid)));
        }
        // A data file's mail coming in (or its import waiting to go on) isn't new: no rules,
        // nothing announced; what it brought is the backlog from then on.
        if self.importing.held(account) {
            self.seen_uid.insert(k, (validity, max));
            return;
        }
        // A folder the server numbered again (another UIDVALIDITY: the cache dropped and synced
        // again) is looked at as for the first time: its numbers say nothing of what's new. One
        // marked before anything was kept (0: an Inbox empty at the first sync) has had none.
        let arrived: Vec<Summary> = match self.seen_uid.get(&k) {
            Some(&(was, seen)) if was == validity || was == 0 => {
                self.folder_state(account, folder).messages.iter().filter(|m| m.key.uid > seen).map(|m| Summary::clone(m)).collect()
            }
            _ => Vec::new(),
        };
        self.seen_uid.insert(k, (validity, max));
        // What the user put here didn't arrive: no rules, nothing announced.
        let arrived: Vec<Summary> = arrived.into_iter().filter(|m| !self.moved_in.put_here(account, folder, m)).collect();
        // Sent: only its rules, nothing announced.
        if role == Some(FolderRole::Sent) {
            return self.sent_arrived(account, folder, arrived);
        }
        // Junk from safe senders goes back to the Inbox (and is seen arriving there).
        if role == Some(FolderRole::Junk) {
            self.rescue_arrived(&arrived);
            return;
        }
        // Blocked senders' mail goes to Junk, replies in ignored conversations to Deleted Items,
        // then rules; what they file away or mark read isn't announced.
        let mut quiet = self.block_arrived(&arrived);
        let rest: Vec<Summary> = arrived.iter().filter(|m| !quiet.contains(&m.key)).cloned().collect();
        // Invitations into the calendar as tentative (not from blocked senders), before rules
        // move the mail (issue #20).
        self.invitations_arrived(&rest);
        quiet.extend(self.ignore_arrived(&rest));
        let rest: Vec<Summary> = arrived.iter().filter(|m| !quiet.contains(&m.key)).cloned().collect();
        // What a rule files away is asked for first: moved, its text is no longer here to come.
        if !self.rules.is_empty() {
            self.ask_arrived(account);
        }
        quiet.extend(self.run_rules(&rest));
        // Mail older than a day (a resync after a long time away) isn't "new" any more.
        let cutoff = self.clock.now.saturating_sub(86_400);
        // With the Focused Inbox on, Other's mail comes in quietly unless asked for (issue #199):
        // the newsletters it holds are what Focused is for.
        let announced = |m: &Summary| !self.prefs.focused_inbox || self.prefs.notify_other || self.is_focused(m);
        let fresh: Vec<Summary> =
            arrived.into_iter().filter(|m| !m.flags.seen && m.when() >= cutoff && !quiet.contains(&m.key) && announced(m)).collect();
        if self.prefs.notify {
            self.came_in.extend(fresh.iter().map(|m| m.key.clone()));
            let excess = self.came_in.len().saturating_sub(1000);
            self.came_in.drain(..excess);
            self.new_mail.extend(fresh.into_iter().rev());
            // A burst (a first sync, a long time offline) is summed up by the UI; keep it bounded.
            let excess = self.new_mail.len().saturating_sub(50);
            self.new_mail.drain(..excess);
        }
    }

    /// The high-water mark of `account`'s folder with `role` (Inbox or Junk), from what's kept,
    /// when it has none yet. Junk's as soon as the folder is known: what the server files there
    /// after is seen arriving (a safe sender's goes back to the Inbox), even when the folder was
    /// empty at the first sync and so never changed until then. The Inbox's once the account's
    /// mail has been synced in full: an Inbox empty at the first sync never changed, so it had
    /// none, and its first message was taken for the backlog (not announced, no rules, no
    /// invitation taken in).
    pub(super) fn mark_role(&mut self, account: &str, role: FolderRole) {
        let Some(path) = self.account(account).and_then(|a| a.folder(role)).map(|f| f.path.clone()) else { return };
        if !self.seen_uid.contains_key(&(account.to_string(), path.clone())) {
            self.note_new_mail(account, &path);
        }
    }

    /// New mail to announce since the last call.
    pub fn take_new_mail(&mut self) -> Vec<Summary> {
        std::mem::take(&mut self.new_mail)
    }

    /// How much new mail was announced since a window was last used ([`Session::window_used`]),
    /// still unread: the count on the taskbar button (issue #542). None with announcing new mail
    /// off, or for what isn't announced (Other's mail, when that comes in quietly).
    pub fn came_in(&self) -> u32 {
        u32::try_from(self.came_in.len()).unwrap_or(u32::MAX)
    }

    /// A window of MailCraft's is being used: what came in till now is seen.
    pub fn window_used(&mut self) {
        self.came_in.clear();
    }

    /// Unread mail in every Inbox (for the window title and badges).
    pub fn inbox_unread(&self) -> u32 {
        self.accounts.iter().filter_map(|a| a.folder(FolderRole::Inbox)).map(|f| f.unread).sum()
    }

    /// People to suggest for a recipient box, best first: those mail was exchanged with and
    /// contacts, then the organisation directory's (issue #9), asked once the search is three
    /// letters long.
    pub fn suggest_contacts(&mut self, query: &str, limit: usize) -> Vec<Contact> {
        let out = self.suggest_contacts_here(query, limit, false);
        if out.len() >= limit {
            return out;
        }
        self.look_up_directory(query, false);
        self.with_directory(out, query, limit)
    }

    /// [`Session::suggest_contacts`] with nothing asked of a directory's server (AI agents'
    /// reads ask nothing of one); with `directory`, what the directories answered before too.
    pub(crate) fn suggest_contacts_here(&mut self, query: &str, limit: usize, directory: bool) -> Vec<Contact> {
        self.ensure_contacts();
        let out = self.contacts.as_ref().map(|b| b.suggest(query, limit, self.clock.now)).unwrap_or_default();
        if directory && out.len() < limit { self.with_directory(out, query, limit) } else { out }
    }

    /// `out` with the directories' people for `query` after them, up to `limit`.
    fn with_directory(&self, mut out: Vec<Contact>, query: &str, limit: usize) -> Vec<Contact> {
        for a in self.directory_people(query) {
            if let Some(c) = out.iter_mut().find(|c| c.address.email.eq_ignore_ascii_case(&a.email)) {
                fill_name(&mut c.address, &a);
            } else if out.len() < limit {
                out.push(Contact { address: a, sent: 0, received: 0, last: 0 });
            }
        }
        out
    }

    /// A value that changes whenever what [`Session::suggest_contacts`] answers can: the people
    /// seen in mail and saved (`None` while they're to be counted again), the directories'
    /// answers, and the time by the second (how lately each was written to ranks them; a
    /// directory's answer gone stale is asked again). What's suggested for the same text with
    /// the same value is the same, so a window can keep it rather than ask on every frame.
    pub fn suggestions_rev(&self) -> (Option<u64>, u64, i64) {
        (self.contacts.as_ref().map(|_| self.contacts_built), self.directory.rev, self.clock.now)
    }

    /// Whether anything was written in the message being written (more than its signature):
    /// closing it then asks whether to keep it.
    pub fn compose_written(&self) -> bool {
        self.compose.as_ref().is_some_and(|c| self.written(c))
    }

    /// Whether anything was written in `c` (beyond its signature, or what MailCraft put in it).
    pub fn written(&self, c: &Compose) -> bool {
        // A reply, forward or draft as it was made: nothing written in it (#52).
        if c.unchanged() {
            return false;
        }
        // Only a signature: the one put in, or (a message from before) the account's.
        let put = c.signature.trim();
        let signature = self.signature_for(&c.account, &c.from, c.mode.is_some()).map(|s| signature_parts(&s).0).unwrap_or_default();
        let body = c.body.trim();
        !(c.to.trim().is_empty()
            && c.cc.trim().is_empty()
            && c.bcc.trim().is_empty()
            && c.subject.trim().is_empty()
            && c.attachments.is_empty()
            && (body.is_empty() || (!put.is_empty() && body == put) || body.trim_start_matches("--").trim() == signature.trim()))
    }

    /// The address book, as Outlook's Select Names dialog lists it: `people` for the people
    /// saved in Contacts, `directory` for the organisation's directory (Exchange's Global
    /// Address List, asked of the server: issue #9), `directory:<id>` for an LDAP one (issue
    /// #536), anything else for everyone known (Contacts,
    /// everyone mail was exchanged with, and the directory's matches). Filtered by `query`
    /// (name or address), sorted by name.
    pub fn address_book(&mut self, source: &str, query: &str) -> Vec<EmailAddress> {
        const MAX: usize = 2000;
        let directories = self.directories_of(source);
        if let Some(asked) = directories.filter(|_| source.starts_with("directory")) {
            self.look_up_in(asked.clone(), query);
            return self.people_in(&asked, query);
        }
        let book = source.strip_prefix("book:").and_then(|b| b.split_once(':'));
        if source == "people" || book.is_some() {
            let search = mailcraft_model::vcard::CardSearch::new(query);
            let mut v: Vec<EmailAddress> = self
                .people(query)
                .into_iter()
                .filter(|p| book.is_none_or(|(a, b)| p.account == a && p.book == b) && p.card.matches_search(&search))
                .flat_map(|p| p.card.emails.iter().map(|e| EmailAddress::new(p.card.display(), e.value.clone())).collect::<Vec<_>>())
                .collect();
            v.truncate(MAX);
            return v;
        }
        self.ensure_contacts();
        let mut list: Vec<EmailAddress> =
            self.contacts.as_ref().map(|b| b.list(query, MAX).into_iter().map(|c| c.address).collect()).unwrap_or_default();
        self.look_up_directory(query, false);
        let mut more = Vec::new();
        for a in self.directory_people(query) {
            match list.iter_mut().find(|l| l.email.eq_ignore_ascii_case(&a.email)) {
                Some(l) => fill_name(l, &a),
                None => more.push(a),
            }
        }
        if !more.is_empty() {
            list.extend(more);
            list.sort_by_cached_key(|a| (if a.name.is_empty() { a.email.to_lowercase() } else { a.name.to_lowercase() }, a.email.to_lowercase()));
            list.truncate(MAX);
        }
        list
    }

    /// The address books Select Names can show besides everyone (`all`) and every contact
    /// (`people`): each account's, as (source, name, the account's address).
    pub fn address_books(&self) -> Vec<(String, String, String)> {
        self.listed_books().map(|(a, b)| (format!("book:{}:{}", a.config.id, b.id), b.name.clone(), a.config.email.clone())).collect()
    }

    /// Build the address book from the cache if it isn't built.
    pub(super) fn ensure_contacts(&mut self) {
        if self.contacts.is_none() {
            let mine: Vec<String> =
                self.accounts.iter().flat_map(|a| a.config.addresses().chain([a.config.username.as_str()])).map(str::to_string).collect();
            // Not what's never been sent: Drafts (found in review, GHSA-j6hp-9m89-5m2c: a draft's
            // lookalike recipient became someone the user writes to); a draft elsewhere is left
            // out by its flag ([`ContactBook::add`]). The Outbox, kept apart, isn't among these.
            let unsent = |f: &mailcraft_model::Folder| f.role == FolderRole::Drafts;
            let folders: Vec<(String, String)> = self
                .mail_accounts()
                .flat_map(|a| a.folders.iter().filter(|f| f.selectable && !unsent(f)).map(|f| (a.config.id.clone(), f.path.clone())))
                .collect();
            let mut book = ContactBook::new();
            for (a, f) in folders {
                for m in &self.folder_state(&a, &f).messages {
                    book.add(m, &mine);
                }
            }
            // The guests of the meetings in the user's own calendars (issue #253), each meeting
            // once, when it is (or now, for one to come); the first hundred of a meeting (one
            // placed from a stranger's invitation can name hundreds).
            let now = self.clock.now;
            for p in self.pim.values() {
                let theirs = p.theirs();
                let mut seen = std::collections::HashSet::new();
                for e in p.events.iter().filter(|e| !theirs.contains(&e.calendar) && !e.event.attendees.is_empty() && e.event.status != "CANCELLED") {
                    if seen.insert(e.event.uid.as_str()) {
                        let organizer = e.event.organizer.as_ref().map(|o| EmailAddress::new(o.name.clone(), o.email.clone()));
                        let guests: Vec<EmailAddress> =
                            e.event.attendees.iter().take(100).map(|a| EmailAddress::new(a.name.clone(), a.email.clone())).collect();
                        book.add_meeting(organizer.as_ref(), &guests, e.event.start.min(now), &mine);
                    }
                }
            }
            // People saved in an address book come first.
            for p in self.pim.values() {
                for c in &p.cards {
                    for e in &c.card.emails {
                        book.add_saved(&EmailAddress::new(c.card.display(), e.value.clone()), self.clock.now);
                    }
                }
            }
            self.contacts = Some(book);
            self.contacts_at = self.clock.now;
            self.contacts_kept = None;
            self.contacts_built = self.contacts_built.wrapping_add(1);
        }
    }

    /// Mail or saved contacts changed: the address book is counted again when it's next wanted,
    /// and kept meanwhile for the Focused split.
    pub(super) fn drop_contacts(&mut self) {
        if let Some(book) = self.contacts.take() {
            self.contacts_kept = Some((book, self.contacts_at));
        }
    }

    /// Have the address book the Focused split sorts by ([`Session::focus_book`]): the one
    /// counted last while it's under ten minutes old (as the sender check's), else counted
    /// again. Counting reads every folder of every account, and the Inbox on screen asked for it
    /// on each of its syncs.
    pub(super) fn ensure_focus_book(&mut self) {
        let kept = self.contacts_kept.as_ref().is_some_and(|(_, at)| self.clock.now.saturating_sub(*at) < FRESH_SECS);
        if self.contacts.is_none() && !kept {
            self.ensure_contacts();
        }
    }

    /// The address book as counted now, else the one counted last.
    pub(super) fn focus_book(&self) -> Option<&ContactBook> {
        self.contacts.as_ref().or(self.contacts_kept.as_ref().map(|(book, _)| book))
    }

    /// The folders the view draws from.
    pub(super) fn view_folders(&self) -> Vec<(String, String)> {
        match &self.view {
            View::Folder { account, folder } => vec![(account.clone(), folder.clone())],
            View::Unified { role } => self.accounts.iter().filter_map(|a| a.folder(*role).map(|f| (a.config.id.clone(), f.path.clone()))).collect(),
            View::Empty | View::Outbox => Vec::new(),
        }
    }

    /// Rebuild the list from the view, search and filter, keeping the selection where possible.
    /// A search's list is what it found so far (a waiting search is settled first).
    pub fn refresh_list(&mut self) {
        // What the list shows about senders (issue #29) is ready as it's drawn.
        self.keep_senders();
        if self.search.is_some() && self.settle_search() {
            return;
        }
        let list: Vec<SharedSummary> = if self.search.is_some() {
            match self.search_state.run.take() {
                Some(mut run) => {
                    let found = self.search_list(&run);
                    // All of it shown now: nothing left to stream in.
                    run.fresh.clear();
                    run.gone.clear();
                    // What its end had gathered is older than this.
                    run.gather_again();
                    run.owns_list = true;
                    self.search_state.run = Some(run);
                    found
                }
                None => Vec::new(),
            }
        } else if self.show_kept_list() {
            // The list from before the search, nothing it shows changed since.
            return;
        } else if self.view == View::Outbox {
            self.outbox_summaries().into_iter().map(SharedSummary::new).collect()
        } else {
            let mut v = Vec::new();
            for (a, f) in self.view_folders() {
                v.extend(self.folder_state(&a, &f).messages.iter().filter(|m| !m.flags.deleted).cloned());
            }
            v
        };
        let mut list = self.filtered(list);
        arrange_list(&mut list, self.prefs.arrange, self.prefs.reverse_sort, &self.prefs.categories);
        self.take_list(list);
    }

    /// What of `list` the filter (and the Focused/Other split) shows.
    pub(super) fn filtered(&mut self, mut list: Vec<SharedSummary>) -> Vec<SharedSummary> {
        let filter = self.filter;
        // The message being read stays where it was though it no longer passes (marked read
        // under Unread, say), as Outlook's: it goes once another is chosen (`show_message`).
        // So does one put aside while a command acts on another; that one doesn't stay for it
        // (marked read in its own window, it stayed under Unread).
        let reading: Vec<MessageKey> = self.read_in_pane().filter(|k| self.index_of(k).is_some()).cloned().collect();
        list.retain(|m| self.filter_keeps(filter, m) || reading.contains(&m.key));
        if self.focus_split() {
            self.ensure_focus_book();
            let other = self.focus_other;
            list.retain(|m| self.is_focused(m) != other);
        }
        list
    }

    /// Show `list`, as filtered and arranged: its conversations, its index and its rows built
    /// with it, and the selection kept where it's still in it.
    pub(crate) fn take_list(&mut self, list: Vec<SharedSummary>) {
        self.take_list_with(list, Vec::new(), true);
    }

    /// [`Session::take_list`]; `threads`: its conversations worked out now when the list shows
    /// them (a search still streaming leaves them for its end); `hashes`: each of its keys'
    /// hashes in its order when they're known (empty: hashed here).
    pub(super) fn take_list_with(&mut self, list: Vec<SharedSummary>, hashes: Vec<u64>, threads_now: bool) {
        // Conversations are worked out once here when the list shows them (arranged by date);
        // arranged otherwise, the reading pane still shows the open message's, worked out once
        // with the first message opened (`thread_at`) rather than with every rebuild.
        let conversations = self.prefs.conversations;
        let shown = threads_now && conversations && self.prefs.arrange == Arrange::Date;
        let all = if shown {
            self.nav.threaded();
            threads(&list)
        } else {
            Vec::new()
        };
        self.nav.build_hashed(&list, hashes, &all, conversations, !shown);
        self.threads = all;
        self.list = list;
        self.rebuild_rows();
        self.list_taken();
    }

    /// [`Session::take_list_with`] for a search streaming, its conversations left for its end,
    /// with its rows, message rows and each message's row as they were merged (what
    /// [`Session::build_rows`] would make of it).
    pub(super) fn take_list_rows(&mut self, list: Vec<SharedSummary>, hashes: Vec<u64>, rows: (Vec<Row>, Vec<u32>, Vec<u32>)) {
        self.nav.build_hashed(&list, hashes, &[], self.prefs.conversations, true);
        self.threads = Vec::new();
        self.list = list;
        self.take_rows(rows);
        self.list_taken();
    }

    /// The list (and its nav) changed: the selection, focus and message read kept where they're
    /// still in it.
    pub(super) fn list_taken(&mut self) {
        // The message open replaced by its copy with a subject changed here, listed before the
        // server's word that it was: followed there (as by that word), not closed.
        if let Some((from, to)) = self.copy_listed() {
            return self.replaced(from, to);
        }
        // What's chosen stays where it's still in the list (looked up: a set of every key in a
        // list of tens of thousands cost more than its index).
        let mut selection = std::mem::take(&mut self.selection);
        selection.retain(|k| self.listed(k));
        self.selection = selection;
        if self.focus.as_ref().is_some_and(|k| !self.listed(k)) {
            self.focus = None;
        }
        if self.anchor.as_ref().is_some_and(|k| !self.listed(k)) {
            self.anchor = None;
        }
        if self.reading.as_ref().is_some_and(|r| !self.listed(&r.key)) && self.search.is_none() {
            self.reading = None;
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Whether a message passes a filter.
    pub(super) fn filter_keeps(&self, filter: ListFilter, m: &Summary) -> bool {
        match filter {
            ListFilter::All => true,
            ListFilter::Unread => !m.flags.seen,
            ListFilter::Flagged => m.flags.flagged,
            ListFilter::Attachments => m.has_attachments,
            ListFilter::Categorized => self.is_categorized(m),
            ListFilter::Important => m.importance > 0,
            // To any of the account's addresses (issue #81).
            ListFilter::ToMe => self.account(&m.key.account).is_some_and(|a| m.to.iter().chain(&m.cc).any(|r| a.config.has_address(&r.email))),
        }
    }

    /// The open message's conversation again (conversations turned on or off).
    pub(crate) fn rethread_reading(&mut self) {
        let Some(key) = self.reading.as_ref().map(|r| r.key.clone()) else { return };
        let thread = self.thread_of(&key);
        let aside = self.sent_aside(&key, &thread);
        if let Some(r) = self.reading.as_mut() {
            r.thread = thread;
            r.aside = aside;
        }
    }
}

/// A known address with no real name (none, the address itself, or its user part, as some
/// directories and senders give: issue #9) takes the directory's full name for it.
fn fill_name(known: &mut EmailAddress, directory: &EmailAddress) {
    let name = known.name.trim();
    let user = known.email.split('@').next().unwrap_or("");
    let bare = name.is_empty() || name.eq_ignore_ascii_case(&known.email) || name.eq_ignore_ascii_case(user);
    if bare && !directory.name.trim().is_empty() {
        known.name = directory.name.clone();
    }
}

/// Whether `e` is a folder's list not read for now, to be read in a moment (its data file had to
/// itself by a compaction, its read marks being written): nothing to tell.
pub(super) fn read_soon(e: &mailcraft_store::StoreError) -> bool {
    matches!(e, mailcraft_store::StoreError::Io { source, .. } if source.kind() == std::io::ErrorKind::WouldBlock)
}
