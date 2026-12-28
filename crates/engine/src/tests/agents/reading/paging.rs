//! Past the first answer: `offset` in a search, and `limit` and `offset` in the calendar and the tasks.

use super::*;

/// What `tool` lists under `field` (the answer itself when it's `None`), as `args` ask, each one's `id`.
fn page(s: &mut Session, tool: &str, field: Option<&str>, id: &str, args: Value) -> Vec<String> {
    let r = s.agent_read(tool, &args).unwrap();
    let list = field.map_or(&r, |f| &r[f]);
    list.as_array().unwrap().iter().map(|x| x[id].as_str().unwrap().to_string()).collect()
}

/// Every page of `size` the tool gives, put together.
fn pages(s: &mut Session, tool: &str, field: Option<&str>, id: &str, args: Value, size: usize) -> Vec<String> {
    let mut all = Vec::new();
    // Bounded: a tool that ignores `offset` gives the first page again, for ever.
    for _ in 0..50 {
        let mut a = args.clone();
        a["limit"] = json!(size);
        a["offset"] = json!(all.len());
        let got = page(s, tool, field, id, a);
        let last = got.len() < size;
        all.extend(got);
        if last {
            break;
        }
    }
    all
}

#[test]
fn a_search_goes_on_past_its_first_page() {
    let mut s = sample_session("agents-paging-search");
    // Five that say the same thing, all dated alike: the order between them has to hold.
    for n in 0..5 {
        let key = next_key(&s, "sample", "INBOX");
        file_whole(&mut s, key, format!("From: Kai <kai@archive.example>\r\nSubject: Note {n}\r\n\r\nthe paging word\r\n").as_bytes());
    }
    let q = json!({"query": "paging"});
    let whole = page(&mut s, "search_mail", Some("messages"), "key", q.clone());
    assert_eq!(whole.len(), 5);
    assert_eq!(s.agent_read("search_mail", &q).unwrap()["found"], 5);
    assert_eq!(pages(&mut s, "search_mail", Some("messages"), "key", q.clone(), 2), whole, "the pages make the whole, none twice or missing");
    let past = s.agent_read("search_mail", &json!({"query": "paging", "offset": 5})).unwrap();
    assert!(past["messages"].as_array().unwrap().is_empty() && past["found"] == 5, "{past}");
    // Junk where a number goes is the default.
    for junk in [json!(-1), json!("two"), json!(null), json!(1.5)] {
        assert_eq!(page(&mut s, "search_mail", Some("messages"), "key", json!({"query": "paging", "offset": junk})), whole);
    }
}

#[test]
fn the_calendar_and_the_tasks_go_on_past_their_first_page() {
    let mut s = sample_session("agents-paging-pim");
    // Three events at one time with one title, and two others.
    for (title, start) in [("Standup", "10:00"), ("Standup", "10:00"), ("Standup", "10:00"), ("Review", "11:00"), ("Lunch", "12:00")] {
        s.run("event.create", &json!({"summary": title, "start": format!("2026-12-03T{start}"), "end": format!("2026-12-03T{start}")})).unwrap();
    }
    let week = json!({"from": "2026-12-03", "to": "2026-12-03"});
    let whole = page(&mut s, "list_events", Some("events"), "uid", week.clone());
    assert_eq!(whole.len(), 5);
    let r = s.agent_read("list_events", &week).unwrap();
    assert_eq!(r["total"], 5, "{r}");
    let mut a = week.clone();
    a["limit"] = json!(2);
    let first = s.agent_read("list_events", &a).unwrap();
    assert_eq!((first["events"].as_array().map(Vec::len), &first["total"]), (Some(2), &json!(5)), "{first}");
    assert_eq!(pages(&mut s, "list_events", Some("events"), "uid", week.clone(), 2), whole);
    a["offset"] = json!(5);
    assert!(s.agent_read("list_events", &a).unwrap()["events"].as_array().unwrap().is_empty());
    for junk in [json!(-1), json!("two"), json!(null)] {
        let r = s.agent_read("list_events", &json!({"from": "2026-12-03", "to": "2026-12-03", "limit": junk, "offset": junk})).unwrap();
        assert_eq!(r["events"].as_array().map(Vec::len), Some(5), "{r}");
    }
    let r = s.agent_read("list_events", &json!({"from": "2026-12-03", "to": "2026-12-03", "limit": 1_000_000})).unwrap();
    assert_eq!(r["events"].as_array().map(Vec::len), Some(5), "{r}");

    let before = page(&mut s, "list_tasks", None, "uid", json!({})).len();
    for n in 0..5 {
        s.run("task.create", &json!({"title": format!("Chore {n}"), "due": "2026-12-05"})).unwrap();
    }
    let whole = page(&mut s, "list_tasks", None, "uid", json!({}));
    assert_eq!(whole.len(), before + 5);
    assert_eq!(pages(&mut s, "list_tasks", None, "uid", json!({}), 3), whole);
    assert_eq!(page(&mut s, "list_tasks", None, "uid", json!({"limit": 2})), whole[..2]);
    assert!(page(&mut s, "list_tasks", None, "uid", json!({"offset": whole.len()})).is_empty());
    for junk in [json!(-1), json!("two"), json!(null)] {
        assert_eq!(page(&mut s, "list_tasks", None, "uid", json!({"limit": junk, "offset": junk})), whole);
    }
}

/// The same meeting, or task, in several accounts comes in one order however the accounts are kept, or a page
/// of the next call (a session of its own, MailCraft closed) could repeat one and miss another.
#[test]
fn events_and_tasks_that_tie_come_in_one_order() {
    let mut s = sample_session("agents-paging-ties");
    let mut accounts = vec!["sample".to_string()];
    for n in 0..5 {
        let r = s.run("account.add", &json!({"email": format!("a{n}@studio.example"), "local": true})).unwrap();
        accounts.push(r["account"].as_str().unwrap().to_string());
    }
    for a in &accounts {
        s.run("event.create", &json!({"account": a, "summary": "Standup", "start": "2026-12-03T10:00", "end": "2026-12-03T10:30"})).unwrap();
        s.run("task.create", &json!({"account": a, "title": "Tie"})).unwrap();
    }
    for t in s.pim.values_mut().flat_map(|p| &mut p.tasks).filter(|t| t.task.title == "Tie") {
        t.task.uid = "tie".into();
    }
    accounts.sort();
    for order in ["due", "priority", "title", "modified"] {
        s.run("task.arrange", &json!({"by": order})).unwrap();
        assert_eq!(page(&mut s, "list_tasks", None, "account", json!({"query": "Tie"})), accounts, "{order}");
    }
    assert_eq!(page(&mut s, "list_events", Some("events"), "account", json!({"from": "2026-12-03", "to": "2026-12-03"})), accounts);
}
