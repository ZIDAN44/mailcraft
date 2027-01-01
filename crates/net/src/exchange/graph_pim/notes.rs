//! Outlook's sticky notes on Exchange Online (issue #600), the messages of the mailbox's Notes
//! folder. Graph's reference doesn't list the folder: it isn't among those a mailbox lists, and
//! asked for itself it answers 404, but its messages are read, made and deleted as any folder's
//! are. So a mailbox that doesn't give them keeps notes on this computer, with nothing said.
//!
//! A changed note is made again and the one before deleted, never changed in place: Microsoft's
//! own Sticky Notes takes no notice of a text changed through Graph, and writes over it with
//! its own. What was before is deleted only once the new one is there.

use std::collections::HashSet;

use mailcraft_model::pim::{DavSync, NOTE_COLORS, NOTE_YELLOW, Note, Pim, StoredNote};
use serde_json::{Value, json};

use super::s;
use crate::graph::{Client, seg};
use crate::{NetError, Result};

/// Notes read, at most.
const MAX_NOTES: usize = 5_000;
/// Files of one note carried to its new copy, at most: a note with more stays beside it.
const MAX_FILES: usize = 50;
/// The longest a file is, in base64, given to a note in one request (Graph takes 3 MB so).
const MAX_FILE: usize = 4_000_000;
/// A message's class (PidTagMessageClass): what makes one a note.
const CLASS: &str = "String 0x001A";
/// A note's colour (PidLidNoteColor). Asked for alone: a live mailbox gave neither of two asked
/// for in one `$expand`, and no error.
const COLOR: &str = "Integer {0006200E-0000-0000-C000-000000000046} Id 0x8B00";
const FOLDER: &str = "/me/mailFolders/notes/messages";
const PREFIX: &str = "note:";

pub(super) fn is_href(href: &str) -> bool {
    href.starts_with(PREFIX)
}

fn path(href: &str) -> Option<String> {
    let id = href.strip_prefix(PREFIX).filter(|id| !id.is_empty())?;
    Some(format!("/me/messages/{}", seg(id)))
}

/// Delete the note at `href`; one that's gone there already is.
pub(super) fn delete(c: &Client, href: &str) -> Result<()> {
    let Some(path) = path(href) else { return Ok(()) };
    match c.send_raw("DELETE", &path, "application/json", Vec::new()) {
        Err(e) if !crate::ews::gone(&e) => Err(e),
        _ => Ok(()),
    }
}

/// A note as the server has it now, with its body as it's written there.
struct There {
    note: StoredNote,
    body: Value,
}

/// The notes, in both directions: what changed here goes up, then the folder is read again. First
/// the folder is asked for: with no answer from it nothing is sent, and the notes stay as they
/// are here.
pub(super) fn sync(c: &Client, pim: &Pim, out: &mut DavSync) {
    let there = match read(c) {
        Ok(there) => there,
        Err(e) => {
            log::info!("no Notes folder read: {e}");
            return;
        }
    };
    let changed: Vec<&StoredNote> = pim.notes.iter().filter(|n| n.dirty).collect();
    if changed.is_empty() {
        out.notes = Some(there.into_iter().map(|t| t.note).collect());
        return;
    }
    // Those deleted here, whether or not they're gone from the server yet, aren't another's.
    let mut known: HashSet<String> = pim.notes.iter().map(|n| n.href.clone()).chain(pim.deleted.iter().map(|d| d.href.clone())).collect();
    let mut unanswered = Vec::new();
    for n in changed {
        match store(c, n, &there, &mut known, out) {
            Ok(stored) => out.pushed_notes.push(stored),
            Err(e) => unanswered.push((n, e)),
        }
    }
    // Read again with them. One just made that isn't listed yet is there all the same.
    let mut again = read(c);
    if let Err(e) = &again {
        log::info!("the Notes folder wasn't read again: {e}");
    }
    for (n, e) in unanswered {
        // Made there, its answer lost: that one, rather than another beside it at the next sync.
        let made = match &again {
            Ok(now) if twin(n, now, &known).is_some() => store(c, n, now, &mut known, out),
            _ => Err(e),
        };
        match made {
            Ok(stored) => {
                if let Ok(now) = &mut again {
                    now.retain(|t| t.note.href != n.href || out.left_behind.contains(&n.href));
                }
                out.pushed_notes.push(stored);
            }
            Err(e) => out.errors.push(format!("{}: {e}", n.note.title())),
        }
    }
    let Ok(again) = again else { return };
    let mut there: Vec<StoredNote> = again.into_iter().map(|t| t.note).collect();
    crate::exchange::versions_read(&mut out.pushed_notes, &there);
    for n in &out.pushed_notes {
        if !there.iter().any(|x| x.href == n.href) {
            there.push(n.clone());
        }
    }
    out.notes = Some(there);
}

/// A note there that's `n` as it was sent before: its words and colour, one nothing here knows
/// of, with no files.
fn twin<'a>(n: &StoredNote, there: &'a [There], known: &HashSet<String>) -> Option<&'a There> {
    there.iter().find(|t| {
        !known.contains(&t.note.href)
            && t.note.note.color == n.note.color
            && t.note.note.text.split_whitespace().eq(n.note.text.split_whitespace())
            && !t.note.note.text.trim().is_empty()
    })
}

fn read(c: &Client) -> Result<Vec<There>> {
    let ask = crate::http::pct(&format!("id eq '{COLOR}'"));
    let list = c.all(
        &format!("{FOLDER}?$top=100&$select=id,changeKey,subject,body,lastModifiedDateTime&$expand=singleValueExtendedProperties($filter={ask})"),
        MAX_NOTES,
    )?;
    Ok(list.iter().filter_map(|v| Some(There { note: note_of(v)?, body: v.get("body").cloned().unwrap_or(Value::Null) })).collect())
}

fn note_of(v: &Value) -> Option<StoredNote> {
    let id = s(v, "id");
    if id.is_empty() {
        return None;
    }
    let body = v.get("body").cloned().unwrap_or(Value::Null);
    let content = s(&body, "content");
    let text = if s(&body, "contentType").eq_ignore_ascii_case("html") {
        mailcraft_mime::layout::note_text(&content)
    } else {
        content.replace("\r\n", "\n").trim_end().to_string()
    };
    let text = if text.trim().is_empty() { s(v, "subject") } else { text };
    let same = |a: &str| a.split_whitespace().map(str::to_ascii_lowercase).eq(COLOR.split_whitespace().map(str::to_ascii_lowercase));
    let color = v
        .get("singleValueExtendedProperties")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        // Named back with its number in any case, or in decimal.
        .find(|p| same(&s(p, "id")) || s(p, "id").to_ascii_lowercase().contains("id 0x8b00"))
        .and_then(|p| s(p, "value").trim().parse::<u8>().ok())
        .filter(|c| *c < NOTE_COLORS)
        .unwrap_or(NOTE_YELLOW);
    let href = format!("{PREFIX}{id}");
    Some(StoredNote {
        href: href.clone(),
        etag: s(v, "changeKey"),
        note: Note { uid: href, text, color, modified: mailcraft_jmap::utc_date(&s(v, "lastModifiedDateTime")).unwrap_or(0), files: Vec::new() },
        dirty: false,
    })
}

/// A note as Graph makes it: a message of a note's class, its first line the subject. Its text
/// goes as text, which keeps its blank lines and spaces; or as `body`, its bold words and lists
/// with it, while that says the same (only its colour was changed).
fn note_json(n: &Note, body: Option<&Value>) -> Value {
    json!({
        "subject": n.title().chars().take(255).collect::<String>(),
        "body": body.cloned().unwrap_or_else(|| json!({"contentType": "text", "content": n.text.replace('\n', "\r\n")})),
        "singleValueExtendedProperties": [
            {"id": CLASS, "value": "IPM.StickyNote"},
            {"id": COLOR, "value": n.color.to_string()},
        ],
    })
}

/// Make the note there, with the pictures of the one it takes the place of, then delete that
/// one. One changed there meanwhile, or that holds what can't be carried, isn't deleted: both
/// are notes then, and nothing written in either is lost.
fn store(c: &Client, n: &StoredNote, there: &[There], known: &mut HashSet<String>, out: &mut DavSync) -> Result<StoredNote> {
    let before = path(&n.href);
    let now = there.iter().find(|t| before.is_some() && t.note.href == n.href);
    let mut stays = now.is_some_and(|t| crate::exchange::note_changed_there(n, &t.note));
    let files = match &before {
        Some(path) => match files(c, path) {
            // Deleted there meanwhile: what was changed here is made anew.
            Err(e) if crate::ews::gone(&e) => Vec::new(),
            Err(e) if e.is_retryable() => return Err(e),
            Err(e) => {
                log::info!("a note's files can't be carried, so the one before stays: {e}");
                stays = true;
                Vec::new()
            }
            Ok(files) => files,
        },
        None => Vec::new(),
    };
    let made = match twin(n, there, known) {
        Some(t) if self::files(c, &path(&t.note.href).unwrap_or_default()).is_ok_and(|f| f.is_empty()) => t.note.clone(),
        _ => {
            let body = now.filter(|t| t.note.note.text == n.note.text && !t.note.note.text.is_empty()).map(|t| &t.body);
            let made = c.post(FOLDER, &note_json(&n.note, body))?;
            let id = s(&made, "id");
            if id.is_empty() {
                return Err(NetError::Protocol("the server didn't say which note it made".into()));
            }
            StoredNote { href: format!("{PREFIX}{id}"), etag: s(&made, "changeKey"), ..Default::default() }
        }
    };
    known.insert(made.href.clone());
    let to = format!("{}/attachments", path(&made.href).unwrap_or_default());
    for f in &files {
        match c.post(&to, f) {
            Ok(_) => {}
            // Not without its pictures: the note stays as it was there, and is tried again.
            Err(e) if e.is_retryable() => {
                if delete(c, &made.href).is_err() {
                    out.left_behind.push(made.href);
                }
                return Err(e);
            }
            Err(e) => {
                log::info!("a note's file wasn't taken, so the one before stays: {e}");
                stays = true;
            }
        }
    }
    if before.is_some()
        && !stays
        && let Err(e) = delete(c, &n.href)
    {
        log::info!("a note's copy before the change is still there: {e}");
        out.left_behind.push(n.href.clone());
    }
    Ok(StoredNote { href: made.href, etag: made.etag, note: n.note.clone(), dirty: false })
}

/// A note's files (its pictures), as they're given to another.
fn files(c: &Client, path: &str) -> Result<Vec<Value>> {
    let list = c.all(&format!("{path}/attachments"), MAX_FILES + 1)?;
    if list.len() > MAX_FILES {
        return Err(NetError::No(format!("it holds more than {MAX_FILES} files")));
    }
    list.iter()
        .map(|f| {
            let data = s(f, "contentBytes");
            if data.is_empty() || data.len() > MAX_FILE {
                return Err(NetError::No("it holds something that can't be carried to its new copy".into()));
            }
            Ok(json!({
                "@odata.type": "#microsoft.graph.fileAttachment",
                "name": s(f, "name"),
                "contentType": s(f, "contentType"),
                "contentId": f.get("contentId").cloned().unwrap_or(Value::Null),
                "isInline": f.get("isInline").and_then(Value::as_bool).unwrap_or(false),
                "contentBytes": data,
            }))
        })
        .collect()
}

#[cfg(test)]
mod tests;
