//! The flags' reminders of a delta round (issue #503). Microsoft 365 refuses a delta query that
//! asks for them (their `$expand`: HTTP 400 "Parsing OData Select and Expand failed"), so those
//! of the round's flagged messages are asked through `$batch`.

use std::collections::{HashMap, HashSet};

use super::*;

/// What a round said of its messages, their reminders with it.
pub(super) struct Said {
    /// Each message's id and flags.
    pub flags: Vec<(String, Flags)>,
    /// Those whose reminder is known now, [`kept`] once the list is saved.
    pub had: Vec<String>,
}

/// Each message's id and flags, and `items` (a delta round's) with the flagged ones' reminders
/// put in, for the summaries made of them. One the server couldn't answer about keeps the
/// reminder it has here, and is asked again at the next sync ([`left`]): its next round says
/// nothing of it.
pub(super) fn said(c: &Client, st: &mut State, store: &Store, account: &str, (folder, id): (&str, &str), items: &mut [Value]) -> Result<Said> {
    let flagged: Vec<String> = delta::said(items).into_iter().filter(|(_, f)| f.flagged).map(|(i, _)| i).collect();
    let (came, unanswered) = ask(c, &flagged)?;
    for m in items.iter_mut() {
        let props = m.get("id").and_then(Value::as_str).and_then(|i| came.get(i)).and_then(|a| a.get(PROPS)).cloned();
        if let (Some(props), Some(m)) = (props, m.as_object_mut()) {
            m.insert(PROPS.into(), props);
        }
    }
    let mut said = delta::said(items);
    if !unanswered.is_empty() {
        let here = store.load_folder(account, folder)?;
        let kept: HashMap<u32, Option<i64>> = here.messages.iter().map(|m| (m.key.uid, m.flags.reminder)).collect();
        for (i, f) in said.iter_mut().filter(|(i, _)| unanswered.contains(i)) {
            f.reminder = st.number_of(i).and_then(|n| kept.get(&n)).copied().flatten();
        }
    }
    let had = said.iter().map(|(i, _)| i.clone()).filter(|i| !unanswered.contains(i)).collect();
    if !unanswered.is_empty() {
        st.reminders_left.entry(id.to_string()).or_default().extend(unanswered);
    }
    Ok(Said { flags: said, had })
}

/// The flags of folder `id`'s messages whose reminder an earlier sync couldn't have, added to
/// `said`: asked again, the ones still in the folder. Not those `said` says itself.
pub(super) fn left(c: &Client, st: &State, id: &str, said: &mut Said) -> Result<()> {
    let Some(before) = st.reminders_left.get(id) else { return Ok(()) };
    let just: HashSet<&str> = said.flags.iter().map(|(i, _)| i.as_str()).collect();
    let again: Vec<String> = before.iter().filter(|i| !just.contains(i.as_str())).cloned().collect();
    let (came, unanswered) = ask(c, &again)?;
    said.had.extend(again.into_iter().filter(|i| !unanswered.contains(i)));
    let here = |m: &Value| m.get("parentFolderId").and_then(Value::as_str).is_none_or(|p| p == id);
    said.flags.extend(came.into_iter().filter(|(_, m)| here(m)).map(|(i, m)| (i, flags(&m))));
    Ok(())
}

/// These reminders are in folder `id`'s list, saved: no longer asked again. Not before it's
/// saved: a sync that failed on the way lost them, as no round says them again.
pub(super) fn kept(st: &mut State, id: &str, had: &[String]) {
    if let Some(left) = st.reminders_left.get_mut(id) {
        for i in had {
            left.remove(i);
        }
        if left.is_empty() {
            st.reminders_left.remove(id);
        }
    }
}

/// The property a message's reminder comes in.
const PROPS: &str = "singleValueExtendedProperties";

/// What the server says of these messages' flags, with their reminders, by id; and those it
/// couldn't answer about now (busy past the retries, failing or refusing). Neither: no longer
/// there.
fn ask(c: &Client, ids: &[String]) -> Result<(HashMap<String, Value>, HashSet<String>)> {
    let reqs: Vec<(&str, String, Option<Value>)> = ids
        .iter()
        .map(|i| ("GET", format!("/me/messages/{}?$select=id,isRead,isDraft,flag,categories,parentFolderId&{}", seg(i), reminder_expand()), None))
        .collect();
    let (mut came, mut unanswered) = (HashMap::new(), HashSet::new());
    for (i, (status, m)) in ids.iter().zip(c.batch(&reqs)?) {
        match status {
            200 => drop(came.insert(i.clone(), m)),
            404 | 410 => {}
            _ => drop(unanswered.insert(i.clone())),
        }
    }
    Ok((came, unanswered))
}
