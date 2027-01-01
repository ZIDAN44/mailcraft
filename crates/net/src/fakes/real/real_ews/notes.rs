//! Notes on a real Exchange server (issue #600).

use mailcraft_model::pim::{NOTE_YELLOW, Note, Pim, StoredNote, Tombstone};

/// One Outlook made is read, with its text and colour; one made here is made in the mailbox's
/// Notes folder and read back; changed, it's there once with what it says now; deleted, it's gone.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_notes() {
    let Some((url, user, password)) = super::server() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let c = crate::ews::Client::connect(&url, &user, &password, &user).unwrap();
    let id = std::process::id();
    // As Outlook makes one: no colour said is yellow.
    let title = format!("Outlook's note {id}");
    c.call_one(&format!(
        "<m:CreateItem MessageDisposition=\"SaveOnly\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"notes\"/></m:SavedItemFolderId><m:Items>\
         <t:Message><t:ItemClass>IPM.StickyNote</t:ItemClass><t:Subject>{title}</t:Subject><t:Body BodyType=\"Text\">{title}\r\ntwo tins</t:Body></t:Message>\
         </m:Items></m:CreateItem>"
    ))
    .unwrap();
    let mine = Note { uid: "n-real".into(), text: format!("MailCraft note {id}\nsecond line"), color: 2, ..Default::default() };
    let pim = Pim { notes: vec![StoredNote { note: mine.clone(), dirty: true, ..Default::default() }], ..Default::default() };
    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_000).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let [pushed] = sync.pushed_notes.as_slice() else { panic!("{:?}", sync.pushed_notes) };
    let read = sync.notes.clone().expect("the Notes folder");
    eprintln!("read: {read:?}");
    let theirs = read.iter().find(|n| n.note.text.starts_with(&title)).expect("Outlook's note");
    assert_eq!((theirs.note.text.trim_end(), theirs.note.color), (format!("{title}\ntwo tins").as_str(), NOTE_YELLOW));
    let back = read.iter().find(|n| n.href == pushed.href).expect("the note made here");
    assert_eq!((back.note.text.trim_end(), back.note.color), (mine.text.as_str(), 2));

    let mut changed = back.clone();
    (changed.note.text, changed.note.color, changed.dirty) = (format!("MailCraft note {id}\nchanged"), 1, true);
    let sync = crate::ews_pim::sync(&c, &Pim { notes: vec![changed], ..Default::default() }, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let read = sync.notes.unwrap();
    let now: Vec<_> = read.iter().filter(|n| n.note.text.starts_with(&format!("MailCraft note {id}"))).collect();
    let [now] = now.as_slice() else { panic!("once: {now:?}") };
    assert_eq!((now.note.text.trim_end(), now.note.color), (format!("MailCraft note {id}\nchanged").as_str(), 1));

    let gone = [now.href.clone(), theirs.href.clone()];
    let pim = Pim { deleted: gone.iter().map(|h| Tombstone { href: h.clone(), ..Default::default() }).collect(), ..Default::default() };
    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_200).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert!(sync.notes.unwrap().iter().all(|n| !gone.contains(&n.href)));
}
