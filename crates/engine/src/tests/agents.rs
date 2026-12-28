//! Issue #255: what AI agents read here (`crate::agents`), from the sample mailbox. Nothing of it
//! changes anything: the window's folder, list, search and reading pane stay, no message is
//! marked read, and nothing is asked of a server. And what they're still asked about (issue
//! #281) where the session decides it.

use super::*;

mod anywhere;
mod beside;
mod calendars;
mod changed;
mod free;
mod given;
mod headers;
mod later;
mod names;
mod occurrences;
mod others;
mod paging;
mod params;
mod paths;
mod place;
mod rows;
mod tasks;

/// What the window shows, and whether each Inbox message is read: what reading must not change.
fn shown(s: &mut Session) -> (Option<(String, SearchScope)>, Vec<String>, Vec<mailcraft_model::MessageKey>, Option<String>, Vec<bool>) {
    let list = s.list.iter().map(|m| m.key.to_id()).collect();
    let seen = s.folder_state("sample", "INBOX").messages.iter().map(|m| m.flags.seen).collect();
    (s.search.clone(), list, s.selection.clone(), s.reading.as_ref().map(|r| r.key.to_id()), seen)
}

#[test]
fn agents_read_without_changing_anything() {
    let mut s = sample_session("agents-read");
    s.run("folder.open", &json!({"account": "sample", "folder": "Projects"})).unwrap();
    let before = shown(&mut s);
    s.take_jobs();

    let accounts = s.agent_read("list_accounts", &json!({})).unwrap();
    let folders = accounts[0]["folders"].as_array().unwrap();
    assert!(folders.iter().any(|f| f["path"] == "INBOX" && f["role"] == "inbox"), "{accounts}");

    let inbox = s.agent_read("list_messages", &json!({"limit": 3})).unwrap();
    assert_eq!((inbox["folder"].as_str(), inbox["messages"].as_array().map(Vec::len)), (Some("INBOX"), Some(3)), "{inbox}");
    let dates: Vec<i64> = inbox["messages"].as_array().unwrap().iter().map(|m| m["date"].as_i64().unwrap()).collect();
    assert!(dates.windows(2).all(|w| w[0] >= w[1]), "newest first: {dates:?}");

    // Found by its sender, and by a word only its text has.
    let by_sender = s.agent_read("search_mail", &json!({"query": "from:ana"})).unwrap();
    assert!(by_sender["messages"].as_array().unwrap().iter().any(|m| m["subject"] == "Sound mix, version 3"), "{by_sender}");
    let by_text = s.agent_read("search_mail", &json!({"query": "ambience"})).unwrap();
    let [hit] = by_text["messages"].as_array().unwrap().as_slice() else { panic!("{by_text}") };
    assert!(by_text["textsRead"].as_u64().unwrap() > 0, "{by_text}");
    let key = hit["key"].as_str().unwrap().to_string();
    assert_eq!(hit["unread"], true);

    let message = s.agent_read("read_message", &json!({"key": key})).unwrap();
    assert!(message["text"].as_str().unwrap().contains("rain ambience"), "{message}");
    assert_eq!((message["downloaded"].as_bool(), message["attachments"][0]["name"].as_str()), (Some(true), Some("invite.ics")));
    assert_eq!(message["unread"], true, "still unread");

    let people = s.agent_read("find_people", &json!({"query": "zo"})).unwrap();
    assert_eq!(people[0]["email"], "zoe@studio.example", "{people}");
    let zoe = s.agent_read("everything_with", &json!({"email": "zoe@studio.example"})).unwrap();
    assert!(zoe["messages"].as_u64().unwrap() > 0 && !zoe["conversations"].as_array().unwrap().is_empty(), "{zoe}");

    let tasks = s.agent_read("list_tasks", &json!({})).unwrap();
    assert!(tasks.as_array().unwrap().iter().any(|t| t["title"] == "Book the sound stage"), "{tasks}");
    let day = |t: i64| {
        let (y, m, d) = mailcraft_model::dates::civil_from_days(s.clock.local_day(t));
        format!("{y:04}-{m:02}-{d:02}")
    };
    let (from, to) = (day(NOW), day(NOW + 3 * 86_400));
    let events = s.agent_read("list_events", &json!({"from": from, "to": to})).unwrap();
    let mix = events["events"].as_array().unwrap().iter().find(|e| e["title"] == "Sound mix playback").expect("the sample's meeting");
    assert!(mix["guests"].as_array().is_some_and(|g| !g.is_empty()) && mix["yourAnswer"].is_string(), "{mix}");
    // Its calendar by name, and by the id the calendar's commands take (issue #280): the id its
    // event is kept in, not a name a command would take too.
    let kept = s.find_event(mix["uid"].as_str().unwrap()).map(|(_, e)| e.calendar.clone());
    assert_eq!(mix["calendarId"].as_str(), kept.as_deref(), "{mix}");
    assert_ne!(mix["calendarId"], mix["calendar"], "{mix}");
    assert!(s.run("calendar.show", &json!({"account": mix["account"], "calendar": mix["calendarId"], "shown": true})).is_ok(), "{mix}");

    assert_eq!(shown(&mut s), before, "the window as it was, the mail as unread as it was");
    assert!(s.take_jobs().is_empty(), "nothing asked of a server");
}

#[test]
fn what_agents_ask_wrongly_is_said() {
    let mut s = sample_session("agents-wrong");
    for (tool, args) in [
        ("no_such_tool", json!({})),
        ("read_message", json!({"key": "not a key"})),
        ("read_message", json!({})),
        ("search_mail", json!({"query": "  "})),
        ("search_mail", json!({"query": "x", "folder": "INBOX"})),
        ("list_messages", json!({"account": "nobody"})),
        ("list_messages", json!({"folder": "No such folder"})),
        ("list_events", json!({"from": "yesterday"})),
        ("list_events", json!({"from": "2026-12-01", "to": "2026-11-01"})),
        ("list_events", json!({"from": "2026-01-01", "to": "2027-06-01"})),
        ("everything_with", json!({"email": "not an address"})),
    ] {
        assert!(s.agent_read(tool, &args).is_err(), "{tool} {args}");
    }
    // Numbers past the most are the most; junk where a number goes is the default.
    let r = s.agent_read("list_messages", &json!({"limit": 1_000_000, "offset": -4})).unwrap();
    assert!(r["messages"].as_array().unwrap().len() <= crate::agents::MESSAGES_MAX);
    // Every tool listed, read only, with a schema of its arguments.
    let tools = crate::agents::agent_tool_list();
    assert_eq!(tools.len(), crate::agents::AGENT_TOOLS.len());
    assert!(tools.iter().all(|t| t["annotations"]["readOnlyHint"] == true && t["inputSchema"]["type"] == "object"));
}

/// Looking someone up asks no organisation's directory (an Exchange account's): what agents read
/// is asked of no server, whatever they look for.
#[test]
fn agents_ask_no_directory_for_people() {
    let mut s = sample_session("agents-directory");
    s.run("account.add", &json!({"email": "riley@contoso.example", "password": "pw", "username": "CONTOSO\\riley", "ews": "mail.contoso.example"}))
        .unwrap();
    s.take_jobs();
    for q in ["zoe", "Morgan Lee", "ana@soundlab.example"] {
        s.agent_read("find_people", &json!({"query": q})).unwrap();
    }
    let asked: Vec<String> = s.take_jobs().iter().map(|j| format!("{j:?}")).filter(|j| j.contains("SearchDirectory")).collect();
    assert!(asked.is_empty(), "{asked:?}");
    // The window's own suggestions still ask it, as they did.
    s.suggest_contacts("Morgan Lee", 10);
    assert!(s.take_jobs().iter().any(|j| format!("{j:?}").contains("SearchDirectory")));
}

/// An account kept from agents (File › Options › AI agents) is left out of all they read, as if
/// it weren't there, and a command naming it isn't run. Commands at all only once the user lets
/// agents ask to run them: until then they read.
#[test]
fn an_account_kept_from_agents_is_left_out_of_all_they_read() {
    let mut s = sample_session("agents-kept");
    let other = s.run("account.add", &json!({"email": "riley@other.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let inbox = s.agent_read("list_messages", &json!({"account": "sample"})).unwrap();
    let key = inbox["messages"][0]["key"].as_str().unwrap().to_string();
    let day = |t: i64| {
        let (y, m, d) = mailcraft_model::dates::civil_from_days(s.clock.local_day(t));
        format!("{y:04}-{m:02}-{d:02}")
    };
    let week = json!({"from": day(NOW), "to": day(NOW + 6 * 86_400)});
    assert!(!s.agent_read("list_events", &week).unwrap()["events"].as_array().unwrap().is_empty());
    // Read only first: no command, whatever it is.
    let read_only = s.agent_may_run("view.mail", &json!({})).unwrap_err();
    assert!(read_only.contains("read only"), "{read_only}");

    s.run("options.agentsAccount", &json!({"account": "sample", "on": false})).unwrap();
    let accounts = s.agent_read("list_accounts", &json!({})).unwrap();
    let ids: Vec<&str> = accounts.as_array().unwrap().iter().filter_map(|a| a["account"].as_str()).collect();
    assert_eq!(ids, [other.as_str()]);
    assert!(s.agent_read("list_messages", &json!({"account": "sample"})).unwrap_err().contains("no account"));
    assert!(s.agent_read("search_mail", &json!({"query": "x", "account": "sample"})).is_err());
    assert!(s.agent_read("read_message", &json!({"key": key})).is_err());
    for q in ["from:ana", "ambience"] {
        assert_eq!(s.agent_read("search_mail", &json!({"query": q})).unwrap()["found"], 0, "{q}");
    }
    assert!(s.agent_read("list_events", &week).unwrap()["events"].as_array().unwrap().is_empty());
    assert!(s.agent_read("list_tasks", &json!({"done": true})).unwrap().as_array().unwrap().is_empty());
    let people = s.agent_read("find_people", &json!({"query": "zo"})).unwrap();
    assert!(!people.to_string().contains("studio.example"), "{people}");
    let zoe = s.agent_read("everything_with", &json!({"email": "zoe@studio.example"})).unwrap();
    assert_eq!(zoe["messages"], 0, "{zoe}");
    for part in ["conversations", "files", "links", "meetings", "people"] {
        assert!(zoe[part].as_array().unwrap().is_empty(), "{part}: {zoe}");
    }

    // Let ask to run commands: one naming the account kept, anywhere in its params, isn't.
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    assert!(s.agent_may_run("view.mail", &json!({})).is_ok());
    for params in [json!({"keys": [key]}), json!({"account": "sample"}), json!({"deep": [{"x": {"key": "sample:1:1:INBOX"}}]})] {
        let refused = s.agent_may_run("mail.flag", &params).unwrap_err();
        assert!(refused.contains("kept from AI agents"), "{params}: {refused}");
    }
    assert!(s.agent_may_run("mail.categorize", &json!({"category": "sampled"})).is_ok(), "a word that only starts like it");
    assert!(s.agent_may_run("mail.flag", &json!({"note": "sampled"})).is_err(), "not a param it takes");
    // A reminder's key names its account before a bar.
    assert!(s.agent_may_run("reminders.dismiss", &json!({"key": "sample|standup|1795000000"})).is_err());

    // Read again once let back in; an account there isn't can't be kept.
    s.run("options.agentsAccount", &json!({"account": "sample"})).unwrap();
    assert!(s.agent_read("search_mail", &json!({"query": "from:ana"})).unwrap()["found"].as_u64().unwrap() > 0);
    assert!(s.run("options.agentsAccount", &json!({"account": "nobody", "on": false})).is_err());
    assert!(s.prefs.agents_hidden.is_empty());
}

/// Issue #255: a command that acts on the selection takes the messages to act on (`keys`), as an
/// agent can't click: they're selected first, as clicks would. Only from the list shown; none, or
/// one not there, is refused with nothing done. The command list says which take them.
#[test]
fn a_selection_command_takes_the_messages_named() {
    let mut s = sample_session("agents-keys");
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    s.selection.clear();
    let keys: Vec<String> = s.list.iter().take(2).map(|m| m.key.to_id()).collect();
    let before = s.list.len();
    assert!(matches!(s.run("mail.delete", &json!({})), Err(CmdError::Disabled(_))), "nothing selected, none named");
    assert!(matches!(s.run("mail.delete", &json!({"keys": []})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("mail.delete", &json!({"keys": ["sample:1:999999:INBOX"]})), Err(CmdError::Params(_))), "not in the list");
    assert_eq!(s.list.len(), before, "nothing deleted");
    s.run("mail.delete", &json!({"keys": keys})).unwrap();
    assert_eq!(s.list.len(), before - 2);
    assert!(!s.list.iter().any(|m| keys.contains(&m.key.to_id())), "those two");
    let listed = s.registry().describe();
    let said = |id: &str| listed.as_array().unwrap().iter().find(|c| c["id"] == id).map(|c| c.get("keys").is_some());
    assert_eq!((said("mail.delete"), said("mail.flag"), said("mail.new")), (Some(true), Some(true), Some(false)));
}

/// Issue #281: a meeting deleted with `notify: false` ran without asking when nothing told its
/// guests. Since the twenty-third review (GHSA-j6hp-9m89-5m2c) an event deleted, gone for good
/// with no Undo, is asked about whoever tells them: MailCraft, Exchange's server (through Graph),
/// a CalDAV server that schedules it, or no one.
#[test]
fn deleting_without_telling_is_asked_when_the_server_tells() {
    let mut s = Session::open(Some(temp("agents-notify")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let cal = "https://dav.example.org/cal/riley/";
    let person = |email: &str| mailcraft_model::ical::Attendee { email: email.into(), ..Default::default() };
    let p = s.pim_mut(&id);
    p.calendars.push(mailcraft_model::pim::CalendarInfo { id: cal.into(), name: "Calendar".into(), ..Default::default() });
    p.events.push(mailcraft_model::pim::StoredEvent {
        calendar: cal.into(),
        href: format!("{cal}review.ics"),
        event: mailcraft_model::ical::CalEvent {
            uid: "review".into(),
            summary: "Review".into(),
            start: NOW + 3600,
            end: NOW + 7200,
            organizer: Some(person("riley@studio.example")),
            attendees: vec![person("guest@example.org")],
            ..Default::default()
        },
        ..Default::default()
    });
    let asks = |s: &Session, params: Value| s.registry().get("event.delete").is_some_and(|c| c.agents_ask(s, &params));
    let quietly = json!({"uid": "review", "notify": false});
    assert!(asks(&s, json!({"uid": "review"})), "MailCraft tells them");
    assert!(asks(&s, quietly.clone()), "nobody tells them: gone for good all the same");
    s.pim.get_mut(&id).unwrap().auto_schedule = true;
    assert!(asks(&s, quietly.clone()), "a server that schedules it cancels it itself");
    s.pim.get_mut(&id).unwrap().events[0].event.client_scheduled = true;
    assert!(asks(&s, quietly.clone()), "one MailCraft schedules");
    s.accounts.iter_mut().filter(|a| a.config.id == id).for_each(|a| a.config.graph = Some("https://graph.microsoft.com/v1.0".into()));
    assert!(asks(&s, quietly), "Exchange tells them itself");
}

/// GHSA-j6hp-9m89-5m2c: an account's settings checked at other servers than it has, or signing
/// in otherwise, take the password kept for it there: asked about, as it is too.
#[test]
fn checking_an_account_elsewhere_is_asked_about() {
    let (s, id) = server_account("check-elsewhere", json!({"email": "zoe@example.org", "password": "pw"}), &[("INBOX", FolderRole::Inbox)]);
    let asks = |v: Value| s.registry().get("account.check").is_some_and(|c| c.agents_ask(&s, &v));
    assert!(asks(json!({"account": id})), "as it is");
    assert!(asks(json!({"email": "ann@example.org", "password": "made-up"})), "a new account's");
    let fingerprint = "ab".repeat(32);
    for changed in [
        json!({"imapHost": "imap.elsewhere.example"}),
        json!({"smtpHost": "smtp.elsewhere.example"}),
        json!({"smtpPort": 2525}),
        json!({"imapSecurity": "none"}),
        json!({"username": "someone"}),
        json!({"email": "zoe@elsewhere.example"}),
        json!({"trustedCertificates": [fingerprint]}),
        json!({"jmap": "https://jmap.elsewhere.example/"}),
    ] {
        let mut v = changed.clone();
        v["account"] = json!(id);
        assert!(asks(v), "{changed}");
    }
    assert!(asks(json!({"account": "no-such"})), "one that can't be read");
}

/// GHSA-j6hp-9m89-5m2c: `checked` sends a message past the user's own look at whom it goes to (a
/// lookalike address, many people shown each other's): not an agent's to give.
#[test]
fn an_agent_sends_only_as_checked() {
    let mut s = sample_session("agents-checked");
    s.prefs.agents_run = true;
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi"})).unwrap();
    let e = s.agent_may_run("compose.send", &json!({"checked": true})).unwrap_err();
    assert!(e.contains("`checked`"), "{e}");
    assert!(s.agent_may_run("compose.send", &json!({})).is_ok());
    assert!(s.agent_may_run("compose.send", &json!({"checked": false})).is_ok());
}

/// GHSA-j6hp-9m89-5m2c: what an agent's Send is allowed for is the message as built, a file's
/// bytes included, though they aren't written out as JSON for it (found in review: 25 MB became
/// 100 MB on the window's thread, twice). One byte changed in a file or a picture is another
/// message; nothing changed is the same.
#[test]
fn a_send_digest_follows_each_byte_of_its_files() {
    let mut s = sample_session("agents-digest");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi"})).unwrap();
    let file = vec![7u8; 1 << 20];
    if let Some(c) = s.compose.as_mut() {
        c.attachments.push(mailcraft_mime::OutAttachment {
            name: "plans.bin".into(),
            mime: "application/octet-stream".into(),
            data: file,
            ..Default::default()
        });
    }
    s.run("compose.insertPicture", &json!({"name": "board.png", "data": crate::sample::sample_png()})).unwrap();
    let asked = s.send_digest();
    assert!(asked.is_some());
    assert_eq!(s.send_digest(), asked, "nothing changed");
    if let Some(c) = s.compose.as_mut() {
        c.attachments[0].data[1 << 19] = 8;
    }
    let file_changed = s.send_digest();
    assert_ne!(file_changed, asked, "a byte of the file");
    if let Some(c) = s.compose.as_mut() {
        let last = c.inline[0].data.len() - 1;
        c.inline[0].data[last] ^= 1;
    }
    assert_ne!(s.send_digest(), file_changed, "a byte of the picture");
    // A byte moved from one file to the next is another message too.
    if let Some(c) = s.compose.as_mut() {
        c.attachments = vec![
            mailcraft_mime::OutAttachment { name: "a".into(), data: vec![1, 2], ..Default::default() },
            mailcraft_mime::OutAttachment { name: "b".into(), data: vec![3], ..Default::default() },
        ];
    }
    let split = s.send_digest();
    if let Some(c) = s.compose.as_mut() {
        (c.attachments[0].data, c.attachments[1].data) = (vec![1], vec![2, 3]);
    }
    assert_ne!(s.send_digest(), split);
    // SHA-256, not a 64-bit hash with a fixed key (found in review).
    let digest = s.send_digest().unwrap_or_default();
    assert!(digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit()), "{digest}");
}

/// The sample's mail kept from agents, beside another account they see; agents let ask to run
/// commands. The other account's id.
fn sample_kept_from_agents(name: &str) -> (Session, String) {
    let mut s = sample_session(name);
    let zoe = s.run("account.add", &json!({"email": "zoe@soundlab.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    s.run("options.agentsAccount", &json!({"account": "sample", "on": false})).unwrap();
    (s, zoe)
}

fn rule(account: Option<&str>) -> Value {
    json!({"name": "Tidy", "account": account, "conditions": [{"if": "anyText", "value": "@"}], "actions": [{"do": "markRead"}]})
}

/// Found in review: a rule an agent made naming no account acted on every account's mail, those
/// kept from agents too; its rules in place of the user's dropped those of accounts it never saw;
/// and Run rules now ran on their mail. Now its rule names an account it sees, the others' rules
/// stay, and its run leaves their mail alone. The user's own are as before.
#[test]
fn an_agents_rules_reach_no_account_kept_from_agents() {
    let (mut s, zoe) = sample_kept_from_agents("agents-rules-kept");
    let refused = s.run_for_agent("rules.add", &json!({"rule": rule(None)}));
    assert!(matches!(&refused, Err(CmdError::Params(m)) if m.contains("name the account")), "{refused:?}");
    assert!(s.run_for_agent("rules.add", &json!({"rule": rule(Some("sample"))})).is_err(), "nor the account kept");
    assert!(s.rules.is_empty());
    s.run_for_agent("rules.add", &json!({"rule": rule(Some(&zoe))})).unwrap();
    // The user's: for every account, and the sample's.
    s.run("rules.add", &json!({"rule": rule(None)})).unwrap();
    s.run("rules.add", &json!({"rule": rule(Some("sample"))})).unwrap();
    assert_eq!(s.rules.len(), 3);
    // Its rules in place of these: the sample's stays.
    s.run_for_agent("rules.set", &json!({"rules": []})).unwrap();
    assert_eq!(s.rules.iter().map(|r| r.account.clone()).collect::<Vec<_>>(), [Some("sample".to_string())]);
    assert!(s.run_for_agent("rules.delete", &json!({"index": 0})).is_err(), "nor deleted");
    assert_eq!(s.rules.len(), 1);
    // Run now, on the sample's mail on screen or in its Inbox: none of it.
    s.run("rules.set", &json!({"rules": [rule(None)]})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    for inbox in [false, true] {
        let ran = s.run_for_agent("rules.run", &json!({"inbox": inbox})).unwrap();
        assert_eq!(ran["matched"], 0, "inbox {inbox}: {ran}");
    }
    let ran = s.run("rules.run", &json!({})).unwrap();
    assert!(ran["matched"].as_u64().unwrap() > 0, "the user's: {ran}");
    // Each command that makes, changes or runs a rule is asked about every time.
    let registry = s.registry();
    for id in [
        "rules.add",
        "rules.set",
        "rules.delete",
        "rules.import",
        "rules.run",
        "rules.serverSave",
        "rules.serverSwitch",
        "rules.serverMove",
        "rules.serverDelete",
        "rules.serverResume",
    ] {
        assert!(registry.get(id).is_some_and(|c| c.agents_free_why().is_none()), "{id}");
    }
}

/// Found in review: an event an agent named by its uid alone was found in any account, one kept
/// from agents too; and whether a change of it tells its guests was asked of the first account's
/// copy, not the copy in the account named. (A change and a deletion ask whoever is told, since
/// only the commands marked safe don't.)
#[test]
fn an_event_found_for_an_agent_is_in_an_account_it_sees() {
    let (mut s, zoe) = sample_kept_from_agents("agents-events-kept");
    let made =
        s.run("event.create", &json!({"account": "sample", "summary": "Mix", "start": "2026-10-20T10:00", "attendees": "ana@x.example"})).unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    s.take_jobs();
    assert!(s.run_for_agent("event.delete", &json!({"uid": uid})).is_err());
    assert!(s.find_event(&uid).is_some(), "still there");
    // Zoe's copy of it: Ana's meeting, Zoe a guest. Asked about in Zoe's account, it tells no
    // one; in the sample's, the user's own meeting, it does.
    let mut copy = s.find_event(&uid).unwrap().1.clone();
    copy.event.organizer = Some(mailcraft_model::ical::Attendee { email: "ana@x.example".into(), ..Default::default() });
    copy.event.attendees = vec![mailcraft_model::ical::Attendee { email: "zoe@soundlab.example".into(), ..Default::default() }];
    s.pim.entry(zoe.clone()).or_default().events.push(copy);
    // Whose copy is named is found; with none named, the one it sees.
    let found = |s: &Session, account: Option<&str>| s.as_agent().find_event_in(account, &uid).map(|(a, _)| a.to_string());
    assert_eq!(found(&s, Some(&zoe)), Some(zoe.clone()));
    assert_eq!(found(&s, None), Some(zoe.clone()), "not the sample's");
    for id in ["event.update", "event.delete"] {
        assert!(s.registry().get(id).is_some_and(|c| c.agents_ask(&s, &json!({"uid": uid, "account": zoe}))), "{id}");
    }
}

/// Found in the fifth review: an agent's command reached a kept account's people, events and
/// tasks (listed, exported to its path, changed or deleted by uid), archived its mail with
/// AutoArchive, and sent its Outbox. It reaches the accounts it sees alone; the user, all.
#[test]
fn an_agent_reaches_no_kept_accounts_people_events_tasks_or_mail() {
    let (mut s, _) = sample_kept_from_agents("agents-pim-kept");
    let card = s.run("contact.create", &json!({"account": "sample", "name": "Kept Person"})).unwrap()["uid"].as_str().unwrap().to_string();
    let task = s.run("task.create", &json!({"account": "sample", "title": "Kept task"})).unwrap()["uid"].as_str().unwrap().to_string();
    s.run("event.create", &json!({"account": "sample", "summary": "Kept event", "start": "2026-10-20T10:00"})).unwrap();
    s.take_jobs();
    for (command, params) in [
        ("contact.update", json!({"uid": card, "name": "Changed"})),
        ("contact.delete", json!({"uid": card})),
        ("task.update", json!({"uid": task, "title": "Changed"})),
        ("task.delete", json!({"uid": task})),
        ("task.complete", json!({"uid": task})),
    ] {
        assert!(s.run_for_agent(command, &params).is_err(), "{command}");
    }
    assert!(s.find_person(&card).is_some_and(|p| p.card.display() == "Kept Person"));
    assert!(s.find_task(&task).is_some_and(|t| t.task.title == "Kept task" && !t.task.is_done()));
    let (from, to) = (NOW - 400 * 86_400, NOW + 400 * 86_400);
    let kept_event = |s: &Session| s.agenda_where(from, to, |_, _| true).iter().any(|e| e.summary == "Kept event");
    assert!(kept_event(&s) && !s.people("Kept").is_empty());
    s.for_agent.set(true);
    assert!(s.people("Kept").is_empty() && s.find_person(&card).is_none() && s.find_task(&task).is_none() && !kept_event(&s));
    s.for_agent.set(false);
    // AutoArchive and the Outbox: not the kept account's.
    s.run("autoArchive.set", &json!({"everyDays": 14, "path": "C:/Mail/archive.pst"})).unwrap();
    s.clock.now += 400 * 86_400;
    s.outbox.push(("sample".into(), Default::default()));
    for command in ["autoArchive.run", "outbox.send"] {
        let _ = s.run_for_agent(command, &json!({}));
        let jobs = s.take_jobs();
        assert!(!jobs.iter().any(|j| j.account() == "sample"), "{command}: {jobs:?}");
    }
    assert!(s.run("outbox.send", &json!({})).is_ok());
    assert!(s.take_jobs().iter().any(|j| j.account() == "sample"), "the user's own");
}

/// Every command that, with no `account`, acts on the account shown is marked so (found in the
/// fifth review: an agent's asked about one account acted on whichever was shown by then).
#[test]
fn every_command_on_the_account_shown_is_marked() {
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/cmd")];
    let mut files = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    let mut unmarked = Vec::new();
    for path in files {
        let source = std::fs::read_to_string(&path).unwrap();
        for spec in source.split("CommandSpec::new(").skip(1) {
            let id = spec.split('"').nth(1).unwrap_or_default();
            let (made, shown) = (spec.contains("account_param(s, v)"), spec.contains("shown_param(s, v)"));
            if (made || shown) && !spec.contains(".on_shown_account()") {
                unmarked.push(format!("{}: {id}", path.display()));
            }
            // The account asked about is the one it acts on (`Session::account_for`).
            let as_shown = ["account.", "autoArchive.", "dataFile.", "folder."].iter().any(|p| id.starts_with(p));
            assert!(if as_shown { !made } else { !shown }, "{id} acts on another account than it's asked about");
        }
    }
    assert!(unmarked.is_empty(), "{unmarked:#?}");
    let s = sample_session("agents-shown-account");
    for id in ["folder.empty", "account.exportPst", "contact.create", "task.create", "note.create", "calendar.subscribe"] {
        assert!(s.registry().get(id).is_some_and(|c| c.on_shown_account), "{id}");
    }
    for id in ["mail.react", "message.showPictures", "attachment.save", "attachment.saveAll", "mail.editSubject", "invite.respond", "invite.propose"]
    {
        assert!(s.registry().get(id).is_some_and(|c| c.on_open_message), "{id}");
    }
    assert!(s.registry().get("task.newList").is_some_and(|c| c.on_shown_account));
    for id in ["file.addToFolder", "folder.cleanUp", "mail.markAllRead"] {
        assert!(s.registry().get(id).is_some_and(|c| c.on_shown_folder), "{id}");
    }
}

/// Every command that acts on the message open is marked so (found in the sixth review: an
/// invitation answered, its proposal taken, its meeting forwarded, the open message's subject
/// edited, were asked about naming no message, and acted on whichever was open by then). Those
/// left are a message the user writes before it goes, and the tab shown. One that acts on the
/// message in focus is marked as that (found in the thirty-second review: asked about naming
/// none, it opened whichever had the focus by then).
#[test]
fn every_command_on_the_message_open_is_marked() {
    const LEFT: [&str; 2] = [
        // The user writes it, and Send is asked about naming what it sends.
        "outbox.edit",
        // Shown in the window alone.
        "list.focusTab",
    ];
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/cmd")];
    let mut files = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    let mut unmarked = Vec::new();
    for path in files {
        let source = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        for spec in source.split("CommandSpec::new(").skip(1) {
            // Its own lines: not the functions after the table.
            let spec = spec.split("\n    ]").next().unwrap_or_default();
            let id = spec.split('"').nth(1).unwrap_or_default();
            let on_open = ["s.reading", "has_reading", "s.invite()", "passed_meeting"].iter().any(|k| spec.contains(k));
            let spaceless: String = spec.split_whitespace().collect();
            let in_focus = spaceless.contains("s.message_in_focus()")
                || spaceless.split("s.focus").skip(1).any(|after| !after.starts_with(|c: char| c == '_' || c.is_ascii_alphanumeric()));
            if in_focus && !spec.contains(".on_message_in_focus()") {
                unmarked.push(format!("{}: {id}, on the message in focus", path.display()));
            }
            let marked = [".on_open_message()", ".on_open_message_or_named()", ".on_message_in_focus()"].iter().any(|mark| spec.contains(mark));
            if on_open && !marked && !LEFT.contains(&id) {
                unmarked.push(format!("{}: {id}", path.display()));
            }
            // Marked since, it isn't left out any more (found in the thirty-first review: Reply and
            // Forward were both).
            assert!(!marked || !LEFT.contains(&id), "{id} is marked: it goes from LEFT");
        }
    }
    assert!(unmarked.is_empty(), "{unmarked:#?}");
}

/// A command on the message open, named by `key`, acts on that message or on none.
#[test]
fn a_command_on_the_message_open_acts_on_the_one_named() {
    let mut s = sample_session("agents-open-named");
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let keys: Vec<String> = s.list.iter().take(2).map(|m| m.key.to_id()).collect();
    s.run("list.open", &json!({"key": keys[0]})).unwrap();
    for (command, params) in [
        ("message.showPictures", json!({"key": keys[1]})),
        ("attachment.save", json!({"key": keys[1], "index": 0, "path": "x"})),
        ("attachment.saveAll", json!({"key": keys[1], "dir": "."})),
    ] {
        let e = s.run(command, &params).unwrap_err().to_string();
        assert!(e.contains("isn't the one named"), "{command}: {e}");
    }
    assert!(s.run("message.showPictures", &json!({"key": keys[0]})).is_ok());
    // Every one there is, found in the thirty-first review: Reply, Reply all, Forward and Forward
    // as attachment took a `key` and answered the message open, whichever was named.
    let marked: Vec<_> = s.registry().all().iter().filter(|c| c.on_open_message).map(|c| (c.id, c.names_any_message)).collect();
    for id in ["mail.reply", "mail.replyAll", "mail.forward", "mail.forwardAsAttachment"] {
        assert!(marked.contains(&(id, false)), "{id}");
    }
    // The one that takes a message that isn't open too.
    assert_eq!(marked.iter().filter(|(_, any)| *any).map(|(id, _)| *id).collect::<Vec<_>>(), ["mail.editSubject"]);
    for (id, _) in marked.into_iter().filter(|(_, any)| !any) {
        let e = s.run(id, &json!({"key": keys[1]})).unwrap_err().to_string();
        assert!(e.contains("isn't the one named"), "{id}: {e}");
        assert!(s.compose.is_none() && s.composes.is_empty(), "{id}: another was answered");
    }
    // An event named (`uid`) is what it acts on, whatever message is open.
    let e = s.run("invite.forward", &json!({"uid": "none", "key": keys[1], "to": "jane@studio.example"})).unwrap_err().to_string();
    assert!(!e.contains("isn't the one named"), "{e}");
    s.run("mail.reply", &json!({"key": keys[0]})).unwrap();
    assert!(s.compose.is_some());
}

/// Found in the sixth review: an invitation's answer, its proposal taken or turned down, its
/// meeting forwarded, delegated or a new time proposed, and the open message saved, exported,
/// its sender's pictures blocked or added to contacts, acted on whichever message was open, not
/// the one named. Each acts on the one named, or on none.
#[test]
fn an_invitation_open_is_answered_only_as_named() {
    let mut s = sample_session("agents-invite-named");
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let invite = s.list.iter().find(|m| m.subject == "Sound mix, version 3").map(|m| m.key.to_id()).unwrap();
    let other = s.list.iter().find(|m| m.key.to_id() != invite).map(|m| m.key.to_id()).unwrap();
    let commands = [
        ("invite.respond", json!({"answer": "accepted"})),
        ("invite.acceptProposal", json!({})),
        ("invite.declineProposal", json!({})),
        ("invite.apply", json!({})),
        ("invite.forward", json!({"to": "jane@studio.example"})),
        ("invite.delegate", json!({"to": "jane@studio.example"})),
        ("invite.propose", json!({"start": "2026-12-01T10:00"})),
        ("message.saveAs", json!({"path": "x.eml"})),
        ("message.exportPdf", json!({"path": "x.pdf"})),
        ("message.blockPictures", json!({})),
        ("contact.fromMessage", json!({})),
        ("pgp.importAttached", json!({"index": 0})),
    ];
    let named = |params: &Value, key: &str| {
        let mut p = params.clone();
        p["key"] = json!(key);
        p
    };
    for (command, params) in &commands {
        let e = s.run(command, &named(params, &other)).unwrap_err().to_string();
        assert!(e.contains("open a message first"), "{command}, none open: {e}");
    }
    s.run("list.open", &json!({"key": invite})).unwrap();
    for (command, params) in &commands {
        let e = s.run(command, &named(params, &other)).unwrap_err().to_string();
        assert!(e.contains("isn't the one named"), "{command}: {e}");
    }
    s.take_jobs();
    s.run("invite.respond", &json!({"answer": "accepted", "key": invite})).unwrap();
}

/// Found in the sixth review: with no account named, a shared calendar or a calendar group was
/// opened from the first account that could, and a task list made on the first with a server,
/// one kept from agents among them. An agent's are another's, or none; the user's as before.
#[test]
fn an_agents_calendar_groups_and_task_lists_are_in_accounts_it_sees() {
    let (mut s, zoe) = sample_kept_from_agents("agents-groups-kept");
    let p = s.pim.entry("sample".into()).or_default();
    (p.auto_schedule, p.caldav_home) = (true, Some("https://dav.example/cal/".into()));
    for (command, params) in [
        ("calendar.groupCreate", json!({"name": "Studio", "members": "ana@soundlab.example"})),
        ("calendar.openShared", json!({"email": "ana@soundlab.example"})),
    ] {
        let e = s.run_for_agent(command, &params).unwrap_err().to_string();
        assert!(e.contains("other people's calendars open from"), "{command}: {e}");
    }
    assert!(s.run("calendar.groupCreate", &json!({"name": "Studio", "members": "ana@soundlab.example"})).is_ok(), "the user's");
    // The sample's mail on a server, its calendars on one too: a task list could be made there.
    s.accounts.iter_mut().filter(|a| a.config.id == "sample").for_each(|a| a.config.imap.host = "imap.example".into());
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let made = s.run_for_agent("task.newList", &json!({"name": "Errands"}));
    let on = |s: &Session, a: &str| s.pim.get(a).is_some_and(|p| p.task_lists.iter().any(|l| l.name == "Errands"));
    assert!(!on(&s, "sample"), "{made:?}");
    assert!(made.is_err() || on(&s, &zoe), "{made:?}");
}

/// Found in the sixth review: renaming a category an agent may change renamed it, then refused
/// to rename it in the user's rules for every account (taken as a new rule of the agent's,
/// while an account is kept from agents), and left it half done. The rules follow its name.
#[test]
fn a_category_renamed_by_an_agent_is_renamed_in_every_rule() {
    let (mut s, _) = sample_kept_from_agents("agents-category-rules");
    let name = s.prefs.categories[0].name.clone();
    let rule = json!({"name": "File it", "conditions": [{"if": "anyText", "value": "@"}], "actions": [{"do": "categorize", "value": name}]});
    s.run("rules.add", &json!({"rule": rule})).unwrap();
    s.run_for_agent("category.edit", &json!({"name": name, "newName": "Renamed"})).unwrap();
    assert_eq!(s.prefs.categories[0].name, "Renamed");
    let filed = serde_json::to_value(&s.rules[0].actions).unwrap().to_string();
    assert!(filed.contains("Renamed") && !filed.contains(&format!("\"{name}\"")), "{filed}");
}

/// Found in the sixth review: the rules an agent's put in place of the user's were tied to
/// nothing, so a rule the user added while asked went, never said. Its question is tied to the
/// rules here, and to those read from a file in their place.
#[test]
fn rules_in_place_of_these_are_tied_to_these() {
    let mut s = sample_session("agents-rules-replaced");
    let set = json!({"rules": []});
    let import = json!({"path": "rules.json", "replace": true});
    let added = json!({"path": "rules.json"});
    let before = [&set, &import, &added].map(|p| s.agent_rules_binding(if p == &set { "rules.set" } else { "rules.import" }, p));
    s.run("rules.add", &json!({"rule": rule(None)})).unwrap();
    let after = [&set, &import, &added].map(|p| s.agent_rules_binding(if p == &set { "rules.set" } else { "rules.import" }, p));
    assert!(before[0].is_some() && before[0] != after[0], "rules.set");
    assert_ne!(before[1], after[1], "imported in their place");
    assert_eq!(before[2], after[2], "imported beside them");
}
