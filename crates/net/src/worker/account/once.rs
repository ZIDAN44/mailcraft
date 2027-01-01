//! A copy a rule makes, put in its folder once (issue #494): MailCraft on two computers runs the
//! same rules on the same mail, each without knowing of the other. What's in the folder is told
//! by its Message-ID, asked of the server just before the copy goes; and as both may ask before
//! either puts one, again after it:
//!
//! - IMAP numbers messages in the order they're put: the later of the two sees the other's, and
//!   takes its own out again.
//! - Exchange gives no order they came in, so it's the one made later, told by when each was made
//!   (then by its id), that is taken out by whoever put it. That one may be seen first: they're
//!   looked for once all are put, [`SEEN_AFTER`] later, when the other's, asked for before this
//!   one was there, is there too (looked for at once, both were left on grommunio).
//! - JMAP puts one only if nothing changed since it was asked (`ifInState`, RFC 8621 §4.8), and
//!   as Stalwart may still take two of the same moment, then as Exchange, by their blobs and ids.
//!
//! So of two, one stays; and only ever the copy just put here is taken out, never one that was
//! there or that someone put by hand. The two may order them differently (one over IMAP, the
//! other over JMAP), and each take its own out: so the folder is looked at again then, and the
//! copy put back when none is left. A server that can't be asked gets the copy as before.

use mailcraft_model::{Flag, Flags};

use super::remote::Conn;
use super::*;
use crate::sync::SearchArg;

/// How long another computer's copy may take to be seen from when it found none there.
const SEEN_AFTER: Duration = Duration::from_secs(1);

/// A message that's in the folder now.
#[derive(Default)]
pub(in crate::worker) struct There {
    /// The connection was lost once it was.
    pub lost: Option<NetError>,
    /// The copy put for it, to be looked at again ([`Worker::keep_first`]).
    pub made: Option<Made>,
}

/// A copy put on Exchange or a JMAP server: its Message-ID, and what the server calls it (its
/// id, and a JMAP one's blob).
pub(in crate::worker) struct Made {
    message_id: String,
    it: mailcraft_jmap::Made,
}

impl Worker {
    /// [`Conn::put`] unless the folder has the message already: `most` of it, as a folder copied
    /// whole may hold two of one Message-ID (issue #583). A second one isn't taken out again for
    /// the first.
    pub(in crate::worker) fn put_once(&mut self, folder: &str, raw: &[u8], flags: &Flags, date: Option<i64>, most: usize) -> Result<There> {
        let id = mailcraft_mime::written_message_id(raw);
        let told = tells(&id);
        let conn = self.conn.as_mut().ok_or_else(|| NetError::Closed("not connected".into()))?;
        if !told {
            return conn.put(&self.jstate, &self.store, &self.acc.id, folder, raw, flags, date).map(|()| There::default());
        }
        // A POP account's folders are on this computer.
        let here = |s: &Store| {
            s.load_folder(&self.acc.id, folder).is_ok_and(|f| f.messages.iter().filter(|m| !m.flags.deleted && m.message_id == id).count() >= most)
        };
        if matches!(conn, Conn::Pop) && here(&self.store) || there_already(conn, &self.jstate, folder, (&id, most))? {
            return Ok(There::default());
        }
        if most > 1 && !matches!(conn, Conn::Jmap(_)) {
            return conn.put(&self.jstate, &self.store, &self.acc.id, folder, raw, flags, date).map(|()| There::default());
        }
        // As [`Conn::put`] does, the id of what was made kept.
        let id_alone = |id: String| mailcraft_jmap::Made { id, blob: String::new() };
        let made = match conn {
            Conn::Jmap(c) => {
                crate::jmap::append_once(c, &self.jstate, folder, raw, &remote::jmap_keywords(flags), (&id, most))?.filter(|_| most == 1)
            }
            Conn::Ews(c) => Some(id_alone(c.create_marked(raw, self.jstate.mailbox(folder)?, flags.seen, flags.draft)?)),
            Conn::Graph(c) => Some(id_alone(crate::graph::append(c, &self.jstate, folder, raw)?)),
            Conn::Imap(_) | Conn::Pop => {
                conn.put(&self.jstate, &self.store, &self.acc.id, folder, raw, flags, date)?;
                let Conn::Imap(c) = conn else { return Ok(There::default()) };
                match after_another(c, folder, &id) {
                    // Taken out: from here on it's there only once one is seen to be.
                    Ok(Some(mine)) => {
                        take_out(c, mine)?;
                        c.select(folder, true)?;
                        if of_id(c, &id)?.is_empty() {
                            conn.put(&self.jstate, &self.store, &self.acc.id, folder, raw, flags, date)?;
                        }
                    }
                    Ok(None) => {}
                    // The copy is there: that looking for another's failed doesn't undo that.
                    Err(e) => return Ok(There { lost: self.not_looked(e), made: None }),
                }
                return Ok(There::default());
            }
        };
        Ok(There { lost: None, made: made.map(|it| Made { message_id: id, it }) })
    }

    /// Whether the folder has message `raw` already, by its Message-ID.
    pub(super) fn is_there(&mut self, folder: &str, raw: &[u8]) -> Result<bool> {
        let id = mailcraft_mime::written_message_id(raw);
        let conn = self.conn.as_mut().ok_or_else(|| NetError::Closed("not connected".into()))?;
        if !tells(&id) {
            return Ok(false);
        }
        there_already(conn, &self.jstate, folder, (&id, 1))
    }

    /// The copy of `raw` just put in the folder over IMAP is taken out again when one of its
    /// Message-ID was there before it. What goes wrong in it leaves two, which loses nothing.
    pub(super) fn first_stays(&mut self, folder: &str, flags: &str, raw: &[u8]) {
        let id = mailcraft_mime::written_message_id(raw);
        let Some(Conn::Imap(c)) = self.conn.as_mut().filter(|_| tells(&id)) else { return };
        let looked = after_another(c, folder, &id).and_then(|mine| {
            let Some(mine) = mine else { return Ok(()) };
            take_out(c, mine)?;
            c.select(folder, true)?;
            if of_id(c, &id)?.is_empty() { c.append(folder, flags, raw).map(|_| ()) } else { Ok(()) }
        });
        if let Err(e) = looked {
            log::info!("{}: another copy of a message in {folder} wasn't looked for: {e}", self.acc.id);
        }
    }

    /// Of copies just put in the folder, those another computer put an earlier one of are taken
    /// out again. What became of those that aren't there after all (`not_made`: why, for each),
    /// and the connection's error, when it was lost.
    pub(in crate::worker) fn keep_first(
        &mut self,
        folder: &str,
        made: Vec<(MessageKey, Flags, Made)>,
        not_made: &mut Vec<(MessageKey, String)>,
    ) -> Option<NetError> {
        if made.is_empty() {
            return None;
        }
        std::thread::sleep(SEEN_AFTER);
        for (key, flags, m) in made {
            match self.one_stays(folder, &m) {
                Ok(true) => {}
                // Each took its own out: this one's goes back.
                Ok(false) => {
                    let Some(raw) = self.store.read_body(&key) else { continue };
                    if let Err(e) = self.put(folder, &raw, &flags, None) {
                        not_made.push((key, e.to_string()));
                        if e.is_fatal() {
                            return Some(e);
                        }
                    }
                }
                Err(e) => {
                    if let Some(lost) = self.not_looked(e) {
                        return Some(lost);
                    }
                }
            }
        }
        None
    }

    /// Take the copy out when another comes before it: whether one is there then. (An error: it
    /// wasn't looked for, so this one's is.)
    fn one_stays(&mut self, folder: &str, m: &Made) -> Result<bool> {
        let (id, mine) = (m.message_id.as_str(), m.it.id.as_str());
        let there = |found: Result<Vec<(String, String)>>| Ok(found.is_ok_and(|f| !f.is_empty()));
        match self.conn.as_mut() {
            Some(Conn::Jmap(c)) => crate::jmap::keep_first(c, &self.jstate, folder, id, &m.it),
            Some(Conn::Ews(c)) => {
                let f = self.jstate.mailbox(folder)?;
                if !is_later(&c.of_message_id(f, id)?, mine) {
                    return Ok(true);
                }
                // Refused, it's there still.
                let _ = c.remove_item(f, mine);
                there(c.of_message_id(f, id))
            }
            Some(Conn::Graph(c)) => {
                let f = self.jstate.mailbox(folder)?;
                if !is_later(&c.of_message_id(f, id)?, mine) {
                    return Ok(true);
                }
                let _ = c.remove_copy(f, mine);
                there(c.of_message_id(f, id))
            }
            Some(Conn::Imap(_) | Conn::Pop) | None => Ok(true),
        }
    }

    /// Another computer's copy couldn't be looked for, so both stay; the error when the
    /// connection was lost with it.
    fn not_looked(&self, e: NetError) -> Option<NetError> {
        log::info!("{}: another computer's copy of a rule's wasn't looked for: {e}", self.acc.id);
        Some(e).filter(NetError::is_fatal)
    }
}

/// Whether a message can be told by its Message-ID `id`: there is one, and a server's search can be
/// handed it.
fn tells(id: &str) -> bool {
    !id.is_empty() && id.len() < 900 && id.is_ascii() && !id.contains(|c: char| c.is_control())
}

/// Whether the folder has `most` messages of this Message-ID already. A server that won't look
/// says no.
fn there_already(conn: &mut Conn, jstate: &jmap::State, folder: &str, (id, most): (&str, usize)) -> Result<bool> {
    let found = match conn {
        Conn::Imap(c) => c.select(folder, true).and_then(|_| of_id(c, id)).map(|f| f.len() >= most),
        // Asked as it's put.
        Conn::Jmap(_) | Conn::Pop => return Ok(false),
        Conn::Ews(c) => jstate.mailbox(folder).map_err(NetError::from).and_then(|f| c.of_message_id(f, id)).map(|f| f.len() >= most),
        Conn::Graph(c) => jstate.mailbox(folder).map_err(NetError::from).and_then(|f| c.of_message_id(f, id)).map(|f| f.len() >= most),
    };
    match found {
        Err(e) if !e.is_fatal() => Ok(false),
        r => r,
    }
}

/// The copy just put in the folder over IMAP, when there's one of its Message-ID numbered before
/// it.
fn after_another<S: std::io::Read + std::io::Write>(c: &mut Client<S>, folder: &str, id: &str) -> Result<Option<u32>> {
    // Without UIDPLUS a delete takes out whatever is marked deleted in the folder.
    let Some(mine) = c.last_appended().filter(|_| c.has("UIDPLUS")) else { return Ok(None) };
    c.select(folder, false)?;
    let found = of_id(c, id)?;
    Ok((found.contains(&mine) && found.iter().any(|u| *u < mine)).then_some(mine))
}

/// Delete a message of the open folder, and only it.
fn take_out<S: std::io::Read + std::io::Write>(c: &mut Client<S>, uid: u32) -> Result<()> {
    let set = uid.to_string();
    c.uid_store(&set, true, Flag::Deleted.imap())?;
    c.expunge(&set)
}

/// Whether `mine` is among these messages (each with when it was made, before its id) and isn't
/// the first of them: two computers that put one each never both say so.
fn is_later(found: &[(String, String)], mine: &str) -> bool {
    found.iter().find(|(_, id)| id == mine).is_some_and(|m| found.iter().any(|f| f < m))
}

/// The messages of this Message-ID in the open folder, but those marked deleted. A search finds
/// the words anywhere in the field: what it found is read.
fn of_id<S: std::io::Read + std::io::Write>(c: &mut Client<S>, id: &str) -> Result<Vec<u32>> {
    let found = c.uid_search_args(&[SearchArg::Atom("UNDELETED HEADER Message-ID".into()), SearchArg::Str(id.to_string())])?;
    let few: Vec<u32> = found.into_iter().take(16).collect();
    let read = c.uid_fetch(&crate::imap::uid_set(&few), "UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)]", "")?;
    let is = |f: &crate::imap::Fetched| f.header.as_deref().is_some_and(|h| mailcraft_mime::written_message_id(h) == id);
    Ok(read.iter().filter(|f| few.contains(&f.uid) && is(f)).map(|f| f.uid).collect())
}
