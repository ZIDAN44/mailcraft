//! The flags' reminders of a delta round (issue #503). Microsoft 365 refuses a delta query that
//! asks for them (their `$expand`: HTTP 400 "Parsing OData Select and Expand failed"), so those
//! of the round's flagged messages are asked through `$batch`.

use std::collections::{HashMap, HashSet};

use super::*;

/// Each message's id and flags, and `items` (a delta round's) with the flagged ones' reminders
/// put in, for the summaries made of them. One the server couldn't answer about keeps the
/// reminder it has here, and is asked again at the next sync ([`left`]): its next round says
/// nothing of it.
pub(super) fn said(
    c: &Client,
    st: &mut State,
    store: &Store,
    account: &str,
    (folder, id): (&str, &str),
    items: &mut [Value],
) -> Result<Vec<(String, Flags)>> {
    let flagged: Vec<String> = delta::said(items).into_iter().filter(|(_, f)| f.flagged).map(|(i, _)| i).collect();
    let (came, unanswered) = ask(c, &flagged)?;
    for m in items.iter_mut() {
        let props = m.get("id").and_then(Value::as_str).and_then(|i| came.get(i)).and_then(|a| a.get(PROPS)).cloned();
        if let (Some(props), Some(m)) = (props, m.as_object_mut()) {
            m.insert(PROPS.into(), props);
        }
    }
    let mut said = delta::said(items);
    // Said again by this round: what an earlier one couldn't have is no longer wanted.
    if let Some(left) = st.reminders_left.get_mut(id) {
        for (i, _) in &said {
            left.remove(i);
        }
    }
    if !unanswered.is_empty() {
        let here = store.load_folder(account, folder)?;
        let kept: HashMap<u32, Option<i64>> = here.messages.iter().map(|m| (m.key.uid, m.flags.reminder)).collect();
        for (i, f) in said.iter_mut().filter(|(i, _)| unanswered.contains(i)) {
            f.reminder = st.number_of(i).and_then(|n| kept.get(&n)).copied().flatten();
        }
        st.reminders_left.entry(id.to_string()).or_default().extend(unanswered);
    }
    Ok(said)
}

/// The flags of folder `id`'s messages whose reminder an earlier sync couldn't have, those of
/// `said` (asked just now) aside: asked again, the ones still in the folder.
pub(super) fn left(c: &Client, st: &mut State, id: &str, said: &[(String, Flags)]) -> Result<Vec<(String, Flags)>> {
    let Some(before) = st.reminders_left.get(id) else { return Ok(Vec::new()) };
    let just: HashSet<&str> = said.iter().map(|(i, _)| i.as_str()).collect();
    let (again, just): (Vec<String>, Vec<String>) = before.iter().cloned().partition(|i| !just.contains(i.as_str()));
    let (came, unanswered) = ask(c, &again)?;
    // (What `said` couldn't have is there already.)
    let still: std::collections::BTreeSet<String> = just.into_iter().chain(unanswered).collect();
    if still.is_empty() {
        st.reminders_left.remove(id);
    } else {
        st.reminders_left.insert(id.to_string(), still);
    }
    let here = |m: &Value| m.get("parentFolderId").and_then(Value::as_str).is_none_or(|p| p == id);
    Ok(came.into_iter().filter(|(_, m)| here(m)).map(|(i, m)| (i, flags(&m))).collect())
}

/// The property a message's reminder comes in.
const PROPS: &str = "singleValueExtendedProperties";

/// What the server says of these messages' flags, with their reminders, by id; and those it
/// couldn't answer about now (busy past the retries, or failing). Neither: no longer there.
fn ask(c: &Client, ids: &[String]) -> Result<(HashMap<String, Value>, Vec<String>)> {
    let reqs: Vec<(&str, String, Option<Value>)> = ids
        .iter()
        .map(|i| ("GET", format!("/me/messages/{}?$select=id,isRead,isDraft,flag,parentFolderId&{}", seg(i), reminder_expand()), None))
        .collect();
    let (mut came, mut unanswered) = (HashMap::new(), Vec::new());
    for (i, (status, m)) in ids.iter().zip(c.batch(&reqs)?) {
        match status {
            200 => drop(came.insert(i.clone(), m)),
            429 | 500..=599 => unanswered.push(i.clone()),
            _ => {}
        }
    }
    Ok((came, unanswered))
}
