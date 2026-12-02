//! The details past a card's fields (issue #324): read from the lines as another client wrote
//! them, and changed in those lines alone.

use super::round_trip::{FULL_3, FULL_4, same_but};
use super::*;

fn typed(value: &str, kind: &str) -> Typed {
    Typed { value: value.into(), kind: kind.into() }
}

/// Every part of a name, the nickname, profession, anniversary, categories, web pages and IM
/// addresses, as each version writes them.
#[test]
fn the_details_are_read() {
    let z = parse(FULL_4).remove(0);
    assert_eq!((z.given.as_str(), z.middle(), z.family.as_str()), ("Zoë", "Marie,Anne".to_string(), "Park-Lee"));
    assert_eq!((z.prefix(), z.suffix()), ("Dr. med.,Prof.".to_string(), "PhD,MBA".to_string()));
    assert_eq!((z.name.as_str(), z.nickname(), z.role()), ("Dr. med. Zoë Marie Park-Lee PhD", "Zo, Zee".to_string(), "Producer".to_string()));
    assert_eq!((z.org.as_str(), z.department.as_str(), z.title.as_str()), ("Studio Lantern, Ltd.", "Story, Animation", "Director"));
    assert_eq!((z.birthday.as_str(), z.anniversary()), ("1985-04-12", "2010-06-05".to_string()));
    assert_eq!(z.categories(), ["Clients", "Film", "Festival"]);
    assert_eq!(z.urls(), [typed("https://studio.example", "work"), typed("https://zoe.example", "home"), typed("https://scholar.example/zoe", "")]);
    assert_eq!(z.ims(), [typed("xmpp:zoe@chat.example", ""), typed("sip:zoe@voip.example", "home")]);
    let z = parse(FULL_3).remove(0);
    assert_eq!((z.middle(), z.prefix(), z.suffix()), ("Marie".to_string(), "Dr.".to_string(), "PhD".to_string()));
    assert_eq!((z.org.as_str(), z.department.as_str(), z.version.as_str()), ("Studio Lantern", "Story", "3.0"));
    assert_eq!(z.urls(), [typed("https://studio.example", ""), typed("https://zoe.example", "home")]);
    assert_eq!(z.ims(), [typed("xmpp:zoe@chat.example", "home")]);
    // 3.0 escapes a web address's colon (as Google's export does).
    let google = parse("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:A\r\nURL:http\\://a.example/x\\,y\r\nEND:VCARD\r\n").remove(0);
    assert_eq!(google.urls(), [typed("http://a.example/x,y", "")]);
}

/// Each detail set changes its own lines, and nothing else; set as it was, nothing at all.
#[test]
fn a_detail_changes_its_lines_alone() {
    for card in [FULL_4, FULL_3] {
        same_but(card, &[], |c| {
            let (m, p, s) = (c.middle(), c.prefix(), c.suffix());
            c.set_name_parts(&m, &p, &s);
            c.set_nickname(&c.nickname());
            c.set_role(&c.role());
            c.set_anniversary(&c.anniversary());
            c.set_categories(&c.categories());
            c.set_urls(&c.urls());
            c.set_ims(&c.ims());
        });
        assert_eq!(same_but(card, &["NICKNAME"], |c| c.set_nickname("Zed, Z")), ["NICKNAME:Zed,Z"]);
        assert_eq!(same_but(card, &["ROLE"], |c| c.set_role("Writer; editor")), ["ROLE:Writer\\; editor"]);
        assert_eq!(same_but(card, &["ROLE"], |c| c.set_role("")), Vec::<String>::new());
        assert_eq!(same_but(card, &["ANNIVERSARY"], |c| c.set_anniversary("2011-07-01")), ["ANNIVERSARY:20110701"]);
        assert_eq!(same_but(card, &["CATEGORIES"], |c| c.set_categories(&["Film".into(), "VIP, gold".into()])), ["CATEGORIES:Film,VIP\\, gold"]);
        // A page dropped, another's kind changed and one added: the one kept as it was.
        let urls = same_but(card, &["URL"], |c| c.set_urls(&[typed("https://zoe.example", "work"), typed("https://new.example", "")]));
        assert_eq!(urls.len(), 2, "{urls:?}");
        assert!(urls.iter().any(|l| l == "URL:https://new.example"), "{urls:?}");
        assert!(urls.iter().any(|l| l.ends_with(";TYPE=work:https://zoe.example")), "{urls:?}");
        let ims = same_but(card, &["IMPP"], |c| c.set_ims(&[]));
        assert_eq!(ims, Vec::<String>::new());
    }
    // The suffix changed: the other parts of the name as they were written, the list in each.
    let n = same_but(FULL_4, &["N"], |c| {
        let (m, p) = (c.middle(), c.prefix());
        c.set_name_parts(&m, &p, "PhD");
    });
    assert_eq!(n, ["N:Park-Lee;Zoë;Marie,Anne;Dr. med.,Prof.;PhD"]);
    let n = same_but(FULL_3, &["N"], |c| c.set_name_parts("", "Prof. Dr.", "PhD"));
    assert_eq!(n, ["N:Park-Lee;Zoë;;Prof. Dr.;PhD"]);
    // Parts given to a card that had none.
    let mut c = Card { name: "Ann Lee".into(), given: "Ann".into(), family: "Lee".into(), ..Default::default() };
    c.set_name_parts("May", "", "Jr.");
    assert!(write(&c).lines().any(|l| l == "N:Lee;Ann;May;;Jr."), "{}", write(&c));
    c.set_name_parts("", "", "");
    assert!(write(&c).lines().any(|l| l == "N:Lee;Ann;;;"), "{}", write(&c));
    // A later vCard's sixth part is kept.
    let mut c = parse("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:A\r\nN:Lee;Ann;;;;Lopez;III\r\nEND:VCARD\r\n").remove(0);
    c.set_name_parts("May", "", "");
    assert!(write(&c).lines().any(|l| l == "N:Lee;Ann;May;;;Lopez;III"), "{}", write(&c));
}

/// An anniversary in 3.0's `X-ANNIVERSARY` reads, and is changed there.
#[test]
fn an_anniversary_in_an_older_property() {
    let card = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:A\r\nX-ANNIVERSARY;VALUE=date:2010-06-05\r\nEND:VCARD\r\n";
    let mut c = parse(card).remove(0);
    assert_eq!(c.anniversary(), "2010-06-05");
    c.set_anniversary("--07-01");
    assert_eq!(c.extra, ["X-ANNIVERSARY:--0701"]);
    c.set_anniversary("not a day");
    assert!(c.extra.is_empty());
}
