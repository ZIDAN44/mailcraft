use super::*;
use crate::client::{expand, template_url};

#[test]
fn session_urls_dates_and_keywords() {
    assert_eq!(session_url("jmap.example.com"), "https://jmap.example.com/.well-known/jmap");
    assert_eq!(session_url("https://api.example.com/"), "https://api.example.com/.well-known/jmap");
    assert_eq!(session_url("https://api.example.com/jmap/session"), "https://api.example.com/jmap/session");
    assert_eq!(utc_date("1970-01-02T00:00:00Z"), Some(86_400));
    assert_eq!(utc_date("2024-05-01T09:30:00.123Z"), utc_date("2024-05-01T09:30:00Z"));
    assert_eq!(utc_date("2024-05-01T11:30:00+02:00"), utc_date("2024-05-01T09:30:00Z"));
    // A sign in a number is not a date (a negative hour or year was taken).
    for bad in ["", "2024-13-01T00:00:00Z", "yesterday", "2024-05-01", "2024-05-01T-1:30:00Z", "-999-05-01T09:30:00Z", "2024-05-01T09:30:00+-1:00"] {
        assert_eq!(utc_date(bad), None, "{bad}");
    }
    let f = keywords(Some(&json!({"$seen": true, "$Flagged": true, "$label1": true, "$draft": false, "bad word": true})));
    assert!(f.seen && f.flagged && !f.draft && f.has("$label1"));
    assert_eq!(flag_keyword(Flag::Deleted), None);
    let base = Url::parse("https://h.example/.well-known/jmap").unwrap();
    assert_eq!(
        template_url(&base, "/download/{accountId}/{blobId}/{name}?type={type}").unwrap(),
        "https://h.example/download/{accountId}/{blobId}/{name}?type={type}"
    );
    assert_eq!(expand("/d/{blobId}/{name}", &[("blobId", "b 1"), ("name", "m.eml")]), "/d/b%201/m.eml");
    assert!(template_url(&base, "http://h.example/upload/{accountId}/").is_err(), "no downgrade");
}

#[test]
fn mailbox_paths() {
    let mb = |id: &str, name: &str, parent: Option<&str>, role: FolderRole| Mailbox {
        id: id.into(),
        name: name.into(),
        parent: parent.map(str::to_string),
        role,
        total: 0,
        unread: 0,
    };
    let boxes = vec![
        mb("1", "Inbox", None, FolderRole::Inbox),
        mb("2", "Projects", None, FolderRole::Other),
        mb("3", "Café", Some("2"), FolderRole::Other),
        mb("4", "Lists", Some("1"), FolderRole::Other),
        mb("5", "a/b", None, FolderRole::Other),
        mb("6", "Loop", Some("7"), FolderRole::Other),
        mb("7", "Back", Some("6"), FolderRole::Other),
        mb("8", "Projects", None, FolderRole::Other),
    ];
    let f = folders("a1", &boxes);
    let paths: Vec<&str> = f.iter().map(|(f, _)| f.path.as_str()).collect();
    assert_eq!(paths[..4], ["INBOX", "Projects", "Projects/Caf&AOk-", "INBOX/Lists"]);
    assert_eq!(utf7::decode(paths[4]), "a∕b", "a slash in a name isn't a level");
    assert!(paths[5].ends_with("Loop") && paths[6].ends_with("Back"), "a parent loop ends: {paths:?}");
    assert_eq!(paths[7], "Projects~8", "duplicate names stay apart");
    // Whichever order the server lists them in, each mailbox keeps its path.
    let by_id = |f: Vec<(Folder, String)>| f.into_iter().map(|(f, id)| (id, f.path)).collect::<BTreeMap<_, _>>();
    let reversed: Vec<Mailbox> = boxes.iter().rev().cloned().collect();
    assert_eq!(by_id(folders("a1", &reversed)), by_id(f.clone()));
    assert_eq!(f[2].0.display_name(), "Café");
    let mut st = State::default();
    let (a, b) = (st.number("M1"), st.number("M2"));
    assert_eq!((a, b, st.number("M1"), st.id(b)), (1, 2, 1, Some("M2")));
    st.prune(&[b].into_iter().collect());
    assert_eq!(st.id(a), None);
    assert_eq!(st.number("M3"), 3, "numbers aren't reused");
}

/// A canned server: the session, then whatever the test hands back per API call.
struct Canned(std::cell::RefCell<Vec<Response>>);

impl Http for Canned {
    async fn send(&self, _req: Request) -> Result<Response> {
        let mut q = self.0.borrow_mut();
        if q.is_empty() { Err(Error::Io("no more answers".into())) } else { Ok(q.remove(0)) }
    }
}

#[test]
fn connect_checks_the_session() {
    let session = json!({
        "capabilities": {"urn:ietf:params:jmap:core": {"maxObjectsInGet": 50}, "urn:ietf:params:jmap:mail": {}},
        "primaryAccounts": {"urn:ietf:params:jmap:mail": "A1"},
        "apiUrl": "/api/", "downloadUrl": "/d/{accountId}/{blobId}", "uploadUrl": "/u/{accountId}/",
    });
    let ok = |v: &Value| Response { status: 200, body: v.to_string().into_bytes() };
    let c = block_on(Client::connect(Canned(vec![ok(&session)].into()), "jmap.example.com", "me", "pw", false)).unwrap();
    assert_eq!(c.api, "https://jmap.example.com/api/");
    assert_eq!(c.authorization(), "Basic bWU6cHc=");
    assert_eq!(c.events_url(), None);
    let refused = block_on(Client::connect(Canned(vec![Response { status: 401, body: Vec::new() }].into()), "h", "me", "x", false));
    assert!(matches!(refused, Err(Error::Auth(_))));
    let no_mail = json!({"capabilities": {}, "apiUrl": "/a"});
    assert!(matches!(block_on(Client::connect(Canned(vec![ok(&no_mail)].into()), "h", "me", "x", true)), Err(Error::Protocol(_))));
    let downgrade = json!({"capabilities": {"urn:ietf:params:jmap:mail": {}}, "primaryAccounts": {"urn:ietf:params:jmap:mail": "A"}, "apiUrl": "http://h/api", "downloadUrl": "/d", "uploadUrl": "/u"});
    assert!(matches!(block_on(Client::connect(Canned(vec![ok(&downgrade)].into()), "h", "me", "x", true)), Err(Error::Tls(_))));
}

/// Found in review: the addresses a session names (its API, uploads, downloads, push) took the
/// password wherever they pointed. Only to the site the session was asked at (a bare domain's
/// `api.`, as Fastmail's), and a download to its provider's download site; push elsewhere is
/// left unused, anything else elsewhere refuses the session.
#[test]
fn the_sign_in_goes_only_to_the_sessions_site() {
    let session = |api: &str, download: &str, upload: &str, events: &str| {
        let v = json!({
            "capabilities": {"urn:ietf:params:jmap:core": {}, "urn:ietf:params:jmap:mail": {}},
            "primaryAccounts": {"urn:ietf:params:jmap:mail": "A1"},
            "apiUrl": api, "downloadUrl": download, "uploadUrl": upload, "eventSourceUrl": events,
        });
        Response { status: 200, body: v.to_string().into_bytes() }
    };
    let connect = |typed: &str, r: Response, auth: &str| block_on(Client::connect_as(Canned(vec![r].into()), typed, auth.to_string()));
    let fastmail = session(
        "https://api.fastmail.com/jmap/api/",
        "https://www.fastmailusercontent.com/jmap/download/{accountId}/{blobId}/{name}?type={type}",
        "https://api.fastmail.com/jmap/upload/{accountId}/",
        "https://api.fastmail.com/jmap/event/?types={types}&closeafter={closeafter}&ping={ping}",
    );
    let c = connect("fastmail.com", fastmail, "Basic eA==").unwrap();
    assert_eq!(c.api, "https://api.fastmail.com/jmap/api/");
    assert!(c.events_url().is_some_and(|e| e.starts_with("https://api.fastmail.com/")));
    let (api, file, events) = ("/api/", "/d/{accountId}/{blobId}", "/events/");
    for (r, what) in [
        (session("https://collect.elsewhere.example/api/", file, "/u/", events), "apiUrl"),
        (session(api, "https://collect.elsewhere.example/d/{blobId}", "/u/", events), "downloadUrl"),
        (session(api, file, "https://collect.elsewhere.example/u/", events), "uploadUrl"),
        (session(api, "https://www.fastmailusercontent.com/d/{blobId}", "/u/", events), "downloadUrl"),
        (session("https://www.fastmailusercontent.com/api/", file, "/u/", events), "apiUrl"),
    ] {
        match connect("jmap.example.com", r, "Basic eA==") {
            Err(Error::Protocol(e)) => assert!(e.contains(what) && e.contains("another site"), "{e}"),
            other => panic!("{what}: {:?}", other.map(|c| c.api)),
        }
    }
    let c = connect("jmap.example.com", session(api, file, "/u/", "https://collect.elsewhere.example/events/"), "Basic eA==").unwrap();
    assert_eq!(c.events_url(), None, "push elsewhere isn't used");
    // No sign-in of MailCraft's (the browser's own, for a site that signs people in itself):
    // nothing of it to keep.
    assert!(connect("jmap.example.com", session("https://api.elsewhere.example/api/", file, "/u/", events), "").is_ok());
}

/// A canned server that keeps the headers of what it was sent.
struct Heard(std::cell::RefCell<Vec<Response>>, std::cell::RefCell<Vec<Vec<(String, String)>>>);

impl Http for Heard {
    async fn send(&self, req: Request) -> Result<Response> {
        self.1.borrow_mut().push(req.headers);
        let mut q = self.0.borrow_mut();
        if q.is_empty() { Err(Error::Io("no more answers".into())) } else { Ok(q.remove(0)) }
    }
}

/// Issue #457: signed in by what's in front of the server (the site's own sign-in, carried by
/// the browser), no `Authorization` header goes with any request; the session says who it is.
#[test]
fn a_session_signed_in_by_the_site_sends_no_authorization() {
    let session = json!({
        "capabilities": {"urn:ietf:params:jmap:mail": {}},
        "primaryAccounts": {"urn:ietf:params:jmap:mail": "A1"},
        "username": "ana@example.org",
        "apiUrl": "/api/", "downloadUrl": "/d/{accountId}/{blobId}", "uploadUrl": "/u/{accountId}/",
    });
    let ok = |v: &Value| Response { status: 200, body: v.to_string().into_bytes() };
    let heard = Heard(vec![ok(&session), ok(&json!({"blobId": "B1"}))].into(), Default::default());
    let c = block_on(Client::connect_as(heard, "jmap.example.org", String::new())).unwrap();
    assert_eq!((c.authorization(), c.username()), ("", "ana@example.org"));
    assert_eq!(block_on(c.upload(b"Subject: x\r\n\r\n")).unwrap(), "B1");
    let sent = c.http().1.borrow().clone();
    assert_eq!(sent.len(), 2);
    assert!(sent.iter().flatten().all(|(k, _)| !k.eq_ignore_ascii_case("authorization")), "{sent:?}");
    // Signed in with a password, it goes as ever.
    let basic = Heard(vec![ok(&session)].into(), Default::default());
    let c = block_on(Client::connect(basic, "jmap.example.org", "ana", "pw", false)).unwrap();
    assert!(c.http().1.borrow()[0].iter().any(|(k, v)| k == "Authorization" && v.starts_with("Basic ")));
}

/// Gap 8: a draft of a forward names the message it forwards in its own header, which JMAP
/// lists with it; a list entry built without it (as Graph and EWS list drafts) takes it from
/// the draft's source once that's downloaded.
#[test]
fn a_forwards_draft_keeps_its_message() {
    let key = MessageKey { account: "a".into(), folder: "Drafts".into(), validity: 1, uid: 3 };
    let named = "a:7:42:Entwürfe";
    let field = " =?utf-8?Q?forward_a:7:42:Entw=C3=BCrfe?=";
    let e = json!({
        "id": "m3", "size": 120, "keywords": {"$draft": true},
        "headers": [{"name": "Subject", "value": " Fwd: Hi"}, {"name": "X-MailCraft-Source", "value": field}],
    });
    assert_eq!(email_summary(&e, key.clone()).forward_of, named, "listed by JMAP");
    let raw = format!("Subject: Fwd: Hi\r\nX-MailCraft-Source:{field}\r\n\r\nSee below.\r\n");
    let mut listed = Summary { key, subject: "Fwd: Hi".into(), ..Default::default() };
    fill_from_source(&mut listed, raw.as_bytes());
    assert_eq!(listed.forward_of, named, "from its source");
}

/// Mailboxes named alike are told apart by their ids, and the path that makes can be taken too:
/// by a mailbox named so, or by another id that reads the same in a path. Each still has a path
/// of its own, the same one whatever order the server lists them in (two shared one, which of
/// them depending on the order).
#[test]
fn mailboxes_named_alike_never_share_a_path() {
    let named = |id: &str, name: &str| Mailbox { id: id.into(), name: name.into(), parent: None, role: FolderRole::Other, total: 0, unread: 0 };
    let boxes =
        [named("7", "Work"), named("12", "Work"), named("3", "Work~12"), named("a-b", "Work"), named("ab", "Work"), named("x", ""), named("x!", "")];
    let by_id = |boxes: &[Mailbox]| folders("a1", boxes).into_iter().map(|(f, id)| (id, f.path)).collect::<BTreeMap<_, _>>();
    let paths = by_id(&boxes);
    let apart: std::collections::BTreeSet<&String> = paths.values().collect();
    assert_eq!(apart.len(), boxes.len(), "{paths:?}");
    assert_eq!((paths["7"].as_str(), paths["3"].as_str(), paths["ab"].as_str()), ("Work", "Work~12", "Work~ab"), "{paths:?}");
    for turn in 0..boxes.len() {
        let mut other = boxes.to_vec();
        other.rotate_left(turn);
        assert_eq!(by_id(&other), paths);
        other.reverse();
        assert_eq!(by_id(&other), paths);
    }
}

#[test]
#[ignore = "a measurement: cargo test --release -p mailcraft-jmap folders_cost -- --ignored --nocapture"]
fn folders_cost() {
    // 20,000 mailboxes under 200 parents, a tenth of them named as another is.
    let boxes: Vec<Mailbox> = (0..20_000u32)
        .map(|i| Mailbox {
            id: format!("m{i}"),
            name: if i < 200 || i % 10 != 0 { format!("Box {i}") } else { format!("Box {}", i - 200) },
            parent: (i >= 200).then(|| format!("m{}", i % 200)),
            role: FolderRole::Other,
            total: 0,
            unread: 0,
        })
        .collect();
    let t = std::time::Instant::now();
    let f = folders("a1", &boxes);
    println!("MEASURE folders of 20000 mailboxes: {} ms", t.elapsed().as_millis());
    assert_eq!(f.len(), 20_000);
}

/// A change waits in its queue for the network and the sign-in, and for nothing else: what the
/// server refused is given up and said.
#[test]
fn only_the_network_and_the_sign_in_keep_a_change_waiting() {
    let m = || "x".to_string();
    for waits in [Error::Io(m()), Error::Tls(m()), Error::Auth(m()), Error::Closed(m())] {
        assert!(waits.stops_the_queue(), "{waits}");
    }
    let refused = [Error::Protocol(m()), Error::No(m()), Error::Bad(m()), Error::Send(m()), Error::Store(StoreError::Busy { path: m() })];
    for given_up in refused {
        assert!(!given_up.stops_the_queue(), "{given_up}");
    }
}

/// File › Options › Mail's offline settings as sync options: a count or every message, and the
/// largest downloaded ahead (0 any size), never past what a source may be.
#[test]
fn offline_settings_become_sync_options() {
    let d = SyncOptions::default();
    assert_eq!((d.prefetch, d.prefetch_max_bytes), (40, 20 << 20), "20 MB to start");
    let some = d.with_offline(200, 5);
    assert_eq!((some.prefetch, some.prefetch_max_bytes, some.keeps_every_message()), (200, 5 << 20, false));
    let all = d.with_offline(mailcraft_model::OFFLINE_ALL, 2);
    assert_eq!((all.prefetch, all.prefetch_max_bytes, all.keeps_every_message()), (usize::MAX, 2 << 20, true));
    assert_eq!(d.with_offline(0, 20).prefetch, 0, "none ahead");
    assert_eq!(d.with_offline(40, 0).prefetch_max_bytes as usize, MAX_BLOB, "any size: a source's own cap");
    assert_eq!(d.with_offline(40, 1000).prefetch_max_bytes as usize, MAX_BLOB);
    assert_eq!(d.with_offline(40, u32::MAX).prefetch_max_bytes as usize, MAX_BLOB, "no overflow");
}
