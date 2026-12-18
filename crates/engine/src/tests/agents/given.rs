//! What an AI agent's command names, as it's given (GHSA-j6hp-9m89-5m2c, found in the seventh
//! review): a message named as no message isn't taken for none, the rules it exports leave out
//! the accounts kept from agents, and no file it names is in MailCraft's own data.

use super::*;

/// Found in the seventh review: `"key": ""`, or `"keys"` that were no list of messages, were
/// taken for none given: the message open, or those selected, by then. They're refused.
#[test]
fn a_message_named_as_none_isnt_taken_for_none() {
    let mut s = sample_session("agents-junk-key");
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let first = s.list[0].key.to_id();
    s.run("list.open", &json!({"key": first})).unwrap();
    for key in [json!(""), json!(7), json!("not a key")] {
        let e = s.run("message.showPictures", &json!({"key": key})).unwrap_err().to_string();
        assert!(e.contains("is not a message"), "{key}: {e}");
    }
    assert!(s.run("message.showPictures", &json!({"key": null})).is_ok(), "none given");
    s.selection = vec![s.list[0].key.clone()];
    for keys in [json!(""), json!([]), json!(["not a key"]), json!([first, "not a key"])] {
        let e = s.run("mail.flag", &json!({"keys": keys})).unwrap_err().to_string();
        assert!(e.contains("`keys`"), "{keys}: {e}");
    }
    assert!(!s.list[0].flags.flagged, "nothing flagged");
}

/// Found in the seventh review: Export rules wrote an account's rules kept from agents, its
/// address with them, to the file an agent named. An agent's export leaves them out; the
/// user's has them all.
#[test]
fn an_agents_rules_export_leaves_out_the_accounts_kept_from_it() {
    let (mut s, zoe) = sample_kept_from_agents("agents-rules-export");
    let rule = |name: &str, account: &str| json!({"name": name, "account": account, "conditions": [{"if": "anyText", "value": "@"}], "actions": [{"do": "markRead"}]});
    s.run("rules.add", &json!({"rule": rule("Kept", "sample")})).unwrap();
    s.run("rules.add", &json!({"rule": rule("Seen", &zoe)})).unwrap();
    let folder = scratch("agents-rules-export-file");
    std::fs::create_dir_all(&folder).unwrap();
    let (theirs, mine) = (folder.join("theirs.json"), folder.join("mine.json"));
    let done = s.run_for_agent("rules.export", &json!({"path": theirs.display().to_string()})).unwrap();
    assert_eq!(done["rules"], 1);
    let written = std::fs::read_to_string(&theirs).unwrap();
    assert!(written.contains("\"Seen\"") && !written.contains("\"Kept\"") && !written.contains("riley@studio.example"), "{written}");
    s.run("rules.export", &json!({"path": mine.display().to_string()})).unwrap();
    assert!(std::fs::read_to_string(&mine).unwrap().contains("\"Kept\""));
    assert_eq!(s.agent_rules_exported().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Seen"]);
}

/// Found in the seventh review: an agent's command could write into MailCraft's own data (an
/// attachment saved over `keymap.json`, the OpenPGP settings), changing what it does and whose
/// keys it trusts. A file or folder an agent names there is refused, asked about or run; the
/// user's isn't, nor one elsewhere.
#[test]
fn an_agent_names_no_file_in_mailcrafts_own_data() {
    let mut s = Session::open(Some(temp("agents-own-data")), mailcraft_model::dates::Clock::new(NOW, 0));
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    let root = s.store.as_ref().unwrap().root().to_path_buf();
    let elsewhere = scratch("agents-own-data-elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    for inside in [root.join("keymap.json"), root.join("new folder").join("x.json"), root.join("..").join(root.file_name().unwrap()).join("y.json")] {
        let path = inside.display().to_string();
        for (command, params) in
            [("rules.export", json!({"path": path})), ("attachment.saveAll", json!({"dir": path})), ("file.addToFolder", json!({"paths": [path]}))]
        {
            let asked = s.agent_may_run(command, &params);
            assert!(asked.as_ref().is_err_and(|e| e.contains("MailCraft's own data")), "{command} {path}: {asked:?}");
            let ran = s.run_for_agent(command, &params);
            assert!(ran.as_ref().is_err_and(|e| e.to_string().contains("MailCraft's own data")), "{command} {path}: {ran:?}");
        }
    }
    assert!(!root.join("keymap.json").exists());
    let outside = elsewhere.join("rules.json").display().to_string();
    assert!(s.agent_may_run("rules.export", &json!({"path": outside})).is_ok());
    s.run_for_agent("rules.export", &json!({"path": outside})).unwrap();
    s.run("rules.export", &json!({"path": root.join("mine.json").display().to_string()})).unwrap();
}

/// Found in the eighth review: the data folder named through this computer's own share
/// (`\\localhost\C$\…`), or as a device (`\\.\C:\…`), resolved to a name no comparison with
/// the folder's saw: an agent's file went there. A path off this computer's drives is refused.
#[cfg(windows)]
#[test]
fn an_agent_names_no_file_through_a_share() {
    let mut s = Session::open(Some(temp("agents-own-data-share")), mailcraft_model::dates::Clock::new(NOW, 0));
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    let root = std::fs::canonicalize(s.store.as_ref().unwrap().root()).unwrap();
    let plain = root.display().to_string();
    let plain = plain.strip_prefix(r"\\?\").unwrap_or(&plain).to_string();
    let (drive, rest) = plain.split_once(":\\").unwrap();
    for path in [format!(r"\\localhost\{drive}$\{rest}\rules.json"), format!(r"\\.\{drive}:\{rest}\rules.json")] {
        let params = json!({"path": path});
        let asked = s.agent_may_run("rules.export", &params);
        assert!(asked.as_ref().is_err_and(|e| e.contains("a drive of this computer's")), "{path}: {asked:?}");
        let ran = s.run_for_agent("rules.export", &params);
        assert!(ran.is_err(), "{path}: {ran:?}");
        assert!(!root.join("rules.json").exists(), "{path}: written");
    }
}

/// Found in the eighth review: an agent's Delete, conversations on, deleted each named row's
/// whole conversation as it was by then. The messages it names are those deleted, the window
/// having named each of the conversation's as it asked; the user's Delete is as before.
#[test]
fn an_agents_delete_takes_the_messages_named() {
    let mut s = sample_session("agents-delete-named");
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    s.prefs.conversations = true;
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let head = s.list.iter().map(|m| m.key.clone()).find(|k| s.with_conversations(std::slice::from_ref(k)).len() > 1).expect("a conversation");
    let whole = s.with_conversations(std::slice::from_ref(&head));
    s.run_for_agent("mail.delete", &json!({"keys": [head.to_id()]})).unwrap();
    let left: Vec<&mailcraft_model::MessageKey> = s.list.iter().map(|m| &m.key).collect();
    assert!(!left.contains(&&head), "the one named deleted");
    assert!(whole.iter().filter(|k| **k != head).all(|k| left.contains(&k)), "the rest of it kept");
}

/// Found in the ninth review: an agent's Quick Step moving mail to an account kept from agents
/// moved the mail it sees there, and Run rules now, no rule named, ran every rule, one moving
/// mail there too. Both are refused or left out for an agent; the user's own run as before.
#[test]
fn an_agents_steps_and_rules_move_nothing_to_an_account_kept_from_it() {
    let mut s = sample_session("agents-step-kept");
    let zoe = s.run("account.add", &json!({"email": "zoe@soundlab.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    s.run("options.agentsAccount", &json!({"account": zoe, "on": false})).unwrap();
    let away = json!([{"do": "moveToAccount", "value": {"account": zoe, "folder": "INBOX"}}]);
    s.run("quickStep.create", &json!({"name": "Away", "actions": away})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let first = s.list[0].key.clone();
    s.take_jobs();
    for (command, params) in [("quickStep.run", json!({"name": "Away", "keys": [first.to_id()]})), ("quickStep.1", json!({"keys": [first.to_id()]}))]
    {
        let e = s.run_for_agent(command, &params).unwrap_err().to_string();
        assert!(e.contains("kept from AI agents"), "{command}: {e}");
    }
    assert!(s.take_jobs().is_empty() && s.list.iter().any(|m| m.key == first), "nothing moved");
    s.run("rules.set", &json!({"rules": [{"name": "Away", "conditions": [{"if": "anyText", "value": "@"}], "actions": away}]})).unwrap();
    assert_eq!(s.run_for_agent("rules.run", &json!({})).unwrap()["matched"], 0);
    assert!(s.run_for_agent("rules.run", &json!({"index": 0})).is_err());
    assert!(s.list.iter().any(|m| m.key == first), "nothing moved");
    assert!(s.run("rules.run", &json!({})).unwrap()["matched"].as_u64().is_some_and(|n| n > 0), "the user's own");
}

/// Found in the ninth review: a Quick Step was asked about only when it forwarded, so one that
/// moved or deleted the mail ran unasked when every command was allowed. Asked whenever it
/// moves or deletes; so is one that only marks, as every command not marked safe.
#[test]
fn a_quick_step_that_moves_or_deletes_is_asked_about() {
    let mut s = sample_session("agents-step-asks");
    for (name, action) in [
        ("Read", json!({"do": "markRead"})),
        ("Tidy", json!({"do": "moveToRole", "value": "archive"})),
        ("Bin", json!({"do": "delete"})),
        ("Inbox", json!({"do": "moveTo", "value": "INBOX"})),
    ] {
        s.run("quickStep.create", &json!({"name": name, "actions": [action]})).unwrap();
    }
    let registry = s.registry();
    let asks = |id: &str, v: Value| registry.get(id).is_some_and(|c| c.agents_ask(&s, &v));
    assert!(asks("quickStep.run", json!({"name": "Read"})) && asks("quickStep.1", json!({})));
    for (i, name) in ["Tidy", "Bin", "Inbox"].into_iter().enumerate() {
        assert!(asks("quickStep.run", json!({"name": name})), "{name}");
        assert!(asks(&format!("quickStep.{}", i + 2), json!({})), "{name}");
    }
    assert!(asks("quickStep.run", json!({"name": "None such"})));
}

/// Found in the ninth review: an Outlook file opened as a mailbox keeps MailCraft's copy beside
/// it, outside the data folder, so an agent could write over the copy, or the Outlook file
/// MailCraft never writes into. Neither is named by an agent's command; a file beside them is.
#[test]
fn an_agent_names_no_data_file_open_as_an_account() {
    let dir = scratch("agents-data-file");
    let docs = dir.join("Documents");
    std::fs::create_dir_all(&docs).unwrap();
    let pst = docs.join("Archive.pst");
    std::fs::write(&pst, b"an Outlook file, as far as this test goes").unwrap();
    let store = mailcraft_store::Store::open_packed(dir.join("app"), dir.join("MailCraft Files")).unwrap();
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.importPst", &json!({"path": pst})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let copy = docs.join("Archive.mailcraft");
    assert_eq!(s.store.as_ref().unwrap().data_file(&id).as_deref(), Some(copy.as_path()), "beside it");
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    for path in [&copy, &pst] {
        let path = path.to_string_lossy();
        let e = s.run_for_agent("rules.export", &json!({"path": path})).unwrap_err().to_string();
        assert!(e.contains("data file MailCraft has open"), "{path}: {e}");
        assert!(s.agent_may_run("rules.export", &json!({"path": path})).is_err(), "{path}");
    }
    assert!(s.run_for_agent("rules.export", &json!({"path": docs.join("rules.json")})).is_ok(), "beside them");
}

/// Found in the tenth review: Next folder, and Next unread across folders, stepped through the
/// folder pane's every account: an agent's opened a folder of one kept from agents, and its first
/// unread message (marking it read on the server); in All inboxes, Next and Next unread opened
/// its messages. Its steps stay among the accounts it sees, and so does its search; the user's
/// own go everywhere, as before.
#[test]
fn an_agent_steps_into_no_account_kept_from_it() {
    let (mut s, zoe) = super::sample_kept_from_agents("agents-step-pane");
    let folder = |path: &str, role| mailcraft_model::Folder {
        account: zoe.clone(),
        path: path.into(),
        delimiter: Some('/'),
        role,
        selectable: true,
        ..Default::default()
    };
    s.apply(Event::Folders { account: zoe.clone(), folders: vec![folder("INBOX", FolderRole::Inbox), folder("Notes", FolderRole::Other)] });
    s.run("folder.open", &json!({"account": zoe, "folder": "INBOX"})).unwrap();
    let at_zoe = |s: &Session| matches!(&s.view, View::Folder { account, .. } if *account == zoe);
    assert_eq!(s.run_for_agent("folderPane.prev", &json!({})).unwrap()["folder"], json!(null));
    assert!(at_zoe(&s) && s.reading.is_none());
    s.run_for_agent("list.nextUnread", &json!({"folders": true})).unwrap();
    s.run_for_agent("list.prevUnread", &json!({"folders": true})).unwrap();
    assert!(at_zoe(&s) && s.reading.is_none(), "{:?}", s.view);
    assert_eq!(s.run_for_agent("folderPane.next", &json!({})).unwrap()["folder"], "Notes");
    // In All inboxes: none of the sample's counted or opened.
    assert_eq!(s.run_for_agent("folder.unified", &json!({})).unwrap()["messages"], 0);
    assert!(s.list.iter().any(|m| m.key.account == "sample" && !m.flags.seen), "the user's list as it is");
    for (command, params) in [("list.first", json!({})), ("list.next", json!({})), ("list.nextUnread", json!({}))] {
        assert!(s.run_for_agent(command, &params).is_err(), "{command}");
    }
    assert!(s.reading.is_none());
    // Its search finds nothing of the sample's.
    assert_eq!(s.run_for_agent("search.run", &json!({"query": "the", "scope": "all"})).unwrap()["results"], 0);
    s.run_for_agent("search.clear", &json!({})).unwrap();
    // The user's own.
    s.run("folder.open", &json!({"account": zoe, "folder": "INBOX"})).unwrap();
    assert_eq!(s.run("folderPane.prev", &json!({})).unwrap()["account"], "sample");
    assert!(s.run("search.run", &json!({"query": "the", "scope": "all"})).unwrap()["results"].as_u64().is_some_and(|n| n > 0));
    s.run("folder.unified", &json!({})).unwrap();
    assert!(s.run("list.nextUnread", &json!({})).unwrap()["key"].as_str().is_some_and(|k| k.starts_with("sample:")));
}

/// Found in the tenth review: an agent's Update folder in All inboxes, or in the calendar, asked
/// the server of an account kept from agents too. Only those it sees; the user's every one.
#[test]
fn an_agents_update_reaches_no_account_kept_from_it() {
    let mut s = sample_session("agents-update-kept");
    let zoe = s.run("account.add", &json!({"email": "zoe@soundlab.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let inbox =
        mailcraft_model::Folder { account: zoe.clone(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
    s.apply(Event::Folders { account: zoe.clone(), folders: vec![inbox] });
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    s.run("options.agentsAccount", &json!({"account": zoe, "on": false})).unwrap();
    let asked = |s: &mut Session| s.take_jobs().iter().any(|j| format!("{j:?}").contains(&format!("\"{zoe}\"")));
    for open in ["folder.unified", "view.calendar"] {
        s.run(open, &json!({})).unwrap();
        s.take_jobs();
        s.run_for_agent("folder.sync", &json!({})).unwrap();
        assert!(!asked(&mut s), "{open}: the agent's");
        s.run("folder.sync", &json!({})).unwrap();
        assert!(asked(&mut s), "{open}: the user's own");
    }
}

/// Found in the tenth review: an AI agent's command was let go of by hand after it ran, so a
/// panic in what's checked and done around the command (whether it's enabled, the organisation's
/// locks) left the session as agents see it: the user's own commands after it were kept from
/// accounts kept from agents. Let go of whatever happens, and the panic said as an error.
#[test]
fn a_panic_around_an_agents_command_lets_go_of_it() {
    let (mut s, _) = super::sample_kept_from_agents("agents-panic-around");
    let spec = crate::CommandSpec::new("test.bad", "Bad", "Test", |_, _| Ok(json!({}))).when(|_| panic!("its check"));
    s.use_registry(crate::Registry::new(vec![spec]));
    let e = s.run_for_agent("test.bad", &json!({})).unwrap_err().to_string();
    assert!(e.contains("failed unexpectedly"), "{e}");
    assert!(s.reaches("sample"), "the user's own reach again");
}

/// Found in the twelfth review: an event found in an account that isn't one, as an agent's
/// command named it, was looked for in every account in its place, and the first's deleted. An
/// agent's finds none; the user's own goes on to the first that has it, as before.
#[test]
fn an_agent_naming_no_account_finds_no_event_elsewhere() {
    let (mut s, _) = super::sample_kept_from_agents("agents-event-no-account");
    s.run("options.agentsAccount", &json!({"account": "sample", "on": true})).unwrap();
    let uid = s.run("event.create", &json!({"summary": "Review", "start": "2026-12-01T10:00"})).unwrap()["uid"].as_str().unwrap().to_string();
    assert!(s.run_for_agent("event.delete", &json!({"uid": uid, "account": "nowhere"})).is_err());
    assert!(s.find_event(&uid).is_some(), "the agent's deleted nothing");
    assert_eq!(s.find_event_in(Some("nowhere"), &uid).map(|(a, _)| a), Some("sample"), "the user's own");
}

/// Found in the fourteenth review: a param a command didn't take was let through, and one of
/// 25,000 characters pushed what it did out of the JSON the question showed. A command that asks
/// first refuses one, so each of their params is one its params name: none read wrong (a name
/// with a space in it is prose read as one), and `account` among those that take one.
#[test]
fn the_params_of_a_command_that_asks_are_read_as_named() {
    for spec in crate::cmd::registry().all().iter().filter(|c| !c.agents_always_free()) {
        let named = crate::agents::params_named(spec.params);
        assert!(named.iter().all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')), "{}: {named:?}", spec.id);
        if spec.params.contains("\"account\"") {
            assert!(named.contains(&"account"), "{}: {named:?}", spec.id);
        }
    }
    let mut s = sample_session("agents-params-taken");
    s.prefs.agents_run = true;
    let e = s.agent_may_run("account.update", &json!({"account": "sample", "aaaa": "a"})).unwrap_err();
    assert!(e.contains("`aaaa` isn't a param of account.update"), "{e}");
    s.agent_may_run("account.update", &json!({"account": "sample", "imapHost": "imap.elsewhere.example"})).unwrap();
}
