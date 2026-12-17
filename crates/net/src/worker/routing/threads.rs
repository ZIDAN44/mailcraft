//! What the pool runs on threads of its own, so it never waits behind a sync: browser sign-in,
//! a message's pictures, calendars read from their links, Outlook data files written
//! (`imports.rs` reads them), the check for updates and a new account's servers looked for.

use super::*;

/// Run `f` on a thread of its own, named `name`. When it can't start (the computer out of
/// threads, or a test's [`NO_THREADS`]), the caller answers the job with its failure: nothing is
/// left waiting for an answer that never comes.
pub(in crate::worker) fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    #[cfg(test)]
    if NO_THREADS.with(std::cell::Cell::get) {
        return Err(std::io::Error::other("no thread could be started"));
    }
    std::thread::Builder::new().name(name.into()).spawn(f).map(drop)
}

/// How long a sign-in waits for the address its page ends on.
const PASTE_WAIT: Duration = Duration::from_secs(15 * 60);

/// A browser sign-in under way for an account.
pub(in crate::worker) struct SignIn {
    /// Whether it is still the account's sign-in: once false, its thread says and keeps nothing.
    live: Arc<Mutex<bool>>,
    /// Where the address its page ends on goes, for a provider with a redirect of its own.
    paste: Option<Sender<String>>,
}

impl SignIn {
    fn end(self) {
        *lock(&self.live) = false;
    }
}

/// Keep what a sign-in was given (`write`) in the keychain while its account is on, and say how
/// that went (`said`) while `live` says it's still the account's sign-in. Ended before, it
/// writes nothing; ended as it wrote, what it wrote is taken out (`undo`) and nothing is said.
/// `live` is never held over the keychain, which may wait for the user: ending a sign-in waits
/// for no keychain. False when the account is over.
fn keep<E>(
    sink: &Sink,
    live: &Mutex<bool>,
    write: impl FnOnce() -> std::result::Result<(), E>,
    undo: impl FnOnce(),
    said: impl FnOnce(std::result::Result<(), E>),
) -> bool {
    sink.while_on(|| {
        if !*lock(live) {
            return;
        }
        let kept = write();
        let live = lock(live);
        if *live {
            return said(kept);
        }
        drop(live);
        if kept.is_ok() {
            undo();
        }
    })
    .is_some()
}

#[cfg(test)]
thread_local! {
    /// On this (test) thread, [`spawn`] starts no thread.
    pub(in crate::worker) static NO_THREADS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Pool {
    /// Browser sign-in for an OAuth account, on its own thread: the page opens through the UI
    /// (`Event::OpenUrl`), the refresh token goes to the keychain, then the account starts.
    pub(super) fn sign_in(&mut self, account: AccountConfig) {
        let Some(p) = crate::oauth::provider_for_account(&account) else {
            let error = format!("signing in with {} isn't set up in this copy of MailCraft", account.oauth.as_deref().unwrap_or("that provider"));
            return self.sink.emit(Event::Status { account: account.id, status: SyncStatus::NeedsPassword { error } });
        };
        let (sink, creds, id) = (self.sink_of(&account.id), self.creds.clone(), account.id.clone());
        let (tx, pasted) = mpsc::channel::<String>();
        let live = Arc::new(Mutex::new(true));
        self.end_sign_in(&id);
        self.pastes.insert(id.clone(), SignIn { live: live.clone(), paste: p.redirect.is_some().then_some(tx) });
        let spawned = spawn("mail-sign-in", move || {
            // The lock is held over the check and what it says: an attempt ended in between says
            // nothing.
            let say = |e: Event| {
                let live = lock(&live);
                if *live {
                    sink.emit(e);
                }
            };
            let mut open = |url: &str| -> std::result::Result<(), String> {
                say(Event::OpenUrl { url: url.to_string() });
                Ok(())
            };
            let mut paste = |url: &str| -> std::result::Result<String, String> {
                say(Event::PasteSignIn { account: account.id.clone(), url: url.to_string() });
                pasted.recv_timeout(PASTE_WAIT).map_err(|e| match e {
                    mpsc::RecvTimeoutError::Timeout => "the sign-in wasn't finished in time".to_string(),
                    mpsc::RecvTimeoutError::Disconnected => "the sign-in was begun again".to_string(),
                })
            };
            let signed = crate::oauth::sign_in(&p, &account.email, &mut open, &mut paste, Duration::from_secs(5 * 60));
            say(Event::SignInEnded { account: account.id.clone() });
            match signed {
                Ok(t) => match t.refresh {
                    Some(r) => {
                        let said = |kept: std::result::Result<(), String>| {
                            sink.emit(match kept {
                                Ok(()) => Event::SignedIn { account: account.id.clone(), user: t.user.clone() },
                                Err(e) => Event::Status {
                                    account: account.id.clone(),
                                    status: SyncStatus::NeedsPassword { error: format!("the sign-in couldn't be kept in the keychain: {e}") },
                                },
                            })
                        };
                        if !keep(&sink, &live, || creds.set(&account, &r), || creds.delete(&account), said) {
                            // Removed, or moved to Microsoft Graph, which signs in anew.
                            log::info!("{}: signed in too late: the account isn't that one any more", account.id);
                        }
                    }
                    None => say(Event::Status {
                        account: account.id.clone(),
                        status: SyncStatus::NeedsPassword { error: format!("{} gave no lasting sign-in; try again", p.name) },
                    }),
                },
                Err(e) => say(Event::Status { account: account.id.clone(), status: SyncStatus::NeedsPassword { error: e.to_string() } }),
            }
        });
        if let Err(e) = spawned {
            self.pastes.remove(&id);
            log::warn!("sign-in: {e}");
            let error = format!("the sign-in couldn't begin: {e}");
            self.sink.emit(Event::Status { account: id, status: SyncStatus::NeedsPassword { error } });
        }
    }

    /// The address a sign-in's page ended on, for the sign-in of `account` waiting for it.
    pub(super) fn pasted(&mut self, account: String, address: String) {
        // A sign-in refused with Microsoft To Do's permission asks for another address, so the
        // channel stays until the sign-in itself ends.
        let waiting = self.pastes.get(&account).and_then(|s| s.paste.as_ref());
        let taken = waiting.is_some_and(|tx| tx.send(address).is_ok());
        if !taken {
            let error = "no sign-in is waiting for that address: sign in again".to_string();
            self.sink.emit(Event::Status { account, status: SyncStatus::NeedsPassword { error } });
        }
    }

    /// The sign-in under way for `account` ends: it says nothing more but that, and keeps no token.
    pub(super) fn end_sign_in(&mut self, account: &str) {
        if let Some(old) = self.pastes.remove(account) {
            old.end();
            self.sink.emit(Event::SignInEnded { account: account.to_string() });
        }
    }

    /// Issue #9, online: ask the user in the browser to let an Exchange Online account search its
    /// organisation's directory, a sign-in for those permissions alone; its refresh token is kept
    /// apart from the mail's, which stays as it was whatever the answer. A registration whose
    /// redirect isn't a listener here asks for the address its page ends on, as a sign-in does.
    pub(super) fn allow_directory(&mut self, account: AccountConfig) {
        let Some(p) = crate::oauth::directory_provider(&account) else {
            let error = "only an Exchange Online account signed in with Microsoft asks for this".to_string();
            return self.sink.emit(Event::DirectoryAllowed { account: account.id, error: Some(error) });
        };
        let (sink, creds, id) = (self.sink_of(&account.id), self.creds.clone(), account.id.clone());
        let (tx, pasted) = mpsc::channel::<String>();
        let live = Arc::new(Mutex::new(true));
        self.end_sign_in(&id);
        self.pastes.insert(id.clone(), SignIn { live: live.clone(), paste: p.redirect.is_some().then_some(tx) });
        let spawned = spawn("mail-directory-consent", move || {
            let say = |e: Event| {
                let live = lock(&live);
                if *live {
                    sink.emit(e);
                }
            };
            let mut open = |url: &str| -> std::result::Result<(), String> {
                say(Event::OpenUrl { url: url.to_string() });
                Ok(())
            };
            let mut paste = |url: &str| -> std::result::Result<String, String> {
                say(Event::PasteSignIn { account: account.id.clone(), url: url.to_string() });
                pasted.recv_timeout(PASTE_WAIT).map_err(|e| match e {
                    mpsc::RecvTimeoutError::Timeout => "the sign-in wasn't finished in time".to_string(),
                    mpsc::RecvTimeoutError::Disconnected => "the sign-in was begun again".to_string(),
                })
            };
            let signed = crate::oauth::sign_in(&p, &account.email, &mut open, &mut paste, Duration::from_secs(5 * 60));
            say(Event::SignInEnded { account: account.id.clone() });
            let error = match signed {
                Ok(t) => match t.refresh {
                    Some(r) => {
                        let said = |kept: std::result::Result<(), String>| {
                            let error = kept.err().map(|e| format!("the permission couldn't be kept in the keychain: {e}"));
                            sink.emit(Event::DirectoryAllowed { account: account.id.clone(), error })
                        };
                        let (write, undo) = (|| creds.set_secret(&account, DIRECTORY_SECRET, &r), || creds.delete_secret(&account, DIRECTORY_SECRET));
                        keep(&sink, &live, write, undo, said);
                        return;
                    }
                    None => Some(format!("{} gave no lasting permission; try again", p.name)),
                },
                Err(e) => Some(e.to_string()),
            };
            say(Event::DirectoryAllowed { account: account.id.clone(), error });
        });
        if let Err(e) = spawned {
            self.end_sign_in(&id);
            log::warn!("directory consent: {e}");
            self.sink.emit(Event::DirectoryAllowed { account: id, error: Some(format!("the permission couldn't be asked for: {e}")) });
        }
    }

    pub(super) fn fetch_url(&mut self, url: String) {
        if self.fetcher.is_none() {
            let (tx, rx) = mpsc::channel::<String>();
            let sink = self.sink.clone();
            let spawned = std::thread::Builder::new().name("mail-pictures".into()).spawn(move || {
                for url in rx {
                    // A message's picture: from the internet only, never this computer's network.
                    let r = crate::http::get_public(&url, MAX_PICTURE);
                    let e = match r {
                        Ok(resp) if resp.ok() => Event::Fetched { url, data: Some(resp.body), error: None },
                        Ok(resp) => Event::Fetched { url, data: None, error: Some(format!("HTTP {}", resp.status)) },
                        Err(e) => Event::Fetched { url, data: None, error: Some(e.to_string()) },
                    };
                    sink.emit(e);
                }
            });
            match spawned {
                Ok(_) => self.fetcher = Some(tx),
                Err(e) => return self.sink.emit(Event::Fetched { url, data: None, error: Some(e.to_string()) }),
            }
        }
        if let Some(tx) = &self.fetcher {
            let _ = tx.send(url);
        }
    }

    /// Read a calendar subscribed to by its link (issue #7) on a thread of its own: the link the
    /// user gave (their network's too: a calendar server at home), HTTPS never left for HTTP.
    pub(super) fn fetch_calendar(&mut self, account: String, calendar: String, url: String, etag: String, modified: String) {
        let sink = self.sink.clone();
        let (acc, cal) = (account.clone(), calendar.clone());
        let spawned = std::thread::Builder::new().name("mail-calendar".into()).spawn(move || {
            let e = match crate::web_calendar::fetch(&url, &etag, &modified) {
                Ok(crate::web_calendar::Fetched::Unchanged) => {
                    Event::CalendarFetched { account, calendar, ics: None, etag, modified, unchanged: true, error: None }
                }
                Ok(crate::web_calendar::Fetched::Calendar { ics, etag, modified }) => {
                    Event::CalendarFetched { account, calendar, ics: Some(ics), etag, modified, unchanged: false, error: None }
                }
                Err(e) => Event::CalendarFetched {
                    account,
                    calendar,
                    ics: None,
                    etag: String::new(),
                    modified: String::new(),
                    unchanged: false,
                    error: Some(e.to_string()),
                },
            };
            sink.emit(e);
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::CalendarFetched {
                account: acc,
                calendar: cal,
                ics: None,
                etag: String::new(),
                modified: String::new(),
                unchanged: false,
                error: Some(e.to_string()),
            });
        }
    }

    /// Export to a data file on a thread of its own.
    pub(super) fn export_pst(&mut self, account: String, path: String, name: String, follow_up: mailcraft_model::organize::FollowUpDays) {
        // With the changes made just before it.
        self.edits.flush();
        let (sink, store, id) = (self.sink.clone(), self.store.clone(), account.clone());
        let spawned = spawn("mail-export", move || {
            let mut progress = |messages| {
                sink.emit(Event::Exported {
                    account: account.clone(),
                    messages,
                    skipped: 0,
                    already: 0,
                    occurrences: 0,
                    replaced: 0,
                    folders_skipped: 0,
                    done: false,
                    error: None,
                })
            };
            let event = match crate::pst_export::export(&store, &account, &name, std::path::Path::new(&path), &follow_up, &mut progress) {
                Ok(done) => Event::Exported {
                    account,
                    messages: done.messages,
                    skipped: done.skipped,
                    already: done.already,
                    occurrences: done.occurrences,
                    replaced: done.pim_replaced,
                    folders_skipped: done.folders_skipped,
                    done: true,
                    error: None,
                },
                Err(e) => Event::Exported {
                    account,
                    messages: 0,
                    skipped: 0,
                    already: 0,
                    occurrences: 0,
                    replaced: 0,
                    folders_skipped: 0,
                    done: true,
                    error: Some(e),
                },
            };
            sink.emit(event);
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::Exported {
                account: id,
                messages: 0,
                skipped: 0,
                already: 0,
                occurrences: 0,
                replaced: 0,
                folders_skipped: 0,
                done: true,
                error: Some(format!("export: {e}")),
            });
        }
    }

    /// Archive old mail to a data file on a thread of its own.
    pub(super) fn archive_pst(
        &mut self,
        account: String,
        path: String,
        pick: crate::pst_export::Pick,
        follow_up: mailcraft_model::organize::FollowUpDays,
    ) {
        // With the changes made just before it.
        self.edits.flush();
        let (sink, store) = (self.sink.clone(), self.store.clone());
        let failed = |account: String, path: String, error: String| Event::Archived {
            account,
            path,
            messages: 0,
            archived: Vec::new(),
            skipped: 0,
            folders_skipped: 0,
            done: true,
            error: Some(error),
        };
        let (id, file) = (account.clone(), path.clone());
        let spawned = spawn("mail-archive", move || {
            let mut progress = |messages| {
                sink.emit(Event::Archived {
                    account: account.clone(),
                    path: path.clone(),
                    messages,
                    archived: Vec::new(),
                    skipped: 0,
                    folders_skipped: 0,
                    done: false,
                    error: None,
                })
            };
            let event = match crate::pst_export::archive(&store, &account, "Archive", std::path::Path::new(&path), &pick, &follow_up, &mut progress) {
                Ok(done) => Event::Archived {
                    account,
                    path,
                    messages: done.messages,
                    archived: done.archived,
                    skipped: done.skipped,
                    folders_skipped: done.folders_skipped,
                    done: true,
                    error: None,
                },
                Err(e) => failed(account, path, e),
            };
            sink.emit(event);
        });
        if let Err(e) = spawned {
            self.sink.emit(failed(id, file, format!("archive: {e}")));
        }
    }

    /// The releases MailCraft could update to, read on a thread of its own.
    pub(super) fn check_updates(&self) {
        let sink = self.sink.clone();
        let spawned = std::thread::Builder::new().name("mail-updates".into()).spawn(move || {
            let (releases, error) = match crate::updates::releases(&crate::updates::Feed::current()) {
                Ok(r) => (r, None),
                Err(e) => (Vec::new(), Some(e.to_string())),
            };
            sink.emit(Event::Releases { releases, error });
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::Releases { releases: Vec::new(), error: Some(e.to_string()) });
        }
    }

    /// The servers for an address being set up (autoconfiguration), looked for on a thread of
    /// its own.
    pub(super) fn discover(&self, email: String, rules: mailcraft_model::DiscoverRules) {
        let (sink, asked) = (self.sink.clone(), email.clone());
        let spawned = spawn("mail-discover", move || {
            let found = crate::autoconfig::discover_by(&email, &rules);
            let (config, source) = match found {
                Some(f) => (Some(Box::new(f.config)), f.source),
                None => (None, String::new()),
            };
            sink.emit(Event::Discovered { email, config, source });
        });
        if let Err(e) = spawned {
            // Nothing found: the user fills the servers in.
            log::warn!("autoconfiguration: {e}");
            self.sink.emit(Event::Discovered { email: asked, config: None, source: String::new() });
        }
    }

    /// The servers an account's mail service gives where its certificate is for them (issue
    /// #402), looked for on a thread of its own: the account's may be busy failing to connect.
    pub(super) fn find_provider_servers(
        &self,
        account: String,
        email: String,
        host: String,
        names: Vec<String>,
        rules: mailcraft_model::DiscoverRules,
    ) {
        let (sink, asked) = (self.sink.clone(), (account.clone(), host.clone()));
        let spawned = spawn("mail-provider", move || {
            let found = crate::autoconfig::provider_servers(&email, &names, &rules);
            sink.emit(Event::ProviderServers { account, host, imap: found.imap, pop: found.pop, smtp: found.smtp });
        });
        if let Err(e) = spawned {
            log::warn!("the mail service's servers: {e}");
            let (account, host) = asked;
            self.sink.emit(Event::ProviderServers { account, host, imap: None, pop: None, smtp: None });
        }
    }
}
