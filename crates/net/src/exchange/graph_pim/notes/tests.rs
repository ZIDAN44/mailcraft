//! Outlook's sticky notes through Microsoft Graph (issue #600).

use mailcraft_model::pim::Tombstone;
use mailcraft_model::zone::Zone;

use super::*;
use crate::fake_graph::{Data, Server, TOKEN, serve};

fn server(f: impl FnOnce(&mut Data)) -> (Server, crate::graph::Client) {
    let mut d = Data::default();
    d.notes = Some(Vec::new());
    d.folder("Inbox", None, Some("inbox"));
    f(&mut d);
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    (server, c)
}

fn sync(c: &crate::graph::Client, notes: Vec<StoredNote>) -> DavSync {
    crate::graph_pim::sync(c, &Pim { notes, ..Default::default() }, 1_792_000_000, Zone::UTC).unwrap()
}

fn written(text: &str) -> StoredNote {
    StoredNote { note: Note { uid: "n-1".into(), text: text.into(), color: 1, ..Default::default() }, dirty: true, ..Default::default() }
}

/// The mailbox's notes come in, their lines and colours as they are, more than a page of them.
#[test]
fn the_mailbox_s_notes_are_read() {
    let (_server, c) = server(|d| {
        d.note(
            "<html><head><style>p{margin:0}</style></head><body><div><p>Call Ana</p><p></p><p>about the <b>mix</b></p></div></body></html>",
            Some(2),
        );
        d.note("<p>Milk</p>", None);
        d.note("<p>Paper</p>", Some(0));
    });
    let sync = sync(&c, Vec::new());
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let notes = sync.notes.unwrap();
    let read: Vec<(&str, u8)> = notes.iter().map(|n| (n.note.text.as_str(), n.note.color)).collect();
    assert_eq!(read, [("Call Ana\n\nabout the mix", 2), ("Milk", NOTE_YELLOW), ("Paper", 0)]);
    assert!(notes.iter().all(|n| n.href.starts_with("note:") && n.note.modified > 0 && !n.dirty));
}

/// One made here goes there as a note; changed, a new one takes its place with its pictures;
/// deleted, it's gone.
#[test]
fn a_note_made_changed_and_deleted_here_is_there() {
    let (server, c) = server(|_| {});
    let first = sync(&c, vec![written("Buy paper\n\n170 gsm  <white>")]);
    assert!(first.errors.is_empty(), "{:?}", first.errors);
    let [made] = first.pushed_notes.as_slice() else { panic!("{:?}", first.pushed_notes) };
    let read = first.notes.unwrap();
    assert_eq!(
        read.iter().map(|n| (n.href.clone(), n.note.text.clone(), n.note.color)).collect::<Vec<_>>(),
        [(made.href.clone(), "Buy paper\n\n170 gsm  <white>".to_string(), 1)]
    );
    let picture = json!({
        "@odata.type": "#microsoft.graph.fileAttachment", "name": "a.png", "contentType": "image/png",
        "contentId": "a", "isInline": false, "contentBytes": "iVBORw==",
    });
    server.data.lock().unwrap().notes.as_mut().unwrap()[0]["attachments"] = json!([picture]);

    let mut changed = StoredNote { dirty: true, ..made.clone() };
    changed.note.text = "Buy paper\n200 gsm".into();
    let second = sync(&c, vec![changed]);
    assert!(second.errors.is_empty() && second.left_behind.is_empty(), "{second:?}");
    let [now] = second.pushed_notes.as_slice() else { panic!("{:?}", second.pushed_notes) };
    assert_eq!(second.notes.unwrap().iter().map(|n| n.note.text.clone()).collect::<Vec<_>>(), ["Buy paper\n200 gsm"], "once");
    assert_eq!(server.data.lock().unwrap().notes.as_ref().unwrap()[0]["attachments"], json!([picture]), "its picture with it");

    let gone = Pim { deleted: vec![Tombstone { href: now.href.clone(), ..Default::default() }], ..Default::default() };
    let third = crate::graph_pim::sync(&c, &gone, 1_792_000_000, Zone::UTC).unwrap();
    assert_eq!((third.deleted.as_slice(), third.notes.unwrap().len()), (std::slice::from_ref(&now.href), 0));
    assert!(server.data.lock().unwrap().violations.is_empty());
}

/// Whatever fails, a note's text and pictures are somewhere, and nothing is there twice for good.
#[test]
fn a_change_that_fails_loses_nothing() {
    let picture = json!({"name": "a.png", "contentType": "image/png", "contentBytes": "iVBORw=="});
    let there = |server: &Server| server.data.lock().unwrap().notes.clone().unwrap();
    // Its picture isn't taken: the note there stays as it was, and the change waits.
    let (server, c) = server(|d| {
        d.note("<p>Old</p>", None);
        d.notes.as_mut().unwrap()[0]["attachments"] = json!([picture]);
        d.notes_take_no_files = 503;
    });
    let href = format!("note:{}", there(&server)[0]["id"].as_str().unwrap());
    let changed = StoredNote { href: href.clone(), ..written("New") };
    let r = sync(&c, vec![changed.clone()]);
    assert!(r.pushed_notes.is_empty() && r.errors.len() == 1, "{r:?}");
    assert_eq!(there(&server).len(), 1, "the new one taken back");
    // The one before can't be deleted yet: it's deleted at the next sync.
    {
        let mut d = server.data.lock().unwrap();
        d.notes_take_no_files = 0;
        d.notes_kept = vec![href.trim_start_matches("note:").to_string()];
    }
    let r = sync(&c, vec![changed]);
    assert_eq!((r.pushed_notes.len(), r.left_behind.as_slice()), (1, std::slice::from_ref(&href)), "{r:?}");
    // One just made that the folder doesn't list yet isn't taken for deleted.
    server.data.lock().unwrap().notes_unlisted = there(&server).iter().filter_map(|n| n["id"].as_str().map(str::to_string)).collect();
    let r = sync(&c, vec![written("Fresh")]);
    assert!(r.notes.unwrap().iter().any(|n| n.note.text == "Fresh"));
}

/// A mailbox that gives no notes: they stay on this computer, nothing is sent and nothing said.
#[test]
fn a_mailbox_without_notes_leaves_them_here() {
    let (server, c) = server(|d| d.notes = None);
    let r = sync(&c, vec![written("Mine")]);
    assert!(r.notes.is_none() && r.pushed_notes.is_empty() && r.errors.is_empty(), "{r:?}");
    assert!(!server.data.lock().unwrap().calls.iter().any(|c| c.starts_with("POST") && c.contains("notes")));
}

/// A note changed in another app and here since it was read: both are kept. One whose colour
/// alone was changed here keeps its bold words and lists there.
#[test]
fn a_note_changed_on_both_sides_is_kept_twice() {
    let page = "<html><body><div><p>Call <b>Ana</b></p><ul><li>mix</li></ul></div></body></html>";
    let (server, c) = server(|d| {
        d.note(page, None);
    });
    let read = sync(&c, Vec::new()).notes.unwrap().remove(0);
    let mut here = StoredNote { dirty: true, ..read };
    here.note.color = 2;
    let r = sync(&c, vec![here]);
    assert!(r.errors.is_empty(), "{r:?}");
    let on_server = |server: &Server| {
        let d = server.data.lock().unwrap();
        d.notes.as_ref().unwrap().iter().map(|n| (n["body"]["content"].as_str().unwrap().to_string(), n["color"].as_u64())).collect::<Vec<_>>()
    };
    assert_eq!(on_server(&server), [(page.to_string(), Some(2))]);

    let mut here = StoredNote { dirty: true, ..r.pushed_notes[0].clone() };
    here.note.text = "Call Ana today".into();
    {
        let mut d = server.data.lock().unwrap();
        let there = &mut d.notes.as_mut().unwrap()[0];
        there["changeKey"] = json!("ck2");
        there["body"]["content"] = json!("<p>Call Ana at noon</p>");
    }
    let r = sync(&c, vec![here]);
    let mut texts: Vec<String> = r.notes.unwrap().iter().map(|n| n.note.text.clone()).collect();
    texts.sort();
    assert_eq!((texts, r.errors.len()), (vec!["Call Ana at noon".to_string(), "Call Ana today".into()], 0));
}

/// A note's file that can't be given to another (too big for one request): the note before stays
/// with it, beside the changed one, and nothing is tried at each sync.
#[test]
fn a_note_with_a_file_too_big_to_carry_stays_beside_the_changed_one() {
    let (server, c) = server(|d| {
        d.note("<p>Old</p>", None);
        d.notes.as_mut().unwrap()[0]["attachments"] = json!([{"name": "a.png", "contentType": "image/png", "contentBytes": "A".repeat(4_000_001)}]);
    });
    let href = format!("note:{}", server.data.lock().unwrap().notes.as_ref().unwrap()[0]["id"].as_str().unwrap());
    let r = sync(&c, vec![StoredNote { href, ..written("New") }]);
    assert_eq!((r.pushed_notes.len(), r.errors.len(), r.left_behind.len(), r.notes.map(|n| n.len())), (1, 0, 0, Some(2)));
}

/// Made there, and the answer that said so lost: it's that one, and no other is made.
#[test]
fn a_note_whose_answer_was_lost_is_there_once() {
    let (server, c) = server(|d| {
        d.note("<p>Old</p>", None);
        d.notes_answer_lost = true;
    });
    let href = format!("note:{}", server.data.lock().unwrap().notes.as_ref().unwrap()[0]["id"].as_str().unwrap());
    let r = sync(&c, vec![StoredNote { href, ..written("New words") }]);
    assert!(r.errors.is_empty() && r.pushed_notes.len() == 1, "{r:?}");
    assert_eq!(r.notes.unwrap().iter().map(|n| n.note.text.clone()).collect::<Vec<_>>(), ["New words"]);
    assert_eq!(server.data.lock().unwrap().notes.as_ref().unwrap().len(), 1);
}
