//! A contact's picture on Exchange: read into the card, kept when the contact is changed here,
//! sent with a contact made here, and not asked for again while the contact hasn't changed.

use mailcraft_model::pim::{Pim, StoredCard};
use mailcraft_model::vcard::{Card, Typed};

use super::*;

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0xFF, 0xD9];

fn mailbox(picture: Option<&[u8]>) -> (Data, String) {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    let contacts = d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    for (id, name, mail) in [("K1", "Ana", "ana@contoso.example"), ("K2", "Ben", "ben@contoso.example")] {
        let c = parse(&format!(
            "<t:Contact><t:DisplayName>{name}</t:DisplayName><t:EmailAddresses><t:Entry Key=\"EmailAddress1\">{mail}</t:Entry></t:EmailAddresses></t:Contact>"
        ));
        d.pim.push(PimItem::new(id, contacts.clone(), c.kids[0].clone()));
    }
    if let Some(p) = picture {
        d.contact_picture("K1", p);
    }
    (d, contacts)
}

fn client(server: &Server) -> crate::ews::Client {
    crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap()
}

fn asked(server: &Server, op: &str) -> usize {
    server.data.lock().unwrap().calls.iter().filter(|c| *c == op).count()
}

fn picture_of(sync: &mailcraft_model::pim::DavSync, name: &str) -> Option<Vec<u8>> {
    let k = sync.cards.iter().find(|k| k.card.name == name)?;
    mailcraft_mime::vcard_photo(&k.card.extra)
}

/// The picture of a contact that has one is in its card; one that has none has none. Read again
/// with the contact as it was, it isn't asked for again, and is still there.
#[test]
fn a_contacts_picture_is_read_and_not_asked_for_again() {
    let (d, _) = mailbox(Some(JPEG));
    let server = serve(d);
    let c = client(&server);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert_eq!(picture_of(&first, "Ana").as_deref(), Some(JPEG));
    assert_eq!(picture_of(&first, "Ben"), None);
    assert_eq!(asked(&server, "GetAttachment"), 1, "only the contact with a picture");
    // What the first pass kept is what the next starts from.
    let pim = Pim { cards: first.cards.clone(), ..Default::default() };
    let second = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert_eq!(picture_of(&second, "Ana").as_deref(), Some(JPEG), "kept");
    assert_eq!(asked(&server, "GetAttachment"), 1, "not asked for again");
}

/// A contact changed here is made again: its picture goes with it, and is on the server after.
#[test]
fn a_changed_contact_keeps_its_picture_on_the_server() {
    let (d, contacts) = mailbox(Some(JPEG));
    let server = serve(d);
    let c = client(&server);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let mut ana: StoredCard = first.cards.iter().find(|k| k.card.name == "Ana").cloned().unwrap();
    ana.card.title = "Editor".into();
    ana.dirty = true;
    let pim = Pim { cards: vec![ana], ..Default::default() };
    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let d = server.data.lock().unwrap();
    let made: Vec<&PimItem> = d.pim.iter().filter(|p| p.folder == contacts && p.el.text_of("JobTitle") == Some("Editor")).collect();
    assert_eq!(made.len(), 1, "made again once");
    assert_eq!(made[0].el.text_of("HasPicture"), Some("true"), "and says it has a picture");
    let file = d.attachments.iter().find(|a| a.photo && made[0].el.kids.iter().any(|k| k.name == "Attachments" && xml(k).contains(&a.id)));
    assert_eq!(file.map(|f| (f.name.as_str(), f.bytes.as_slice())), Some(("ContactPicture.jpg", JPEG)));
}

/// A contact made here with a picture (chosen in its form) is sent with it; one with none, or with
/// a picture that isn't one, has no file attached.
#[test]
fn a_new_contacts_picture_is_sent_and_a_missing_one_is_not() {
    let (d, _) = mailbox(None);
    let server = serve(d);
    let c = client(&server);
    let mut with = Card {
        uid: "n1".into(),
        name: "Cleo".into(),
        emails: vec![Typed { value: "cleo@contoso.example".into(), kind: String::new() }],
        ..Default::default()
    };
    with.set_photo(Some(("jpeg", JPEG)));
    let mut not_a_picture = Card { uid: "n2".into(), name: "Dan".into(), ..Default::default() };
    not_a_picture.set_photo(Some(("jpeg", b"not a picture")));
    let plain = Card { uid: "n3".into(), name: "Eve".into(), ..Default::default() };
    let pim = Pim {
        cards: [with, not_a_picture, plain]
            .into_iter()
            .map(|card| StoredCard { book: mailcraft_model::pim::LOCAL.into(), card, dirty: true, ..Default::default() })
            .collect(),
        ..Default::default()
    };
    // Cards of this computer's own address book aren't sent; those of Exchange's book are.
    let pim = Pim {
        cards: pim
            .cards
            .into_iter()
            .map(|mut k| {
                k.book = crate::ews_pim::CONTACTS.into();
                k.href = format!("contact:{}", k.card.uid);
                k
            })
            .collect(),
        ..Default::default()
    };
    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_000).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let d = server.data.lock().unwrap();
    assert_eq!(d.attachments.len(), 1, "only Cleo's picture is sent");
    assert_eq!(d.attachments.first().map(|a| a.bytes.as_slice()), Some(JPEG));
    // The etag kept is the one the server gave once the file was attached.
    let cleo = sync.pushed_cards.iter().find(|k| k.card.name == "Cleo").unwrap();
    assert_eq!(cleo.etag, "ck-attached");
}

/// The organisation's shared contacts (a public folder's) show their pictures too, and aren't
/// asked for them again while they're as they were.
#[test]
fn a_public_contacts_picture_is_read_and_not_asked_for_again() {
    let mut d =
        Data { pf_mailbox: Some("PFContent@contoso.example".into()), pf_hierarchy: Some("PFHierarchy@contoso.example".into()), ..Default::default() };
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    let root = d.folder("IPM_SUBTREE", None, Some("publicfoldersroot"), "IPF.Note");
    let shared = d.folder("Company contacts", Some(&root), None, "IPF.Contact");
    for (id, name, mail) in [("PC1", "Front desk", "desk@contoso.example"), ("PC2", "Security", "security@contoso.example")] {
        let c = parse(&format!(
            "<t:Contact><t:DisplayName>{name}</t:DisplayName><t:EmailAddresses><t:Entry Key=\"EmailAddress1\">{mail}</t:Entry></t:EmailAddresses></t:Contact>"
        ));
        d.pim.push(PimItem::new(id, shared.clone(), c.kids[0].clone()));
    }
    d.contact_picture("PC1", JPEG);
    let server = serve(d);
    let c = client(&server);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert_eq!(picture_of(&first, "Front desk").as_deref(), Some(JPEG));
    assert_eq!(picture_of(&first, "Security"), None);
    assert_eq!(asked(&server, "GetAttachment"), 1);
    let pim = Pim { cards: first.cards.clone(), ..Default::default() };
    let second = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert_eq!(picture_of(&second, "Front desk").as_deref(), Some(JPEG), "kept");
    assert_eq!(asked(&server, "GetAttachment"), 1, "not asked for again");
}

/// A changed contact's picture the card couldn't have (too big to be read here, or not a picture
/// of a kind a card keeps) is put back as it was when the contact is made again: it was lost on
/// the server. One read here and removed from the card stays removed.
#[test]
fn a_picture_not_read_here_stays_on_the_server() {
    let mut big = JPEG.to_vec();
    big.resize(crate::ews::MAX_PHOTO + 1000, 0);
    for picture in [big.as_slice(), b"not a picture".as_slice()] {
        let (d, contacts) = mailbox(Some(picture));
        let server = serve(d);
        let c = client(&server);
        let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
        assert_eq!(picture_of(&first, "Ana"), None, "not read");
        let mut ana: StoredCard = first.cards.iter().find(|k| k.card.name == "Ana").cloned().unwrap();
        ana.card.title = "Editor".into();
        ana.dirty = true;
        let sync = crate::ews_pim::sync(&c, &Pim { cards: vec![ana], ..Default::default() }, 1_792_000_100).unwrap();
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        let d = server.data.lock().unwrap();
        let made: Vec<&PimItem> = d.pim.iter().filter(|p| p.folder == contacts && p.el.text_of("JobTitle") == Some("Editor")).collect();
        assert_eq!(made.len(), 1);
        let file = d.attachments.iter().find(|a| a.photo && made[0].el.kids.iter().any(|k| k.name == "Attachments" && xml(k).contains(&a.id)));
        assert_eq!(file.map(|f| f.bytes.as_slice()), Some(picture), "kept, as it was");
    }

    // Removed here: not put back.
    let (d, contacts) = mailbox(Some(JPEG));
    let server = serve(d);
    let c = client(&server);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let mut ana: StoredCard = first.cards.iter().find(|k| k.card.name == "Ana").cloned().unwrap();
    ana.card.set_photo(None);
    ana.card.extra.push(mailcraft_model::pim::PICTURE_REMOVED.into());
    ana.card.title = "Editor".into();
    ana.dirty = true;
    let sync = crate::ews_pim::sync(&c, &Pim { cards: vec![ana], ..Default::default() }, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let d = server.data.lock().unwrap();
    let made: Vec<&PimItem> = d.pim.iter().filter(|p| p.folder == contacts && p.el.text_of("JobTitle") == Some("Editor")).collect();
    assert_eq!(made.len(), 1);
    assert!(!made[0].el.kids.iter().any(|k| k.name == "Attachments" && !k.kids.is_empty()), "no picture");
}

/// The first read of a picture refused: the card says the contact has one on the server, and a
/// change made here keeps it there (it was taken for one removed here, and lost).
#[test]
fn a_picture_not_read_this_time_stays_on_the_server() {
    let (mut d, contacts) = mailbox(Some(JPEG));
    d.refuse_get_attachment = true;
    let server = serve(d);
    let c = client(&server);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let mut ana: StoredCard = first.cards.iter().find(|k| k.card.name == "Ana").cloned().unwrap();
    assert_eq!(picture_of(&first, "Ana"), None, "not read");
    assert!(ana.card.extra.iter().any(|l| l == mailcraft_model::pim::PICTURE_ON_SERVER));
    server.data.lock().unwrap().refuse_get_attachment = false;
    ana.card.title = "Editor".into();
    ana.dirty = true;
    let sync = crate::ews_pim::sync(&c, &Pim { cards: vec![ana], ..Default::default() }, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let d = server.data.lock().unwrap();
    let made: Vec<&PimItem> = d.pim.iter().filter(|p| p.folder == contacts && p.el.text_of("JobTitle") == Some("Editor")).collect();
    assert_eq!(made.len(), 1);
    let file = d.attachments.iter().find(|a| a.photo && made[0].el.kids.iter().any(|k| k.name == "Attachments" && xml(k).contains(&a.id)));
    assert_eq!(file.map(|f| f.bytes.as_slice()), Some(JPEG), "kept");
}

/// A contact made again whose picture can't be read off the server, or can't be attached to the
/// new one, isn't changed: the old one stays with its picture, the card waits to be sent again,
/// and the error is said. The new one was made without its picture, and the card taken as sent.
#[test]
fn a_contact_whose_picture_cant_go_with_it_stays_as_it_was() {
    for refuse_get in [true, false] {
        let (d, contacts) = mailbox(Some(JPEG));
        let server = serve(d);
        let c = client(&server);
        let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
        let mut ana: StoredCard = first.cards.iter().find(|k| k.card.name == "Ana").cloned().unwrap();
        if refuse_get {
            // Its picture on the server only (as one too big to be read here).
            ana.card.set_photo(None);
            ana.card.extra.push(mailcraft_model::pim::PICTURE_ON_SERVER.into());
        }
        ana.card.title = "Editor".into();
        ana.dirty = true;
        {
            let mut d = server.data.lock().unwrap();
            d.refuse_get_attachment = refuse_get;
            d.refuse_create_attachment = !refuse_get;
        }
        let sync = crate::ews_pim::sync(&c, &Pim { cards: vec![ana], ..Default::default() }, 1_792_000_100).unwrap();
        assert!(sync.errors.iter().any(|e| e.contains("its picture")), "{:?}", sync.errors);
        assert!(sync.pushed_cards.is_empty(), "not taken as sent");
        let d = server.data.lock().unwrap();
        let ana: Vec<&PimItem> = d.pim.iter().filter(|p| p.folder == contacts && p.el.text_of("DisplayName") == Some("Ana")).collect();
        assert_eq!(ana.len(), 1, "the old one, alone");
        assert_eq!(ana[0].id, "K1");
        assert_eq!(ana[0].el.text_of("HasPicture"), Some("true"));
    }
}

/// A picture of the largest size read here is read: its base64's padding isn't counted as bytes.
#[test]
fn a_picture_of_the_largest_size_is_read() {
    let mut largest = JPEG.to_vec();
    largest.resize(crate::ews::MAX_PHOTO, 0);
    let (d, _) = mailbox(Some(&largest));
    let server = serve(d);
    let first = crate::ews_pim::sync(&client(&server), &Pim::default(), 1_792_000_000).unwrap();
    assert_eq!(picture_of(&first, "Ana").map(|p| p.len()), Some(crate::ews::MAX_PHOTO));
}

/// Ana, her picture on the server only (as one too big to be read here), changed here: her card
/// as the first sync read it, made dirty.
fn ana_changed(server: &Server) -> StoredCard {
    let first = crate::ews_pim::sync(&client(server), &Pim::default(), 1_792_000_000).unwrap();
    let mut ana: StoredCard = first.cards.iter().find(|k| k.card.name == "Ana").cloned().unwrap();
    ana.card.set_photo(None);
    ana.card.extra.push(mailcraft_model::pim::PICTURE_ON_SERVER.into());
    ana.card.title = "Editor".into();
    ana.dirty = true;
    ana
}

/// The contacts named Ana in the Contacts folder, and whether each has its picture.
fn anas(server: &Server, contacts: &str) -> Vec<(String, bool)> {
    let d = server.data.lock().unwrap();
    d.pim
        .iter()
        .filter(|p| p.folder == contacts && p.el.text_of("DisplayName") == Some("Ana"))
        .map(|p| {
            let has = d
                .attachments
                .iter()
                .any(|a| a.photo && a.bytes == JPEG && p.el.kids.iter().any(|k| k.name == "Attachments" && xml(k).contains(&a.id)));
            (p.id.clone(), has)
        })
        .collect()
}

/// The picture's file not found while it's read to be put back (changed meanwhile): that isn't
/// "no picture", and the contact isn't made again without it.
#[test]
fn a_picture_not_found_while_its_read_isnt_taken_for_none() {
    let (d, contacts) = mailbox(Some(JPEG));
    let server = serve(d);
    let ana = ana_changed(&server);
    server.data.lock().unwrap().attachments.clear();
    let sync = crate::ews_pim::sync(&client(&server), &Pim { cards: vec![ana], ..Default::default() }, 1_792_000_100).unwrap();
    assert!(sync.errors.iter().any(|e| e.contains("its picture")), "{:?}", sync.errors);
    assert!(sync.pushed_cards.is_empty());
    let left: Vec<String> = anas(&server, &contacts).into_iter().map(|(id, _)| id).collect();
    assert_eq!(left, ["K1"], "the old one, as it was");
}

/// The old contact's deletion: refused, the new one is taken away and the old one stays; refused
/// and the new one can't be taken away either, the new one is the card's (no other is made at the
/// next sync) and both stay, each with the picture. Its answer lost, the old one is asked about:
/// gone (it was done), the new one stays, with the picture; still there (it wasn't), the new one
/// is taken away, as when refused, so no copy is left.
#[test]
fn a_contact_made_again_is_taken_back_only_when_the_old_one_surely_stays() {
    for (refused, cut) in [(1, false), (2, false), (0, true), (0, false), (1, true)] {
        let (d, contacts) = mailbox(Some(JPEG));
        let server = serve(d);
        let ana = ana_changed(&server);
        {
            let mut d = server.data.lock().unwrap();
            d.refuse_deletes = refused;
            if cut && refused == 1 {
                // Refused, then the new one's deletion done and its answer cut off: asked, gone.
                d.cut_answers.push("DeleteItem:HardDelete".into());
            } else if cut {
                d.cut_answers.push("DeleteItem".into());
            } else if refused == 0 {
                // Dropped, not done: the old one is still there, as asked once the answer is lost.
                d.dropped.push("DeleteItem".into());
            }
        }
        let sync = crate::ews_pim::sync(&client(&server), &Pim { cards: vec![ana], ..Default::default() }, 1_792_000_100).unwrap();
        let left = anas(&server, &contacts);
        assert!(left.iter().all(|(_, has)| *has), "every one with its picture: {left:?}");
        match (refused, cut) {
            (1, true) => {
                assert_eq!(left.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["K1"], "{:?}", sync.errors);
                assert!(sync.pushed_cards.is_empty(), "the new one is gone: not the card's");
            }
            (1, _) => {
                assert_eq!(left.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["K1"], "{:?}", sync.errors);
                assert!(sync.pushed_cards.is_empty());
            }
            (2, _) => {
                assert_eq!(left.len(), 2, "{:?}", sync.errors);
                assert_eq!(sync.pushed_cards.len(), 1, "the new one is the card's");
                assert!(sync.errors.iter().any(|e| e.contains("twice")), "{:?}", sync.errors);
            }
            (_, true) => {
                assert_eq!(left.len(), 1, "{:?}", sync.errors);
                assert_ne!(left[0].0, "K1", "the new one stays");
                assert_eq!(sync.pushed_cards.len(), 1);
            }
            _ => {
                assert_eq!(left.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["K1"], "the old one alone: {:?}", sync.errors);
                assert!(sync.pushed_cards.is_empty(), "sent again at the next sync");
            }
        }
    }
}

/// A contact made here with a picture (no contact on the server yet) has it attached.
#[test]
fn a_contact_made_here_has_its_picture() {
    let (d, contacts) = mailbox(None);
    let server = serve(d);
    let mut card = Card { uid: "n1".into(), name: "Cleo".into(), ..Default::default() };
    card.set_photo(Some(("jpeg", JPEG)));
    let made = StoredCard { book: crate::ews_pim::CONTACTS.into(), card, dirty: true, ..Default::default() };
    let sync = crate::ews_pim::sync(&client(&server), &Pim { cards: vec![made], ..Default::default() }, 1_792_000_000).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let d = server.data.lock().unwrap();
    let cleo = d.pim.iter().find(|p| p.folder == contacts && p.el.text_of("DisplayName") == Some("Cleo")).unwrap();
    let file = d.attachments.iter().find(|a| a.photo && cleo.el.kids.iter().any(|k| k.name == "Attachments" && xml(k).contains(&a.id)));
    assert_eq!(file.map(|f| f.bytes.as_slice()), Some(JPEG));
}

/// A picture changed on the server, the contact's change key with it, is read again; one taken
/// off isn't shown from what was kept.
#[test]
fn a_picture_changed_on_the_server_is_read_again() {
    let (d, _) = mailbox(Some(JPEG));
    let server = serve(d);
    let c = client(&server);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let other: &[u8] = b"\x89PNG another";
    {
        let mut d = server.data.lock().unwrap();
        d.attachments.clear();
        for p in d.pim.iter_mut().filter(|p| p.id == "K1") {
            p.el.kids.retain(|k| k.name != "Attachments" && k.name != "HasPicture");
        }
        d.contact_picture("K1", other);
        d.change_keys.push(("K1".into(), "ck-2".into()));
    }
    let second = crate::ews_pim::sync(&c, &Pim { cards: first.cards.clone(), ..Default::default() }, 1_792_000_100).unwrap();
    assert_eq!(picture_of(&second, "Ana").as_deref(), Some(other), "read again");
    {
        let mut d = server.data.lock().unwrap();
        d.attachments.clear();
        for p in d.pim.iter_mut().filter(|p| p.id == "K1") {
            p.el.kids.retain(|k| k.name != "Attachments" && k.name != "HasPicture");
        }
    }
    let third = crate::ews_pim::sync(&c, &Pim { cards: second.cards.clone(), ..Default::default() }, 1_792_000_200).unwrap();
    assert_eq!(picture_of(&third, "Ana"), None, "taken off on the server");
}

/// A picture read that a card can't keep (not a picture of a kind it keeps) isn't asked for again
/// while the contact is as it was, so it doesn't hold up the others; changed, it's asked again.
#[test]
fn an_unreadable_picture_isnt_asked_for_again() {
    let (d, _) = mailbox(Some(b"not a picture"));
    let server = serve(d);
    let c = client(&server);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let ana = first.cards.iter().find(|k| k.card.name == "Ana").unwrap();
    assert!(ana.card.extra.iter().any(|l| l == mailcraft_model::pim::PICTURE_UNREADABLE));
    assert_eq!(asked(&server, "GetAttachment"), 1);
    let second = crate::ews_pim::sync(&c, &Pim { cards: first.cards.clone(), ..Default::default() }, 1_792_000_100).unwrap();
    assert_eq!(asked(&server, "GetAttachment"), 1, "not asked for again");
    let ana = second.cards.iter().find(|k| k.card.name == "Ana").unwrap();
    assert!(ana.card.extra.iter().any(|l| l == mailcraft_model::pim::PICTURE_UNREADABLE), "still said");
    server.data.lock().unwrap().change_keys.push(("K1".into(), "ck-2".into()));
    crate::ews_pim::sync(&c, &Pim { cards: second.cards.clone(), ..Default::default() }, 1_792_000_200).unwrap();
    assert_eq!(asked(&server, "GetAttachment"), 2, "changed: asked again");
}

/// A contact changed here before its picture was known of (its card from a MailCraft that read
/// none, or the picture added on the server since): the picture is kept. It was lost on the server.
#[test]
fn a_picture_not_known_of_here_stays_on_the_server() {
    let (d, contacts) = mailbox(Some(JPEG));
    let server = serve(d);
    let first = crate::ews_pim::sync(&client(&server), &Pim::default(), 1_792_000_000).unwrap();
    let mut ana: StoredCard = first.cards.iter().find(|k| k.card.name == "Ana").cloned().unwrap();
    ana.card.extra.clear();
    ana.card.title = "Editor".into();
    ana.dirty = true;
    let sync = crate::ews_pim::sync(&client(&server), &Pim { cards: vec![ana], ..Default::default() }, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let left = anas(&server, &contacts);
    assert!(left.len() == 1 && left[0].0 != "K1" && left[0].1, "made again, with its picture: {left:?}");
}

/// The connection lost each time a picture is asked for: the contacts come all the same, and the
/// rest of the pass, the picture said to be on the server and read at a later pass. The whole pass
/// failed, at each sync, so calendars, contacts, notes and tasks stayed as they were for good.
#[test]
fn a_picture_that_loses_the_connection_doesnt_hold_up_the_contacts() {
    let (mut d, _) = mailbox(Some(JPEG));
    d.folder("Tasks", None, Some("tasks"), "IPF.Task");
    d.dropped = vec!["GetAttachment".into(); 4];
    // Enough for a few requests, so one lost isn't the end of it.
    let contacts = d.folders.iter().find(|f| f.name == "Contacts").unwrap().id.clone();
    for i in 0..30 {
        let id = format!("M{i}");
        let c = parse(&format!("<t:Contact><t:DisplayName>More {i}</t:DisplayName></t:Contact>"));
        d.pim.push(PimItem::new(&id, contacts.clone(), c.kids[0].clone()));
        d.contact_picture(&id, JPEG);
    }
    let server = serve(d);
    let c = client(&server);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert_eq!(first.cards.len(), 32);
    assert!(first.synced_books.iter().any(|b| b == crate::ews_pim::CONTACTS) && first.tasks.is_some(), "the rest of the pass too");
    let ana = first.cards.iter().find(|k| k.card.name == "Ana").unwrap();
    assert!(ana.card.extra.iter().any(|l| l == mailcraft_model::pim::PICTURE_ON_SERVER));
    // Not asked on and on: two in a row lost are enough for one pass.
    assert_eq!(server.data.lock().unwrap().dropped.len(), 2);
    server.data.lock().unwrap().dropped.truncate(1);
    // One lost alone: the others are read.
    let second = crate::ews_pim::sync(&c, &Pim { cards: first.cards.clone(), ..Default::default() }, 1_792_000_100).unwrap();
    let read = |s: &mailcraft_model::pim::DavSync| s.cards.iter().filter(|k| mailcraft_mime::vcard_photo(&k.card.extra).is_some()).count();
    assert_eq!(read(&second), 31 - 8);
    let third = crate::ews_pim::sync(&c, &Pim { cards: second.cards.clone(), ..Default::default() }, 1_792_000_200).unwrap();
    assert_eq!(read(&third), 31);
}

/// A server that lists a contact's files only when asked for them, and says of none that it's the
/// picture (grommunio): it's known by the name Outlook gives it, so it's shown, and kept when the
/// contact is changed. Another file isn't taken for it.
#[test]
fn a_picture_is_known_by_its_name_where_the_server_doesnt_say() {
    let (mut d, contacts) = mailbox(Some(JPEG));
    d.plain_attachments = true;
    d.contact_picture("K2", JPEG);
    for k in d.pim.iter_mut().filter(|p| p.id == "K2").flat_map(|p| p.el.kids.iter_mut()).filter(|k| k.name == "Attachments") {
        k.kids[0].kids.iter_mut().filter(|n| n.name == "Name").for_each(|n| n.text = "Invoice.jpg".into());
    }
    let server = serve(d);
    let c = client(&server);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert_eq!((picture_of(&first, "Ana").as_deref(), picture_of(&first, "Ben")), (Some(JPEG), None));
    let mut ana: StoredCard = first.cards.iter().find(|k| k.card.name == "Ana").cloned().unwrap();
    ana.card.extra.clear();
    ana.card.title = "Editor".into();
    ana.dirty = true;
    let sync = crate::ews_pim::sync(&c, &Pim { cards: vec![ana], ..Default::default() }, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let left = anas(&server, &contacts);
    assert!(left.len() == 1 && left[0].0 != "K1" && left[0].1, "{left:?}");
}

/// The contacts read again in the same pass (Send / Receive asked, or one changed, meanwhile):
/// the pictures the pass has read already are put back, not all downloaded again.
#[test]
fn contacts_read_again_in_a_pass_keep_the_pictures_it_read() {
    let (d, _) = mailbox(Some(JPEG));
    let server = serve(d);
    let c = client(&server);
    let mut pass = crate::ews_pim::Pass::new(1_792_000_000);
    let mut asked_again = false;
    let sync = loop {
        if let Some(done) = pass.step(&c, &Pim::default()).unwrap() {
            break done;
        }
        if !asked_again && asked(&server, "GetAttachment") == 1 {
            asked_again = true;
            assert!(pass.again(&[crate::ews::PimFolder::Contacts]).is_empty());
        }
    };
    assert!(asked_again);
    assert_eq!(picture_of(&sync, "Ana").as_deref(), Some(JPEG));
    assert_eq!(asked(&server, "GetAttachment"), 1, "not downloaded again");
}

/// The connection lost for good part-way through a contact made again, with its picture: which
/// copy is left over is kept, and deleted at the next sync, so there's one contact then. Lost as
/// the old one was deleted, two stayed for good; lost as the picture was attached, the new one
/// stayed beside the one made at the next sync.
#[test]
fn a_contact_made_again_as_the_connection_is_lost_isnt_there_twice() {
    for lost in ["DeleteItem", "CreateAttachment"] {
        let (d, contacts) = mailbox(Some(JPEG));
        let server = serve(d);
        let mut pim = Pim { cards: vec![ana_changed(&server)], ..Default::default() };
        server.data.lock().unwrap().lost_at = Some(lost.into());
        let mut pass = crate::ews_pim::Pass::new(1_792_000_100);
        let c = client(&server);
        assert!(pass.step(&c, &pim).unwrap().is_none());
        // The rest of the pass fails: what it sent is told before.
        let sent = pass.sent().unwrap_or_default();
        assert!(pass.step(&c, &pim).is_err(), "{lost}: the connection is lost");
        assert_eq!(anas(&server, &contacts).len(), 2, "{lost}");
        // As the engine takes it in (`apply_dav`).
        for x in &sent.pushed_cards {
            pim.cards = vec![x.clone()];
        }
        pim.deleted.extend(sent.left_behind.iter().map(|h| mailcraft_model::pim::Tombstone { href: h.clone(), ..Default::default() }));
        server.data.lock().unwrap().lost_at = None;
        let next = crate::ews_pim::sync(&client(&server), &pim, 1_792_000_200).unwrap();
        assert!(next.errors.is_empty(), "{lost}: {:?}", next.errors);
        let left = anas(&server, &contacts);
        assert!(left.len() == 1 && left[0].1, "{lost}: {left:?}");
        assert_eq!(next.cards.iter().filter(|k| k.card.name == "Ana" && k.card.title == "Editor").count(), 1, "{lost}");
    }
}
