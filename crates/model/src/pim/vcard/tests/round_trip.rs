//! A card from another client, read and written back (issue #324): every line it had comes back
//! as it was, but those of the one field changed.

use super::*;

/// A vCard 4.0 card with every part of a name, several of a kind and properties MailCraft has
/// no field for, as RFC 6350 has them.
pub(super) const FULL_4: &str = "BEGIN:VCARD\r\nVERSION:4.0\r\nPRODID:-//Other//Client//EN\r\n\
UID:urn:uuid:4fbe8971-0bc3-424c-9c26-36c3e1eff6b1\r\nKIND:individual\r\n\
FN;LANGUAGE=de:Dr. med. Zoë Marie Park-Lee PhD\r\nN;SORT-AS=\"Park,Zoë\":Park-Lee;Zoë;Marie,Anne;Dr. med.,Prof.;PhD,MBA\r\n\
NICKNAME:Zo,Zee\r\nGENDER:F\r\nORG;SORT-AS=Lantern:Studio Lantern\\, Ltd.;Story;Animation\r\nTITLE:Director\r\n\
TITLE;LANGUAGE=de:Regisseurin\r\nROLE:Producer\r\nEMAIL;TYPE=work;PREF=1:zoe@studio.example\r\nEMAIL;TYPE=home:zoe@home.example\r\n\
EMAIL:zoe@other.example\r\nTEL;VALUE=uri;TYPE=\"voice,work\";PREF=1:tel:+1-555-0100\r\nTEL;VALUE=uri;TYPE=cell:tel:+49-151-234\r\n\
TEL;TYPE=text:+49 151 999\r\nADR;TYPE=work;LABEL=\"Studio Lantern\\n1 Main St\":PO Box 12;Suite 3;1 Main St;Springfield;IL;62701;USA\r\n\
ADR;TYPE=home;GEO=\"geo:51.05,3.72\":;;Rue Haute 9,Flat 2;Gent;;9000;Belgium\r\nADR;LABEL=\"Somewhere\":;;;;;;\r\n\
URL;TYPE=work:https://studio.example\r\nURL;TYPE=home:https://zoe.example\r\nURL:https://scholar.example/zoe\r\n\
IMPP;PREF=1:xmpp:zoe@chat.example\r\nIMPP;TYPE=home:sip:zoe@voip.example\r\nTZ:Europe/Brussels\r\nGEO:geo:51.05,3.72\r\n\
BDAY:19850412\r\nANNIVERSARY:20100605\r\nCATEGORIES:Clients,Film\r\nCATEGORIES:Festival\r\n\
NOTE:Prefers mornings\\, not Mondays.\\nCall first.\r\nNOTE;LANGUAGE=de:Lieber morgens.\r\n\
RELATED;TYPE=spouse:urn:uuid:a0b1c2d3-0000-4000-8000-000000000001\r\nRELATED;TYPE=assistant;VALUE=text:Sam Okafor\r\n\
LANG;PREF=1:de\r\nX-SOCIALPROFILE;TYPE=mastodon:https://social.example/@zoe\r\nX-CUSTOM;X-PARAM=1:value\\, with comma\r\n\
PHOTO:data:image/png;base64,AAAA\r\nREV:20240101T000000Z\r\nEND:VCARD\r\n";

/// The same person as a vCard 3.0 card, as Apple's and others' clients write one.
pub(super) const FULL_3: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nPRODID:-//Apple Inc.//iOS 17.0//EN\r\n\
N:Park-Lee;Zoë;Marie;Dr.;PhD\r\nFN:Dr. Zoë Marie Park-Lee PhD\r\nNICKNAME:Zo\r\nORG:Studio Lantern;Story\r\n\
TITLE:Director\r\nROLE:Producer\r\nEMAIL;type=INTERNET;type=WORK;type=pref:zoe@studio.example\r\n\
EMAIL;type=INTERNET;type=HOME:zoe@home.example\r\nTEL;type=CELL;type=VOICE;type=pref:+49 151 234\r\n\
TEL;type=WORK;type=VOICE:+1 555 0100\r\nitem1.TEL:+1 555 0199\r\nitem1.X-ABLabel:Studio fax\r\n\
item2.ADR;type=WORK;type=pref:;;1 Main St;Springfield;IL;62701;USA\r\nitem2.X-ABADR:us\r\n\
ADR;type=HOME:PO Box 12;Flat 2;Rue Haute 9;Gent;;9000;Belgium\r\nitem3.URL;type=pref:https://studio.example\r\n\
item3.X-ABLabel:_$!<HomePage>!$_\r\nURL;type=HOME:https://zoe.example\r\n\
IMPP;X-SERVICE-TYPE=Jabber;type=HOME;type=pref:xmpp:zoe@chat.example\r\nX-JABBER;type=HOME:zoe@chat.example\r\n\
BDAY;value=date:1985-04-12\r\nitem4.X-ABDATE;type=pref:2010-06-05\r\nitem4.X-ABLabel:_$!<Anniversary>!$_\r\n\
CATEGORIES:Clients,Film\r\nNOTE:Prefers mornings.\r\nX-ABRELATEDNAMES;type=pref:Sam Okafor\r\n\
X-SOCIALPROFILE;type=twitter:https://twitter.example/zoe\r\nPHOTO;ENCODING=b;TYPE=JPEG:AAAA\r\n BBBB\r\n\
UID:zoe-3\r\nREV:2024-01-01T00:00:00Z\r\nEND:VCARD\r\n";

/// A card's content lines, unfolded and sorted, without those any writer makes its own
/// (`PRODID`, `REV`) and the card's ends.
pub(super) fn lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.split("\r\n").flat_map(|l| l.split('\n')) {
        match (l.strip_prefix(' '), out.last_mut()) {
            (Some(rest), Some(prev)) => prev.push_str(rest),
            _ if !l.is_empty() => out.push(l.to_string()),
            _ => {}
        }
    }
    let own = |l: &String| ["PRODID:", "REV:", "BEGIN:VCARD", "END:VCARD"].iter().any(|p| l.starts_with(p));
    out.retain(|l| !own(l));
    out.sort();
    out
}

/// A line's property name, without its group.
fn prop(line: &str) -> String {
    line.split([';', ':']).next().unwrap_or("").rsplit('.').next().unwrap_or("").to_ascii_uppercase()
}

/// Read, changed as `edit` does, written: the lines of the properties `changed` aside, the same
/// lines as the card had.
pub(super) fn same_but(card: &str, changed: &[&str], edit: impl Fn(&mut Card)) -> Vec<String> {
    let mut c = parse(card).remove(0);
    edit(&mut c);
    let out = write(&c);
    let other = |text: &str| lines(text).into_iter().filter(|l| !changed.contains(&prop(l).as_str())).collect::<Vec<_>>();
    assert_eq!(other(&out), other(card), "\n{out}");
    lines(&out).into_iter().filter(|l| changed.contains(&prop(l).as_str())).collect()
}

/// Read and written back unchanged, every line comes back as it was, the version too.
#[test]
fn a_card_written_back_unchanged_is_as_it_was() {
    for card in [FULL_4, FULL_3] {
        assert_eq!(same_but(card, &[], |_| {}), Vec::<String>::new());
    }
}

/// One field changed: its line changes, with its parameters, and nothing else does.
#[test]
fn a_card_changed_in_one_field_keeps_every_other_line() {
    for card in [FULL_4, FULL_3] {
        let titles = same_but(card, &["TITLE"], |c| c.title = "Head of story".into());
        assert!(titles.iter().any(|l| l == "TITLE:Head of story"), "{titles:?}");
        assert!(card == FULL_3 || titles.iter().any(|l| l == "TITLE;LANGUAGE=de:Regisseurin"), "a second title is kept: {titles:?}");
        let phones = same_but(card, &["TEL"], |c| c.phones.push(Typed { value: "+32 2 555".into(), kind: "home".into() }));
        assert_eq!(phones.len(), lines(card).iter().filter(|l| prop(l) == "TEL").count() + 1, "{phones:?}");
        let orgs = same_but(card, &["ORG"], |c| c.org = "Lantern Pictures".into());
        // Its units as they were.
        assert!(orgs.iter().all(|l| l.ends_with(":Lantern Pictures;Story") || l.ends_with(":Lantern Pictures;Story;Animation")), "{orgs:?}");
        same_but(card, &["NOTE"], |c| c.note = "Evenings now.".into());
        same_but(card, &["BDAY"], |c| c.birthday = "1985-04-13".into());
        same_but(card, &["ADR"], |c| c.addresses[0].city = "Chicago".into());
    }
}

/// A type quoted among others, as Nextcloud gives a 4.0 card back in 3.0
/// (`TYPE="voice,work",PREF`): its kind is `work`, so the contact form, which sends that, leaves
/// the line as it was. It was read as `work"`, and the line went back as `TYPE=work`, its voice
/// and preference gone.
#[test]
fn a_quoted_type_among_others_is_its_kind() {
    let card = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:x\r\nFN:Zoe\r\nN:;Zoe;;;\r\nTEL;TYPE=\"voice,work\",PREF;VALUE=URI:tel:+1-555-0100\r\n\
EMAIL;TYPE=\"home\",\"pref\":zoe@home.example\r\nEND:VCARD\r\n";
    let c = parse(card).remove(0);
    assert_eq!((c.phones[0].kind.as_str(), c.emails[0].kind.as_str()), ("work", "home"));
    same_but(card, &[], |c| c.phones[0].kind = "work".into());
}
