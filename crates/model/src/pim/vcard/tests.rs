use super::reading::{MAX_INPUT, quoted_printable};
use super::*;

mod details;
mod encoding;
mod round_trip;

#[test]
fn reads_both_versions_and_writes_back() {
    let v3 = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:zoe-1\r\nFN:Zoe Park\r\nN:Park;Zoe;;;\r\n\
item1.EMAIL;TYPE=INTERNET,WORK:zoe@studio.example\r\nEMAIL;HOME:zoe@home.example\r\n\
TEL;TYPE=CELL,VOICE:+49 151 234\r\nORG:Studio Lantern;Story\r\nTITLE:Director\r\n\
NOTE:Prefers mornings\\, not Mondays.\\nCall first.\r\nBDAY:1990-04-01\r\n\
PHOTO;ENCODING=b;TYPE=JPEG:AAAA\r\n BBBB\r\nEND:VCARD\r\n\
BEGIN:VCARD\r\nVERSION:4.0\r\nUID:urn:uuid:ann\r\nEMAIL:ann@x.example\r\nEND:VCARD\r\n";
    let cards = parse(v3);
    assert_eq!(cards.len(), 2);
    let z = &cards[0];
    assert_eq!((z.name.as_str(), z.given.as_str(), z.family.as_str()), ("Zoe Park", "Zoe", "Park"));
    assert_eq!(
        z.emails,
        vec![Typed { value: "zoe@studio.example".into(), kind: "work".into() }, Typed { value: "zoe@home.example".into(), kind: "home".into() }]
    );
    assert_eq!(z.phones[0], Typed { value: "+49 151 234".into(), kind: "cell".into() });
    // The company and its department apart (#324).
    assert_eq!((z.org.as_str(), z.department.as_str(), z.title.as_str()), ("Studio Lantern", "Story", "Director"));
    assert_eq!(z.note, "Prefers mornings, not Mondays.\nCall first.");
    assert_eq!(z.birthday, "1990-04-01");
    // Exchange's placeholder year in, `--MM-DD` out, and back again.
    assert_eq!(birthday_of("1604-02-20T00:00:00Z").as_deref(), Some("--02-20"));
    assert_eq!(birthday_for_exchange("--02-20").as_deref(), Some("1604-02-20"));
    assert_eq!(birthday_for_exchange("1990-04-01").as_deref(), Some("1990-04-01"));
    assert_eq!(birthday_for_exchange("soon"), None);
    assert!(z.extra.iter().any(|x| x.contains("AAAABBBB")), "the rest is kept");
    assert_eq!(cards[1].display(), "ann@x.example");
    let back = parse(&write(z));
    assert_eq!(back.len(), 1);
    let unkept = |c: &Card| Card { as_written: BTreeMap::new(), ..c.clone() };
    assert_eq!(unkept(&back[0]), unkept(z));
    assert!(z.as_written.iter().all(|(k, v)| back[0].as_written.get(k) == Some(v)), "lines kept as they were read: {:?}", back[0].as_written);
    assert!(z.matches("lantern") && z.matches("story") && z.matches("ZOE@home") && z.matches("+49151") && !z.matches("ann"));
}

/// Found in the audit: a card's uid or name with a control character was written raw (RFC
/// 6350 allows none but HTAB); it's left out of what's written and of a uid read, so the
/// uid kept is the one written.
#[test]
fn a_control_character_is_neither_written_nor_kept_in_a_uid() {
    let c = Card { uid: "zoe\u{1}-1".into(), name: "Zoe\u{1b} Park".into(), ..Default::default() };
    let text = write(&c);
    assert!(!text.contains(|c: char| c.is_ascii_control() && !matches!(c, '\t' | '\r' | '\n')), "{text:?}");
    let back = parse(&text).remove(0);
    assert_eq!((back.uid.as_str(), back.name.as_str()), ("zoe-1", "Zoe Park"));
    let kept = parse(&text.replace("UID:zoe-1", "UID:zoe\u{1}-1")).remove(0);
    assert_eq!(kept.uid, "zoe-1");
    // A line kept as written that would end the card once its control is left out.
    let odd = "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:z\r\nFN:Zoe\r\nEND:VCARD\u{1}\r\nX-AFTER:kept\r\nEND:VCARD\r\n";
    let z = parse(odd).remove(0);
    let back = parse(&write(&z));
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].extra, ["X-AFTER:kept"]);
}

/// Issue #1: addresses and birthdays are fields of their own (Outlook's Business, Home and
/// Other addresses, and Birthday).
#[test]
fn addresses_and_birthdays() {
    let text = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Jos\r\nADR;TYPE=WORK:;;An street 1;Brussel;;1000;Belgium\r\n\
ADR;TYPE=home:;Flat 2;Rue Haute 9;Gent;Oost-Vlaanderen;9000;Belgium\r\nBDAY:--0712\r\nTEL;TYPE=WORK:+32 2 123\r\n\
TEL;TYPE=HOME:+32 9 456\r\nTEL;TYPE=CELL:+32 490\r\nEND:VCARD\r\n";
    let c = parse(text).remove(0);
    assert_eq!(c.addresses.len(), 2);
    assert_eq!((c.addresses[0].kind.as_str(), c.addresses[0].street.as_str(), c.addresses[0].postcode.as_str()), ("work", "An street 1", "1000"));
    assert_eq!(c.addresses[1].street, "Flat 2\nRue Haute 9");
    assert_eq!(c.addresses[0].one_line(), "An street 1, 1000 Brussel, Belgium");
    assert_eq!(c.birthday, "--07-12");
    let kinds: Vec<&str> = c.phones.iter().map(|p| p.kind.as_str()).collect();
    assert_eq!(kinds, ["work", "home", "cell"]);
    let back = parse(&write(&c)).remove(0);
    assert_eq!((back.addresses.clone(), back.birthday.clone(), back.phones.clone()), (c.addresses.clone(), c.birthday.clone(), c.phones.clone()));
    assert!(write(&Card { birthday: "1990-04-01".into(), ..Default::default() }).contains("BDAY:19900401"));
    for (v, want) in [
        ("19900401", Some("1990-04-01")),
        ("1990-04-01T00:00:00Z", Some("1990-04-01")),
        ("--0401", Some("--04-01")),
        ("1990-13-01", None),
        ("x", None),
        ("", None),
    ] {
        assert_eq!(birthday_of(v).as_deref(), want, "{v}");
    }
}

/// Version 2.1 cards (older phones, exported address books) write accented text as
/// quoted-printable, with soft line breaks and a character set.
#[test]
fn quoted_printable_values() {
    let v = "BEGIN:VCARD\r\nVERSION:2.1\r\n\
N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:M=C3=BCller;J=C3=BCrgen\r\n\
FN;CHARSET=ISO-8859-1;QUOTED-PRINTABLE:J=FCrgen M=FCller\r\n\
NOTE;ENCODING=QUOTED-PRINTABLE:Caf=C3=A9 au lait,=0D=0Athen a very long line that has been bro=\r\n\
ken in two\r\n\
ORG;CHARSET=WINDOWS-1252;ENCODING=QUOTED-PRINTABLE:=93Studio=94 =3D 50=80\r\n\
TITLE:Price=5 not encoded\r\nEND:VCARD\r\n";
    let c = parse(v).remove(0);
    assert_eq!((c.family.as_str(), c.given.as_str()), ("Müller", "Jürgen"));
    assert_eq!(c.name, "Jürgen Müller");
    assert_eq!(c.note, "Café au lait,\r\nthen a very long line that has been broken in two");
    assert_eq!(c.org, "“Studio” = 50€");
    assert_eq!(c.title, "Price=5 not encoded");
    // Broken escapes stay as written.
    assert_eq!(quoted_printable("a=Zb=4", String::new()), "a=Zb=4");
    assert_eq!(quoted_printable("=FF=FE", String::new()), "ÿþ");
}

/// An address book is read to its first 16 MiB, cut at a character's start: a cut that falls
/// inside one doesn't read the whole text (the card past the cut isn't read).
#[test]
fn read_to_the_limit_at_a_character_s_start() {
    let mut text = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ann\r\nEND:VCARD\r\nX-PAD:".to_string();
    if (MAX_INPUT - text.len()).is_multiple_of(2) {
        text.push('x');
    }
    text.push_str(&"ü".repeat((MAX_INPUT - text.len()) / 2 + 1));
    assert!(!text.is_char_boundary(MAX_INPUT), "the limit falls inside a character");
    text.push_str("\r\nBEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ben\r\nEND:VCARD\r\n");
    let names: Vec<String> = parse(&text).into_iter().map(|c| c.name).collect();
    assert_eq!(names, ["Ann"]);
}

/// A quoted-printable line with no colon that goes on for 16 MiB of `=` breaks is read in
/// one pass (its head was read again at each break: about 15 minutes), and a head folded
/// before its encoding still reads. The bytes looked through are counted, held in proportion
/// to the card.
#[test]
fn endless_quoted_printable_breaks_read_quickly() {
    let text = endless_quoted_printable_breaks();
    assert!(crate::work::linear(text.len(), || parse(&text)).is_empty());
    let folded = parse("BEGIN:VCARD\nNOTE;ENCODING=QUOTED-\n PRINTABLE:caf=\n=C3=A9\nEND:VCARD");
    assert_eq!(folded[0].note, "café");
}

/// A quoted-printable line with no colon, its `=` breaks as long as is read.
fn endless_quoted_printable_breaks() -> String {
    let mut text = "BEGIN:VCARD\nX;ENCODING=QUOTED-PRINTABLE;Y=".to_string();
    text.push_str(&"\nz=".repeat((MAX_INPUT - text.len()) / 3));
    text
}

/// How long that card takes: `cargo test --release -p mailcraft-model --lib
/// how_long_endless_breaks_take -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn how_long_endless_breaks_take() {
    let text = endless_quoted_printable_breaks();
    let started = std::time::Instant::now();
    let _ = parse(&text);
    println!("MEASURE {} MiB of quoted-printable breaks: {} ms", text.len() >> 20, started.elapsed().as_millis());
}

#[test]
fn junk_is_harmless() {
    for junk in ["", "BEGIN:VCARD", "END:VCARD", ":::", "BEGIN:VCARD\nFN\nEMAIL;TYPE=\"a:b\":x@y\nEND:VCARD", &"BEGIN:VCARD\n".repeat(1000)] {
        let _ = parse(junk);
    }
    assert_eq!(parse("BEGIN:VCARD\nEMAIL;TYPE=\"a:b\":x@y\nEND:VCARD")[0].emails[0].value, "x@y", "colons in quoted parameters");
}

/// A card from a server written back as it was read: all of its name (a middle name, a
/// prefix and a suffix were dropped), and its addresses' and numbers' lines whole, with their
/// group (an Apple label beside one was left naming nothing), every type and their preference.
/// One whose kind was changed is written with the new kind, its group and preference kept.
#[test]
fn a_server_card_is_written_back_whole() {
    let card = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:zoe\r\nFN:Dr. Zoe Marie Park Jr.\r\nN:Park;Zoe;Marie;Dr.;Jr.\r\n\
item1.TEL;TYPE=WORK,FAX;PREF=1:+1 555 0100\r\nitem1.X-ABLabel:Studio fax\r\n\
EMAIL;TYPE=INTERNET,WORK;PREF=1:zoe@studio.example\r\nTEL;VALUE=uri;TYPE=cell:tel:+49-151-234\r\nEND:VCARD\r\n";
    let c = parse(card).remove(0);
    assert_eq!((c.given.as_str(), c.family.as_str()), ("Zoe", "Park"));
    assert_eq!(c.phones[1], Typed { value: "+49-151-234".into(), kind: "cell".into() });
    let out = write(&c);
    for line in [
        "N:Park;Zoe;Marie;Dr.;Jr.",
        "item1.TEL;TYPE=WORK,FAX;PREF=1:+1 555 0100",
        "item1.X-ABLabel:Studio fax",
        "EMAIL;TYPE=INTERNET,WORK;PREF=1:zoe@studio.example",
        "TEL;VALUE=uri;TYPE=cell:tel:+49-151-234",
    ] {
        assert!(out.lines().any(|l| l == line), "{line}:\n{out}");
    }
    let mut changed = c.clone();
    changed.phones[0].kind = "home".into();
    changed.given = "Zoë".into();
    let out = write(&changed);
    assert!(out.lines().any(|l| l == "item1.TEL;PREF=1;TYPE=home:+1 555 0100"), "{out}");
    assert!(out.lines().any(|l| l == "N:Park;Zoë;Marie;Dr.;Jr."), "{out}");
    // A card made here is written as before.
    let mine = Card { name: "Ann Lee".into(), given: "Ann".into(), family: "Lee".into(), ..Default::default() };
    assert!(write(&mine).lines().any(|l| l == "N:Lee;Ann;;;"));
}

/// Filed by last name (issue #244): the family name from `N`, else the name shown's last word
/// (or what's before its comma); a company and an address alone as they are.
#[test]
fn people_are_filed_by_last_name() {
    let card = |name: &str, given: &str, family: &str| Card { name: name.into(), given: given.into(), family: family.into(), ..Default::default() };
    assert_eq!(card("Zoe Park", "Zoe", "Park").last_name_first(), "Park Zoe");
    // N says which word is the family name, where the name shown doesn't.
    assert_eq!(card("Ana María García López", "Ana María", "García López").last_name_first(), "García López Ana María");
    assert_eq!(card("", "", "Okafor").last_name_first(), "Okafor");
    assert_eq!(card("Sam Okafor", "", "").last_name_first(), "Okafor Sam");
    assert_eq!(card("Mira van Dijk", "", "").last_name_first(), "Dijk Mira van");
    assert_eq!(card("Park, Zoe", "", "").last_name_first(), "Park Zoe");
    assert_eq!(card("Cher", "", "").last_name_first(), "Cher");
    assert_eq!(card("", "Ann", "").last_name_first(), "Ann");
    let shop = Card { name: "Print Shop".into(), org: "Print Shop".into(), ..Default::default() };
    assert_eq!(shop.last_name_first(), "Print Shop");
    let address = Card { emails: vec![Typed { value: "ann@x.example".into(), ..Default::default() }], ..Default::default() };
    assert_eq!(address.last_name_first(), "ann@x.example");
    assert_eq!(Card::default().last_name_first(), "");
}
