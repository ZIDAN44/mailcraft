//! Microsoft To Do lists and tasks through Microsoft Graph.

use mailcraft_model::pim::{StoredTask, Task, TaskList, TaskPriority, TaskStatus};

use super::*;

mod days;

const HREF: &str = "graph-task:";
const MAX_TASKS: usize = 20_000;
const MAX_LISTS: usize = 200;
const MAX_PAGES: usize = 2_000;

pub(super) fn is_href(href: &str) -> bool {
    href.starts_with(HREF)
}

fn href(list: &str, id: &str) -> String {
    format!("{HREF}{}/{}", crate::http::pct(list), crate::http::pct(id))
}

fn href_parts(value: &str) -> Option<(String, String)> {
    let rest = value.strip_prefix(HREF)?;
    let (list, id) = rest.split_once('/')?;
    if list.is_empty() || id.is_empty() {
        return None;
    }
    Some((crate::oauth::unpct(list), crate::oauth::unpct(id)))
}

fn path(list: &str, id: Option<&str>) -> String {
    match id {
        Some(id) => format!("/me/todo/lists/{}/tasks/{}", seg(list), seg(id)),
        None => format!("/me/todo/lists/{}/tasks", seg(list)),
    }
}

fn task_path(href: &str) -> Result<String> {
    let (list, id) = href_parts(href).ok_or_else(|| NetError::No(format!("{}: invalid task id", what())))?;
    Ok(path(&list, Some(&id)))
}

fn what() -> &'static str {
    "Microsoft To Do"
}

fn refusal(e: &NetError) -> String {
    match e {
        NetError::No(message) if message.starts_with("HTTP 403") => {
            format!("sign in again to allow MailCraft to sync Microsoft To Do tasks ({message})")
        }
        _ => format!("{}: {e}", what()),
    }
}

/// Everything a To Do listing holds, page after page; `None` when it holds more than `max`, or
/// its pages go on past [`MAX_PAGES`] or to another server. Taken as whole, a listing cut short
/// lost the rest here: the tasks after the cap were taken out of their list, and the lists after
/// it had theirs moved to the default list and posted there again.
fn every(c: &Client, path: &str, max: usize) -> Result<Option<Vec<Value>>> {
    let base = c.url("");
    let mut out = Vec::new();
    let mut next = path.to_string();
    for _ in 0..MAX_PAGES {
        let v = c.get(&next)?;
        out.extend(v.get("value").and_then(Value::as_array).cloned().unwrap_or_default());
        if out.len() > max {
            return Ok(None);
        }
        match v.get("@odata.nextLink").and_then(Value::as_str) {
            None => return Ok(Some(out)),
            Some(link) => match link.strip_prefix(base.as_str()).filter(|rest| rest.starts_with('/')) {
                Some(rest) => next = rest.to_string(),
                None => return Ok(None),
            },
        }
    }
    Ok(None)
}

/// A task list as Graph gives it. To Do's Flagged email list isn't one here: its tasks are the
/// flagged messages, which the To-Do Bar lists from the mail itself (they showed twice), and no
/// task is made in it. A list someone else shares with the account is theirs (no new task goes
/// there by itself) but not read-only: To Do lets everyone it's shared with change its tasks.
/// One the account shares itself (`isShared`) is still its own.
fn list_of(v: &Value) -> Option<TaskList> {
    let id = s(v, "id");
    if id.is_empty() || s(v, "wellknownListName").eq_ignore_ascii_case("flaggedEmails") {
        return None;
    }
    Some(TaskList {
        id,
        name: s(v, "displayName"),
        read_only: false,
        ctag: String::new(),
        tasks_only: true,
        foreign: !v.get("isOwner").and_then(Value::as_bool).unwrap_or(true),
    })
}

/// Make requested lists, then list all of them, To Do's own Tasks list first: the default one,
/// where a task made here goes unless another list is chosen (it went to whichever Graph listed
/// first). A missing Tasks permission is reported with the rest of the PIM sync left intact so
/// mail, calendars and contacts still sync.
pub(super) fn lists(c: &Client, pim: &Pim, out: &mut DavSync) -> Option<Vec<TaskList>> {
    for name in &pim.new_task_lists {
        match c.post("/me/todo/lists", &json!({"displayName": name})) {
            Ok(_) => out.made_task_lists.push(name.clone()),
            Err(e) => out.errors.push(refusal(&e)),
        }
    }
    match every(c, "/me/todo/lists", MAX_LISTS) {
        Ok(Some(mut values)) => {
            values.sort_by_key(|v| !s(v, "wellknownListName").eq_ignore_ascii_case("defaultList"));
            Some(values.iter().filter_map(list_of).collect())
        }
        Ok(None) => {
            out.errors.push(format!("{}: more than {MAX_LISTS} lists, so tasks aren't synced", what()));
            None
        }
        Err(e) => {
            out.errors.push(refusal(&e));
            None
        }
    }
}

/// Delete a Graph task whose item id includes its list id.
pub(super) fn delete(c: &Client, href: &str) -> std::result::Result<(), String> {
    match task_path(href) {
        Err(e) => Err(refusal(&e)),
        Ok(path) => c
            .send_raw("DELETE", &path, "application/json", Vec::new())
            .map(|_| ())
            .or_else(|e| if crate::ews::gone(&e) || crate::ews::no_such_id(&e) { Ok(()) } else { Err(refusal(&e)) }),
    }
}

/// Delete tasks after the rest of the PIM pass's fallible reads, so every acknowledgement is
/// returned to the engine.
pub(super) fn push_deletions(c: &Client, pim: &Pim, out: &mut DavSync) {
    for item in pim.deleted.iter().filter(|item| is_href(&item.href)) {
        match delete(c, &item.href) {
            Ok(()) => out.deleted.push(item.href.clone()),
            Err(e) => out.errors.push(e),
        }
    }
}

fn body_text(v: &Value) -> String {
    let body = v.get("body").cloned().unwrap_or(Value::Null);
    let content = s(&body, "content");
    if s(&body, "contentType").eq_ignore_ascii_case("html") { mailcraft_mime::html_to_text(&content) } else { content }
        .trim_end()
        .chars()
        .take(mailcraft_model::pim::TASK_NOTES_KEPT)
        .collect()
}

/// A moment as To Do gives it (`dateTimeTimeZone`), in the zone it names: its requests go without
/// `Prefer: outlook.timezone`, so a reminder set in another app comes in that app's zone (a
/// Windows or IANA name), not in UTC; read as UTC, it went off hours away from when it was set.
/// A zone not known is taken for UTC.
fn moment(v: Option<&Value>) -> Option<i64> {
    let at = when(v)?;
    Some(v.and_then(days::zone_named).map_or(at, |z| z.to_utc(at)))
}

fn status(value: &str) -> TaskStatus {
    if value.eq_ignore_ascii_case("waitingOnOthers") { TaskStatus::Waiting } else { TaskStatus::from_code(value).unwrap_or_default() }
}

fn status_name(value: TaskStatus) -> &'static str {
    match value {
        TaskStatus::Waiting => "waitingOnOthers",
        other => other.code(),
    }
}

/// A Graph `todoTask` as MailCraft's task, on a computer in `zone`.
fn task_of(v: &Value, list: &str, uid: Option<&str>, zone: Zone) -> Option<StoredTask> {
    let id = s(v, "id");
    if id.is_empty() {
        return None;
    }
    let location = href(list, &id);
    let modified = v.get("lastModifiedDateTime").and_then(Value::as_str).and_then(mailcraft_jmap::utc_date).unwrap_or(0);
    let completed = moment(v.get("completedDateTime"));
    let status = status(&s(v, "status"));
    let priority = TaskPriority::from_code(&s(v, "importance")).unwrap_or_default();
    let categories = v
        .get("categories")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).take(20).map(str::to_string).collect())
        .unwrap_or_default();
    let due = days::day(v.get("dueDateTime"), zone);
    let mut task = Task {
        uid: uid.unwrap_or(&location).to_string(),
        title: s(v, "title"),
        notes: body_text(v),
        start: days::day(v.get("startDateTime"), zone),
        due,
        completed,
        status,
        percent: if status == TaskStatus::Completed { 100 } else { 0 },
        priority,
        categories,
        reminder: if v.get("isReminderOn").and_then(Value::as_bool) == Some(true) { moment(v.get("reminderDateTime")) } else { None },
        rrule: days::rule(v, due),
        modified,
        ..Default::default()
    };
    task.settle(completed.unwrap_or(modified));
    Some(StoredTask { task, list: list.into(), href: location, etag: s(v, "@odata.etag"), ..Default::default() })
}

/// A rule's part as it means, not as it's written: a list's items in any order, a number by its
/// value (`INTERVAL=02` is 2), an end by its day. To Do keeps an end as a date, given back as that
/// day's end (`UNTIL=20261231T235959Z`), and MailCraft's repeat writes the day alone
/// (`UNTIL=20261231`): compared as written, every repeating task with an end, and every number
/// written with a nought before it, was refused and never sent.
fn meaning(key: &str, value: &str) -> Vec<String> {
    if key == "UNTIL" {
        return vec![value.get(..8).unwrap_or(value).to_string()];
    }
    let mut items: Vec<String> =
        value.split(',').map(str::trim).map(|v| v.parse::<i64>().map_or_else(|_| v.to_string(), |n| n.to_string())).collect();
    items.sort();
    items
}

fn recurrence_keeps(rule: &str, converted: &Value) -> bool {
    let Some(back) = rrule_of(converted) else { return false };
    let parts = |r: &str| {
        r.split(';')
            .filter_map(|part| part.split_once('='))
            .map(|(key, value)| (key.trim().to_ascii_uppercase(), value.trim().to_ascii_uppercase()))
            .collect::<std::collections::HashMap<_, _>>()
    };
    let before = parts(rule);
    let after = parts(&back);
    before.into_iter().all(|(key, value)| {
        if (key == "INTERVAL" && value.parse::<u64>().is_ok_and(|n| n == 1)) || (key == "WKST" && value == "MO") {
            return true;
        }
        after.get(&key).is_some_and(|kept| meaning(&key, kept) == meaning(&key, &value))
    })
}

fn recurrence_of_task(rule: &str, start: i64) -> Option<Value> {
    let converted = recurrence_of(rule, start)?;
    recurrence_keeps(rule, &converted).then_some(converted)
}

/// A MailCraft task as Graph's write shape, new or as To Do has it already (`there`), and its
/// repeat when that's to be sent after it ([`days::put_days`]).
fn task_json(task: &Task, there: Option<&Value>, changed: bool, zone: Zone) -> Result<(Value, Option<Value>)> {
    let patch = there.is_some();
    let html = task.notes.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', "<br>");
    let mut value = json!({
        "title": task.title,
        "body": {"contentType": "html", "content": html},
        "importance": task.priority.code(),
        "status": status_name(task.status),
        "isReminderOn": task.reminder.is_some(),
        "categories": task.categories,
    });
    let optional = |at: Option<i64>| at.map(date_time).unwrap_or(Value::Null);
    if task.reminder.is_some() || patch {
        value["reminderDateTime"] = optional(task.reminder);
    }
    if task.completed.is_some() || patch {
        value["completedDateTime"] = optional(task.completed);
    }
    let repeat = days::put_days(&mut value, task, there, changed, zone)?;
    Ok((value, repeat))
}

/// A task stored in To Do, new or changed, as To Do then has it. One changed is read first: its
/// days and repeat go only when they differ from those there. When the repeat, sent last, is
/// refused, the task is still to send, and is sent again whole.
fn store(c: &Client, stored: &StoredTask, zone: Zone) -> Result<Value> {
    if stored.href.is_empty() {
        return c.post(&path(&stored.list, None), &task_json(&stored.task, None, false, zone)?.0);
    }
    let path = task_path(&stored.href)?;
    let patch = |body: &Value| {
        let bytes = serde_json::to_vec(body).map_err(|e| NetError::Protocol(e.to_string()))?;
        c.send_raw("PATCH", &path, "application/json", bytes)
    };
    let there = c.get(&path)?;
    let changed = s(&there, "@odata.etag") != stored.etag;
    let (body, repeat) = task_json(&stored.task, Some(&there), changed, zone)?;
    let taken = patch(&body)?;
    repeat.map_or(Ok(taken), |repeat| patch(&json!({ "recurrence": repeat })))
}

/// Tasks changed here, into their Microsoft To Do lists.
pub(super) fn push(c: &Client, pim: &Pim, lists: &[TaskList], zone: Zone, out: &mut DavSync) {
    let known: std::collections::HashSet<&str> = lists.iter().filter(|l| !l.read_only).map(|l| l.id.as_str()).collect();
    for stored in pim.tasks.iter().filter(|t| t.dirty && known.contains(t.list.as_str())) {
        let previous = if stored.href.is_empty() { None } else { href_parts(&stored.href) };
        let changed = store(c, stored, zone);
        match changed {
            Ok(value) => {
                let id = s(&value, "id");
                let old_id = previous.as_ref().map_or("", |(_, id)| id.as_str());
                if id.is_empty() && old_id.is_empty() {
                    out.errors.push(format!("{}: Microsoft To Do made a task without an id", stored.task.title));
                    continue;
                }
                let id = if id.is_empty() { old_id.to_string() } else { id };
                out.pushed_tasks.push(StoredTask { href: href(&stored.list, &id), etag: s(&value, "@odata.etag"), dirty: false, ..stored.clone() });
            }
            Err(e) => {
                // Deleted there, or moved to another list, where it's another item: what's there
                // stays, as with a calendar's. Sent as a new one, a task moved would be there twice.
                if !stored.href.is_empty() && crate::ews::gone(&e) {
                    out.refused.push(stored.task.uid.clone());
                }
                out.errors.push(format!("{}: {}", stored.task.title, refusal(&e)));
            }
        }
    }
}

/// Every list's tasks, read again.
pub(super) fn read(c: &Client, pim: &Pim, lists: &[TaskList], zone: Zone, out: &mut DavSync) {
    let mut uids: std::collections::HashMap<(String, String), String> = std::collections::HashMap::new();
    for task in pim.tasks.iter().filter(|task| !task.href.is_empty()) {
        uids.insert((task.list.clone(), task.href.clone()), task.task.uid.clone());
    }
    // A task just stored successfully is the authoritative identity for its href.
    for task in out.pushed_tasks.iter().filter(|task| !task.href.is_empty()) {
        uids.insert((task.list.clone(), task.href.clone()), task.task.uid.clone());
    }
    for list in lists {
        match every(c, &path(&list.id, None), MAX_TASKS) {
            Ok(None) => out.errors.push(format!("{}: {}: more than {MAX_TASKS} tasks, so the list isn't synced", what(), list.name)),
            Ok(Some(values)) => {
                for value in values {
                    let id = s(&value, "id");
                    if id.is_empty() {
                        continue;
                    }
                    let location = href(&list.id, &id);
                    let uid = uids.get(&(list.id.clone(), location.clone())).map(String::as_str);
                    if let Some(task) = task_of(&value, &list.id, uid, zone) {
                        out.list_tasks.push(task);
                    }
                }
                out.synced_task_lists.push(list.id.clone());
            }
            Err(e) => out.errors.push(refusal(&e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::fake_graph::{Data, TOKEN, serve};

    /// A listing is read to its last page, and one with more than it may hold isn't taken as
    /// whole: before, the first `max` came in as if they were all.
    #[test]
    fn a_listing_is_whole_or_none() {
        let mut d = Data::default();
        d.folder("Inbox", None, Some("inbox"));
        d.task_lists.push(("TL".into(), "Tasks".into()));
        for n in 0..5 {
            d.tasks.push(json!({"id": format!("T{n}"), "list": "TL", "title": "x", "status": "notStarted", "importance": "normal"}));
        }
        let server = serve(d);
        let c = Client::connect(&server.base, TOKEN).unwrap();
        assert_eq!(every(&c, &path("TL", None), 5).unwrap().map(|v| v.len()), Some(5), "three pages of two");
        assert!(every(&c, &path("TL", None), 4).unwrap().is_none());
    }

    /// The account's own list stays its own when it shares it, and a list shared with it can be
    /// changed; only Flagged email isn't a list.
    #[test]
    fn shared_lists_are_whose_they_are_and_can_be_changed() {
        let own = list_of(&json!({"id": "A", "displayName": "Home", "isOwner": true, "isShared": true})).unwrap();
        assert!(!own.foreign && !own.read_only);
        let theirs = list_of(&json!({"id": "B", "displayName": "Team", "isOwner": false, "isShared": true})).unwrap();
        assert!(theirs.foreign && !theirs.read_only);
        let plain = list_of(&json!({"id": "C", "displayName": "Errands"})).unwrap();
        assert!(!plain.foreign && !plain.read_only);
        assert!(list_of(&json!({"id": "F", "wellknownListName": "flaggedEmails"})).is_none());
    }

    #[test]
    fn task_rules_keep_every_constraint() {
        let task = Task { uid: "t".into(), rrule: Some("FREQ=DAILY;BYDAY=MO".into()), ..Default::default() };
        assert!(task_json(&task, None, false, Zone::UTC).is_err());
        let daily = Task { rrule: Some("FREQ=DAILY".into()), ..task };
        assert!(task_json(&daily, None, false, Zone::UTC).is_ok());
        // The same rule written another way is kept: an end as MailCraft's repeat writes it (the
        // day alone), a number with a nought before it, a list's days in another order.
        let due = Some(1_792_000_000);
        for kept in ["FREQ=WEEKLY;BYDAY=MO;UNTIL=20271231", "FREQ=WEEKLY;BYDAY=MO;INTERVAL=02", "FREQ=WEEKLY;BYDAY=WE,MO", "FREQ=DAILY;COUNT=05"] {
            let t = Task { rrule: Some(kept.into()), due, ..daily.clone() };
            assert!(task_json(&t, None, false, Zone::UTC).is_ok(), "{kept}");
        }
        for lost in ["FREQ=WEEKLY;BYDAY=MO;BYHOUR=9", "FREQ=MONTHLY;BYMONTHDAY=1,15"] {
            let t = Task { rrule: Some(lost.into()), due, ..daily.clone() };
            assert!(task_json(&t, None, false, Zone::UTC).is_err(), "{lost}");
        }
        let padded = Task { rrule: Some("FREQ=WEEKLY;BYDAY=MO;INTERVAL=02".into()), ..daily };
        assert!(task_json(&padded, None, false, Zone::UTC).is_ok());
    }
}
