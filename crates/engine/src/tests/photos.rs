//! Issue #223: people's photos, a contact's own (its card's `PHOTO`) and their organisation's,
//! asked of an on-premises Exchange account's server as they're shown.

use mailcraft_model::pim::StoredCard;
use mailcraft_model::vcard::{Card, Typed};

use super::*;

/// A tiny picture's bytes, and as base64.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nphoto";
const PNG_B64: &str = "iVBORw0KGgpwaG90bw==";

fn card(uid: &str, email: &str, photo_line: &str) -> StoredCard {
    let card = Card {
        uid: uid.into(),
        name: uid.into(),
        emails: vec![Typed { value: email.into(), ..Default::default() }],
        extra: vec![photo_line.to_string()],
        ..Default::default()
    };
    StoredCard { book: "local".into(), card, ..Default::default() }
}

#[test]
fn a_contacts_own_photo_is_read_from_its_card() {
    let mut s = sample_session("photos-cards");
    let p = s.pim_mut("sample");
    p.cards.push(card("v3", "pat@x.example", &format!("PHOTO;ENCODING=b;TYPE=PNG:{PNG_B64}")));
    p.cards.push(card("v4", "lee@x.example", &format!("item1.PHOTO:data:image/png;base64,{PNG_B64}")));
    // Its comma escaped, as RFC 6350's erratum 3845 writes it, and its semicolon too, as Radicale
    // writes it back (issue #307).
    p.cards.push(card("escaped", "kim@x.example", &format!("PHOTO:data:image/png\\;base64\\,{PNG_B64}")));
    // At a web address: not fetched. Not a picture, or not base64: none.
    p.cards.push(card("web", "web@x.example", "PHOTO;VALUE=uri:https://pics.example/web.jpg"));
    p.cards.push(card("text", "text@x.example", "PHOTO:data:text/plain;base64,aGk="));
    p.cards.push(card("junk", "junk@x.example", "PHOTO;ENCODING=b:@@@"));
    s.pim_revision += 1;
    s.want_photos(&[]);
    assert_eq!(s.photo("PAT@x.example").as_deref(), Some(PNG));
    assert_eq!(s.photo(" lee@x.example ").as_deref(), Some(PNG));
    assert_eq!(s.photo("kim@x.example").as_deref(), Some(PNG));
    for none in ["web@x.example", "text@x.example", "junk@x.example", "nobody@x.example"] {
        assert!(s.photo(none).is_none(), "{none}");
    }
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FetchPhoto { .. })), "no Exchange account: nothing asked");
    // A card's photo taken away: gone once the address book changed.
    s.pim_mut("sample").cards.retain(|c| c.card.uid != "v3");
    s.pim_revision += 1;
    s.want_photos(&[]);
    assert!(s.photo("pat@x.example").is_none());
}

#[test]
fn the_organisations_photo_is_asked_of_exchange_once() {
    let mut s = sample_session("photos-ews");
    let p = json!({"email": "riley@contoso.example", "password": "pw", "username": "CONTOSO\\riley", "ews": "mail.contoso.example"});
    let account = s.run("account.add", &p).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let asked = |s: &mut Session| -> Vec<String> {
        s.take_jobs().into_iter().filter_map(|j| if let Job::FetchPhoto { email, .. } = j { Some(email) } else { None }).collect()
    };
    s.want_photos(&["Ana@Contoso.example".into(), "sam@contoso.example".into(), "not an address".into()]);
    assert_eq!(asked(&mut s), ["ana@contoso.example", "sam@contoso.example"]);
    // Shown again while asked: not asked twice.
    s.want_photos(&["ana@contoso.example".into()]);
    assert!(asked(&mut s).is_empty());
    let rev = s.photos.rev;
    s.apply(Event::Photo { account: account.clone(), email: "ana@contoso.example".into(), photo: Some(PNG.to_vec()), error: None });
    s.apply(Event::Photo { account: account.clone(), email: "sam@contoso.example".into(), photo: None, error: None });
    assert!(s.photos.rev != rev, "the window draws again");
    assert_eq!(s.photo("ana@contoso.example").as_deref(), Some(PNG));
    assert!(s.photo("sam@contoso.example").is_none());
    // Sam has none: not asked again for hours.
    s.want_photos(&["sam@contoso.example".into(), "ana@contoso.example".into()]);
    assert!(asked(&mut s).is_empty());
    s.clock.now += 7 * 3600;
    s.want_photos(&["sam@contoso.example".into()]);
    assert_eq!(asked(&mut s), ["sam@contoso.example"]);
    // A photo nobody asked for isn't kept.
    s.apply(Event::Photo { account: account.clone(), email: "eve@contoso.example".into(), photo: Some(PNG.to_vec()), error: None });
    assert!(s.photo("eve@contoso.example").is_none());
    // Many shown at once: a few asked at a time.
    let many: Vec<String> = (0..50).map(|i| format!("p{i}@contoso.example")).collect();
    s.want_photos(&many);
    assert!(asked(&mut s).len() <= 8);
    // A contact's own photo comes first: the server isn't asked for them.
    s.pim_mut("sample").cards.push(card("zoe", "zoe@contoso.example", &format!("PHOTO;ENCODING=b:{PNG_B64}")));
    s.pim_revision += 1;
    s.apply(Event::Photo { account, email: "p0@contoso.example".into(), photo: None, error: Some("offline".into()) });
    s.want_photos(&["zoe@contoso.example".into()]);
    assert!(!asked(&mut s).contains(&"zoe@contoso.example".to_string()));
    assert_eq!(s.photo("zoe@contoso.example").as_deref(), Some(PNG));
}

/// Issue #307: a contact's picture added, changed and taken away in MailCraft, as `contact.create`
/// and `contact.update` take it (a picture as a `data:` URI; nothing, to take it away), and shown
/// as the person's photo. One `PHOTO` at a time, in the card's own vCard form (3.0's
/// `ENCODING=b`, else a `data:` URI). Not a picture, not base64, or too big: refused, the card as
/// it was.
#[test]
fn a_contacts_picture_is_added_changed_and_taken_away() {
    let mut s = sample_session("photos-edit");
    let shown = |s: &mut Session| {
        s.want_photos(&[]);
        s.photo("pat@x.example").map(|p| p.to_vec())
    };
    let uri = |kind: &str, b64: &str| format!("data:image/{kind};base64,{b64}");
    let made = s.run("contact.create", &json!({"name": "Pat Lee", "emails": ["pat@x.example"], "photo": uri("png", PNG_B64)})).unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    assert_eq!(shown(&mut s).as_deref(), Some(PNG));
    let lines = |s: &Session| -> Vec<String> {
        s.find_person(&uid).unwrap().card.extra.iter().filter(|l| l.to_ascii_uppercase().contains("PHOTO")).cloned().collect()
    };
    // Its comma escaped, as every 4.0 value's (RFC 6350 erratum 3845).
    assert_eq!(lines(&s), [format!("PHOTO:data:image/png;base64\\,{PNG_B64}")]);

    // Changed: the new one in its place, never two.
    let jpeg: &[u8] = b"\xff\xd8\xff\xe0 another";
    let jpeg_b64 = mailcraft_model::base64::encode(jpeg);
    s.run("contact.update", &json!({"uid": uid, "photo": uri("jpeg", &jpeg_b64)})).unwrap();
    assert_eq!(shown(&mut s).as_deref(), Some(jpeg));
    assert_eq!(lines(&s).len(), 1);
    // Taken away, and with it the one an Exchange contact has on the server (not kept then).
    let p = s.pim_mut("sample");
    p.cards.iter_mut().find(|c| c.card.uid == uid).unwrap().card.extra.push(mailcraft_model::pim::PICTURE_ON_SERVER.into());
    s.pim_revision += 1;
    s.run("contact.update", &json!({"uid": uid, "photo": ""})).unwrap();
    assert!(shown(&mut s).is_none() && lines(&s).is_empty());
    assert!(!s.find_person(&uid).unwrap().card.extra.iter().any(|l| l == mailcraft_model::pim::PICTURE_ON_SERVER));

    // A vCard 3.0 card (as Google's CardDAV keeps them) takes 3.0's form.
    let p = s.pim_mut("sample");
    let card = p.cards.iter_mut().find(|c| c.card.uid == uid).unwrap();
    card.card.version = "3.0".into();
    s.pim_revision += 1;
    s.run("contact.update", &json!({"uid": uid, "photo": uri("png", PNG_B64)})).unwrap();
    assert_eq!(lines(&s), [format!("PHOTO;ENCODING=b;TYPE=PNG:{PNG_B64}")]);
    assert_eq!(shown(&mut s).as_deref(), Some(PNG));

    // Refused, and the card left as it was.
    let big = mailcraft_model::base64::encode(&vec![0u8; 600 * 1024]);
    for bad in
        [uri("svg+xml", PNG_B64), "data:text/plain;base64,aGk=".into(), uri("png", "@@@"), uri("png", &big), "https://pics.example/p.jpg".into()]
    {
        let e = s.run("contact.update", &json!({"uid": uid, "photo": bad})).unwrap_err().to_string();
        assert!(e.contains("picture"), "{e}");
    }
    assert_eq!(lines(&s), [format!("PHOTO;ENCODING=b;TYPE=PNG:{PNG_B64}")]);

    // An on-premises Exchange account's contacts keep one (as the file attached to the contact).
    let p = s.pim_mut("sample");
    p.carddav_home = Some("ews".into());
    if let Some(c) = p.cards.iter_mut().find(|c| c.card.uid == uid) {
        c.book = "ews:contacts".into();
    }
    assert!(s.keeps_contact_picture(None, Some(&uid)) && s.keeps_contact_picture(Some("sample"), None));
    // Taken away there, the card says so (the server's is kept otherwise), through another change
    // and a second removal too; a picture chosen again, it doesn't.
    let removed = |s: &Session| s.find_person(&uid).unwrap().card.extra.iter().filter(|l| *l == mailcraft_model::pim::PICTURE_REMOVED).count();
    assert_eq!(removed(&s), 0);
    for change in [json!({"uid": uid, "photo": ""}), json!({"uid": uid, "title": "Editor"}), json!({"uid": uid, "photo": ""})] {
        s.run("contact.update", &change).unwrap();
        assert_eq!(removed(&s), 1, "{change}");
    }
    s.run("contact.update", &json!({"uid": uid, "photo": uri("png", PNG_B64)})).unwrap();
    assert!(removed(&s) == 0 && lines(&s).len() == 1);
    // A Microsoft 365 account's contacts (sent to Graph field by field) don't: refused, rather
    // than shown until the next sync takes it away; taking one away still works.
    assert!(s.keeps_contact_picture(None, Some(&uid)) && s.keeps_contact_picture(Some("sample"), None));
    let p = s.pim_mut("sample");
    p.carddav_home = Some("graph".into());
    if let Some(c) = p.cards.iter_mut().find(|c| c.card.uid == uid) {
        c.book = "contacts".into();
    }
    assert!(!s.keeps_contact_picture(None, Some(&uid)) && !s.keeps_contact_picture(Some("sample"), None));
    let e = s.run("contact.update", &json!({"uid": uid, "photo": uri("png", PNG_B64)})).unwrap_err().to_string();
    assert!(e.contains("Microsoft 365"), "{e}");
    let e = s.run("contact.create", &json!({"name": "Sam", "photo": uri("png", PNG_B64)})).unwrap_err().to_string();
    assert!(e.contains("Microsoft 365"), "{e}");
    s.run("contact.update", &json!({"uid": uid, "photo": ""})).unwrap();
    assert!(lines(&s).is_empty());
}

/// A contact made again on the server as the connection was lost: the copy left there is deleted
/// at the next sync (asked for once, however often it's told), and isn't shown beside it.
#[test]
fn a_contacts_copy_left_on_the_server_is_deleted_and_not_shown() {
    let mut s = sample_session("photos-left-behind");
    let stored = |id: &str, title: &str| {
        let mut k = card(id, "ana@x.example", "X-KEPT:1");
        (k.book, k.href) = ("contacts".into(), format!("contact:{id}"));
        k.card.title = title.into();
        k
    };
    let sync = mailcraft_model::pim::DavSync {
        carddav_home: Some("ews".into()),
        books: Some(vec![mailcraft_model::pim::BookInfo { id: "contacts".into(), name: "Contacts".into(), ..Default::default() }]),
        synced_books: vec!["contacts".into()],
        cards: vec![stored("old", ""), stored("new", "Editor")],
        left_behind: vec!["contact:old".into()],
        ..Default::default()
    };
    for _ in 0..2 {
        s.apply_dav("sample", &sync);
        let p = s.pim_mut("sample");
        let shown: Vec<&str> = p.cards.iter().filter(|k| k.book == "contacts").map(|k| k.card.uid.as_str()).collect();
        assert_eq!(shown, ["new"]);
        assert_eq!(p.deleted.iter().filter(|t| t.href == "contact:old").count(), 1);
    }
    let done =
        mailcraft_model::pim::DavSync { deleted: vec!["contact:old".into()], left_behind: Vec::new(), cards: vec![stored("new", "Editor")], ..sync };
    s.apply_dav("sample", &done);
    assert!(s.pim_mut("sample").deleted.iter().all(|t| t.href != "contact:old"));
}
