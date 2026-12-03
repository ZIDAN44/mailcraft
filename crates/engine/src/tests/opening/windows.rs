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
