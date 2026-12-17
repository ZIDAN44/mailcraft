//! An account's worker: sending (on a second connection when it's free), the copy in Sent Items, and the Outbox.

use super::*;

/// Said when a sent message's copy has nowhere to go.
const NO_SENT: &str = "sent, but no copy was saved: the server has no Sent Items folder, and one couldn't be made";
/// Said, with why, when a sent message's copy couldn't be saved.
const NOT_SAVED: &str = "sent, but no copy was saved in Sent Items";

impl Worker {
    /// Say a sent message's copy couldn't be kept in Sent Items, and why.
    fn sent_copy_not_kept(&self, error: String) {
        self.sink.emit(Event::SentCopyNotKept { account: self.id(), error });
    }

    /// The account's second connection: sends mail and reads or changes the automatic replies,
    /// whatever the main connection is doing. It connects when there's something to do, and lets
    /// go of an idle connection after a while.
    pub(crate) fn run_quick(mut self, rx: Receiver<Job>) {
        let mut waiting: VecDeque<Job> = VecDeque::new();
        loop {
            if waiting.is_empty() {
                match rx.recv_timeout(QUICK_IDLE) {
                    Ok(j) => waiting.push_back(j),
                    Err(RecvTimeoutError::Timeout) => {
                        self.let_go();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            while let Ok(j) = rx.try_recv() {
                waiting.push_back(j);
            }
            // A message just opened goes ahead of the whole of one opened before (issue #24).
            let whole_only = |k: &MessageKey| self.whole_only.lock().is_ok_and(|w| w.contains(k));
            let next = waiting.iter().position(|j| matches!(j, Job::FetchBody { key } if !whole_only(key))).unwrap_or(0);
            let Some(job) = waiting.remove(next) else { continue };
            self.fresh_token();
            match job {
                j @ Job::Send { .. } => self.send_quick(j),
                j @ (Job::GetVacation { .. } | Job::SetVacation { .. }) => self.handle(j),
                // The whole of a message whose text the main connection gave first; or one opened
                // while the main connection was busy, its text first when that's quicker.
                Job::FetchBody { key } => {
                    if self.whole_only.lock().is_ok_and(|mut w| w.remove(&key)) {
                        self.fetch_for_main(key);
                    } else if self.fetch_opened(key.clone()) {
                        if let Ok(mut w) = self.whole_only.lock() {
                            w.insert(key.clone());
                        }
                        waiting.push_back(Job::FetchBody { key });
                    }
                }
                // Anything else belongs to the main connection.
                other => {
                    if let Some(m) = &self.main {
                        let _ = m.send(other);
                    }
                }
            }
        }
        self.let_go();
    }

    /// Close an idle connection (servers drop them anyway).
    pub(crate) fn let_go(&mut self) {
        if let Some(Conn::Imap(c)) = self.conn.as_mut() {
            c.logout();
        }
        self.conn = None;
    }

    /// Send on the second connection. Sent: a copy filed in Sent Items (IMAP), and the main
    /// connection told to look there. Not sent for now (offline, asked to wait): handed to the
    /// main connection, which keeps it in the Outbox; refused: said.
    pub(crate) fn send_quick(&mut self, job: Job) {
        let Job::Send { id, raw, from, recipients, sent_folder, .. } = &job else { return };
        let going = self.sending_one();
        match self.deliver(raw, from, recipients, sent_folder.as_deref()) {
            Ok(()) => {
                self.transfer_ended(Transfer { done: 1, ..going }, None);
                log::info!("{}: message {id} sent to {} recipient(s)", self.acc.id, recipients.len());
                self.sink.emit(Event::Sent { account: self.id(), id: *id });
                self.file_sent_quick(*id, raw, from, sent_folder.clone());
            }
            Err(e) if e.is_retryable() => {
                log::info!("{}: sending on the second connection: {e}; left to the main one", self.acc.id);
                self.conn = None;
                if let Some(m) = &self.main
                    && m.send(job.clone()).is_err()
                {
                    self.sink.emit(Event::SendFailed { account: self.id(), id: *id, error: e.to_string() });
                }
            }
            Err(e) => {
                if e.is_fatal() {
                    self.conn = None;
                }
                self.transfer_ended(going, Some(e.to_string()));
                self.sink.emit(Event::SendFailed { account: self.id(), id: *id, error: e.to_string() });
            }
        }
    }

    /// Gmail files sent mail itself.
    fn files_itself(&self) -> bool {
        mailcraft_model::files_sent_mail_itself(&self.acc.smtp.host)
    }

    /// The folder a sent message's copy goes in: the one it was sent with, else the account's
    /// Sent Items. An IMAP account with none gets one, as Thunderbird, Evolution and Outlook make
    /// one (issue #19: sent mail was kept nowhere, and nothing said so): `Sent`, or `INBOX.Sent`
    /// on a server that keeps every folder in the Inbox. Connects to make it.
    pub(crate) fn sent_folder(&mut self, given: Option<String>) -> Result<Option<String>> {
        if let Some(f) = given.or_else(|| self.folders.iter().find(|f| f.role == FolderRole::Sent).map(|f| f.path.clone())) {
            return Ok(Some(f));
        }
        if self.acc.is_api() || self.files_itself() {
            return Ok(None);
        }
        self.role_folder(FolderRole::Sent, "Sent")
    }

    /// File `raw` in `folder`, as listed the account's folder of `role` (Sent Items, Drafts). One
    /// the server says isn't there and may be made (`NO [TRYCREATE]`, RFC 3501 §6.3.11) was
    /// deleted or renamed there since it was listed (by another client, or a test server started
    /// afresh): the folders are listed again, and the role's folder, wherever it is now, takes it.
    /// Only when there is none is the folder made again. Where it went, and whether it was made
    /// (the folders are then to be listed again).
    pub(crate) fn file_in(&mut self, folder: &str, role: FolderRole, flags: &str, raw: &[u8]) -> Result<(String, bool)> {
        match self.client()?.append(folder, flags, raw) {
            Ok(_) => return Ok((folder.to_string(), false)),
            Err(NetError::NoFolder(m)) => log::info!("{}: {folder} isn't on the server ({m}); its folders are listed again", self.acc.id),
            Err(e) => return Err(e),
        }
        // Only a folder that was the role's moves with it: one listed with the role, or, not
        // listed, named as the role's (not one chosen by its name, as a Sent folder can be).
        let was_role = self.folders.iter().find(|f| f.path == folder).map_or_else(|| FolderRole::from_name(folder, None) == role, |f| f.role == role);
        // Quietly on the second connection: the account's status is the main one's.
        self.relist_as(self.main.is_some());
        let moved = self.folders.iter().find(|f| was_role && f.role == role && f.selectable && f.path != folder).map(|f| f.path.clone());
        let (to, made) = match moved {
            Some(to) => (to, false),
            None => {
                self.client()?.create(folder)?;
                (folder.to_string(), true)
            }
        };
        self.client()?.append(&to, flags, raw)?;
        Ok((to, made))
    }

    /// The account's folder for `role` (Sent Items, Drafts) on an IMAP server that lists none:
    /// one there by its name without the role (another client's), else one made, `name` or
    /// `INBOX.name` on a server that keeps every folder in the Inbox, and the folders listed
    /// again. Connects to make it.
    pub(crate) fn role_folder(&mut self, role: FolderRole, name: &str) -> Result<Option<String>> {
        if let Some(f) = self.folders.iter().find(|f| f.role == role) {
            return Ok(Some(f.path.clone()));
        }
        if self.conn.is_none() {
            self.connect()?;
        }
        if !matches!(self.conn, Some(Conn::Imap(_))) {
            return Ok(None);
        }
        // A folder there by the name, without the role (another client's, unflagged): that one.
        if let Some(f) = self.folders.iter_mut().find(|f| f.role == FolderRole::Other && FolderRole::from_name(&f.path, f.delimiter) == role) {
            f.role = role;
            let path = f.path.clone();
            self.publish_folders();
            return Ok(Some(path));
        }
        let delimiter = self
            .folders
            .iter()
            .find(|f| f.role == FolderRole::Inbox)
            .and_then(|f| f.delimiter)
            .or_else(|| self.folders.iter().find_map(|f| f.delimiter));
        let others: Vec<&Folder> = self.folders.iter().filter(|f| !f.path.eq_ignore_ascii_case("INBOX")).collect();
        let in_inbox = delimiter
            .map(|d| format!("INBOX{d}"))
            .filter(|p| !others.is_empty() && others.iter().all(|f| f.path.to_ascii_uppercase().starts_with(p.as_str())));
        let mut names = Vec::new();
        if let Some(p) = &in_inbox {
            names.push(format!("{p}{name}"));
        }
        names.push(name.to_string());
        if let (None, Some(d)) = (&in_inbox, delimiter) {
            names.push(format!("INBOX{d}{name}"));
        }
        for name in names {
            match self.client()?.create(&name) {
                Ok(()) => {
                    log::info!("{}: no {role:?} folder on the server; made {name}", self.acc.id);
                    // The folders listed again, not this connection's list with the new one put
                    // in: that list may be from before the account's other connection made one
                    // (Sent Items, as a message went), and said, it took that one out of the
                    // account's folders until they were listed again (found on Dovecot: Drafts
                    // made for a draft, and the account had no Sent folder for a moment).
                    let second = self.main.is_some();
                    let listed = self.relist_as(second);
                    let unlisted = !self.folders.iter().any(|f| f.role == role);
                    if unlisted {
                        // Not listed yet, or not listed at all: known here as made.
                        self.folders.retain(|f| f.path != name);
                        self.folders.push(Folder { account: self.id(), path: name.clone(), delimiter, role, selectable: true, ..Default::default() });
                        sort_folders(&mut self.folders);
                    }
                    // A list that couldn't be read again isn't said: the one here may be old.
                    if listed && (second || unlisted) {
                        self.publish_folders();
                    }
                    return Ok(self.folders.iter().find(|f| f.role == role).map(|f| f.path.clone()).or(Some(name)));
                }
                // Not allowed there (a server that keeps folders in the Inbox): the next name.
                Err(NetError::No(m)) => log::info!("{}: making {name}: {m}", self.acc.id),
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    /// The Sent folder to read after a message went out `from`: a shared mailbox's own (where a
    /// server files the copy when it files it itself: Graph files it under `/users/{from}`),
    /// else `None` for the folders' own (the account's) to be picked.
    fn sent_folder_of(&self, from: &str) -> Option<String> {
        if !self.acc.is_api() {
            return None;
        }
        // The account's role-Sent folder isn't the shared mailbox's (that one has role `Other`
        // and its own role there, noted in [`Folder::mailbox_role`]); so the folders are gone
        // over all.
        self.folders
            .iter()
            .find(|f| f.mailbox_role == FolderRole::Sent && f.mailbox.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(from.trim())))
            .map(|f| f.path.clone())
    }

    /// A sent message's copy: Exchange, Graph and JMAP file it themselves; IMAP servers get one
    /// (not Gmail, which files its own). Then the main connection reads Sent Items, now and, where
    /// the server files it a moment later, again then.
    pub(crate) fn file_sent_quick(&mut self, id: u64, raw: &[u8], from: &str, sent_folder: Option<String>) {
        // What the main connection has listed since this one started.
        if let Ok(listed) = self.store.load_folders(&self.acc.id)
            && !listed.is_empty()
        {
            self.folders = listed;
        }
        let folder = if self.acc.is_api() || self.files_itself() {
            self.sent_folder_of(from).or(sent_folder).or_else(|| self.folders.iter().find(|f| f.role == FolderRole::Sent).map(|f| f.path.clone()))
        } else {
            match self.save_sent_copy(id, raw, sent_folder) {
                Ok(f) => f,
                Err(_) => {
                    self.conn = None;
                    return;
                }
            }
        };
        let Some(folder) = folder else { return };
        let Some(main) = self.main.clone() else { return };
        let job = Job::SyncFolder { account: self.id(), folder: folder.clone() };
        let _ = main.send(job.clone());
        if self.acc.is_api() {
            // Graph and Exchange file the copy a moment after taking the message. Not past this
            // connection's end: it would keep a stopped account's main thread waiting for it.
            let alive = Arc::downgrade(&self.alive);
            let _ = std::thread::Builder::new().name("sent-later".into()).spawn(move || {
                for wait in [SENT_SOON, SENT_LATER.saturating_sub(SENT_SOON)] {
                    let until = Instant::now() + wait;
                    while let Some(left) = until.checked_duration_since(Instant::now()).filter(|l| !l.is_zero()) {
                        if alive.upgrade().is_none() {
                            return;
                        }
                        std::thread::sleep(left.min(SENT_LATER_SLICE));
                    }
                    if main.send(job.clone()).is_err() {
                        return;
                    }
                }
            });
        }
    }

    /// Hand a message to the server: SMTP, or for JMAP accounts a submission (which also files
    /// the copy in Sent).
    /// An OAuth token the server refuses (SMTP's XOAUTH2, Graph's or EWS's 401) is renewed from the
    /// refresh token and the message tried once more.
    pub(crate) fn deliver(&mut self, raw: &[u8], from: &str, recipients: &[String], sent_folder: Option<&str>) -> Result<()> {
        match self.deliver_once(raw, from, recipients, sent_folder) {
            Err(NetError::Auth(m)) if self.acc.oauth.is_some() => {
                log::info!("{}: sending: token refused ({m}); refreshing it", self.acc.id);
                self.renew_token()?;
                self.deliver_once(raw, from, recipients, sent_folder)
            }
            r => r,
        }
    }

    fn deliver_once(&mut self, raw: &[u8], from: &str, recipients: &[String], sent_folder: Option<&str>) -> Result<()> {
        if self.acc.graph.is_some() {
            if self.conn.is_none() {
                self.connect()?;
            }
            let Some(Conn::Graph(c)) = &self.conn else { return Err(NetError::Closed("not connected".into())) };
            return crate::graph::send(c, raw, Some(from), recipients);
        }
        if self.acc.ews.is_some() {
            if self.conn.is_none() {
                self.connect()?;
            }
            let Some(Conn::Ews(c)) = &self.conn else { return Err(NetError::Closed("not connected".into())) };
            return crate::ews::send(c, raw, recipients);
        }
        if self.acc.jmap.is_some() {
            if self.conn.is_none() {
                self.connect()?;
            }
            let sent = sent_folder.map(str::to_string).or_else(|| self.folders.iter().find(|f| f.role == FolderRole::Sent).map(|f| f.path.clone()));
            let Some(Conn::Jmap(c)) = &self.conn else { return Err(NetError::Closed("not connected".into())) };
            return jmap::send(c, &self.jstate, sent.as_deref(), raw, from, recipients);
        }
        let (user, secret) = match self.acc.smtp_username.as_deref().map(str::trim).filter(|u| !u.is_empty() && self.acc.oauth.is_none()) {
            // The outgoing server's own sign-in (issue #3: its user name differs from the
            // incoming server's), with its own password.
            Some(u) => {
                let pw = self.creds.as_ref().and_then(|c| c.get_smtp(&self.acc)).ok_or_else(|| {
                    NetError::Auth(format!(
                        "the outgoing server's password for {u} isn't on this computer: enter it in the account's Server settings"
                    ))
                })?;
                (u.to_string(), pw)
            }
            None => (self.acc.login_name().to_string(), self.secret()?),
        };
        let sign_in = smtp::SignIn { user: &user, password: &secret, oauth: self.acc.oauth.is_some(), method: self.acc.smtp_sign_in };
        let sent = smtp::send_trusting(&self.acc.smtp, sign_in, from, recipients, raw, crate::stream::Trusted::of(&self.acc));
        sent.map_err(|e| match e {
            NetError::Auth(m) if self.acc.oauth.as_deref() == Some("microsoft") => NetError::Auth(microsoft_refusal(&m, &self.granted())),
            e => e,
        })
    }

    pub(crate) fn send(&mut self, id: u64, raw: &[u8], from: &str, recipients: &[String], sent_folder: Option<String>) {
        let going = self.sending_one();
        let sent = self.deliver(raw, from, recipients, sent_folder.as_deref());
        // Kept in the Outbox to go later, or refused: either way it didn't go now.
        self.transfer_ended(Transfer { done: u32::from(sent.is_ok()), ..going }, sent.as_ref().err().map(ToString::to_string));
        if let Err(e) = sent {
            if e.is_retryable() {
                self.keep_unsent(id, raw, from, recipients, sent_folder, &e);
            } else {
                self.sink.emit(Event::SendFailed { account: self.id(), id, error: e.to_string() });
            }
            return;
        }
        self.after_sent(id, raw, from, sent_folder);
    }

    /// A message that can't go now (offline, asked to wait, the connection stopping: `why`): kept
    /// in the Outbox and sent on reconnect. Its account removed since this worker started, its
    /// Outbox is gone, or another's: not sent.
    pub(crate) fn keep_unsent(&mut self, id: u64, raw: &[u8], from: &str, recipients: &[String], sent_folder: Option<String>, why: &NetError) {
        let item = OutboxItem {
            id,
            from: from.to_string(),
            recipients: recipients.to_vec(),
            sent_folder,
            queued: now(),
            attempts: 1,
            error: Some(why.to_string()),
            not_before: 0,
            refused: false,
        };
        let error = match self.store.while_kept(&self.acc.id, self.removals, || self.store.outbox_add(&self.acc.id, &item, raw)) {
            Some(Ok(())) => return self.sink.emit(Event::Queued { account: self.id(), id, error: why.to_string(), kind: why.failure() }),
            Some(Err(e)) => format!("{why} (and the Outbox couldn't keep it: {e})"),
            None => why.to_string(),
        };
        self.sink.emit(Event::SendFailed { account: self.id(), id, error });
    }

    /// Send what waits in the Outbox, oldest first. Stops at the first failure that may clear
    /// up later (still offline); a message refused for good stays, marked with the error.
    pub(crate) fn flush_outbox(&mut self) {
        self.store.outbox_sweep(&self.acc.id);
        let items = self.store.outbox(&self.acc.id);
        // Refused for good: waits for the user to edit or delete it; held back (Delay Delivery)
        // until its time, then dated when it goes.
        let (taken, account) = (self.outbox_taken.clone(), self.id());
        let key = |item: &OutboxItem| (account.clone(), item.id);
        let due = |item: &OutboxItem| !item.refused && item.not_before <= now();
        let total = u32::try_from(items.iter().filter(|i| due(i) && !lock(&taken).contains(&key(i))).count()).unwrap_or(u32::MAX);
        let mut going = Transfer { total, ..Transfer::working(TransferKind::Sending) };
        self.tell_transfer(going.clone());
        let mut pace = transfers::Pace::default();
        let mut refused = None;
        for mut item in items {
            if !due(&item) {
                continue;
            }
            if self.cancel_asked() || self.let_go_of() {
                break;
            }
            if pace.due() {
                self.tell_transfer(going.clone());
            }
            let Some(raw) = self.store.outbox_raw(&self.acc.id, item.id) else { continue };
            let raw = if item.not_before > 0 { mailcraft_mime::with_date(&raw, now()) } else { raw };
            // Sent already, or another connection's to send ([`OutboxTaken`]).
            if !lock(&taken).insert(key(&item)) {
                continue;
            }
            let sent = self.deliver(&raw, &item.from, &item.recipients, item.sent_folder.as_deref());
            match sent {
                Ok(()) => {
                    going.done = going.done.saturating_add(1);
                    let kept = self.store.outbox_remove(&self.acc.id, item.id).err();
                    let folder = item.sent_folder.take();
                    self.after_sent(item.id, &raw, &item.from, folder);
                    if let Some(e) = kept {
                        log::error!("{}: message {} sent, but it couldn't be taken out of the Outbox: {e}", self.acc.id, item.id);
                        let message = format!(
                            "a message was sent, but it couldn't be taken out of the Outbox ({e}): it isn't sent again while MailCraft runs; delete it there"
                        );
                        self.sink.emit(Event::Notice { account: self.id(), message });
                    }
                }
                Err(e) => {
                    let retry = e.is_retryable();
                    item.attempts = item.attempts.saturating_add(1);
                    item.error = Some(e.to_string());
                    item.refused = !retry;
                    // The account moved meanwhile: the Outbox is its new connection's.
                    let kept = self.store.while_kept(&self.acc.id, self.removals, || self.store.outbox_update(&self.acc.id, &item));
                    // Refused for good, and the Outbox not told: not tried again for nothing.
                    if retry || !matches!(kept, Some(Err(_))) {
                        lock(&taken).remove(&key(&item));
                    }
                    let Some(kept) = kept else { break };
                    if let Err(se) = kept {
                        log::warn!("{}: message {}: why it wasn't sent couldn't be kept in the Outbox: {se}", self.acc.id, item.id);
                    }
                    if retry {
                        self.transfer_ended(going, Some(e.to_string()));
                        self.sink.emit(Event::Queued { account: self.id(), id: item.id, error: e.to_string(), kind: e.failure() });
                        return;
                    }
                    refused = Some(e.to_string());
                    self.sink.emit(Event::SendFailed { account: self.id(), id: item.id, error: e.to_string() });
                }
            }
        }
        self.transfer_ended(going, refused);
    }

    /// A message went out: tell the engine and file a copy in Sent.
    pub(crate) fn after_sent(&mut self, id: u64, raw: &[u8], from: &str, sent_folder: Option<String>) {
        self.sink.emit(Event::Sent { account: self.id(), id });
        if self.acc.is_api() {
            // Filed when it was submitted. Sent from a shared mailbox, its Sent Items is read
            // (that's where the copy is filed), the account's own otherwise.
            let sent = self
                .sent_folder_of(from)
                .or(sent_folder)
                .or_else(|| self.folders.iter().find(|f| f.role == FolderRole::Sent).map(|f| f.path.clone()));
            if let Some(f) = sent.filter(|_| self.conn.is_some()) {
                self.sync_one(&f);
                // Graph and Exchange file the copy a moment later: look again then.
                if matches!(self.conn, Some(Conn::Graph(_) | Conn::Ews(_))) {
                    let now = Instant::now();
                    self.soon.retain(|(_, g)| *g != f);
                    self.soon.push((now + SENT_SOON, f.clone()));
                    self.soon.push((now + SENT_LATER, f));
                }
            }
            return;
        }
        // Gmail files sent mail itself; elsewhere keep a copy in Sent.
        if self.files_itself() {
            return;
        }
        if let Ok(Some(folder)) = self.save_sent_copy(id, raw, sent_folder) {
            self.sync_filed(&folder);
        }
    }

    /// Keep message `id`'s sent copy: in Sent Items on an IMAP server (one made when there's
    /// none, and the folders listed again), on this computer for POP. Connects when it isn't.
    /// Where it went; when it went nowhere, or failed to, that's said.
    fn save_sent_copy(&mut self, id: u64, raw: &[u8], sent_folder: Option<String>) -> Result<Option<String>> {
        let r = (|| -> Result<Option<(String, bool)>> {
            if self.conn.is_none() {
                self.connect()?;
            }
            // POP: Sent Items is on this computer.
            if let Some(Conn::Pop) = self.conn.as_ref() {
                let folder = sent_folder.unwrap_or_else(|| "Sent Items".into());
                let flags = mailcraft_model::Flags { seen: true, ..Default::default() };
                return crate::pop::file_locally(&self.store, &self.acc.id, &folder, raw, flags, now()).map(|_| Some((folder, false)));
            }
            let Some(folder) = self.sent_folder(sent_folder)? else { return Ok(None) };
            self.file_in(&folder, FolderRole::Sent, "\\Seen", raw).map(Some)
        })();
        match r {
            Ok(Some((folder, made))) => {
                log::info!("{}: message {id}'s sent copy saved in {folder}", self.acc.id);
                if made {
                    self.relist();
                }
                Ok(Some(folder))
            }
            Ok(None) => {
                self.sent_copy_not_kept(NO_SENT.to_string());
                Ok(None)
            }
            Err(e) => {
                self.sent_copy_not_kept(format!("{NOT_SAVED}: {e}"));
                Err(e)
            }
        }
    }
}

/// What Microsoft's refusal of a sign-in to send (`m`) says, for an account signed in with
/// Microsoft that was `granted` what it lists. An organisation that turned off signing in to send
/// over SMTP is said so first, in words the window knows ([`mailcraft_model::MICROSOFT_SMTP_CLOSED`],
/// issue #403), Microsoft's own after them; otherwise whether the sign-in covered sending.
fn microsoft_refusal(m: &str, granted: &str) -> String {
    if m.to_ascii_lowercase().contains("smtpclientauthentication is disabled") {
        return format!("{} ({m})", mailcraft_model::MICROSOFT_SMTP_CLOSED);
    }
    let why = if granted.is_empty() {
        String::new()
    } else if granted.to_ascii_lowercase().contains("smtp.send") {
        " (the sign-in includes sending: Microsoft's server refused it)".to_string()
    } else {
        format!(" (Microsoft's sign-in didn't include sending; it granted: {granted})")
    };
    format!("{m}{why}")
}

#[cfg(test)]
#[test]
fn an_organisation_that_turned_smtp_off_is_said_so() {
    let m = "sign-in failed: 535 5.7.139 Authentication unsuccessful, SmtpClientAuthentication is disabled for the Tenant. Visit https://aka.ms/smtp_auth_disabled for more information.";
    let said = microsoft_refusal(m, "https://outlook.office.com/SMTP.Send");
    assert!(said.starts_with(mailcraft_model::MICROSOFT_SMTP_CLOSED) && said.contains("5.7.139"), "{said}");
    // For the mailbox alone, in Microsoft's other words: the same.
    assert!(
        microsoft_refusal("535 5.7.139 SmtpClientAuthentication is disabled for the Mailbox.", "")
            .starts_with(mailcraft_model::MICROSOFT_SMTP_CLOSED)
    );
    // Any other refusal: whether the sign-in covered sending.
    let other = microsoft_refusal("535 5.7.3 Authentication unsuccessful", "https://outlook.office.com/SMTP.Send");
    assert_eq!(other, "535 5.7.3 Authentication unsuccessful (the sign-in includes sending: Microsoft's server refused it)");
    assert!(microsoft_refusal("535 no", "IMAP.AccessAsUser.All").contains("didn't include sending"));
}
