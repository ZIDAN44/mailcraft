//! A message's subject changed (issue #392). JMAP keeps an Email as it came (RFC 8621 §4.1: its
//! headers can't change), so a copy with the new subject is imported where it is, with its
//! keywords and when it came (§4.8), and only then is it destroyed: there is one copy at every
//! step that can fail, and a step asked again after an answer that never came does it once.

use super::*;

/// The most messages looked at for a copy put before.
const COPIES_MAX: usize = 50;

/// The most of those, with the subject given, whose whole source is read to tell the copy.
const SOURCES_MAX: usize = 8;

/// What a message is as [`set_subject`] reads it from the server.
const PROPERTIES: &[&str] = &["id", "blobId", "mailboxIds", "keywords", "receivedAt"];

/// Give message `key` the subject `subject`: its copy with it imported, the message destroyed.
/// Its key now (`None`: it's gone from the server, nothing done). Its source is the one kept
/// here, or the server's.
pub async fn set_subject<H: Http>(c: &Client<H>, st: &mut State, store: &Store, key: &MessageKey, subject: &str) -> Result<Option<MessageKey>> {
    let Some(id) = st.id(key.uid).filter(|_| key.validity == VALIDITY).map(str::to_string) else { return Ok(None) };
    let mailbox = st.mailbox(&key.folder)?.to_string();
    let was = c.emails(std::slice::from_ref(&id), PROPERTIES).await?.into_iter().find(|e| e.get("id").and_then(Value::as_str) == Some(id.as_str()));
    // The source: kept here (not just its text first), else the server's.
    let kept = store.read_body(key).filter(|raw| !mime::is_text_first(raw));
    let raw = match (kept, was.as_ref().and_then(|e| e.get("blobId")).and_then(Value::as_str)) {
        (Some(raw), _) => raw,
        (None, Some(blob)) => c.download(blob).await?,
        (None, None) => return Ok(None),
    };
    let new = mime::with_subject(&raw, subject);
    // A copy put by a try whose answer never came: the same message with the new subject.
    let copy = copy_put(c, &mailbox, &id, &new, subject).await?;
    let made = match (copy, &was) {
        (Some(copy), _) => copy,
        (None, Some(was)) => c.import_as(&new, was).await?,
        // Gone from the server, by another program: nothing to change.
        (None, None) => return Ok(None),
    };
    if made == id {
        return Err(Error::No("this server keeps one copy of a message, so its subject can't change".into()));
    }
    if was.is_some()
        && let Err(e) = c.set_emails(Map::new(), vec![id]).await
    {
        // Refused: the copy goes again, so there's still one of it. No answer: it's tried again,
        // and finds its copy put.
        if matches!(e, Error::No(_) | Error::Bad(_)) {
            let _ = c.set_emails(Map::new(), vec![made]).await;
        }
        return Err(e);
    }
    let to = MessageKey { account: key.account.clone(), folder: key.folder.clone(), validity: VALIDITY, uid: st.number(&made) };
    if let Err(e) = store.write_body(&to, &new) {
        log::warn!("{}: the message's new source isn't kept here: {e}", key.account);
    }
    Ok(Some(to))
}

/// The copy of message `id` with source `new` and subject `subject` already in `mailbox`: one with
/// the message's Message-ID and the subject given whose source is `new` byte for byte, not the
/// message itself. Without a Message-ID none is looked for: nothing would tell the copy from
/// another message alike, and taking that one for it would delete this one (a try asked again
/// puts a second copy instead).
async fn copy_put<H: Http>(c: &Client<H>, mailbox: &str, id: &str, new: &[u8], subject: &str) -> Result<Option<String>> {
    let message_id = mime::written_message_id(new);
    if message_id.is_empty() {
        return Ok(None);
    }
    let filter = json!({"header": ["Message-ID", message_id]});
    let found: Vec<String> = c.search(mailbox, &filter, COPIES_MAX).await?.into_iter().filter(|f| f != id).collect();
    if found.is_empty() {
        return Ok(None);
    }
    let want = mime::clean_subject(subject);
    let named: Vec<(String, String)> = c
        .emails(&found, &["id", "subject", "blobId"])
        .await?
        .into_iter()
        .filter(|e| e.get("subject").and_then(Value::as_str).unwrap_or_default().trim() == want)
        .filter_map(|e| Some((e.get("id")?.as_str()?.to_string(), e.get("blobId")?.as_str()?.to_string())))
        .collect();
    for (copy, blob) in named.into_iter().take(SOURCES_MAX) {
        if mime::same_source(&c.download(&blob).await?, new) {
            return Ok(Some(copy));
        }
    }
    Ok(None)
}
