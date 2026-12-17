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
    ana.card.title = "Editor".into();
    ana.dirty = true;
    let sync = crate::ews_pim::sync(&c, &Pim { cards: vec![ana], ..Default::default() }, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let d = server.data.lock().unwrap();
    let made: Vec<&PimItem> = d.pim.iter().filter(|p| p.folder == contacts && p.el.text_of("JobTitle") == Some("Editor")).collect();
    assert_eq!(made.len(), 1);
    assert!(!made[0].el.kids.iter().any(|k| k.name == "Attachments" && !k.kids.is_empty()), "no picture");
}
