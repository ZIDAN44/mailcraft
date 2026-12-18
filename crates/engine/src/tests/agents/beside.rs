//! What an AI agent's command leaves as the user had it: what they selected and have open, their
//! settings, what they brought back (GHSA-j6hp-9m89-5m2c, found in the twenty-eighth review).

use super::*;

fn ids(keys: &[mailcraft_model::MessageKey]) -> Vec<String> {
    keys.iter().map(|k| k.to_id()).collect()
}

/// An agent's command on messages it names left them selected, and what the user did next was
/// done to them. The user's stay selected and open, whatever it does to the others.
#[test]
fn an_agents_messages_leave_the_users_selected() {
    for (id, more) in [
        ("mail.flag", json!({})),
        ("mail.markUnread", json!({})),
        ("mail.archive", json!({})),
        ("mail.delete", json!({})),
        ("mail.delete", json!({"permanent": true})),
        ("mail.snooze", json!({"preset": "tomorrow"})),
    ] {
        let mut s = sample_session("agents-selection-kept");
        let all: Vec<_> = s.list.iter().map(|m| m.key.clone()).collect();
        s.run("list.open", &json!({"key": all[0].to_id()})).unwrap();
        s.run("list.select", &json!({"key": all[1].to_id(), "toggle": true})).unwrap();
        let before = (s.selection.clone(), s.focus.clone(), s.anchor.clone(), s.reading.as_ref().map(|r| r.key.clone()));
        assert!(!before.0.is_empty() && !before.0.contains(&all[3]));
        let mut params = more.clone();
        params["keys"] = json!([all[3].to_id()]);
        s.run_for_agent(id, &params).unwrap();
        assert_eq!((s.selection.clone(), s.focus.clone(), s.anchor.clone(), s.reading.as_ref().map(|r| r.key.clone())), before, "{id} {more}");
        // Refused, they stay too.
        assert!(s.run_for_agent("mail.move", &json!({"keys": [all[4].to_id()], "folder": "No such"})).is_err());
        assert_eq!(s.selection, before.0, "{id}");
    }
    // The user's own is as it was: the messages named are selected.
    let mut s = sample_session("agents-selection-own");
    let key = s.list[2].key.clone();
    s.run("mail.flag", &json!({"keys": [key.to_id()]})).unwrap();
    assert_eq!(s.selection, [key]);
}

/// Some of the user's deleted by it, allowed: the rest stay selected. With nothing open, nothing
/// is opened for them.
#[test]
fn what_goes_is_no_longer_selected() {
    let mut s = sample_session("agents-selection-some");
    let all: Vec<_> = s.list.iter().map(|m| m.key.clone()).collect();
    s.selection = all[..2].to_vec();
    s.reading = None;
    s.run_for_agent("mail.delete", &json!({"keys": ids(&all[..1])})).unwrap();
    assert_eq!(s.selection, [all[1].clone()]);
    assert!(s.reading.is_none());
    s.run_for_agent("mail.delete", &json!({"keys": ids(&all[1..2])})).unwrap();
    assert!(!s.selection.contains(&all[1]) && s.reading.is_none());
}

/// The length a free time is looked for and where the search box looks were kept from an agent's
/// look, unasked.
#[test]
fn looking_saves_no_setting_of_the_users() {
    let mut s = sample_session("agents-no-setting");
    let before = (s.prefs.free_time_minutes, s.prefs.search_scope);
    let other = if before.0 == 120 { 45 } else { 120 };
    assert!(before.1 != SearchScope::All);
    let found = s.run_for_agent("calendar.findFree", &json!({"minutes": other})).unwrap();
    let r = s.run_for_agent("search.run", &json!({"query": "mix", "scope": "all"})).unwrap();
    assert_eq!(r["scope"], "all", "where it looked, all the same");
    assert_eq!((s.prefs.free_time_minutes, s.prefs.search_scope), before);
    // As long as it asked for.
    if let (Some(start), Some(end)) = (found["start"].as_i64(), found["end"].as_i64()) {
        assert_eq!(end - start, i64::from(other) * 60);
    }
    // The user's own are kept, as before.
    s.run("calendar.findFree", &json!({"minutes": other})).unwrap();
    s.run("search.run", &json!({"query": "mix", "scope": "all"})).unwrap();
    assert_eq!((s.prefs.free_time_minutes, s.prefs.search_scope), (other, SearchScope::All));
}

/// A message the agent wrote, sent by the user and taken back, was the agent's still: thrown
/// away unasked, with no copy left.
#[test]
fn one_the_user_took_back_isnt_the_agents() {
    let mut s = Session::open(Some(temp("agents-took-back")), mailcraft_model::dates::Clock::new(NOW, 0));
    s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap();
    s.prefs.agents_run = true;
    s.take_jobs();
    s.run("options.undoSend", &json!({"seconds": 10})).unwrap();
    s.run_for_agent("mail.new", &json!({})).unwrap();
    s.run_for_agent("compose.update", &json!({"to": "ann@example.org", "subject": "Plans", "body": "Hi"})).unwrap();
    let asks = |s: &Session, id: &str| s.registry().get(id).unwrap().agents_ask(s, &json!({}));
    assert!(!asks(&s, "compose.discard"), "its own");
    s.run("compose.send", &json!({})).unwrap();
    let id = s.run("outbox.undoSend", &json!({})).unwrap()["compose"].as_u64().unwrap();
    let back = s.all_composes().find(|c| c.subject == "Plans").unwrap();
    assert_eq!(back.id, id, "the one taken back");
    assert!(!s.agents_own(back));
    assert!(s.activate_compose(id) && asks(&s, "compose.discard") && asks(&s, "compose.update"));
}

/// One the agent wrote, sent by the user and refused by the server, was the agent's still too.
#[test]
fn one_the_user_sent_that_comes_back_isnt_the_agents() {
    let (mut s, id) = server_account("agents-refused", json!({"email": "riley@studio.example", "password": "pw"}), &[("INBOX", FolderRole::Inbox)]);
    s.prefs.agents_run = true;
    let asks = |s: &Session, id: &str| s.registry().get(id).unwrap().agents_ask(s, &json!({}));
    s.run_for_agent("mail.new", &json!({"account": id})).unwrap();
    s.run_for_agent("compose.update", &json!({"to": "ben@x.example", "subject": "Plans", "body": "Hi"})).unwrap();
    let c = s.compose.as_ref().unwrap().id;
    assert!(!asks(&s, "compose.discard"), "its own");
    s.run("compose.send", &json!({})).unwrap();
    s.apply(Event::SendFailed { account: id, id: c, error: "no such person".into() });
    let back = s.all_composes().find(|x| x.id == c).unwrap();
    assert!(back.error.is_some() && !s.agents_own(back));
    assert!(s.activate_compose(c) && asks(&s, "compose.discard") && asks(&s, "compose.update"));
}

/// Commands on the message open are tied to it, its attachments' among them.
#[test]
fn an_attachment_opened_is_the_message_opens() {
    let mut s = sample_session("agents-attachment-key");
    let keys: Vec<_> = s.list.iter().map(|m| m.key.to_id()).collect();
    s.run("list.open", &json!({"key": keys[0]})).unwrap();
    for id in ["attachment.preview", "attachment.openMessage"] {
        assert!(s.registry().get(id).unwrap().on_open_message, "{id}");
        let e = s.run_for_agent(id, &json!({"index": 0, "key": keys[1]})).unwrap_err();
        assert!(e.to_string().contains("isn't the one named"), "{id}: {e}");
    }
}
