//! Issue #189: a heading of the message list folded away hides its mail, counted on it, as
//! Outlook's groups collapse; kept for each folder, and between runs.

use super::*;
use crate::Row;

/// The headings of the list, in order, as the list names them.
fn headings(s: &Session) -> Vec<String> {
    s.rows()
        .iter()
        .filter_map(|r| match r {
            Row::Header(h) => Some(h.to_string()),
            Row::Group(g) => Some(g.clone()),
            _ => None,
        })
        .collect()
}

/// The messages under the `n`th heading, as rows are shown with nothing folded.
fn under(s: &Session, n: usize) -> Vec<MessageKey> {
    let mut at = None;
    let mut out = Vec::new();
    for r in s.rows() {
        match r {
            Row::Header(_) | Row::Group(_) => at = Some(at.map_or(0, |k| k + 1)),
            Row::Message { index, .. } if at == Some(n) => out.extend(s.list.get(*index).map(|m| m.key.clone())),
            _ => {}
        }
    }
    out
}

#[test]
fn a_folded_heading_hides_its_mail_and_counts_it() {
    let mut s = sample_session("fold-heading");
    let names = headings(&s);
    assert!(names.len() >= 3, "the sample's Inbox has days apart: {names:?}");
    let second = under(&s, 1);
    let (rows_before, total) = (s.row_count(), s.list.len());
    let r = s.run("list.foldGroup", &json!({"heading": names[1]})).unwrap();
    assert_eq!(r["folded"], true);
    // Its heading stays, its mail counted under it and gone from the rows.
    let at = s.rows().iter().position(|r| matches!(r, Row::Header(h) if *h == names[1])).unwrap();
    assert!(s.heading_folded(at));
    let unread = second.iter().filter(|k| s.summary(k).is_some_and(|m| !m.flags.seen)).count();
    assert_eq!(s.rows().get(at + 1), Some(&Row::Folded { count: second.len(), unread }));
    assert_eq!(s.row_count(), rows_before - second.len());
    assert!(s.row_keys().iter().all(|k| !second.contains(k)), "not reached by the arrows");
    assert_eq!(s.list.len(), total, "still in the list");
    let (rows, _, _) = s.build_rows();
    assert_eq!(s.rows(), &rows[..], "as built afresh");
    // Select All still takes it all, as Outlook's does.
    s.run("list.selectAll", &json!({})).unwrap();
    assert_eq!(s.selection.len(), total);
    // Clicked again: shown.
    assert_eq!(s.run("list.foldGroup", &json!({"heading": names[1]})).unwrap()["folded"], false);
    assert_eq!(s.row_count(), rows_before);
    assert!(s.prefs.folded_groups.is_empty(), "nothing kept for nothing folded");
    assert!(s.run("list.foldGroup", &json!({"heading": "No such day"})).is_err());
}

#[test]
fn the_arrows_stop_on_a_folded_heading() {
    let mut s = sample_session("fold-arrows");
    let names = headings(&s);
    let (first, second, third) = (under(&s, 0), under(&s, 1), under(&s, 2));
    // Reading the second day's first message, its day folded: Down goes to the next day's,
    // Up to the day before's last.
    s.open_message(&second[0]);
    s.run("list.foldGroup", &json!({"heading": names[1], "folded": true})).unwrap();
    assert_eq!(s.reading.as_ref().map(|r| r.key.clone()), Some(second[0].clone()), "still read");
    s.run("list.next", &json!({})).unwrap();
    assert_eq!(s.focus.as_ref(), third.first());
    s.open_message(&second[0]);
    s.run("list.prev", &json!({})).unwrap();
    assert_eq!(s.focus.as_ref(), first.last());
    // From the day before's last, Down stops on the folded day's heading: nothing selected or
    // read there, so nothing acts on a message out of sight. Then the day after.
    let at = s.rows().iter().position(|r| matches!(r, Row::Header(h) if *h == names[1])).unwrap();
    assert_eq!(s.run("list.next", &json!({})).unwrap()["heading"], names[1]);
    assert_eq!((s.on_heading(), s.focus.clone(), s.selection.len(), s.reading.is_some()), (Some(at), None, 0, false));
    assert!(s.run("mail.delete", &json!({})).is_err(), "nothing to delete");
    s.run("list.next", &json!({})).unwrap();
    assert_eq!((s.focus.as_ref(), s.on_heading()), (third.first(), None));
    // Shift goes over it: messages are selected, never a heading.
    s.run("list.prev", &json!({})).unwrap();
    assert_eq!(s.on_heading(), Some(at));
    s.run("list.extendNext", &json!({})).unwrap();
    assert_eq!((s.selection.as_slice(), s.on_heading()), (&third[..1], None));
    // Two at once (a key held down): over the heading to the day before's last.
    s.run("list.prev", &json!({"by": 2})).unwrap();
    assert_eq!(s.focus.as_ref(), first.last());
}

/// Left folds the heading the focus is under, which then has the focus, and Right shows it again,
/// as Outlook's; Down goes on into it. With every heading folded, each is reached and shown.
#[test]
fn left_and_right_fold_and_show_the_focused_heading() {
    let mut s = sample_session("fold-keys");
    let names = headings(&s);
    let second = under(&s, 1);
    s.open_message(&second[0]);
    let at = s.heading_over(&second[0]).unwrap();
    assert_eq!(s.run("list.foldFocused", &json!({})).unwrap(), json!({"heading": names[1], "folded": true}));
    assert!(s.heading_folded(at));
    assert_eq!((s.on_heading(), s.selection.len()), (Some(at), 0));
    s.run("list.foldFocused", &json!({})).unwrap();
    assert!(s.heading_folded(at), "folded already");
    s.run("list.showFocused", &json!({})).unwrap();
    assert!(!s.heading_folded(at));
    assert_eq!(s.on_heading(), Some(at), "still on it: no message read for being shown");
    s.run("list.next", &json!({})).unwrap();
    assert_eq!(s.focus.as_ref(), second.first());
    // Folded by a click while one of its messages is read: Right shows it, still read.
    s.run("list.foldGroup", &json!({"heading": names[1], "folded": true})).unwrap();
    s.run("list.showFocused", &json!({})).unwrap();
    assert!(!s.heading_folded(at));
    assert_eq!(s.reading.as_ref().map(|r| &r.key), second.first());
    // Every heading folded: Home, then down through them, and End.
    s.run("list.collapseAll", &json!({})).unwrap();
    s.run("list.first", &json!({})).unwrap();
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            assert_eq!(s.run("list.next", &json!({})).unwrap()["heading"], *name);
        }
        assert_eq!(s.on_heading(), Some(i * 2), "{name}");
    }
    s.run("list.next", &json!({})).unwrap();
    assert_eq!(s.on_heading(), Some((names.len() - 1) * 2), "nothing below it");
    s.run("list.first", &json!({})).unwrap();
    s.run("list.showFocused", &json!({})).unwrap();
    s.run("list.next", &json!({})).unwrap();
    assert_eq!(s.focus.as_ref(), s.row_keys().first());
    // A search's list, another folder, and one without headings: on none, and nothing folds.
    s.run("list.next", &json!({"by": 100})).unwrap();
    assert!(s.on_heading().is_some());
    s.run("search.run", &json!({"query": "a"})).unwrap();
    assert_eq!(s.on_heading(), None);
    assert_eq!(s.run("list.foldFocused", &json!({})).unwrap(), json!({"heading": null}));
    s.run("search.clear", &json!({})).unwrap();
    s.run("list.last", &json!({})).unwrap();
    assert!(s.on_heading().is_some());
    s.run("folder.open", &json!({"account": "sample", "folder": "Sent"})).unwrap();
    assert_eq!(s.on_heading(), None);
    s.run("view.groups", &json!({"on": false})).unwrap();
    s.run("list.first", &json!({})).unwrap();
    assert_eq!(s.run("list.foldFocused", &json!({})).unwrap(), json!({"heading": null}));
}

/// Outlook's Expand/collapse defaults: a folder's headings all folded, or all shown, each time it
/// opens, whatever was clicked there before; as left, what was kept is as it was.
#[test]
fn a_folder_opens_with_its_headings_as_set() {
    let mut s = sample_session("fold-defaults");
    let (names, total) = (headings(&s), s.row_count());
    s.run("list.foldGroup", &json!({"heading": names[0]})).unwrap();
    let (kept, left) = (s.prefs.folded_groups.clone(), s.row_count());
    let reopen = |s: &mut Session| {
        s.run("folder.open", &json!({"account": "sample", "folder": "Sent"})).unwrap();
        s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    };
    s.run("view.groupDefaults", &json!({"value": "collapsed"})).unwrap();
    assert_eq!(s.row_count(), 0, "the folder open now too");
    s.run("list.foldGroup", &json!({"heading": names[0]})).unwrap();
    let one = s.row_count();
    assert!(one > 0 && one < total, "the one clicked is shown");
    // While the folder is open it stays so: mail coming in, a search and back.
    s.refresh_list();
    assert_eq!(s.row_count(), one);
    s.run("search.run", &json!({"query": "a"})).unwrap();
    s.run("search.clear", &json!({})).unwrap();
    assert_eq!(s.row_count(), one);
    s.run("list.expandAll", &json!({})).unwrap();
    assert_eq!(s.row_count(), total);
    reopen(&mut s);
    assert_eq!(s.row_count(), 0, "opened again: all folded");
    s.run("view.groupDefaults", &json!({"value": "expanded"})).unwrap();
    assert_eq!(s.row_count(), total);
    s.run("list.collapseAll", &json!({})).unwrap();
    assert_eq!(s.row_count(), 0);
    reopen(&mut s);
    assert_eq!(s.row_count(), total, "opened again: all shown");
    s.run("view.groupDefaults", &json!({"value": "asLeft"})).unwrap();
    assert_eq!((s.row_count(), &s.prefs.folded_groups), (left, &kept), "as it was left");
    assert!(s.run("view.groupDefaults", &json!({"value": "sideways"})).is_err());
}

#[test]
fn folds_are_kept_for_each_folder_and_not_in_a_search() {
    let mut s = sample_session("fold-places");
    let names = headings(&s);
    s.run("list.foldGroup", &json!({"heading": names[0]})).unwrap();
    let folded_rows = s.row_count();
    // Another folder: nothing folded there; back, still folded.
    s.run("folder.open", &json!({"account": "sample", "folder": "Sent"})).unwrap();
    assert!(!s.rows().iter().any(|r| matches!(r, Row::Folded { .. })));
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    assert_eq!(s.row_count(), folded_rows);
    // Kept with the settings.
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["foldedGroups"]["sample\u{1}INBOX"], json!([format!("date\u{1}{}", names[0])]));
    // Another arrangement folds its own headings.
    s.run("view.arrange", &json!({"by": "from"})).unwrap();
    assert!(!s.rows().iter().any(|r| matches!(r, Row::Folded { .. })), "by sender: none folded");
    s.run("view.arrange", &json!({"by": "date"})).unwrap();
    assert_eq!(s.row_count(), folded_rows);
    // Without headings, nothing is hidden; with them again, it is.
    s.run("view.groups", &json!({"on": false})).unwrap();
    assert_eq!(s.row_count(), s.list.len());
    assert!(s.run("list.foldGroup", &json!({"heading": names[0]})).is_err());
    s.run("view.groups", &json!({"on": true})).unwrap();
    assert_eq!(s.row_count(), folded_rows);
    // A search's list folds nothing.
    s.run("search.run", &json!({"query": "a"})).unwrap();
    assert!(!s.rows().iter().any(|r| matches!(r, Row::Folded { .. })));
    assert!(s.run("list.foldGroup", &json!({"heading": names[0]})).is_err());
}

#[test]
fn every_heading_folds_and_shows_at_once() {
    let mut s = sample_session("fold-all");
    let total = s.row_count();
    let r = s.run("list.collapseAll", &json!({})).unwrap();
    assert_eq!(r["headings"].as_u64(), Some(headings(&s).len() as u64));
    assert_eq!(s.row_count(), 0, "every message folded away");
    let hidden: usize = s.rows().iter().map(|r| if let Row::Folded { count, .. } = r { *count } else { 0 }).sum();
    assert_eq!(hidden, total);
    s.run("list.expandAll", &json!({})).unwrap();
    assert_eq!(s.row_count(), total);
}

#[test]
fn a_folder_renamed_keeps_what_was_folded() {
    let mut s = sample_session("fold-rename");
    s.prefs.folded_groups.insert("sample\u{1}Projects/Short film".into(), ["date\u{1}Today".to_string()].into());
    s.prefs.folded_groups.insert("other\u{1}Projects".into(), ["date\u{1}Today".to_string()].into());
    s.run("folder.rename", &json!({"account": "sample", "folder": "Projects", "name": "Work"})).unwrap();
    let keys: Vec<&String> = s.prefs.folded_groups.keys().collect();
    assert_eq!(keys, ["other\u{1}Projects", "sample\u{1}Work/Short film"], "another account's stays");
    // Deleted for good, with what's in it: what was folded in it goes too.
    s.run("folder.delete", &json!({"account": "sample", "folder": "Work", "permanent": true})).unwrap();
    assert!(s.folder("sample", "Work").is_none());
    let keys: Vec<&String> = s.prefs.folded_groups.keys().collect();
    assert_eq!(keys, ["other\u{1}Projects"]);
}

/// Found in review: senders are sorted whatever their case, so one heading can come twice in a
/// list. Collapsed, Down went from the second back to the first, round and round.
#[test]
fn down_goes_past_a_heading_that_comes_twice() {
    let mut s = sample_session("fold-twice");
    s.run("view.arrange", &json!({"by": "from"})).unwrap();
    let mut list = s.list.clone();
    list.truncate(4);
    for (m, name) in list.iter_mut().zip(["Ann", "ann", "Ann", "Zoe"]) {
        let mut x = (**m).clone();
        x.from = mailcraft_model::EmailAddress::new(name, "ann@example.net");
        // Read already: opening one changes nothing, which would read it from the folder again.
        x.flags = mailcraft_model::Flags { seen: true, ..Default::default() };
        *m = x.into();
    }
    s.take_list(list);
    assert_eq!(headings(&s), ["Ann", "ann", "Ann", "Zoe"]);
    let third = s.row_keys()[2].clone();
    // Left on a message under the second of the two: that one has the focus.
    s.open_message(&third);
    s.run("list.foldFocused", &json!({})).unwrap();
    assert_eq!(s.rows().iter().take(s.on_heading().unwrap()).filter(|r| **r == Row::Group("Ann".into())).count(), 1);
    s.run("list.collapseAll", &json!({})).unwrap();
    s.run("list.first", &json!({})).unwrap();
    for at in [2, 4, 6] {
        s.run("list.next", &json!({})).unwrap();
        assert_eq!(s.on_heading(), Some(at));
    }
}

/// Found in review: the headings' default changed while a search was on left the folder's list as
/// it was before, to change at the next click.
#[test]
fn the_default_changed_during_a_search_is_there_after_it() {
    let mut s = sample_session("fold-search-default");
    assert!(s.row_count() > 0);
    s.run("search.run", &json!({"query": "a"})).unwrap();
    s.run("view.groupDefaults", &json!({"value": "collapsed"})).unwrap();
    s.run("search.clear", &json!({})).unwrap();
    assert_eq!(s.row_count(), 0);
}

/// Found in review: arranged by sender with conversations on, a message whose conversation has a
/// pinned one was taken to be under Pinned: Left folded that away.
#[test]
fn left_folds_the_senders_heading_not_a_pinned_conversations() {
    let mut s = sample_session("fold-pinned-thread");
    s.run("view.conversations", &json!({"on": true})).unwrap();
    let thread = s.threads.iter().find(|t| t.messages.len() > 1).cloned().expect("the sample has a conversation");
    let keys: Vec<MessageKey> = thread.messages.iter().filter_map(|&i| s.list.get(i)).map(|m| m.key.clone()).collect();
    s.run("view.arrange", &json!({"by": "from"})).unwrap();
    s.run("mail.pin", &json!({"keys": [keys[0].to_id()], "on": true})).unwrap();
    assert!(s.rows().contains(&Row::Header(crate::PINNED_HEADING)), "pinned");
    let other = keys.iter().find(|k| s.summary(k).is_some_and(|m| !m.flags.pinned())).cloned().expect("one not pinned");
    let name = s.summary(&other).map(|m| m.from.display().to_string()).unwrap();
    s.open_message(&other);
    assert_eq!(s.run("list.foldFocused", &json!({})).unwrap()["heading"], name);
}
