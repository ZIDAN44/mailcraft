//! MailCraft's own copies of a draft on an IMAP server. Each copy it files carries a random mark
//! of its own ([`COPY_HEADER`]), remembered with the draft's Message-ID before the copy goes, so
//! a later filing of the draft (kept on this computer as MailCraft closed while its save got there
//! too) replaces exactly that copy, even kept at another size than sent (a server that adds
//! headers). Another program's copy under the same Message-ID, built anew without the mark, stays.

use super::*;

use mailcraft_mime::COPY_HEADER;

/// The drafts MailCraft filed on an account's IMAP server, by Message-ID and the mark on the copy
/// ([`Worker::copies_of`]).
const FILED_DRAFTS: &str = "drafts-filed.json";
/// Drafts filed remembered, at most (the oldest forgotten).
const MAX_FILED: usize = 256;
/// How much of a copy's header is read for its mark, at most.
const MAX_HEADER: usize = 64 * 1024;

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
struct FiledDraft {
    message_id: String,
    /// The mark on its copy; none matches no copy.
    #[serde(default)]
    mark: String,
}

/// A new mark for a copy of a draft: 128 bits of the system's randomness, as hex; none without it.
pub(super) fn new_mark() -> Option<String> {
    let mut bits = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bits).ok()?;
    Some(crate::hex(&bits))
}

/// `raw` with `mark` on it, first in its header.
pub(super) fn marked(raw: &[u8], mark: &str) -> Vec<u8> {
    let line = format!("{COPY_HEADER}: {mark}\r\n");
    let mut out = Vec::with_capacity(raw.len().saturating_add(line.len()));
    out.extend_from_slice(line.as_bytes());
    out.extend_from_slice(raw);
    out
}

/// Whether a copy's header (`head`) carries one of `marks`.
fn has_mark(head: &[u8], marks: &[String]) -> bool {
    let end = mailcraft_mime::header_end(head).map_or(head.len(), |blank| blank.start).min(MAX_HEADER);
    mailcraft_mime::header_fields(head.get(..end).unwrap_or_default(), COPY_HEADER).any(|value| marks.iter().any(|m| !m.is_empty() && *m == value))
}

impl Worker {
    /// A draft filed on the server, its copy marked `mark`, remembered as MailCraft's own
    /// ([`Self::copies_of`]); not for an account removed since the worker started.
    pub(super) fn filed_draft(&self, message_id: &str, mark: &str) {
        if message_id.is_empty() || mark.is_empty() {
            return;
        }
        let kept = self.store.while_kept(&self.acc.id, self.removals, || {
            let _one_at_a_time = pending_file();
            // One that can't be read is left as it is: written over with just this one, the copies
            // remembered in it would be forgotten.
            let mut list: Vec<FiledDraft> = self.store.load_account_doc(&self.acc.id, FILED_DRAFTS)?;
            if list.len() >= MAX_FILED {
                list.remove(0);
            }
            list.push(FiledDraft { message_id: message_id.to_string(), mark: mark.to_string() });
            self.store.save_account_doc(&self.acc.id, FILED_DRAFTS, &list)
        });
        if let Some(Err(e)) = kept {
            log::info!("{}: a draft filed wasn't remembered: {e}", self.acc.id);
        }
    }

    /// MailCraft's own copies of a draft (its Message-ID) in `folder` on an IMAP server, as it
    /// filed them, but the copy the filing replaces (`but`), which goes as any replaced copy does:
    /// found by the header, then each one's Message-ID and mark read to be sure (a server's search
    /// may match the words of it, and another program may have saved the draft again with the
    /// same Message-ID, which stays). None where they can't be asked for (the folder gone, another
    /// kind of server).
    pub(super) fn copies_of(&mut self, folder: &str, message_id: &str, but: Option<&MessageKey>) -> Vec<MessageKey> {
        if message_id.is_empty() || !matches!(self.conn, Some(Conn::Imap(_))) {
            return Vec::new();
        }
        let marks: Vec<String> = self
            .store
            .load_account_doc::<Vec<FiledDraft>>(&self.acc.id, FILED_DRAFTS)
            .unwrap_or_default()
            .into_iter()
            .filter(|d| d.message_id == message_id && !d.mark.is_empty())
            .map(|d| d.mark)
            .collect();
        if marks.is_empty() {
            return Vec::new();
        }
        let account = self.id();
        let found = (|| -> Result<Vec<MessageKey>> {
            let c = self.client()?;
            let info = c.select(folder, false)?;
            let id = format!("<{message_id}>");
            let args =
                [crate::sync::SearchArg::Atom("HEADER".into()), crate::sync::SearchArg::Atom("Message-ID".into()), crate::sync::SearchArg::Str(id)];
            let uids: Vec<u32> = c.uid_search_args(&args)?.into_iter().take(16).collect();
            let fetched = c.uid_fetch(&crate::imap::uid_set(&uids), "BODY.PEEK[HEADER]", "")?;
            Ok(fetched
                .into_iter()
                .filter(|f| uids.contains(&f.uid) && f.header.as_deref().is_some_and(|h| written_message_id(h) == message_id && has_mark(h, &marks)))
                .map(|f| MessageKey { account: account.clone(), folder: folder.to_string(), validity: info.validity, uid: f.uid })
                .filter(|k| Some(k) != but)
                .collect())
        })();
        found.unwrap_or_else(|e| {
            log::info!("{account}: copies of a draft in {folder} weren't looked for: {e}");
            Vec::new()
        })
    }

    /// `op` takes drafts out of Drafts (sent, deleted or moved): MailCraft's own earlier copies of
    /// them that their saves could only mark deleted there ([`old_copies_gone`], a server without
    /// UIDPLUS), to remove once it's made ([`Self::remove_left`]); those of a draft that left
    /// before without them (the connection lost meanwhile) too ([`own_among`]).
    pub(crate) fn copies_left(&mut self, op: &Op) -> Vec<MessageKey> {
        let (Op::Expunge { keys } | Op::Move { keys, .. }) = op else { return Vec::new() };
        if !matches!(&self.conn, Some(Conn::Imap(c)) if !c.has("UIDPLUS")) {
            return Vec::new();
        }
        let drafts = self.folders.iter().find(|f| f.role == FolderRole::Drafts).map(|f| f.path.clone());
        let Some(folder) = drafts.filter(|d| keys.iter().any(|k| k.folder == *d)) else { return Vec::new() };
        let filed: Vec<FiledDraft> = self.store.load_account_doc(&self.acc.id, FILED_DRAFTS).unwrap_or_default();
        let account = self.id();
        let Some(Conn::Imap(c)) = self.conn.as_mut() else { return Vec::new() };
        if filed.is_empty() {
            return Vec::new();
        }
        let found = (|| -> Result<Vec<MessageKey>> {
            let info = c.select(&folder, false)?;
            let going: Vec<u32> = keys.iter().filter(|k| k.folder == folder && k.validity == info.validity).map(|k| k.uid).take(MAX_FILED).collect();
            if going.is_empty() {
                return Ok(Vec::new());
            }
            let set = crate::imap::uid_set(&going);
            // The newest, at most as many as are remembered.
            let mut deleted = c.others_deleted(&set)?;
            deleted.sort_unstable_by(|a, b| b.cmp(a));
            deleted.truncate(MAX_FILED);
            if deleted.is_empty() {
                return Ok(Vec::new());
            }
            let ids: Vec<String> = c
                .uid_fetch(&set, "BODY.PEEK[HEADER]", "")?
                .into_iter()
                .filter(|f| going.contains(&f.uid))
                .filter_map(|f| f.header.as_deref().map(written_message_id))
                .filter(|id| !id.is_empty())
                .collect();
            Ok(own_among(c, &deleted, &filed, &ids)?
                .into_iter()
                .map(|uid| MessageKey { account: account.clone(), folder: folder.clone(), validity: info.validity, uid })
                .collect())
        })();
        found.unwrap_or_else(|e| {
            log::info!("{account}: a draft's earlier copies in {folder} weren't looked for: {e}");
            Vec::new()
        })
    }

    /// What [`Self::copies_left`] found, removed now that the draft is out of Drafts. One that
    /// can't be stays marked deleted: the change it goes with is made.
    pub(crate) fn remove_left(&mut self, left: &[MessageKey]) {
        if left.is_empty() {
            return;
        }
        let account = self.id();
        if let Err(e) = self.client().and_then(|c| expunge_keys(c, left, None)) {
            log::info!("{account}: a draft's earlier copies are marked deleted, but still there: {e}");
        }
    }

    /// The copy a draft filed replaces, and MailCraft's own earlier copies of it (`own`), gone
    /// from the folder ([`old_copies_gone`]). Only the former's failure is the filing's: an
    /// earlier copy left is a copy too many, and filing the draft again would only add another.
    pub(super) fn remove_copies(&mut self, own: &[MessageKey], replaces: Option<MessageKey>, trash: Option<&str>) -> Result<()> {
        let account = self.id();
        let filed: Vec<FiledDraft> = self.store.load_account_doc(&self.acc.id, FILED_DRAFTS).unwrap_or_default();
        let c = self.client()?;
        if !own.is_empty()
            && let Err(e) = old_copies_gone(c, own, trash, &filed)
        {
            log::info!("{account}: an earlier copy of a draft stays: {e}");
        }
        match replaces {
            Some(old) => old_copies_gone(c, &[old], trash, &filed),
            None => Ok(()),
        }
    }
}

/// Which of `deleted` (messages of the folder open, marked deleted) are copies MailCraft replaced,
/// by the marks it remembers (`filed`): any copy of the drafts `going`, and of another draft any
/// but its newest, which may be the draft itself, crossed out in another program.
fn own_among<S: std::io::Read + std::io::Write>(c: &mut Client<S>, deleted: &[u32], filed: &[FiledDraft], going: &[String]) -> Result<Vec<u32>> {
    let own = |head: &[u8]| {
        let id = written_message_id(head);
        let mut marks: Vec<String> = filed.iter().filter(|d| d.message_id == id).map(|d| d.mark.clone()).collect();
        if !going.contains(&id) {
            marks.pop();
        }
        has_mark(head, &marks)
    };
    let heads = c.uid_fetch(&crate::imap::uid_set(deleted), "BODY.PEEK[HEADER]", "")?;
    Ok(heads.into_iter().filter(|f| deleted.contains(&f.uid) && f.header.as_deref().is_some_and(own)).map(|f| f.uid).collect())
}

/// Earlier copies of a draft gone from their folder: removed exactly with UIDPLUS's `UID EXPUNGE`.
/// Without it, a plain `EXPUNGE` removes whatever is marked deleted there (what another program
/// marks in the moment before it, too): sent when that's only copies MailCraft replaced. With another program's mail marked deleted there too, they
/// are only marked, which MailCraft doesn't show, and go with the draft ([`Worker::copies_left`]):
/// that mail has to be unmarked for the moment of an `EXPUNGE` ([`Client::expunge`]), and would
/// show again if the connection was lost just then, so not at every save, minutes apart. (Moving
/// each to Trash filled it with every version saved.)
fn old_copies_gone<S: std::io::Read + std::io::Write>(
    c: &mut Client<S>,
    keys: &[MessageKey],
    trash: Option<&str>,
    filed: &[FiledDraft],
) -> Result<()> {
    if c.has("UIDPLUS") {
        return expunge_keys(c, keys, trash);
    }
    by_folder(c, keys, |c, folder, set| {
        c.uid_store(set, true, Flag::Deleted.imap())?;
        // Marked, they're out of the way: what fails from here leaves them to go with the draft.
        let gone = (|| {
            let others = c.others_deleted(set)?;
            if others.is_empty() {
                return c.expunge(set);
            }
            // Copies left there by an older MailCraft, or a connection lost: they go along.
            if others.len() <= MAX_FILED && own_among(c, &others, filed, &[])?.len() == others.len() {
                return c.expunge(&format!("{set},{}", crate::imap::uid_set(&others)));
            }
            Ok(())
        })();
        if let Err(e) = gone {
            log::info!("{folder}: a draft's earlier copy is marked deleted, but still there: {e}");
        }
        Ok(())
    })
}
