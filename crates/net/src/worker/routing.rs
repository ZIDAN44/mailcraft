//! How the pool takes a job: done here (on a thread of its own where it may take a while),
//! answered here for an account whose mail isn't connected, or handed to the account's thread.

use super::*;

pub(super) mod feeds;
pub(super) mod threads;
#[cfg(test)]
pub(super) use threads::NO_THREADS;
pub(super) use threads::spawn;

/// What a job for an account's mail is told when no thread of the account can take it.
const OFFLINE: &str = "the account is offline";

impl Pool {
    /// Whether the account's thread is waiting (for a job, or out a wait to connect again): what
    /// it has done so far stays done until something wakes it. For the tests to wait on rather
    /// than time.
    #[cfg(test)]
    pub(crate) fn idle(&self, account: &str) -> bool {
        self.workers.get(account).is_some_and(|h| !h.busy.load(Ordering::Relaxed))
    }

    pub fn submit(&mut self, job: Job) {
        self.forget_unstarted();
        self.release_compacted();
        let Some(job) = self.held_for_compaction(job) else { return };
        if let Job::SearchServer { search, .. } = &job {
            self.search.store(*search, Ordering::Relaxed);
            // After the changes made before it, as the server has them: those reach the account's
            // thread through the pool's thread for changes, and a search sent straight there went
            // first (issue #179: an archive's next round found again the mail just archived,
            // not yet deleted on the server).
            self.edits.flush();
        }
        match job {
            Job::FetchUrl { url } => self.fetch_url(url),
            Job::FetchFeed { account, feed, etag, modified, asked } => self.fetch_feed(feeds::Asked { account, feed, etag, modified, asked }),
            Job::FeedPassword { feed, password, remember } => self.keep_feed_password(&feed, password, remember),
            Job::FetchFeedFile { download, feed, url, path } => self.fetch_feed_file(download, feed, url, path),
            Job::StopFeedFile { download } => self.stop_feed_file(download),
            Job::FetchCalendar { account, calendar, url, etag, modified } => self.fetch_calendar(account, calendar, url, etag, modified),
            Job::StopSearch => self.search.store(0, Ordering::Relaxed),
            Job::Index { account, folders } => self.indexer.ask(&self.store, &self.sink, account, folders),
            Job::StopIndex { account } => self.indexer.stop(&account),
            Job::CheckUpdates => self.check_updates(),
            Job::SignIn { account } => self.sign_in(account),
            Job::AllowDirectory { account } => self.allow_directory(account),
            Job::Discover { email, rules } => self.discover(email, rules),
            Job::CheckAccount { check, account, password, smtp_password } => self.check_account(check, account, password, smtp_password),
            Job::SearchLdap { directory, query, all } => self.search_ldap(directory, query, all),
            Job::CheckLdap { check, directory, password } => self.check_ldap(check, directory, password),
            Job::LdapPassword { directory, password, remember } => self.keep_ldap_password(&directory, password, remember),
            Job::FindProviderServers { account, email, host, names, rules } => self.find_provider_servers(account, email, host, names, rules),
            Job::ImportPst { account, path, resume } => self.import_pst(account, path, resume),
            Job::RereadDataFile { account, path } => self.reread_data_file(account, path),
            Job::InspectDataFile { path } => self.inspect_data_file(path),
            Job::ReadMessageFile { path } => self.read_message_file(path),
            Job::StopImport { account, how } => self.stop_import(&account, how),
            Job::KeepImport { account } => self.keep_import(account),
            Job::DataFileHealth { account } => self.data_file_health(account),
            Job::CompactDataFile { account, mode } => self.compact_data_file(account, mode),
            Job::CancelCompact { account } => self.cancel_compact(&account),
            // The desktop keeps keys in the system's keychain: nothing to keep unlocked.
            Job::KeepUnlocked { .. } => {}
            Job::FindHeldKeys { module, pin, sign_in } => {
                if let Some(pin) = &pin {
                    self.pin_typed(pin);
                }
                self.smime(Job::FindHeldKeys { module, pin, sign_in });
            }
            j @ (Job::ImportIdentity { .. }
            | Job::ForgetIdentity { .. }
            | Job::ForgetOlderIdentity { .. }
            | Job::UseOlderIdentity { .. }
            | Job::Protect { .. }
            | Job::Decrypt { .. }
            | Job::CheckRevocation { .. }
            | Job::UseHeldKey { .. }) => self.smime(j),
            Job::Pgp { account, work } => self.pgp(account, work),
            // Not encrypted: not saved (said as its save), never filed as it is.
            Job::SealDraft { account, raw, folder, replaces, keep } => {
                if let Some(raw) = self.seal(&account, raw.0, keep) {
                    let account = account.id;
                    self.submit(if keep {
                        Job::KeepDraft { account, raw, folder, replaces }
                    } else {
                        Job::SaveDraft { account, raw, folder, replaces }
                    });
                }
            }
            Job::ExportPst { account, path, name, follow_up } => self.export_pst(account, path, name, follow_up),
            Job::ArchivePst { account, path, folders, only, before, follow_up } => {
                self.archive_pst(account, path, crate::pst_export::Pick { folders, only, before }, follow_up)
            }
            Job::SetSync { messages, offline, offline_mb } => self.set_sync(messages, offline, offline_mb),
            Job::WorkOffline { on } => self.work_offline(on),
            Job::Categories { list } => *self.categories.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = list,
            Job::CancelTransfers { account } => self.cancel_transfers(&account),
            Job::Start { account, password } if self.offline => self.start_when_online(account, password),
            // Looking only when asked (issue #104): not signed in until something is (one set so
            // while it ran stops looking now).
            Job::Start { account, password } if account.check_by_hand => {
                self.stop(&account.id);
                self.start_when_online(account, password);
            }
            Job::Start { account, password } => self.start(account, password),
            // An empty one: the calendar server signs in as the mail server again.
            Job::DavPassword { account, password } if password.0.is_empty() => self.creds.delete_secret(&account, DAV_SECRET),
            Job::DavPassword { account, password } => {
                if let Err(e) = self.creds.set_secret(&account, DAV_SECRET, &password.0) {
                    self.sink.not_kept(&account.id, "the calendar server's password", &e);
                }
            }
            Job::SmtpPassword { account, password } => {
                if let Err(e) = self.creds.set_smtp(&account, &password.0) {
                    self.sink.not_kept(&account.id, "the outgoing server's password", &e);
                }
            }
            // On this thread, before the start with the password it's for (issue #260).
            Job::Remember { account, on } => self.creds.remember(&account, on),
            Job::Remove { account } => self.remove_account(&account, false),
            Job::StartOver { account } => self.remove_account(&account, true),
            // Closing with a message written: on disk before the app goes (the worker may be busy
            // or about to stop); filed on the server at the next connection, as offline drafts.
            // Said done either way, so the window knows (found in review: not kept, it closed
            // whatever, and the draft was lost; kept, a copy of it as it was stayed).
            Job::KeepDraft { account, raw, folder, replaces } => {
                let message_id = mailcraft_mime::written_message_id(&raw);
                let error = keep_draft(&self.store, &account, &folder, replaces, raw, true, &self.order).err().map(|e| e.to_string());
                if let Some(e) = &error {
                    log::warn!("{account}: the draft couldn't be kept: {e}");
                }
                self.sink.emit(Event::DraftKept { account, message_id, error });
            }
            // Persisted on the pool's thread for changes, not the account's: it may be minutes
            // into a full sync, and waiting meant the cache could be overwritten by a folder
            // refresh and an exit dropped the job. Nor the caller's, the window's (`edits.rs`).
            // The account's thread is woken after, to upload the queue at its next opportunity.
            // POP accounts keep the old route since their worker does extra local bookkeeping.
            Job::Apply { account, op } if self.records_edits(&account) => {
                let wake = self.workers.get(&account).map(|h| h.tx.clone());
                self.edits.send(&self.store, &self.sink, account, op, wake);
            }
            other => {
                // Asked to send or receive anew: a stop asked before isn't this one's.
                if matches!(other, Job::SyncAll { .. } | Job::FlushOutbox { .. } | Job::Send { .. })
                    && let Some(h) = self.workers.get(other.account())
                {
                    h.cancel.store(false, Ordering::Relaxed);
                }
                self.start_when_asked(&other);
                if let Some(job) = self.offline_answer(other) {
                    self.route_to_worker(job);
                }
            }
        }
    }

    /// Stop `account`'s Send / Receive (empty: every account's) where it can be stopped: its
    /// threads see the flag between two messages or two folders. Only one at work: a flag raised
    /// on a thread that waits would stop the next look it makes by itself.
    fn cancel_transfers(&mut self, account: &str) {
        for (id, h) in &self.workers {
            if (account.is_empty() || id == account) && h.busy.load(Ordering::Relaxed) {
                h.cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    /// A job for an account's mail that no thread of the account can take (none runs, it works
    /// offline, or it has no mail server), done or answered here. `Some` gives back one its
    /// thread is to take.
    fn offline_answer(&mut self, job: Job) -> Option<Job> {
        let running = self.workers.contains_key(job.account());
        let mail_offline = self.mail_offline(job.account());
        let no_mail_server = self.no_mail_server(job.account());
        match job {
            // Into an account on this computer: with the other changes to its mail. An account
            // with a server that isn't connected can't take them now.
            Job::FileMessages { account, folder, paths } if mail_offline => {
                if self.configs.get(&account).is_some_and(|c| !c.is_local()) {
                    let failed = paths.iter().map(|p| (imports::filing::file_name(p), OFFLINE.to_string())).collect();
                    self.sink.emit(Event::MessagesFiled { account, folder, added: 0, failed });
                } else {
                    self.edits.file(&self.store, &self.sink, account, folder, paths);
                }
            }
            // Onto a server that isn't connected: none goes, and each says so.
            Job::FileCopies { account, folder, mail, moved, .. } if mail_offline => {
                let failed = mail.into_iter().map(|(k, _)| (k, OFFLINE.to_string())).collect();
                self.sink.emit(Event::CopiesFiled { account, folder, done: Vec::new(), failed, moved });
            }
            // Offline or not started: the cache may still have it.
            Job::FetchBody { key } if mail_offline => match self.store.read_body(&key) {
                Some(raw) => self.sink.emit(Event::Body { key, raw }),
                None => self.sink.emit(Event::BodyFailed { key, error: format!("not downloaded yet, and {OFFLINE}") }),
            },
            Job::Send { account, id, .. } if no_mail_server => {
                self.sink.emit(Event::SendFailed {
                    account,
                    id,
                    error: "this account has calendars and contacts only: it has no mail server".into(),
                });
            }
            Job::Send { account, id, raw, from, recipients, sent_folder } if !running => {
                self.queue_offline_send(account, id, raw, from, recipients, sent_folder);
            }
            // Offline: changes wait in the cache for the next sync.
            Job::SyncDav { .. } | Job::ReadShared { .. } if !running => {}
            Job::SearchServer { account, query, .. } if mail_offline => {
                self.sink.emit(Event::ServerSearched { account, query, keys: Vec::new(), error: Some(OFFLINE.into()), done: true });
            }
            Job::SearchDirectory { account, query } if mail_offline => {
                self.sink.emit(Event::Directory { account, query, people: Vec::new(), error: Some(OFFLINE.into()), consent: false });
            }
            Job::FetchPhoto { account, email } if mail_offline => {
                self.sink.emit(Event::Photo { account, email, photo: None, error: Some(OFFLINE.into()) });
            }
            Job::ExpandGroups { account, .. } if mail_offline => {
                self.sink.emit(Event::GroupsExpanded { account, groups: Vec::new(), error: Some(OFFLINE.into()) });
            }
            // Working offline: nothing connects, by choice.
            Job::SyncAll { .. } | Job::SyncFolder { .. } | Job::FlushOutbox { .. } if self.offline && !running => {}
            Job::SaveDraft { account, raw, folder, replaces } if mail_offline => self.save_draft_offline(account, raw, folder, replaces),
            Job::FindIdentities { account } if mail_offline => {
                self.sink.emit(Event::IdentitiesFound { account, found: Vec::new(), error: Some(OFFLINE.into()) });
            }
            Job::GetVacation { account } | Job::SetVacation { account, .. } if mail_offline => {
                self.sink.emit(Event::Vacation { account, vacation: None, error: Some(OFFLINE.into()) });
            }
            // Exchange's over the mail connection; a CalDAV server's by a thread with none.
            Job::WorkTime { account, request, .. } if !running => {
                self.sink.emit(Event::WorkTime { account, request, work: None, error: Some(OFFLINE.into()), written: false });
            }
            Job::GetServerRules { account } | Job::SetServerRules { account, .. } if mail_offline => {
                self.sink.emit(Event::ServerRules { account, rules: None, error: Some(OFFLINE.into()) });
            }
            Job::FreeBusy { account, people, from, to } if !running => {
                let answers = people
                    .into_iter()
                    .map(|email| mailcraft_model::pim::free_busy::FreeBusyAnswer { email, error: Some(OFFLINE.into()), ..Default::default() })
                    .collect();
                self.sink.emit(Event::FreeBusy { account, from, to, answers });
            }
            Job::FindRooms { account } if !running => {
                self.sink.emit(Event::Rooms { account, rooms: Vec::new(), error: Some(OFFLINE.into()) });
            }
            // Its state asks for the sign-in: "not connected" beside it, as its Inbox opened at
            // each start, said nothing more (issue #549).
            Job::SyncAll { .. } | Job::SyncFolder { .. } | Job::FlushOutbox { .. } | Job::MoreMail { .. }
                if !running && self.unsigned.contains(job.account()) => {}
            job => return Some(job),
        }
        None
    }

    /// A message sent while the account isn't connected: straight into the Outbox.
    fn queue_offline_send(&mut self, account: String, id: u64, raw: Vec<u8>, from: String, recipients: Vec<String>, sent_folder: Option<String>) {
        let item = OutboxItem {
            id,
            from,
            recipients,
            sent_folder,
            queued: now(),
            attempts: 0,
            error: Some("offline".into()),
            not_before: 0,
            refused: false,
        };
        match self.store.outbox_add(&account, &item, &raw) {
            Ok(()) => self.sink.emit(Event::Queued { account, id, error: "offline".into(), kind: Default::default() }),
            Err(e) => self.sink.emit(Event::SendFailed { account, id, error: e.to_string() }),
        }
    }

    /// A draft saved while the account isn't connected: kept on this computer, and filed on the
    /// server at the next connection.
    fn save_draft_offline(&mut self, account: String, raw: Vec<u8>, folder: String, replaces: Option<MessageKey>) {
        let message_id = mailcraft_mime::written_message_id(&raw);
        // Handed out now, as one handed to a worker is: newer than a save of the draft a
        // stopped worker is still filing, which, filed, leaves it kept (found in review:
        // taken for older, it was taken off this computer, and never got to the server).
        DraftOrder::handed(&self.order, &raw);
        let error = keep_draft(&self.store, &account, &folder, replaces, raw, false, &self.order).err().map(|e| e.to_string());
        let kept = error.is_none();
        self.sink.emit(Event::DraftSaved { account: account.clone(), message_id, error });
        // Said after the save's end, so it's the last word on it.
        if kept {
            self.sink.emit(Event::DraftNotice {
                account,
                message: "the draft is kept on this computer; it goes to Drafts when you're back online".into(),
            });
        }
    }

    /// A job for the account's thread: sending and automatic replies on its second connection,
    /// and a message opened while the main one is busy; the rest on the main one.
    fn route_to_worker(&mut self, job: Job) {
        let id = job.account().to_string();
        let quick = self.configs.get(&id).is_some_and(|c| quick_job(&job, c));
        self.save_on_its_way(&job);
        let Some(h) = self.workers.get(&id) else {
            self.sink.emit(Event::Notice { account: id, message: "the account is not connected".into() });
            return;
        };
        // Mail put in a folder comes after the changes to folders before it (#583).
        if matches!(job, Job::FileCopies { .. } | Job::FileMessages { .. }) && self.records_edits(&id) {
            let to = h.tx.clone();
            self.edits.after(&self.store, &self.sink, job, to);
            return;
        }
        // A message opened while the main connection syncs a folder, or the calendars, doesn't
        // wait for that to end (issue #24).
        let opened = matches!(job, Job::FetchBody { .. }) && h.busy.load(Ordering::Relaxed) && self.configs.get(&id).is_some_and(|c| c.pop.is_none());
        let quick = quick || opened;
        // Sending and automatic replies go on the second connection; if it has stopped, the main
        // one does it (after its sync).
        let job = match h.quick.as_ref().filter(|_| quick) {
            Some(q) => match q.send(job) {
                Ok(()) => return,
                Err(mpsc::SendError(j)) => j,
            },
            None => job,
        };
        if let Err(mpsc::SendError(unsent)) = h.tx.send(job) {
            // Mail that was to be copied there is answered for: none went.
            match unsent {
                Job::FileCopies { account, folder, mail, moved, .. } => {
                    let failed = mail.into_iter().map(|(k, _)| (k, "the account's connection stopped".to_string())).collect();
                    self.sink.emit(Event::CopiesFiled { account, folder, done: Vec::new(), failed, moved });
                }
                // Mail waits in the Outbox.
                Job::Send { account, id, raw, from, recipients, sent_folder } => {
                    self.queue_offline_send(account, id, raw, from, recipients, sent_folder);
                }
                _ => {}
            }
            self.sink.emit(Event::Notice { account: id, message: "the account's connection stopped; restart it from the account menu".into() });
        }
    }

    /// New sync settings, from Options: connected accounts start again with them (a rare change).
    fn set_sync(&mut self, messages: u32, offline: u32, offline_mb: u32) {
        let opts = SyncOptions { window: if messages == 0 { usize::MAX } else { messages as usize }, ..self.opts }.with_offline(offline, offline_mb);
        if opts.window != self.opts.window || opts.prefetch != self.opts.prefetch || opts.prefetch_max_bytes != self.opts.prefetch_max_bytes {
            self.opts = opts;
            let running: Vec<AccountConfig> = self.workers.keys().filter_map(|id| self.configs.get(id).cloned()).collect();
            for c in running {
                self.start(c, None);
            }
        }
    }

    /// Working offline turned on (every account stops) or off (every account starts).
    fn work_offline(&mut self, on: bool) {
        self.offline = on;
        if on {
            self.ldap.close();
            self.drop_waiting_feeds();
            let ids: Vec<String> = self.workers.keys().cloned().collect();
            for id in ids {
                self.stop(&id);
                self.sink.emit(Event::Status { account: id, status: SyncStatus::Offline });
            }
        } else {
            let configs: Vec<AccountConfig> = self.configs.values().cloned().collect();
            for c in configs {
                self.start(c, None);
            }
        }
    }

    /// An account started while working offline: remembered (and its password kept) for when
    /// that's turned off.
    fn start_when_online(&mut self, account: AccountConfig, password: Option<Secret>) {
        if let Some(p) = &password
            && let Err(e) = self.creds.set(&account, &p.0)
        {
            self.sink.not_kept(&account.id, "the password", &e);
        }
        self.sink.emit(Event::Status { account: account.id.clone(), status: SyncStatus::Offline });
        self.configs.insert(account.id.clone(), account);
    }

    /// An account that looks for mail only when asked (issue #104), not running: started for a
    /// job its server is needed for (Send / Receive, sending, a message not downloaded yet).
    fn start_when_asked(&mut self, job: &Job) {
        let id = job.account();
        if self.offline || self.workers.contains_key(id) {
            return;
        }
        let Some(config) = self.configs.get(id).filter(|c| c.check_by_hand).cloned() else { return };
        let needs_server = match job {
            Job::SyncAll { .. } | Job::SyncFolder { .. } | Job::Send { .. } | Job::FlushOutbox { .. } | Job::MoreMail { .. } => true,
            Job::SearchServer { .. } | Job::SearchDirectory { .. } | Job::FetchPhoto { .. } | Job::GetVacation { .. } | Job::SetVacation { .. } => {
                true
            }
            Job::ExpandGroups { .. } => true,
            Job::GetServerRules { .. } | Job::SetServerRules { .. } | Job::FreeBusy { .. } => true,
            Job::FindIdentities { .. } => true,
            Job::FetchBody { key } => self.store.read_body(key).is_none(),
            _ => false,
        };
        if needs_server {
            self.start(config, None);
        }
    }

    /// An account removed: its threads stopped, its index and any import into it dropped, and
    /// everything it kept in the keychain forgotten: but its certificates' and OpenPGP keys'
    /// secret parts, which nothing else keeps, when it starts again under the same id
    /// (`starts_over`; moved to Microsoft Graph, they were deleted with the old account).
    fn remove_account(&mut self, account: &str, starts_over: bool) {
        let was = self.over(account);
        self.forget_saves(account);
        self.stop(account);
        self.indexer.stop(account);
        // An import into it is thrown away, its data file with it.
        self.stop_import(account, mailcraft_model::job::StopHow::Discard);
        if !starts_over {
            self.removed.add(account);
        }
        // One that never started (its sign-in not finished) is known by its id alone, which its
        // secrets are kept by: left there, the next account given it would have its keys.
        let c = self.configs.remove(account).unwrap_or_else(|| AccountConfig { id: account.to_string(), ..Default::default() });
        let creds = self.creds.clone();
        self.forget_after(account, was, move || {
            creds.delete(&c);
            creds.delete_smtp(&c);
            // Its certificates' keys and its calendar server's password go with it.
            if !starts_over {
                smime::forget_all(creds.as_ref(), &c);
                pgp::forget_all(creds.as_ref(), &c);
            }
            creds.delete_secret(&c, DAV_SECRET);
            creds.delete_secret(&c, DIRECTORY_SECRET);
        });
    }

    /// A calendar-only account (issue #61): its thread syncs calendars and contacts, and has no
    /// mail server for anything else.
    fn no_mail_server(&self, account: &str) -> bool {
        self.configs.get(account).is_some_and(AccountConfig::is_calendar_only)
    }

    /// Whether what's for an account's mail is done here, as for an account that isn't connected:
    /// no thread runs for it, or the one that does has no mail server.
    fn mail_offline(&self, account: &str) -> bool {
        !self.workers.contains_key(account) || self.no_mail_server(account)
    }

    /// Whether this side writes an account's edits to the cache and ops.json: always when no
    /// thread runs for it; for a running one unless it is POP (whose thread does it, with its
    /// own bookkeeping).
    fn records_edits(&self, account: &str) -> bool {
        match self.workers.get(account) {
            None => true,
            Some(_) => matches!(self.configs.get(account), Some(c) if c.pop.is_none()),
        }
    }
}
