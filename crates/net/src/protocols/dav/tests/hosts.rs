//! Where the calendar password goes: to the account's own servers alone, whatever a server, a
//! DNS answer or a redirect names.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

use super::*;
use crate::fakes::fake_dav::{INBOX, OUTBOX, PASSWORD, USER, serve};

/// What a test host answers: its status, its headers, its body.
type Answer = (&'static str, Vec<(&'static str, String)>, String);

/// A host of the test's own on this computer: each request answered by `answer` (its method,
/// its path and whether it came signed in) and logged as `METHOD path`, `+ signed` when it did.
fn host(answer: impl Fn(&str, &str, bool) -> Answer + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let heard = log.clone();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut s) = conn else { continue };
            let mut reader = BufReader::new(s.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap_or(0);
            let (mut signed, mut len) = (false, 0usize);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                signed |= lower.starts_with("authorization:");
                if let Some(v) = lower.strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            let _ = reader.read_exact(&mut body);
            let mut words = first.split_whitespace();
            let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or("/"));
            heard.lock().unwrap().push(format!("{method} {path}{}", if signed { " + signed" } else { "" }));
            let (status, headers, body) = answer(method, path, signed);
            let mut head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
            for (k, v) in headers {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
            let _ = s.write_all(format!("{head}\r\n{body}").as_bytes());
        }
    });
    (format!("http://127.0.0.1:{port}"), log)
}

/// A multistatus naming `principal` and `home` as the user's, whatever was asked.
fn names(principal: &str, home: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\" xmlns:c=\"{CALDAV}\"><d:response><d:href>/</d:href><d:propstat><d:prop>\
         <d:current-user-principal><d:href>{principal}</d:href></d:current-user-principal>\
         <c:calendar-home-set><d:href>{home}</d:href></c:calendar-home-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"
    )
}

fn signed(log: &Arc<Mutex<Vec<String>>>) -> usize {
    log.lock().unwrap().iter().filter(|l| l.ends_with("+ signed")).count()
}

/// Found in review: while looking, a host that answered without asking for a sign-in (one a
/// forged DNS answer named, with a certificate for its own name) was believed, and the home it
/// named, on any host, was where the password went from then on. Looking takes a principal and
/// a home only from an answer the password went with, from a host of the account's, and only on
/// a host of the account's.
#[test]
fn looking_believes_only_the_accounts_own_server() {
    // Answering without asking, naming itself: neither as someone else's host nor as the
    // account's own (its mail server is on it).
    let (unasked, unasked_log) = host(|_, _, _| ("207 Multi-Status", Vec::new(), names("/principal/", "/home/")));
    for mail_host in ["imap.studio.example", "127.0.0.1"] {
        let dav = Dav::new(USER, PASSWORD);
        dav.looking_for("riley@studio.example", mail_host);
        let found = dav.home_from(Kind::Calendars, &format!("{unasked}/.well-known/caldav")).unwrap();
        assert_eq!(found, None, "a 207 nobody signed in for, its mail server {mail_host}");
    }
    assert_eq!(signed(&unasked_log), 0);

    // The account's own, asking for the password, and naming a home on another host: not taken.
    let elsewhere = format!("http://localhost:{}/home/", unasked.rsplit(':').next().unwrap_or_default());
    let home = elsewhere.clone();
    let (own, own_log) = host(move |_, _, signed| match signed {
        false => ("401 Unauthorized", vec![("WWW-Authenticate", "Basic realm=\"cal\"".into())], String::new()),
        true => ("207 Multi-Status", Vec::new(), names("/principal/", &home)),
    });
    let dav = Dav::new(USER, PASSWORD);
    dav.looking_for("riley@studio.example", "127.0.0.1");
    assert_eq!(dav.home_from(Kind::Calendars, &format!("{own}/.well-known/caldav")).unwrap(), None, "{elsewhere}");
    assert!(signed(&own_log) >= 2, "asked, then signed in to: {:?}", own_log.lock().unwrap());

    // Its home on a host of its own, beside the one that asked (a provider's own server for the
    // user's calendars): taken. Read from the guard, as no test resolves a provider's names.
    let dav = Dav::new(USER, PASSWORD);
    dav.looking_for("riley@studio.example", "imap.provider.example");
    if let Some(g) = dav.guard.lock().unwrap().as_mut() {
        g.note_asked("caldav.provider.example");
    }
    let at = "https://caldav.provider.example/dav/";
    assert!(dav.believed(at, "https://dav.provider.example/home/", "home"));
    // Beside it but no service's name: a machine the provider may rent to anyone (found in the
    // eighth review), not taken.
    assert!(!dav.believed(at, "https://p42-caldav.provider.example/home/", "home"));
    assert!(dav.believed(at, "https://caldav.studio.example/home/", "home"));
    assert!(!dav.believed(at, "https://evil.example/home/", "home"));
    assert!(!dav.believed("https://dav2.provider.example/dav/", "https://dav2.provider.example/home/", "home"), "never asked");
    assert!(!dav.believed("https://evil.example/dav/", "https://caldav.provider.example/home/", "home"));
    // Not looking (the address the user gave): as the server says.
    dav.found();
    assert!(dav.believed("https://evil.example/dav/", "https://elsewhere.example/home/", "home"));
}

/// Found in review: a calendar request redirected to another site went on with the password.
/// It's sent on only to the same site, or a host of the account's own (an own domain's
/// `/.well-known/caldav` sending it on to its provider's server, as before).
#[test]
fn a_redirect_takes_the_password_only_to_the_accounts_own() {
    let (far, far_log) = host(|_, _, _| ("207 Multi-Status", Vec::new(), names("/principal/", "/home/")));
    let to = format!("http://localhost:{}/dav/", far.rsplit(':').next().unwrap_or_default());
    let (near, _) = host(move |_, _, _| ("301 Moved Permanently", vec![("Location", to.clone())], String::new()));
    let start = format!("{near}/.well-known/caldav");
    let refused = Dav::new(USER, PASSWORD).home_from(Kind::Calendars, &start).unwrap_err();
    assert!(refused.to_string().contains(guard::SENT_ON), "{refused}");
    assert_eq!(signed(&far_log), 0, "{:?}", far_log.lock().unwrap());
    // `localhost` the account's own: sent on.
    let dav = Dav::new(USER, PASSWORD).of_account("me@localhost", "imap.studio.example");
    assert!(dav.home_from(Kind::Calendars, &start).unwrap().is_some());
    assert!(signed(&far_log) >= 1);
}

/// Found in review: the scheduling outbox was asked wherever the server named it, with the
/// password. Only on the calendars' own server; elsewhere it's said.
#[test]
fn the_outbox_is_asked_only_on_the_calendars_server() {
    let other = serve();
    let server = serve();
    {
        let mut d = server.data.lock().unwrap();
        d.schedules = true;
        d.outbox_elsewhere = Some(format!("{}{OUTBOX}", other.base));
    }
    let home = format!("{}/dav/cal/", server.base);
    let dav = Dav::new(USER, PASSWORD);
    let said = dav.outbox(&home).unwrap_err().to_string();
    assert!(said.contains("not one of its own"), "{said}");
    server.data.lock().unwrap().outbox_elsewhere = None;
    assert_eq!(dav.outbox(&home).unwrap(), Some(format!("{}{OUTBOX}", server.base)));
    assert!(other.data.lock().unwrap().log.is_empty());
}

/// Found in review: a home kept before the looking was guarded was used as it was, so an
/// account already pointed at another's server went on sending it the password at every sync.
/// One that isn't where a home would be taken now is dropped and looked for again.
#[test]
fn a_home_kept_elsewhere_is_looked_for_again() {
    let mine = Where { email: "riley@studio.example", imap_host: "imap.provider.example", ..Default::default() };
    for (home, kept) in [
        ("https://caldav.provider.example/dav/cal/", true),
        ("https://dav.studio.example/cal/", true),
        ("https://evil.example/dav/cal/", false),
        ("https://studio.example.evil.example/cal/", false),
    ] {
        assert_eq!(syncing::stored(Some(home), &mine, None, None), (kept.then(|| home.to_string()), !kept), "{home}");
    }
    assert_eq!(syncing::stored(None, &mine, None, None), (None, false));

    // Found in the ninth review: `a.x.example` typed, sending MailCraft on to `b.x.example`, whose
    // principal named the home at `c.b.x.example`: taken there on that host's site, then dropped
    // at every sync. Kept on the site of the host it was found at; with no address given, or no
    // host found at, as before.
    let given = Some("https://a.x.example/dav/");
    let home = "https://c.b.x.example/cal/";
    assert_eq!(syncing::stored(Some(home), &mine, given, Some("b.x.example")), (Some(home.to_string()), false));
    assert_eq!(syncing::stored(Some(home), &mine, given, None), (None, true));
    assert_eq!(syncing::stored(Some(home), &mine, None, Some("b.x.example")), (None, true));
    assert_eq!(syncing::stored(Some("https://evil.example/cal/"), &mine, given, Some("b.x.example")), (None, true));

    // Found in the tenth review: a host found at that's only the account's own (a redirect to its
    // provider's `caldav.ovh.net`) took its neighbours, anyone's, for its own, and still did once
    // the account's address was another's. It covers the account's own hosts alone.
    let ovh = Where { email: "riley@studio.example", imap_host: "ssl0.ovh.net", ..Default::default() };
    let typed = Some("https://dav.studio.example/");
    assert_eq!(syncing::stored(Some("https://vps123456.ovh.net/cal/"), &ovh, typed, Some("caldav.ovh.net")), (None, true));
    assert_eq!(
        syncing::stored(Some("https://caldav.ovh.net/cal/"), &ovh, typed, Some("caldav.ovh.net")),
        (Some("https://caldav.ovh.net/cal/".to_string()), false)
    );
    let moved = Where { email: "riley@elsewhere.example", imap_host: "imap.elsewhere.example", ..Default::default() };
    assert_eq!(syncing::stored(Some("https://caldav.ovh.net/cal/"), &moved, typed, Some("caldav.ovh.net")), (None, true));

    // An address given: the home kept on another site than its is dropped, and found there again.
    let (server, other) = (serve(), serve());
    let elsewhere = format!("http://localhost:{}/dav/cal/", other.base.rsplit(':').next().unwrap_or_default());
    let given = format!("{}/dav/", server.base);
    let at = Where { email: USER, imap_host: "127.0.0.1", caldav: Some(&given), mails: true, ..Default::default() };
    let mut pim = Pim { caldav_home: Some(elsewhere), dav_checked: Some(100), ..Default::default() };
    pim.ensure_defaults();
    let out = sync(&Dav::new(USER, PASSWORD), &at, &pim, 200, mailcraft_model::zone::Zone::UTC).unwrap();
    assert_eq!(out.caldav_home, Some(format!("{}/dav/cal/", server.base)));
    assert!(other.data.lock().unwrap().log.is_empty(), "{:?}", other.data.lock().unwrap().log);
}

/// Found in review: the user's principal was taken wherever the calendar server named it, and
/// asked there with the password for the outbox, the inbox, the default calendar and the rooms.
/// Only on the calendars' own server; elsewhere it's said.
#[test]
fn a_principal_elsewhere_isnt_asked() {
    let (server, other) = (serve(), serve());
    {
        let mut d = server.data.lock().unwrap();
        d.schedules = true;
        d.principal_elsewhere = Some(other.base.clone());
    }
    let home = format!("{}/dav/cal/", server.base);
    let dav = Dav::new(USER, PASSWORD);
    for said in
        [dav.outbox(&home).unwrap_err(), dav.inbox(&home).unwrap_err(), dav.default_calendar(&home).unwrap_err(), dav.rooms(&home).unwrap_err()]
    {
        assert!(said.to_string().contains("not one of its own"), "{said}");
    }
    assert!(other.data.lock().unwrap().log.is_empty(), "{:?}", other.data.lock().unwrap().log);
    // Its own: as before.
    server.data.lock().unwrap().principal_elsewhere = None;
    assert_eq!(dav.outbox(&home).unwrap(), Some(format!("{}{OUTBOX}", server.base)));
}

/// Found in review: a calendar the home named on another server was read there, and written to,
/// with the password. Only those on the home's own server are taken.
#[test]
fn a_collection_elsewhere_isnt_read() {
    let (server, other) = (serve(), serve());
    server.data.lock().unwrap().collections_elsewhere = Some(other.base.clone());
    let home = format!("{}/dav/cal/", server.base);
    let dav = Dav::new(USER, PASSWORD);
    assert!(dav.all_collections(Kind::Calendars, &home).unwrap().iter().all(|c| c.href.starts_with(&server.base)));
    let at = Where { email: USER, imap_host: "127.0.0.1", mails: true, ..Default::default() };
    let mut pim = Pim { caldav_home: Some(home), dav_checked: Some(100), ..Default::default() };
    pim.ensure_defaults();
    let out = sync(&dav, &at, &pim, 200, mailcraft_model::zone::Zone::UTC).unwrap();
    assert!(out.calendars.as_ref().is_some_and(|c| c.iter().all(|c| c.id.starts_with(&server.base))), "{:?}", out.calendars);
    assert!(other.data.lock().unwrap().log.is_empty(), "{:?}", other.data.lock().unwrap().log);
}

/// Found in review: an address the user gave could name a principal or a home anywhere, and the
/// password went there. Taken on the given address's own site alone.
#[test]
fn a_given_address_names_nothing_elsewhere() {
    let (server, other) = (serve(), serve());
    server.data.lock().unwrap().principal_elsewhere = Some(format!("http://localhost:{}", other.base.rsplit(':').next().unwrap_or_default()));
    let dav = Dav::new(USER, PASSWORD);
    let said = dav.home_given(Kind::Calendars, &format!("{}/dav/", server.base)).unwrap_err().to_string();
    assert!(said.contains("another site than the address given"), "{said}");
    assert!(other.data.lock().unwrap().log.is_empty(), "{:?}", other.data.lock().unwrap().log);
    // On its own site: found.
    server.data.lock().unwrap().principal_elsewhere = None;
    assert_eq!(dav.home_given(Kind::Calendars, &format!("{}/dav/", server.base)).unwrap(), format!("{}/dav/cal/", server.base));
}

/// Found in review: a domain typed for the calendars, whose `/.well-known/caldav` sends
/// MailCraft on to its provider's server (a host of the account's), was refused once the home
/// was there, another site than the one typed; and a home kept there was looked for again at
/// every sync. Found, and kept.
#[test]
fn a_typed_domain_sent_on_to_the_accounts_provider_is_followed() {
    let (typed, provider) = (serve(), serve());
    let port = provider.base.rsplit(':').next().unwrap_or_default().to_string();
    typed.data.lock().unwrap().well_known_to = Some(format!("http://localhost:{port}/dav/"));
    let dav = Dav::new(USER, PASSWORD).of_account(USER, "localhost");
    let given = format!("{}/", typed.base);
    let home = format!("http://localhost:{port}/dav/cal/");
    assert_eq!(dav.home_given(Kind::Calendars, &given).unwrap(), home);
    let at = Where { email: USER, imap_host: "localhost", caldav: Some(&given), mails: true, ..Default::default() };
    let mut pim = Pim::default();
    pim.ensure_defaults();
    let first = sync(&dav, &at, &pim, 200, mailcraft_model::zone::Zone::UTC).unwrap();
    assert_eq!(first.caldav_home.as_deref(), Some(home.as_str()));
    (pim.caldav_home, pim.dav_checked) = (first.caldav_home, Some(first.checked));
    let next = sync(&dav, &at, &pim, 300, mailcraft_model::zone::Zone::UTC).unwrap();
    assert_eq!(next.caldav_home.as_deref(), Some(home.as_str()));
    assert!(next.homes_kept, "kept, not looked for again");
}

/// Found in the tenth review: a typed address sending MailCraft on to a host of the account's
/// took that host's whole site for the typed address's: a principal or home its neighbour, anyone's,
/// named was asked with the password. Its site counts only when it's on the typed address's.
#[test]
fn a_host_sent_on_to_doesnt_widen_the_typed_site() {
    assert!(!guard::reached_from(Some("dav.studio.example"), "caldav.ovh.net", "https://vps123456.ovh.net/dav/"));
    assert!(guard::reached_from(Some("a.x.example"), "b.x.example", "https://c.b.x.example/dav/"), "the ninth review's");
    assert!(!guard::reached_from(None, "b.x.example", "https://c.b.x.example/dav/"), "nothing typed");
}

/// Found in review: with the mail server at a dynamic DNS name (`alice.synology.me`), every name
/// under that service's was the account's own, and given the calendar password. Only its own.
#[test]
fn a_dynamic_dns_name_shares_nothing_with_its_neighbours() {
    for (mail, other) in [
        ("alice.synology.me", "bob.synology.me"),
        ("home.myfritz.net", "x.myfritz.net"),
        ("me.no-ip.biz", "you.no-ip.biz"),
        ("me.dyndns.info", "you.dyndns.info"),
        ("svc-1.run.app", "svc-2.run.app"),
        ("me.eu.org", "you.eu.org"),
        ("me.mooo.com", "you.mooo.com"),
        ("me.chickenkiller.com", "you.chickenkiller.com"),
        ("me.ddnss.de", "you.ddnss.de"),
        ("me.goip.de", "you.goip.de"),
        ("me.ipv64.net", "you.ipv64.net"),
        ("me.mywire.org", "you.mywire.org"),
        ("me.freeboxos.fr", "you.freeboxos.fr"),
        ("me.co.com", "you.co.com"),
        ("me.kiev.ua", "you.kiev.ua"),
        ("me.priv.hu", "you.priv.hu"),
        // Found in the ninth review: Synology's other names and No-IP's (each served by that
        // service's own name servers), whose neighbours a service's name doesn't make the
        // account's.
        ("alice.dscloud.me", "caldav.dscloud.me"),
        ("alice.diskstation.me", "caldav.diskstation.me"),
        ("alice.i234.me", "dav.i234.me"),
        ("alice.familyds.org", "caldav.familyds.org"),
        ("alice.dsmynas.net", "caldav.dsmynas.net"),
        ("me.servebeer.com", "caldav.servebeer.com"),
        ("me.myvnc.com", "dav.myvnc.com"),
        ("me.redirectme.net", "caldav.redirectme.net"),
        ("me.servegame.com", "calendar.servegame.com"),
        ("me.webhop.me", "caldav.webhop.me"),
        ("me.no-ip.co.uk", "caldav.no-ip.co.uk"),
    ] {
        let g = guard::Guard::new("riley@studio.example", mail);
        assert!(g.own(mail), "{mail}");
        assert!(!g.own(other), "{mail} / {other}");
    }
}

/// Found in review: a calendar address that sends MailCraft on to another server's ended the
/// whole sync, the contacts too, as a broken answer. It's said, with what to do, and the rest
/// syncs.
#[test]
fn a_redirect_refused_is_said_and_the_rest_syncs() {
    let (typed, other, contacts) = (serve(), serve(), serve());
    let port = other.base.rsplit(':').next().unwrap_or_default().to_string();
    typed.data.lock().unwrap().well_known_to = Some(format!("http://localhost:{port}/dav/"));
    let (given, books) = (format!("{}/", typed.base), format!("{}/dav/", contacts.base));
    let at = Where { email: USER, imap_host: "127.0.0.1", caldav: Some(&given), carddav: Some(&books), mails: true, ..Default::default() };
    let mut pim = Pim::default();
    pim.ensure_defaults();
    let out = sync(&Dav::new(USER, PASSWORD), &at, &pim, 200, mailcraft_model::zone::Zone::UTC).unwrap();
    assert_eq!(out.caldav_home, None);
    assert!(out.errors.iter().any(|e| e.contains("type its address")), "{:?}", out.errors);
    assert_eq!(out.carddav_home, Some(format!("{}/dav/card/", contacts.base)));
    assert!(other.data.lock().unwrap().log.is_empty(), "{:?}", other.data.lock().unwrap().log);
}

/// Found in review: an address typed could name a principal or a home on its own site alone,
/// not on another host of the account's (`dav.example.edu` naming `cal.example.edu`... of a
/// second domain the account's provider uses). Taken there too; elsewhere, refused as before.
#[test]
fn a_typed_address_may_name_the_accounts_own_hosts() {
    let (typed, own) = (serve(), serve());
    let port = own.base.rsplit(':').next().unwrap_or_default().to_string();
    typed.data.lock().unwrap().principal_elsewhere = Some(format!("http://localhost:{port}"));
    let given = format!("{}/dav/", typed.base);
    let said = Dav::new(USER, PASSWORD).home_given(Kind::Calendars, &given).unwrap_err().to_string();
    assert!(said.contains("another site than the address given"), "{said}");
    let dav = Dav::new(USER, PASSWORD).of_account(USER, "localhost");
    assert_eq!(dav.home_given(Kind::Calendars, &given).unwrap(), format!("http://localhost:{port}/dav/cal/"));
}

/// Found in review: the calendars of a mail service whose servers are under another name than
/// its addresses' (iCloud's `@me.com` on `caldav.icloud.com`, Yahoo's other domains), or under a
/// mail server deeper than one level (`imap.mail.me.com`, an iCloud+ address at one's own domain
/// too), were taken for someone else's, and stopped syncing without a word. Taken as the
/// account's, with the rest still refused; and a name above a mail server is never taken for the
/// account's (found in the seventh review: a hosting company's, `ovh.net` above `ssl0.ovh.net`,
/// took its customers' machines for the account's).
#[test]
fn a_mail_services_own_servers_are_the_accounts() {
    for (email, mail, host, own) in [
        ("riley@me.com", "imap.mail.me.com", "caldav.icloud.com", true),
        ("riley@me.com", "imap.mail.me.com", "p42-caldav.icloud.com", true),
        ("riley@mac.com", "imap.mail.me.com", "contacts.icloud.com", true),
        ("riley@icloud.com", "imap.mail.me.com", "caldav.icloud.com", true),
        ("riley@ymail.com", "imap.mail.yahoo.com", "caldav.calendar.yahoo.com", true),
        ("riley@yahoo.co.uk", "imap.mail.yahoo.com", "caldav.calendar.yahoo.com", true),
        ("riley@yahoo.co.uk", "imap.mail.yahoo.co.uk", "caldav.calendar.yahoo.com", true),
        ("riley@yahoo.com", "imap.mail.yahoo.com", "carddav.address.yahoo.com", true),
        ("riley@studio.example", "imap.mail.me.com", "p42-caldav.icloud.com", true),
        ("riley@studio.example", "imap.mail.yahoo.com", "caldav.calendar.yahoo.com", true),
        ("riley@studio.example", "imap.mail.provider.example", "smtp.mail.provider.example", true),
        ("riley@studio.example", "ssl0.ovh.net", "x.vps.ovh.net", false),
        ("riley@studio.example", "ssl0.ovh.net", "vps-x.vps.ovh.net", false),
        ("riley@studio.example", "imap.secureserver.net", "ip-1.ip.secureserver.net", false),
        ("riley@studio.example", "mail.your-server.de", "x.clients.your-server.de", false),
        ("riley@studio.example", "imap.mail.provider.example", "vps1.vps.provider.example", false),
        ("riley@studio.example", "imap.mail.provider.example", "caldav.provider.example", false),
        ("riley@studio.example", "mail.app.cloudapp.azure.com", "evil.app.cloudapp.azure.com", false),
        ("riley@studio.example", "mail.app.cloudapp.net", "evil.app.cloudapp.net", false),
        ("riley@yahoo.co.jp", "imap.mail.yahoo.co.jp", "caldav.calendar.yahoo.com", false),
        ("riley@me.com", "imap.mail.me.com", "caldav.evil.example", false),
        ("riley@me.com", "imap.mail.me.com", "caldav.yahoo.com", false),
        ("riley@gmail.com", "imap.gmail.com", "caldav.icloud.com", false),
        ("riley@studio.example", "imap.mail.provider.example", "caldav.other.example", false),
        ("riley@studio.example", "imap.mail.provider.co.uk", "dav.other.co.uk", false),
        ("riley@studio.example", "alice.synology.me", "bob.synology.me", false),
        // Found in the eighth review: beside the mail server, only a service's own server (not a
        // machine its provider rents to anyone); the name it's under, the provider's; never a
        // host under the mail server (a customer's own, as Uberspace gives), nor further up.
        ("riley@fastmail.com", "imap.fastmail.com", "caldav.fastmail.com", true),
        ("riley@studio.example", "imap.fastmail.com", "carddav.fastmail.com", true),
        ("riley@studio.example", "ssl0.ovh.net", "ovh.net", true),
        ("riley@studio.example", "ssl0.ovh.net", "vps123456.ovh.net", false),
        ("riley@studio.example", "w0654321.kasserver.com", "w0123456.kasserver.com", false),
        ("riley@studio.example", "mail.your-server.de", "dedi123.your-server.de", false),
        ("riley@studio.example", "andromeda.uberspace.de", "riley.andromeda.uberspace.de", false),
        ("riley@studio.example", "imap.mail.provider.example", "provider.example", false),
        ("riley@studio.example", "imap.provider.example", "p42-caldav.provider.example", false),
    ] {
        assert_eq!(guard::Guard::new(email, mail).own(host), own, "{email} {mail} {host}");
    }
    let me = Where { email: "riley@me.com", imap_host: "imap.mail.me.com", ..Default::default() };
    let home = "https://p42-caldav.icloud.com/123/calendars/";
    assert_eq!(syncing::stored(Some(home), &me, None, None), (Some(home.to_string()), false));
}

/// Found in review: a home kept, dropped as not the account's, and found nowhere else synced
/// nothing without a word. It's said, with what to do.
#[test]
fn a_home_dropped_and_not_found_is_said() {
    let at = Where { email: USER, imap_host: "127.0.0.1", mails: true, ..Default::default() };
    let mut pim = Pim { caldav_home: Some("https://evil.example/dav/cal/".into()), dav_checked: Some(100), ..Default::default() };
    pim.ensure_defaults();
    let out = sync(&Dav::new(USER, PASSWORD), &at, &pim, 200, mailcraft_model::zone::Zone::UTC).unwrap();
    assert_eq!(out.caldav_home, None);
    assert!(out.errors.iter().any(|e| e.starts_with("Calendars: their server, evil.example, isn't one of the account's")), "{:?}", out.errors);
}

/// Found in review: a home typed without its last slash synced, its redirect followed, and the
/// free/busy times, the rooms and the work time failed, theirs refused. Followed on the calendars'
/// own server, so many times; never to another.
#[test]
fn a_home_without_its_last_slash_gives_times_and_rooms_too() {
    let server = serve();
    let home = format!("{}/dav/cal", server.base);
    {
        let mut d = server.data.lock().unwrap();
        d.schedules = true;
        d.moved.insert("/dav/cal".into(), "/dav/cal/".into());
        d.moved.insert("/dav/inbox".into(), INBOX.into());
    }
    let dav = Dav::new(USER, PASSWORD);
    assert_eq!(dav.outbox(&home).unwrap().as_deref(), Some(format!("{}{OUTBOX}", server.base).as_str()));
    assert_eq!(dav.inbox(&home).unwrap().as_deref(), Some(format!("{}{INBOX}", server.base).as_str()));
    dav.rooms(&home).unwrap();
    // A change is sent on as it is.
    let work = mailcraft_model::pim::work_hours::WorkHours { periods: vec![Default::default()], ..Default::default() };
    dav.set_work_time(&home, &format!("{}/dav/inbox", server.base), &work, None, 1_800_000_000).unwrap().unwrap();
    assert!(dav.work_time(&home, &format!("{}/dav/inbox", server.base), 1_800_000_000).unwrap().is_some());
    // Round in circles: said, and it ends.
    server.data.lock().unwrap().moved.insert("/dav/cal/".into(), "/dav/cal".into());
    let e = dav.outbox(&home).unwrap_err().to_string();
    assert!(e.contains("too many redirects"), "{e}");
    // To another server: said, and never asked.
    let (other, heard) = host(|_, _, _| ("207 Multi-Status", Vec::new(), String::new()));
    server.data.lock().unwrap().moved.insert("/dav/cal".into(), format!("{other}/dav/cal/"));
    let e = dav.outbox(&home).unwrap_err().to_string();
    assert!(e.contains("sent MailCraft elsewhere (HTTP 301)"), "{e}");
    assert!(heard.lock().unwrap().is_empty(), "{:?}", heard.lock().unwrap());
}

/// An address a redirected answer names by its place is taken from where it was answered.
#[test]
fn a_redirected_answers_addresses_are_from_where_it_was_answered() {
    let (base, _) = host(|_, path, _| {
        let named = |prop: &str, href: &str| {
            let ns = "xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"";
            let body = format!(
                "<d:multistatus {ns}><d:response><d:href>x</d:href><d:propstat><d:prop><{prop}><d:href>{href}</d:href></{prop}></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"
            );
            ("207 Multi-Status", Vec::new(), body)
        };
        match path {
            "/cal" => ("301 Moved Permanently", vec![("Location", "/dav/cal/".to_string())], String::new()),
            "/dav/cal/" => named("d:current-user-principal", "me/"),
            "/dav/cal/me/" => named("c:schedule-outbox-URL", "outbox/"),
            _ => ("404 Not Found", Vec::new(), String::new()),
        }
    });
    let dav = Dav::new(USER, PASSWORD);
    assert_eq!(dav.outbox(&format!("{base}/cal")).unwrap(), Some(format!("{base}/dav/cal/me/outbox/")));
}

/// Issue #535: iCloud offers its own scheme first and Basic after it, and is signed in to with
/// Basic. A server that offers nothing MailCraft has is said to, not taken for a wrong password.
#[test]
fn a_scheme_mailcraft_doesnt_have_is_passed_over_and_said_when_its_the_only_one() {
    let apples = || ("WWW-Authenticate", "X-MobileMe-AuthToken realm=\"MMCalDav\"".to_string());
    let (url, _) = host(move |_, _, signed| {
        if signed {
            ("207 Multi-Status", vec![], names("/me/", "/me/calendars/"))
        } else {
            ("401 Unauthorized", vec![apples(), ("WWW-Authenticate", "Basic realm=\"MMCalDav\"".into())], String::new())
        }
    });
    assert_eq!(Dav::new(USER, PASSWORD).home_given(Kind::Calendars, &url).unwrap(), format!("{url}/me/calendars/"));
    let why = |headers: Vec<(&'static str, String)>| {
        let (url, _) = host(move |_, _, _| ("401 Unauthorized", headers.clone(), String::new()));
        Dav::new(USER, PASSWORD).home_given(Kind::Calendars, &url).unwrap_err().to_string()
    };
    let alone = why(vec![apples()]);
    assert!(alone.contains("offers no way to sign in that MailCraft has (it offers x-mobileme-authtoken)"), "{alone}");
    for refused in [why(vec![]), why(vec![apples(), ("WWW-Authenticate", "Basic realm=\"x\"".into())])] {
        assert!(refused.contains("refused the user name or password"), "{refused}");
    }
}

/// Issue #535: iCloud's one address given for both is only its calendars' server: contacts are
/// looked for on theirs. An address with a path, and any other server, is asked as given.
#[test]
fn icloud_contacts_are_looked_for_on_their_own_server() {
    let at = guard::other_kinds_server;
    assert_eq!(at(Kind::Contacts, "https://caldav.icloud.com/").as_deref(), Some("https://contacts.icloud.com/"));
    assert_eq!(at(Kind::Calendars, "https://contacts.icloud.com/").as_deref(), Some("https://caldav.icloud.com/"));
    for as_given in [
        "https://contacts.icloud.com/",
        "https://caldav.icloud.com/1234/carddavhome/",
        "https://caldav.icloud.com.example/",
        "https://caldav.example/",
    ] {
        assert_eq!(at(Kind::Contacts, as_given), None, "{as_given}");
    }
}

/// Found in review: with only iCloud's calendar address given, an Apple ID at another domain had
/// no contacts. Theirs is looked for, and the home found there is kept.
#[test]
fn icloud_contacts_are_kept_with_only_the_calendars_address_given() {
    let at = |caldav| Where {
        email: "riley@studio.example",
        username: "",
        others: &[],
        imap_host: "mail.studio.example",
        caldav,
        carddav: None,
        mails: true,
        own_sign_in: false,
    };
    let home = "https://p42-contacts.icloud.com/123/carddavhome/";
    assert_eq!(syncing::stored(Some(home), &at(Some("caldav.icloud.com")), None, None), (Some(home.to_string()), false));
    assert_eq!(syncing::stored(Some(home), &at(Some("https://caldav.example/")), None, None), (None, true));
    assert_eq!(syncing::stored(Some(home), &at(None), None, None), (None, true));
}
