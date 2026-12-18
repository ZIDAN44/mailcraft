//! UI tests: what's clicked in a message's own window is done to that message, while the main
//! window has gone on to another folder and another message.

use super::edit_subject::{at, click_in};
use super::own_passes::{desktop, main_pass};
use super::stepping::window_pass;
use super::*;
use mailcraft_engine::model::{FolderRole, Summary};

mod given_back;

/// A message in its own window, and the main window in another folder, on another message.
struct Two {
    app: crate::SharedApp,
    ctx: egui::Context,
    own: MessageKey,
    other: MessageKey,
}

/// The message `own` picks of the Inbox in its window, the main window reading the first in
/// `folder` (one of the Inbox's, moved there).
fn two(name: &str, folder: FolderRole, own: impl Fn(&Summary) -> bool) -> Two {
    let (mut a, _) = app(name);
    let inbox = a.session.list.clone();
    let own = inbox.iter().find(|m| own(m)).map(|m| m.key.clone()).expect("a message for the window");
    let moved = inbox.iter().find(|m| m.key != own).map(|m| m.key.to_id()).unwrap();
    a.run("mail.move", json!({"folder": format!("role:{}", folder.code()), "keys": [moved]}));
    two_in(a, folder, own)
}

/// `own` in its window, the main window reading the first message in `folder`.
fn two_in(mut a: MailApp, folder: FolderRole, own: MessageKey) -> Two {
    a.run("folder.open", json!({"account": "sample", "folder": own.folder}));
    a.run("message.popOut", json!({"key": own.to_id()}));
    shown(a, folder, own)
}

/// The main window reading the first message in `folder`, `own` in its window already.
fn shown(mut a: MailApp, folder: FolderRole, own: MessageKey) -> Two {
    assert!(a.session.windows.iter().any(|w| w.key == own));
    let path = a.session.account("sample").and_then(|x| x.folder(folder)).map(|f| f.path.clone()).unwrap();
    a.run("folder.open", json!({"account": "sample", "folder": path}));
    let other = a.session.list.first().map(|m| m.key.clone()).expect("another message");
    a.run("list.open", json!({"key": other.to_id()}));
    let (ctx, _) = desktop();
    ctx.enable_accesskit();
    let two = Two { app: a.shared(), ctx, own, other };
    main_pass(&two.ctx, &two.app);
    main_pass(&two.ctx, &two.app);
    two
}

impl Two {
    fn with<T>(&self, f: impl FnOnce(&mut MailApp) -> T) -> T {
        f(&mut MailApp::lock(&self.app))
    }

    /// Click `label` in the message's window (the first drawn of them).
    fn click(&self, label: &str) {
        self.click_one(label, false);
    }

    /// Click the `label` drawn last there.
    fn click_last(&self, label: &str) {
        self.click_one(label, true);
    }

    fn click_one(&self, label: &str, last: bool) {
        let window = egui::ViewportId::from_hash_of(("message-window", self.own.to_id()));
        let out = main_pass(&self.ctx, &self.app);
        window_pass(&self.ctx, &out, window, vec![]);
        let drawn = window_pass(&self.ctx, &out, window, vec![]);
        let lowest =
            named_in(&drawn).iter().filter(|n| n.label.as_deref() == Some(label)).filter_map(Named::centre).max_by(|a, b| a.y.total_cmp(&b.y));
        let pos = if last { lowest } else { at(&drawn, label) }
            .unwrap_or_else(|| panic!("no {label}: {:?}", named_in(&drawn).iter().filter_map(Named::name).collect::<Vec<_>>()));
        click_in(&self.ctx, &out, window, pos);
        main_pass(&self.ctx, &self.app);
    }

    /// Answer the dialog open in the main window with `label`.
    fn answer(&self, label: &str) {
        self.with(|a| crate::tests::agents::opened_on::answer(&self.ctx, a, label));
    }

    /// The folder the message `id` is in now.
    fn place(&self, subject: &str) -> Vec<String> {
        self.with(|a| {
            let folders: Vec<String> = a.session.accounts[0].folders.iter().map(|f| f.path.clone()).collect();
            folders.into_iter().filter(|f| a.session.folder_state("sample", f).messages.iter().any(|m| m.subject == subject)).collect()
        })
    }

    fn subject(&self, key: &MessageKey) -> String {
        self.with(|a| a.session.folder_state(&key.account, &key.folder).messages.iter().find(|m| m.key == *key).map(|m| m.subject.clone()))
            .expect("the message")
    }

    fn flags(&self, key: &MessageKey) -> mailcraft_engine::model::Flags {
        self.with(|a| a.session.folder_state(&key.account, &key.folder).messages.iter().find(|m| m.key == *key).map(|m| m.flags.clone()))
            .expect("the message")
    }

    /// The main window is where it was: its folder, what's selected there and what's read.
    fn main_stays(&self) {
        self.with(|a| {
            assert_eq!(a.session.selection, std::slice::from_ref(&self.other), "selected in the main window");
            assert_eq!(a.session.reading.as_ref().map(|r| &r.key), Some(&self.other), "read in the main window");
            assert!(a.session.reading.as_ref().is_some_and(|r| r.parsed.is_some()));
            assert!(a.session.summary(&self.other).is_some(), "still in its folder");
            let said: Vec<&str> = a.session.notices.iter().filter(|n| n.error).map(|n| n.text.as_str()).collect();
            assert!(said.is_empty(), "{said:?}");
        });
    }

    fn open(&self) -> bool {
        self.with(|a| a.session.windows.iter().any(|w| w.key == self.own))
    }
}

/// Delete and Archive take the window's message, not the one selected in the folder the main
/// window shows; with Deleted Items shown there, it isn't deleted for good either.
#[test]
fn delete_and_archive_take_the_windows_message() {
    for (name, label, shown, to) in [
        ("act-delete", "Delete", FolderRole::Archive, "Trash"),
        ("act-delete-trash", "Delete", FolderRole::Trash, "Trash"),
        ("act-archive", "Archive", FolderRole::Trash, "Archive"),
    ] {
        let t = two(name, shown, |_| true);
        let (own, other) = (t.subject(&t.own), t.subject(&t.other));
        let was = t.place(&other);
        t.click(label);
        assert!(t.with(|a| a.ui.dialog.is_none()), "{name}: nothing asked");
        assert_eq!(t.place(&own), [to], "{name}");
        assert_eq!(t.place(&other), was, "{name}: the other message left where it was");
        t.main_stays();
        assert!(!t.open(), "{name}: its window closed");
    }
}

/// One in Deleted Items is asked about first, and deleted for good alone.
#[test]
fn one_deleted_for_good_is_the_windows() {
    let (mut a, _) = app("act-for-good");
    let key = a.session.list[0].key.clone();
    a.run("mail.delete", json!({"keys": [key.to_id()]}));
    let own = a.session.folder_state("sample", "Trash").messages[0].key.clone();
    let t = two_in(a, FolderRole::Inbox, own.clone());
    let subject = t.subject(&own);
    t.click("Delete");
    t.answer("Cancel");
    assert_eq!(t.place(&subject), ["Trash"]);
    assert!(t.open(), "kept, and its window with it");
    t.click("Delete");
    t.answer("Delete");
    assert!(t.place(&subject).is_empty());
    assert!(!t.open());
    t.main_stays();
}

/// Move to: the folder picked takes the window's message; cancelled, its window stays.
#[test]
fn move_to_takes_the_windows_message() {
    let t = two("act-move", FolderRole::Archive, |_| true);
    let (own, other) = (t.subject(&t.own), t.subject(&t.other));
    t.click("Move to");
    t.answer("Cancel");
    assert!(t.open());
    t.click("Move to");
    t.with(|a| {
        for _ in 0..3 {
            frame(&t.ctx, a, vec![]);
        }
        frame(&t.ctx, a, vec![Event::Text("Short film".into())]);
        frame(&t.ctx, a, vec![key(Key::Enter, Modifiers::NONE)]);
        frame(&t.ctx, a, vec![]);
        assert!(a.ui.dialog.is_none());
    });
    assert_eq!(t.place(&own), ["Projects/Short film"]);
    assert_eq!(t.place(&other), ["Archive"]);
    assert!(!t.open());
    t.main_stays();
}

/// Mark unread, Mark read, Flag and Unflag, each said for the window's message as it is.
#[test]
fn marks_go_on_the_windows_message() {
    let t = two("act-marks", FolderRole::Archive, |m| !m.flags.flagged);
    let was = t.flags(&t.other);
    t.click("Mark unread");
    assert!(!t.flags(&t.own).seen);
    t.click("Mark read");
    assert!(t.flags(&t.own).seen);
    t.click("Flag");
    assert!(t.flags(&t.own).flagged);
    t.click("Unflag");
    assert!(!t.flags(&t.own).flagged);
    assert_eq!(t.flags(&t.other), was);
    assert!(t.open());
    t.main_stays();
}

/// What's in the message's body: here, its pictures.
#[test]
fn its_sender_is_the_one_trusted_with_pictures() {
    let (mut a, _) = app("act-pictures");
    let (own, moved) = (a.session.list[0].clone(), a.session.list[1].key.to_id());
    let raw = format!(
        "From: {}\r\nSubject: {}\r\nMIME-Version: 1.0\r\nContent-Type: text/html\r\n\r\n<p>Hello</p><img src=\"https://studio.example/poster.png\" width=\"300\" height=\"200\">\r\n",
        own.from.email, own.subject
    );
    a.session.store.clone().unwrap().write_body(&own.key, raw.as_bytes()).unwrap();
    a.run("mail.move", json!({"folder": "role:archive", "keys": [moved]}));
    let t = two_in(a, FolderRole::Archive, own.key.clone());
    t.click(&format!("Always show from {}", own.from.email));
    t.with(|a| assert!(a.session.prefs.trusted_senders.iter().eq([&own.from.email]), "{:?}", a.session.prefs.trusted_senders));
    t.main_stays();
}

/// A message kept in Drafts.
fn draft(a: &mut MailApp) -> MessageKey {
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ana@posteo.example", "subject": "Not yet", "body": "soon"}));
    a.run("compose.close", json!({}));
    a.session.folder_state("sample", "Drafts").messages.first().map(|m| m.key.clone()).expect("the draft")
}

/// A draft's window: Edit opens that draft, Delete deletes it; and only a draft's has them,
/// whatever folder the main window shows.
#[test]
fn a_drafts_buttons_are_its_own() {
    let (mut a, _) = app("act-not-a-draft");
    let inbox = a.session.list[0].key.clone();
    draft(&mut a);
    let t = two_in(a, FolderRole::Drafts, inbox);
    let window = egui::ViewportId::from_hash_of(("message-window", t.own.to_id()));
    let out = main_pass(&t.ctx, &t.app);
    window_pass(&t.ctx, &out, window, vec![]);
    let drawn = window_pass(&t.ctx, &out, window, vec![]);
    assert!(at(&drawn, "Reply").is_some() && at(&drawn, "Edit").is_none(), "mail from the Inbox isn't a draft");

    let (mut a, _) = app("act-draft-edit");
    let draft = draft(&mut a);
    let t = two_in(a, FolderRole::Inbox, draft.clone());
    t.click("Edit");
    t.with(|a| assert_eq!(a.session.compose.as_ref().and_then(|c| c.draft.clone()), Some(draft.clone()), "opened to be written"));

    // Its own Delete, under the toolbar's.
    let (mut a, _) = app("act-draft-delete");
    let draft = self::draft(&mut a);
    let t = two_in(a, FolderRole::Inbox, draft.clone());
    let subject = t.subject(&draft);
    t.click_last("Delete");
    assert_eq!(t.place(&subject), ["Trash"]);
    assert!(!t.open());
    t.main_stays();
}

/// An Outbox message's Delete takes it out of the Outbox, and nothing from the folder shown.
#[test]
fn an_outbox_messages_delete_is_its_own() {
    let (mut a, _) = app("act-outbox");
    let store = a.session.store.clone().unwrap();
    let raw = b"From: me@studio.example\r\nTo: ana@posteo.example\r\nSubject: Waiting\r\n\r\nhi\r\n";
    for id in [1, 2] {
        let item = mailcraft_engine::store::OutboxItem {
            id,
            recipients: vec!["ana@posteo.example".into()],
            queued: NOW + i64::try_from(id).unwrap(),
            not_before: NOW + 3600,
            ..Default::default()
        };
        store.outbox_add("sample", &item, raw).unwrap();
    }
    a.run("folder.outbox", json!({}));
    let own = a.session.list[0].key.clone();
    let its = a.session.outbox_entry(&own).unwrap().1.id;
    a.run("message.popOut", json!({"key": own.to_id()}));
    let t = shown(a, FolderRole::Inbox, own);
    let was = t.with(|a| a.session.list.len());
    t.click_last("Delete");
    let left: Vec<u64> = store.outbox("sample").into_iter().map(|i| i.id).collect();
    assert_eq!(left, [3 - its]);
    assert_eq!(t.with(|a| a.session.list.len()), was);
    t.main_stays();
}

/// The message read in the main window too: deleted from its window, the main window goes on to
/// the next, as it does for its own Delete; others selected there with it stay.
#[test]
fn one_read_in_the_main_window_too_gives_way_there() {
    let (a, _) = app("act-read-there-too");
    let own = a.session.list[0].key.clone();
    let t = two_in(a, FolderRole::Inbox, own.clone());
    assert_eq!(t.own, t.other);
    let next = t.with(|a| a.session.list[1].key.clone());
    t.click("Delete");
    t.with(|a| {
        assert!(a.session.summary(&own).is_none());
        assert_eq!(a.session.reading.as_ref().map(|r| &r.key), Some(&next));
        assert_eq!(a.session.selection, std::slice::from_ref(&next));
    });

    let (mut a, _) = app("act-selected-there-too");
    let (own, with) = (a.session.list[0].key.clone(), a.session.list[1].key.clone());
    a.run("message.popOut", json!({"key": own.to_id()}));
    let t = shown(a, FolderRole::Inbox, own.clone());
    t.with(|a| a.run("list.select", json!({"key": with.to_id(), "add": true})));
    t.click("Delete");
    t.with(|a| {
        assert!(a.session.summary(&own).is_none() && a.session.summary(&with).is_some(), "the window's alone");
        assert_eq!(a.session.selection, std::slice::from_ref(&with));
    });
}

/// Under Unread, the message being read stays in the list, marked read, whatever is done in
/// another's window.
#[test]
fn the_message_read_under_a_filter_stays() {
    let (mut a, _) = app("act-filter");
    let (own, other) = (a.session.list[0].key.clone(), a.session.list[1].key.clone());
    a.run("message.popOut", json!({"key": own.to_id()}));
    a.run("mail.markUnread", json!({"keys": [own.to_id(), other.to_id()]}));
    a.run("list.filter", json!({"value": "unread"}));
    assert_eq!(a.session.filter, mailcraft_engine::ListFilter::Unread);
    a.run("list.open", json!({"key": other.to_id()}));
    a.run("mail.markRead", json!({}));
    assert!(a.session.summary(&other).is_some());
    a.session.defer_bodies(false);
    let read = a.session.bodies_parsed_here();
    a.act(crate::Action::InWindow(own.clone(), Box::new(crate::Action::Run("mail.archive", json!({})))));
    assert_eq!(a.session.bodies_parsed_here(), read, "no message opened after it, unasked");
    assert!(a.session.summary(&other).is_some(), "in the list still");
    assert_eq!(a.session.reading.as_ref().map(|r| &r.key), Some(&other));
    assert_eq!(a.session.selection, [other]);
}

/// What follows opening or selecting a message isn't done once that fails: it was for that one.
#[test]
fn nothing_goes_on_after_a_message_that_couldnt_be_chosen() {
    let (mut a, _) = app("act-in-turn");
    let gone = a.session.list[0].key.clone();
    a.run("mail.archive", json!({"keys": [gone.to_id()]}));
    let other = a.session.list[0].key.clone();
    a.run("list.open", json!({"key": other.to_id()}));
    let delete = || crate::Action::Run("mail.delete", json!({}));
    for choose in [crate::Action::Open(gone.clone()), crate::Action::Run("list.select", json!({"key": gone.to_id()}))] {
        a.act_all(vec![choose, delete()]);
        assert!(a.session.summary(&other).is_some(), "the one selected isn't what was meant");
    }
    // An answer that can't be written leaves the message's window open.
    a.run("message.popOut", json!({"key": other.to_id()}));
    a.session.windows[0].parsed = None;
    let close = crate::Action::Run("message.closeWindow", json!({"key": other.to_id()}));
    a.act_all(vec![crate::Action::InTurn(vec![crate::Action::Run("message.reply", json!({"key": other.to_id()})), close])]);
    assert!(a.session.compose.is_none() && a.session.windows.len() == 1);
}

/// One whose source couldn't be had is asked for again from its own window.
#[test]
fn try_again_is_for_the_windows_message() {
    let t = two("act-again", FolderRole::Archive, |_| true);
    t.with(|a| {
        let w = &mut a.session.windows[0];
        (w.parsed, w.error) = (None, Some("no connection".into()));
    });
    t.click("Try again");
    t.with(|a| assert!(a.session.windows[0].parsed.is_some() && a.session.windows[0].error.is_none()));
    t.main_stays();
}

/// A conversation's message alone goes, not the rest of it, as Outlook deletes one opened; and
/// the main window's message, still being read, is.
#[test]
fn one_of_a_conversation_goes_alone() {
    let (mut a, _) = app("act-conversation");
    a.run("view.conversations", json!({"on": true}));
    let own = a.session.row_keys().into_iter().find(|k| a.session.with_conversations(std::slice::from_ref(k)).len() > 1).expect("a conversation");
    let all = a.session.list.len();
    a.run("message.popOut", json!({"key": own.to_id()}));
    let other = a.session.row_keys().into_iter().find(|k| *k != own).unwrap();
    a.session.defer_bodies(true);
    a.session.run("list.open", &json!({"key": other.to_id()})).unwrap();
    assert!(a.session.reading.as_ref().is_some_and(|r| r.key == other && r.parsed.is_none()), "still being read");
    a.act(crate::Action::InWindow(own.clone(), Box::new(crate::Action::Run("mail.delete", json!({})))));
    assert!(a.session.summary(&own).is_none());
    assert_eq!(a.session.list.len(), all - 1, "the rest of it stays");
    assert!(a.session.reading.as_ref().is_some_and(|r| r.key == other && r.parsed.is_some()));
}
