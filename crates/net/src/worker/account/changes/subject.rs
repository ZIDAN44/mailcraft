//! A message's subject changed on its server (issue #392). An IMAP server keeps a message as it
//! came (RFC 3501 §2.3.1.1: a UID names one that never changes), so a copy with the new subject
//! is appended to its folder, marked and dated as it is (§6.3.11), its UID learnt from APPENDUID
//! (RFC 4315), and only then is the message deleted. At every step that can fail there's one copy:
//! a delete refused takes the copy away again, and a try whose answer never came is asked again
//! from the start, finds the copy it put, and puts none twice.

use super::*;
use crate::imap::Client;
use crate::stream::Timeouts;
use crate::sync::SearchArg;
use std::io::{Read, Write};

/// The most messages looked at for a copy put before.
const COPIES_MAX: usize = 50;

/// The most of those, with the subject given, whose whole source is read to tell the copy.
const SOURCES_MAX: usize = 8;

/// `raw` with each bare line feed given its carriage return: what IMAP sends (RFC 3501 §6.3.11),
/// so the size the server says is the size sent.
fn crlf(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len().saturating_add(raw.len() / 32));
    for (i, b) in raw.iter().enumerate() {
        if *b == b'\n' && (i == 0 || raw.get(i - 1) != Some(&b'\r')) {
            out.push(b'\r');
        }
        out.push(*b);
    }
    out
}

/// The flags a copy is appended with: the message's own, but `\Recent`, which only a server sets,
/// and `\Deleted` (one marked deleted by another program meanwhile): the copy would go with the
/// next expunge, the message with it.
fn append_flags(flags: &[String]) -> String {
    let own = |f: &&String| !f.eq_ignore_ascii_case("\\Recent") && !f.eq_ignore_ascii_case("\\Deleted") && !f.starts_with("\\*");
    flags.iter().filter(own).take(64).cloned().collect::<Vec<_>>().join(" ")
}

/// Give message `key` the subject `subject` on an IMAP server: its key now, `None` when it's gone
/// from the server (nothing done then). Deleted for good with the account's `trash`, as any
/// message is (Gmail's).
pub(crate) fn imap_set_subject<S: Read + Write + Timeouts>(
    c: &mut Client<S>,
    store: &Store,
    key: &MessageKey,
    subject: &str,
    trash: Option<&str>,
) -> Result<Option<MessageKey>> {
    let info = c.select(&key.folder, false)?;
    // Numbered anew: the message as it was known is gone.
    if info.validity != key.validity {
        return Ok(None);
    }
    // A folder the user may read but not change (a shared one): its copy could be put, and
    // stay beside it.
    if info.read_only {
        return Err(NetError::No("this folder can only be read".into()));
    }
    let uid = key.uid.to_string();
    let was = c.uid_fetch(&uid, "UID FLAGS INTERNALDATE", "")?.into_iter().find(|f| f.uid == key.uid);
    let kept = store.read_body(key).filter(|raw| !mailcraft_mime::is_text_first(raw));
    let raw = match (kept, &was) {
        (Some(raw), _) => raw,
        (None, Some(_)) => c
            .uid_fetch(&uid, "UID BODY.PEEK[]", "")?
            .into_iter()
            .find(|f| f.uid == key.uid)
            .and_then(|f| f.body)
            .ok_or_else(|| NetError::No("the message is no longer on the server".into()))?,
        (None, None) => return Ok(None),
    };
    let new = crlf(&mailcraft_mime::with_subject(&raw, subject));
    let message_id = mailcraft_mime::written_message_id(&new);
    // A copy put by a try whose answer never came: only one with the message's Message-ID can be
    // told from another message alike (without one, a try asked again puts a second copy rather
    // than take another message for its own and delete this one).
    let earlier = match message_id.is_empty() {
        true => None,
        false => {
            let alike = c.uid_search_args(&[
                SearchArg::Atom(format!("NOT UID {}", key.uid)),
                SearchArg::Atom("HEADER Message-ID".into()),
                SearchArg::Str(message_id),
            ])?;
            copy_among(c, key.uid, alike, &new, subject)?
        }
    };
    let made = match (earlier, &was) {
        (Some(copy), _) => copy,
        (None, Some(was)) => {
            let flags = append_flags(was.flags.as_deref().unwrap_or_default());
            match c.append_dated(&key.folder, &flags, was.internal_date, &new)? {
                Some(u) => u,
                // No UIDPLUS: among those numbered since the folder was opened.
                None => {
                    let since = c.uid_search_args(&[SearchArg::Atom(format!("UID {}:*", info.uid_next.max(1)))])?;
                    copy_among(c, key.uid, since, &new, subject)?
                        .ok_or_else(|| NetError::No("the server didn't say where the new copy went".into()))?
                }
            }
        }
        (None, None) => return Ok(None),
    };
    // A server that keeps one message of a Message-ID may answer with the message itself: deleting
    // it would delete the only one.
    if made == key.uid {
        return Err(NetError::No("this server keeps one copy of a message, so its subject can't change".into()));
    }
    let to = MessageKey { uid: made, ..key.clone() };
    if was.is_some() {
        let deleted = crate::worker::account::remote::expunge_keys(c, std::slice::from_ref(key), trash).and_then(|()| {
            // Deleted as the server said? One the user may add to but not delete from can let a
            // delete go by without it: the copy would stay beside the message.
            match still_in_folder(c, key)? {
                true => Err(NetError::No("the server didn't delete the message, so its subject can't change here".into())),
                false => Ok(()),
            }
        });
        if let Err(e) = deleted {
            let refused = matches!(e, NetError::No(_) | NetError::Bad(_));
            // Refused part-way: Gmail moves a message to its Trash and expunges it there; with the
            // second refused, it's gone from its folder all the same, so the copy stays (without
            // it, the message would be lost from its folder).
            if refused && still_in_folder(c, key).is_ok_and(|there| !there) {
                log::warn!("{}: the message with the old subject stays in Trash: {e}", key.account);
            } else {
                // Refused: the copy goes again, so there's one. No answer: asked again, the copy's
                // found.
                if refused && let Err(again) = crate::worker::account::remote::expunge_keys(c, std::slice::from_ref(&to), trash) {
                    log::warn!("{}: the copy with the new subject stays beside the message: {again}", key.account);
                }
                return Err(e);
            }
        }
    }
    if let Err(e) = store.write_body(&to, &new) {
        log::warn!("{}: the message's new source isn't kept here: {e}", key.account);
    }
    Ok(Some(to))
}

/// Whether message `key` is still in its folder (selected again to see).
fn still_in_folder<S: Read + Write>(c: &mut Client<S>, key: &MessageKey) -> Result<bool> {
    c.select(&key.folder, false)?;
    Ok(c.uid_search_args(&[SearchArg::Atom(format!("UID {}", key.uid))])?.contains(&key.uid))
}

/// Which of `uids`, in the folder selected, is the copy with source `new` and subject `subject`
/// (not message `uid` itself): the newest whose subject is that and whose source is `new` byte for
/// byte. Sizes aren't asked: some servers give them roughly.
fn copy_among<S: Read + Write>(c: &mut Client<S>, uid: u32, mut uids: Vec<u32>, new: &[u8], subject: &str) -> Result<Option<u32>> {
    uids.retain(|u| *u != uid);
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.truncate(COPIES_MAX);
    if uids.is_empty() {
        return Ok(None);
    }
    let want = mailcraft_mime::clean_subject(subject);
    let mut named: Vec<u32> = c
        .uid_fetch(&crate::imap::uid_set(&uids), "UID BODY.PEEK[HEADER.FIELDS (SUBJECT)]", "")?
        .into_iter()
        .filter(|f| {
            let head = f.header.as_deref().unwrap_or_default();
            mailcraft_mime::summary_from_header(head, MessageKey::default(), mailcraft_model::Flags::default(), 0, 0).subject.trim() == want
        })
        .map(|f| f.uid)
        .collect();
    named.sort_unstable_by(|a, b| b.cmp(a));
    for u in named.into_iter().take(SOURCES_MAX) {
        let body = c.uid_fetch(&u.to_string(), "UID BODY.PEEK[]", "")?.into_iter().find(|f| f.uid == u).and_then(|f| f.body);
        if body.is_some_and(|b| mailcraft_mime::same_source(&b, new)) {
            return Ok(Some(u));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_ends_and_flags_as_imap_takes_them() {
        assert_eq!(crlf(b"a\nb\r\nc\n"), b"a\r\nb\r\nc\r\n".to_vec());
        assert_eq!(crlf(b"\n"), b"\r\n".to_vec());
        let flags = ["\\Seen".to_string(), "\\Recent".into(), "$label1".into(), "\\Deleted".into(), "\\Flagged".into()];
        assert_eq!(append_flags(&flags), "\\Seen $label1 \\Flagged");
    }
}
