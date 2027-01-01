//! The Outbox's files, when they can't be changed.

use super::*;

/// A message taken out of the Outbox whose files can't be removed isn't listed again (it would be
/// sent again); what's left goes once it can. A new message of the id isn't hidden by the mark.
#[test]
fn an_outbox_message_taken_out_stays_out() {
    let s = Store::failing();
    let item = OutboxItem { id: 7, from: "z@x".into(), recipients: vec!["a@y".into()], ..Default::default() };
    let files = |s: &Store| s.files.list(&s.outbox_dir("a1")).into_iter().map(|(n, _)| n).collect::<Vec<_>>();
    // One file held: the other going is enough. Both: the mark keeps it out. The mark says to
    // remove what's left.
    for held in ["outbox/7.json", "outbox/7.eml", "outbox/7.json|outbox/7.eml"] {
        s.outbox_add("a1", &item, b"x").unwrap();
        s.fail(None, Some(held));
        s.outbox_remove("a1", 7).unwrap();
        assert!(s.outbox("a1").is_empty(), "{held}");
        s.outbox_sweep("a1");
        assert!(s.outbox("a1").is_empty(), "{held}");
        s.fail(None, None);
        assert!(files(&s).iter().any(|p| p.ends_with("7.gone")), "{held}: {:?}", files(&s));
        s.outbox_sweep("a1");
        assert!(files(&s).is_empty(), "{held}: {:?}", files(&s));
    }
    // Nothing can be written there: still in the Outbox, and said.
    s.outbox_add("a1", &item, b"x").unwrap();
    s.fail(None, Some("outbox/7.json|outbox/7.eml|outbox/7.gone"));
    assert!(s.outbox_remove("a1", 7).is_err());
    assert_eq!(s.outbox("a1"), vec![item.clone()]);
    // Marked, then queued again with the same id: listed.
    s.fail(None, Some("outbox/7.json|outbox/7.eml"));
    s.outbox_remove("a1", 7).unwrap();
    s.fail(None, None);
    s.outbox_add("a1", &item, b"y").unwrap();
    assert_eq!(s.outbox("a1"), vec![item]);
    assert_eq!(s.outbox_raw("a1", 7).unwrap(), b"y");
}

/// The copies of sent messages on their way to Sent Items (issue #617) are listed oldest first,
/// with what was tried, until each is taken out; one whose bookkeeping is damaged is still there
/// to be put in Sent Items.
#[test]
fn sent_copies_are_kept_until_they_are_there() {
    let s = Store::failing();
    let copy = |id: u64, sent: i64| SentCopy { id, sent, ..Default::default() };
    for (id, sent) in [(3, 30), (1, 20), (2, 10)] {
        s.sent_copy_add("a1", &copy(id, sent), format!("mail {id}").as_bytes()).unwrap();
    }
    assert_eq!(s.sent_copies("a1").iter().map(|c| c.id).collect::<Vec<_>>(), [2, 1, 3]);
    assert!(s.sent_copies("a2").is_empty());
    let tried = SentCopy { tries: 3, not_before: 99, said: true, folder: Some("Sent".into()), ..copy(1, 20) };
    s.sent_copy_update("a1", &tried).unwrap();
    assert_eq!(s.sent_copies("a1").get(1), Some(&tried));
    s.files.write(&s.sent_copies_dir("a1").join("2.json"), b"{\"id\": 2, \"sen").unwrap();
    assert_eq!(s.sent_copies("a1").first(), Some(&copy(2, 0)));
    assert_eq!(s.sent_copies("a1").len(), 3);
    s.sent_copy_remove("a1", 2).unwrap();
    assert_eq!(s.sent_copy_raw("a1", 1).as_deref(), Some(&b"mail 1"[..]));
    s.sent_copy_remove("a1", 1).unwrap();
    s.sent_copy_remove("a1", 1).unwrap();
    assert_eq!((s.sent_copies("a1").len(), s.sent_copy_raw("a1", 1)), (1, None));
    // The source can't go yet: it's looked for there again, never left behind unseen.
    s.fail(None, Some("sent-copies/3.eml"));
    assert!(s.sent_copy_remove("a1", 3).is_err());
    assert_eq!(s.sent_copies("a1"), [copy(3, 30)]);
}
