//! A folder kept on this computer (an Outlook data file's, opened here), or all of its account's,
//! copied into another account with the folders in it (issue #583): the archive of years of
//! Outlook put in the mail account it's to live in.
//!
//! The folders are made as they're come to and the mail goes a batch at a time, the next once
//! the last is there: a server isn't handed 50,000 messages at once, what it's asked meanwhile
//! goes between them, and it can be stopped. A message that's in the folder already isn't put
//! there again, so a copy that stopped (the connection went, MailCraft closed) goes on when it's
//! asked for again.

use super::*;
use std::collections::VecDeque;

/// How many messages a server is handed at once: a few seconds' worth.
const BATCH: usize = 50;
/// How many go into a folder on this computer in one tick.
const BATCH_HERE: usize = 200;

/// A folder to fill: where its mail is, and where it goes.
#[derive(Clone, Debug)]
struct Step {
    from: String,
    /// The folder it goes in, made by an earlier step (`None`: the account's top).
    parent: Option<String>,
    name: String,
    to: String,
}

/// Folders being copied into another account.
#[derive(Clone, Debug)]
pub(crate) struct FolderCopy {
    from: String,
    to: String,
    /// What's copied, as it's called.
    name: String,
    steps: VecDeque<Step>,
    /// The folder being filled, and what's still to go in it.
    into: Option<String>,
    mail: VecDeque<SharedSummary>,
    /// How many of each message are in it already ([`told_by`]), for one on this computer (a
    /// server is asked): as many of those to copy are there from a copy that stopped.
    there: HashMap<String, usize>,
    /// How many of each Message-ID were handed to the server for this folder: a second message
    /// of the same one (what was sent, and what a mailing list sent back) is copied too.
    given: HashMap<String, usize>,
    /// The folders made for it that the network layer hasn't listed yet.
    made: HashSet<String>,
    /// Handed to the network layer, and not answered for yet.
    sent: HashSet<MessageKey>,
    done: usize,
    total: usize,
    failed: usize,
    /// Why the first of those failed.
    why: Option<String>,
}

/// How far a folder's copy into another account has come ([`Session::copying_folder`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderCopying<'a> {
    /// The folder, or the data file.
    pub name: &'a str,
    /// The account it goes to.
    pub to: &'a str,
    pub done: usize,
    pub total: usize,
}

impl Session {
    /// The folder being copied into another account, and how far it is.
    pub fn copying_folder(&self) -> Option<FolderCopying<'_>> {
        self.folder_copy.as_ref().map(|c| FolderCopying { name: &c.name, to: &c.to, done: c.done, total: c.total })
    }

    /// Whether `account`'s folders can be copied into another: kept here whole (a server's are
    /// kept in part, and the rest would be left out without a word), with another to take them.
    pub fn can_copy_folders(&self, account: &str) -> bool {
        self.takes_mail(account)
            && self.feeds_account() != Some(account)
            && self.account(account).is_some_and(|a| !a.config.is_calendar_only())
            && self.accounts_for_folders(account).next().is_some()
    }

    /// The accounts `account`'s folders can go to.
    pub fn accounts_for_folders<'a>(&'a self, account: &'a str) -> impl Iterator<Item = &'a AccountState> {
        self.mail_accounts().filter(move |a| a.config.id != account && !a.is_feeds() && !a.config.is_calendar_only())
    }

    /// Copy `folder` of `account` (`None`: all of its folders, in one named after it) with the
    /// folders in it into `parent` of the account `to` (`None`: its top).
    pub fn copy_folder(&mut self, account: &str, folder: Option<&str>, to: &str, parent: Option<&str>) -> CmdResult {
        if let Some(c) = &self.folder_copy {
            return Err(CmdError::Failed(format!("wait until {} is copied, or stop it", c.name)));
        }
        for a in [account, to] {
            if self.account(a).is_none() || !self.reaches(a) {
                return Err(CmdError::Params(format!("no account `{a}`")));
            }
            self.import_holds(a)?;
        }
        if account == to {
            return Err(CmdError::Params("choose another account: a folder is moved within its own".into()));
        }
        if !self.can_copy_folders(account) {
            return Err(CmdError::Params("only folders kept on this computer, as an Outlook data file's, can be copied to another account".into()));
        }
        if !self.accounts_for_folders(account).any(|a| a.config.id == to) {
            return Err(CmdError::Params(format!("`{to}` has no mail folders to copy into")));
        }
        if let Some(p) = parent
            && self.folder(to, p).is_none()
        {
            return Err(CmdError::Params(format!("no folder `{p}`")));
        }
        if parent.is_some() && self.delimiter(to).is_none() {
            return Err(CmdError::Params("this account has no folders in folders: copy it to the account itself".into()));
        }
        let top = match folder {
            Some(f) => Some(self.folder(account, f).ok_or_else(|| CmdError::Params(format!("no folder `{f}`")))?.clone()),
            None => None,
        };
        let title = self.account(account).map(|a| a.shown_name().to_string()).unwrap_or_default();
        let name = top.as_ref().map_or_else(|| title.clone(), Folder::display_name);
        let (steps, total) = self.steps_to_copy(account, top.as_ref(), to, parent, &title)?;
        if total == 0 {
            return Err(CmdError::Params(format!("there is no mail in {name}")));
        }
        self.folder_copy = Some(FolderCopy {
            from: account.into(),
            to: to.into(),
            name: name.clone(),
            steps,
            into: None,
            mail: VecDeque::new(),
            there: HashMap::new(),
            given: HashMap::new(),
            made: HashSet::new(),
            sent: HashSet::new(),
            done: 0,
            total,
            failed: 0,
            why: None,
        });
        Ok(serde_json::json!({ "copying": name, "messages": total }))
    }

    /// The folders to make and fill, each after the one it goes in, and how many messages are in
    /// them. One with no mail in it, nor in a folder of its own, is left out.
    fn steps_to_copy(
        &mut self,
        account: &str,
        top: Option<&Folder>,
        to: &str,
        parent: Option<&str>,
        title: &str,
    ) -> Result<(VecDeque<Step>, usize), CmdError> {
        let folders = self.account(account).map(|a| a.folders.clone()).unwrap_or_default();
        let d = folders.iter().find_map(|f| f.delimiter);
        let there = self.delimiter(to);
        let inside = |f: &Folder| top.is_none_or(|t| mailcraft_model::is_within(&f.path, &t.path, d));
        let mut from: Vec<(&Folder, usize)> = Vec::new();
        for f in folders.iter().filter(|f| f.path != OUTBOX && inside(f)) {
            let n = if f.selectable { self.folder_state(account, &f.path).messages.iter().filter(|m| !m.flags.deleted).count() } else { 0 };
            from.push((f, n));
        }
        from.sort_by_key(|(f, _)| f.path.matches(|c| Some(c) == d).count());
        let total = from.iter().map(|(_, n)| n).sum();
        let holds: Vec<&str> = from.iter().filter(|(_, n)| *n > 0).map(|(f, _)| f.path.as_str()).collect();
        let used = |f: &Folder| holds.iter().any(|h| mailcraft_model::is_within(h, &f.path, d));
        let mut steps = VecDeque::new();
        // An account with no folders in folders (POP's): side by side, each named after those
        // it's in too.
        if there.is_none() {
            for (f, _) in from.iter().filter(|(_, n)| *n > 0) {
                let above = folders.iter().filter(|a| inside(a) && a.path != f.path && mailcraft_model::is_within(&f.path, &a.path, d));
                let mut names: Vec<(usize, String)> = above.chain([*f]).map(|a| (a.depth(), a.display_name())).collect();
                names.sort_by_key(|(depth, _)| *depth);
                let names = top.is_none().then(|| title.to_string()).into_iter().chain(names.into_iter().map(|(_, n)| n));
                steps.push_back(self.step(to, None, None, f.path.clone(), &names.collect::<Vec<_>>().join(" - "), title)?);
            }
            return Ok((steps, total));
        }
        // Where each folder's copy is, by its own path.
        let mut made: HashMap<&str, String> = HashMap::new();
        let mut root = parent.map(str::to_string).or_else(|| self.top_parent(to));
        if top.is_none() {
            let step = self.step(to, root.as_deref(), there, String::new(), title, title)?;
            root = Some(step.to.clone());
            steps.push_back(step);
        }
        for (f, _) in from.iter().filter(|(f, _)| used(f)) {
            let above = d.and_then(|d| f.path.rsplit_once(d)).and_then(|(p, _)| made.get(p).cloned());
            let step = self.step(to, above.or_else(|| root.clone()).as_deref(), there, f.path.clone(), &f.display_name(), title)?;
            made.insert(f.path.as_str(), step.to.clone());
            steps.push_back(step);
        }
        Ok((steps, total))
    }

    /// A folder called `name` in `parent` of the account `to`. One of the account's own (its
    /// Inbox) isn't filled with an archive's: that one's name says the archive's (`title`) too.
    fn step(&self, to: &str, parent: Option<&str>, d: Option<char>, from: String, name: &str, title: &str) -> Result<Step, CmdError> {
        let usable = |name: &str| -> String {
            let name: String =
                name.chars().map(|c| if c.is_control() || Some(c) == d || matches!(c, '*' | '%' | '/' | '\\') { '-' } else { c }).collect();
            let name: String = name.trim().chars().take(150).collect();
            if matches!(name.as_str(), "" | "." | "..") { "-".into() } else { name }
        };
        let mut name = usable(name);
        let mut path = mailcraft_model::child_path(parent, d, &name).map_err(CmdError::Params)?;
        if path.eq_ignore_ascii_case("INBOX") || self.folder(to, &path).is_some_and(Folder::is_fixed) {
            name = usable(&format!("{name} ({title})"));
            path = mailcraft_model::child_path(parent, d, &name).map_err(CmdError::Params)?;
        }
        Ok(Step { from, parent: parent.map(str::to_string), name, to: path })
    }

    /// Stop copying a folder: what's there stays.
    pub fn stop_copying_folder(&mut self) -> CmdResult {
        let c = self.folder_copy.take().ok_or_else(|| CmdError::Disabled("no folder is being copied".into()))?;
        let were = if c.total == 1 { "message was" } else { "messages were" };
        self.notice(format!("Stopped copying {}: {} of {} {were} copied. Copy it again to go on.", c.name, c.done, c.total), false);
        Ok(serde_json::json!({ "copied": c.done, "messages": c.total }))
    }

    /// The next batch, once the last is there ([`Session::tick`]).
    pub(in crate::session) fn copy_folder_on(&mut self) {
        let Some(mut c) = self.folder_copy.take_if(|c| c.sent.is_empty()) else { return };
        match self.next_copies(&mut c) {
            Ok(true) => self.folder_copy = Some(c),
            Ok(false) => self.folder_copied(&c),
            Err(e) => self.folder_copy_stopped(&c, &e.to_string()),
        }
    }

    /// The next folder made or the next batch on its way. `false`: all of it is there.
    fn next_copies(&mut self, c: &mut FolderCopy) -> Result<bool, CmdError> {
        self.import_holds(&c.from)?;
        self.import_holds(&c.to)?;
        let here = self.takes_mail(&c.to);
        let Some(into) = c.into.clone().filter(|_| !c.mail.is_empty()) else {
            let Some(step) = c.steps.pop_front() else { return Ok(false) };
            if self.folder(&c.to, &step.to).is_none() {
                self.create_folder(&c.to, step.parent.as_deref(), &step.name)?;
                c.made.insert(step.to.clone());
            }
            if !step.from.is_empty() {
                // The oldest first, as they'd have come.
                c.mail = self.folder_state(&c.from, &step.from).messages.iter().rev().filter(|m| !m.flags.deleted).cloned().collect();
            }
            if here {
                let kept = self.folder_state(&c.to, &step.to);
                c.there.clear();
                for m in &kept.messages {
                    *c.there.entry(told_by(m)).or_default() += 1;
                }
            }
            c.given.clear();
            c.into = Some(step.to);
            return Ok(true);
        };
        if self.folder(&c.to, &into).is_none() {
            return Err(CmdError::Failed(format!("{} is gone from the account", mailcraft_model::utf7::decode(&into))));
        }
        if here {
            let batch: Vec<SharedSummary> = c.mail.drain(..c.mail.len().min(BATCH_HERE)).collect();
            return self.file_copies_here(c, &into, batch).map(|()| true);
        }
        // A server is asked whether it has each already, from a copy that stopped: the second
        // message of one id, whether it has two. Those go on their own.
        let nth = |given: &HashMap<String, usize>, m: &Summary| given.get(&m.message_id).map_or(1, |n| n.saturating_add(1));
        let unless = c.mail.front().map_or(1, |m| nth(&c.given, m));
        let mut batch: Vec<SharedSummary> = Vec::new();
        while batch.len() < BATCH
            && let Some(m) = c.mail.pop_front_if(|m| nth(&c.given, m) == unless)
        {
            if !m.message_id.is_empty() {
                c.given.insert(m.message_id.clone(), unless);
            }
            batch.push(m);
        }
        if batch.is_empty() {
            return Ok(true);
        }
        let mail: Vec<(MessageKey, mailcraft_model::Flags)> = batch.iter().map(|m| (m.key.clone(), m.flags.clone())).collect();
        c.sent = mail.iter().map(|(k, _)| k.clone()).collect();
        self.jobs.push(Job::FileCopies { account: c.to.clone(), folder: into, mail, moved: false, unless });
        Ok(true)
    }

    /// A batch into a folder on this computer.
    fn file_copies_here(&mut self, c: &mut FolderCopy, into: &str, batch: Vec<SharedSummary>) -> Result<(), CmdError> {
        let store = self.store.clone().ok_or_else(|| CmdError::Failed("there is nowhere to keep it".into()))?;
        let failed = |e: mailcraft_store::StoreError| CmdError::Failed(e.to_string());
        let mut filing = mailcraft_store::Filing::new(&store, &c.to, into).map_err(failed)?;
        let mut any = false;
        for m in batch {
            // There from a copy that stopped.
            if let Some(n) = c.there.get_mut(&told_by(&m)).filter(|n| **n > 0) {
                *n -= 1;
                c.done += 1;
                continue;
            }
            match self.body_raw(&m.key) {
                Some(raw) => {
                    Self::file_raw(&mut filing, raw, m.flags.clone(), m.date).map_err(failed)?;
                    c.done += 1;
                    any = true;
                }
                None => {
                    c.failed += 1;
                    c.why.get_or_insert_with(|| "it isn't downloaded".into());
                }
            }
        }
        if any {
            self.file_and_remove(&c.to, into, filing, Vec::new(), false)?;
        }
        Ok(())
    }

    /// The network layer's answer for a batch of these. `false`: it was for other mail.
    pub(super) fn folder_copies_filed(&mut self, account: &str, folder: &str, done: &[MessageKey], failed: &[(MessageKey, String)]) -> bool {
        let Some(c) = self.folder_copy.as_mut().filter(|c| c.to == account && c.into.as_deref() == Some(folder)) else {
            return false;
        };
        let mut ours = false;
        for k in done {
            if c.sent.remove(k) {
                ours = true;
                c.done += 1;
            }
        }
        for (k, why) in failed {
            if c.sent.remove(k) {
                ours = true;
                c.failed += 1;
                c.why.get_or_insert_with(|| why.clone());
            }
        }
        if !ours {
            return false;
        }
        // None of them went: the account isn't connected, or the folder takes none. The rest
        // wouldn't either.
        if c.sent.is_empty()
            && done.is_empty()
            && let Some((_, why)) = failed.first()
            && let Some(c) = self.folder_copy.take()
        {
            self.folder_copy_stopped(&c, why);
        }
        true
    }

    fn folder_copied(&mut self, c: &FolderCopy) {
        let to = self.account(&c.to).map(|a| a.shown_name().to_string()).unwrap_or_default();
        let what = if c.done == 1 { "1 message".to_string() } else { format!("{} messages", c.done) };
        match c.why.as_deref().filter(|_| c.failed > 0) {
            None => self.notice(format!("{} was copied to {to}: {what}", c.name), false),
            Some(why) => self.notice(format!("{} was copied to {to}: {what}, and {} couldn't be: {why}", c.name, c.failed), true),
        }
    }

    fn folder_copy_stopped(&mut self, c: &FolderCopy, why: &str) {
        let (why, messages) = (why.trim_end_matches('.'), if c.total == 1 { "message" } else { "messages" });
        let text = format!("Copying {} stopped at {} of {} {messages}: {why}. Copy it again to go on.", c.name, c.done, c.total);
        self.notice(text, true);
    }

    /// Whether the next batch can go now: nothing handed to a server is waited for. (Nothing else
    /// would have the window drawn, and the copy go on with it.)
    pub fn copies_on(&self) -> bool {
        self.folder_copy.as_ref().is_some_and(|c| c.sent.is_empty())
    }

    /// The account's folders are listed again (`folders`): those made for a copy that the
    /// listing, taken before them, doesn't have yet are kept. Its next folder is made at the next
    /// tick, before the one's listing comes, and the copy stopped as if they were gone.
    pub(in crate::session) fn keep_folders_made(&mut self, account: &str, folders: &mut Vec<Folder>) {
        let Some(c) = self.folder_copy.as_mut().filter(|c| c.to == account) else { return };
        c.made.retain(|path| !folders.iter().any(|f| f.path == *path));
        let made = c.made.clone();
        folders.extend(self.account(account).into_iter().flat_map(|a| &a.folders).filter(|f| made.contains(&f.path)).cloned());
    }

    /// An account is gone: nothing more is copied from it or to it.
    pub(super) fn forget_folder_copy(&mut self, account: &str) {
        self.folder_copy.take_if(|c| c.from == account || c.to == account);
    }
}

/// What tells a message in a folder on this computer: its Message-ID, or (one without) when it
/// came, from whom and its subject.
fn told_by(m: &Summary) -> String {
    if m.message_id.is_empty() { format!("{} {} {}", m.date, m.from.email, m.subject) } else { m.message_id.clone() }
}
