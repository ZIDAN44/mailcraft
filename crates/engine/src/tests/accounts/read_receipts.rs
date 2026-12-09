//! An account's mail asks for a read receipt by default (issue #418): its new messages, replies
//! and forwards start with Read receipt on, which each message can still turn off.

use super::*;

/// Whether the message being written asks for a read receipt.
fn asks(s: &Session) -> bool {
    s.compose.as_ref().is_some_and(|c| c.read_receipt)
}

/// A work account that asks for read receipts and a home one that doesn't: each one's mail
/// starts as its account says (new, reply, forward, forward as an attachment), From another
/// account takes that one's (unless it was changed by hand), and a message's own choice is kept.
#[test]
fn an_accounts_mail_asks_for_a_read_receipt_when_it_says() {
    let (mut s, work) = server_account(
        "read-receipts",
        json!({"email": "zoe@work.example", "password": "pw"}),
        &[("INBOX", FolderRole::Inbox), ("Drafts", FolderRole::Drafts)],
    );
    let home = s.run("account.add", &json!({"email": "zoe@home.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    // Off until it's asked for.
    s.run("mail.new", &json!({"account": work})).unwrap();
    assert!(!asks(&s));
    s.run("compose.close", &json!({"save": false})).unwrap();
    let r = s.run("account.readReceipt", &json!({"account": work, "on": true})).unwrap();
    assert_eq!(r["on"], true, "{r}");
    assert!(s.account(&work).unwrap().config.read_receipt);
    assert!(!s.account(&home).unwrap().config.read_receipt, "the other account's own");
    // New mail from each.
    s.run("mail.new", &json!({"account": work})).unwrap();
    assert!(asks(&s), "the work account's new mail");
    s.run("compose.close", &json!({"save": false})).unwrap();
    s.run("mail.new", &json!({"account": home})).unwrap();
    assert!(!asks(&s), "the home account's");
    // From the work account instead: it asks; back to home, it doesn't.
    s.run("compose.update", &json!({"account": work})).unwrap();
    assert!(asks(&s), "From the work account");
    s.run("compose.update", &json!({"account": home})).unwrap();
    assert!(!asks(&s), "From the home account again");
    // Named with the account, it's as named.
    s.run("compose.update", &json!({"account": work, "readReceipt": false})).unwrap();
    assert!(!asks(&s), "turned off with the account");
    s.run("compose.close", &json!({"save": false})).unwrap();
    // Replies and forwards from the work account.
    let raw = b"From: Ana <ana@example.org>\r\nTo: zoe@work.example\r\nSubject: Hello\r\nMessage-ID: <h@x>\r\n\r\nHi there\r\n";
    let key = mailcraft_model::MessageKey { uid: 1, ..next_key(&s, &work, "INBOX") };
    let key = file_whole(&mut s, key, raw);
    s.run("folder.open", &json!({"account": work, "folder": "INBOX"})).unwrap();
    for cmd in ["mail.reply", "mail.replyAll", "mail.forward", "mail.forwardAsAttachment"] {
        s.run("list.open", &json!({"key": key.to_id()})).unwrap();
        s.run(cmd, &json!({})).unwrap();
        assert!(asks(&s), "{cmd}");
        // Each can be turned off.
        s.run("compose.update", &json!({"readReceipt": false})).unwrap();
        assert!(!asks(&s), "{cmd}");
        s.run("compose.close", &json!({"save": false})).unwrap();
    }
    // Turned off again, they don't.
    s.run("account.readReceipt", &json!({"account": work, "on": false})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    assert!(!asks(&s));
    s.run("compose.close", &json!({"save": false})).unwrap();
    // Changed by hand, it stays as it was set, From another account that doesn't ask either.
    s.run("mail.new", &json!({"account": home})).unwrap();
    s.run("compose.update", &json!({"readReceipt": true})).unwrap();
    s.run("compose.update", &json!({"account": work})).unwrap();
    assert!(asks(&s), "turned on by hand");
    // A bad account is refused, and so is a missing one.
    assert!(matches!(s.run("account.readReceipt", &json!({"account": "nobody", "on": true})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("account.readReceipt", &json!({"on": true})), Err(CmdError::Params(_))));
}

/// A draft opened again keeps what it was saved with, whatever its account now says.
#[test]
fn a_draft_keeps_its_own_read_receipt() {
    let mut s = sample_session("read-receipts-draft");
    s.run("account.readReceipt", &json!({"account": "sample", "on": true})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    assert!(asks(&s));
    s.run("compose.update", &json!({"to": "ana@example.org", "subject": "Kept receipt", "readReceipt": false})).unwrap();
    s.run("compose.close", &json!({"save": true})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Drafts"})).unwrap();
    let key = s.list.iter().find(|m| m.subject == "Kept receipt").map(|m| m.key.clone()).expect("in Drafts");
    s.run("draft.edit", &json!({"key": key.to_id()})).unwrap();
    assert_eq!(s.compose.as_ref().map(|c| c.subject.as_str()), Some("Kept receipt"));
    assert!(!asks(&s), "as it was saved");
}
