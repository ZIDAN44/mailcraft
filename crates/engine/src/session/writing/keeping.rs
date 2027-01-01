//! The session: messages being written kept as drafts, in Drafts and on this computer, and
//! those held while a server's save is on its way (#53).

use super::*;

mod earlier;

/// Messages held at most while their drafts are on the way to the server ([`Session::saving`]).
const MAX_SAVING: usize = 64;

/// Where messages being written with no account, or to be encrypted, are kept as MailCraft
/// closes, and the most.
const UNSENT_DOC: &str = "unsent.json";
const UNSENT_MAX: usize = 20;
/// The most `unsent.json` is written or read with (found in review: read whatever its size).
const UNSENT_BYTES: u64 = 128 << 20;

impl Session {
    /// Another message is shown in the reading pane: the message being written there (inline)
    /// makes way for it, as Outlook's does. Kept in Drafts when something was written in it,
    /// gone when nothing was. One being sent or in a window of its own stays; one that can't be
    /// kept in Drafts is set aside in a window instead, never lost.
    pub(crate) fn make_way_for_reading(&mut self) {
        let Some(written) = self.compose.as_ref().filter(|c| !c.window && !c.sending).map(|c| self.written(c)) else { return };
        if !written {
            self.compose = None;
            return;
        }
        if let Err(e) = self.save_draft() {
            if let Some(mut c) = self.compose.take() {
                c.window = true;
                self.composes.push(c);
            }
            self.notice(e.to_string(), true);
            return;
        }
        self.let_go_saved();
    }

    /// The message being written goes, its draft just saved. A server account's save has only
    /// begun: the message is held, out of sight, until the server or this computer keeps the
    /// draft, so it can come back if neither can (#53).
    pub(crate) fn let_go_saved(&mut self) {
        let Some(c) = self.compose.take() else { return };
        if self.account(&c.account).is_some_and(|a| !a.is_local()) {
            if self.saving.len() >= MAX_SAVING {
                // A front end that never answers: the oldest is kept on this computer instead.
                let gone = self.saving.remove(0);
                log::warn!("{}: a draft's save went unanswered; it's kept on this computer", gone.account);
                self.keep_held_one(&gone, false);
            }
            self.saving.push(c);
        }
    }

    /// A draft's save is done ([`Event::DraftSaved`]): the message held for it goes, or, when
    /// neither the server nor this computer could keep the draft, comes back in a window of its
    /// own to go on with, saying why (#53). With another save of it still on the way, it waits
    /// for that one's end: the message is still that draft (its Message-ID), and the last save
    /// says how it went (found in review: the first said done, the next save, or the draft kept
    /// on close, was made a new draft, and Drafts had two). A message saved on its own (#327)
    /// says it was saved beside Save draft, not in a notice; that it couldn't be, once.
    pub(crate) fn draft_saved(&mut self, account: &str, message_id: &str, error: Option<String>) {
        let now = self.clock.now;
        let id = mailcraft_model::thread::norm_id(message_id);
        let same = |c: &Compose| c.account == account && mailcraft_model::thread::norm_id(&c.draft_id) == id;
        // No Message-ID read from it: the account's oldest, as its drafts are saved in turn.
        let at = if id.is_empty() { self.saving.iter().position(|c| c.account == account) } else { self.saving.iter().position(same) };
        // A save's answer, never a keep's ([`Session::draft_kept`]: found in review, a keep refused
        // as MailCraft closed was answered as a save, and counted off a save still on the way).
        // Held until its last save on the way is said done.
        let held_last = at.and_then(|i| self.saving.get_mut(i)).is_some_and(|c| {
            c.saves = c.saves.saturating_sub(1);
            c.saves == 0
        });
        let held = at.filter(|_| held_last).map(|i| self.saving.remove(i));
        // The message still open whose save this was: on its way no more, once it was the last.
        let mut was_on_its_way = false;
        // Its saves on the way were all made on its own; and their failure was said before.
        let (mut quiet, mut said) = (false, false);
        // The message open whose last save on the way this was; and the message open, as it is.
        let mut last_open: Option<Compose> = None;
        let mut open_now: Option<Compose> = None;
        // This save was on its way before a newer version was refused and kept here.
        let mut older = false;
        for c in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|c| same(c)) {
            if c.refused_with > 0 {
                c.refused_with -= 1;
                older = true;
            }
            was_on_its_way |= c.saves > 0 || c.on_its_way.is_some();
            c.saves = c.saves.saturating_sub(1);
            let last = c.saves == 0;
            if open_now.is_none() {
                open_now = Some(c.clone());
            }
            if last && last_open.is_none() {
                last_open = Some(c.clone());
            }
            if last {
                c.on_its_way = None;
                quiet = std::mem::take(&mut c.autosave.quiet);
                if quiet && error.is_some() {
                    said = std::mem::replace(&mut c.autosave.failed, true);
                }
            }
            match &error {
                // Saved as it was then: edited back to that, it's what Drafts has (asked nothing).
                None if last => {
                    if let Some(saved) = c.saved_as.take() {
                        c.made = Some(saved);
                    }
                    (c.saved_at, c.autosave.failed) = (Some(now), false);
                    c.unlisted = true;
                }
                // An earlier version saved: Drafts has that one until the last gets there, as
                // the list doesn't show yet.
                None => c.unlisted = true,
                // Not saved after all: the message open is something written again, asked about
                // (as the last save would have it, if that one gets there).
                Some(_) if last => (c.made, c.saved_as, c.unlisted) = (None, None, false),
                Some(_) => c.made = None,
            }
        }
        // To be encrypted: kept on this computer while the server has no copy of it encrypted
        // (GHSA-8cfv-w723-3rmf), and no longer once it has: a save that went before a newer
        // version was refused leaves that one kept. A refusal keeps the message as it is now,
        // whichever save it was of, an earlier one still on its way (found in review: refused
        // before an earlier save was done, the newer version wasn't kept, and that save's end
        // said it was saved).
        let mut error = error;
        match &error {
            // Saved: nothing of it is kept here any more, to be encrypted or not (found in
            // review: one whose encryption was turned off stayed, and opened at every start).
            None if older => {}
            None => {
                if let Some(c) = held.clone().or(last_open) {
                    self.drop_from_unsent(&c);
                    for o in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|o| same(o)) {
                        o.unsealed_here = false;
                    }
                }
            }
            Some(_) => {
                if let Some(c) = held.clone().or(open_now).filter(|c| self.kept_here(c)) {
                    if let Err(e) = self.keep_in_unsent(std::slice::from_ref(&c)) {
                        log::warn!("{UNSENT_DOC}: {e}");
                        // Not said to be kept: it isn't.
                        error = Some(mailcraft_model::DRAFT_NOT_KEPT.into());
                    }
                    for o in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|o| same(o)) {
                        (o.made, o.saved_as, o.unsealed_here) = (None, None, true);
                        // The saves still on their way are of an earlier version.
                        o.refused_with = o.saves;
                    }
                }
            }
        }
        // Where the draft went, said next by the network layer, follows how it was saved.
        if quiet && held.is_none() {
            self.quiet_saves.insert(account.to_string());
        } else {
            self.quiet_saves.remove(account);
        }
        if at.is_some() && held.is_none() {
            return;
        }
        let Some(e) = error else {
            // Said once it's there, not before (#53): closed with its changes kept, or saved with
            // Save and still open.
            if held.is_some() {
                self.notice("Saved in Drafts", false);
            } else if was_on_its_way && !quiet {
                self.notice("Draft saved", false);
            }
            return;
        };
        match held {
            Some(mut c) => {
                c.made = None;
                c.window = true;
                c.unsealed_here = self.kept_here(&c);
                c.reopened = true;
                self.composes.push(c);
                self.notice(format!("The draft couldn't be kept: {e}. The message is open again, so nothing is lost."), true);
            }
            // Saved on its own every few minutes: said once, until a save keeps it.
            None if said => log::info!("{account}: a draft saved on its own wasn't kept: {e}"),
            None => self.notice(format!("The draft couldn't be kept: {e}"), true),
        }
    }

    /// `account`'s `folder` read again ([`Event::FolderChanged`]): in its Drafts, the copies of
    /// the messages being written whose saves are done are found in its list again.
    pub(crate) fn drafts_listed(&mut self, account: &str, folder: &str) {
        if !self.account(account).and_then(|a| a.folder(FolderRole::Drafts)).is_some_and(|f| f.path == folder) {
            return;
        }
        for c in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|c| c.account == account && c.saves == 0) {
            c.unlisted = false;
        }
    }

    /// Save the message being written to Drafts.
    pub fn save_draft(&mut self) -> CmdResult {
        self.save_draft_as(false)
    }

    /// [`Session::save_draft`], `quiet` when it's saved on its own (#327): said beside Save draft
    /// alone, not in a notice.
    pub(crate) fn save_draft_as(&mut self, quiet: bool) -> CmdResult {
        let c = self.compose.clone().ok_or_else(|| CmdError::Disabled("nothing to save".into()))?;
        let (raw, folder, mid) = self.draft_bytes(&c)?;
        if self.account(&c.account).is_none_or(AccountState::is_local) {
            // The new copy first: the earlier one goes only once this one is kept.
            let key = self.file_locally(&c.account, &folder, &raw, false)?;
            if let Some(old) = self.saved_copy(&c) {
                self.apply_op(&c.account.clone(), Op::Expunge { keys: vec![old] });
            }
            if let Some(cm) = self.compose.as_mut() {
                cm.draft = Some(key);
                cm.draft_id = mid;
            }
        } else {
            let replaces = self.saved_copy(&c);
            let job = match self.draft_job(&c, raw.clone(), folder.clone(), replaces.clone(), false) {
                Ok(job) => job,
                // Not saved on the server: kept on this computer at once, as a draft would be,
                // so a crash or a power cut loses nothing (found in review).
                Err(e) => return Err(self.kept_unsealed(&c, &mid, e)),
            };
            self.jobs.push(job);
            if let Some(cm) = self.compose.as_mut() {
                // The server gives the new copy its place; the old one is replaced by the
                // worker, and the new one found by its Message-ID when it's saved again.
                cm.draft = None;
                cm.draft_id = mid;
                cm.on_its_way = Some((raw, folder, replaces));
                // Its copy found by its Message-ID until Drafts is listed after it.
                cm.unlisted = true;
                // Quiet while every save of it on the way is.
                cm.autosave.quiet = quiet && (cm.saves == 0 || cm.autosave.quiet);
                cm.saves = cm.saves.saturating_add(1);
                // As saved, once the server has it: edited back to that, it's what Drafts has.
                cm.saved_as = Some(cm.as_now());
            }
            // Said saved once the server has it ([`Session::draft_saved`]).
            return Ok(serde_json::json!({ "saved": c.id }));
        }
        // As saved: edited back to that, it's what Drafts has (asked nothing).
        let now = self.clock.now;
        if let Some(cm) = self.compose.as_mut() {
            cm.mark_made();
            (cm.saved_at, cm.autosave.failed) = (Some(now), false);
        }
        if !quiet {
            self.notice("Draft saved", false);
        }
        Ok(serde_json::json!({ "saved": c.id }))
    }

    /// Every message being written with something in it, kept as a draft as MailCraft closes:
    /// on this computer at once, and in Drafts on the server at the next connection. How many.
    /// Those whose drafts are still on the way to the server too ([`Session::keep_held`]). What
    /// couldn't be kept is said.
    pub fn keep_drafts(&mut self) -> usize {
        match self.keep_all() {
            Ok(n) => n,
            Err(e) => {
                self.notice(e.to_string(), true);
                0
            }
        }
    }

    /// [`Session::keep_drafts`], an error when a message kept on this computer couldn't be: the
    /// window closes only once they're kept (found in review: it closed whatever, and they were
    /// lost).
    pub fn keep_all(&mut self) -> Result<usize, CmdError> {
        let written: Vec<Compose> = self.all_composes().filter(|c| self.written(c) && !c.sending).cloned().collect();
        // Those of no account (theirs was removed, and there's none to send from): kept apart,
        // to be written on when MailCraft opens again. With no Drafts folder to go to, they
        // were let go as it closed. So are those to be encrypted ([`Session::kept_here`]).
        let (homeless, written): (Vec<Compose>, Vec<Compose>) =
            written.into_iter().partition(|c| self.account(&c.account).is_none() || self.kept_here(c));
        let kept = written.iter().filter(|c| self.keep_draft(c, true)).count();
        // Those held for their save kept too, whatever became of those kept here; the first error
        // said (found in the ninth review: at the last panic, one `unsent.json` couldn't take
        // left the held ones unkept, and they were lost).
        let here = self.keep_unsent(homeless, true);
        let held = self.keep_held();
        let out = match (here, held) {
            (Ok(here), Ok(held)) => Ok(kept + here + held),
            (Err(e), _) | (Ok(_), Err(e)) => Err(e),
        };
        if out.is_err() {
            self.close_failed();
        }
        out
    }

    /// The close doesn't go on: what was handed out to be kept isn't the close's any more, and a
    /// refusal of it later holds no other close (found in the ninth review: the next one was
    /// cancelled once for it; in the tenth, the window's own close, keeping only those held,
    /// still was).
    fn close_failed(&mut self) {
        for (_, at_close) in &mut self.sealing {
            *at_close = false;
        }
    }

    /// Whether `c`, closing, is kept as it is on this computer rather than as a draft for the
    /// server: a server account's message to be encrypted. Its draft is encrypted to the
    /// account's own certificate or key first, which may not be there as MailCraft closes (a
    /// smart card taken out), and is never filed as it is; the message is written on when
    /// MailCraft opens again, its next save encrypted. A POP account's drafts never leave this
    /// computer: kept as any draft.
    pub fn kept_here(&self, c: &Compose) -> bool {
        self.to_seal(c) && self.account(&c.account).is_some_and(|a| !a.is_local() && a.config.pop.is_none())
    }

    /// Whether `c`'s draft is to be encrypted: the message is, or it's to nobody yet while its
    /// encryption follows its recipients (found in review: saved on its own before it had any, it
    /// went to the server in plain text). Once it has some who can't all receive encrypted mail, it
    /// goes in plain text, and so does its draft (docs/gaps.md).
    pub(crate) fn to_seal(&self, c: &Compose) -> bool {
        if c.encrypt_auto { matches!(self.work_out_reach(c), Reach::NoOne | Reach::Everyone(_)) } else { c.encrypt }
    }

    /// Whether `c`'s encryption follows its recipients, and it has none yet: its encrypted draft
    /// says so ([`mime::Draft::follows_recipients`]), to follow them still once it's opened again.
    pub(crate) fn to_nobody_yet(&self, c: &Compose) -> bool {
        c.encrypt_auto && self.work_out_reach(c) == Reach::NoOne
    }

    /// Whether a message to be encrypted is open that the server has no copy of, kept on this
    /// computer alone ([`Compose::unsealed_here`]): the browser asks before its page goes.
    pub fn unsealed_open(&self) -> bool {
        self.all_composes().any(|c| c.unsealed_here)
    }

    /// The draft of `c` (Message-ID `mid`) the server refused for want of encryption (`e`): the
    /// message is kept on this computer at once, as it is, and stays open. The error said, with
    /// why it isn't kept here either when it couldn't be.
    fn kept_unsealed(&mut self, c: &Compose, mid: &str, e: CmdError) -> CmdError {
        let mut kept = c.clone();
        kept.draft_id = mid.to_string();
        let here = self.keep_in_unsent(std::slice::from_ref(&kept));
        if let Some(cm) = self.compose.as_mut().filter(|cm| cm.id == c.id) {
            cm.draft_id = mid.to_string();
            // The server has no copy of it, kept here or not: the browser asks before its page
            // goes either way (found in review: kept nowhere, it didn't).
            cm.unsealed_here = true;
            // The saves still on the way are of an older version.
            cm.refused_with = if here.is_ok() { cm.saves } else { 0 };
        }
        match here {
            Ok(()) => e,
            Err(why) => {
                log::warn!("{UNSENT_DOC}: {why}");
                CmdError::Failed(mailcraft_model::DRAFT_NOT_KEPT.into())
            }
        }
    }

    /// Messages being written that have no account, or are to be encrypted, kept as they are on
    /// this computer (`unsent.json`). Those to be encrypted are also filed in Drafts encrypted
    /// when they can be: the same draft (its Message-ID), so its next save replaces it there. How
    /// many.
    fn keep_unsent(&mut self, homeless: Vec<Compose>, at_close: bool) -> Result<usize, CmdError> {
        if homeless.is_empty() {
            return Ok(0);
        }
        let count = homeless.len();
        let mut kept = Vec::with_capacity(count);
        for mut c in homeless {
            // To be encrypted, with a certificate or key to encrypt it with: filed encrypted,
            // and kept here as it is only if that's refused (found in review: kept here in plain
            // text at every quit, the encrypted copy filed too).
            if self.account(&c.account).is_some() && self.kept_here(&c) && !self.draft_refused(&c) {
                // As it is now, not as a save still on its way had it (found in review: what was
                // written since was lost); in that save's place, as `keep_draft` keeps one.
                let draft = self.draft_bytes(&c).ok().map(|(raw, folder, mid)| {
                    let replaces = c.on_its_way.as_ref().and_then(|(_, _, r)| r.clone()).or_else(|| self.saved_copy(&c));
                    (raw, folder, replaces, mid)
                });
                if let Some((raw, folder, replaces, mid)) = draft {
                    // The message open is that draft too: kept again, it's in the same place.
                    for open in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|o| o.id == c.id) {
                        open.draft_id.clone_from(&mid);
                    }
                    c.draft_id = mid;
                    if let Ok(job) = self.draft_job(&c, raw, folder, replaces, true) {
                        self.jobs.push(job);
                        self.sealing.push((c, at_close));
                        continue;
                    }
                }
            }
            // To be encrypted and never saved: given its Message-ID now, which its first save
            // keeps, so that save takes it out of `unsent.json` (found in review: kept by its
            // number here, it stayed, and opened again at every start).
            if self.kept_here(&c) && mailcraft_model::thread::norm_id(&c.draft_id).is_empty() {
                let email = self.account(&c.account).map(|a| a.config.sender(&c.from).email).unwrap_or_default();
                let mid = mime::new_message_id(&email, self.clock.now, self.random());
                for open in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|o| o.id == c.id) {
                    open.draft_id.clone_from(&mid);
                }
                c.draft_id = mid;
            }
            kept.push(c);
        }
        if !kept.is_empty() {
            self.keep_in_unsent(&kept).map_err(|e| CmdError::Failed(format!("A message being written couldn't be kept: {e}")))?;
        }
        Ok(count)
    }

    /// A message handed out to be kept as a draft ([`Session::sealing`]), the save of Message-ID
    /// `id` said done (`error`: why not). Kept, what this computer kept of it as it is goes (found
    /// in review: an older version kept there opened at the next start, and its save replaced
    /// the newer draft). Not kept, it's kept on this computer as it is when it's to be encrypted
    /// (a POP account's too, whose drafts never leave this computer: found in review, it was
    /// lost), unless it's still open (then kept as any refused save is); otherwise, or kept
    /// nowhere, it comes back open, and as MailCraft closes the window doesn't close. Whether it
    /// was one, and handed out as MailCraft closes.
    fn sealed_on_close(&mut self, account: &str, id: &str, error: Option<&str>) -> Option<bool> {
        let at = self.sealing.iter().position(|(c, _)| c.account == account && mailcraft_model::thread::norm_id(&c.draft_id) == id)?;
        let (c, at_close) = self.sealing.remove(at);
        if error.is_none() {
            self.drop_from_unsent(&c);
            return Some(at_close);
        }
        // Open, and kept here as any refused save of it is: the caller's.
        let open = self.all_composes().any(|o| o.id == c.id);
        if open && self.kept_here(&c) {
            return Some(at_close);
        }
        let kept = self.to_seal(&c) && self.keep_in_unsent(std::slice::from_ref(&c)).map_err(|e| log::warn!("{UNSENT_DOC}: {e}")).is_ok();
        if !kept {
            if !open {
                let here = self.kept_here(&c);
                self.composes.push(Compose { window: true, made: None, saved_as: None, unsealed_here: here, reopened: true, ..c });
            }
            self.unkept_on_close |= at_close;
        }
        Some(at_close)
    }

    /// A draft kept on this computer as MailCraft closes ([`Job::KeepDraft`]), its Message-ID
    /// `message_id`, said kept or not (`error`). Kept, a message to be encrypted is no longer
    /// kept here as it is: its encrypted copy is (found in review: it stayed in `unsent.json`,
    /// and opened at every start beside its copy in Drafts). Not kept, the message is kept here as
    /// it is when it's to be encrypted, and otherwise the window stays open, the message in it
    /// (found in review: it closed, and the draft was lost).
    pub(crate) fn draft_kept(&mut self, account: &str, message_id: &str, error: Option<String>) {
        let id = mailcraft_model::thread::norm_id(message_id);
        let same = |c: &Compose| c.account == account && !id.is_empty() && mailcraft_model::thread::norm_id(&c.draft_id) == id;
        // Open before it's brought back, if it is: one brought back is said so already.
        let open: Vec<Compose> = self.all_composes().filter(|c| same(c)).cloned().collect();
        // Sent or thrown away since it was handed out (the close didn't go through): kept or not,
        // there's nothing to keep of it ([`Session::gone_for_good`]; found in the thirty-seventh
        // review: not kept, it was written to `unsent.json` as it is, and opened at the next
        // start). Taken back by Undo Send, it's open, and kept as any open message is.
        let sent = self.sealing.iter().position(|(c, _)| c.sending && same(c)).map(|at| self.sealing.remove(at));
        if sent.is_some() && open.is_empty() {
            return;
        }
        let handed = sent.map(|(_, at_close)| at_close).or_else(|| self.sealed_on_close(account, &id, error.as_deref()));
        match error {
            None => {
                for c in &open {
                    self.drop_from_unsent(c);
                }
                for o in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|o| same(o)) {
                    o.unsealed_here = false;
                }
            }
            Some(e) => {
                // One not handed out to be kept, and not open: the window stays open to say so.
                // One kept outside a close (a save long unanswered) never holds the next close
                // (found in review: it did, once).
                let mut stays = open.is_empty() && handed.is_none();
                let mut here = Vec::new();
                // Those to be kept here as any refused save is; the rest, handed out to be kept, were
                // seen to as it was ([`Session::sealed_on_close`]).
                for c in &open {
                    if !self.kept_here(c) {
                        stays |= handed.is_none();
                    } else if self.keep_in_unsent(std::slice::from_ref(c)).is_ok() {
                        here.push(c.id);
                    } else {
                        stays |= handed != Some(false);
                    }
                }
                for o in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|o| here.contains(&o.id)) {
                    o.unsealed_here = true;
                }
                self.unkept_on_close |= stays;
                self.notice(format!("The draft couldn't be kept: {e}"), true);
            }
        }
    }

    /// Whether a message to be encrypted, handed out to be filed as MailCraft closes, was refused
    /// and couldn't be kept here either since this was last asked: it's open again, and the
    /// window stays open to say so.
    pub fn take_unkept_on_close(&mut self) -> bool {
        std::mem::take(&mut self.unkept_on_close)
    }

    /// Messages sent, thrown away or gone with their account: one handed out to be kept as a close
    /// that didn't go through began isn't to come back from that ([`Session::draft_kept`]). Marked
    /// until word of it comes, so that word isn't taken for another's.
    pub(crate) fn gone_for_good(&mut self, gone: impl Fn(&Compose) -> bool) {
        self.sealing.iter_mut().filter(|(c, _)| gone(c)).for_each(|(c, _)| c.sending = true);
    }

    /// The messages of `account` handed out to be kept, taken from those waiting for word of it, to
    /// be put back once the account has moved to Microsoft Graph: they go on (found in the
    /// thirty-ninth review: one closed into Drafts was lost). What they were on its old server goes,
    /// as of those open: their saved copy, the message answered and any save on its way.
    pub(crate) fn sealing_along(&mut self, account: &str) -> Vec<(Compose, bool)> {
        let mut along: Vec<(Compose, bool)> = self.sealing.extract_if(.., |(c, _)| c.account == account).collect();
        for (c, _) in &mut along {
            (c.draft, c.source, c.on_its_way, c.saves, c.saved_as) = (None, None, None, 0, None);
            (c.saved_at, c.autosave, c.unlisted) = (None, crate::session::AutoSave::default(), false);
        }
        along
    }

    /// What's kept on this computer of a message open goes once it's no longer to be encrypted
    /// from a server account ([`Session::kept_here`]): its encryption turned off, or written from
    /// a POP account (found in review: it stayed, opened at every start and filled the file).
    pub(crate) fn unsent_follows(&mut self) {
        let gone: Vec<Compose> = self.all_composes().filter(|c| c.unsealed_here && !self.kept_here(c)).cloned().collect();
        for c in gone {
            self.drop_from_unsent(&c);
            for o in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|o| o.id == c.id) {
                (o.unsealed_here, o.refused_with) = (false, 0);
            }
        }
    }

    /// The key a message is kept by in `unsent.json`: its draft's Message-ID, or, with none yet,
    /// its number here.
    fn unsent_key(c: &Compose) -> String {
        let id = mailcraft_model::thread::norm_id(&c.draft_id);
        if id.is_empty() { format!("#{}", c.id) } else { id }
    }

    /// What `unsent.json` holds. An error when it can't be read: never taken for none, which
    /// would write over what it holds.
    fn unsent_kept(&self) -> Result<Vec<Compose>, String> {
        let Some(store) = &self.store else { return Ok(Vec::new()) };
        store.load_doc_at_most(UNSENT_DOC, UNSENT_BYTES).map_err(|e| e.to_string())
    }

    /// `cs` kept in `unsent.json`, each in the place of what was kept of it before. An error,
    /// and nothing changed, when it can't be read or written, or would hold more than
    /// [`UNSENT_MAX`] (found in review: the newest were cut off, and counted kept).
    fn keep_in_unsent(&mut self, cs: &[Compose]) -> Result<(), String> {
        let Some(store) = self.store.clone() else { return Err("there is nowhere to keep it".into()) };
        let mut kept = self.unsent_kept()?;
        for c in cs {
            let key = Self::unsent_key(c);
            kept.retain(|k| Self::unsent_key(k) != key);
            kept.push(Self::as_kept(c));
        }
        if kept.len() > UNSENT_MAX {
            return Err(format!("this computer keeps {UNSENT_MAX} such messages at most"));
        }
        // No more than is read back.
        if serde_json::to_vec(&kept).map_or(0, |b| b.len() as u64) > UNSENT_BYTES {
            return Err(format!("this computer keeps such messages up to {} MB in all", UNSENT_BYTES >> 20));
        }
        store.save_doc(UNSENT_DOC, &kept).map_err(|e| e.to_string())
    }

    /// As many of `cs` as fit kept in `unsent.json`, in order: whether each was. One whose
    /// Message-ID is kept there already isn't: it would take that one's place.
    fn keep_those_that_fit(&mut self, cs: &[Compose]) -> Result<Vec<bool>, String> {
        let Some(store) = self.store.clone() else { return Err("there is nowhere to keep it".into()) };
        let mut kept = self.unsent_kept()?;
        let size = |c: &Compose| serde_json::to_vec(c).map_or(UNSENT_BYTES, |b| b.len() as u64 + 1);
        let mut bytes = kept.iter().map(size).fold(2, u64::saturating_add);
        let mut fit = Vec::with_capacity(cs.len());
        for c in cs {
            let c = Self::as_kept(c);
            let (key, with) = (Self::unsent_key(&c), bytes.saturating_add(size(&c)));
            let fits = kept.len() < UNSENT_MAX && with <= UNSENT_BYTES && !kept.iter().any(|k| Self::unsent_key(k) == key);
            if fits {
                bytes = with;
                kept.push(c);
            }
            fit.push(fits);
        }
        if fit.contains(&true) {
            store.save_doc(UNSENT_DOC, &kept).map_err(|e| e.to_string())?;
        }
        Ok(fit)
    }

    /// `c` as `unsent.json` has it: the message, not what this session does with it.
    pub(crate) fn as_kept(c: &Compose) -> Compose {
        Compose { sending: false, error: None, on_its_way: None, saves: 0, saved_as: None, unsealed_here: false, marked: true, ..c.clone() }
    }

    /// What this computer kept of `c` goes: its draft is in Drafts encrypted, or it was sent or
    /// thrown away. A file that can't be read is left as it is.
    pub(crate) fn drop_from_unsent(&mut self, c: &Compose) {
        let Some(store) = self.store.clone() else { return };
        let Ok(mut kept) = self.unsent_kept() else { return };
        let key = Self::unsent_key(c);
        let before = kept.len();
        kept.retain(|k| Self::unsent_key(k) != key);
        if kept.len() != before
            && let Err(e) = store.save_doc(UNSENT_DOC, &kept)
        {
            log::warn!("{UNSENT_DOC}: {e}");
        }
    }

    /// As MailCraft opens: the messages kept by [`Session::keep_drafts`] for want of an account,
    /// or to be encrypted, are being written again, from an account that can send when there is
    /// one. Those to be encrypted stay kept, as they are now, until each is saved encrypted, sent
    /// or thrown away: a crash before then loses none (found in review: the file was emptied as
    /// they opened). The others are kept again as MailCraft closes, as before, and not opened
    /// twice.
    pub(crate) fn restore_unsent(&mut self) {
        let Some(store) = self.store.clone() else { return };
        let kept: Vec<Compose> = match store.load_doc_at_most(UNSENT_DOC, UNSENT_BYTES) {
            Ok(k) => k,
            Err(e) => {
                log::warn!("{UNSENT_DOC}: {e}");
                return;
            }
        };
        if kept.is_empty() {
            return;
        }
        let mut restored = Vec::new();
        for c in kept.into_iter().take(UNSENT_MAX) {
            let id = self.fresh_id();
            let mut c = Compose { id, window: true, sending: false, reopened: true, ..c };
            c.unsealed_here = self.kept_here(&c);
            // One kept by a MailCraft before 0.47 has no marks where its tables and signature stand.
            if c.styles.table_runs().is_empty() && !c.tables.is_empty() {
                c.find_tables();
            }
            if !c.marked {
                c.find_signature();
            }
            restored.push(c);
        }
        let stay: Vec<Compose> = restored.iter().filter(|c| c.unsealed_here).cloned().collect();
        match store.save_doc(UNSENT_DOC, &stay) {
            Ok(()) => self.composes.extend(restored),
            // Still in the file: those kept for want of an account wait for the next start, or
            // they'd open now and again then (found in review). Those to be encrypted stay in
            // it anyway, kept by their Message-ID.
            Err(e) => {
                log::warn!("{UNSENT_DOC}: {e}");
                self.composes.extend(stay);
            }
        }
        self.move_to_sending_account();
    }

    /// What's kept on this computer of `account`'s messages ([`Session::keep_unsent_of`]).
    pub(crate) fn unsent_of(&self, account: &str) -> Vec<Compose> {
        self.unsent_kept().unwrap_or_default().into_iter().filter(|c| c.account == account).collect()
    }

    /// What was kept of an account's messages kept again as `account`'s, which it is now (found in
    /// review: moved to Microsoft Graph, a message still open whose draft was refused was kept no
    /// more, and a crash lost it).
    pub(crate) fn keep_unsent_of(&mut self, account: &str, kept: Vec<Compose>) {
        let kept: Vec<Compose> = kept.into_iter().map(|c| Compose { account: account.to_string(), ..c }).collect();
        if !kept.is_empty()
            && let Err(e) = self.keep_in_unsent(&kept)
        {
            log::warn!("{UNSENT_DOC}: {e}");
            self.notice(mailcraft_model::DRAFT_NOT_KEPT, true);
        }
    }

    /// An account removed: what's kept on this computer of its messages, to be encrypted or not,
    /// goes with it (found in review: kept as it is in `unsent.json`, and in the browser's
    /// storage). What's open stays open, written on from another account.
    pub(crate) fn drop_unsent_of(&mut self, account: &str) {
        let Some(store) = self.store.clone() else { return };
        let Ok(mut kept) = self.unsent_kept() else { return };
        let before = kept.len();
        kept.retain(|c| c.account != account);
        if kept.len() != before
            && let Err(e) = store.save_doc(UNSENT_DOC, &kept)
        {
            self.notice(format!("What this computer kept of the removed account's messages couldn't be removed: {e}"), true);
        }
    }

    /// The messages held while their drafts are on the way to the server ([`Session::saving`]),
    /// kept as drafts as MailCraft closes, however it closes (they were chosen to be kept): the
    /// save may never finish. How many.
    ///
    /// Those to be encrypted that this computer couldn't keep stay held, and it's an error: the
    /// window stays open (found in review: they were lost as it closed).
    pub fn keep_held(&mut self) -> Result<usize, CmdError> {
        let held = std::mem::take(&mut self.saving);
        let (here, held): (Vec<Compose>, Vec<Compose>) = held.into_iter().partition(|c| self.kept_here(c));
        let kept = held.iter().filter(|c| self.keep_held_one(c, true)).count();
        match self.keep_unsent(here.clone(), true) {
            Ok(n) => Ok(kept + n),
            Err(e) => {
                // Held again, but those handed out to be kept meanwhile: they're seen to as
                // that's answered (found in the tenth review: held twice).
                self.saving.extend(here.into_iter().filter(|c| !self.sealing.iter().any(|(s, _)| s.id == c.id)));
                self.close_failed();
                Err(e)
            }
        }
    }

    /// Keep a message held for its save as the very draft that went (its source, folder and the
    /// copy it replaces), so it and the save on the way are one draft, not two (#53).
    fn keep_held_one(&mut self, c: &Compose, at_close: bool) -> bool {
        if self.kept_here(c) {
            return match self.keep_unsent(vec![c.clone()], at_close) {
                Ok(n) => n > 0,
                Err(e) => {
                    self.notice(e.to_string(), true);
                    false
                }
            };
        }
        match c.on_its_way.clone() {
            Some((raw, folder, replaces)) => match self.draft_job(c, raw, folder, replaces, true) {
                Ok(job) => {
                    self.jobs.push(job);
                    self.sealing.push((c.clone(), at_close));
                    true
                }
                Err(e) => {
                    self.notice(e.to_string(), true);
                    false
                }
            },
            None => self.keep_draft(c, at_close),
        }
    }

    /// Keep `c` as a draft: on this computer at once, and in Drafts on the server at the next
    /// connection. Whether it was.
    fn keep_draft(&mut self, c: &Compose, at_close: bool) -> bool {
        let Ok((raw, folder, mid)) = self.draft_bytes(c) else { return false };
        if self.account(&c.account).is_none_or(AccountState::is_local) {
            let key = match self.file_locally(&c.account, &folder, &raw, false) {
                Ok(key) => key,
                Err(e) => {
                    self.notice(e.to_string(), true);
                    return false;
                }
            };
            if let Some(old) = self.saved_copy(c) {
                self.apply_op(&c.account.clone(), Op::Expunge { keys: vec![old] });
            }
            // The message open is that copy now: kept again (a close that didn't go through,
            // tried again), it replaces it rather than making another (found in review).
            for open in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|o| o.id == c.id) {
                (open.draft, open.draft_id) = (Some(key.clone()), mid.clone());
            }
        } else {
            // Its save on its way replaces a copy: so does this, kept in its place.
            let replaces = c.on_its_way.as_ref().and_then(|(_, _, r)| r.clone()).or_else(|| self.saved_copy(c));
            match self.draft_job(c, raw, folder, replaces, true) {
                Ok(job) => self.jobs.push(job),
                Err(e) => {
                    self.notice(e.to_string(), true);
                    return false;
                }
            }
            // The same draft (its Message-ID) when it's kept again: one copy in Drafts, not two.
            for open in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|o| o.id == c.id) {
                open.draft_id.clone_from(&mid);
            }
            // Remembered until it's said kept: brought back if it isn't (found in review: one held
            // for its save, not open, was lost; a POP account's to be encrypted too).
            self.sealing.push((Compose { draft_id: mid.clone(), ..c.clone() }, at_close));
        }
        true
    }

    /// The job filing `c`'s draft `raw` in `folder` on the server (`keep`: kept on this computer
    /// first, as MailCraft closes): encrypted to the account's own certificate first when the
    /// message is to be encrypted. One to be encrypted with nothing to encrypt it with is refused:
    /// it was filed as it is, in plain text, on the server the user encrypts against.
    fn draft_job(&self, c: &Compose, raw: Vec<u8>, folder: String, replaces: Option<MessageKey>, keep: bool) -> Result<Job, CmdError> {
        let config = self.account(&c.account).map(|a| a.config.clone());
        if self.draft_refused(c) {
            // Its key on its way, there's one: it's waited for (found in review).
            let why = if self.keys_coming.contains(&c.account) { mailcraft_model::DRAFT_KEY_NOT_READY } else { mailcraft_model::DRAFT_NO_KEY };
            return Err(CmdError::Failed(why.into()));
        }
        Ok(match config {
            Some(account) if self.seals_with_pgp(c) => {
                Job::Pgp { account, work: mailcraft_model::PgpWork::SealDraft { raw: mailcraft_model::Private(raw), folder, replaces, keep } }
            }
            Some(account) if self.to_seal(c) && self.identity(&c.account).is_some() => {
                Job::SealDraft { account, raw: mailcraft_model::Private(raw), folder, replaces, keep }
            }
            _ if keep => Job::KeepDraft { account: c.account.clone(), raw, folder, replaces },
            _ => Job::SaveDraft { account: c.account.clone(), raw, folder, replaces },
        })
    }

    /// Whether `c`'s draft would be refused here and now, before the server is asked: to be
    /// encrypted, with no certificate or OpenPGP key to encrypt it to (a POP account's drafts
    /// never leave this computer: kept as any draft). The close questions word Save by it.
    pub fn draft_refused(&self, c: &Compose) -> bool {
        let config = self.account(&c.account).map(|a| &a.config);
        self.to_seal(c) && !self.seals_with_pgp(c) && self.identity(&c.account).is_none() && config.is_none_or(|a| a.pop.is_none())
    }

    /// A message as a draft's source, the Drafts folder it goes in, and its Message-ID.
    pub(crate) fn draft_bytes(&mut self, c: &Compose) -> Result<(Vec<u8>, String, String), CmdError> {
        // Drafts may hold unfinished addresses: only the valid ones are kept.
        let d = self.draft_of(c, true)?;
        // A server account without one gets Drafts made where it's filed, as Outlook makes it.
        let account = self.account(&c.account);
        let folder = match account.and_then(|a| a.folder(FolderRole::Drafts)) {
            Some(f) => f.path.clone(),
            None if account.is_some_and(|a| !a.is_local()) => "Drafts".to_string(),
            None => return Err(CmdError::Failed("this account has no Drafts folder".into())),
        };
        // While its save is on its way, kept as the same draft (its Message-ID), so the server ends
        // up with one copy of it, the newer (#53). So too once saved with no copy of it known on
        // the server: kept on this computer (offline, or the server out of reach), or not listed
        // yet, it's found and replaced by its Message-ID (found with #327: each save offline
        // was another draft, and the next connection filed them all in Drafts). And while it's
        // kept on this computer unsealed, its saves refused: kept there in its own place (found
        // in the seventh review: each refused save of a draft with a copy in Drafts was another).
        let server = account.is_some_and(|a| !a.is_local());
        let same = c.on_its_way.is_some() || c.unsealed_here || (server && self.saved_copy(c).is_none());
        let (raw, _, mid) = match Some(c.draft_id.clone()).filter(|id| same && !id.is_empty()) {
            Some(id) => self.compose_bytes_as(c, &d, id)?,
            None => self.compose_bytes_with_id(c, &d)?,
        };
        // Its follow-up kept with the draft, in MailCraft's own data (issue #297).
        self.keep_draft_follow_up(c, &mid);
        Ok((raw, folder, mid))
    }

    /// File a message in a local account's folder; returns its key. A folder that can't be read,
    /// or a source that can't be kept, changes nothing: the folder was saved as if empty (its
    /// mail gone), or listed a message that had no source.
    pub(crate) fn file_locally(&mut self, account: &str, folder: &str, raw: &[u8], seen: bool) -> Result<MessageKey, CmdError> {
        let store = self.store.clone().ok_or_else(|| CmdError::Failed("there is nowhere to keep it".into()))?;
        let failed = |e: mailcraft_store::StoreError| CmdError::Failed(format!("The message couldn't be kept in {folder}: {e}"));
        let flags = mailcraft_model::Flags { seen, draft: !seen, ..Default::default() };
        let mut filing = Filing::new(&store, account, folder).map_err(failed)?;
        let key = Self::file_raw(&mut filing, raw.to_vec(), flags, self.clock.now).map_err(failed)?;
        filing.finish().map_err(failed)?;
        self.reload_folder(account, folder);
        self.recount_local(account, Some(&[folder.to_string()]));
        self.refresh_list();
        Ok(key)
    }
}
