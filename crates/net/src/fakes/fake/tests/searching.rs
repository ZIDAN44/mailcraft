//! Issue #4: searching the server and showing more, against the in-memory server.

use super::*;

/// Issue #4: the search box's words as IMAP SEARCH keys; what IMAP can't ask is left out.
#[test]
fn a_query_becomes_imap_search_keys() {
    use crate::sync::{SearchArg, imap_criteria};
    let a = |s: &str| SearchArg::Atom(s.into());
    let st = |s: &str| SearchArg::Str(s.into());
    assert_eq!(imap_criteria("quarterly", None), Some(vec![a("TEXT"), st("quarterly")]));
    assert_eq!(
        imap_criteria("from:ana subject:\"the plan\" -draft is:unread", None),
        Some(vec![a("FROM"), st("ana"), a("SUBJECT"), st("the plan"), a("NOT"), a("TEXT"), st("draft"), a("UNSEEN")])
    );
    assert_eq!(imap_criteria("is:flagged -is:unread", None), Some(vec![a("FLAGGED"), a("SEEN")]));
    assert_eq!(imap_criteria("has:attachment", None), None, "nothing IMAP can ask");
    assert_eq!(imap_criteria("", None), None);
    assert_eq!(imap_criteria("Grüße", None), Some(vec![a("TEXT"), st("grüße")]));
    // Sizes; a list as nested ORs (left to the list when one name is several words).
    assert_eq!(imap_criteria("larger:1KB -smaller:10", None), Some(vec![a("LARGER"), a("1024"), a("NOT"), a("SMALLER"), a("10")]));
    assert_eq!(
        imap_criteria("from:ana,jun,\"zoe park\"", None),
        Some(vec![a("OR"), a("FROM"), st("ana"), a("OR"), a("FROM"), st("jun"), a("FROM"), st("zoe park")])
    );
    assert_eq!(imap_criteria("-to:ana,jun", None), Some(vec![a("NOT"), a("OR"), a("TO"), st("ana"), a("TO"), st("jun")]));
    assert_eq!(
        imap_criteria("from:ana,jun lee", None),
        Some(vec![a("TEXT"), st("lee")]).map(|v| [vec![a("OR"), a("FROM"), st("ana"), a("FROM"), st("jun")], v].concat())
    );
    // `OR` across fields is IMAP's OR; a group is left to the list, which checks what comes back,
    // unless it's plain "and" (spread out).
    assert_eq!(imap_criteria("from:ana OR subject:plan", None), Some(vec![a("OR"), a("FROM"), st("ana"), a("SUBJECT"), st("plan")]));
    assert_eq!(imap_criteria("(from:ana is:unread) OR subject:plan budget", None), Some(vec![a("TEXT"), st("budget")]));
    assert_eq!(imap_criteria("(from:ana is:unread)", None), Some(vec![a("FROM"), st("ana"), a("UNSEEN")]));
    assert_eq!(imap_criteria("-(from:ana is:unread)", None), None);
    assert_eq!(
        mailcraft_jmap::search_filter("from:ana OR subject:plan", None),
        Some(serde_json::json!({"operator": "AND", "conditions": [{"operator": "OR", "conditions": [{"from": "ana"}, {"subject": "plan"}]}]}))
    );
    // Issue #28: Thunderbird's keywords are asked as they are (they were left out); what isn't an
    // atom can't be.
    assert_eq!(
        imap_criteria("keyword:to=20do -keyword:&x-moz-ab12", None),
        Some(vec![a("KEYWORD"), a("to=20do"), a("NOT"), a("KEYWORD"), a("&x-moz-ab12")])
    );
    assert_eq!(imap_criteria("keyword:a]b", None), None);
    // A follow-up marked complete: the keyword on mail not flagged again; negated, left to the
    // list (NOT of both would need an OR).
    assert_eq!(imap_criteria("is:complete", None), Some(vec![a("KEYWORD"), a("$FollowUpComplete"), a("UNFLAGGED")]));
    assert_eq!(imap_criteria("-is:complete", None), None);
    assert_eq!(
        mailcraft_jmap::search_filter("is:complete", None),
        Some(serde_json::json!({"operator": "AND", "conditions": [{"hasKeyword": "$FollowUpComplete"}, {"notKeyword": "$flagged"}]}))
    );
    assert_eq!(mailcraft_jmap::search_filter("-is:complete", None), None);
    // Files' names are asked of the whole text, which finds more: so only when they're wanted,
    // never negated (NOT TEXT would leave out mail that only mentions the name).
    assert_eq!(imap_criteria("attachment:plan", None), Some(vec![a("TEXT"), st("plan")]));
    assert_eq!(imap_criteria("budget -attachment:plan", None), Some(vec![a("TEXT"), st("budget")]));
    assert_eq!(imap_criteria("-attachment:plan,draft", None), None);
    assert_eq!(imap_criteria("-attachment:plan,draft budget", None), Some(vec![a("TEXT"), st("budget")]));
    assert_eq!(
        mailcraft_jmap::search_filter("budget -attachment:plan -attachment:\"q3 plan\"", None),
        Some(serde_json::json!({"operator": "AND", "conditions": [{"text": "budget"}]}))
    );
    assert_eq!(mailcraft_jmap::search_filter("-attachment:plan", None), None);
    assert_eq!(
        mailcraft_jmap::search_filter("keyword:r=c3=bcckfrage", None),
        Some(serde_json::json!({"operator": "AND", "conditions": [{"hasKeyword": "r=c3=bcckfrage"}]}))
    );
}

/// Issue #179: a date asked of every kind of server, as its period: IMAP's days by the Date:
/// (the day the period ends on left out), JMAP's and Exchange's times; and a date alone is
/// something to ask.
#[test]
fn a_date_is_asked_of_the_server() {
    use crate::sync::{SearchArg, imap_criteria, word_query};
    use serde_json::json;
    let a = |s: &str| SearchArg::Atom(s.into());
    let (from, to) = (1_604_275_200, 1_704_067_200); // 2020-11-02, 2024-01-01 (UTC midnights)
    assert_eq!(imap_criteria("before:2024-01-01", Some((None, Some(to)))), Some(vec![a("SENTBEFORE"), a("1-Jan-2024")]));
    assert_eq!(
        imap_criteria("from:ana", Some((Some(from), Some(to + 3600)))),
        Some(vec![a("SENTSINCE"), a("2-Nov-2020"), a("SENTBEFORE"), a("2-Jan-2024"), a("FROM"), SearchArg::Str("ana".into())]),
        "a period ending part-way through a day takes that day in"
    );
    assert_eq!(imap_criteria("is:important", Some((None, None))), None, "nothing to ask");
    assert_eq!(
        mailcraft_jmap::search_filter("before:2024-01-01", Some((Some(from), Some(to)))),
        Some(json!({"operator": "AND", "conditions": [{"after": "2020-11-02T00:00:00Z"}, {"before": "2024-01-01T00:00:00Z"}]}))
    );
    let words = word_query("before:2024-01-01", Some((None, Some(to)))).unwrap();
    assert_eq!((words.text.as_str(), words.after, words.before), ("", None, Some(to)));
}

/// Gap #7: the query as Exchange's KQL/AQS words with the read, flag and attachment
/// conditions apart, and as a JMAP filter. What a user types can't break out of a word: quotes
/// and backslashes are dropped, a word spelled like an operator is quoted.
#[test]
fn a_query_becomes_exchange_words_and_a_jmap_filter() {
    use crate::sync::{WordQuery, word_query};
    use serde_json::json;
    let w = |text: &str| WordQuery { text: text.into(), ..Default::default() };
    assert_eq!(word_query("quarterly", None), Some(w("quarterly")));
    assert_eq!(
        word_query("from:ana subject:\"the plan\" -draft is:unread", None),
        Some(WordQuery { text: "from:ana subject:\"the plan\" NOT draft".into(), unread: Some(true), ..Default::default() })
    );
    assert_eq!(
        word_query("is:flagged -is:unread has:attachment", None),
        Some(WordQuery { unread: Some(false), flagged: Some(true), attachment: Some(true), ..Default::default() })
    );
    assert_eq!(word_query("", None), None);
    assert_eq!(word_query("is:important", None), None, "nothing Exchange's searches ask");
    assert_eq!(word_query("OR NOT", None), Some(w("or not")), "words, lowercased by the parser: not operators");
    assert_eq!(word_query("a(b) ana@x.example", None).map(|q| q.text), Some("a b ana x.example".into()), "the parser's own words");
    for hostile in ["subject:\"a\\\" OR from:x\" a(b)", "\"\"", "\\\"", "from:\"", "x\" OR \"y", "\u{0}\"\r\n", "-\"-\""] {
        let Some(q) = word_query(hostile, None) else { continue };
        assert_eq!(q.text.matches('"').count() % 2, 0, "{hostile:?} → {:?}", q.text);
        assert!(!q.text.contains('\\') && !q.text.contains("\"\"") && !q.text.chars().any(char::is_control), "{hostile:?} → {:?}", q.text);
    }
    let long = "x".repeat(5000);
    assert!(word_query(&long, None).unwrap().text.len() <= 202);
    let read = WordQuery { unread: Some(true), ..Default::default() };
    assert!(read.admits(&mailcraft_model::Flags::default(), false));
    assert!(!read.admits(&mailcraft_model::Flags { seen: true, ..Default::default() }, false));

    assert_eq!(
        mailcraft_jmap::search_filter("from:ana -draft is:unread is:flagged", None),
        Some(json!({"operator": "AND", "conditions": [
            {"from": "ana"},
            {"operator": "NOT", "conditions": [{"text": "draft"}]},
            {"notKeyword": "$seen"},
            {"hasKeyword": "$flagged"},
        ]}))
    );
    assert_eq!(
        mailcraft_jmap::search_filter("-is:unread has:attachment", None),
        Some(json!({"operator": "AND", "conditions": [{"hasKeyword": "$seen"}, {"hasAttachment": true}]}))
    );
    assert_eq!(mailcraft_jmap::search_filter("is:important", None), None);
    assert_eq!(mailcraft_jmap::search_filter("", None), None);
    // Sizes (minSize is at least, so one more byte), and a list as OR.
    assert_eq!(
        mailcraft_jmap::search_filter("larger:1KB smaller:2KB from:ana,\"zoe park\"", None),
        Some(json!({"operator": "AND", "conditions": [
            {"minSize": 1025},
            {"maxSize": 2048},
            {"operator": "OR", "conditions": [{"from": "ana"}, {"from": "zoe park"}]},
        ]}))
    );
}

/// Issue #4: mail past what's kept is found on the server. A folder keeps its newest 10 of
/// 30; searching the server finds an old one by a word of its body (and one by a word in
/// UTF-8, sent as a literal), brings it into the list, and then shows more fills in the
/// newest of the rest without skipping what's around the found one.
#[test]
fn mail_past_whats_kept_is_found_and_shown_more() {
    let st = State::new();
    {
        let mut s = st.lock().unwrap();
        for n in 1..=30 {
            let body = if n == 3 { "Grüße und needle-three".to_string() } else { format!("body {n}") };
            s.add_raw("INBOX", format!("Subject: Message {n}\r\nMessage-ID: <m{n}@x>\r\n\r\n{body}\r\n").into_bytes());
        }
    }
    let store = store("past-kept");
    let mut c = login(&st);
    sync_folder(&mut c, &store, "a1", "INBOX", &SyncOptions { window: 10, prefetch: 0, ..Default::default() }).unwrap();
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 10);

    let find = |c: &mut Client<Fake>, criteria: &[crate::sync::SearchArg]| {
        let (mut keys, mut new) = (Vec::new(), 0);
        crate::sync::find_on_server(c, &store, ("a1", 0), "INBOX", criteria, 500, &mut |k, n| {
            keys.extend(k);
            new += n;
            true
        })
        .unwrap();
        (keys, new)
    };
    let criteria = crate::sync::imap_criteria("needle-three", None).unwrap();
    let (keys, new) = find(&mut c, &criteria);
    assert_eq!((keys.iter().map(|k| k.uid).collect::<Vec<_>>(), new), (vec![3], 1));
    let kept = store.load_folder("a1", "INBOX").unwrap();
    assert!(kept.messages.iter().any(|m| m.subject == "Message 3") && kept.messages.len() == 11);
    // Found again: nothing new to bring in.
    assert_eq!(find(&mut c, &criteria), (keys.clone(), 0));
    // A word in UTF-8: sent as a literal with CHARSET UTF-8.
    let (keys, _) = find(&mut c, &crate::sync::imap_criteria("Grüße", None).unwrap());
    assert_eq!(keys.iter().map(|k| k.uid).collect::<Vec<_>>(), [3]);
    assert!(st.lock().unwrap().log.iter().any(|l| l.ends_with("UID SEARCH CHARSET UTF-8 1:30 TEXT ")), "a literal follows");
    // Nothing found: nothing changes.
    assert_eq!(find(&mut c, &crate::sync::imap_criteria("absent", None).unwrap()), (vec![], 0));

    // Show more: 10 more, the newest of what isn't kept (20 down to 11), the found one kept.
    sync_folder(&mut c, &store, "a1", "INBOX", &SyncOptions { window: 20, prefetch: 0, ..Default::default() }).unwrap();
    let mut uids: Vec<u32> = store.load_folder("a1", "INBOX").unwrap().messages.iter().map(|m| m.key.uid).collect();
    uids.sort_unstable();
    assert_eq!(uids, [3].into_iter().chain(12..=30).collect::<Vec<u32>>(), "the newest of the rest, up to 20 in all");
    // The usual window again: nothing is dropped.
    sync_folder(&mut c, &store, "a1", "INBOX", &SyncOptions { window: 10, prefetch: 0, ..Default::default() }).unwrap();
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 20);
}

/// Issue #4: a large folder is searched newest first, a range of message numbers at a time
/// (the ranges growing while the server is quick), each range's finds handed on at once, and
/// the search can stop between two ranges.
#[test]
fn a_large_folder_is_searched_a_range_at_a_time_and_can_stop() {
    let st = State::new();
    {
        let mut s = st.lock().unwrap();
        for n in 1..=3000 {
            let body = if n % 100 == 0 { format!("needle {n}") } else { format!("body {n}") };
            s.add_raw("INBOX", format!("Subject: Message {n}\r\nMessage-ID: <r{n}@x>\r\n\r\n{body}\r\n").into_bytes());
        }
    }
    let store = store("search-ranges");
    let mut c = login(&st);
    sync_folder(&mut c, &store, "a1", "INBOX", &SyncOptions { window: 10, prefetch: 0, ..Default::default() }).unwrap();
    let criteria = crate::sync::imap_criteria("needle", None).unwrap();
    let searches = |st: &Arc<Mutex<State>>| -> Vec<String> {
        st.lock().unwrap().log.iter().filter(|l| l.contains("UID SEARCH") && l.contains("TEXT")).cloned().collect()
    };

    let mut batches: Vec<Vec<u32>> = Vec::new();
    let total = crate::sync::find_on_server(&mut c, &store, ("a1", 0), "INBOX", &criteria, 500, &mut |k, _| {
        batches.push(k.iter().map(|k| k.uid).collect());
        true
    })
    .unwrap();
    assert_eq!(total, 30);
    let asked = searches(&st);
    assert!(asked[0].contains(" 2501:3000 TEXT ") && asked[1].contains(" 1501:2500 TEXT ") && asked[2].contains(" 1:1500 TEXT "), "{asked:?}");
    assert_eq!(batches.iter().map(Vec::len).collect::<Vec<_>>(), [5, 10, 15], "each range's finds as they come");
    assert_eq!(batches[0], [2600, 2700, 2800, 2900, 3000]);
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 10 + 30 - 1, "3000 was kept already");

    // Stopped after the first range: nothing more is asked.
    st.lock().unwrap().log.clear();
    let mut calls = 0;
    crate::sync::find_on_server(&mut c, &store, ("a1", 0), "INBOX", &criteria, 500, &mut |_, _| {
        calls += 1;
        false
    })
    .unwrap();
    assert_eq!((calls, searches(&st).len()), (1, 1));
    // The cap: the newest 12 only, and no range asked past it.
    st.lock().unwrap().log.clear();
    let mut uids = Vec::new();
    crate::sync::find_on_server(&mut c, &store, ("a1", 0), "INBOX", &criteria, 12, &mut |k, _| {
        uids.extend(k.iter().map(|k| k.uid));
        true
    })
    .unwrap();
    uids.sort_unstable();
    assert_eq!(uids, (19..=30).map(|n| n * 100).collect::<Vec<u32>>());
    assert_eq!(searches(&st).len(), 2);
}

/// Issue #4: Esc (the search box cleared) stops a server search that's still going: the
/// account answers that it's done, stops asking, and goes on with its other work.
#[test]
fn a_server_search_stops_when_its_no_longer_wanted() {
    let st = State::new();
    {
        let mut s = st.lock().unwrap();
        for n in 1..=20_000 {
            s.add_raw("INBOX", format!("Subject: M{n}\r\nMessage-ID: <s{n}@x>\r\n\r\nbody {n}\r\n").into_bytes());
        }
    }
    let port = serve_tcp(&st);
    let store = store("search-stop");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 10, offline: 0, offline_mb: mailcraft_model::OFFLINE_MB });
    let account = imap_account(port, 1);
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    // Slow searching, as a server reading every message.
    {
        let mut s = st.lock().unwrap();
        s.search_delay = Duration::from_millis(1000);
        s.log.clear();
    }
    pool.submit(Job::SearchServer { account: "a1".into(), folders: vec!["INBOX".into()], query: "nowhere".into(), search: 7 });
    events_until(&pool, "the search on the server", |_| st.lock().unwrap().log.iter().any(|l| l.contains("TEXT")));
    pool.submit(Job::StopSearch);
    until(&pool, "done", |e| matches!(e, Event::ServerSearched { done: true, error: None, .. }));
    let asked = st.lock().unwrap().log.iter().filter(|l| l.contains("TEXT")).count();
    // A second range may have gone before the stop came; never the rest (a second each, the
    // ranges not growing: forty of them).
    assert!(asked <= 3, "stopped between two ranges, not after the folder's 20 000: {asked}");
    // The account goes on.
    st.lock().unwrap().search_delay = Duration::ZERO;
    pool.submit(Job::SyncFolder { account: "a1".into(), folder: "INBOX".into() });
    until(&pool, "synced", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Issue #179: a search asked right after a change is the server's after that change. Mail
/// deleted, then searched for at once, isn't found again (the change went the long way round,
/// through the pool's thread for changes, and the search overtook it).
#[test]
fn a_search_comes_after_the_changes_before_it() {
    let st = State::new();
    {
        let mut s = st.lock().unwrap();
        for n in 1..=20 {
            s.add_raw("INBOX", format!("Subject: Old {n}\r\nMessage-ID: <o{n}@x>\r\n\r\nbody needle\r\n").into_bytes());
        }
    }
    let port = serve_tcp(&st);
    let store = store("search-after-change");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 50, offline: 0, offline_mb: mailcraft_model::OFFLINE_MB });
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let keys: Vec<MessageKey> = store.load_folder("a1", "INBOX").unwrap().messages.iter().map(|m| m.key.clone()).collect();
    assert_eq!(keys.len(), 20);
    for round in 1..=5u64 {
        let gone: Vec<MessageKey> = keys.iter().filter(|k| k.uid % 5 == (round % 5) as u32).cloned().collect();
        pool.submit(Job::Apply { account: "a1".into(), op: Op::Expunge { keys: gone.clone() } });
        pool.submit(Job::SearchServer { account: "a1".into(), folders: vec!["INBOX".into()], query: "needle".into(), search: round });
        let seen = until(&pool, "searched", |e| matches!(e, Event::ServerSearched { done: true, .. }));
        let found: Vec<&MessageKey> =
            seen.iter().flat_map(|e| if let Event::ServerSearched { keys, .. } = e { keys.iter().collect() } else { Vec::new() }).collect();
        assert!(!found.iter().any(|k| gone.contains(k)), "round {round}: found again {found:?}");
    }
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Issue #4 through the worker: Show more keeps the folder's larger window across syncs
/// (windows.json), and a server search answers with what it found, in the list.
#[test]
fn show_more_and_search_the_server_through_the_worker() {
    show_more_and_search("IMAP4rev1 UIDPLUS MOVE CONDSTORE ENABLE QUOTA");
}

/// The same against what Dovecot offers (issue #4: Show more did nothing there): with
/// QRESYNC, a folder's sync takes its quick path, which must keep the larger window too.
#[test]
fn show_more_and_search_with_qresync() {
    show_more_and_search("IMAP4rev1 UIDPLUS MOVE CONDSTORE QRESYNC ENABLE QUOTA ESEARCH");
}

fn show_more_and_search(caps: &'static str) {
    let st = State::new();
    {
        let mut s = st.lock().unwrap();
        s.caps = caps;
        for n in 1..=25 {
            s.add_raw("INBOX", format!("Subject: Message {n}\r\nMessage-ID: <w{n}@x>\r\n\r\nbody needle-{n}\r\n").into_bytes());
        }
    }
    let port = serve_tcp(&st);
    let store = store(if caps.contains("QRESYNC") { "worker-more-qresync" } else { "worker-more" });
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 10, offline: 0, offline_mb: mailcraft_model::OFFLINE_MB });
    let account = imap_account(port, 1);
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 10);

    pool.submit(Job::SearchServer { account: "a1".into(), folders: vec!["INBOX".into()], query: "needle-2".into(), search: 1 });
    let seen = until(&pool, "searched", |e| matches!(e, Event::ServerSearched { done: true, .. }));
    let mut found: Vec<u32> = seen
        .iter()
        .flat_map(|e| match e {
            Event::ServerSearched { keys, error: None, query, .. } if query == "needle-2" => keys.iter().map(|k| k.uid).collect(),
            _ => Vec::new(),
        })
        .collect();
    found.sort_unstable();
    let found = Some(found);
    // "needle-2" is the words "needle" and "2", each found anywhere as IMAP's TEXT finds them
    // (so "needle-12" too).
    assert_eq!(found, Some(vec![2, 12, 20, 21, 22, 23, 24, 25]), "{seen:?}");
    assert!(seen.iter().any(|e| matches!(e, Event::FolderChanged { folder, .. } if folder == "INBOX")));
    assert!(store.load_folder("a1", "INBOX").unwrap().messages.iter().any(|m| m.key.uid == 2));

    pool.submit(Job::MoreMail { account: "a1".into(), folder: "INBOX".into(), more: 5 });
    events_until(&pool, "five more shown", |_| store.load_folder("a1", "INBOX").unwrap().messages.len() >= 17);
    let windows: std::collections::HashMap<String, usize> = store.load_account_doc("a1", "windows.json").unwrap();
    assert_eq!(windows.get("INBOX"), Some(&17), "12 kept (10, and 2 found), 5 more");
    // A later sync keeps them.
    pool.submit(Job::SyncFolder { account: "a1".into(), folder: "INBOX".into() });
    until(&pool, "synced", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 17);
    pool.submit(Job::Remove { account: "a1".into() });
    // Offline: answered at once.
    pool.submit(Job::SearchServer { account: "a1".into(), folders: vec!["INBOX".into()], query: "x".into(), search: 2 });
    until(&pool, "offline answer", |e| matches!(e, Event::ServerSearched { error: Some(_), .. }));
}

/// Found in review: a server search, and a message downloaded, wrote the account's cache with
/// no thought of its removal (as a sync once did): an account removed while its worker searched
/// the server or downloaded a message had its files back, with the folder's list or the message
/// in them. Neither writes anything of it once it's removed.
#[test]
fn a_search_or_a_download_writes_nothing_for_an_account_removed_meanwhile() {
    let st = State::new();
    {
        let mut s = st.lock().unwrap();
        for n in 1..=3000 {
            let body = if n % 100 == 0 { format!("needle {n}") } else { format!("body {n}") };
            s.add_raw("INBOX", format!("Subject: Message {n}\r\nMessage-ID: <g{n}@x>\r\n\r\n{body}\r\n").into_bytes());
        }
    }
    let store = store("search-removed");
    let mut c = login(&st);
    sync_folder(&mut c, &store, "a1", "INBOX", &SyncOptions { window: 10, prefetch: 0, ..Default::default() }).unwrap();
    let key = store.load_folder("a1", "INBOX").unwrap().messages[0].key.clone();
    let gone = || !store.root().join("a1").exists();
    // As the worker started.
    let seen = store.removals("a1");

    // Removed once the first range's finds are in: the next ones are written nowhere.
    let criteria = crate::sync::imap_criteria("needle", None).unwrap();
    let mut ranges = 0;
    let searched = crate::sync::find_on_server(&mut c, &store, ("a1", seen), "INBOX", &criteria, 500, &mut |_, _| {
        ranges += 1;
        if ranges == 1 {
            store.remove_account("a1").unwrap();
        }
        true
    });
    assert!(gone(), "the folder's list written again (after {ranges} ranges)");
    assert_eq!(ranges, 1, "the search went on for an account removed");
    assert!(searched.is_err());

    // A message coming down: it isn't kept.
    let fetched = crate::sync::fetch_body(&mut c, &store, &key, seen);
    assert!(!store.has_body(&key) && gone(), "the message kept for an account removed");
    assert!(fetched.is_err());
}
