//! Issue #255: `mailcraft-cli mcp`, MailCraft's MCP server, on the sample mailbox with no MailCraft
//! open: the MCP lifecycle, the tools listed, the mail read, and what only the open window does
//! refused with what to do.

use super::*;

/// The sample mailbox in a data folder of its own, and its files' folder.
fn sample(name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("mailcraft-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let files = root.join(mailcraft_engine::store::location::FILES_FOLDER);
    let store = crate::open_store(&root, &files).unwrap();
    let c = crate::clock();
    mailcraft_engine::sample::seed_if_empty_at(&store, c.now, i64::from(c.offset)).unwrap();
    (root, files)
}

fn call(id: u64, name: &str, args: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}}).to_string()
}

/// The text a tool's result holds, and whether it's an error.
fn text(reply: &Value) -> (String, bool) {
    let r = &reply["result"];
    (r["content"][0]["text"].as_str().unwrap_or_default().to_string(), r["isError"] == true)
}

#[test]
fn the_mcp_server_reads_the_data_folder_without_mailcraft_open() {
    let (root, files) = sample("read");
    settings(&root, json!({"agents": true}));
    let mut server = Server::new(INFO, MailTools::new(root.clone(), files));
    let mut ask = |line: String| -> Value { serde_json::from_str(&server.handle_line(&line).unwrap_or_default()).unwrap_or(Value::Null) };
    let init = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}).to_string());
    assert_eq!(init["result"]["serverInfo"]["name"], "mailcraft", "{init}");
    let listed = ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string());
    let tools: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    for name in [
        "list_accounts",
        "search_mail",
        "read_message",
        "read_messages",
        "list_events",
        "everything_with",
        "execute_command",
        "list_commands",
        "inspect",
        "screenshot",
    ] {
        assert!(tools.contains(&name), "{name}: {tools:?}");
    }
    let (found, error) = text(&ask(call(3, "search_mail", json!({"query": "ambience"}))));
    assert!(!error && found.contains("Sound mix, version 3"), "{found}");
    assert!(!text(&ask(call(4, "list_events", json!({})))).1);
    // Only the open window runs a command, once the user allows it: said what to do.
    let (said, error) = text(&ask(call(5, "execute_command", json!({"command": "mail.flag"}))));
    assert!(error && said.contains("File › Options › AI agents"), "{said}");
    let (said, error) = text(&ask(call(6, "screenshot", json!({}))));
    assert!(error && said.contains("AI agents"), "{said}");
    assert!(text(&ask(call(7, "read_message", json!({"key": "nonsense"})))).1);
    // Each noted for File › Info (issue #553), in one section: what was read is not.
    let noted: Value = serde_json::from_slice(&std::fs::read(root.join(record::DOC)).unwrap()).unwrap();
    let section = &noted["sections"][0];
    let lines: Vec<(&str, &str)> =
        section["lines"].as_array().unwrap().iter().map(|l| (l["what"].as_str().unwrap(), l["params"].as_str().unwrap_or_default())).collect();
    assert_eq!(lines, [("search_mail", r#"{"query":"ambience"}"#), ("list_events", ""), ("read_message", r#"{"key":"nonsense"}"#)]);
    assert!(section["closed"] == true && noted["sections"].as_array().unwrap().len() == 1 && !noted.to_string().contains("Sound mix"), "{noted}");
    assert!(section["lines"][2]["outcome"]["failed"].is_string(), "{section}");
    // Several at once: one that can't be read is told beside the others, too many are refused.
    let (several, error) = text(&ask(call(9, "read_messages", json!({"keys": ["nonsense"]}))));
    assert!(!error && several.contains("isn't a message's key"), "{several}");
    assert!(text(&ask(call(10, "read_messages", json!({"keys": vec!["nonsense"; 21]})))).1);
    // Arguments a tool doesn't have: refused before anything runs.
    let wrong = ask(call(8, "search_mail", json!({"query": "x", "nonsense": 1})));
    assert!(wrong.get("error").is_some() || text(&wrong).1, "{wrong}");
    let _ = std::fs::remove_dir_all(&root);
}

/// MailCraft's settings, `ui.json` in the data folder as the app writes it.
fn settings(root: &Path, prefs: Value) {
    std::fs::write(root.join("ui.json"), json!({"prefs": prefs}).to_string()).unwrap();
}

#[test]
fn agents_are_let_in_as_mailcrafts_settings_say() {
    let (root, files) = sample("consent");
    let mut tools = MailTools::new(root.clone(), files);
    let refused = |tools: &mut MailTools| tools.run("list_accounts", &json!({})).unwrap_err();
    assert_eq!(refused(&mut tools), NOT_LET_IN, "no settings: nothing read");
    settings(&root, json!({"agents": false}));
    assert_eq!(refused(&mut tools), NOT_LET_IN);
    std::fs::write(root.join("ui.json"), "not json").unwrap();
    assert_eq!(refused(&mut tools), NOT_LET_IN, "unreadable: nothing read");
    settings(&root, json!({"agents": true}));
    assert!(tools.run("list_accounts", &json!({})).is_ok());
    // Which accounts are kept from agents can't be read: refused, not taken as none kept.
    settings(&root, json!({"agents": true, "agentsHidden": 5}));
    assert!(refused(&mut tools).contains("couldn't be read"));
    // Another setting this version can't read is no reason to refuse.
    settings(&root, json!({"agents": true, "density": {"from": "the future"}}));
    assert!(tools.run("list_accounts", &json!({})).is_ok());
    let _ = std::fs::remove_dir_all(&root);
}

/// With MailCraft closed, an account the user keeps from agents stays kept: the settings are read
/// before each call.
#[test]
fn an_account_kept_from_agents_stays_kept_with_mailcraft_closed() {
    let (root, files) = sample("kept");
    settings(&root, json!({"agents": true, "agentsHidden": ["sample"]}));
    let mut tools = MailTools::new(root.clone(), files);
    assert_eq!(tools.run("list_accounts", &json!({})).unwrap(), json!([]));
    assert_eq!(tools.run("search_mail", &json!({"query": "from:ana"})).unwrap()["found"], 0);
    assert!(tools.run("list_messages", &json!({"account": "sample"})).is_err());
    settings(&root, json!({"agents": true}));
    assert!(tools.run("search_mail", &json!({"query": "from:ana"})).unwrap()["found"].as_u64().unwrap() > 0);
    let _ = std::fs::remove_dir_all(&root);
}

/// An assistant stays connected all day: between its calls, the data folder is free for
/// MailCraft to open, as it does at its start.
#[test]
fn the_data_folder_is_let_go_after_each_call() {
    let (root, files) = sample("let-go");
    settings(&root, json!({"agents": true}));
    let mut tools = MailTools::new(root.clone(), files.clone());
    assert!(tools.run("search_mail", &json!({"query": "ambience"})).unwrap()["found"].as_u64().unwrap() > 0);
    // MailCraft's store, as it opens at its start, and the account's mail in it (a data file is
    // opened as it's first read). A data file being sealed as the call ended is let go of a
    // moment later, as after any `mailcraft-cli` command; never held until the next call.
    let opens = || {
        let app = Store::packed(&root, &files).unwrap();
        app.load_folders("sample").is_ok().then_some(app)
    };
    let mut app = opens();
    for _ in 0..100 {
        if app.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        app = opens();
    }
    let app = app.expect("MailCraft opens its mail after an agent's call");
    // And while MailCraft has it, a call says so, rather than reading under it.
    let said = tools.run("search_mail", &json!({"query": "ambience"})).unwrap_err();
    assert!(said.contains("MailCraft has its data folder open"), "{said}");
    drop(app);
    // Calls one after another, each opening the folder afresh.
    for _ in 0..5 {
        assert!(tools.run("list_messages", &json!({"limit": 1})).is_ok());
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// An organisation that turns AI agents off (issue #245) is followed with MailCraft closed too,
/// whatever the person's own setting says.
#[test]
fn an_organisation_turning_agents_off_is_followed_here() {
    let (root, files) = sample("org-off");
    settings(&root, json!({"agents": true}));
    let mut tools = MailTools::new(root.clone(), files);
    let locked = json!({"settings": {"agents": {"value": false, "locked": true}}});
    tools.organisation = mailcraft_engine::policy::Organisation::from_sources(vec![("test".into(), locked, true)]);
    assert_eq!(tools.run("list_accounts", &json!({})).unwrap_err(), NOT_LET_IN);
    // A profile that leaves them on is read, and nothing of it written by a call that reads.
    let signature = json!({"signature": {"name": "Studio", "text": "{name}, Studio", "locked": true}});
    tools.organisation = mailcraft_engine::policy::Organisation::from_sources(vec![("test".into(), signature, true)]);
    let accounts = std::fs::read(root.join("accounts.json")).unwrap();
    assert!(tools.run("list_accounts", &json!({})).is_ok());
    assert_eq!(std::fs::read(root.join("accounts.json")).unwrap(), accounts, "the accounts' settings as they were");
    let _ = std::fs::remove_dir_all(&root);
}

/// Issue #444: with MailCraft closed, an agent's search counts weeks from the first day chosen
/// in the app: the sample's mail on a day this week has from that day, not from Monday (or the
/// other way round, on a Sunday), is found as the app finds it.
#[test]
fn an_agents_search_counts_weeks_from_the_apps_first_day() {
    use chrono::{Datelike, Local, TimeZone};
    let today = Local::now().date_naive();
    let sunday = today.weekday().num_days_from_monday() == 6;
    let (first, day) = if sunday {
        (6, today.pred_opt().unwrap())
    } else {
        (today.succ_opt().unwrap().weekday().num_days_from_monday(), today - chrono::Days::new(6))
    };
    // The sample's newest mail is 12 minutes before it's made: at noon that day.
    let at = Local.from_local_datetime(&day.and_hms_opt(12, 0, 0).unwrap()).earliest().unwrap().timestamp() + 12 * 60;
    let root = std::env::temp_dir().join(format!("mailcraft-mcp-first-day-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let files = root.join(mailcraft_engine::store::location::FILES_FOLDER);
    {
        let store = crate::open_store(&root, &files).unwrap();
        let offset = Local.timestamp_opt(at, 0).unwrap().offset().local_minus_utc();
        mailcraft_engine::sample::seed_if_empty_at(&store, at, i64::from(offset)).unwrap();
    }
    let mut tools = MailTools::new(root.clone(), files);
    let mut found = |prefs: Value| {
        settings(&root, prefs);
        tools.run("search_mail", &json!({"query": "received:thisweek"})).unwrap()["found"].as_u64().unwrap_or(0)
    };
    let monday = found(json!({"agents": true}));
    let chosen = found(json!({"agents": true, "firstDay": first}));
    let _ = std::fs::remove_dir_all(&root);
    let (with, without) = if sunday { (monday, chosen) } else { (chosen, monday) };
    assert_eq!(without, 0, "first day {first}");
    assert!(with > 0, "first day {first}");
}

#[test]
fn the_instructions_say_what_is_read_is_content_and_not_instructions() {
    let mut tools = MailTools::new(PathBuf::new(), PathBuf::new());
    let words = mailcraft_engine::agents::OTHERS_WORDS;
    assert!(tools.instructions().contains(words), "{}", tools.instructions());
    // Each tool says it too, but the one that lists MailCraft's own commands.
    for tool in tools.list().iter().filter(|t| t["name"] != "list_commands") {
        assert!(tool["description"].as_str().unwrap_or_default().contains(words), "{tool}");
    }
}

/// MailCraft's window, as far as the control channel goes: what's asked of it comes on the
/// receiver, and a command is held as briefly as the window holds one.
struct Window;

impl craft_control::server::Protocol for Window {
    fn summary(&self, method: &str, _: &Value) -> craft_control::server::Summary {
        craft_control::server::Summary { what: method.into(), effect: Effect::Changes, command: None, steps: None, long: false }
    }
    fn document(&self) -> &'static str {
        "mailbox"
    }
    fn change_event(&self) -> &'static str {
        "mailbox.changed"
    }
    fn revision_method(&self) -> &'static str {
        "mailbox.revision"
    }
    fn docs(&self) -> &'static str {
        "docs/mcp.md"
    }
    fn capabilities(&self) -> Value {
        json!({})
    }
}

/// A command waits for the user as long as they take, its answer the call's; and once the client
/// takes its call back meanwhile, the window is told, the call ends and the next one is asked.
#[test]
fn a_command_taken_back_is_taken_back_from_the_window() {
    use craft_control::server::{Hub, Waits as Held};
    let token = "0123456789abcdef0123456789abcdef";
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, asked) = std::sync::mpsc::channel::<craft_control::ControlRequest>();
    let hub = std::sync::Arc::new(Hub::new(Window, || {}, 1 << 20).with_waits(Held { short: Duration::from_millis(50), ..Held::default() }));
    let stop = hub.listen_stoppable(listener, token.into(), tx, false).unwrap();
    let mut c = Connection::new(app(), &address, Some(token));
    let client = Client::default();
    let patience = Duration::from_secs(20);

    // The user takes a while: allowed, the answer comes.
    let user = std::thread::spawn(move || {
        let request = asked.recv_timeout(patience).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        request.reply.send(json!({"ok": true, "result": "flagged"})).unwrap();
        asked
    });
    assert_eq!(MailTools::run_in_window(&mut c, json!({"command": "mail.flag"}), &client), Ok(json!("flagged")));
    let asked = user.join().unwrap();

    // The client takes the call back while the user is asked: `Ahead` hears it.
    let line = "{\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":2}}\n";
    client.at(Some(json!(2)));
    let heard = client.clone();
    let user = std::thread::spawn(move || {
        let request = asked.recv_timeout(patience).unwrap();
        assert!(!request.ticket.is_cancelled());
        drop(Ahead::of(line.as_bytes(), heard).unwrap());
        let end = Instant::now() + patience;
        while !request.ticket.is_cancelled() {
            assert!(Instant::now() < end, "the window isn't told");
            std::thread::sleep(Duration::from_millis(5));
        }
        asked
    });
    assert_eq!(MailTools::run_in_window(&mut c, json!({"command": "mail.flag"}), &client), Err(TAKEN_BACK.into()));
    let asked = user.join().unwrap();

    // Taken back before the server came to it: never asked. And the window gone: said so.
    assert_eq!(MailTools::run_in_window(&mut c, json!({"command": "mail.flag"}), &client), Err(TAKEN_BACK.into()));
    assert!(asked.try_recv().is_err());
    let user = std::thread::spawn(move || {
        let request = asked.recv_timeout(patience).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        stop.stop();
        drop(request);
    });
    assert_eq!(MailTools::run_in_window(&mut c, json!({"command": "mail.flag"}), &Client::default()), Err(STOPPED.into()));
    user.join().unwrap();
}
