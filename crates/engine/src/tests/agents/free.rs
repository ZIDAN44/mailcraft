//! Agents are asked about every command but those marked safe (GHSA-j6hp-9m89-5m2c).

use super::*;
use crate::AgentRule;

/// Every command is marked safe with a reason, the user's alone with one, or asks; one added
/// with no mark asks, whatever it's given.
#[test]
fn a_command_with_no_mark_asks() {
    let s = sample_session("agents-free-walk");
    let (mut free, mut asks, mut never) = (0, 0, Vec::new());
    for c in s.registry().all() {
        match c.agents {
            AgentRule::Free(why) | AgentRule::FreeWhen(_, why) => {
                assert!(why.split_whitespace().count() >= 5, "{}: why it's safe: {why:?}", c.id);
                assert!(!c.must_ask, "{}: marked free and asking", c.id);
                free += 1;
            }
            AgentRule::Never(why) => {
                assert!(!why.trim().is_empty(), "{}", c.id);
                assert_eq!(s.agent_command(c.id), Err(why.to_string()), "{}", c.id);
                assert!(c.agents_ask(&s, &json!({})) && c.agents_free_why().is_none(), "{}", c.id);
                never.push(c.id);
            }
            AgentRule::Asks => {
                assert!(c.agents_ask(&s, &json!({})) && c.agents_free_why().is_none(), "{}", c.id);
                asks += 1;
            }
        }
        // The agents' own settings, whatever is added to them.
        assert!(!c.id.starts_with("options.agents") || matches!(c.agents, AgentRule::Never(_)), "{}", c.id);
    }
    never.sort_unstable();
    assert_eq!(
        never,
        ["options.agents", "options.agentsAccount", "options.agentsAlways", "options.agentsAlwaysAll", "options.agentsRun", "security.findKeys"]
    );
    assert!(free > 100 && asks > 250, "{free} free, {asks} asking");
    let new = crate::CommandSpec::new("made.up", "Made up", "Nowhere", |_, _| Ok(json!({})));
    assert!(new.agents_ask(&s, &json!({})) && !new.agents_always_free());
    // Saying that it asks wins over a mark that it's free.
    let both = new.clone().agents_free("a reason that should not count").asks();
    assert!(both.agents_ask(&s, &json!({})) && !both.agents_always_free() && both.agents_free_why().is_none());
}

/// The commands agents run without being asked about, each with why it's safe: a change here is
/// to be reviewed as one to a lock. Saved again with `MAILCRAFT_SNAPSHOTS=save`.
#[test]
fn the_free_list_is_as_reviewed() {
    let mut now: Vec<String> = crate::cmd::registry()
        .all()
        .iter()
        .filter_map(|c| {
            let when = if c.agents_always_free() { "always" } else { "sometimes" };
            c.agents_free_why().map(|why| format!("{}\t{when}\t{why}\n", c.id))
        })
        .collect();
    now.sort_unstable();
    let now = now.concat();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/agents/free.txt");
    if std::env::var("MAILCRAFT_SNAPSHOTS").is_ok_and(|v| v == "save") {
        std::fs::write(file, &now).unwrap();
    }
    let reviewed = std::fs::read_to_string(file).unwrap().replace("\r\n", "\n");
    assert_eq!(now, reviewed, "the commands agents run unasked changed: review each, then save the list again");
}

/// A command marked free changes nothing the user would miss: none is a setting beyond how the
/// window looks, none takes a file, and none reaches a server with what an agent gives it.
#[test]
fn free_commands_send_nothing_and_change_no_mail() {
    let mut s = sample_session("agents-free-run");
    let key = s.list.first().map(|m| m.key.to_id()).unwrap();
    s.run("list.open", &json!({"key": key})).unwrap();
    s.take_jobs();
    let mail = |s: &Session| {
        let flags: Vec<String> = s.list.iter().map(|m| format!("{} {:?}", m.key.to_id(), m.flags)).collect();
        (flags, serde_json::to_string(&s.pim).unwrap(), serde_json::to_string(&s.rules).unwrap())
    };
    let before = mail(&s);
    let given = json!({"email": "zoe@studio.example", "query": "is:unread", "account": "sample", "folder": "INBOX", "key": key, "name": "calendar",
        "mode": "week", "by": "title", "value": "all", "heading": "Today", "group": "x", "color": "blue", "day": 0, "count": 2, "view": "all"});
    let free: Vec<&str> = s.registry().all().iter().filter(|c| c.agents_always_free() || c.begins.is_some()).map(|c| c.id).collect();
    for id in free {
        for params in [json!({}), given.clone()] {
            // Refused or not: either way, nothing changes.
            let _ = s.run_for_agent(id, &params);
        }
        let sent: Vec<_> = s.take_jobs().into_iter().filter(|j| !matches!(j, Job::FetchBody { .. } | Job::SyncFolder { .. })).collect();
        assert!(sent.is_empty(), "{id}: {sent:?}");
        s.run("view.mail", &json!({})).unwrap();
        s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
        s.run("list.filter", &json!({"value": "all"})).unwrap();
        s.run("view.arrange", &json!({"by": "date"})).unwrap();
        assert_eq!(mail(&s), before, "{id}");
        s.take_jobs();
    }
}

/// Those free only with some params ask with the others.
#[test]
fn a_command_free_only_sometimes_asks_the_rest_of_the_time() {
    let mut s = sample_session("agents-free-when");
    let asks = |s: &Session, id: &str, v: serde_json::Value| s.registry().get(id).is_some_and(|c| c.agents_ask(s, &v));
    let key = s.list.first().map(|m| m.key.to_id()).unwrap();
    assert!(!asks(&s, "search.run", json!({"query": "budget"})));
    assert!(asks(&s, "search.run", json!({"query": "budget", "remember": true})), "kept among the user's");
    assert!(!asks(&s, "message.read", json!({})));
    assert!(asks(&s, "message.read", json!({"key": key})), "opened, and so marked read");
    // Nothing being written, or the user's message: asked.
    assert!(asks(&s, "compose.update", json!({"body": "Hi"})));
    s.run("mail.new", &json!({})).unwrap();
    let mine = s.compose.as_ref().unwrap().id;
    assert!(asks(&s, "compose.update", json!({"body": "Hi"})) && asks(&s, "compose.activate", json!({"id": mine})));
    s.run_for_agent("mail.new", &json!({})).unwrap();
    let own = s.compose.as_ref().unwrap().id;
    assert!(!asks(&s, "compose.update", json!({"body": "Hi"})) && !asks(&s, "compose.activate", json!({"id": own})));
    assert!(asks(&s, "compose.activate", json!({"id": mine})) && asks(&s, "compose.activate", json!({})), "the user's, or none");
}

/// An agent showing the calendar, which it may unasked, doesn't bring forward the window the
/// user has it open in (issue #577): that takes the keyboard from what they're typing in, and the
/// next Delete would be the calendar's. Opening one asks.
#[test]
fn an_agent_takes_the_keyboard_to_no_modules_window() {
    let mut s = sample_session("agents-module-window");
    let open = json!({"name": "calendar"});
    assert!(s.registry().get("view.moduleWindow").unwrap().agents_ask(&s, &open));
    s.run("view.moduleWindow", &open).unwrap();
    s.run_for_agent("view.calendar", &json!({})).unwrap();
    assert_eq!((s.module, s.module_raised), (crate::Module::Mail, None));
    s.run("view.calendar", &json!({})).unwrap();
    assert_eq!(s.module_raised, Some(crate::Module::Calendar), "the user's own does");
}
