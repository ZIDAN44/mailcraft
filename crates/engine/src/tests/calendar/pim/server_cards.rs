//! Engine tests: a contact kept on a server, edited here.

use mailcraft_model::pim::{LOCAL, StoredCard};
use mailcraft_model::vcard;

use super::*;

const SERVER_CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:zoe-server\r\nFN:Dr. Zoe Marie Park Jr.\r\nN:Park;Zoe;Marie;Dr.;Jr.\r\n\
item1.TEL;TYPE=WORK,FAX;PREF=1:+1 555 0100\r\nitem1.X-ABLabel:Studio fax\r\n\
EMAIL;TYPE=INTERNET,WORK;PREF=1:zoe@studio.example\r\nTEL;VALUE=uri;TYPE=cell:tel:+49-151-234\r\nEND:VCARD\r\n";

/// A server's contact saved from the contact form with only its title changed goes back with
/// all of its name and its addresses' and numbers' lines as the server wrote them. The form
/// sends the name shown (which cleared the family and given names) and addresses as text (which
/// dropped their kinds), and the lines' other types, preference and group were never kept.
#[test]
fn a_server_contact_saved_from_the_form_keeps_what_it_had() {
    let mut s = sample_session("server-card");
    let card = vcard::parse(SERVER_CARD).remove(0);
    s.pim.get_mut("sample").unwrap().cards.push(StoredCard { book: LOCAL.into(), card, ..Default::default() });
    let form = json!({
        "uid": "zoe-server",
        "name": "Dr. Zoe Marie Park Jr.",
        "emails": ["zoe@studio.example"],
        "phones": [{"value": "+1 555 0100", "kind": "work"}, {"value": "+49-151-234", "kind": "cell"}],
        "title": "Director",
    });
    s.run("contact.update", &form).unwrap();
    let c = &s.pim["sample"].cards.iter().find(|c| c.card.uid == "zoe-server").unwrap().card;
    assert_eq!(c.title, "Director");
    let out = vcard::write(c);
    for line in [
        "FN:Dr. Zoe Marie Park Jr.",
        "N:Park;Zoe;Marie;Dr.;Jr.",
        "item1.TEL;TYPE=WORK,FAX;PREF=1:+1 555 0100",
        "item1.X-ABLabel:Studio fax",
        "EMAIL;TYPE=INTERNET,WORK;PREF=1:zoe@studio.example",
        "TEL;VALUE=uri;TYPE=cell:tel:+49-151-234",
    ] {
        assert!(out.lines().any(|l| l == line), "{line}:\n{out}");
    }
    // Renamed, the old name's parts go with it.
    s.run("contact.update", &json!({"uid": "zoe-server", "name": "Zoe Park"})).unwrap();
    let c = &s.pim["sample"].cards.iter().find(|c| c.card.uid == "zoe-server").unwrap().card;
    assert!(vcard::write(c).lines().any(|l| l == "N:;;;;"), "{}", vcard::write(c));
}

/// Issue #324: a card with more emails, numbers and addresses than the form had room for (as
/// many as a card is read with), saved from the form, keeps them all: those past the 20th
/// email or number and the 10th address were dropped.
#[test]
fn a_card_with_many_numbers_keeps_them_all() {
    let mut s = sample_session("many-numbers");
    let mut text = "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:many\r\nFN:Many\r\n".to_string();
    for i in 0..30 {
        text.push_str(&format!("EMAIL:m{i}@x.example\r\nTEL;TYPE=work:+1 555 01{i:02}\r\n"));
    }
    for i in 0..15 {
        text.push_str(&format!("ADR;TYPE=home:;;{i} Quay;Porto;;;\r\n"));
    }
    text.push_str("END:VCARD\r\n");
    let card = vcard::parse(&text).remove(0);
    let form = json!({
        "uid": "many", "name": "Many", "title": "Producer",
        "emails": card.emails.iter().map(|e| e.value.clone()).collect::<Vec<_>>(),
        "phones": card.phones.iter().map(|p| json!({"value": p.value, "kind": p.kind})).collect::<Vec<_>>(),
        "addresses": card.addresses.iter().map(|a| json!({"kind": a.kind, "street": a.street, "city": a.city})).collect::<Vec<_>>(),
    });
    s.pim.get_mut("sample").unwrap().cards.push(StoredCard { book: LOCAL.into(), card, ..Default::default() });
    s.run("contact.update", &form).unwrap();
    let c = &s.find_person("many").unwrap().card;
    assert_eq!((c.emails.len(), c.phones.len(), c.addresses.len(), c.title.as_str()), (30, 30, 15, "Producer"));
}

/// A vCard 4.0 card another client wrote, with every part of a name, several of a kind and
/// what MailCraft has no field for (issue #324).
const FULL_CARD: &str = "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:zoe-full\r\nFN;LANGUAGE=de:Dr. med. Zoë Marie Park-Lee PhD\r\n\
N;SORT-AS=\"Park,Zoë\":Park-Lee;Zoë;Marie,Anne;Dr. med.,Prof.;PhD,MBA\r\nNICKNAME:Zo,Zee\r\nORG:Studio Lantern\\, Ltd.;Story;Animation\r\n\
TITLE:Director\r\nTITLE;LANGUAGE=de:Regisseurin\r\nROLE:Producer\r\nEMAIL;TYPE=work;PREF=1:zoe@studio.example\r\nEMAIL;TYPE=home:zoe@home.example\r\n\
TEL;VALUE=uri;TYPE=\"voice,work\";PREF=1:tel:+1-555-0100\r\nTEL;VALUE=uri;TYPE=cell:tel:+49-151-234\r\nTEL;TYPE=text:+49 151 999\r\n\
ADR;TYPE=work;LABEL=\"Studio Lantern\\n1 Main St\":PO Box 12;Suite 3;1 Main St;Springfield;IL;62701;USA\r\n\
ADR;TYPE=home;GEO=\"geo:51.05,3.72\":;;Rue Haute 9,Flat 2;Gent;;9000;Belgium\r\nURL;TYPE=work:https://studio.example\r\n\
URL:https://scholar.example/zoe\r\nIMPP;PREF=1:xmpp:zoe@chat.example\r\nTZ:Europe/Brussels\r\nBDAY:19850412\r\nANNIVERSARY:20100605\r\n\
CATEGORIES:Clients,Film\r\nNOTE:Prefers mornings\\, not Mondays.\r\nRELATED;TYPE=spouse:urn:uuid:a0b1c2d3-0000-4000-8000-000000000001\r\n\
X-CUSTOM;X-PARAM=1:value\\, with comma\r\nEND:VCARD\r\n";

/// A card's content lines, sorted, but the writer's own.
fn lines_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.split("\r\n") {
        match (l.strip_prefix(' '), out.last_mut()) {
            (Some(rest), Some(prev)) => prev.push_str(rest),
            _ if !l.is_empty() && !l.starts_with("PRODID:") => out.push(l.to_string()),
            _ => {}
        }
    }
    out.sort();
    out
}

/// Every field the contact form has, as it fills them from the full card.
fn full_form() -> serde_json::Value {
    json!({
        "uid": "zoe-full",
        "name": "Dr. med. Zoë Marie Park-Lee PhD",
        "prefix": "Dr. med.,Prof.", "given": "Zoë", "middle": "Marie,Anne", "family": "Park-Lee", "suffix": "PhD,MBA",
        "nickname": "Zo, Zee",
        "org": "Studio Lantern, Ltd.", "department": "Story, Animation", "title": "Director", "profession": "Producer",
        "emails": ["zoe@studio.example", "zoe@home.example"],
        "phones": [{"value": "+1-555-0100", "kind": "work"}, {"value": "+49-151-234", "kind": "cell"}, {"value": "+49 151 999", "kind": "text"}],
        "addresses": [
            {"kind": "work", "street": "PO Box 12\nSuite 3\n1 Main St", "city": "Springfield", "region": "IL", "postcode": "62701", "country": "USA"},
            {"kind": "home", "street": "Rue Haute 9,Flat 2", "city": "Gent", "region": "", "postcode": "9000", "country": "Belgium"},
        ],
        "webPages": [{"value": "https://studio.example", "kind": "work"}, {"value": "https://scholar.example/zoe", "kind": ""}],
        "ims": ["xmpp:zoe@chat.example"],
        "birthday": "1985-04-12", "anniversary": "2010-06-05",
        "categories": ["Clients", "Film"],
        "note": "Prefers mornings, not Mondays.",
    })
}

/// The full card saved with every field the form has (issue #324): unchanged, it goes back as it
/// came; one field changed, only that field's line changes.
#[test]
fn a_full_card_saved_from_the_form_changes_only_what_changed() {
    let mut s = sample_session("full-card");
    let card = vcard::parse(FULL_CARD).remove(0);
    s.pim.get_mut("sample").unwrap().cards.push(StoredCard { book: LOCAL.into(), card, ..Default::default() });
    let written = |s: &Session| vcard::write(&s.pim["sample"].cards.iter().find(|c| c.card.uid == "zoe-full").unwrap().card);
    s.run("contact.update", &full_form()).unwrap();
    assert_eq!(lines_of(&written(&s)), lines_of(FULL_CARD));
    let prop = |l: &str| l.split([';', ':']).next().unwrap_or("").rsplit('.').next().unwrap_or("").to_string();
    for (field, value, line) in [
        ("title", json!("Head of story"), "TITLE:Head of story"),
        ("department", json!("Story"), "ORG:Studio Lantern\\, Ltd.;Story"),
        ("profession", json!("Writer"), "ROLE:Writer"),
        ("nickname", json!("Zed"), "NICKNAME:Zed"),
        ("anniversary", json!("2011-07-01"), "ANNIVERSARY:20110701"),
        ("suffix", json!("PhD"), "N:Park-Lee;Zoë;Marie,Anne;Dr. med.,Prof.;PhD"),
        ("webPages", json!([{"value": "https://studio.example", "kind": "home"}]), "URL;TYPE=home:https://studio.example"),
        ("ims", json!(["xmpp:zoe@chat.example", "sip:zoe@voip.example"]), "IMPP:sip:zoe@voip.example"),
        ("categories", json!(["Film"]), "CATEGORIES:Film"),
    ] {
        let mut s = sample_session("full-card-field");
        let card = vcard::parse(FULL_CARD).remove(0);
        s.pim.get_mut("sample").unwrap().cards.push(StoredCard { book: LOCAL.into(), card, ..Default::default() });
        let mut form = full_form();
        form[field] = value;
        s.run("contact.update", &form).unwrap();
        let out = written(&s);
        // (The name shown isn't what its parts make, so a part changed leaves it as it was.)
        let changed = prop(line);
        let others = |t: &str| lines_of(t).into_iter().filter(|l| prop(l) != changed).collect::<Vec<_>>();
        assert_eq!(others(&out), others(FULL_CARD), "{field}:\n{out}");
        assert!(lines_of(&out).iter().any(|l| l == line), "{field}: {line}\n{out}");
    }
}

/// The name shown follows its parts while it's what they make (Outlook's Full Name), and is
/// left alone where it isn't (`Zoe` for a Zoë Park) or is changed with them.
#[test]
fn the_name_shown_follows_its_parts() {
    let mut s = sample_session("name-parts");
    let id = s.run("contact.create", &json!({"name": "Ann Lee", "given": "Ann", "family": "Lee"})).unwrap()["uid"].as_str().unwrap().to_string();
    let card = |s: &Session| s.find_person(&id).unwrap().card.clone();
    s.run("contact.update", &json!({"uid": id, "name": "Ann Lee", "given": "Ann", "middle": "May", "family": "Lee", "prefix": "Dr."})).unwrap();
    assert_eq!((card(&s).name.as_str(), card(&s).middle(), card(&s).prefix()), ("Dr. Ann May Lee", "May".into(), "Dr.".into()));
    s.run("contact.update", &json!({"uid": id, "name": "Annie", "given": "Ann", "middle": "", "family": "Lee"})).unwrap();
    assert_eq!((card(&s).name.as_str(), card(&s).middle(), card(&s).prefix()), ("Annie", String::new(), "Dr.".into()));
    s.run("contact.update", &json!({"uid": id, "name": "Annie", "given": "Anna"})).unwrap();
    assert_eq!((card(&s).name.as_str(), card(&s).given.as_str(), card(&s).family.as_str()), ("Annie", "Anna", "Lee"));
    // A day that isn't one is refused, as a birthday is.
    assert!(s.run("contact.update", &json!({"uid": id, "anniversary": "soon"})).is_err());
}
