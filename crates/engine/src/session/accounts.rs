//! The session: adding, changing and removing accounts.

use super::*;

mod archiving;
mod auto_archive;
mod checking;
pub(crate) mod feeds;
mod importing;
mod leaving;
mod mailbox_settings;
mod moving;
mod naming;
mod trusting;
pub(in crate::session) use archiving::ArchiveReport;
pub(crate) use archiving::Archiving;
pub(crate) use auto_archive::RuleChange;
pub use auto_archive::{AgeUnit, ArchiveRule, AutoArchive, AutoArchiving, FolderArchive};
pub use checking::AccountCheck;
pub use feeds::{FeedDownload, SNOOZED_ITEMS, is_feeds_id};
#[cfg(test)]
pub(crate) use importing::REMOVE_BACKSTOP;
pub(crate) use importing::data_file_path;
pub use importing::{Changes, ImportState, Imports};
pub use mailbox_settings::{Compacting, Compaction, IDLE_AFTER_S, ReplyTime};
pub use trusting::{ProviderServers, TrustedCertificate};

/// A local account with more messages than this keeps the counts it saved when it opens, rather
/// than reading every folder to count them.
const RECOUNT_MAX: u64 = 50_000;

/// What a removed account leaves on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leaves {
    /// Its data file, closed where it is (an account the user removes).
    DataFile,
    /// Nothing: the file goes too (one that never held anyone's mail).
    Nothing,
    /// Nothing but the secret parts of its certificates and OpenPGP keys, in the keychain: it
    /// starts again under the same id.
    Keys,
    /// Its data file and the record of it, while an import still holds the file: the import
    /// removes the file when it ends, or the next start does.
    ForImport,
}

/// What an export left out or wrote otherwise than one message for one, said when it's done.
#[derive(Clone, Copy, Debug)]
pub(super) struct ExportLeft {
    /// Messages not on this computer, left out.
    pub(super) skipped: usize,
    /// Messages the data file already had, not written again.
    pub(super) already: usize,
    /// Occurrences of series whose rule Outlook can't keep, each written on its own.
    pub(super) occurrences: usize,
    /// Calendar items, contacts, notes and tasks changed since the last export, written in
    /// place of their earlier copies.
    pub(super) replaced: usize,
    /// Folders whose mail couldn't be read, so isn't in the file.
    pub(super) folders: usize,
}

/// An account's mail being written to an Outlook data file ([`Session::exporting_now`]).
#[derive(Clone, Debug)]
pub(crate) struct Exporting {
    account: String,
    path: String,
    /// Messages written so far, as the export last said.
    messages: usize,
}

impl Session {
    /// The accounts the cache keeps, with their folders. Remote ones get a `Start` job (password
    /// from the keychain); local ones are counted again, unless big; what's already cached isn't new.
    pub(super) fn load_accounts(&mut self) {
        if let Some(store) = &self.store {
            let accounts = store.load_accounts().unwrap_or_else(|e| {
                log::warn!("accounts: {e}");
                Vec::new()
            });
            for mut config in accounts {
                config.migrate_signature();
                // Online only: held in memory from the start (anything left on disk goes).
                if config.keeps_online()
                    && let Err(e) = store.set_online_only(&config.id, true)
                {
                    log::warn!("{}: couldn't be kept online only: {e}", config.id);
                }
                let mut folders = store.load_folders(&config.id).unwrap_or_default();
                // A folder belongs to the account it's kept with (a data file brought in from
                // another account once kept that one's name).
                for f in &mut folders {
                    if f.account != config.id {
                        f.account.clone_from(&config.id);
                    }
                }
                mailcraft_model::arrange_folders(&mut folders, config.root_folder.as_deref(), config.is_imap());
                self.accounts.push(AccountState {
                    config,
                    folders,
                    status: SyncStatus::Offline,
                    quota: None,
                    vacation: VacationState::Unknown,
                    server_rules: Default::default(),
                    shared_refused: Vec::new(),
                });
            }
        }
        self.load_feeds();
        let mut local = Vec::new();
        for a in &self.accounts {
            // A calendar-only account's mail is local, and its calendars have a server.
            if a.config.has_server() {
                self.jobs.push(Job::Start { account: a.config.clone(), password: None });
            }
            if a.is_local() {
                local.push(a.config.id.clone());
            }
        }
        // Imports interrupted, stopped or being removed when MailCraft last closed.
        self.load_imports();
        let local: Vec<String> = local.into_iter().filter(|id| self.account(id).is_some()).collect();
        // Counted again on opening, unless big: a big data file's counts were kept as it came in
        // and with every change since (counting meant reading its every folder's list).
        for id in local {
            let kept: u64 = self.account(&id).map(|a| a.folders.iter().map(|f| u64::from(f.total)).sum()).unwrap_or(0);
            if kept <= RECOUNT_MAX {
                self.recount_local(&id, None);
            }
        }
        // What was looked at when MailCraft last ran, else what's already cached, isn't new.
        let inboxes: Vec<(String, Option<String>)> =
            self.accounts.iter().map(|a| (a.config.id.clone(), a.folder(FolderRole::Inbox).map(|f| f.path.clone()))).collect();
        for (a, f) in inboxes {
            if !self.resume_arrived(&a, f.as_deref())
                && let Some(f) = f
            {
                self.note_new_mail(&a, &f);
            }
        }
    }

    /// Add an account (the password goes to the keychain through the `Start` job).
    pub fn add_account(&mut self, config: AccountConfig, password: Option<String>) -> Result<String, CmdError> {
        let id = self.new_account_id();
        self.add_account_as(id, config, password)
    }

    /// Whether `config` can be added, in place of account `instead` when it's one starting again.
    fn may_add(&self, config: &AccountConfig, instead: Option<&str>) -> Result<(), CmdError> {
        if !addr::is_valid_email(&config.email) {
            return Err(CmdError::Params(format!("`{}` is not an email address", config.email)));
        }
        // The organisation's rules (issue #245): its domains, encrypted connections.
        self.org_allows_account(&config.email).map_err(CmdError::Params)?;
        if let Some(why) = self.org_refuses_servers(config) {
            return Err(CmdError::Params(why.into()));
        }
        if self.accounts.iter().any(|a| Some(a.config.id.as_str()) != instead && a.config.is_same_account(config)) {
            return Err(CmdError::Params(format!("{} is already added", config.email)));
        }
        Ok(())
    }

    /// [`Session::add_account`] under `id`, which no account has.
    fn add_account_as(&mut self, id: String, mut config: AccountConfig, password: Option<String>) -> Result<String, CmdError> {
        config.email = config.email.trim().to_string();
        config.migrate_signature();
        self.may_add(&config, None)?;
        if config.username.trim().is_empty() {
            config.username = config.email.clone();
        }
        config.id = id;
        config.color = u8::try_from(self.accounts.len() % usize::from(ACCOUNT_COLORS)).unwrap_or(0);
        let local = config.is_local();
        let incoming = config.pop.as_ref().unwrap_or(&config.imap);
        if !local
            && !config.is_api()
            && (incoming.host.trim().is_empty() || incoming.port == 0 || config.smtp.host.trim().is_empty() || config.smtp.port == 0)
        {
            return Err(CmdError::Params("incoming and outgoing server names and ports are required".into()));
        }
        let id = config.id.clone();
        if config.online_only && !config.can_be_online_only() {
            return Err(CmdError::Params("a POP account keeps its mail on this computer: it can't be online only".into()));
        }
        if let Some(store) = &self.store
            && config.keeps_online()
        {
            store.set_online_only(&id, true).map_err(|e| CmdError::Failed(e.to_string()))?;
        }
        self.accounts.push(AccountState {
            config: config.clone(),
            folders: Vec::new(),
            status: SyncStatus::Connecting,
            quota: None,
            vacation: VacationState::Unknown,
            server_rules: Default::default(),
            shared_refused: Vec::new(),
        });
        self.feeds_go_last();
        self.save_accounts();
        self.move_to_sending_account();
        // Its domain may bring its organisation's profile in (several institutions in one).
        self.refresh_organisation();
        if config.oauth.is_some() {
            self.jobs.push(Job::SignIn { account: config });
        } else if config.has_server() {
            self.jobs.push(Job::Start { account: config, password: password.map(Secret) });
        }
        if self.mail_accounts().count() == 1 || self.view == View::Empty {
            self.view = View::Folder { account: id.clone(), folder: "INBOX".into() };
            self.refresh_list();
        }
        Ok(id)
    }

    /// A calendar-only account (issue #61): no mail server, its calendars and contacts on the
    /// CalDAV and CardDAV server at `server` (its own address, the user's home, or one calendar,
    /// as [`Session::set_dav`] takes them), signed in to as `username` with the account's password.
    pub fn add_calendar_account(
        &mut self,
        email: &str,
        name: &str,
        username: &str,
        server: &str,
        password: Option<String>,
    ) -> Result<String, CmdError> {
        let server = dav_address(server)?;
        if server.is_empty() {
            return Err(CmdError::Params("the calendar server's address is required".into()));
        }
        let dav = mailcraft_model::DavSettings { caldav: server.clone(), carddav: server, username: None };
        let config = AccountConfig {
            name: name.to_string(),
            email: email.to_string(),
            username: username.to_string(),
            dav: Some(dav),
            ..AccountConfig::default()
        };
        let id = self.add_account(config, password)?;
        // What it brings is calendars and contacts: those are shown (the contacts, added from
        // People: issue #558).
        if self.module != crate::Module::People {
            self.show_module(crate::Module::Calendar);
        }
        Ok(id)
    }

    /// Add a Google Calendar & Contacts-only account (no Gmail IMAP/SMTP mailbox).
    pub fn add_google_pim_account(&mut self, email: &str, name: &str, client_id: Option<String>) -> Result<String, CmdError> {
        let dav = mailcraft_model::DavSettings {
            caldav: mailcraft_model::GOOGLE_CALENDAR_API.to_string(),
            carddav: mailcraft_model::GOOGLE_PEOPLE_API.to_string(),
            username: None,
        };
        let config = AccountConfig {
            name: name.to_string(),
            email: email.to_string(),
            username: email.to_string(),
            oauth: Some("google".into()),
            oauth_client_id: client_id,
            dav: Some(dav),
            ..AccountConfig::default()
        };
        let id = self.add_account(config, None)?;
        self.module = crate::Module::Calendar;
        Ok(id)
    }

    pub(super) fn new_account_id(&self) -> String {
        let mut n = self.accounts.len() + 1;
        // Nor one a data file's record still names (an account whose removal didn't finish), nor
        // one removed while MailCraft runs (`gone_ids`).
        let taken = |id: &str| self.account(id).is_some() || self.importing.sources.contains_key(id) || self.gone_ids.contains(id);
        while taken(&format!("a{n}")) {
            n += 1;
        }
        format!("a{n}")
    }

    /// The account whose mail is being written to a data file, the file, and how many messages
    /// are in it so far (the Activity panel's; it was a notice every few seconds).
    pub fn exporting_now(&self) -> Option<(&str, &str, usize)> {
        self.exporting.as_ref().map(|e| (e.account.as_str(), e.path.as_str(), e.messages))
    }

    /// Write an account's mail to an Outlook data file at `path`.
    pub fn export_pst(&mut self, account: &str, path: &str) -> CmdResult {
        let path = path.trim();
        if path.is_empty() {
            return Err(CmdError::Params("`path` is required".into()));
        }
        let a = self.account(account).ok_or_else(|| CmdError::Params(format!("no account `{account}`")))?;
        let name = if a.config.name.trim().is_empty() { a.config.email.clone() } else { a.config.name.clone() };
        // When flagged messages are due, and when completed ones were done, which only this
        // computer keeps, go into the file too.
        let follow_up = mailcraft_model::organize::FollowUpDays {
            due: self.prefs.follow_up.clone(),
            done: self.prefs.follow_up_done.clone(),
            reminder: self.prefs.mail_reminders.clone(),
        };
        self.jobs.push(Job::ExportPst { account: account.to_string(), path: path.to_string(), name, follow_up });
        self.exporting = Some(Exporting { account: account.to_string(), path: path.to_string(), messages: 0 });
        Ok(serde_json::json!({ "account": account, "exporting": true }))
    }

    /// How an export is going; `left`, what it left out or wrote otherwise, said when it's done.
    pub(super) fn exported(&mut self, account: &str, messages: usize, left: ExportLeft, done: bool, error: Option<String>) {
        let ExportLeft { skipped, already, occurrences, replaced, folders } = left;
        let name = self.account(account).map(|a| a.config.email.clone()).unwrap_or_default();
        if !done {
            if let Some(e) = self.exporting.as_mut().filter(|e| e.account == account) {
                e.messages = messages;
            }
            return;
        }
        if self.exporting.as_ref().is_some_and(|e| e.account == account) {
            self.exporting = None;
        }
        match (done, error) {
            (false, _) => {}
            (true, Some(e)) => self.notice(format!("{name} could not be exported: {e}"), true),
            (true, None) => {
                let mut more = Vec::new();
                // Mail that should be there and isn't: said as a problem.
                if folders > 0 {
                    let which = if folders == 1 { "1 folder".to_string() } else { format!("{folders} folders") };
                    more.push(format!("the mail of {which} couldn't be read, so it isn't in the file"));
                }
                if skipped > 0 {
                    let were = if skipped == 1 { "was" } else { "were" };
                    more.push(format!("{skipped} not on this computer {were} left out"));
                }
                if already > 0 {
                    more.push(format!("{already} the data file already had"));
                }
                if occurrences == 1 {
                    more.push("1 occurrence of a series whose rule Outlook can't keep went in as a single item".to_string());
                } else if occurrences > 0 {
                    more.push(format!("{occurrences} occurrences of series whose rule Outlook can't keep went in one by one"));
                }
                if replaced == 1 {
                    more.push("1 calendar item, contact, note or task changed since the last export replaced its earlier copy".to_string());
                } else if replaced > 0 {
                    more.push(format!(
                        "{replaced} calendar items, contacts, notes or tasks changed since the last export replaced their earlier copies"
                    ));
                }
                let more = if more.is_empty() { String::new() } else { format!(" ({})", more.join("; ")) };
                self.notice(format!("{name}: {} exported{more}", messages_said(messages)), folders > 0);
            }
        }
    }

    /// Move an account up (`by` < 0) or down the folder pane, as Outlook moves a mailbox.
    pub fn move_account(&mut self, id: &str, by: i64) -> CmdResult {
        if self.account(id).is_none() {
            return Err(CmdError::Params(format!("no account `{id}`")));
        }
        let to = self.move_pane_section(id, by)?;
        Ok(serde_json::json!({ "account": id, "position": to }))
    }

    /// The folder pane's mailboxes in order (issue #1): each account, and each shared mailbox an
    /// account opens as a mailbox of its own (`<account>|<address>`), placed where the user moved
    /// them; new ones after the mailbox they came with.
    pub fn pane_sections(&self) -> Vec<PaneSection> {
        let mut natural = Vec::new();
        for a in &self.accounts {
            natural.push(PaneSection { key: a.config.id.clone(), account: a.config.id.clone(), mailbox: None });
            for top in a.folders.iter().filter(|f| f.depth() == 0) {
                if let Some(address) = &top.mailbox {
                    let key = format!("{}|{}", a.config.id, address.to_ascii_lowercase());
                    if !natural.iter().any(|s: &PaneSection| s.key == key) {
                        natural.push(PaneSection { key, account: a.config.id.clone(), mailbox: Some(top.path.clone()) });
                    }
                }
            }
        }
        let mut out: Vec<PaneSection> = self.prefs.pane_order.iter().filter_map(|k| natural.iter().find(|s| &s.key == k).cloned()).collect();
        for (i, s) in natural.iter().enumerate() {
            if out.iter().any(|o| o.key == s.key) {
                continue;
            }
            let after = natural.get(..i).unwrap_or_default().iter().rev().find_map(|p| out.iter().position(|o| o.key == p.key));
            out.insert(after.map_or(0, |at| at + 1), s.clone());
        }
        out
    }

    /// The mailboxes the folder pane shows: [`Session::pane_sections`] less the accounts that
    /// have no mail (calendars and contacts only, issue #86), which are in Calendar and People.
    pub fn mail_sections(&self) -> Vec<PaneSection> {
        let no_mail = |id: &str| self.account(id).is_some_and(|a| a.config.is_calendar_only());
        self.pane_sections().into_iter().filter(|s| !no_mail(&s.account)).collect()
    }

    /// Move a mailbox in the folder pane `by` places among the ones it shows (an account's own
    /// order follows, as the accounts' order is theirs everywhere else). Returns where it is now.
    pub fn move_pane_section(&mut self, key: &str, by: i64) -> Result<usize, CmdError> {
        let mut order: Vec<String> = self.pane_sections().into_iter().map(|s| s.key).collect();
        // Counted among the mailboxes shown: one that isn't (it has no mail) is no place to
        // move past. (An account with no mail moves among all of them.)
        let mut shown: Vec<String> = self.mail_sections().into_iter().map(|s| s.key).collect();
        if !shown.iter().any(|k| k == key) {
            shown = order.clone();
        }
        let from = shown.iter().position(|k| k == key).ok_or_else(|| CmdError::Params(format!("no mailbox `{key}` in the folder pane")))?;
        let last = shown.len().saturating_sub(1);
        let to = if by < 0 { from.saturating_sub(by.unsigned_abs() as usize) } else { from.saturating_add(by as usize).min(last) };
        if to != from {
            // Past the mailbox that's there now: before it going up, after it going down.
            let past = shown.get(to).cloned().unwrap_or_default();
            order.retain(|k| k != key);
            let at = order.iter().position(|k| *k == past).map_or(order.len(), |at| if to > from { at + 1 } else { at });
            order.insert(at, key.to_string());
            let ids: Vec<String> = order.iter().filter(|k| !k.contains('|')).cloned().collect();
            let mut accounts = std::mem::take(&mut self.accounts);
            accounts.sort_by_key(|a| ids.iter().position(|id| *id == a.config.id).unwrap_or(usize::MAX));
            self.accounts = accounts;
            // The feeds' place is the pane's alone: the first account is the user's mail.
            self.feeds_go_last();
            self.prefs.pane_order = order;
            self.save_accounts();
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(to)
    }

    /// Remove an account as Outlook does: gone from here, its data file kept (closed) where it
    /// is, so it can be opened again from File › Open & Export; nothing changes on the server.
    /// One whose data file is being imported goes once the import has stopped, with what it
    /// brought in (a part of a file that's still there is worth nothing).
    pub fn remove_account(&mut self, id: &str) -> CmdResult {
        if let Some(why) = self.account(id).and_then(|a| self.preset_locked(&a.config)) {
            return Err(CmdError::Disabled(why.into()));
        }
        if let Some(removing) = self.remove_while_importing(id) {
            return removing;
        }
        // The import's part-way folder is being written into its data file: a moment.
        if self.importing.keeping.contains_key(id) {
            return Err(CmdError::Failed("what was imported is being kept; remove the account once that's done".into()));
        }
        // The feeds are the web's, read again when followed again: nothing is left behind.
        let feeds = self.feeds_account() == Some(id);
        self.drop_account(id, if feeds { Leaves::Nothing } else { Leaves::DataFile })
    }

    /// An account gone, leaving what `leaves` says.
    pub(super) fn drop_account(&mut self, id: &str, leaves: Leaves) -> CmdResult {
        let Some(email) = self.account(id).map(|a| a.config.email.clone()) else {
            return Err(CmdError::Params(format!("no account `{id}`")));
        };
        if self.feeds_account() == Some(id) {
            self.forget_feeds();
        }
        self.accounts.retain(|a| a.config.id != id);
        self.gone_ids.insert(id.to_string());
        self.refresh_organisation();
        self.forget_transfers(id);
        self.forget_archiving(id);
        self.cache.retain(|(a, _), _| a != id);
        // Its messages held for their drafts go with it: kept as MailCraft closes, they'd be
        // written into a removed account's folder, and sent up by a later one of the same id.
        self.saving.retain(|c| c.account != id);
        // (Not as it starts again on Microsoft Graph: [`Session::sealing_along`].)
        self.gone_for_good(|c| c.account == id);
        self.drop_unsent_of(id);
        // One added later under the same id waits for no key of this one's.
        self.keys_coming.remove(id);
        self.forget_echoes(id);
        self.search_folders_changed(id);
        self.importing.running.remove(id);
        self.importing.keeping.remove(id);
        self.forget_transfers_of(id);
        if leaves != Leaves::ForImport && self.importing.sources.remove(id).is_some() {
            self.save_imports();
        }
        self.held.remove(id);
        self.remembered.remove(id);
        // What its mailbox's work time agreed with: one added later under the same id is met anew.
        self.prefs.mailbox_work.remove(id);
        self.work_read.remove(id);
        self.work_asked.remove(id);
        self.pim.remove(id);
        self.pim_revision = self.pim_revision.wrapping_add(1);
        // An account added later under the same id has its own calendar and contacts to save.
        self.pim_unread.remove(id);
        let mut kept = None;
        if let Some(store) = &self.store {
            let gone = match leaves {
                Leaves::DataFile => store.remove_account(id).map(|f| kept = f),
                Leaves::Nothing | Leaves::Keys => store.delete_account(id),
                Leaves::ForImport => Ok(()),
            };
            if let Err(e) = gone {
                self.notice(e.to_string(), true);
            }
        }
        if let Some(f) = &kept {
            self.notice(format!("{email} removed. Its data file stays at {}", f.display()), false);
        }
        self.save_accounts();
        let account = id.to_string();
        self.jobs.push(if leaves == Leaves::Keys { Job::StartOver { account } } else { Job::Remove { account } });
        // What's being written from it isn't thrown away with it: it goes From an account that
        // can send (now, or once one is added), as a message written in a data file's folders.
        // Its saved copy and the message it answers went with the account.
        // One closed while it's being sent may come back, and one open is still being sent,
        // until that's answered.
        for c in self.compose.iter_mut().chain(&mut self.composes).chain(&mut self.sent_away).filter(|c| c.account == id) {
            // One unchanged since it was saved is in no Drafts any more: not let go as one
            // nothing was written in.
            if c.draft.is_some() || !c.draft_id.is_empty() {
                c.kept_nowhere();
            }
            (c.draft, c.source) = (None, None);
            (c.on_its_way, c.saves, c.saved_as, c.error) = (None, 0, None, None);
            (c.saved_at, c.autosave, c.unlisted) = (None, AutoSave::default(), false);
            c.draft_id.clear();
        }
        // Nor is one of its messages still being signed sent on from another account, nor
        // anything else kept for it left to one added later under the same id.
        self.forget_kept_of(id);
        // Moved, it's back in a moment: written from another account till then, they kept that
        // one's signature.
        if leaves != Leaves::Keys {
            self.move_to_sending_account();
        }
        let view = self.default_view();
        self.open_view(view);
        Ok(serde_json::json!({ "removed": id, "dataFile": kept.map(|f| f.display().to_string()) }))
    }

    /// An account that signs in to Microsoft with a password (which Microsoft refuses) switched to
    /// Sign in with Microsoft, keeping its mail: the browser opens, and the token replaces the
    /// password in the keychain.
    pub fn use_microsoft_sign_in(&mut self, id: &str) -> CmdResult {
        let a = self.account_mut(id).ok_or_else(|| CmdError::Params(format!("no account `{id}`")))?;
        if !mailcraft_model::microsoft_password_account(&a.config) {
            return Err(CmdError::Params("this account doesn't sign in to Microsoft with a password".into()));
        }
        a.config.oauth = Some("microsoft".into());
        // Outlook.com's own servers, where the address is one of Microsoft's.
        if a.config.imap.host.trim().is_empty() || mailcraft_model::microsoft_consumer(&a.config.email) && a.config.pop.is_none() {
            let guess = AccountConfig::guess(&a.config.email);
            a.config.imap = guess.imap;
            a.config.smtp = guess.smtp;
        }
        a.status = SyncStatus::Connecting;
        let config = a.config.clone();
        self.save_accounts();
        self.jobs.push(Job::SignIn { account: config });
        Ok(serde_json::json!({ "account": id, "signingIn": true }))
    }

    /// Whether account `id` can move to Microsoft Graph ([`Self::use_graph`]): a Microsoft account
    /// connected over IMAP, in a copy that signs in with Microsoft.
    pub fn can_use_graph(&self, id: &str) -> bool {
        let Some(c) = self.account(id).map(|a| &a.config) else { return false };
        let microsoft = c.oauth.as_deref() == Some("microsoft") || mailcraft_model::microsoft_password_account(c);
        microsoft
            && c.graph.is_none()
            && c.jmap.is_none()
            && c.ews.is_none()
            && c.pop.is_none()
            && self.oauth_available.iter().any(|p| p == "microsoft")
    }

    /// A Microsoft account that signs in with Microsoft moved from IMAP and SMTP to Microsoft
    /// Graph (for a mailbox Microsoft won't open over IMAP, or won't send from over SMTP). Graph
    /// names folders its own way, so it starts again as a new account in the same place: its mail
    /// comes down from the server. What's being written, and what only this computer has (mail
    /// SMTP refused waiting in its Outbox, issue #403; drafts not saved to the server yet; its
    /// own events and contacts: [`moving`]), go with it. It keeps its id, so the
    /// secret parts of its certificates and OpenPGP keys stay where they are in the keychain:
    /// deleted with the old account, mail encrypted to them couldn't be read again, and someone
    /// with no backup had lost them. Nothing copies them, so nothing can fail halfway.
    pub fn use_graph(&mut self, id: &str) -> CmdResult {
        let a = self.account(id).ok_or_else(|| CmdError::Params(format!("no account `{id}`")))?;
        let c = a.config.clone();
        let microsoft = c.oauth.as_deref() == Some("microsoft") || mailcraft_model::microsoft_password_account(&c);
        if c.graph.is_some() || c.jmap.is_some() || c.ews.is_some() || c.pop.is_some() || !microsoft {
            return Err(CmdError::Params("only a Microsoft account connected over IMAP can move to Microsoft Graph".into()));
        }
        if !self.oauth_available.iter().any(|p| p == "microsoft") {
            return Err(CmdError::Params("signing in with Microsoft isn't set up in this copy of MailCraft".into()));
        }
        let color = c.color;
        let config = moving::on_graph(c);
        // Asked before anything of it goes: refused after, the account was gone with its keys.
        self.may_add(&config, Some(id))?;
        let along = self.taken_along(id)?;
        let at = self.accounts.iter().position(|x| x.config.id == id).unwrap_or(0);
        // What's being written from it stays its: from the account as it is after, with the
        // address it was written from (left to itself, it went to another account that sends).
        // And as the draft it was saved as, here or on the server: else it would be another.
        let writing = self.all_composes().chain(&self.sent_away).filter(|w| w.account == id);
        let written: Vec<(u64, String, String)> = writing.map(|w| (w.id, w.from.clone(), w.draft_id.clone())).collect();
        let closed: Vec<Compose> = self.saving.extract_if(.., |w| w.account == id).collect();
        // And the messages kept as they are, their encrypted drafts refused.
        let kept = self.unsent_of(id);
        let handed = self.sealing_along(id);
        // Its certificates and keys, and those of the people it knows, go with it too.
        let seals = self.take_seals(id);
        // Starting again from the server: its old file isn't kept beside the new one.
        self.replace_no_old_copies(id);
        self.drop_account(id, Leaves::Keys)?;
        let new = self.add_account_as(id.to_string(), config, None)?;
        self.put_seals(&new, seals);
        self.bring_along(&new, along);
        for w in self.compose.iter_mut().chain(&mut self.composes).chain(&mut self.sent_away) {
            if let Some((_, from, draft_id)) = written.iter().find(|(wid, ..)| *wid == w.id) {
                (w.account, w.from, w.draft_id) = (new.clone(), from.clone(), draft_id.clone());
            }
        }
        self.keep_unsent_of(&new, kept);
        self.sealing.extend(handed);
        for c in closed {
            self.save_closed_again(c);
        }
        if let Some(from) = self.accounts.iter().position(|x| x.config.id == new) {
            let mut moved = self.accounts.remove(from);
            moved.config.color = color;
            self.accounts.insert(at.min(self.accounts.len()), moved);
            self.save_accounts();
        }
        self.open_view(View::Folder { account: new.clone(), folder: "INBOX".into() });
        Ok(serde_json::json!({ "account": new, "graph": true }))
    }

    /// What closing MailCraft would lose (issue #4): online-only accounts' mail still waiting to
    /// be sent, and their changes not yet on the server, held in memory only.
    pub fn lost_on_close(&self) -> (usize, usize) {
        let online: Vec<&str> = self.accounts.iter().filter(|a| a.config.keeps_online()).map(|a| a.config.id.as_str()).collect();
        if online.is_empty() {
            return (0, 0);
        }
        let unsent = self.outbox.iter().filter(|(a, _)| online.contains(&a.as_str())).count();
        let changes = online.iter().map(|a| self.store.as_ref().and_then(|s| s.load_ops(a).ok()).map_or(0, |o| o.len())).sum();
        (unsent, changes)
    }

    /// The notes, tasks, events and contacts online-only accounts hold only in memory, which
    /// closing MailCraft would lose ([`Pim::kept_nowhere_else`]; found in the twenty-second
    /// review: closing asked nothing of them).
    ///
    /// [`Pim::kept_nowhere_else`]: mailcraft_model::pim::Pim::kept_nowhere_else
    pub fn pim_lost_on_close(&self) -> usize {
        let online = self.accounts.iter().filter(|a| a.config.keeps_online());
        online.filter_map(|a| self.pim.get(&a.config.id)).map(mailcraft_model::pim::Pim::kept_nowhere_else).sum()
    }

    /// How many of a folder's messages are kept here, as far as they're loaded (none, for one not
    /// read from disk this run).
    pub fn kept_in(&self, account: &str, folder: &str) -> u32 {
        let kept = self.cache.get(&(account.to_string(), folder.to_string())).map_or(0, |st| st.messages.len());
        u32::try_from(kept).unwrap_or(u32::MAX)
    }

    /// How many more of the folder on view its server has than are kept here (issue #4), with
    /// the folder: shown at the end of its list, to show more.
    pub fn more_on_server(&self) -> Option<(String, String, u32)> {
        let View::Folder { account, folder } = &self.view else { return None };
        if self.search.is_some() {
            return None;
        }
        let a = self.account(account)?;
        if a.is_local() || a.config.pop.is_some() {
            return None;
        }
        let total = a.folders.iter().find(|f| &f.path == folder)?.total;
        // The folder on view is loaded (its list is on screen).
        let kept = self.cache.get(&(account.clone(), folder.clone())).map_or(0, |st| st.messages.len());
        let kept = u32::try_from(kept).unwrap_or(u32::MAX);
        (total > kept).then(|| (account.clone(), folder.clone(), total - kept))
    }

    /// Keep `more` older messages of a folder than it keeps now, fetched from its server.
    pub fn show_more(&mut self, account: &str, folder: &str, more: u32) -> CmdResult {
        let a = self.account(account).ok_or_else(|| CmdError::Params(format!("no account `{account}`")))?;
        if a.is_local() || a.config.pop.is_some() {
            return Err(CmdError::Disabled("this account keeps all its mail here".into()));
        }
        self.jobs.push(Job::MoreMail { account: account.to_string(), folder: folder.to_string(), more });
        self.showing_more = Some((account.to_string(), folder.to_string()));
        Ok(serde_json::json!({ "account": account, "folder": folder, "more": more }))
    }

    /// Ask the servers for the search box's query (issue #4: mail past what's kept here): the
    /// folder on view, or every folder of every account with a server.
    pub fn search_server(&mut self) -> CmdResult {
        let (q, scope) = self.search.clone().ok_or_else(|| CmdError::Disabled("search for something first".into()))?;
        let mut by_account: Vec<(String, Vec<String>)> = Vec::new();
        self.remember_search(&q);
        for (a, f) in self.scope_folders(scope) {
            if self.account(&a).is_none_or(|x| x.is_local() || x.config.pop.is_some()) {
                continue;
            }
            match by_account.iter_mut().find(|(x, _)| *x == a) {
                Some((_, v)) => v.push(f),
                None => by_account.push((a, vec![f])),
            }
        }
        if by_account.is_empty() {
            return Err(CmdError::Disabled("no account here has its mail on a server".into()));
        }
        // The servers search one thing at a time: an archive's search stops for this one.
        self.archive_search_cut();
        self.searches = self.searches.wrapping_add(1).max(1);
        let id = self.searches;
        let sent = self.server_query(&q);
        self.server_search = Some(ServerSearch { id, query: q.clone(), sent: sent.clone(), pending: by_account.len(), ..Default::default() });
        for (account, folders) in by_account {
            self.jobs.push(Job::SearchServer { account, folders, query: sent.clone(), search: id });
        }
        Ok(serde_json::json!({ "query": q, "searching": true }))
    }

    /// The search box's query for a server: `category:Work` asks for the Work category's keyword
    /// (`$label2`), and a name not in the list the keyword Thunderbird makes of it
    /// (`category:"To do list"` → `to=20do=20list`, issue #28); the server knows no names.
    pub fn server_query(&self, q: &str) -> String {
        mailcraft_model::search::Query::with_keywords(q, |v| match self.category(v) {
            Some(c) => Some(c.keyword.clone()),
            None if !mailcraft_model::is_keyword(v) => Some(mailcraft_model::keyword_for(v)),
            None => None,
        })
    }

    /// Ask for MailCraft's releases (File › About › Check for updates).
    pub(crate) fn check_updates(&mut self) {
        self.update = UpdateCheck::Checking;
        self.jobs.push(Job::CheckUpdates);
    }

    /// Keep an account's outgoing server's own password (its `smtp_username`'s), in the keychain.
    pub(crate) fn keep_smtp_password(&mut self, account: &str, password: String) {
        if let Some(a) = self.account(account) {
            self.jobs.push(Job::SmtpPassword { account: a.config.clone(), password: Secret(password) });
        }
    }

    pub fn update_account(&mut self, mut config: AccountConfig, password: Option<String>) -> CmdResult {
        self.feeds_hold_only_theirs(&config.id)?;
        config.migrate_signature();
        if let Some(why) = self.org_refuses_servers(&config) {
            return Err(CmdError::Params(why.into()));
        }
        let id = config.id.clone();
        // An account moved to another address is checked as a new one would be: else an
        // organisation's account could be turned into one of any domain.
        let moved = self.account(&id).is_some_and(|a| !a.config.email.eq_ignore_ascii_case(&config.email));
        if moved && let Some(why) = self.account(&id).and_then(|a| self.preset_locked(&a.config)) {
            return Err(CmdError::Disabled(why.into()));
        }
        if moved {
            self.org_allows_account(&config.email).map_err(CmdError::Params)?;
        }
        let Some(a) = self.account_mut(&id) else { return Err(CmdError::Params(format!("no account `{id}`"))) };
        let reconnect = !a.config.same_connection(&config) || password.is_some();
        if config.online_only && !config.can_be_online_only() {
            return Err(CmdError::Params("a POP account keeps its mail on this computer: it can't be online only".into()));
        }
        // Online only, or kept here again: what's kept moves between memory and the disk first.
        let elsewhere = a.config.online_only != config.online_only;
        if elsewhere && let Some(store) = self.store.clone() {
            store.set_online_only(&id, config.keeps_online()).map_err(|e| CmdError::Failed(e.to_string()))?;
        }
        let Some(a) = self.account_mut(&id) else { return Err(CmdError::Params(format!("no account `{id}`"))) };
        // A calendar-only account signing in as someone else: the other user's calendars and
        // contacts move out of the way (those changed here kept on this computer), as when the
        // server changes.
        let other_user = config.is_calendar_only() && a.config.username != config.username;
        a.config = config.clone();
        // Its root folder changed (issue #353): its folders where they now go, at once.
        mailcraft_model::arrange_folders(&mut a.folders, config.root_folder.as_deref(), config.is_imap());
        let server = config.has_server();
        self.save_accounts();
        if elsewhere {
            self.arrived_elsewhere(&id);
        }
        if other_user {
            self.pim_mut(&id).leave_server();
            self.save_pim(&id);
        }
        if reconnect && server {
            self.jobs.push(Job::Start { account: config, password: password.map(Secret) });
        }
        if moved {
            // Its new domain may have a profile of its own.
            self.refresh_organisation();
        }
        Ok(serde_json::json!({ "updated": id }))
    }

    /// Where an account's calendars and contacts are, given by hand (issue #7): CalDAV and CardDAV
    /// addresses (empty: found from the account's address), and a user name of their own with its
    /// password (an app password), or `None` to sign in as the mail server does. A new user name
    /// needs its password; one already kept keeps it when none is given. They're looked for again
    /// at once.
    pub fn set_dav(&mut self, account: &str, caldav: &str, carddav: &str, username: Option<&str>, password: Option<&str>) -> CmdResult {
        let mut config = self.config_of(account)?;
        if (config.is_local() && !config.is_calendar_only()) || config.graph.is_some() || config.ews.is_some() {
            return Err(CmdError::Params("this account's calendars and contacts come with it: there's no address to give".into()));
        }
        let caldav = dav_address(caldav)?;
        let carddav = dav_address(carddav)?;
        // Without one, a calendar-only account would be left with nothing but mail kept here.
        if config.is_calendar_only() && caldav.is_empty() && carddav.is_empty() {
            return Err(CmdError::Params("a calendar-only account needs its server's address".into()));
        }
        let username = username.map(str::trim).filter(|u| !u.is_empty()).map(|u| u.chars().take(320).collect::<String>());
        let password = password.filter(|p| !p.is_empty());
        // A password kept is the user name's it was kept for: another user name needs its own.
        let before = config.dav.clone().unwrap_or_default();
        if username.is_some() && password.is_none() && before.username != username {
            return Err(CmdError::Params("the calendar server's password is required".into()));
        }
        let dav = mailcraft_model::DavSettings { caldav, carddav, username };
        let changed = config.dav.clone().unwrap_or_default() != dav || password.is_some();
        config.dav = (dav != mailcraft_model::DavSettings::default()).then_some(dav);
        // Refused before its password is queued: else the account, unchanged, would be marked
        // as needing encryption when the job is held back.
        if let Some(why) = self.org_refuses_servers(&config) {
            return Err(CmdError::Params(why.into()));
        }
        let own = config.dav.as_ref().and_then(|d| d.username.as_ref()).is_some();
        if let (Some(pw), true) = (password, own) {
            self.jobs.push(Job::DavPassword { account: config.clone(), password: Secret(pw.to_string()) });
        } else if before.username.is_some() && !own {
            // Back to the mail server's sign-in: the calendar server's own password goes.
            self.jobs.push(Job::DavPassword { account: config.clone(), password: Secret(String::new()) });
        }
        let password_only = self.account(account).is_some_and(|a| a.config.dav == config.dav) && changed;
        self.update_account(config.clone(), None)?;
        if changed {
            let p = self.pim_mut(account);
            if password_only {
                // The same server: looked for again with the new password.
                p.caldav_home = None;
                p.carddav_home = None;
                (p.caldav_found_at, p.carddav_found_at) = (None, None);
                p.dav_checked = None;
            } else {
                // Another server, or another user on it: the old one's items move out of the way
                // (those changed here kept on this computer), and the homes are looked for again.
                p.leave_server();
            }
            self.save_pim(account);
            // A new password alone doesn't reconnect: the next sync of calendars takes it.
            if password_only {
                self.jobs.push(Job::SyncDav { account: account.to_string() });
            }
        }
        Ok(serde_json::json!({ "account": account, "dav": config.dav }))
    }

    pub(super) fn save_accounts(&mut self) {
        let configs: Vec<AccountConfig> = self.accounts.iter().map(|a| a.config.clone()).collect();
        if let Some(store) = &self.store
            && let Err(e) = store.save_accounts(&configs)
        {
            self.notice(format!("account settings could not be saved: {e}"), true);
        }
    }

    #[cfg(test)]
    pub(crate) fn jobs_push_for_test(&mut self, j: Job) {
        self.jobs.push(j);
    }

    /// Tell the network side how much mail to keep (ahead of anything queued, so accounts
    /// start with it).
    pub fn apply_sync_prefs(&mut self) {
        self.jobs.retain(|j| !matches!(j, Job::SetSync { .. }));
        let p = &self.prefs;
        self.jobs.insert(0, Job::SetSync { messages: p.keep_messages, offline: p.keep_offline, offline_mb: p.keep_offline_mb });
    }

    /// Work offline, or connect again: every account's connection closes (changes, sent mail and
    /// drafts wait on this computer) or opens. Ahead of anything queued, so what follows sees it.
    pub fn set_work_offline(&mut self, on: bool) {
        self.prefs.work_offline = on;
        self.jobs.retain(|j| !matches!(j, Job::WorkOffline { .. }));
        self.jobs.insert(0, Job::WorkOffline { on });
        if on {
            for a in self.accounts.iter_mut().filter(|a| a.config.has_server()) {
                a.status = SyncStatus::Offline;
            }
            self.feeds_offline();
        }
    }

    /// Ask every account with a server to sync now; how many were asked.
    /// Send / Receive: every account's mail but those that look only when asked (issue #104),
    /// or one account's (`only`), whatever it's set to.
    pub fn sync_all(&mut self, only: Option<&str>) -> usize {
        // The news feeds with them, or alone. (Refused, there's none an agent sees.)
        let feeds = if only.is_none_or(|id| self.feeds_account() == Some(id)) { self.refresh_feeds(None).unwrap_or(0) } else { 0 };
        let ids: Vec<String> = self
            .accounts
            .iter()
            .filter(|a| a.config.has_server() && only.map_or(!a.config.check_by_hand, |id| a.config.id == id))
            .map(|a| a.config.id.clone())
            .collect();
        for id in &ids {
            self.jobs.push(Job::SyncAll { account: id.clone() });
        }
        self.transfers_asked(&ids);
        ids.len() + usize::from(feeds > 0)
    }
}

/// "1 message", "250 messages".
fn messages_said(n: usize) -> String {
    if n == 1 { "1 message".to_string() } else { format!("{n} messages") }
}

/// A calendar or contacts address as typed: empty, or https (`posteo.de:8443` reads as
/// `https://posteo.de:8443`); plain http only to this computer, so no password crosses the network
/// in the clear.
pub(crate) fn dav_address(given: &str) -> Result<String, CmdError> {
    let g = given.trim();
    if g.is_empty() {
        return Ok(String::new());
    }
    let bad = || CmdError::Params(format!("`{g}` isn't an https:// address"));
    if g.len() > 2048 || g.contains(char::is_whitespace) {
        return Err(bad());
    }
    let lower = g.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        let host = r.split(['/', '?', '#']).next().unwrap_or_default();
        let host = host.rsplit_once(':').filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit())).map_or(host, |(h, _)| h);
        if !matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
            return Err(CmdError::Params(format!("`{g}` isn't https: the password would cross the network unprotected")));
        }
        r
    } else if lower.contains("://") {
        return Err(bad());
    } else {
        return Ok(format!("https://{g}"));
    };
    if rest.split(['/', '?', '#']).next().is_none_or(str::is_empty) {
        return Err(bad());
    }
    Ok(g.to_string())
}
