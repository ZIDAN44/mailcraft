use super::*;

/// A vCard 4.0 card another client wrote (issue #324): every part of a name, several of a kind,
/// and what MailCraft has no field for.
const CARD_4: &str = "BEGIN:VCARD\r\nVERSION:4.0\r\nPRODID:-//Other//Client//EN\r\nUID:UID-HERE\r\nKIND:individual\r\n\
FN;LANGUAGE=de:Dr. med. Zoë Marie Park-Lee PhD\r\nN;SORT-AS=\"Park,Zoë\":Park-Lee;Zoë;Marie,Anne;Dr. med.,Prof.;PhD,MBA\r\n\
NICKNAME:Zo,Zee\r\nGENDER:F\r\nORG:Studio Lantern\\, Ltd.;Story;Animation\r\nTITLE:Director\r\nTITLE;LANGUAGE=de:Regisseurin\r\n\
ROLE:Producer\r\nEMAIL;TYPE=work;PREF=1:zoe@studio.example\r\nEMAIL;TYPE=home:zoe@home.example\r\nEMAIL:zoe@other.example\r\n\
TEL;VALUE=uri;TYPE=\"voice,work\";PREF=1:tel:+1-555-0100\r\nTEL;VALUE=uri;TYPE=cell:tel:+49-151-234\r\nTEL;TYPE=text:+49 151 999\r\n\
ADR;TYPE=work;LABEL=\"Studio Lantern\\n1 Main St\":PO Box 12;Suite 3;1 Main St;Springfield;IL;62701;USA\r\n\
ADR;TYPE=home:;;Rue Haute 9,Flat 2;Gent;;9000;Belgium\r\nURL;TYPE=work:https://studio.example\r\nURL;TYPE=home:https://zoe.example\r\n\
URL:https://scholar.example/zoe\r\nIMPP;PREF=1:xmpp:zoe@chat.example\r\nIMPP;TYPE=home:sip:zoe@voip.example\r\nTZ:Europe/Brussels\r\n\
GEO:geo:51.05,3.72\r\nBDAY:19850412\r\nANNIVERSARY:20100605\r\nCATEGORIES:Clients,Film\r\nCATEGORIES:Festival\r\n\
NOTE:Prefers mornings\\, not Mondays.\\nCall first.\r\nNOTE;LANGUAGE=de:Lieber morgens.\r\n\
RELATED;TYPE=spouse:urn:uuid:a0b1c2d3-0000-4000-8000-000000000001\r\nRELATED;TYPE=assistant;VALUE=text:Sam Okafor\r\n\
LANG;PREF=1:de\r\nX-SOCIALPROFILE;TYPE=mastodon:https://social.example/@zoe\r\nX-CUSTOM;X-PARAM=1:value\\, with comma\r\n\
END:VCARD\r\n";

/// The same person as a vCard 3.0 card, as Apple's clients and others write one.
const CARD_3: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nPRODID:-//Apple Inc.//iOS 17.0//EN\r\nN:Park-Lee;Zoë;Marie;Dr.;PhD\r\n\
FN:Dr. Zoë Marie Park-Lee PhD\r\nNICKNAME:Zo\r\nORG:Studio Lantern;Story\r\nTITLE:Director\r\nROLE:Producer\r\n\
EMAIL;type=INTERNET;type=WORK;type=pref:zoe@studio.example\r\nEMAIL;type=INTERNET;type=HOME:zoe@home.example\r\n\
TEL;type=CELL;type=VOICE;type=pref:+49 151 234\r\nTEL;type=WORK;type=VOICE:+1 555 0100\r\nitem1.TEL:+1 555 0199\r\n\
item1.X-ABLabel:Studio fax\r\nitem2.ADR;type=WORK;type=pref:;;1 Main St;Springfield;IL;62701;USA\r\nitem2.X-ABADR:us\r\n\
ADR;type=HOME:PO Box 12;Flat 2;Rue Haute 9;Gent;;9000;Belgium\r\nitem3.URL;type=pref:https://studio.example\r\n\
item3.X-ABLabel:_$!<HomePage>!$_\r\nURL;type=HOME:https://zoe.example\r\nIMPP;X-SERVICE-TYPE=Jabber;type=HOME;type=pref:xmpp:zoe@chat.example\r\n\
BDAY;value=date:1985-04-12\r\nitem4.X-ABDATE;type=pref:2010-06-05\r\nitem4.X-ABLabel:_$!<Anniversary>!$_\r\n\
CATEGORIES:Clients,Film\r\nNOTE:Prefers mornings.\r\nX-ABRELATEDNAMES;type=pref:Sam Okafor\r\n\
X-SOCIALPROFILE;type=twitter:https://twitter.example/zoe\r\nPHOTO;ENCODING=b;TYPE=JPEG:/9j/4AAQSkZJRgABAQAAAQABAAD/2wBD\r\n\
UID:UID-HERE\r\nEND:VCARD\r\n";

/// A card's content lines, unfolded (and its first line's own when wrapped), in order.
fn content_lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
        match (l.strip_prefix(' ').or_else(|| l.strip_prefix('\t')), out.last_mut()) {
            (Some(rest), Some(prev)) => prev.push_str(rest),
            _ if !l.is_empty() => out.push(l.to_string()),
            _ => {}
        }
    }
    out
}

/// A line's property, without its group, upper-cased.
fn prop(line: &str) -> String {
    line.split([';', ':']).next().unwrap_or("").rsplit('.').next().unwrap_or("").to_ascii_uppercase()
}

/// What `after` has that `before` hasn't, and the other way: lines, as many times as they're in each.
fn differ(before: &[String], after: &[String]) -> (Vec<String>, Vec<String>) {
    let take = |from: &[String], minus: &[String]| {
        let mut left = minus.to_vec();
        from.iter()
            .filter(|l| match left.iter().position(|m| m == *l) {
                Some(i) => {
                    left.remove(i);
                    false
                }
                None => true,
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    (take(before, after), take(after, before))
}

/// The contact form's fields for a card, as it sends them back (`ContactForm::params`), the job
/// title changed.
fn form(c: &mailcraft_engine::model::vcard::Card, title: &str) -> serde_json::Value {
    json!({
        "uid": c.uid, "name": c.display(), "prefix": c.prefix(), "given": c.given.trim(), "middle": c.middle(),
        "family": c.family.trim(), "suffix": c.suffix(), "nickname": c.nickname(),
        "emails": c.emails.iter().map(|e| e.value.clone()).collect::<Vec<_>>(),
        "phones": c.phones.iter().map(|p| json!({"value": p.value, "kind": p.kind})).collect::<Vec<_>>(),
        "webPages": c.urls().iter().map(|p| json!({"value": p.value, "kind": p.kind})).collect::<Vec<_>>(),
        "ims": c.ims().iter().map(|p| p.value.clone()).collect::<Vec<_>>(),
        "addresses": c.addresses.iter().map(|a| json!({"kind": a.kind, "street": a.street, "city": a.city, "region": a.region, "postcode": a.postcode, "country": a.country})).collect::<Vec<_>>(),
        "birthday": c.birthday, "anniversary": c.anniversary(),
        "org": c.org, "department": c.department, "title": title, "profession": c.role(), "note": c.note,
    })
}

/// Issue #324: a contact another client put on a CardDAV server (a vCard 4.0 card and a 3.0 one,
/// with all of a name's parts, several numbers, addresses and web pages, and properties MailCraft
/// has no field for), saved in MailCraft from the contact form with only its job title changed,
/// is on the server as it was but for that line. Run by hand with
/// `MAILCRAFT_REAL_CARDS="<server> <user[=login]> <password>"` (the servers the setup scripts
/// make: Stalwart, Nextcloud, Radicale). What the server itself changed when the card was put
/// there is printed, apart.
#[test]
#[ignore = "needs a real CardDAV server in MAILCRAFT_REAL_CARDS"]
fn real_carddav_cards_keep_what_they_had() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_CARDS") else {
        eprintln!("MAILCRAFT_REAL_CARDS isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_CARDS: server user password") };
    let (email, login) = user.split_once('=').unwrap_or((user, user));
    let auth = format!("{login}:{password}");
    let mut app = App::open("cards", password);
    let id = app.add(json!({"email": email, "username": login, "password": password, "dav": server}));
    app.sync_dav(&id);
    let book = app.s.pim[&id].default_book().map(|b| b.id.clone()).expect("an address book on the server");
    let origin = server.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
    let book = if book.starts_with("http") { book } else { format!("{origin}{book}") };
    eprintln!("address book: {book}");
    for (version, card) in [("4.0", CARD_4), ("3.0", CARD_3)] {
        let uid = format!("mc324-{}-{}", version.replace('.', ""), std::process::id());
        let href = format!("{}/{uid}.vcf", book.trim_end_matches('/'));
        let text = card.replace("UID-HERE", &uid);
        let put = http("PUT", &href, &[("Authorization", &basic(&auth)), ("Content-Type", "text/vcard; charset=utf-8")], text.as_bytes());
        assert!((200..300).contains(&put.status), "PUT {}: {}", put.status, put.text());
        let get = || http("GET", &href, &[("Authorization", &basic(&auth))], b"").text();
        let stored = content_lines(&get());
        let (gone, added) = differ(&content_lines(&text), &stored);
        eprintln!("{version}: the server changed, as it was put: gone {gone:#?}\nadded {added:#?}");
        for _ in 0..5 {
            app.sync_dav(&id);
            if app.s.find_person(&uid).is_some() {
                break;
            }
        }
        let c = app.s.find_person(&uid).expect("the card read").card.clone();
        eprintln!("{version}: read as {:?} {:?} {:?} {:?} {:?}, {} web pages", c.prefix(), c.given, c.middle(), c.family, c.suffix(), c.urls().len());
        app.s.run("contact.update", &form(&c, "Head of story")).unwrap();
        for _ in 0..5 {
            app.sync_dav(&id);
            if app.s.pim[&id].cards.iter().any(|k| k.card.uid == uid && !k.dirty) {
                break;
            }
        }
        assert!(app.s.pim[&id].cards.iter().any(|k| k.card.uid == uid && !k.dirty), "sent");
        let after = content_lines(&get());
        let (gone, added) = differ(&stored, &after);
        eprintln!("{version}: after the job title was changed in MailCraft: gone {gone:#?}\nadded {added:#?}");
        // A writer's own lines (who wrote it, when) aside, only the job title's line changed.
        let own = |l: &&String| !matches!(prop(l).as_str(), "PRODID" | "REV");
        let (gone, added): (Vec<&String>, Vec<&String>) = (gone.iter().filter(own).collect(), added.iter().filter(own).collect());
        assert!(gone.len() == 1 && prop(gone[0]) == "TITLE" && gone[0].ends_with(":Director"), "{version}: lost {gone:#?}");
        assert!(added.len() == 1 && added[0].ends_with("TITLE:Head of story"), "{version}: added {added:#?}");
        app.s.run("contact.delete", &json!({"uid": uid})).unwrap();
        app.sync_dav(&id);
        assert_eq!(http("GET", &href, &[("Authorization", &basic(&auth))], b"").status, 404, "deleted");
    }
}

/// Issue #307: a picture added to a contact in MailCraft reaches the CardDAV server in the card,
/// in its version's form (a `data:` URI in 4.0, `ENCODING=b` in 3.0, the one it had replaced), is
/// read back from there as the person's photo, and taken away is gone from the server too. Run
/// by hand with `MAILCRAFT_REAL_CARDS`, as [`real_carddav_cards_keep_what_they_had`].
#[test]
#[ignore = "needs a real CardDAV server in MAILCRAFT_REAL_CARDS"]
fn real_carddav_cards_take_a_picture() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_CARDS") else {
        eprintln!("MAILCRAFT_REAL_CARDS isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_CARDS: server user password") };
    let (account_email, login) = user.split_once('=').unwrap_or((user, user));
    let auth = format!("{login}:{password}");
    let mut app = App::open("card-pictures", password);
    let id = app.add(json!({"email": account_email, "username": login, "password": password, "dav": server}));
    app.sync_dav(&id);
    let book = app.s.pim[&id].default_book().map(|b| b.id.clone()).expect("an address book on the server");
    let origin = server.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
    let book = if book.starts_with("http") { book } else { format!("{origin}{book}") };
    // A small PNG (a picture MailCraft's form would make), as a data: URI.
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89";
    let b64 = mailcraft_engine::model::base64::encode(png);
    // 4.0's comma escaped (RFC 6350 erratum 3845); a server may escape its semicolon too.
    for (version, card, form) in
        [("4.0", CARD_4, format!("PHOTO:data:image/png;base64\\,{b64}")), ("3.0", CARD_3, format!("PHOTO;ENCODING=b;TYPE=PNG:{b64}"))]
    {
        let uid = format!("mc307-{}-{}", version.replace('.', ""), std::process::id());
        let href = format!("{}/{uid}.vcf", book.trim_end_matches('/'));
        let text = card.replace("UID-HERE", &uid);
        let put = http("PUT", &href, &[("Authorization", &basic(&auth)), ("Content-Type", "text/vcard; charset=utf-8")], text.as_bytes());
        assert!((200..300).contains(&put.status), "PUT {}: {}", put.status, put.text());
        let photos = || -> Vec<String> {
            let text = http("GET", &href, &[("Authorization", &basic(&auth))], b"").text();
            content_lines(&text).into_iter().filter(|l| prop(l) == "PHOTO").collect()
        };
        let synced = |app: &mut App, done: &dyn Fn(&App) -> bool| {
            for _ in 0..5 {
                app.sync_dav(&id);
                if done(app) {
                    break;
                }
            }
        };
        synced(&mut app, &|a| a.s.find_person(&uid).is_some());
        let email = app.s.find_person(&uid).expect("the card read").card.emails[0].value.clone();
        app.s.run("contact.update", &json!({"uid": uid, "photo": format!("data:image/png;base64,{b64}")})).unwrap();
        synced(&mut app, &|a| a.s.pim[&id].cards.iter().any(|k| k.card.uid == uid && !k.dirty));
        // One picture, all of it: as sent, or as the server writes it again (Stalwart makes a 3.0
        // card's a `data:` URI; Radicale escapes 4.0's semicolon).
        let kept = photos();
        assert!(kept.len() == 1 && kept[0].ends_with(&b64), "{version}: the one picture: {kept:?}");
        if kept != [form.clone()] {
            eprintln!("{version}: sent as {form:?}, the server has it as {kept:?}");
        }
        // Read from the server by MailCraft elsewhere (a data folder of its own): the person's photo.
        let mut other = App::open(&format!("card-pictures-{}", version.replace('.', "")), password);
        let other_id = other.add(json!({"email": account_email, "username": login, "password": password, "dav": server}));
        for _ in 0..5 {
            other.sync_dav(&other_id);
            if other.s.find_person(&uid).is_some() {
                break;
            }
        }
        other.s.want_photos(&[]);
        assert_eq!(other.s.photo(&email).as_deref(), Some(png), "{version}: read back as the photo");
        // Taken away.
        app.s.run("contact.update", &json!({"uid": uid, "photo": ""})).unwrap();
        synced(&mut app, &|a| a.s.pim[&id].cards.iter().any(|k| k.card.uid == uid && !k.dirty));
        assert!(photos().is_empty(), "{version}: gone from the server");
        app.s.run("contact.delete", &json!({"uid": uid})).unwrap();
        app.sync_dav(&id);
    }
}

/// Issue #421: a 3.0 card with a photo, kept on this computer since before MailCraft noted a
/// card's version (0.43 and older), is taken by the server when it's changed here, its photo with
/// it: Nextcloud answered HTTP 415, "ENCODING parameter is not valid in vCard 4." Run by hand with
/// `MAILCRAFT_REAL_CARDS`, as [`real_carddav_cards_keep_what_they_had`].
#[test]
#[ignore = "needs a real CardDAV server in MAILCRAFT_REAL_CARDS"]
fn real_carddav_takes_a_card_kept_without_its_version() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_CARDS") else {
        eprintln!("MAILCRAFT_REAL_CARDS isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_CARDS: server user password") };
    let (email, login) = user.split_once('=').unwrap_or((user, user));
    let auth = format!("{login}:{password}");
    let mut app = App::open("card-no-version", password);
    let id = app.add(json!({"email": email, "username": login, "password": password, "dav": server}));
    app.sync_dav(&id);
    let book = app.s.pim[&id].default_book().map(|b| b.id.clone()).expect("an address book on the server");
    let origin = server.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
    let book = if book.starts_with("http") { book } else { format!("{origin}{book}") };
    let uid = format!("mc421-{}", std::process::id());
    let href = format!("{}/{uid}.vcf", book.trim_end_matches('/'));
    let text = CARD_3.replace("UID-HERE", &uid);
    let put = http("PUT", &href, &[("Authorization", &basic(&auth)), ("Content-Type", "text/vcard; charset=utf-8")], text.as_bytes());
    assert!((200..300).contains(&put.status), "PUT {}: {}", put.status, put.text());
    let synced = |app: &mut App, done: &dyn Fn(&App) -> bool| {
        for _ in 0..5 {
            app.sync_dav(&id);
            if done(app) {
                break;
            }
        }
    };
    synced(&mut app, &|a| a.s.find_person(&uid).is_some());
    let card = app.s.pim_mut(&id).cards.iter_mut().find(|c| c.card.uid == uid).expect("the card read");
    let photo = mailcraft_engine::card_photo(&card.card).expect("its photo");
    card.card.version.clear();
    app.s.run("contact.update", &json!({"uid": uid, "title": "Head of story"})).unwrap();
    synced(&mut app, &|a| a.s.pim[&id].cards.iter().any(|k| k.card.uid == uid && !k.dirty));
    let text = http("GET", &href, &[("Authorization", &basic(&auth))], b"").text();
    let now = mailcraft_engine::model::vcard::parse(&text).remove(0);
    assert_eq!(now.title, "Head of story", "taken by the server:\n{text}");
    assert_eq!(mailcraft_engine::card_photo(&now), Some(photo), "{text}");
    app.s.run("contact.delete", &json!({"uid": uid})).unwrap();
    app.sync_dav(&id);
}
