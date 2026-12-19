//! What the question of a command asked about for the first time says: every command not marked
//! safe is, so each needs words (GHSA-j6hp-9m89-5m2c).

use super::later::{all_allowed, ask};
use super::*;

/// A setting turned on or off is said as it is and as it would be, given or left to switch, and
/// what weakens something is said only of the way that does.
#[test]
fn a_switch_says_which_way_it_goes() {
    let mut a = all_allowed("agents-plain-switch");
    let sides = |about: &[String]| about.iter().filter(|l| l.starts_with("Was: ") || l.starts_with("Now: ")).cloned().collect::<Vec<_>>();
    for (command, params, was, now) in [
        // Off as MailCraft comes, and so left out of the settings saved.
        ("view.photoLocation", json!({}), "Off", "On"),
        ("view.photoLocation", json!({"on": false}), "Off", "Off"),
        ("view.cleanLinks", json!({}), "On", "Off"),
        ("view.notifications", json!({"on": false}), "On", "Off"),
        ("options.spelling", json!({}), "On", "Off"),
        ("account.readReceipt", json!({"account": "sample"}), "Off", "On"),
        ("mail.workOffline", json!({}), "Off", "On"),
    ] {
        let about = ask(&mut a, command, params.clone());
        assert_eq!(sides(&about), [format!("Was: {was}"), format!("Now: {now}")], "{command} {params}: {about:?}");
        assert!(!about.iter().any(|l| l.starts_with("on: ")), "said once: {about:?}");
    }
    for (command, params) in [
        ("view.photoLocation", json!({"on": false})),
        ("view.cleanLinks", json!({"on": true})),
        ("view.messageNotes", json!({"on": true})),
        ("view.confirmDelete", json!({"on": true})),
        ("account.readReceipt", json!({"account": "sample", "on": false})),
    ] {
        let about = ask(&mut a, command, params.clone());
        assert!(about.iter().all(|l| l.starts_with("Was: ") || l.starts_with("Now: ") || l.starts_with("Account: ")), "{command}: {about:?}");
    }
    // No one setting: which way, or that it's the other.
    let key = a.session.list.first().map(|m| m.key.to_id()).unwrap();
    let keys = json!([key]);
    let about = ask(&mut a, "mail.pin", json!({"keys": keys}));
    assert!(about.iter().any(|l| l == "On or off, the other way from how it is now"), "{about:?}");
    for (command, params) in
        [("mail.pin", json!({"keys": keys, "on": false})), ("folder.favorite", json!({"account": "sample", "folder": "INBOX", "on": false}))]
    {
        let about = ask(&mut a, command, params);
        assert!(about.iter().any(|l| l == "Now: Off"), "{command}: {about:?}");
    }
    // A follow-up's day is said, and nothing of a switch.
    let about = ask(&mut a, "mail.flag", json!({"keys": keys, "due": "tomorrow"}));
    assert!(about.iter().any(|l| l == "due: tomorrow") && !about.iter().any(|l| l.starts_with("On or off")), "{about:?}");
    // Nor is `on` said again where the words have it.
    let about = ask(&mut a, "todo.flag", json!({"key": key, "on": true}));
    assert!(about.iter().any(|l| l == "Action: Flag") && !about.iter().any(|l| l.starts_with("on: ")), "{about:?}");
    // Others as they are, in words rather than JSON.
    let about = ask(&mut a, "options.startIn", json!({"open": "last"}));
    assert!(about.iter().any(|l| l.starts_with("Was: ")) && !about.iter().any(|l| l.contains('{')), "{about:?}");
}

/// Messages are named though the list shows another folder (an agent opens one unasked), and so
/// are the reminders dismissed, the change Undo puts back, and a message closed and kept.
#[test]
fn what_a_key_or_nothing_names_is_said() {
    let mut a = all_allowed("agents-plain-named");
    let m = a.session.list.first().map(|m| (m.key.to_id(), m.subject.clone())).unwrap();
    a.run("folder.open", json!({"account": "sample", "folder": "Archive"}));
    assert!(!a.session.list.iter().any(|x| x.key.to_id() == m.0));
    let about = ask(&mut a, "list.open", json!({"key": m.0}));
    assert!(about.iter().any(|l| l.starts_with("Message: ") && l.contains(&m.1)), "{about:?}");
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));

    // Undo: the user's own change, said.
    a.session.run("mail.pin", &json!({"keys": [m.0], "on": true})).unwrap();
    let about = ask(&mut a, "edit.undo", json!({}));
    assert!(about.iter().any(|l| l == "Flags, categories and read marks put back as they were"), "{about:?}");
    assert!(about.iter().any(|l| l.contains(&m.1)), "{about:?}");
    a.session.run("mail.archive", &json!({"keys": [m.0]})).unwrap();
    let about = ask(&mut a, "edit.undo", json!({}));
    assert!(about.iter().any(|l| l == "Messages moved back to where they were: 1"), "{about:?}");
    assert!(about.iter().any(|l| l.ends_with("→ INBOX")), "{about:?}");

    // Every reminder due, by name; one, that one.
    let at = a.session.clock.now + 60;
    for title in ["Call the bank", "Pay \u{202E}rent"] {
        a.session.run("task.create", &json!({"title": title, "reminder": at.to_string()})).unwrap();
    }
    a.session.set_clock(at + 60, 0);
    let about = ask(&mut a, "reminders.dismiss", json!({}));
    for want in ["Reminder: Call the bank", "Reminder: Pay [U+202E]rent"] {
        assert!(about.iter().any(|l| l == want), "{want}: {about:?}");
    }
    let due = a.session.due_reminders(a.session.clock.now);
    let one = due.iter().find(|r| r.summary == "Call the bank").map(|r| r.key.clone()).unwrap();
    let about = ask(&mut a, "reminders.snooze", json!({"key": one, "minutes": 5}));
    assert!(about.iter().any(|l| l == "Reminder: Call the bank") && !about.iter().any(|l| l.contains("rent")), "{about:?}");

    // The user's message, closed: kept, or thrown away.
    a.session.run("mail.new", &json!({})).unwrap();
    a.session.run("compose.update", &json!({"subject": "Plans", "body": "My words"})).unwrap();
    let about = ask(&mut a, "compose.close", json!({}));
    assert!(about.iter().any(|l| l == "Closed, and kept in Drafts") && !about.iter().any(|l| l.starts_with("Thrown away")), "{about:?}");
    let about = ask(&mut a, "compose.close", json!({"save": false}));
    assert!(about.iter().any(|l| l.starts_with("Thrown away")), "{about:?}");
}
