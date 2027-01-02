//! The session: what the network side reports, applied.

use super::*;

impl Session {
    /// Apply an event from the network layer.
    pub fn apply(&mut self, e: Event) {
        if !self.importing.running.is_empty() {
            self.removal_backstop();
        }
        // An account's data file had to itself by a compaction: what it sends waits for it.
        let Some(e) = self.defer_for_compaction(e) else { return };
        // The To-Do Bar's flagged mail of a folder that changed is read again.
        if let Event::FolderChanged { account, folder } = &e {
            self.todo_folder_changed(account, folder);
            self.subject_copies_settled(account, folder);
            // A snoozed message not found in it yet may be there now.
            if self.snoozes.iter().any(|s| s.account == *account && s.folder == *folder) {
                self.snoozes_looked.folder_changed = true;
            }
            self.drafts_listed(account, folder);
        }
        match e {
            e @ (Event::Identity { .. }
            | Event::Protected { .. }
            | Event::Decrypted { .. }
            | Event::Revocation { .. }
            | Event::HeldKeys { .. }
            | Event::PgpKeys { .. }
            | Event::PgpChecked { .. }
            | Event::PgpDecrypted { .. }) => self.apply_smime(e),
            Event::Status { account, status } => self.status_changed(account, status),
            Event::CertificateRefused { account, certificate } => {
                self.note_untrusted_certificate(&account, &FailureKind::UntrustedCertificate(certificate));
            }
            Event::Transfer { account, transfer } => self.transfer_went(&account, transfer),
            Event::Folders { account, folders } => self.folders_listed(account, folders),
            Event::FolderChanged { account, folder } => match self.echo_of(&account, &folder) {
                // The echo of a flag or category changed here: the folder in memory has it already.
                mailboxes::Echo::Kept => {}
                // A move or delete made here, on disk now: read again, its count no news.
                mailboxes::Echo::Made => self.folder_changed(&account, &folder),
                // Synced, or changed on disk otherwise: the next count reported for it is news,
                // whatever it is (a mark undone on another device comes back this way). The count
                // last reported is kept, for a change the server refuses.
                mailboxes::Echo::None => {
                    self.counts_stale.insert((account.clone(), folder.clone()));
                    self.folder_changed(&account, &folder);
                }
            },
            Event::Directory { account, query, people, error, consent } => self.apply_directory(&account, &query, &people, error, consent),
            Event::CalendarFetched { account, calendar, ics, etag, modified, unchanged, error } => {
                let read = match (ics, error) {
                    (_, Some(e)) => pim::web::WebRead::Failed(e),
                    (Some(ics), None) => pim::web::WebRead::Read { ics, etag, modified },
                    (None, None) if unchanged => pim::web::WebRead::Unchanged,
                    (None, None) => pim::web::WebRead::Failed("nothing came back".into()),
                };
                self.apply_web_calendar(&account, &calendar, read);
            }
            Event::FeedFetched { account, feed, asked, read } => self.apply_feed(&account, &feed, asked, read),
            Event::FeedFile { download, done, total, end } => self.feed_file_came(download, done, total, end),
            Event::DirectoryAllowed { account, error } => self.directory_allowed(&account, error),
            Event::Photo { email, photo, error, .. } => self.photo_came(&email, photo, error),
            Event::GroupsExpanded { account, groups, error } => self.groups_expanded(&account, groups, error.as_deref()),
            Event::ServerSearched { account, query, keys, error, done } => {
                self.archive_searched(&account, &query, &keys, error.as_deref(), done);
                if let Some(ss) = self.server_search.as_mut().filter(|ss| ss.sent == query) {
                    // What's found so far shows at once; the account is done at its last answer.
                    if done {
                        ss.pending = ss.pending.saturating_sub(1);
                    }
                    ss.found.extend(keys);
                    if let Some(e) = error {
                        let who = self.accounts.iter().find(|a| a.config.id == account).map(|a| a.config.email.clone()).unwrap_or(account);
                        if let Some(ss) = self.server_search.as_mut() {
                            ss.errors.push(format!("{who}: {e}"));
                        }
                    }
                    self.refresh_list();
                }
            }
            Event::DavSynced { account, sync } => {
                self.apply_dav(&account, &sync);
                // With its calendar, the work time its mailbox keeps (once an hour at most).
                self.read_mailbox_work(&account, false);
            }
            Event::ImportProgress { account, progress } => self.import_progress(&account, &progress),
            Event::ImportPlanned { account, folders } => self.import_planned(&account, folders),
            Event::ImportKept { account, error } => self.import_kept(&account, error),
            // A discarded import is a removed account's (only removing one discards it): the
            // account being removed goes now; any other end of one is an account's long gone.
            Event::Imported { account, error, report: Some(r), .. } if r.stopped == Some(mailcraft_model::job::StopHow::Discard) => {
                self.import_discarded(&account, error)
            }
            Event::Imported { account, messages, skipped, done, error, report } => {
                self.imported(&account, messages, skipped, done, error, report.as_deref())
            }
            Event::DataFileInspected { path, facts } => self.data_file_inspected(&path, facts),
            Event::MessagesFiled { account, folder, added, failed } => {
                if self.filed.len() < 100 {
                    self.filed.push(Filed { account, folder, added, failed });
                }
            }
            Event::CopiesFiled { account, folder, done, failed, moved } => self.copies_filed(&account, &folder, done, failed, moved),
            Event::IdentitiesFound { account, found, error } => self.identities_found(&account, found, error),
            Event::MessageFileRead { path, raw } => self.message_file_read(&path, raw),
            Event::DataFileHealth { account, health, error } => self.health_measured(&account, health.map(|h| *h), error),
            Event::Compacting { account, phase, work, exclusive_s } => self.compacting(&account, phase, work, exclusive_s),
            Event::Compacted { account, report } => self.compacted(&account, *report),
            Event::Indexed { account, work, generation, failed, finished } => {
                self.indexed(&account, IndexPass { work, generation, failed, finished })
            }
            Event::AttachmentsKnown { account, folder, with, without } => self.files_known(&account, &folder, &with, &without),
            Event::Exported { account, messages, skipped, already, occurrences, replaced, folders_skipped, done, error } => {
                let left = accounts::ExportLeft { skipped, already, occurrences, replaced, folders: folders_skipped };
                self.exported(&account, messages, left, done, error)
            }
            Event::Archived { account, path, messages, archived, skipped, folders_skipped, done, error } => {
                let report = accounts::ArchiveReport { messages, archived, skipped, folders: folders_skipped };
                self.archived(&account, &path, report, done, error)
            }
            Event::Quota { account, used, limit } => {
                if let Some(a) = self.account_mut(&account) {
                    a.quota = Some((used, limit));
                }
            }
            Event::CategoriesRead { list, .. } => self.categories_read(list),
            Event::SharedRefused { account, refused } => {
                if let Some(a) = self.account_mut(&account) {
                    a.shared_refused = refused;
                }
            }
            Event::Vacation { account, vacation, error } => self.vacation_read(&account, vacation, error),
            Event::WorkTime { account, request, work, error, written } => self.mailbox_work_read(&account, request, work, error, written),
            Event::ServerRules { account, rules, error } => self.server_rules_read(&account, rules, error),
            Event::FreeBusy { account, from, to, answers } => self.free_busy_answered(&account, from, to, answers),
            Event::Rooms { account, rooms, error } => self.rooms_answered(&account, rooms, error),
            // Its text first (issue #24): shown, and nothing else until the whole message comes.
            Event::Body { key, raw } if mime::is_text_first(&raw) => self.show_body(&key, &raw),
            Event::Body { key, raw } => {
                self.source_arrived(&key, &raw);
                self.transfer_arrived(&key, &raw);
                self.archive_source(&key, false);
                // The open message's: parsed on another thread, where the window has one.
                if !self.defer_arrived(&key, &raw) {
                    self.show_body(&key, &raw);
                }
                self.invitation_body(&key, Some(&raw));
                // Downloaded now, or read from the cache: a pass finds which. A local account's
                // (a data file's) is always read from it, nothing new to index.
                if !self.account(&key.account).is_none_or(AccountState::is_local) {
                    self.want_index(&key.account, Some(&key.folder));
                }
            }
            Event::Filled { summary } => self.filled(*summary),
            Event::BodyFailed { key, error } => {
                self.arriving.text_failed(&key);
                self.source_failed(&key, &error);
                self.transfer_failed(&key, &error);
                self.archive_source(&key, true);
                for w in self.windows.iter_mut().filter(|w| w.key == key && w.parsed.is_none()) {
                    w.error = Some(error.clone());
                }
                if let Some(r) = self.reading.as_mut()
                    && r.key == key
                {
                    r.error = Some(error);
                }
            }
            Event::Sent { account, id } => {
                // Its account moved as it was going, the Outbox had it again (found in the
                // thirty-fourth review).
                if let Some(Err(e)) = self.store.as_ref().map(|s| s.outbox_remove(&account, id)) {
                    log::warn!("{account}: message {id} was sent, and is still in the Outbox: {e}");
                }
                if let Some(c) = self.compose_by_id(id) {
                    self.finish_sent(&c, true, "Message sent".into());
                } else {
                    self.notice("Message sent", false);
                }
                // Delivered from the Outbox: set the flag it owed.
                if let Some((key, flag)) = self.pending_marks.remove(&id) {
                    self.save_pending_marks();
                    self.apply_op(&key.account.clone(), Op::SetFlag { keys: vec![key], flag, on: true });
                }
                self.after_outbox_change();
            }
            Event::Queued { account, id, error, kind } => {
                self.note_untrusted_certificate(&account, &kind);
                self.offer_graph(&account, &error);
                if let Some(c) = self.compose_by_id(id) {
                    // It's safe in the Outbox: as far as the user is concerned, the message is done
                    // (a Replied/Forwarded flag stays owed until delivery).
                    self.finish_sent(&c, false, "Saved in the Outbox: it will be sent when you're back online".into());
                } else {
                    log::info!("outbox {id}: still waiting ({error})");
                }
                self.after_outbox_change();
            }
            Event::SendFailed { account, id, error } => self.send_failed(&account, id, error),
            Event::OpFailed { account, op, error } => self.op_failed(account, &op, &error),
            Event::Replaced { from, to } => self.replaced(from, to),
            Event::OpenUrl { url } => {
                if self.open_urls.len() < 8 {
                    self.open_urls.push(url);
                }
            }
            Event::SignedIn { account, user } => self.signed_in(&account, user),
            Event::Remembered { account } => {
                // An account's sign-in, or an LDAP directory's.
                if self.account(&account).is_some() || self.ldap_directory(&account).is_some_and(|d| d.id == account) {
                    self.remembered.insert(account);
                }
            }
            Event::ProviderServers { account, host, imap, pop, smtp } => self.found_provider_servers(account, host, imap, pop, smtp),
            Event::LdapChecked { check, result, found, others } => self.ldap_checked(check, result, found, others),
            Event::LdapFound { directory, query, more, others, unreached } => self.ldap_found(&directory, &query, more, others, unreached),
            Event::AccountChecked { check, incoming, outgoing } => self.account_checked(check, incoming, outgoing),
            Event::Discovered { email, config, source } => {
                self.discovered.insert(email.trim().to_ascii_lowercase(), Some((config.map(|c| *c), source)));
            }
            Event::Releases { releases, error } => {
                self.update = match error {
                    Some(e) => UpdateCheck::Failed(e),
                    None => match newer_release(
                        env!("CARGO_PKG_VERSION"),
                        self.build_sha.as_deref(),
                        &releases,
                        self.updates_stable_only || self.prefs.updates == crate::policy::Updates::Stable,
                    ) {
                        Some(r) => UpdateCheck::Available(r.clone()),
                        None => UpdateCheck::UpToDate(releases.first().map(|r| r.tag.clone()).unwrap_or_default()),
                    },
                };
            }
            Event::Fetched { url, data, error } => {
                let p = match (data, error) {
                    (Some(d), _) => Picture::Ready(Arc::new(d)),
                    (None, e) => Picture::Failed(e.unwrap_or_default()),
                };
                self.pictures.insert(url, p);
            }
            Event::DraftSaved { account, message_id, error } => self.draft_saved(&account, &message_id, error),
            Event::DraftKept { account, message_id, error } => self.draft_kept(&account, &message_id, error),
            Event::Notice { account, message } => {
                // A change that failed among them: what the account says changed next is read.
                self.forget_echoes(&account);
                let who = self.account(&account).map(|a| a.config.email.clone()).unwrap_or(account);
                self.notice(format!("{who}: {message}"), true);
            }
            Event::DraftNotice { account, message } => {
                self.forget_echoes(&account);
                // After a draft saved on its own (#327): the message says it was saved.
                if self.quiet_saves.contains(&account) {
                    log::info!("{account}: {message}");
                } else {
                    let who = self.account(&account).map(|a| a.config.email.clone()).unwrap_or(account);
                    self.notice(format!("{who}: {message}"), true);
                }
            }
            Event::SentCopyNotKept { account, error } => {
                let who = self.account(&account).map(|a| a.config.email.clone()).unwrap_or(account);
                self.notice(format!("{who}: {error}"), true);
            }
        }
    }

    /// An account's connection changed ([`Event::Status`]).
    fn status_changed(&mut self, account: String, status: SyncStatus) {
        // Show more ended (with nothing new, or failing): its footer can be asked again.
        if !matches!(status, SyncStatus::Syncing { .. } | SyncStatus::Connecting) && self.showing_more.as_ref().is_some_and(|(a, _)| *a == account) {
            self.showing_more = None;
        }
        // A server on this computer with a certificate of its own: asked about.
        if let SyncStatus::Error { kind, .. } = &status {
            self.note_untrusted_certificate(&account, kind);
        }
        // Refusals that need something done say so once, as they come.
        if let SyncStatus::Error { error, kind: FailureKind::MicrosoftImapClosed | FailureKind::MicrosoftNoPasswords } = &status
            && self.account(&account).is_some_and(|a| a.status != status)
        {
            let who = self.account(&account).map(|a| a.config.email.clone()).unwrap_or_default();
            self.notice(format!("{who}: {error}"), true);
        }
        if let SyncStatus::NeedsPassword { error } = &status {
            let (who, browser) = self.account(&account).map(|a| (a.config.email.clone(), a.config.oauth.is_some())).unwrap_or_default();
            let why = if error.is_empty() { String::new() } else { format!(": {error}") };
            // An account that signs in in the browser has no password to ask for.
            let what = if browser { "needs you to sign in again" } else { "needs its password" };
            // Google asking for an app password: its fixed words alone, which are translated
            // (issue #164); the password asked for next names the account.
            if error == mailcraft_model::GOOGLE_APP_PASSWORD_NEEDED {
                self.notice(error.clone(), true);
            } else {
                self.notice(format!("{who} {what}{why}"), true);
            }
            if !browser && self.asked_password.insert(account.clone()) {
                self.ask_password.push(account.clone());
            }
        }
        // Its mail synced in full: an Inbox empty until now (so never said to have
        // changed) is marked, so its first message counts as arriving, not as the backlog.
        if matches!(status, SyncStatus::Online { .. }) {
            self.mark_role(&account, FolderRole::Inbox);
            self.arrived_meanwhile(&account);
        }
        // What it had under way for Send / Receive stops with it.
        self.transfers_stopped(&account, &status);
        let online = matches!(status, SyncStatus::Online { .. });
        if let Some(a) = self.account_mut(&account) {
            a.status = status;
        }
        // Its own details, from its organisation's directory (issue #245), once it can be asked.
        if online {
            self.rule_copies_resume(&account);
            self.ask_own_details();
            // Its automatic replies, once it's connected (issue #330): while they're on, the
            // window says so, as Outlook does for Exchange. Exchange and JMAP: asked through the
            // account's own connection. Not IMAP's ManageSieve at every start: a server that
            // doesn't answer on its port would hold sending up behind it (they share a thread).
            if self.account(&account).is_some_and(|a| a.vacation == VacationState::Unknown && !a.is_local() && a.config.is_api()) {
                let _ = self.load_vacation(&account);
            }
        }
    }

    /// An account's folders, listed again ([`Event::Folders`]).
    fn folders_listed(&mut self, account: String, mut folders: Vec<Folder>) {
        // They're this account's, whatever name they were kept under.
        for f in &mut folders {
            if f.account != account {
                f.account.clone_from(&account);
            }
        }
        let (root, imap) = self.account(&account).map(|a| (a.config.root_folder.clone(), a.config.is_imap())).unwrap_or_default();
        self.keep_folders_made(&account, &mut folders);
        mailcraft_model::arrange_folders(&mut folders, root.as_deref(), imap);
        // The pool counts a folder as it syncs it, and lists them all again now and then
        // (Drafts made, a draft's folder synced) with the others' counts from their last
        // sync, from before mail read here since reached the server: a count it reports
        // unchanged is no news, and the one counted here stands, until the folder is
        // synced (`FolderChanged`).
        let here: HashMap<String, (u32, u32)> =
            self.account(&account).map(|a| a.folders.iter().map(|f| (f.path.clone(), (f.unread, f.total))).collect()).unwrap_or_default();
        for f in &mut folders {
            let now = (f.unread, f.total);
            let key = (account.clone(), f.path.clone());
            let synced = self.counts_stale.remove(&key);
            let before = self.reported_counts.insert(key, now);
            if before == Some(now)
                && !synced
                && let Some(&(unread, total)) = here.get(&f.path)
            {
                (f.unread, f.total) = (unread, total);
            }
        }
        let first = self.account(&account).is_some_and(|a| a.folders.is_empty());
        if let Some(a) = self.account_mut(&account) {
            a.folders = folders;
        }
        // A view on a folder that no longer exists falls back to the Inbox.
        let missing = matches!(&self.view, View::Folder { account: va, folder } if *va == account && self.folder(va, folder).is_none());
        if missing {
            let inbox = self.account(&account).and_then(|a| a.folder(FolderRole::Inbox)).map(|f| f.path.clone()).unwrap_or_else(|| "INBOX".into());
            self.open_view(View::Folder { account: account.clone(), folder: inbox });
        } else if first {
            self.refresh_list();
        }
        self.mark_role(&account, FolderRole::Junk);
        // Its drafts say which messages have a reply begun (#52).
        self.read_drafts(&account);
        self.search_folders_changed(&account);
        self.want_index(&account, None);
    }

    /// An account's automatic replies as the server has them ([`Event::Vacation`]).
    fn vacation_read(&mut self, account: &str, vacation: Option<Vacation>, error: Option<String>) {
        let mut failed = None;
        if let Some(a) = self.account_mut(account) {
            a.vacation = match (vacation, error) {
                (Some(v), None) => VacationState::Loaded(Box::new(v)),
                (Some(v), Some(e)) => {
                    // Read back after a change that failed: show what the server has.
                    failed = Some(e);
                    VacationState::Loaded(Box::new(v))
                }
                (None, e) => VacationState::Failed(e.unwrap_or_else(|| "this server doesn't offer automatic replies".into())),
            };
        }
        if let Some(e) = failed {
            self.notice(format!("automatic replies weren't changed: {e}"), true);
        }
    }

    /// A message of `account`'s couldn't be sent ([`Event::SendFailed`]).
    fn send_failed(&mut self, account: &str, id: u64, error: String) {
        self.offer_graph(account, &error);
        self.open_sent_away(id);
        let mut error = error;
        if let Some(c) = self.compose.iter_mut().chain(self.composes.iter_mut()).find(|c| c.id == id) {
            c.sending = false;
            // The user sent it: theirs from then, whoever wrote it.
            c.reopened = true;
            // Sent, it's something written, though nothing was added to what it was made as.
            if c.draft_id.is_empty() {
                c.kept_nowhere();
            }
            // From another of the account's addresses (issue #81): a server that
            // refuses it says so in words of its own, which don't name the cause.
            if !c.from.is_empty() {
                error = format!("{error} (It was written from {}: the mail server may not allow sending from that address.)", c.from);
            }
            c.error = Some(error.clone());
            // Its account gone: from one that can send.
            if self.account(account).is_none() {
                self.move_to_sending_account();
            }
        }
        self.notice(format!("Not sent: {error}"), true);
        self.after_outbox_change();
    }

    /// Mail of `account`'s not sent for `error`: where its organisation turned off sending over
    /// SMTP (issue #403), Microsoft Graph, which sends without it, offered once.
    fn offer_graph(&mut self, account: &str, error: &str) {
        if error.contains(mailcraft_model::MICROSOFT_SMTP_CLOSED)
            && self.can_use_graph(account)
            && self.asked_graph.len() < 64
            && self.asked_graph.insert(account.to_string())
        {
            self.ask_graph.push(account.to_string());
        }
    }

    /// The server refused a change made here ([`Event::OpFailed`]).
    fn op_failed(&mut self, account: String, op: &Op, error: &str) {
        // What it counted here (a message read) didn't happen: the folders it names count
        // as the server last said, which the sync that follows may not say again (its
        // count unchanged, it reports none).
        let folders: BTreeSet<String> = op.keys().iter().filter(|k| k.account == account).map(|k| k.folder.clone()).collect();
        for f in folders {
            let reported = self.reported_counts.get(&(account.clone(), f.clone())).copied();
            if let (Some((unread, total)), Some(a)) = (reported, self.account_mut(&account))
                && let Some(folder) = a.folders.iter_mut().find(|x| x.path == f)
            {
                (folder.unread, folder.total) = (unread, total);
            }
        }
        // A subject the server wouldn't take: the one it has shown again (issue #392).
        if let Op::SetSubject { key, subject, was } = op {
            // No copy is coming: what came in by its Message-ID is new mail again.
            self.moved_in.no_copy(key);
            self.subject_sent.retain(|k| k != key);
            // Changed again after: that one is shown until it's made or refused too.
            if !self.subject_queued(key, Some(op)) {
                self.note_edited(key, was, subject);
                self.subject_shown(key, was);
            }
            // The list as the account's thread put it back: the browser reads no folder again
            // after a refusal.
            self.reload_folder(&account, &key.folder);
            self.refresh_list();
            self.notice(format!("The subject couldn't be changed: {error}"), true);
            return;
        }
        self.notice(format!("The server refused a change: {error}"), true);
    }

    /// The browser signed an account in ([`Event::SignedIn`]).
    fn signed_in(&mut self, account: &str, user: Option<String>) {
        // Who the browser signed in as, kept when it isn't the account's address: tried
        // when the mailbox won't open under that, and named when it still won't.
        let user = user.map(|u| u.trim().to_string()).filter(|u| !u.is_empty() && u.len() < 320);
        if let Some(a) = self.account_mut(account) {
            let other = user.filter(|u| !u.eq_ignore_ascii_case(&a.config.email));
            let changed = a.config.oauth_user != other;
            a.config.oauth_user = other.clone();
            let config = a.config.clone();
            let who = config.email.clone();
            if changed {
                self.save_accounts();
            }
            self.jobs.push(Job::Start { account: config, password: None });
            // A calendar or address book the last sign-in was refused (a Google account's, signed
            // in before MailCraft asked for them) is looked for again with this one, not a day on.
            let refused = self
                .pim
                .get(account)
                .is_some_and(|p| p.dav_checked.is_some() && [&p.caldav_home, &p.carddav_home].into_iter().any(|h| h.as_deref() == Some("")));
            if refused {
                self.pim_mut(account).dav_checked = Some(0);
                self.save_pim(account);
                self.jobs.push(Job::SyncDav { account: account.to_string() });
            }
            match other {
                Some(o) => self.notice(format!("{who} is signed in (as {o})"), false),
                None => self.notice(format!("{who} is signed in"), false),
            }
        }
    }
}
