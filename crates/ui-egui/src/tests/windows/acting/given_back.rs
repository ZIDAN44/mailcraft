//! What the main window has back once a message's own window was acted on is that message as it is
//! now, and a dialog acts on the one it opened on (GHSA-j6hp-9m89-5m2c, found in the thirtieth
//! review).

use super::*;
use crate::Action;

const UNREAD: &str = "Sound mix, version 3";

fn run(a: &mut MailApp, key: &MessageKey, id: &'static str, params: serde_json::Value) {
    a.act(Action::InWindow(key.clone(), Box::new(Action::Run(id, params))));
}

/// Wait until `store`'s marks are on disk: one wait ends after ten seconds, and with every test
/// writing at once the disk can take longer.
fn on_disk(store: &mailcraft_engine::store::Store) {
    assert!((0..12).any(|_| store.flush_marks()), "the marks aren't on disk after two minutes");
}

/// The sources of the messages in `folder`, as they're kept.
fn sources(a: &mut MailApp, folder: FolderRole) -> Vec<String> {
    let path = a.session.account("sample").and_then(|x| x.folder(folder)).map(|f| f.path.clone()).unwrap();
    let keys: Vec<MessageKey> = a.session.folder_state("sample", &path).messages.iter().map(|m| m.key.clone()).collect();
    let store = a.session.store.clone().unwrap();
    keys.iter().filter_map(|k| store.read_body(k)).map(|raw| String::from_utf8_lossy(&raw).replace("\r\n ", "")).collect()
}

/// The invitation's dialogs act on the invitation they were opened on, in the version it has,
/// whatever the main window has gone on to: it was "no meeting", or the calendar's older one.
#[test]
fn an_invitations_dialog_is_about_that_invitation() {
    for older in [false, true] {
        let (mut a, _) = app(&format!("given-invitation-{older}"));
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        a.run("options.answeredInvites", json!({"after": "keep"}));
        let key = a.session.list.iter().find(|m| m.subject == UNREAD).map(|m| m.key.clone()).unwrap();
        let store = a.session.store.clone().unwrap();
        let raw = |location: &str, sequence: u32| {
            format!(
                "From: Ana Lima <ana@soundlab.example>\r\nTo: riley@studio.example\r\nSubject: {UNREAD}\r\nMIME-Version: 1.0\r\nContent-Type: text/calendar; method=REQUEST\r\n\r\nBEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:given-back@soundlab.example\r\nSEQUENCE:{sequence}\r\nDTSTAMP:20261201T090000Z\r\nDTSTART:20300107T090000Z\r\nDTEND:20300107T100000Z\r\nSUMMARY:Sound mix\r\nLOCATION:{location}\r\nORGANIZER:mailto:ana@soundlab.example\r\nATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:riley@studio.example\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            )
        };
        if older {
            store.write_body(&key, raw("The old lab", 0).as_bytes()).unwrap();
            a.run("list.open", json!({"key": key.to_id()}));
            a.session.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
            a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
        }
        store.write_body(&key, raw("The new lab", 1).as_bytes()).unwrap();
        a.run("list.open", json!({"key": key.to_id()}));
        for (button, send) in [("Forward", "Forward"), ("Propose new time", "Send proposal"), ("Delegate", "Delegate")] {
            a.run("list.open", json!({"key": key.to_id()}));
            (0..3).for_each(|_| frame(&ctx, &mut a, vec![]));
            // The card's own button: the lowest of them drawn (the message's Forward is above).
            let drawn = named(&ctx, &mut a, egui::vec2(1280.0, 800.0));
            let at = drawn.iter().filter(|n| n.label.as_deref() == Some(button)).filter_map(Named::centre);
            let at = at.max_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or_else(|| panic!("no {button}"));
            click(&ctx, &mut a, at);
            match &mut a.ui.dialog {
                Some(Dialog::PassMeeting(f)) => f.to = "zoe@posteo.example".into(),
                Some(Dialog::Propose(f)) => (f.date, f.end_date, f.answer) = ("2030-01-08".into(), "2030-01-08".into(), None),
                other => panic!("{button}: {other:?}"),
            }
            let next = a.session.list.iter().find(|m| m.key != key).map(|m| m.key.clone()).unwrap();
            a.run("list.open", json!({"key": next.to_id()}));
            let before = sources(&mut a, FolderRole::Sent);
            crate::tests::agents::opened_on::answer(&ctx, &mut a, send);
            let said: Vec<&str> = a.session.notices.iter().filter(|n| n.error).map(|n| n.text.as_str()).collect();
            assert!(a.ui.dialog.is_none() && said.is_empty(), "{button}: {:?} {said:?}", a.ui.dialog);
            let sent: Vec<String> = sources(&mut a, FolderRole::Sent).into_iter().filter(|m| !before.contains(m)).collect();
            assert!(!sent.is_empty() && sent.iter().all(|m| m.contains("LOCATION:The new lab")), "{button} {older}: {sent:?}");
            assert_eq!(a.session.reading.as_ref().map(|r| &r.key), Some(&next), "the main window stays");
        }
    }
}

/// A subject changed in a message's window is changed in the main window's copy of it too; it
/// kept the old one until it was opened again.
#[test]
fn a_subject_changed_in_its_window_shows_in_the_main_one() {
    let (a, _) = app("given-subject");
    let own = a.session.list[0].key.clone();
    let t = two_in(a, FolderRole::Inbox, own.clone());
    assert_eq!(t.own, t.other, "read in both");
    t.with(|a| {
        run(a, &own, "mail.editSubject", json!({"subject": "Filed: done"}));
        let shown = |r: &mailcraft_engine::Reading| r.parsed.as_ref().map(|p| p.subject.clone());
        assert_eq!(a.session.reading.as_ref().and_then(shown).as_deref(), Some("Filed: done"));
        assert_eq!(a.session.windows.first().and_then(shown).as_deref(), Some("Filed: done"));
        assert!(a.session.reading.as_ref().is_some_and(|r| r.key == own));
    });
}

/// The folder's list let go of, as it changed on its server: the window still says what
/// its message is marked, and its Move to and Delete stay open.
#[test]
fn a_folder_not_in_memory_hasnt_lost_the_message() {
    let (mut a, _) = app("given-not-in-memory");
    let moved = a.session.list.iter().find(|m| !m.flags.flagged).map(|m| m.key.to_id()).unwrap();
    a.run("mail.archive", json!({"keys": [moved]}));
    let archive = a.session.account("sample").and_then(|x| x.folder(FolderRole::Archive)).map(|f| f.path.clone()).unwrap();
    let own = a.session.folder_state("sample", &archive).messages.first().map(|m| m.key.clone()).unwrap();
    let t = two_in(a, FolderRole::Sent, own);
    let let_go = |t: &Two| {
        t.with(|a| {
            on_disk(&a.session.store.clone().unwrap());
            a.session.apply(mailcraft_engine::model::Event::FolderChanged { account: "sample".into(), folder: t.own.folder.clone() });
            assert!(a.session.known_summary(&t.own).is_none(), "let go of");
        });
    };
    t.click("Mark unread");
    let_go(&t);
    t.click("Mark read");
    assert!(t.flags(&t.own).seen);

    let_go(&t);
    t.click("Move to");
    let_go(&t);
    t.with(|a| {
        // Looked at again, as when the list changes.
        a.ui.dialog_listed = None;
        a.dialog_keeps_to_listed();
        assert!(matches!(a.ui.dialog, Some(Dialog::MoveTo { window: true, .. })), "{:?}", a.ui.dialog);
        // Delete permanently's too.
        a.ui.dialog = Some(Dialog::ConfirmDelete { count: 1, keys: Vec::new(), one: Some(t.own.clone()), window: true });
        a.ui.dialog_listed = None;
        a.session.apply(mailcraft_engine::model::Event::FolderChanged { account: "sample".into(), folder: t.own.folder.clone() });
        a.dialog_keeps_to_listed();
        assert!(a.ui.dialog.is_some());
        // Gone, it does close.
        a.run("folder.open", json!({"account": "sample", "folder": t.own.folder}));
        a.run("mail.delete", json!({"keys": [t.own.to_id()]}));
        a.dialog_keeps_to_listed();
        assert!(a.ui.dialog.is_none(), "{:?}", a.ui.dialog);
    });
}

/// A message gone from a folder that isn't listed, as its server has it: its window's Move to and
/// Delete close, though nothing the main window lists changed.
#[test]
fn a_windows_dialog_closes_as_its_message_goes_from_a_folder_not_listed() {
    let (mut a, _) = app("given-gone-unlisted");
    let moved = a.session.list[0].key.to_id();
    a.run("mail.archive", json!({"keys": [moved]}));
    let archive = a.session.account("sample").and_then(|x| x.folder(FolderRole::Archive)).map(|f| f.path.clone()).unwrap();
    let own = a.session.folder_state("sample", &archive).messages.first().map(|m| m.key.clone()).unwrap();
    a.run("message.popOut", json!({"key": own.to_id()}));
    let dialogs = [
        Dialog::ConfirmDelete { count: 1, keys: Vec::new(), one: Some(own.clone()), window: true },
        Dialog::MoveTo { filter: String::new(), chosen: None, copy: false, keys: Some(vec![own.clone()]), window: true },
    ];
    let store = a.session.store.clone().unwrap();
    on_disk(&store);
    let there = store.load_folder("sample", &archive).unwrap();
    for dialog in dialogs {
        let changed = |a: &mut MailApp, state: &mailcraft_engine::store::FolderState| {
            store.save_folder("sample", &archive, state).unwrap();
            a.session.apply(mailcraft_engine::model::Event::FolderChanged { account: "sample".into(), folder: archive.clone() });
        };
        changed(&mut a, &there);
        a.ui.dialog = Some(dialog);
        a.dialog_keeps_to_listed();
        assert!(a.ui.dialog.is_some(), "it's there");
        let was = a.session.revision;
        let mut without = there.clone();
        without.messages.retain(|m| m.key != own);
        changed(&mut a, &without);
        assert_eq!(a.session.revision, was, "nothing listed changed");
        a.dialog_keeps_to_listed();
        assert!(a.ui.dialog.is_none(), "{:?}", a.ui.dialog);
    }
}

/// Marked read, or unflagged, in its window, a message leaves the main window's Unread or Flagged
/// list, as one marked there does.
#[test]
fn marks_made_in_a_window_count_for_the_lists_filter() {
    for (filter, set, unset) in [("unread", "mail.markUnread", "mail.markRead"), ("flagged", "mail.flag", "mail.flag")] {
        for rebuilt in [false, true] {
            let (mut a, _) = app(&format!("given-filter-{filter}-{rebuilt}"));
            let (own, other) = (a.session.list[0].key.clone(), a.session.list[1].key.clone());
            a.run("message.popOut", json!({"key": own.to_id()}));
            a.run(set, json!({"keys": [own.to_id(), other.to_id()]}));
            a.run("list.filter", json!({"value": filter}));
            a.run("list.open", json!({"key": other.to_id()}));
            if filter == "unread" {
                a.run(set, json!({"keys": [other.to_id()]}));
            }
            assert!(a.session.summary(&own).is_some(), "{filter}");
            a.session.stand_in(&own);
            a.run(unset, json!({"on": false}));
            if rebuilt {
                a.session.refresh_list();
            }
            a.session.stand_back();
            assert!(a.session.summary(&own).is_none() && a.session.summary(&other).is_some(), "{filter} {rebuilt}");
            // The one read in the main window too stays there, as it's read.
            a.run("message.popOut", json!({"key": other.to_id()}));
            run(&mut a, &other, unset, json!({"on": false}));
            assert!(a.session.summary(&other).is_some(), "{filter} {rebuilt}");
        }
    }
}

/// An answer given on one message that takes the one the main window reads out of the Inbox: the
/// main window goes on to another, not staying on a message that isn't there.
#[test]
fn what_the_main_window_reads_moved_meanwhile_is_let_go() {
    let (mut a, _) = app("given-main-moved");
    let (own, read) = (a.session.list[0].key.clone(), a.session.list[1].key.clone());
    a.run("message.popOut", json!({"key": own.to_id()}));
    a.run("list.open", json!({"key": read.to_id()}));
    let next = a.session.list[2].key.clone();
    a.session.stand_in(&own);
    a.session.run("mail.archive", &json!({"keys": [read.to_id()]})).unwrap();
    a.session.stand_back();
    assert!(a.session.summary(&read).is_none());
    assert_eq!(a.session.reading.as_ref().map(|r| &r.key), Some(&next));
    assert_eq!(a.session.selection, [next]);
    assert!(a.session.windows.iter().any(|w| w.key == own), "its window stays");
}

/// Services whose browser panics.
struct Panics;

impl crate::Services for Panics {
    stub_services!();
    fn open_url(&mut self, _: &str) -> Result<(), String> {
        panic!("a test's services");
    }
}

/// A panic while a window's message stands in for the main window's, or is drawn in its place:
/// the guard gives the main window its own back.
#[test]
fn a_panic_gives_the_main_window_its_message_back() {
    let (a, _) = app("given-panic");
    let mut a = MailApp::new(a.session, Box::new(NullBackend), Box::new(Panics));
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let (own, read) = (a.session.list[0].key.clone(), a.session.list[1].key.clone());
    a.run("message.popOut", json!({"key": own.to_id()}));
    a.run("list.open", json!({"key": read.to_id()}));
    let link = Action::InWindow(own.clone(), Box::new(Action::OpenUrl("https://studio.example/".into())));
    let acted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.act(link)));
    assert!(acted.is_err());
    a.frame_part_ended(&ctx, crate::FramePart::Logic, acted);
    let stays = |a: &MailApp| {
        assert!(a.session.window_acted_on().is_none());
        assert_eq!(a.session.reading.as_ref().map(|r| &r.key), Some(&read));
        assert_eq!(a.session.selection, std::slice::from_ref(&read));
    };
    stays(&a);
    // Drawn in its place.
    let w = a.session.windows.first().cloned().unwrap();
    a.ui.read_aside = Some(a.session.reading.replace(w));
    a.frame_part_ended(&ctx, crate::FramePart::Ui, Err(Box::new("drawing panicked")));
    stays(&a);
    a.run("mail.delete", json!({}));
    assert!(a.session.summary(&own).is_some() && a.session.summary(&read).is_none(), "the main window's is the one deleted");
}

/// The invitation's message replaced by a copy, or gone, while its dialog is open: the dialog
/// goes on with the copy, or with the calendar's meeting.
#[test]
fn an_invitations_dialog_follows_its_message() {
    let key = |uid| MessageKey { account: "sample".into(), folder: "INBOX".into(), validity: 1, uid };
    let form = crate::pim_dialogs::PassForm::new(crate::pim_dialogs::Passing::Forward, Some("sample"), "uid", "Sound mix", None);
    let mut d = Dialog::PassMeeting(form.from_message(&key(1)));
    for (now, is) in [(Some(key(2)), Some(key(2))), (None, None)] {
        let at = key(if now.is_some() { 1 } else { 2 });
        assert!(d.follows(&[(at, now)].into_iter().collect()));
        assert!(matches!(&d, Dialog::PassMeeting(f) if f.message == is), "{d:?}");
    }
}
