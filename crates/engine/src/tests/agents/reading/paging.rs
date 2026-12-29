//! Past the first answer: `offset` in a search, and `limit` and `offset` in the calendar and the tasks.

use super::*;

/// What `tool` lists under `field`, as `args` ask, each one's `id`.
fn page(s: &mut Session, tool: &str, field: &str, id: &str, args: Value) -> Vec<String> {
    let r = s.agent_read(tool, &args).unwrap();
    r[field].as_array().unwrap().iter().map(|x| x[id].as_str().unwrap().to_string()).collect()
}

/// Every page of `size` the tool gives, put together.
fn pages(s: &mut Session, tool: &str, field: &str, id: &str, args: Value, size: usize) -> Vec<String> {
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
    let whole = page(&mut s, "search_mail", "messages", "key", q.clone());
    assert_eq!(whole.len(), 5);
    assert_eq!(s.agent_read("search_mail", &q).unwrap()["found"], 5);
    assert_eq!(pages(&mut s, "search_mail", "messages", "key", q.clone(), 2), whole, "the pages make the whole, none twice or missing");
    let past = s.agent_read("search_mail", &json!({"query": "paging", "offset": 5})).unwrap();
    assert!(past["messages"].as_array().unwrap().is_empty() && past["found"] == 5, "{past}");
    // Junk where a number goes is the default.
    for junk in [json!(-1), json!("two"), json!(null), json!(1.5)] {
        assert_eq!(page(&mut s, "search_mail", "messages", "key", json!({"query": "paging", "offset": junk})), whole);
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
    let whole = page(&mut s, "list_events", "events", "uid", week.clone());
    assert_eq!(whole.len(), 5);
    let r = s.agent_read("list_events", &week).unwrap();
    assert_eq!(r["total"], 5, "{r}");
    let mut a = week.clone();
    a["limit"] = json!(2);
    let first = s.agent_read("list_events", &a).unwrap();
    assert_eq!((first["events"].as_array().map(Vec::len), &first["total"]), (Some(2), &json!(5)), "{first}");
    assert_eq!(pages(&mut s, "list_events", "events", "uid", week.clone(), 2), whole);
    a["offset"] = json!(5);
    assert!(s.agent_read("list_events", &a).unwrap()["events"].as_array().unwrap().is_empty());
    for junk in [json!(-1), json!("two"), json!(null)] {
        let r = s.agent_read("list_events", &json!({"from": "2026-12-03", "to": "2026-12-03", "limit": junk, "offset": junk})).unwrap();
        assert_eq!(r["events"].as_array().map(Vec::len), Some(5), "{r}");
    }
    let r = s.agent_read("list_events", &json!({"from": "2026-12-03", "to": "2026-12-03", "limit": 1_000_000})).unwrap();
    assert_eq!(r["events"].as_array().map(Vec::len), Some(5), "{r}");

    let before = page(&mut s, "list_tasks", "tasks", "uid", json!({})).len();
    for n in 0..5 {
        s.run("task.create", &json!({"title": format!("Chore {n}"), "due": "2026-12-05"})).unwrap();
    }
    let whole = page(&mut s, "list_tasks", "tasks", "uid", json!({}));
    assert_eq!(whole.len(), before + 5);
    assert_eq!(pages(&mut s, "list_tasks", "tasks", "uid", json!({}), 3), whole);
    assert_eq!(page(&mut s, "list_tasks", "tasks", "uid", json!({"limit": 2})), whole[..2]);
    assert!(page(&mut s, "list_tasks", "tasks", "uid", json!({"offset": whole.len()})).is_empty());
    for junk in [json!(-1), json!("two"), json!(null)] {
        assert_eq!(page(&mut s, "list_tasks", "tasks", "uid", json!({"limit": junk, "offset": junk})), whole);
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
        assert_eq!(page(&mut s, "list_tasks", "tasks", "account", json!({"query": "Tie"})), accounts, "{order}");
    }
    assert_eq!(page(&mut s, "list_events", "events", "account", json!({"from": "2026-12-03", "to": "2026-12-03"})), accounts);
}

/// One answer holds [`crate::agents::TEXT_MAX`] characters or little over, whatever others put in
/// what's read: the pages, shorter than asked, still make the whole.
#[test]
fn an_answer_holds_so_much_and_says_where_the_rest_starts() {
    let most = crate::agents::TEXT_MAX + 5_000;
    let mut s = sample_session("agents-answers-fit");
    // Mail to hundreds of people, with a subject as long.
    let to = (0..300).map(|n| format!("person{n}@studio.example")).collect::<Vec<_>>().join(", ");
    for n in 0..60 {
        let key = next_key(&s, "sample", "INBOX");
        let raw =
            format!("From: Kai <kai@archive.example>\r\nTo: {to}\r\nCc: {to}\r\nSubject: {n} {}\r\n\r\nthe paging word\r\n", "long ".repeat(200));
        file_whole(&mut s, key, raw.as_bytes());
    }
    // A meeting with as many guests each day, and tasks with long notes.
    let guests: Vec<_> = (0..300)
        .map(|n| mailcraft_model::ical::Attendee { email: format!("person{n}@studio.example"), partstat: "ACCEPTED".into(), ..Default::default() })
        .collect();
    for day in 1..=20 {
        s.run("event.create", &json!({"summary": "All hands", "start": format!("2026-12-{day:02}T10:00"), "end": format!("2026-12-{day:02}T11:00")}))
            .unwrap();
        s.run("task.create", &json!({"title": format!("Task {day}"), "notes": "n".repeat(9_000), "account": "sample"})).unwrap();
        s.run("task.create", &json!({"title": format!("Other {day}"), "notes": "n".repeat(9_000), "account": "sample"})).unwrap();
    }
    for e in s.pim.values_mut().flat_map(|p| &mut p.events).filter(|e| e.event.summary == "All hands") {
        e.event.attendees.clone_from(&guests);
        // As long an answer and as long an organizer as an invitation cares to have.
        e.event.attendees[0].partstat = "A".repeat(200_000);
        e.event.organizer = Some(mailcraft_model::ical::Attendee { email: "o".repeat(200_000), ..Default::default() });
    }
    for (tool, field, id, args, all) in [
        ("list_messages", "messages", "key", json!({"limit": 200}), "total"),
        ("search_mail", "messages", "key", json!({"query": "paging", "limit": 200}), "found"),
        ("list_events", "events", "start", json!({"from": "2026-12-01", "to": "2026-12-31"}), "total"),
        ("list_tasks", "tasks", "uid", json!({}), "total"),
    ] {
        let (mut seen, mut at, mut pages) = (std::collections::HashSet::new(), json!(0), 0);
        while !at.is_null() {
            let mut a = args.clone();
            a["offset"] = at;
            let r = s.agent_read(tool, &a).unwrap();
            assert!(r.to_string().chars().count() <= most, "{tool}: {}", r.to_string().len());
            assert!(r[field].as_array().unwrap().iter().all(|x| seen.insert(x[id].to_string())), "{tool}: one given twice");
            assert!(pages < 20, "{tool}: no end");
            (at, pages) = (r["nextOffset"].clone(), pages + 1);
            if at.is_null() {
                assert_eq!(r[all], seen.len(), "{tool}: every one of them");
            }
        }
        assert!(pages > 1, "{tool}: {pages}");
    }
    let r = s.agent_read("list_events", &json!({"from": "2026-12-01", "to": "2026-12-01"})).unwrap();
    let e = r["events"].as_array().unwrap().iter().find(|e| e["title"] == "All hands").unwrap();
    assert_eq!((e["guests"].as_array().unwrap().len(), &e["guestsLeftOut"]), (200, &json!(100)));

    // Everything with someone, each part of it kept to its room, what's left out counted.
    let r = s.agent_read("everything_with", &json!({"email": "person7@studio.example"})).unwrap();
    assert!(r.to_string().chars().count() <= most, "{}", r.to_string().len());
    let given: u64 = r["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["messages"].as_array().unwrap().len() as u64 + t["messagesLeftOut"].as_u64().unwrap_or(0))
        .sum();
    assert!(given > 0 && (given == 60 || r["leftOut"]["conversations"].as_u64() > Some(0)), "{given} {}", r["leftOut"]);
    let people = r["people"].as_array().unwrap().len() as u64;
    assert_eq!(people + r["leftOut"]["people"].as_u64().unwrap(), 300, "every one counted: the others and Kai");
}

/// An account with folders by the thousand gives those there's room for, and the rest when asked.
#[test]
fn an_accounts_folders_go_on_past_the_first_answer() {
    let mut s = sample_session("agents-many-folders");
    let had = s.accounts[0].folders.len();
    for n in 0..5_000 {
        let folder = mailcraft_model::Folder { account: "sample".into(), path: format!("Clients/{n:05}"), selectable: true, ..Default::default() };
        s.accounts[0].folders.push(folder);
    }
    let r = s.agent_read("list_accounts", &json!({})).unwrap();
    assert!(r.to_string().chars().count() <= crate::agents::TEXT_MAX + 5_000, "{}", r.to_string().len());
    let (mut paths, mut a) = (Vec::new(), r[0].clone());
    loop {
        paths.extend(a["folders"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap().to_string()));
        assert_eq!(a["foldersLeftOut"].as_u64().unwrap_or(0) as usize, had + 5_000 - paths.len());
        let Some(at) = a["nextOffset"].as_u64() else { break };
        a = s.agent_read("list_accounts", &json!({"account": "sample", "offset": at})).unwrap()[0].clone();
    }
    assert_eq!(paths, s.accounts[0].folders.iter().map(|f| f.path.clone()).collect::<Vec<_>>());
    assert!(s.agent_read("list_accounts", &json!({"offset": 5})).is_err(), "whose folders isn't said");
    s.prefs.agents_hidden = vec!["sample".into()];
    assert_eq!(s.agent_read("list_accounts", &json!({"account": "sample"})).unwrap_err(), "no account `sample`");
}
