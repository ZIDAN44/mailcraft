//! An AI agent's `keys` name mail of any folder it reads, for the commands that take it so
//! ([`crate::agents::KEYS_ANYWHERE`]): acted on there, the window left as it was.

use super::*;
use mailcraft_model::MessageKey;

const SHORT: &str = "Projects/Short film";

/// A session with agents let run, INBOX open with one message selected, and three messages of
/// other folders: two of `SHORT`, one of `Sent`.
fn setup(name: &str) -> (Session, [MessageKey; 3]) {
    let mut s = sample_session(name);
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let first = s.list[0].key.to_id();
    s.run("list.select", &json!({"key": first})).unwrap();
    let short: Vec<MessageKey> = s.folder_state("sample", SHORT).messages.iter().map(|m| m.key.clone()).collect();
    let sent = s.folder_state("sample", "Sent").messages[0].key.clone();
    let [k1, k2] = short.as_slice() else { panic!("{short:?}") };
    (s, [k1.clone(), k2.clone(), sent])
}

/// The message `message_id` in `folder`, as that folder keeps it.
fn held(s: &mut Session, folder: &str, message_id: &str) -> Option<mailcraft_model::Summary> {
    s.folder_state("sample", folder).messages.iter().find(|m| m.message_id == message_id).map(|m| (**m).clone())
}

fn id_of(s: &mut Session, k: &MessageKey) -> String {
    s.folder_state(&k.account, &k.folder).messages.iter().find(|m| m.key == *k).map(|m| m.message_id.clone()).unwrap()
}

#[test]
fn an_agents_keys_name_mail_in_any_folder_and_leave_the_window_as_it_is() {
    let (mut s, [k1, k2, k3]) = setup("agents-anywhere");
    let before = (s.view.clone(), shown(&mut s), s.focus.clone());
    let (m1, m2, m3) = (id_of(&mut s, &k1), id_of(&mut s, &k2), id_of(&mut s, &k3));
    let keys = |k: &MessageKey| json!([k.to_id()]);
    let seen = |s: &mut Session, id: &str, folder: &str| held(s, folder, id).unwrap().flags.seen;

    let read = seen(&mut s, &m1, SHORT);
    s.run_for_agent("mail.toggleRead", &json!({"keys": keys(&k1)})).unwrap();
    assert_eq!(seen(&mut s, &m1, SHORT), !read);
    s.run_for_agent("mail.markRead", &json!({"keys": keys(&k1)})).unwrap();
    assert!(seen(&mut s, &m1, SHORT));
    s.run_for_agent("mail.markUnread", &json!({"keys": keys(&k1)})).unwrap();
    assert!(!seen(&mut s, &m1, SHORT));
    assert_eq!(before, (s.view.clone(), shown(&mut s), s.focus.clone()));

    let flagged = held(&mut s, SHORT, &m1).unwrap().flags.flagged;
    s.run_for_agent("mail.flag", &json!({"keys": keys(&k1), "on": !flagged})).unwrap();
    assert_eq!(held(&mut s, SHORT, &m1).unwrap().flags.flagged, !flagged);
    s.run("category.create", &json!({"name": "Clients"})).unwrap();
    s.run_for_agent("mail.categorize", &json!({"keys": keys(&k1), "category": "Clients"})).unwrap();
    assert!(!held(&mut s, SHORT, &m1).unwrap().flags.keywords.is_empty());

    s.run_for_agent("mail.copy", &json!({"keys": keys(&k1), "folder": "Archive"})).unwrap();
    assert!(held(&mut s, "Archive", &m1).is_some() && held(&mut s, SHORT, &m1).is_some());
    s.run_for_agent("mail.junk", &json!({"keys": keys(&k2)})).unwrap();
    assert!(held(&mut s, "Junk", &m2).is_some() && held(&mut s, SHORT, &m2).is_none());
    s.run_for_agent("mail.archive", &json!({"keys": keys(&k3)})).unwrap();
    assert!(held(&mut s, "Archive", &m3).is_some() && held(&mut s, "Sent", &m3).is_none());
    assert_eq!(before, (s.view.clone(), shown(&mut s), s.focus.clone()));
}

/// Undo puts mail moved from another folder back where it was.
#[test]
fn an_agents_move_of_mail_elsewhere_is_undone() {
    let (mut s, [k1, ..]) = setup("agents-anywhere-undo");
    let before = (s.view.clone(), shown(&mut s), s.focus.clone());
    let m1 = id_of(&mut s, &k1);
    let r = s.run_for_agent("mail.move", &json!({"keys": [k1.to_id()], "folder": "Archive"})).unwrap();
    assert_eq!(r["moved"], 1, "{r}");
    assert!(held(&mut s, "Archive", &m1).is_some() && held(&mut s, SHORT, &m1).is_none());
    assert_eq!(before, (s.view.clone(), shown(&mut s), s.focus.clone()));
    s.run("edit.undo", &json!({})).unwrap();
    assert!(held(&mut s, SHORT, &m1).is_some() && held(&mut s, "Archive", &m1).is_none());
}

/// With Deleted Items shown, mail of another folder is moved there, not deleted for good, and the
/// question doesn't say it is.
#[test]
fn an_agents_delete_of_mail_elsewhere_goes_to_deleted_items_with_trash_shown() {
    let (mut s, [k1, ..]) = setup("agents-anywhere-trash");
    let m1 = id_of(&mut s, &k1);
    s.run("folder.open", &json!({"account": "sample", "folder": "Trash"})).unwrap();
    assert!(!s.deletes_for_good(&json!({"keys": [k1.to_id()]})));
    s.run_for_agent("mail.delete", &json!({"keys": [k1.to_id()]})).unwrap();
    assert!(held(&mut s, "Trash", &m1).is_some(), "kept in Deleted Items, not expunged");
    assert!(held(&mut s, SHORT, &m1).is_none());
    assert_eq!(s.view, View::Folder { account: "sample".into(), folder: "Trash".into() });
}

/// With the Outbox shown, mail of another folder is deleted all the same, not taken for the Outbox's.
#[test]
fn an_agents_delete_of_mail_elsewhere_with_the_outbox_shown_deletes_it() {
    let (mut s, [k1, ..]) = setup("agents-anywhere-outbox");
    let m1 = id_of(&mut s, &k1);
    s.run("folder.outbox", &json!({})).unwrap();
    s.run_for_agent("mail.delete", &json!({"keys": [k1.to_id()]})).unwrap();
    assert!(held(&mut s, "Trash", &m1).is_some() && held(&mut s, SHORT, &m1).is_none());
    assert_eq!(s.view, View::Outbox);
}

/// Mail elsewhere is read from its folder when none of it is in memory, and the question names
/// only what's still kept.
#[test]
fn mail_elsewhere_is_read_from_its_folder_when_not_in_memory() {
    let (mut s, [k1, _, k3]) = setup("agents-anywhere-cold");
    let (m1, m3) = (id_of(&mut s, &k1), id_of(&mut s, &k3));
    s.set_cache_limit(0);
    assert!(s.known_summary(&k1).is_none());
    let r = s.run_for_agent("mail.flag", &json!({"keys": [k1.to_id(), k3.to_id()], "on": true})).unwrap();
    assert_eq!(r["count"], 2, "{r}");
    s.set_cache_limit(100);
    assert!(held(&mut s, SHORT, &m1).unwrap().flags.flagged && held(&mut s, "Sent", &m3).unwrap().flags.flagged);

    s.set_cache_limit(0);
    let err = s.agent_keys_ready("mail.flag", &json!({"keys": [k1.to_id(), k3.to_id()]})).unwrap_err();
    assert!(err.contains("too much mail"), "{err}");
    s.agent_keys_ready("mail.flag", &json!({"keys": [k1.to_id()]})).unwrap();
    assert!(s.known_summary(&k1).is_some());
}

/// A key that names no message an agent reads refuses the whole command: nothing is done.
#[test]
fn keys_that_name_no_message_an_agent_reads_are_refused_and_nothing_is_done() {
    let (mut s, [k1, ..]) = setup("agents-anywhere-refused");
    let m1 = id_of(&mut s, &k1);
    let flags = held(&mut s, SHORT, &m1).unwrap().flags;
    let gone = MessageKey { uid: 9999, ..k1.clone() };
    let nowhere = MessageKey { folder: "Nowhere".into(), ..k1.clone() };
    let outbox = MessageKey { folder: crate::session::OUTBOX.into(), ..k1.clone() };
    for bad in [gone, nowhere, outbox] {
        let e = s.run_for_agent("mail.delete", &json!({"keys": [k1.to_id(), bad.to_id()]})).unwrap_err().to_string();
        assert!(e.contains("`keys`"), "{e}");
        assert!(held(&mut s, SHORT, &m1).is_some() && held(&mut s, "Trash", &m1).is_none());
    }
    // An account kept from agents is no message either.
    s.run("options.agentsAccount", &json!({"account": "sample", "on": false})).unwrap();
    assert!(s.run_for_agent("mail.flag", &json!({"keys": [k1.to_id()]})).is_err());
    assert_eq!(held(&mut s, SHORT, &m1).unwrap().flags, flags);
}

/// The Outbox's alone, with another folder shown: told to show it, not to name them apart, which
/// they were.
#[test]
fn the_outboxs_messages_named_alone_are_told_what_to_do() {
    let (mut s, [k1, ..]) = setup("agents-anywhere-outbox-alone");
    let outbox = MessageKey { folder: crate::session::OUTBOX.into(), ..k1 };
    let e = s.agent_keys_ready("mail.delete", &json!({"keys": [outbox.to_id()]})).unwrap_err();
    assert!(e.contains("folder.outbox"), "{e}");
}

/// A message opened from an `is:unread` search leaves the results as it's read, and stays open while
/// an agent moves another; moved itself, it's closed.
#[test]
fn an_agents_move_elsewhere_leaves_the_message_open_that_left_the_list() {
    let (mut s, [k1, ..]) = setup("agents-anywhere-reading");
    s.run("search.run", &json!({"query": "is:unread"})).unwrap();
    let open = s.list.iter().find(|m| m.key != k1).unwrap().key.clone();
    s.open_message(&open);
    assert!(!s.listed(&open) && s.reading.as_ref().is_some_and(|r| r.key == open));
    s.run_for_agent("mail.archive", &json!({"keys": [k1.to_id()]})).unwrap();
    assert!(s.reading.as_ref().is_some_and(|r| r.key == open));
    s.run_for_agent("mail.archive", &json!({"keys": [open.to_id()]})).unwrap();
    assert!(s.reading.is_none());
}

/// The commands that take more than the messages named take mail of the list alone.
#[test]
fn commands_that_take_more_than_the_messages_named_take_mail_of_the_list_alone() {
    let (mut s, [k1, ..]) = setup("agents-anywhere-list-only");
    let m1 = id_of(&mut s, &k1);
    let flags = held(&mut s, SHORT, &m1).unwrap().flags;
    s.run("quickStep.create", &json!({"name": "Tidy", "actions": [{"do": "markRead"}]})).unwrap();
    for (id, params) in [
        ("mail.ignore", json!({})),
        ("mail.cleanUp", json!({})),
        ("mail.pin", json!({})),
        ("mail.snooze", json!({"preset": "tomorrow"})),
        ("junk.blockSender", json!({})),
        ("mail.moveToOther", json!({})),
        ("quickStep.run", json!({"name": "Tidy"})),
    ] {
        let mut params = params;
        params["keys"] = json!([k1.to_id()]);
        let e = s.run_for_agent(id, &params).unwrap_err().to_string();
        assert!(e.contains("in the list shown"), "{id}: {e}");
        assert_eq!(held(&mut s, SHORT, &m1).unwrap().flags, flags, "{id}");
    }
    assert!(held(&mut s, SHORT, &m1).is_some());
}

/// Deleted Items' messages go for good and others don't: named together, the question said all did,
/// while the run left those in Deleted Items there.
#[test]
fn a_delete_of_mail_in_deleted_items_and_elsewhere_is_refused() {
    let (mut s, [k1, k2, _]) = setup("agents-anywhere-mixed");
    let (m1, m2) = (id_of(&mut s, &k1), id_of(&mut s, &k2));
    s.apply_op("sample", crate::model::job::Op::Move { keys: vec![k2], to: "Trash".into() });
    s.run("folder.open", &json!({"account": "sample", "folder": "Trash"})).unwrap();
    let t2 = held(&mut s, "Trash", &m2).unwrap().key;
    let both = json!({"keys": [t2.to_id(), k1.to_id()]});
    assert!(s.agent_keys_ready("mail.delete", &both).unwrap_err().contains("Deleted Items"));
    assert!(s.run_for_agent("mail.delete", &both).is_err());
    assert!(held(&mut s, "Trash", &m2).is_some() && held(&mut s, SHORT, &m1).is_some());
    // For good, both go, as the question says.
    let both = json!({"keys": [t2.to_id(), k1.to_id()], "permanent": true});
    assert!(s.deletes_for_good(&both));
    s.run_for_agent("mail.delete", &both).unwrap();
    assert!(held(&mut s, "Trash", &m2).is_none() && held(&mut s, SHORT, &m1).is_none() && held(&mut s, "Trash", &m1).is_none());
}

/// What a command named elsewhere is let go of however it ends: kept after a panic outside the
/// command itself, the user's own next command went by it.
#[test]
fn what_was_named_elsewhere_is_let_go_of_after_a_panic() {
    fn panics(_: &Session) -> Option<&'static str> {
        panic!("a command's check")
    }
    let (mut s, [k1, ..]) = setup("agents-anywhere-panic");
    s.use_registry(crate::Registry::new(vec![crate::CommandSpec::new("mail.flag", "Flag", "Home", |_, _| Ok(json!({}))).on_selection(panics)]));
    assert!(s.run_for_agent("mail.flag", &json!({"keys": [k1.to_id()]})).is_err());
    assert!(!s.acts_elsewhere());
}

/// Copied with no account named, mail of two accounts all went to the first one's folder, its
/// server too, and the question didn't say so.
#[test]
fn a_copy_of_two_accounts_mail_says_whose_folder_it_goes_to() {
    let (mut s, [k1, ..]) = setup("agents-anywhere-copy");
    let m1 = id_of(&mut s, &k1);
    let other = s.run("account.add", &json!({"email": "zoe@studio.example", "local": true})).unwrap()["account"].as_str().unwrap().to_string();
    let inbox = mailcraft_model::Folder {
        account: other.clone(),
        path: "INBOX".into(),
        role: mailcraft_model::FolderRole::Inbox,
        selectable: true,
        ..Default::default()
    };
    s.apply(crate::model::job::Event::Folders { account: other.clone(), folders: vec![inbox] });
    let key = next_key(&s, &other, "INBOX");
    let k2 = file_whole(&mut s, key, b"From: Kai <kai@archive.example>\r\nSubject: Theirs\r\nMessage-ID: <theirs@x>\r\n\r\nHi\r\n");
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let mut both = json!({"keys": [k1.to_id(), k2.to_id()], "folder": "Archive"});
    assert!(s.agent_keys_ready("mail.copy", &both).unwrap_err().contains("`account`"));
    assert!(s.run_for_agent("mail.copy", &both).is_err() && held(&mut s, "Archive", &m1).is_none());
    // One the run would take for none given is none here too.
    both["account"] = json!(42);
    assert!(s.agent_keys_ready("mail.copy", &both).unwrap_err().contains("`account`"));
    assert!(s.run_for_agent("mail.copy", &both).is_err() && held(&mut s, "Archive", &m1).is_none());
    both["account"] = json!("sample");
    s.run_for_agent("mail.copy", &both).unwrap();
    assert!(held(&mut s, "Archive", &m1).is_some() && held(&mut s, "Archive", "theirs@x").is_some());
}

/// Read / Unread goes by the first message named, whether the list shows their folder or not: the
/// user opening it before allowing turned it the other way.
#[test]
fn read_or_unread_goes_by_the_first_named_wherever_the_window_is() {
    for shown in ["INBOX", SHORT] {
        let (mut s, [k1, k2, _]) = setup(&format!("agents-anywhere-way-{}", shown.len()));
        let (m1, m2) = (id_of(&mut s, &k1), id_of(&mut s, &k2));
        s.run("folder.open", &json!({"account": "sample", "folder": SHORT})).unwrap();
        let (top, low) = if s.list[0].key == k1 { (k1, k2) } else { (k2, k1) };
        s.run_for_agent("mail.markRead", &json!({"keys": [top.to_id()]})).unwrap();
        s.run_for_agent("mail.markUnread", &json!({"keys": [low.to_id()]})).unwrap();
        s.run("folder.open", &json!({"account": "sample", "folder": shown})).unwrap();
        s.run_for_agent("mail.toggleRead", &json!({"keys": [low.to_id(), top.to_id()]})).unwrap();
        assert!(held(&mut s, SHORT, &m1).unwrap().flags.seen && held(&mut s, SHORT, &m2).unwrap().flags.seen, "{shown}");
    }
}

/// Mail elsewhere isn't looked for over the whole list shown, message by message: with a folder of
/// tens of thousands shown, a couple of thousand of them held the window up for seconds.
#[test]
fn mail_elsewhere_isnt_looked_for_over_the_whole_list() {
    let (mut s, [k1, k2, k3]) = setup("agents-anywhere-scans");
    let keys = json!([k1.to_id(), k2.to_id(), k3.to_id()]);
    let before = s.nav.scans();
    s.agent_keys_ready("mail.move", &json!({"keys": keys, "folder": "Archive"})).unwrap();
    assert_eq!(s.as_agent().known_summary(&k1).map(|m| m.key.clone()), Some(k1));
    assert_eq!(s.nav.scans(), before, "checked before it's asked about");
    for (id, params) in [
        ("mail.flag", json!({"keys": keys, "on": true})),
        ("mail.toggleRead", json!({"keys": keys})),
        ("mail.categorize", json!({"keys": keys, "keyword": "work"})),
        ("mail.copy", json!({"keys": keys, "folder": "Archive"})),
        ("mail.move", json!({"keys": keys, "folder": "Archive"})),
    ] {
        let before = s.nav.scans();
        s.run_for_agent(id, &params).unwrap();
        assert_eq!(s.nav.scans(), before, "{id}");
    }
    // In the folder shown, kept out of the list by its filter.
    s.run("list.filter", &json!({"value": "unread"})).unwrap();
    let read: Vec<String> = s.folder_state("sample", "INBOX").messages.iter().filter(|m| m.flags.seen).map(|m| m.key.to_id()).collect();
    assert!(!read.is_empty() && !s.list.is_empty());
    let before = s.nav.scans();
    s.run_for_agent("mail.flag", &json!({"keys": read, "on": true})).unwrap();
    assert_eq!(s.nav.scans(), before, "filtered");
}

/// Checking an agent's keys leaves the user's commands theirs, and an account kept from agents is
/// refused though no agent's command is running.
#[test]
fn checking_keys_leaves_the_users_commands_theirs() {
    let (mut s, [k1, ..]) = setup("agents-anywhere-theirs");
    let gone = MessageKey { uid: 999_999, ..k1.clone() };
    s.agent_keys_ready("mail.flag", &json!({"keys": [k1.to_id()]})).unwrap();
    assert!(s.agent_keys_ready("mail.flag", &json!({"keys": [gone.to_id()]})).is_err());
    assert!(!s.for_agent.get());
    s.run("options.agentsAccount", &json!({"account": "sample", "on": false})).unwrap();
    assert!(!s.for_agent.get());
    assert!(s.agent_keys_ready("mail.flag", &json!({"keys": [k1.to_id()]})).is_err(), "kept from agents, whoever checks");
}
