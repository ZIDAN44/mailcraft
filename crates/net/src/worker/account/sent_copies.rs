//! A sent message's copy on its way to Sent Items: kept on this computer until the server has it
//! (issue #617: some big messages went out, and their copies were nowhere). The copy goes over
//! the second connection, quiet for as long as the message itself took to send, which a server or
//! a router may have dropped meanwhile. One that didn't get there is put there over the main
//! connection, then again at later syncs, even once MailCraft was closed; and each time after the
//! first it's looked for there first, by its Message-ID, as a server that didn't answer may have
//! it all the same.

use mailcraft_model::{Flags, IncomingServer};
use mailcraft_store::SentCopy;

use super::*;

/// Said when a sent message's copy has nowhere to go.
const NO_SENT: &str = "sent, but no copy was saved: the server has no Sent Items folder, and one couldn't be made";
/// Why, when it's kept here for that.
const NO_FOLDER: &str = "the server has no Sent Items folder, and one couldn't be made";
/// Said, with why, when a sent message's copy couldn't be saved.
const NOT_SAVED: &str = "sent, but no copy was saved in Sent Items";
/// Said, with why, when it's kept here for now.
const NOT_YET: &str = "sent, but its copy isn't in Sent Items yet: it's kept on this computer, and put there once the server takes it";

/// How long after each failed try the next one is, in seconds; the last is for all after. The
/// second connection's is followed by the main one's, and that by one once it's connected again
/// (a network that goes takes both). Never given up: it's the only copy the user has.
const NEXT_TRY: [i64; 6] = [0, 0, 60, 600, 3600, 86_400];

fn next_try(tries: u32) -> i64 {
    let i = usize::try_from(tries).unwrap_or(usize::MAX).saturating_sub(1).min(NEXT_TRY.len().saturating_sub(1));
    NEXT_TRY.get(i).copied().unwrap_or(86_400)
}

impl Worker {
    /// Say a sent message's copy isn't in Sent Items, and why.
    fn sent_copy_not_kept(&self, error: String) {
        self.sink.emit(Event::SentCopyNotKept { account: self.id(), error });
    }

    /// Keep message `id`'s sent copy: in Sent Items on an IMAP server (one made when there's
    /// none, and the folders listed again), on this computer for POP. Connects when it isn't.
    /// Where it went. One that didn't get there is kept for [`Self::file_sent_copies`]; one that
    /// can't be is said.
    pub(super) fn save_sent_copy(&mut self, id: u64, raw: &[u8], sent_folder: Option<String>) -> Result<Option<String>> {
        // Its own number, not the message's: those start over each time MailCraft does.
        let copy = SentCopy { id: changes::hash_of(raw), folder: sent_folder, sent: now(), ..Default::default() };
        let filing = self.copy_on_its_way(copy.id);
        // A POP account's Sent Items is on this computer already.
        let here = matches!(self.acc.incoming_server(), IncomingServer::Pop(_));
        let kept = !here && filing.is_some() && self.while_mine(|s, a| s.sent_copy_add(a, &copy, raw));
        let r = self.copy_to_sent(raw, copy.folder.clone(), false);
        if let Ok(Some((folder, _))) = &r {
            log::info!("{}: message {id}'s sent copy saved in {folder}", self.acc.id);
        }
        self.copy_tried(copy, kept, r)
    }

    /// The copies of sent messages that didn't get to Sent Items, put there now: those whose time
    /// it is. (Main connection.)
    pub(crate) fn file_sent_copies(&mut self) {
        let ids: Vec<u64> = self.store.sent_copies(&self.acc.id).into_iter().map(|c| c.id).collect();
        let mut filed: Vec<String> = Vec::new();
        for id in ids {
            if self.cancel_asked() || self.let_go_of() {
                break;
            }
            // The second connection is putting it there now.
            let Some(_filing) = self.copy_on_its_way(id) else { continue };
            // Read again: it may have got there since.
            let Some(copy) = self.store.sent_copies(&self.acc.id).into_iter().find(|c| c.id == id) else { continue };
            if copy.not_before > now() {
                continue;
            }
            let Some(raw) = self.store.sent_copy_raw(&self.acc.id, id) else { continue };
            if self.connected_for_job().is_err() {
                break;
            }
            let r = self.copy_to_sent(&raw, copy.folder.clone(), true);
            match self.copy_tried(copy, true, r) {
                Ok(Some(folder)) if !filed.contains(&folder) => filed.push(folder),
                Err(e) if e.is_fatal() => {
                    self.failed(e);
                    break;
                }
                _ => {}
            }
        }
        for folder in filed {
            if self.conn.is_some() {
                self.sync_filed(&folder);
            }
        }
    }

    /// Send / Receive: those that wait for a later try go now.
    pub(crate) fn retry_sent_copies(&self) {
        for copy in self.store.sent_copies(&self.acc.id).into_iter().filter(|c| c.not_before > 0) {
            self.while_mine(|s, a| s.sent_copy_update(a, &SentCopy { not_before: 0, ..copy }));
        }
    }

    /// Put a sent message in Sent Items: where, and whether that folder was made for it. `again`:
    /// not when it's there already.
    fn copy_to_sent(&mut self, raw: &[u8], folder: Option<String>, again: bool) -> Result<Option<(String, bool)>> {
        if self.conn.is_none() {
            self.connect()?;
        }
        let read = Flags { seen: true, ..Default::default() };
        // POP: Sent Items is on this computer.
        if let Some(Conn::Pop) = self.conn.as_ref() {
            let folder = folder.unwrap_or_else(|| "Sent Items".into());
            return crate::pop::file_locally(&self.store, &self.acc.id, &folder, raw, read, now()).map(|_| Some((folder, false)));
        }
        let Some(folder) = self.sent_folder(folder)? else { return Ok(None) };
        // An account moved to a server that files what it sends, with a copy from before.
        if self.acc.is_api() {
            return self.put_once(&folder, raw, &read, None, 1).map(|_| Some((folder, false)));
        }
        if again && self.is_there(&folder, raw)? {
            return Ok(Some((folder, false)));
        }
        let filed = self.file_in(&folder, FolderRole::Sent, "\\Seen", raw)?;
        // One whose answer never came may have got there since it was looked for.
        if again {
            self.first_stays(&filed.0, "\\Seen", raw);
        }
        Ok(Some(filed))
    }

    /// What became of a try to put `copy` in Sent Items: there, it's kept here no more (`kept`:
    /// whether it was); not there, when it's tried next, said once it isn't only a connection
    /// that was lost.
    fn copy_tried(&mut self, mut copy: SentCopy, kept: bool, r: Result<Option<(String, bool)>>) -> Result<Option<String>> {
        // No folder for it: one kept here waits for one to be made, as it's nowhere else.
        let r = match r {
            Ok(None) if kept => Err(NetError::No(NO_FOLDER.into())),
            r => r,
        };
        match r {
            Ok(there) => {
                if kept {
                    self.while_mine(|s, a| s.sent_copy_remove(a, copy.id));
                }
                match there {
                    Some((folder, made)) => {
                        if made {
                            self.relist();
                        }
                        Ok(Some(folder))
                    }
                    None => {
                        self.sent_copy_not_kept(NO_SENT.to_string());
                        Ok(None)
                    }
                }
            }
            Err(e) if !kept => {
                self.sent_copy_not_kept(format!("{NOT_SAVED}: {e}"));
                Err(e)
            }
            Err(e) => {
                copy.tries = copy.tries.saturating_add(1);
                copy.not_before = now().saturating_add(next_try(copy.tries));
                // A server that didn't answer in time may be storing it still.
                if matches!(&e, NetError::Io(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock)) {
                    copy.not_before = copy.not_before.max(now().saturating_add(60));
                }
                log::warn!("{}: a sent message's copy isn't in Sent Items yet (try {}): {e}", self.acc.id, copy.tries);
                if !copy.said && (copy.tries > 2 || !e.is_retryable()) {
                    copy.said = true;
                    self.sent_copy_not_kept(format!("{NOT_YET} ({e})"));
                }
                self.while_mine(|s, a| s.sent_copy_update(a, &copy));
                Err(e)
            }
        }
    }

    /// Hold sent copy `id` while it's put in Sent Items; `None` when another connection is at it.
    fn copy_on_its_way(&self, id: u64) -> Option<changes::Filed> {
        // Apart from the drafts being filed: a sent message has its draft's Message-ID.
        changes::Filing::begin(&self.filing, &format!("{}\0sent", self.acc.id), id, "")
    }

    /// Write to this account's files, unless it was removed: whether that was done.
    fn while_mine(&self, write: impl FnOnce(&Store, &str) -> std::result::Result<(), mailcraft_store::StoreError>) -> bool {
        match self.store.while_kept(&self.acc.id, self.removals, || write(&self.store, &self.acc.id)) {
            Some(Ok(())) => true,
            Some(Err(e)) => {
                log::warn!("{}: a sent message's copy: {e}", self.acc.id);
                false
            }
            None => false,
        }
    }
}
