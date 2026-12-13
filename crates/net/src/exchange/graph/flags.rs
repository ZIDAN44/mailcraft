//! A message's flags as Graph keeps them: read, flagged or complete (one status for both),
//! a flag's days, and its reminder (gap 9). Graph's flag has no reminder: Outlook keeps it on
//! the message (`PidLidReminderSet`, `PidLidReminderSignalTime`, `PidLidReminderTime`), which
//! Graph reads and writes as single-value extended properties.

use mailcraft_model::{Flag, Flags, Op};
use serde_json::{Value, json};

use super::{Client, LIST_FIELDS, State, seg, status_error_of};
use crate::Result;

const MAX_FLAGGED: usize = 20_000;
const PATCH_SETTLE_ROUNDS: u32 = 3;

/// Retries for an idempotent message PATCH whose item changed between the caller's operations.
const PATCH_CONFLICT_ROUNDS: u32 = 3;

/// The reminder's properties, as Graph names them (PSETID_Common).
const REMINDER_SET: &str = "Boolean {00062008-0000-0000-C000-000000000046} Id 0x8503";
const REMINDER_SIGNAL: &str = "SystemTime {00062008-0000-0000-C000-000000000046} Id 0x8560";
const REMINDER_TIME: &str = "SystemTime {00062008-0000-0000-C000-000000000046} Id 0x8502";

/// The `$expand` that has a message come with its reminder's properties.
pub(super) fn reminder_expand() -> String {
    let ask = [REMINDER_SET, REMINDER_SIGNAL, REMINDER_TIME].map(|id| format!("id eq '{id}'")).join(" or ");
    format!("$expand=singleValueExtendedProperties($filter={})", crate::http::pct(&ask))
}

/// A single-value extended property's value, by its id (as Graph names it back: any case).
fn extended<'a>(m: &'a Value, id: &str) -> Option<&'a str> {
    m.get("singleValueExtendedProperties")?
        .as_array()?
        .iter()
        .take(50)
        .find(|p| p.get("id").and_then(Value::as_str).is_some_and(|i| i.split_whitespace().eq(id.split_whitespace()) || i.eq_ignore_ascii_case(id)))
        .and_then(|p| p.get("value"))
        .and_then(Value::as_str)
}

#[derive(Clone, Debug)]
struct FlaggedTask {
    list: String,
    task: String,
    message: String,
    reminder: Option<i64>,
}

/// The Graph message id a To Do flagged-email task points back to.
fn linked_message(v: &Value) -> Option<String> {
    for resource in v.get("linkedResources").and_then(Value::as_array).into_iter().flatten() {
        if let Some(id) = resource.get("externalId").and_then(Value::as_str).filter(|id| !id.is_empty()) {
            return Some(id.to_string());
        }
        let Some(url) = resource.get("webUrl").and_then(Value::as_str) else { continue };
        let query = url.split_once('?').map_or("", |(_, query)| query);
        for part in query.split('&') {
            let Some((name, value)) = part.split_once('=') else { continue };
            if name.eq_ignore_ascii_case("ItemID") {
                let id = crate::oauth::unpct(value);
                if !id.is_empty() {
                    return Some(id);
                }
            }
        }
    }
    None
}

/// To Do's flagged-email tasks, which are links to Graph messages rather than tasks shown in
/// MailCraft's Tasks view.
/// `None` when this mailbox has no built-in Flagged email list (older or unsupported To Do).
fn flagged_tasks(c: &Client) -> Result<Option<Vec<FlaggedTask>>> {
    let lists = c.all("/me/todo/lists", 200)?;
    let Some(list) = lists
        .iter()
        .find(|v| v.get("wellknownListName").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case("flaggedEmails")))
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str)
    else {
        return Ok(None);
    };
    let tasks = c.all(&format!("/me/todo/lists/{}/tasks?$expand=linkedResources", seg(list)), MAX_FLAGGED)?;
    let mut out = Vec::new();
    for task in tasks {
        let Some(id) = task.get("id").and_then(Value::as_str) else { continue };
        let Some(message) = linked_message(&task) else { continue };
        let reminder = if task.get("isReminderOn").and_then(Value::as_bool) == Some(true) {
            crate::graph_pim::task_moment(task.get("reminderDateTime"))
        } else {
            None
        };
        out.push(FlaggedTask { list: list.into(), task: id.into(), message, reminder });
    }
    Ok(Some(out))
}

fn overlay_reminder(value: &mut Value, reminder: Option<i64>) {
    let mut props = value.get("singleValueExtendedProperties").and_then(Value::as_array).cloned().unwrap_or_default();
    props.retain(|p| {
        !p.get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| [REMINDER_SET, REMINDER_SIGNAL, REMINDER_TIME].iter().any(|known| id.eq_ignore_ascii_case(known)))
    });
    props.extend(match reminder {
        Some(at) => {
            let at = mailcraft_model::dates::utc_stamp(at);
            vec![json!({"id": REMINDER_SET, "value": "true"}), json!({"id": REMINDER_TIME, "value": at}), json!({"id": REMINDER_SIGNAL, "value": at})]
        }
        None => vec![json!({"id": REMINDER_SET, "value": "false"})],
    });
    value["singleValueExtendedProperties"] = json!(props);
}

/// Graph message details for flagged-email tasks, with To Do's reminder overlaid on Outlook's
/// extended properties. Failed To Do reads never prevent mail from syncing.
pub(super) fn flagged_messages(c: &Client, folder: &str) -> Vec<Value> {
    flagged_messages_of(c, folder, None)
}

pub(super) fn flagged_messages_of(c: &Client, folder: &str, only: Option<&[String]>) -> Vec<Value> {
    if only.is_some_and(<[String]>::is_empty) {
        return Vec::new();
    }
    let tasks = match flagged_tasks(c) {
        Ok(Some(tasks)) => tasks,
        Ok(None) => return Vec::new(),
        Err(e) => {
            log::warn!("Microsoft To Do flagged-email reminders couldn't be read: {e}");
            return Vec::new();
        }
    };
    let tasks: Vec<FlaggedTask> = tasks.into_iter().filter(|task| only.is_none_or(|ids| ids.iter().any(|id| id == &task.message))).collect();
    let requests: Vec<(&str, String, Option<Value>)> = tasks
        .iter()
        .map(|task| ("GET", format!("/me/messages/{}?$select={LIST_FIELDS},parentFolderId&{}", seg(&task.message), reminder_expand()), None))
        .collect();
    let Ok(answers) = c.batch(&requests) else { return Vec::new() };
    let mut out = Vec::new();
    for (task, (status, mut value)) in tasks.into_iter().zip(answers) {
        if status != 200 || value.get("parentFolderId").and_then(Value::as_str) != Some(folder) {
            continue;
        }
        overlay_reminder(&mut value, task.reminder);
        out.push(value);
    }
    out
}

pub(super) fn merge_flagged_messages(c: &Client, folder: &str, values: &mut Vec<Value>) {
    for extra in flagged_messages(c, folder) {
        let Some(id) = extra.get("id").and_then(Value::as_str) else { continue };
        if let Some(old) = values.iter_mut().find(|value| value.get("id").and_then(Value::as_str) == Some(id)) {
            *old = extra;
        } else {
            values.push(extra);
        }
    }
}

/// Overlay To Do reminders on messages fetched by another Graph path (for example message
/// headers after a delta round found a new item).
pub(super) fn overlay_flagged_reminders(c: &Client, values: &mut [Value]) {
    let ids: Vec<String> =
        values.iter().filter(|value| flags(value).flagged).filter_map(|value| value.get("id").and_then(Value::as_str).map(str::to_string)).collect();
    if ids.is_empty() {
        return;
    }
    let tasks = match flagged_tasks(c) {
        Ok(Some(tasks)) => tasks,
        Ok(None) => return,
        Err(e) => {
            log::warn!("Microsoft To Do flagged-email reminders couldn't be read: {e}");
            return;
        }
    };
    let reminders: std::collections::HashMap<&str, Option<i64>> =
        tasks.iter().filter(|task| ids.iter().any(|id| id == &task.message)).map(|task| (task.message.as_str(), task.reminder)).collect();
    for value in values {
        let Some(id) = value.get("id").and_then(Value::as_str) else { continue };
        if let Some(reminder) = reminders.get(id) {
            overlay_reminder(value, *reminder);
        }
    }
}

/// Keep the flagged email's To Do reminder in step with MailCraft's message reminder.
pub(super) fn set_flagged_reminder(c: &Client, ids: &[String], at: Option<i64>) -> Result<()> {
    let mut tasks = Vec::new();
    for round in 0..PATCH_SETTLE_ROUNDS {
        tasks = match flagged_tasks(c) {
            Ok(Some(tasks)) => tasks,
            Ok(None) => return Ok(()),
            Err(crate::NetError::No(message)) if message.starts_with("HTTP 403") => {
                log::info!("Microsoft To Do flagged-email reminders aren't in this sign-in: {message}");
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        if ids.iter().all(|id| tasks.iter().any(|task| &task.message == id)) || round + 1 == PATCH_SETTLE_ROUNDS {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let unlinked: Vec<&String> = ids.iter().filter(|id| !tasks.iter().any(|task| task.message == **id)).collect();
    if !unlinked.is_empty() {
        let requests: Vec<(&str, String, Option<Value>)> =
            unlinked.iter().map(|id| ("GET", format!("/me/messages/{}?$select=id", seg(id)), None)).collect();
        for (id, (status, body)) in unlinked.into_iter().zip(c.batch(&requests)?) {
            if status == 404 {
                continue;
            }
            status_error_of(status, Some(&body))?;
            return Err(crate::NetError::Closed(format!("Microsoft To Do has not linked flagged message {id} yet; the reminder will be retried")));
        }
    }
    let body = json!({
        "isReminderOn": at.is_some(),
        "reminderDateTime": at.map(|at| json!({
            "dateTime": mailcraft_model::dates::utc_date_time(at),
            "timeZone": "UTC",
        })).unwrap_or(Value::Null),
    });
    let bytes = serde_json::to_vec(&body).map_err(|e| crate::NetError::Protocol(e.to_string()))?;
    for task in tasks.iter().filter(|task| ids.iter().any(|id| id == &task.message)) {
        let path = format!("/me/todo/lists/{}/tasks/{}", seg(&task.list), seg(&task.task));
        for round in 0..PATCH_SETTLE_ROUNDS {
            match c.send_raw("PATCH", &path, "application/json", bytes.clone()) {
                Ok(_) => break,
                Err(crate::NetError::No(message)) if message.starts_with("HTTP 412") && round + 1 < PATCH_SETTLE_ROUNDS => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}

/// Apply a flag, follow-up or reminder operation to Graph messages and their linked flagged-email
/// To Do tasks (`false`: this is another kind of Graph change).
pub(super) fn apply(c: &Client, st: &State, op: &Op) -> Result<bool> {
    let (keys, reminder) = match op {
        Op::SetFlag { keys, .. } | Op::SetFollowUp { keys, .. } | Op::SetKeyword { keys, .. } => (keys, None),
        Op::SetReminder { keys, at } => (keys, Some(*at)),
        _ => return Ok(false),
    };
    let Some(patch) = flag_patch(op) else { return Ok(true) };
    let ids: Vec<String> = crate::exchange::window::server_ids(st, keys).into_iter().map(|(id, _)| id).collect();
    if let Some(at) = reminder {
        set_flagged_reminder(c, &ids, at)?;
    }
    patch_all(c, ids, patch)?;
    Ok(true)
}

/// A time Graph gives (`2026-11-20T09:00:00Z`, with fractions of a second or none, in UTC).
fn utc(t: &str) -> Option<i64> {
    let t = t.trim();
    mailcraft_jmap::utc_date(&format!("{}Z", t.get(..19).unwrap_or(t)))
}

/// A message's flags as the model knows them.
pub(super) fn flags(m: &Value) -> Flags {
    let mut names: Vec<&str> = Vec::new();
    if m.get("isRead").and_then(Value::as_bool) == Some(true) {
        names.push("\\Seen");
    }
    if m.get("isDraft").and_then(Value::as_bool) == Some(true) {
        names.push("\\Draft");
    }
    match m.get("flag").and_then(|f| f.get("flagStatus")).and_then(Value::as_str) {
        Some("flagged") => names.push("\\Flagged"),
        // Marked complete: Graph keeps one status for both.
        Some("complete") => names.push(mailcraft_model::FOLLOW_UP_COMPLETE),
        _ => {}
    }
    let mut f = Flags::from_imap(names);
    // The day it's due (gap 9): an instant in the zone it names, read as the nearest midnight
    // (Outlook keeps the user's local midnight; Graph says it in UTC unless asked otherwise).
    f.follow_up_due = m
        .get("flag")
        .and_then(|f| f.get("dueDateTime"))
        .filter(|d| d.get("timeZone").and_then(Value::as_str).is_none_or(|z| z.eq_ignore_ascii_case("UTC")))
        .and_then(|d| d.get("dateTime"))
        .and_then(Value::as_str)
        .and_then(utc)
        .map(|t| mailcraft_model::pim::task_day(t).div_euclid(86_400));
    // Its reminder, when set: when it reminds (a snooze moves that), else its time.
    if extended(m, REMINDER_SET).is_some_and(|v| v.trim().eq_ignore_ascii_case("true")) {
        f.reminder = extended(m, REMINDER_SIGNAL).and_then(utc).or_else(|| extended(m, REMINDER_TIME).and_then(utc));
    }
    f
}

/// The change a flag or follow-up op makes to a message on the server (`None`: nothing Graph
/// keeps). Graph's one `flagStatus` holds both the flag and the follow-up marked complete: the
/// engine sends the keyword taken off before the flag is set, and put on after it.
pub(super) fn flag_patch(op: &Op) -> Option<Value> {
    match op {
        Op::SetFlag { flag: Flag::Seen, on, .. } => Some(json!({"isRead": on})),
        Op::SetFlag { flag: Flag::Flagged, on, .. } => Some(json!({"flag": {"flagStatus": if *on { "flagged" } else { "notFlagged" }}})),
        Op::SetKeyword { keyword, on, .. } if keyword.eq_ignore_ascii_case(mailcraft_model::FOLLOW_UP_COMPLETE) => {
            Some(json!({"flag": {"flagStatus": if *on { "complete" } else { "notFlagged" }}}))
        }
        // A flagged message's days (gap 9). To Do takes the calendar date in dateTime, not the
        // equivalent UTC instant: a user's local midnight east of UTC would otherwise be the
        // previous date and show in Microsoft To Do as the day before.
        Op::SetFollowUp { due, .. } => {
            let at = |d: &mailcraft_model::FollowUpDay| json!({"dateTime": format!("{}T00:00:00", mailcraft_model::dates::day_string(d.day)), "timeZone": "UTC"});
            let day = due.as_ref().map(at).unwrap_or(Value::Null);
            Some(json!({"flag": {"flagStatus": "flagged", "startDateTime": day, "dueDateTime": day}}))
        }
        // A flag's reminder (gap 9): set, at both times (Outlook shows the one, reminds at the
        // other); or no longer set (Graph can't take a property off).
        Op::SetReminder { at: Some(at), .. } => {
            let at = mailcraft_model::dates::utc_stamp(*at);
            Some(json!({"singleValueExtendedProperties": [
                {"id": REMINDER_SET, "value": "true"},
                {"id": REMINDER_TIME, "value": at},
                {"id": REMINDER_SIGNAL, "value": at},
            ]}))
        }
        Op::SetReminder { at: None, .. } => Some(json!({"singleValueExtendedProperties": [{"id": REMINDER_SET, "value": "false"}]})),
        _ => None,
    }
}

/// Apply one PATCH to each Graph message, retrying the brief conflicts Microsoft can answer while
/// a preceding flag, due-date or reminder change is still settling.
pub(super) fn patch_all(c: &Client, ids: impl IntoIterator<Item = String>, patch: Value) -> Result<()> {
    let mut reqs: Vec<(&str, String, Option<Value>)> =
        ids.into_iter().map(|id| ("PATCH", format!("/me/messages/{}", seg(&id)), Some(patch.clone()))).collect();
    for round in 0..PATCH_CONFLICT_ROUNDS {
        let answers = c.batch(&reqs)?;
        let mut again = Vec::new();
        for (request, (status, body)) in reqs.into_iter().zip(answers) {
            if status == 412 && round + 1 < PATCH_CONFLICT_ROUNDS {
                again.push(request);
                continue;
            }
            if status != 404 {
                status_error_of(status, Some(&body))?;
            }
        }
        if again.is_empty() {
            return Ok(());
        }
        reqs = again;
        std::thread::sleep(std::time::Duration::from_millis(50_u64.saturating_mul(u64::from(round + 1))));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mailcraft_model::MessageKey;

    /// Mark Complete, its Undo and a flag set again reach Graph's one flag status in the order
    /// the engine sends them; other keywords (categories) stay on this computer.
    #[test]
    fn follow_up_changes_as_graph_keeps_them() {
        let keys = vec![MessageKey::default()];
        let status = |op: Op| flag_patch(&op).and_then(|p| p["flag"]["flagStatus"].as_str().map(str::to_string));
        let flag = |on| Op::SetFlag { keys: keys.clone(), flag: Flag::Flagged, on };
        let complete = |on| Op::SetKeyword { keys: keys.clone(), keyword: mailcraft_model::FOLLOW_UP_COMPLETE.into(), on };
        // Mark Complete: the flag off, then complete.
        assert_eq!([status(flag(false)), status(complete(true))], [Some("notFlagged".into()), Some("complete".into())]);
        // Its Undo, or flagged again: the keyword off, then the flag on.
        assert_eq!([status(complete(false)), status(flag(true))], [Some("notFlagged".into()), Some("flagged".into())]);
        assert_eq!(flag_patch(&Op::SetKeyword { keys: keys.clone(), keyword: "work".into(), on: true }), None);
        assert_eq!(flag_patch(&Op::SetFlag { keys: keys.clone(), flag: Flag::Seen, on: true }), Some(json!({"isRead": true})));
        // A day (gap 9): the requested calendar date at UTC midnight, which Microsoft To Do
        // keeps as that date; none, taken off.
        let day = mailcraft_model::dates::days_from_civil(2026, 11, 25);
        let due = mailcraft_model::FollowUpDay { day, at: day * 86_400 - 3600 };
        let at = json!({"dateTime": "2026-11-25T00:00:00", "timeZone": "UTC"});
        assert_eq!(
            flag_patch(&Op::SetFollowUp { keys: keys.clone(), due: Some(due) }),
            Some(json!({"flag": {"flagStatus": "flagged", "startDateTime": at, "dueDateTime": at}}))
        );
        assert_eq!(
            flag_patch(&Op::SetFollowUp { keys, due: None }),
            Some(json!({"flag": {"flagStatus": "flagged", "startDateTime": null, "dueDateTime": null}}))
        );
    }

    /// Gap 9: a flag's due day, as Graph gives it (the instant the day starts where it was set,
    /// in UTC), is that day; one in another zone isn't guessed at.
    #[test]
    fn a_flags_due_day_is_read() {
        let due = |d: Value| flags(&json!({"flag": {"flagStatus": "flagged", "dueDateTime": d}})).follow_up_due;
        let day = mailcraft_model::dates::days_from_civil(2026, 11, 20);
        assert_eq!(due(json!({"dateTime": "2026-11-19T18:00:00.0000000", "timeZone": "UTC"})), Some(day), "set six hours east");
        assert_eq!(due(json!({"dateTime": "2026-11-20T05:00:00.0000000", "timeZone": "UTC"})), Some(day), "five hours west");
        assert_eq!(due(json!({"dateTime": "2026-11-20T00:00:00", "timeZone": "Pacific Standard Time"})), None);
        assert_eq!(due(json!("nonsense")), None);
        assert_eq!(flags(&json!({"flag": {"flagStatus": "flagged"}})).follow_up_due, None);
    }

    /// Gap 9: a flag's reminder goes to Graph as Outlook keeps it, and is read back so: when
    /// it's set, at its signal time (or its time); not set, none.
    #[test]
    fn a_flags_reminder_goes_both_ways() {
        let keys = vec![MessageKey::default()];
        let at = mailcraft_model::dates::days_from_civil(2026, 11, 20) * 86_400 + 9 * 3600;
        let sent = flag_patch(&Op::SetReminder { keys: keys.clone(), at: Some(at) }).unwrap();
        assert_eq!(
            sent,
            json!({"singleValueExtendedProperties": [
                {"id": "Boolean {00062008-0000-0000-C000-000000000046} Id 0x8503", "value": "true"},
                {"id": "SystemTime {00062008-0000-0000-C000-000000000046} Id 0x8502", "value": "2026-11-20T09:00:00Z"},
                {"id": "SystemTime {00062008-0000-0000-C000-000000000046} Id 0x8560", "value": "2026-11-20T09:00:00Z"},
            ]})
        );
        let off = flag_patch(&Op::SetReminder { keys, at: None }).unwrap();
        assert_eq!(off["singleValueExtendedProperties"][0]["value"], "false");
        // As Graph answers: its ids in its own case, times with fractions.
        let read = |props: Value| flags(&json!({"flag": {"flagStatus": "flagged"}, "singleValueExtendedProperties": props})).reminder;
        let set = |v: &str| json!({"id": "Boolean {00062008-0000-0000-c000-000000000046} Id 0x8503", "value": v});
        let time = |id: &str, v: &str| json!({"id": format!("SystemTime {{00062008-0000-0000-c000-000000000046}} Id {id}"), "value": v});
        assert_eq!(read(json!([set("true"), time("0x8560", "2026-11-20T09:00:00.0000000Z")])), Some(at));
        assert_eq!(read(json!([set("true"), time("0x8502", "2026-11-20T09:00:00Z")])), Some(at), "no signal time: its time");
        assert_eq!(
            read(json!([set("true"), time("0x8502", "2026-11-20T08:00:00Z"), time("0x8560", "2026-11-20T09:00:00Z")])),
            Some(at),
            "snoozed: the signal time"
        );
        assert_eq!(read(json!([set("false"), time("0x8560", "2026-11-20T09:00:00Z")])), None, "dismissed");
        assert_eq!(read(json!([time("0x8560", "2026-11-20T09:00:00Z")])), None, "never set");
        assert_eq!(read(json!("junk")), None);
        // Asked for by Graph's own ids, the filter's words encoded.
        let e = reminder_expand();
        assert!(e.starts_with("$expand=singleValueExtendedProperties($filter=id%20eq%20%27Boolean%20%7B00062008-"), "{e}");
        assert!(e.ends_with("%27)") && e.matches("%20or%20").count() == 2, "{e}");
    }

    #[test]
    fn flagged_email_linked_resources_find_the_message() {
        let at = "message-id";
        assert_eq!(linked_message(&json!({"linkedResources": [{"externalId": at}]})).as_deref(), Some(at));
        assert_eq!(
            linked_message(&json!({"linkedResources": [{"webUrl": "https://outlook.office.com/owa/?ItemID=message%2Did"}]})).as_deref(),
            Some("message-id")
        );
    }

    /// A reminder queued after its flag can reach Graph before To Do has linked the flagged-email
    /// task. It must remain pending instead of being acknowledged as complete.
    #[test]
    fn a_reminder_waits_for_the_flagged_email_task() {
        let mut d = crate::fakes::fake_graph::Data::default();
        let inbox = d.folder("Inbox", None, Some("inbox"));
        let id = d.deliver(
            &inbox,
            b"From: Zoe Park <zoe@contoso.example>\r\nTo: me@contoso.example\r\nSubject: Call Ben\r\nMessage-ID: <flag-reminder-waiting@x>\r\n\r\nCall Ben.\r\n",
            false,
            "2026-11-18T09:00:00Z",
        );
        d.task_lists.push(("TL-F".into(), "Flagged email".into()));
        d.well_known_lists.push(("TL-F".into(), "flaggedEmails".into()));
        let server = crate::fakes::fake_graph::serve(d);
        let c = Client::connect(&server.base, crate::fakes::fake_graph::TOKEN).unwrap();
        let err = set_flagged_reminder(&c, &[id], Some(1_792_000_000)).unwrap_err();
        assert!(matches!(err, crate::NetError::Closed(ref message) if message.contains("will be retried")), "{err}");
    }

    #[test]
    fn a_reminder_does_not_wait_for_a_deleted_message() {
        let mut d = crate::fakes::fake_graph::Data::default();
        d.folder("Inbox", None, Some("inbox"));
        d.task_lists.push(("TL-F".into(), "Flagged email".into()));
        d.well_known_lists.push(("TL-F".into(), "flaggedEmails".into()));
        let server = crate::fakes::fake_graph::serve(d);
        let c = Client::connect(&server.base, crate::fakes::fake_graph::TOKEN).unwrap();
        assert!(set_flagged_reminder(&c, &["M1".into()], Some(1_792_000_000)).is_ok());
    }
}
