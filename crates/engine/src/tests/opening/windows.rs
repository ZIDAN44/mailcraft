//! Engine tests: a message window going on to the next message in the list, or back (issue #391).

use super::*;

/// The window's message becomes the next in the list's order, or the one before, read as one
/// opened in its window is; past either end nothing changes; the reading pane is left alone.
#[test]
fn a_message_window_goes_to_the_next_and_previous_message() {
    let mut s = sample_session("window-step");
    let rows = s.row_keys();
    assert!(rows.len() >= 3, "the sample has a few messages");
    s.run("message.popOut", &json!({"key": rows[1].to_id()})).unwrap();
    let on = s.run("message.windowNext", &json!({"key": rows[1].to_id()})).unwrap();
    assert_eq!(on["key"], rows[2].to_id());
    assert_eq!(s.windows.iter().map(|w| w.key.clone()).collect::<Vec<_>>(), [rows[2].clone()], "the same window, its message the next");
    assert!(s.windows[0].parsed.is_some(), "shown at once from the cache");
    assert!(s.summary(&rows[2]).unwrap().flags.seen, "and read, as a message opened in its window is");
    s.run("message.windowPrevious", &json!({"key": rows[2].to_id()})).unwrap();
    s.run("message.windowPrevious", &json!({"key": rows[1].to_id()})).unwrap();
    assert_eq!(s.windows[0].key, rows[0]);
    let past = s.run("message.windowPrevious", &json!({"key": rows[0].to_id()}));
    assert!(matches!(past, Err(CmdError::Disabled(_))), "nothing before the first: {past:?}");
    assert_eq!(s.windows[0].key, rows[0], "and the window stays on it");
    let last = rows.last().unwrap().clone();
    s.run("message.closeWindow", &json!({"key": rows[0].to_id()})).unwrap();
    s.run("message.popOut", &json!({"key": last.to_id()})).unwrap();
    assert!(matches!(s.run("message.windowNext", &json!({"key": last.to_id()})), Err(CmdError::Disabled(_))), "nothing after the last");
    assert!(s.reading.is_none(), "the reading pane is left alone");
}

/// Going on to a message open in another window already: shown here, that window closed, so it
/// isn't open twice.
#[test]
fn a_message_window_going_on_to_one_open_elsewhere_takes_it() {
    let mut s = sample_session("window-step-open");
    let rows = s.row_keys();
    s.run("message.popOut", &json!({"key": rows[0].to_id()})).unwrap();
    s.run("message.popOut", &json!({"key": rows[1].to_id()})).unwrap();
    s.run("message.windowNext", &json!({"key": rows[0].to_id()})).unwrap();
    assert_eq!(s.windows.iter().map(|w| w.key.clone()).collect::<Vec<_>>(), [rows[1].clone()]);
    // A window that isn't open, and none named.
    assert!(matches!(s.run("message.windowNext", &json!({"key": rows[0].to_id()})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("message.windowNext", &json!({})), Err(CmdError::Params(_))));
}

/// Issue #461: answered from its window, the message's answer is written in a window of its
/// own, whatever the reading pane does; the main window isn't opened on the message, and what
/// was being written there stays.
#[test]
fn a_reply_from_a_message_window_is_written_in_a_window_of_its_own() {
    let mut s = sample_session("window-reply");
    s.prefs.reply_window = false;
    let rows = s.row_keys();
    s.run("list.open", &json!({"key": rows[1].to_id()})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let main = s.compose.as_ref().map(|c| c.id).unwrap();
    s.run("message.popOut", &json!({"key": rows[0].to_id()})).unwrap();
    s.run("message.replyAll", &json!({"key": rows[0].to_id()})).unwrap();
    assert_eq!(s.reading.as_ref().map(|r| r.key.clone()), Some(rows[1].clone()), "the main window left on its message");
    assert!(s.compose.as_ref().is_some_and(|c| c.id == main && !c.window), "the reply written there stays there");
    let new = s.composes.iter().find(|c| c.id != main).unwrap();
    assert!(new.window, "written in a window of its own");
    assert_eq!((new.mode, new.source.clone()), (Some(mailcraft_mime::ReplyMode::ReplyAll), Some(rows[0].clone())));
    // Nothing in the main window: there too.
    s.run("compose.discard", &json!({})).unwrap();
    s.run("message.forward", &json!({"key": rows[0].to_id()})).unwrap();
    assert!(s.compose.iter().chain(&s.composes).any(|c| c.window && c.mode == Some(mailcraft_mime::ReplyMode::Forward)));
    let closed = s.run("message.reply", &json!({"key": rows[2].to_id()}));
    assert!(matches!(closed, Err(CmdError::Disabled(_))), "only a message open in a window: {closed:?}");
}

/// What changes in an open message while another's window, or its own, is acted on is changed in
/// the main window's copy too, put aside meanwhile: what it says, and what's said of its sender
/// (GHSA-j6hp-9m89-5m2c, found in the thirtieth review).
#[test]
fn the_main_windows_copy_changes_with_the_message() {
    let raw = |text: &str| format!("From: Zoe Park <zoe.park@proton.me>\r\nTo: riley@studio.example\r\nSubject: Proof\r\n\r\n{text}\r\n");
    for at in [0, 1] {
        let mut s = sample_session(&format!("copies-aside-{at}"));
        let keys = s.row_keys();
        let (own, changed) = (&keys[0], &keys[at]);
        let store = s.store.clone().unwrap();
        store.write_body(changed, raw("As it was").as_bytes()).unwrap();
        s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
        s.run("list.open", &json!({"key": changed.to_id()})).unwrap();
        s.run("message.popOut", &json!({"key": own.to_id()})).unwrap();
        assert!(s.reading.as_ref().unwrap().warning.is_some());

        s.stand_in(own);
        store.write_body(changed, raw("As it is now").as_bytes()).unwrap();
        s.show_again(changed);
        s.run("contact.create", &json!({"name": "Zoe Park", "emails": ["zoe.park@proton.me"]})).unwrap();
        s.refresh_list();
        s.stand_back();
        let main = s.reading.as_ref().unwrap();
        assert_eq!(&main.key, changed);
        assert!(main.parsed.as_ref().unwrap().text.contains("As it is now"));
        assert_eq!(main.warning, None, "a contact now");
    }
}

/// The folder of a message in a window of its own isn't let go of to make room: the window says
/// what it's marked by it. One let go of hasn't lost its messages.
#[test]
fn a_windows_folder_stays_in_memory() {
    let mut s = sample_session("windows-folder");
    let moved = s.row_keys()[0].to_id();
    s.run("mail.move", &json!({"folder": "Projects", "keys": [moved]})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Projects"})).unwrap();
    let own = s.row_keys()[0].clone();
    s.run("message.popOut", &json!({"key": own.to_id()})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    s.set_cache_limit(1);
    assert!(s.known_summary(&own).is_some());
    s.close_window(&own);
    s.set_cache_limit(1);
    assert!(s.known_summary(&own).is_none() && !s.gone_from_folder(&own), "not in memory isn't gone");
    // Its read mark written, its folder can be read again.
    assert!(s.store.as_ref().unwrap().flush_marks());
    s.tick();
    s.run("folder.open", &json!({"account": "sample", "folder": "Projects"})).unwrap();
    s.run("mail.archive", &json!({"keys": [own.to_id()]})).unwrap();
    assert!(s.gone_from_folder(&own));
}

/// Unread messages of another folder than the one shown, as "Everything with them…" lists them.
fn unread_elsewhere(name: &str) -> (Session, Vec<mailcraft_model::MessageKey>) {
    let mut s = sample_session(name);
    s.run("folder.open", &json!({"account": "sample", "folder": "Archive"})).unwrap();
    let unread = s.folder_state("sample", "INBOX").messages.iter().filter(|m| !m.flags.seen).map(|m| m.key.clone()).collect::<Vec<_>>();
    assert!(!unread.is_empty() && unread.iter().all(|k| s.summary(k).is_none()), "not in the list shown");
    (s, unread)
}

/// A message from a folder not shown, opened in a window of its own, is marked read as one from
/// the list is; the main window stays where it was (#547).
#[test]
fn a_message_from_another_folder_is_read_in_its_window() {
    let (mut s, unread) = unread_elsewhere("window-elsewhere-read");
    let (shown, k) = (s.row_keys(), &unread[0]);
    s.run("message.popOut", &json!({"key": k.to_id()})).unwrap();
    assert!(s.known_summary(k).unwrap().flags.seen);
    assert_eq!((s.view_title().as_str(), s.row_keys(), s.selection.len()), ("Archive", shown, 0));
}

/// Its folder's list isn't in memory (let go of to make room, or read again as mail came): the
/// message opens all the same. One gone from its folder since is refused, and so is an AI
/// agent's command: the user would be asked about a message the question can't name (#547).
#[test]
fn a_message_opens_whose_folder_is_not_in_memory() {
    for changed in [true, false] {
        let mut s = sample_session(&format!("window-elsewhere-let-go-{changed}"));
        let k = s.folder_state("sample", "Archive").messages[0].key.clone();
        if changed {
            s.apply(Event::FolderChanged { account: "sample".into(), folder: "Archive".into() });
        } else {
            s.set_cache_limit(1);
        }
        assert!(s.known_summary(&k).is_none(), "not in memory");
        assert!(s.run_for_agent("message.popOut", &json!({"key": k.to_id()})).is_err());
        let gone = mailcraft_model::MessageKey { uid: u32::MAX, ..k.clone() };
        assert!(s.run("message.popOut", &json!({"key": gone.to_id()})).is_err());
        assert!(s.windows.is_empty());
        // Read for that one; let go of again.
        if changed {
            s.apply(Event::FolderChanged { account: "sample".into(), folder: "Archive".into() });
        } else {
            s.set_cache_limit(1);
        }
        s.run("message.popOut", &json!({"key": k.to_id()})).unwrap();
        assert!(s.windows.len() == 1 && s.windows[0].parsed.is_some(), "{changed}");
    }
}

/// A message without a `Date`, in a folder not shown: its window gives the time the server took
/// it in, as the list does, not 1 January 1970 (#547).
#[test]
fn a_message_from_another_folder_without_a_date_has_the_lists() {
    let (mut s, unread) = unread_elsewhere("window-elsewhere-date");
    let k = &unread[0];
    let when = s.known_summary(k).unwrap().date;
    s.store.clone().unwrap().write_body(k, b"From: zoe@studio.example\r\nSubject: Undated\r\n\r\nhi\r\n").unwrap();
    s.run("message.popOut", &json!({"key": k.to_id()})).unwrap();
    assert!(when > 0);
    assert_eq!(s.windows[0].parsed.as_ref().unwrap().date, when);
}

/// The task list's copy of flagged mail, read again a while after a folder changes, isn't what a
/// message opens by: one marked unread since is read when opened (#547).
#[test]
fn a_flagged_message_marked_unread_is_read_in_its_window() {
    let (mut s, unread) = unread_elsewhere("window-elsewhere-flagged");
    let k = &unread[0];
    for flag in [Flag::Flagged, Flag::Seen] {
        s.apply_op("sample", Op::SetFlag { keys: vec![k.clone()], flag, on: true });
    }
    assert!(s.store.as_ref().unwrap().flush_marks());
    while s.todo_step() {}
    s.apply_op("sample", Op::SetFlag { keys: vec![k.clone()], flag: Flag::Seen, on: false });
    assert!(s.todo_message(k).unwrap().flags.seen, "not read again yet");
    s.run("message.popOut", &json!({"key": k.to_id()})).unwrap();
    assert!(s.folder_state("sample", "INBOX").messages.iter().find(|m| m.key == *k).unwrap().flags.seen);
}

/// Nor is one gone from its folder since opened, the task list having it still (#547).
#[test]
fn a_flagged_message_gone_from_its_folder_is_not_opened() {
    let mut s = sample_session("window-elsewhere-flagged-gone");
    let k = s.folder_state("sample", "Archive").messages[0].key.clone();
    s.apply_op("sample", Op::SetFlag { keys: vec![k.clone()], flag: Flag::Flagged, on: true });
    let store = s.store.clone().unwrap();
    assert!(store.flush_marks());
    while s.todo_step() {}
    let mut st = store.load_folder("sample", "Archive").unwrap();
    st.messages.retain(|m| m.key != k);
    store.save_folder("sample", "Archive", &st).unwrap();
    s.apply(Event::FolderChanged { account: "sample".into(), folder: "Archive".into() });
    assert!(s.known_summary(&k).is_some(), "the task list's, not read again yet");
    assert!(s.run("message.popOut", &json!({"key": k.to_id()})).is_err());
    assert!(s.windows.is_empty());
}
