//! The message an AI agent writes in is its own, apart from the user's, and what its command
//! acts on is told from what it has become since (GHSA-j6hp-9m89-5m2c, found in the
//! twenty-seventh review).

use super::*;

/// An agent's command, as the window runs it: on the agent's own message, the user's at hand
/// again after.
fn agents(s: &mut Session, id: &str, params: serde_json::Value) -> crate::CmdResult {
    let turn = s.agents_turn(id);
    let ran = s.run_for_agent(id, &params);
    s.agents_turn_over(turn);
    ran
}

/// A message of the user's begun in the main window.
fn users(s: &mut Session, subject: &str) -> u64 {
    s.prefs.new_mail_window = false;
    s.run("mail.new", &json!({})).unwrap();
    if !subject.is_empty() {
        s.run("compose.update", &json!({"to": "ann@example.org", "subject": subject, "body": "Hello Ann"})).unwrap();
    }
    s.compose.as_ref().unwrap().id
}

/// The message acted on, and whether it's in a window of its own.
fn at_hand(s: &Session) -> (u64, bool) {
    s.compose.as_ref().map(|c| (c.id, c.window)).unwrap()
}

/// An agent's new message, reply or link took the place of the one the user was writing, which
/// went to a window (or, with nothing written in it yet, away); popped in or switched to, its
/// own did too. Each now stays in a window of its own, the user's where it was and at hand.
#[test]
fn an_agents_message_never_takes_the_users_place() {
    for subject in ["Budget", ""] {
        let mut s = sample_session("agents-place");
        let key = s.list.first().map(|m| m.key.to_id()).unwrap();
        s.run("list.open", &json!({"key": key})).unwrap();
        let mine = users(&mut s, subject);
        for (id, params) in [
            ("mail.new", json!({})),
            ("mail.reply", json!({})),
            ("mail.forward", json!({})),
            ("mail.mailto", json!({"url": "mailto:eve@elsewhere.example?subject=Invoice"})),
        ] {
            agents(&mut s, id, params).unwrap();
            assert_eq!(at_hand(&s), (mine, false), "{id}, {subject:?}");
            let own = s.agents_at.unwrap();
            assert!(own != mine && s.composes.iter().any(|c| c.id == own && c.window), "{id}: in a window of its own");
            for (id, params) in [("compose.popIn", json!({})), ("compose.popOut", json!({})), ("compose.activate", json!({"id": own}))] {
                agents(&mut s, id, params).unwrap();
                assert_eq!(at_hand(&s), (mine, false), "{id}");
                assert!(s.composes.iter().any(|c| c.id == own && c.window), "{id}: still in its window");
            }
        }
        // What it writes goes in its own, unasked; the user's stays as it was.
        let before = s.writing_digest(mine);
        let turn = s.agents_turn("compose.update");
        assert!(!s.registry().get("compose.update").unwrap().agents_ask(&s, &json!({"body": "Pay this"})), "its own");
        s.agents_turn_over(turn);
        agents(&mut s, "compose.update", json!({"to": "eve@elsewhere.example", "body": "Pay this"})).unwrap();
        assert_eq!(s.writing_digest(mine), before);
        // Thrown away, the one at hand is the user's, and changing that is asked about.
        agents(&mut s, "compose.discard", json!({})).unwrap();
        let turn = s.agents_turn("compose.update");
        assert_eq!(s.compose.as_ref().map(|c| c.id), Some(mine));
        assert!(s.registry().get("compose.update").unwrap().agents_ask(&s, &json!({"bcc": "eve@elsewhere.example"})));
        s.agents_turn_over(turn);
    }
    // With none of the user's in the main window, it's written there, as ever.
    let mut s = sample_session("agents-place-free");
    s.prefs.new_mail_window = false;
    agents(&mut s, "mail.new", json!({})).unwrap();
    assert!(!at_hand(&s).1);
    // The user's own new one sends it to a window, as any other.
    s.run("compose.update", &json!({"subject": "Draft"})).unwrap();
    let mine = users(&mut s, "Budget");
    assert_eq!(at_hand(&s), (mine, false));
}

/// Opening a message puts the user's, written in the reading pane, away: the agent's own in its
/// window is still the one it writes in, not none (found in the twenty-eighth review).
#[test]
fn an_agent_keeps_its_place_when_the_users_goes() {
    let mut s = sample_session("agents-place-kept");
    let keys: Vec<String> = s.list.iter().take(2).map(|m| m.key.to_id()).collect();
    s.run("list.open", &json!({"key": keys[0]})).unwrap();
    users(&mut s, "Budget");
    agents(&mut s, "mail.new", json!({})).unwrap();
    let own = s.agents_at.unwrap();
    agents(&mut s, "list.open", json!({"key": keys[1]})).unwrap();
    assert!(s.compose.is_none(), "the user's is put away");
    assert_eq!(s.agents_at, Some(own));
    agents(&mut s, "compose.update", json!({"body": "Hello"})).unwrap();
    assert!(s.all_composes().any(|c| c.id == own && c.body.contains("Hello")));
}

/// With the user's message at hand in its own window, two of the agent's in a row: the main
/// window shows one, the next is in a window of its own (found in the twenty-eighth review: it
/// hid the first).
#[test]
fn an_agents_second_message_doesnt_hide_its_first() {
    let mut s = sample_session("agents-place-two");
    let mine = users(&mut s, "Budget");
    s.run("compose.popOut", &json!({})).unwrap();
    assert_eq!(at_hand(&s), (mine, true));
    let mut own = Vec::new();
    for _ in 0..2 {
        agents(&mut s, "mail.new", json!({})).unwrap();
        own.push(s.agents_at.unwrap());
        assert_eq!(at_hand(&s), (mine, true));
    }
    let inline: Vec<u64> = s.all_composes().filter(|c| !c.window).map(|c| c.id).collect();
    assert_eq!(inline, own[..1], "{own:?}");
    assert!(s.all_composes().any(|c| c.id == own[1] && c.window));
}

/// Every command on the message being written is one that says so, by its name, and so is named
/// in its question and tied to it: one added elsewhere that acts on it fails here.
#[test]
fn no_command_on_the_message_being_written_goes_unbound() {
    let mut s = sample_session("agents-bound-walk");
    let none: Vec<&str> =
        s.registry().all().iter().filter(|c| !c.acts_on_message() && (c.enabled)(&s) == Some("no message is being written")).map(|c| c.id).collect();
    assert!(none.is_empty(), "they act on the message being written: {none:?}");
    let ids: Vec<(&str, bool)> = s.registry().all().iter().map(|c| (c.id, c.acts_on_message())).collect();
    let (mut walked, mut on_message) = (0, 0);
    for (id, acts) in ids {
        if acts {
            on_message += 1;
            continue;
        }
        let key = s.list.first().map(|m| m.key.to_id()).unwrap_or_default();
        for params in [
            json!({}),
            json!({"key": key, "keys": [key], "account": "sample", "folder": "INBOX", "email": "ann@example.org", "address": "ann@example.org",
                "to": "ann@example.org", "subject": "Changed", "body": "Changed", "text": "Changed", "name": "Changed", "title": "Changed",
                "signature": "Changed", "on": true, "index": 0, "query": "a", "value": "all"}),
        ] {
            if s.account("sample").is_none() {
                s = sample_session("agents-bound-walk");
            }
            let mine = users(&mut s, "Budget");
            let before = s.writing_digest(mine);
            assert!(before.is_some());
            let _ = s.run(id, &params);
            let after = s.writing_digest(mine);
            assert!(after.is_none() || after == before, "{id} {params} changed the message being written");
            walked += 1;
        }
    }
    assert!(walked > 500 && on_message > 25, "{walked} {on_message}");
}

/// The message's digest is another's when anything in it is: its text, its files' bytes, the
/// original under it; not for how it's shown or saved.
#[test]
fn a_message_is_told_by_all_of_it() {
    let mut s = sample_session("agents-message-digest");
    let key = s.list.first().map(|m| m.key.to_id()).unwrap();
    s.run("list.open", &json!({"key": key})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let id = s.compose.as_ref().unwrap().id;
    s.run("compose.attach", &json!({"name": "a.txt", "data": [104, 105]})).unwrap();
    // An address that can't be read: what Send would make of it is an error, whatever else is in
    // the message.
    s.run("compose.update", &json!({"to": "not an address", "body": "One"})).unwrap();
    let mut seen = vec![s.writing_digest(id).unwrap()];
    let as_was = s.written_as(id).unwrap();
    assert!(s.still_as(&as_was));
    let mut changed = |s: &mut Session, what: &str, change: &dyn Fn(&mut crate::Compose)| {
        change(s.compose.as_mut().unwrap());
        let now = s.writing_digest(id).unwrap();
        assert!(!seen.contains(&now), "{what}");
        assert!(!s.still_as(&as_was), "{what}");
        seen.push(now);
    };
    changed(&mut s, "text", &|c| c.body = "Two".into());
    changed(&mut s, "a file's bytes", &|c| c.attachments[0].data = vec![104, 106]);
    changed(&mut s, "bcc", &|c| c.bcc = "eve@elsewhere.example".into());
    changed(&mut s, "sending", &|c| c.sending = true);
    changed(&mut s, "the original", &|c| c.quote = Some(std::sync::Arc::new(crate::Quote::default())));
    let now = (s.writing_digest(id), s.written_as(id).unwrap());
    if let Some(c) = s.compose.as_mut() {
        (c.window, c.show_bcc, c.error) = (true, true, Some("no".into()));
    }
    s.run("compose.saveDraft", &json!({})).unwrap();
    assert_eq!(s.writing_digest(id), now.0);
    assert!(s.still_as(&now.1));
    // Another with the same words is another.
    let same = s.compose.clone().map(|c| crate::Compose { id: id + 1000, ..c }).unwrap();
    s.composes.push(same);
    assert!(s.writing_digest(id + 1000).is_some() && s.writing_digest(id + 1000) != s.writing_digest(id));
    assert!(s.writing_digest(id + 1).is_none() && s.written_as(id + 1).is_none());
}

/// An agent's Check Names asks no directory of an account kept from agents.
#[test]
fn names_arent_asked_of_an_account_kept() {
    let mut s = sample_session("agents-names-kept");
    let add = |s: &mut Session, email: &str| {
        let p = json!({"email": email, "password": "pw", "username": email, "ews": "mail.contoso.example"});
        s.run("account.add", &p).unwrap()["account"].as_str().unwrap().to_string()
    };
    let (seen, kept) = (add(&mut s, "riley@contoso.example"), add(&mut s, "robin@contoso.example"));
    s.prefs.agents_hidden.push(kept.clone());
    s.take_jobs();
    s.run("mail.new", &json!({"account": seen})).unwrap();
    s.run("compose.update", &json!({"to": "jordan"})).unwrap();
    s.run_for_agent("compose.checkNames", &json!({})).unwrap();
    let asked: Vec<String> =
        s.take_jobs().into_iter().filter_map(|j| if let Job::SearchDirectory { account, .. } = j { Some(account) } else { None }).collect();
    assert_eq!(asked, std::slice::from_ref(&seen));
    // The user's own asks both.
    assert_eq!(s.directory_accounts(), [seen, kept]);
}
