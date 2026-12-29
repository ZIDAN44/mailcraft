//! Reading done away from the session: a search through a big mailbox, all of its texts, its next
//! pages and the rest of one stopped part-way; messages read on another thread; and what changed
//! before the answer.

use std::cell::Cell;

use super::*;
use crate::agents::AgentReading;
use crate::model::dates::Clock;
use crate::sample::big;

/// A made-up mailbox of `messages` in four folders, not indexed.
fn big_mailbox(messages: u32) -> (Session, big::Truth) {
    let store = Store::memory();
    let truth = big::generate(&store, NOW, big::Shape { folders: 4, messages, inbox: messages / 4 }).unwrap();
    (Session::open(Some(store), Clock::new(NOW, 0)), truth)
}

fn reads(s: &Session) -> u64 {
    s.store.as_ref().unwrap().reads()
}

fn search(s: &mut Session, args: Value) -> Value {
    s.agent_read("search_mail", &args).unwrap()
}

/// It read the text of the newest 1,000 messages and no more: an older one was never found, with
/// no way on to it.
#[test]
fn a_search_reads_every_text_and_its_next_page_none_again() {
    let (mut s, truth) = big_mailbox(3_000);
    let r = search(&mut s, json!({"query": big::RARE, "limit": 2}));
    assert_eq!((&r["found"], &r["textsNotRead"]), (&json!(truth.rare), &json!(0)), "{r}");
    assert!(truth.rare > 2 && r["textsRead"].as_u64() > Some(1_000), "{r}");
    let before = reads(&s);
    let next = search(&mut s, json!({"query": big::RARE, "limit": 2, "offset": 2}));
    assert_eq!((reads(&s), &next["found"]), (before, &json!(truth.rare)), "kept for its next page");
    let keys = |r: &Value| r["messages"].as_array().unwrap().iter().map(|m| m["key"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert!(keys(&next).iter().all(|k| !keys(&r).contains(k)), "{next}");

    // Not once the mail changed, nor for long, nor for another search.
    let key = keys(&r).remove(0);
    s.run("mail.move", &json!({"keys": [key], "folder": "Folder 02"})).unwrap();
    assert!(!keys(&search(&mut s, json!({"query": big::RARE}))).contains(&key), "it's elsewhere now");
    let before = reads(&s);
    s.set_clock(NOW + 3_600, 0);
    search(&mut s, json!({"query": big::RARE}));
    assert!(reads(&s) > before, "texts can have come since");
}

/// With the index the window keeps up, no message's source is read, and what's found is the same.
#[test]
fn a_search_asks_the_index_where_there_is_one() {
    let (mut s, truth) = big_mailbox(3_000);
    let phrase = format!("\"{}\"", big::PHRASE);
    let queries = [(big::RARE, truth.rare), (phrase.as_str(), truth.phrase), (big::CJK, truth.cjk), ("has:attachment", truth.files)];
    let read: Vec<Value> = queries.iter().map(|(q, _)| search(&mut s, json!({"query": q, "limit": 200}))).collect();
    big::index(s.store.as_ref().unwrap(), big::ACCOUNT).unwrap();
    let mut s = Session::open(s.store.clone(), Clock::new(NOW, 0));
    let before = reads(&s);
    for ((q, found), read) in queries.iter().zip(read) {
        let r = search(&mut s, json!({"query": q, "limit": 200}));
        assert_eq!(r["found"], json!(found), "{q}");
        if *q != "has:attachment" {
            let keys = |r: &Value| r["messages"].as_array().unwrap().iter().map(|m| m["key"].clone()).collect::<Vec<_>>();
            assert_eq!(keys(&r), keys(&read), "{q}");
        }
        assert_eq!(r["textsNotRead"], 0, "{q}");
    }
    assert_eq!(reads(&s), before, "its words are in the index");
    // Past what the index keeps of a long message, its own text is read.
    assert_eq!(search(&mut s, json!({"query": big::FAR}))["found"], json!(truth.far));
}

/// Its time run out, a search says how many texts it left, and the same one asked again goes on
/// from there.
#[test]
fn a_search_stopped_part_way_goes_on_where_it_stopped() {
    let (mut s, truth) = big_mailbox(1_200);
    let some = |n: usize| {
        let left = Cell::new(n);
        move || left.replace(left.get().saturating_sub(1)) > 0
    };
    let args = json!({"query": big::RARE, "limit": 200});
    let mut read = 0;
    let mut last = usize::MAX;
    for _ in 0..20 {
        let r = s.agent_read_while("search_mail", &args, &some(400)).unwrap();
        let left = usize::try_from(r["textsNotRead"].as_u64().unwrap()).unwrap();
        assert!(left < last, "{left} of {last}");
        read = usize::try_from(r["textsRead"].as_u64().unwrap()).unwrap();
        last = left;
        if left == 0 {
            assert_eq!(r["found"], json!(truth.rare), "each found once");
            break;
        }
    }
    let whole = Session::open(s.store.clone(), Clock::new(NOW, 0)).agent_read("search_mail", &args).unwrap();
    assert_eq!((last, json!(read)), (0, whole["textsRead"].clone()), "none read twice");
}

/// Pages past the first go by what the first found: a text read since can belong before them, and
/// they'd give some of it twice and never that one. The first goes on with the rest, for as long
/// as it takes.
#[test]
fn the_pages_of_a_search_not_done_agree() {
    let (mut s, truth) = big_mailbox(1_200);
    let some = |n: usize| {
        let left = Cell::new(n);
        move || left.replace(left.get().saturating_sub(1)) > 0
    };
    let args = |offset: usize| json!({"query": big::RARE, "limit": 1, "offset": offset});
    let first = s.agent_read_while("search_mail", &args(0), &some(600)).unwrap();
    assert!(first["textsNotRead"].as_u64() > Some(0) && first["found"].as_u64() > Some(1), "{first}");
    let before = reads(&s);
    let next = s.agent_read("search_mail", &args(1)).unwrap();
    assert_eq!((reads(&s), &next["found"], &next["textsNotRead"]), (before, &first["found"], &first["textsNotRead"]));
    assert_ne!(next["messages"], first["messages"]);
    // Four minutes between one go and the next: it isn't begun again from nothing.
    let mut left = u64::MAX;
    for n in 1..20 {
        s.set_clock(NOW + 240 * n, 0);
        let r = s.agent_read_while("search_mail", &args(0), &some(100)).unwrap();
        let now = r["textsNotRead"].as_u64().unwrap();
        assert!(now < left, "{now} of {left}");
        left = now;
        if left == 0 {
            assert_eq!(r["found"], json!(truth.rare));
            break;
        }
    }
    assert_eq!(left, 0);
}

/// Out of time before every folder's list was read: those are said, and the same search goes on
/// with them. What finds nothing more by being asked again says them too.
#[test]
fn folders_there_was_no_time_for_are_said() {
    let (mut s, truth) = big_mailbox(400);
    s.cache.clear();
    let args = json!({"query": big::RARE});
    let r = s.agent_read_while("search_mail", &args, &|| false).unwrap();
    let late = r["notSearched"].as_array().unwrap().len();
    assert!(late >= 3 && r["notSearched"][0]["why"].as_str().unwrap().contains("time"), "{r}");
    assert_eq!((&r["textsNotRead"], &r["unfinished"]), (&json!(0), &json!(true)), "no text left, and not done");
    let r = search(&mut s, args);
    assert_eq!((&r["found"], r.get("notSearched"), &r["textsNotRead"]), (&json!(truth.rare), None, &json!(0)), "{r}");
    assert!(r.get("unfinished").is_none(), "{r}");
    for (tool, args) in [("search_mail", json!({"messageIds": ["a@b"]})), ("everything_with", json!({"email": "a@b.example"}))] {
        s.cache.clear();
        let r = s.agent_read_while(tool, &args, &|| false).unwrap();
        assert_eq!(r["notSearched"].as_array().map(Vec::len), Some(late), "{tool}: {r}");
    }
}

/// One that goes on and is given up, or is asked twice at once, loses nothing of what was found:
/// the next goes on from there, and the pages are those of the one that got furthest.
#[test]
fn a_search_given_up_part_way_keeps_what_it_had() {
    let (mut s, _) = big_mailbox(1_200);
    let some = |n: usize| {
        let left = Cell::new(n);
        move || left.replace(left.get().saturating_sub(1)) > 0
    };
    let args = |offset: usize| json!({"query": big::RARE, "limit": 1, "offset": offset});
    let first = s.agent_read_while("search_mail", &args(0), &some(600)).unwrap();
    let mut begun = || match s.agent_read_begin("search_mail", &args(0)) {
        AgentReading::Work(work) => work,
        AgentReading::Read(r) => panic!("{r:?}"),
    };
    let (given_up, short, long) = (begun(), begun(), begun());
    drop(given_up);
    let next = s.agent_read("search_mail", &args(1)).unwrap();
    assert_eq!((&next["found"], &next["textsNotRead"]), (&first["found"], &first["textsNotRead"]));
    let long = s.agent_read_end(long.run(&some(200))).unwrap();
    assert!(long["textsNotRead"].as_u64() < first["textsNotRead"].as_u64(), "{long}");
    assert_eq!(s.agent_read_end(short.run(&some(20))).unwrap(), long, "the one that got further");
    assert_eq!(s.agent_read("search_mail", &args(1)).unwrap()["textsNotRead"], long["textsNotRead"]);
}

/// Which mail waits for a reply takes every folder: working that out stops when asked, too, and
/// goes on from there.
#[test]
fn working_out_what_waits_for_a_reply_goes_on() {
    let mut s = sample_session("agents-awaiting-goes-on");
    let args = json!({"query": "is:awaiting"});
    let whole = search(&mut s, args.clone());
    assert!(whole["found"].as_u64() > Some(0));
    s.mail_changed();
    let mut goes = 0;
    loop {
        s.cache.clear();
        // (Time for a folder or two.)
        let left = Cell::new(2usize);
        let r = s.agent_read_while("search_mail", &args, &|| left.replace(left.get().saturating_sub(1)) > 0).unwrap();
        goes += 1;
        if r.get("unfinished").is_none() {
            assert_eq!(r, whole);
            break;
        }
        assert!(goes < 60, "{r}");
    }
    assert!(goes > 5, "{goes}");
}

/// What wasn't looked in is said within an answer's room, however many folders that is.
#[test]
fn many_folders_not_searched_are_counted() {
    let mut s = sample_session("agents-many-late");
    let folder = s.accounts[0].folders[0].clone();
    s.accounts[0].folders.extend((0..3_000).map(|n| mailcraft_model::Folder { path: format!("{n:03000}"), ..folder.clone() }));
    s.cache.clear();
    for (tool, args) in [
        ("search_mail", json!({"query": "the"})),
        ("search_mail", json!({"messageIds": ["a@b"]})),
        ("everything_with", json!({"email": "a@b.example"})),
    ] {
        let r = s.agent_read_while(tool, &args, &|| false).unwrap();
        assert!(r.to_string().len() < 40_000 && r["notSearchedLeftOut"].as_u64() > Some(2_900), "{tool}: {}", r.to_string().len());
    }
}

/// Which mail waits for a reply was worked out with an account's answers in it: kept from agents
/// since, it's worked out again.
#[test]
fn a_search_kept_goes_with_the_accounts_agents_read() {
    let mut s = sample_session("agents-kept-hidden");
    let other = crate::AccountState { config: mailcraft_model::AccountConfig { id: "other".into(), ..Default::default() }, ..s.accounts[0].clone() };
    s.accounts.push(other);
    let args = json!({"query": "is:awaiting", "account": "sample"});
    search(&mut s, args.clone());
    assert!(matches!(s.agent_read_begin("search_mail", &args), AgentReading::Read(_)), "kept");
    s.prefs.agents_hidden = vec!["other".into()];
    assert!(matches!(s.agent_read_begin("search_mail", &args), AgentReading::Work(_)), "not the one the other had a part in");
    // Removed since, the same.
    s.prefs.agents_hidden.clear();
    search(&mut s, args.clone());
    s.accounts.retain(|a| a.config.id != "other");
    assert!(matches!(s.agent_read_begin("search_mail", &args), AgentReading::Work(_)), "nor when it's gone");
}

/// What a query asks that can't be read is said; with nothing else in it, it was every message
/// there is.
#[test]
fn a_search_says_what_it_didnt_understand() {
    let mut s = sample_session("agents-search-unsaid");
    let r = search(&mut s, json!({"query": "from:ana received:2026-13"}));
    assert!(r["found"].as_u64() > Some(0) && r["notUnderstood"][0].as_str().is_some_and(|w| w.contains("received:2026-13")), "{r}");
    let e = s.agent_read("search_mail", &json!({"query": "received:2026-13"})).unwrap_err();
    assert!(e.contains("received:2026-13") && e.contains("date"), "{e}");
    assert!(search(&mut s, json!({"query": "from:ana"})).get("notUnderstood").is_none());
}

/// `is:awaiting` found nothing ever: it's worked out as the search box works it out.
#[test]
fn a_search_finds_what_waits_for_a_reply() {
    let mut s = sample_session("agents-search-awaiting");
    let waiting: Vec<String> = s.awaiting_replies().iter().map(|k| k.to_id()).collect();
    assert!(!waiting.is_empty());
    let r = search(&mut s, json!({"query": "is:awaiting"}));
    let mut found: Vec<&str> = r["messages"].as_array().unwrap().iter().map(|m| m["key"].as_str().unwrap()).collect();
    let mut waiting: Vec<&str> = waiting.iter().map(String::as_str).collect();
    found.sort_unstable();
    waiting.sort_unstable();
    assert_eq!(found, waiting);
}

/// A message whose text isn't on this computer is searched by its summary, and said to be.
#[test]
fn a_search_counts_what_isnt_downloaded() {
    let mut s = sample_session("agents-search-undownloaded");
    let r = search(&mut s, json!({"query": "zzzqqq"}));
    let before = r["notDownloaded"].as_u64().unwrap();
    let key = s.agent_read("list_messages", &json!({"limit": 1})).unwrap()["messages"][0]["key"].as_str().unwrap().to_string();
    s.store.as_ref().unwrap().remove_body(&mailcraft_model::MessageKey::from_id(&key).unwrap());
    let mut s = Session::open(s.store.clone(), Clock::new(NOW, 0));
    assert_eq!(search(&mut s, json!({"query": "zzzqqq"}))["notDownloaded"], json!(before + 1));
}

/// The work touches nothing of the session: it runs on a thread of its own. An account kept from
/// agents before the answer has it asked again; a session whose window lets them read on, not.
#[test]
fn reading_runs_on_another_thread_and_whats_kept_since_isnt_told() {
    let mut s = sample_session("agents-aside");
    let key = s.agent_read("list_messages", &json!({"limit": 1})).unwrap()["messages"][0]["key"].clone();
    let begun = |s: &mut Session| {
        // (No search is answered from the last one.)
        s.mail_changed();
        [
            ("list_messages", json!({})),
            ("search_mail", json!({"query": "the"})),
            ("read_message", json!({"key": key})),
            ("read_messages", json!({"keys": [key]})),
            ("everything_with", json!({"email": "ana@soundlab.example"})),
        ]
        .map(|(tool, args)| match s.agent_read_begin(tool, &args) {
            AgentReading::Work(work) => (tool, args, std::thread::spawn(move || work.run(&|| true)).join().unwrap()),
            AgentReading::Read(r) => panic!("{tool}: {r:?}"),
        })
    };
    for (tool, args, worked) in begun(&mut s) {
        let there = s.agent_read_end(worked).unwrap();
        assert_eq!(there, s.agent_read(tool, &args).unwrap(), "{tool}");
    }
    let worked = begun(&mut s);
    s.prefs.agents_hidden = vec!["sample".into()];
    for (tool, _, worked) in worked {
        assert!(s.agent_read_end(worked).unwrap_err().contains("ask again"), "{tool}");
    }
    // Removed meanwhile, its mail isn't told either.
    s.prefs.agents_hidden.clear();
    let worked = begun(&mut s);
    s.run("account.remove", &json!({"account": "sample"})).unwrap();
    for (tool, _, worked) in worked {
        assert!(s.agent_read_end(worked).unwrap_err().contains("ask again"), "{tool}");
    }
}

/// Twenty messages that each take long to read: once time's up, the rest are for another call.
/// The first is read whatever it takes.
#[test]
fn messages_not_read_in_time_are_listed() {
    let mut s = sample_session("agents-several-time");
    let inbox = s.agent_read("list_messages", &json!({"limit": 3})).unwrap();
    let keys: Vec<Value> = inbox["messages"].as_array().unwrap().iter().map(|m| m["key"].clone()).collect();
    let r = s.agent_read_while("read_messages", &json!({"keys": keys}), &|| false).unwrap();
    assert_eq!((r["messages"].as_array().map(Vec::len), &r["notRead"]), (Some(1), &json!(keys[1..])));
}

/// An account whose data file is being compacted reads as busy, not as empty, and a search of
/// every account says it left it out.
#[test]
fn a_data_file_being_compacted_is_said() {
    use mailcraft_model::job::{CompactMode, CompactPhase, Work};
    let mut s = sample_session("agents-compacting");
    let key = s.agent_read("list_messages", &json!({"limit": 1})).unwrap()["messages"][0]["key"].clone();
    let compacting = crate::Compacting { mode: CompactMode::Manual, phase: CompactPhase::Exclusive, work: Work::default(), exclusive_s: None };
    s.compaction.running.insert("sample".into(), compacting);
    for (tool, args) in
        [("list_messages", json!({})), ("read_message", json!({"key": key})), ("search_mail", json!({"query": "the", "account": "sample"}))]
    {
        let e = s.agent_read(tool, &args).unwrap_err();
        assert!(e.contains("compacted"), "{tool}: {e}");
    }
    let r = search(&mut s, json!({"query": "the"}));
    assert_eq!(r["notSearched"][0]["account"], "sample", "{r}");
    let r = s.agent_read("everything_with", &json!({"email": "ana@soundlab.example"})).unwrap();
    assert_eq!(r["notSearched"][0]["account"], "sample", "{r}");
}

/// Everything with someone says what it left out: conversations past the most, and the texts
/// that weren't read.
#[test]
fn everything_with_someone_says_what_it_leaves_out() {
    let (mut s, _) = big_mailbox(18_000);
    let from = s.folder_state(big::ACCOUNT, "INBOX").messages.first().map(|m| m.from.email.clone()).unwrap();
    let r = s.agent_read_while("everything_with", &json!({"email": from}), &|| false).unwrap();
    assert_eq!(r["textsNotRead"], r["messages"], "{}", r["messages"]);
    let r = s.agent_read("everything_with", &json!({"email": from})).unwrap();
    // The newest 300 alone were read, whatever time there was.
    assert!(r["messages"].as_u64() > Some(300) && r.get("textsNotRead").is_none(), "{}", r["textsNotRead"]);
    let listed = r["conversations"].as_array().unwrap();
    let given: u64 = listed.iter().map(|t| t["messages"].as_array().unwrap().len() as u64 + t["messagesLeftOut"].as_u64().unwrap_or(0)).sum();
    assert!(!listed.is_empty() && given < r["messages"].as_u64().unwrap(), "more than an answer has room for");
    assert!(r["leftOut"]["conversations"].as_u64() > Some(0), "{}", r["leftOut"]);
    assert!(r["files"].as_array().unwrap().len() <= 200);
}

/// The other addresses of someone's contact widen it to their mail from those: not a contact only
/// an account kept from agents has.
#[test]
fn a_contact_of_an_account_kept_widens_nothing() {
    use mailcraft_model::pim::vcard::{Card, Typed};
    let mut s = sample_session("agents-person-kept");
    let before = s.agent_read("everything_with", &json!({"email": "pat@far.example"})).unwrap()["messages"].clone();
    s.accounts
        .push(crate::AccountState { config: mailcraft_model::AccountConfig { id: "kept".into(), ..Default::default() }, ..s.accounts[0].clone() });
    let value = |v: &str| Typed { value: v.into(), ..Default::default() };
    let card =
        Card { uid: "pat".into(), name: "Pat".into(), emails: vec![value("pat@far.example"), value("ana@soundlab.example")], ..Default::default() };
    s.create_card(Some("kept"), card).unwrap();
    let with = s.agent_read("everything_with", &json!({"email": "pat@far.example"})).unwrap()["messages"].clone();
    assert!(with.as_u64() > before.as_u64(), "both addresses: {with}");
    s.prefs.agents_hidden = vec!["kept".into()];
    assert_eq!(s.agent_read("everything_with", &json!({"email": "pat@far.example"})).unwrap()["messages"], before);
}

/// A search within everything with someone goes by the category's name and the user's own days, as
/// `search_mail` does, and says what it left out: a category there was never found.
#[test]
fn a_search_within_everything_with_someone_is_the_search_boxs() {
    let mut s = sample_session("agents-person-search");
    let ana = "ana@soundlab.example";
    let with = |s: &mut Session, query: &str| s.agent_read("everything_with", &json!({"email": ana, "query": query}));
    let key = with(&mut s, "from:ana").unwrap()["conversations"][0]["messages"][0]["key"].clone();
    let name = s.prefs.categories[0].name.clone();
    assert_eq!(
        with(&mut s, &format!("category:\"{name}\" from:ana")).unwrap()["messages"],
        search(&mut s, json!({"query": format!("category:\"{name}\" from:ana")}))["found"]
    );
    s.run("mail.categorize", &json!({"keys": [key], "category": name, "on": true})).unwrap();
    let r = with(&mut s, &format!("category:\"{name}\"")).unwrap();
    assert!(r["messages"].as_u64() > Some(0), "{r}");
    let r = with(&mut s, "from:ana is:awaiting received:2026-13").unwrap();
    assert_eq!(r["notUnderstood"].as_array().map(Vec::len), Some(2), "{r}");
    assert!(with(&mut s, "received:2026-13").unwrap_err().contains("date"));
}
