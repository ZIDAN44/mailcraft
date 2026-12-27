//! Feeds read from a server on this computer: whole, not again while unchanged, redirected,
//! refused, too large, too slow, and through the pool several at once.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mailcraft_model::feed::Feed;
use mailcraft_model::{Event, Job};

use super::*;

const RSS: &str =
    "<rss><channel><title>Harbour</title><item><title>Ferry back</title><link>/ferry</link><guid isPermaLink='false'>1</guid></item></channel></rss>";

type Seen = Arc<Mutex<Vec<Vec<String>>>>;

/// A server answering each request by its path, keeping the requests' header lines.
fn serve() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Seen::default();
    let kept = seen.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let kept = kept.clone();
            std::thread::spawn(move || {
                let mut lines = Vec::new();
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                loop {
                    let mut l = String::new();
                    if reader.read_line(&mut l).unwrap_or(0) == 0 || l.trim().is_empty() {
                        break;
                    }
                    lines.push(l.trim().to_string());
                }
                let path = lines.first().and_then(|l| l.split(' ').nth(1)).unwrap_or_default().to_string();
                let cached = lines.iter().any(|l| l == "If-None-Match: \"v1\"");
                kept.lock().unwrap().push(lines.clone());
                let ok = |more: &str, body: &str| format!("HTTP/1.1 200 OK\r\n{more}Content-Length: {}\r\n\r\n{body}", body.len());
                let sent = lines.iter().find_map(|l| l.strip_prefix("Authorization: ").map(str::to_string)).unwrap_or_default();
                let basic = sent == format!("Basic {}", mailcraft_model::base64::encode(b"me:pw"));
                let hashed = sent.starts_with("Digest username=\"me\"") && !sent.contains("pw");
                let asks = |how: &str| format!("HTTP/1.1 401 No\r\nWWW-Authenticate: {how}\r\nContent-Length: 0\r\n\r\n");
                let to = |place: &str| format!("HTTP/1.1 302 Found\r\nSet-Cookie: who=you\r\nLocation: {place}\r\nContent-Length: 0\r\n\r\n");
                let answer = match path.as_str() {
                    p if p.starts_with("/to?") => to(p.trim_start_matches("/to?")),
                    "/feed" if cached => "HTTP/1.1 304 Not Modified\r\n\r\n".to_string(),
                    "/feed" => ok("Set-Cookie: who=you\r\nETag: \"v1\"\r\nLast-Modified: Wed, 28 Oct 2026 10:00:00 GMT\r\n", RSS),
                    "/cut" => ok("ETag: \"v1\"\r\n", RSS.split("</channel>").next().unwrap()),
                    "/moved" => to("/feed"),
                    "/old/feed" => to("/new/feed"),
                    "/new/feed" => ok("", &RSS.replace("/ferry", "ferry")),
                    "/round" => to("/round"),
                    "/elsewhere" => to(&format!("http://localhost:{port}/feed")),
                    "/file" => to("file:///etc/passwd"),
                    "/page" => ok(
                        "Content-Type: text/html\r\n",
                        "<!doctype html><title>Harbour</title><link rel=alternate type=application/rss+xml href=/feed>",
                    ),
                    "/json" => ok("", "{}"),
                    "/stuck" => "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nso".to_string(),
                    "/huge" => format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n<rss>", MAX_FEED_BYTES + 1),
                    "/endless" => "HTTP/1.1 200 OK\r\n\r\n<rss><channel><title>".to_string(),
                    "/private" | "/private.mp3" if basic => ok("", if path == "/private" { RSS } else { "sound" }),
                    "/hashed" if hashed => ok("", RSS),
                    "/private" | "/private.mp3" => asks("Basic realm=\"x\""),
                    "/hashed" => asks("Digest realm=\"x\", nonce=\"n1\", qop=\"auth\", Basic realm=\"x\""),
                    "/kerberos" => asks("Negotiate"),
                    "/to-private" => to("/private"),
                    "/away-private" => to(&format!("http://localhost:{port}/private")),
                    "/sound" => ok("", "sound"),
                    "/short" => "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nso".to_string(),
                    "/busy" => "HTTP/1.1 503 Later\r\nContent-Length: 0\r\n\r\n".to_string(),
                    _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string(),
                };
                let _ = conn.write_all(answer.as_bytes());
                // A little at a time, for as long as anyone listens.
                if path == "/stuck" {
                    std::thread::sleep(Duration::from_secs(20));
                }
                while path == "/endless" && conn.write_all(b"x").is_ok() {
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), seen)
}

fn at(url: &str) -> FeedSource {
    FeedSource { id: "f1".into(), url: url.into(), ..Default::default() }
}

fn read(url: &str) -> (Feed, String, String) {
    match fetch(&at(url), None, "", "") {
        FeedRead::Read { feed, etag, modified } => (*feed, etag, modified),
        other => panic!("{url}: {other:?}"),
    }
}

fn failed(r: FeedRead) -> String {
    match r {
        FeedRead::Failed { error } => error,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_feed_is_read_and_not_again_while_unchanged() {
    let (base, seen) = serve();
    let url = format!("{base}/feed");
    let (feed, etag, modified) = read(&url);
    assert_eq!((feed.title.as_str(), feed.items[0].link.as_str()), ("Harbour", format!("{base}/ferry").as_str()));
    assert_eq!((etag.as_str(), modified.as_str()), ("\"v1\"", "Wed, 28 Oct 2026 10:00:00 GMT"));
    assert_eq!(fetch(&at(&url), None, &etag, &modified), FeedRead::Unchanged);
    assert!(seen.lock().unwrap()[1].iter().any(|l| l == "If-Modified-Since: Wed, 28 Oct 2026 10:00:00 GMT"));
    // One that broke off names no version: it's asked for whole the next time.
    let (cut, etag, _) = read(&format!("{base}/cut"));
    assert_eq!((cut.items.len(), cut.damaged, etag.as_str()), (1, true, ""));
}

/// A server learns that a feed is read with MailCraft, and nothing else: what a feed set as a
/// cookie doesn't come back, after a redirect either.
#[test]
fn a_server_is_told_nothing_of_who_reads() {
    let (base, seen) = serve();
    read(&format!("{base}/feed"));
    read(&format!("{base}/moved"));
    // A version that can't go in a header isn't sent.
    let _ = fetch(&at(&format!("{base}/feed")), None, "\"v2\"\r\nX-Evil: 1", "");
    for request in seen.lock().unwrap().iter() {
        let mut names: Vec<&str> = request.iter().skip(1).filter_map(|l| l.split_once(':')).map(|(n, _)| n).collect();
        names.sort_unstable();
        assert_eq!(names, ["Accept", "Connection", "Host", "User-Agent"], "{request:?}");
    }
}

/// A feed can't send MailCraft on to this computer or its network by way of a redirect, though
/// the user can give an address there.
#[test]
fn a_redirect_stays_off_the_users_network() {
    let (base, seen) = serve();
    let e = failed(fetch(&at(&format!("{base}/elsewhere")), None, "", ""));
    assert!(e.contains("only addresses on the internet"), "{e}");
    assert_eq!(seen.lock().unwrap().len(), 1, "never asked");
    failed(fetch(&at(&format!("{base}/file")), None, "", ""));
    assert!(failed(fetch(&at(&format!("{base}/round")), None, "", "")).contains("too many redirects"));
}

#[test]
fn what_is_wrong_with_a_feed_is_said() {
    let (base, _) = serve();
    for (path, said) in [
        ("/gone", "no feed at that address"),
        ("/kerberos", "a kind MailCraft doesn't have"),
        ("/busy", "busy"),
        ("/json", "doesn't give a feed"),
        ("/huge", "larger"),
    ] {
        let e = failed(fetch(&at(&format!("{base}{path}")), None, "", ""));
        assert!(e.contains(said), "{path}: {e}");
    }
    failed(fetch(&at("feed://news.example/"), None, "", ""));
}

/// A server that sends a byte now and then holds a feed no longer than its limit.
#[test]
fn a_feed_that_never_ends_is_given_up() {
    let (base, _) = serve();
    let start = Instant::now();
    let e = fetch_within(&at(&format!("{base}/endless")), None, "", "", Duration::from_millis(400)).unwrap_err().to_string();
    assert!(e.contains("too long"), "{e}");
    assert!(start.elapsed() < Duration::from_secs(20));
}

/// Nor does one that never finishes securing the connection: a worker waited there for good.
#[test]
fn a_connection_never_secured_is_given_up() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let Ok((mut conn, _)) = listener.accept() else { return };
        // A handshake message said to be 16,000 bytes long, a byte at a time.
        let _ = conn.write_all(&[22, 3, 3, 0x3e, 0x80, 2, 0, 0x3e, 0x7c]);
        while conn.write_all(&[3]).is_ok() {
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let start = Instant::now();
    let e = fetch_within(&at(&format!("https://127.0.0.1:{port}/feed")), None, "", "", Duration::from_millis(400)).unwrap_err().to_string();
    assert!(e.contains("too long"), "{e}");
    assert!(start.elapsed() < Duration::from_secs(20));
}

/// A feed that moved has its links under where it is now.
#[test]
fn a_moved_feeds_links_are_under_its_new_place() {
    let (base, _) = serve();
    assert_eq!(read(&format!("{base}/old/feed")).0.items[0].link, format!("{base}/new/ferry"));
}

fn signed_in(url: &str) -> FeedSource {
    FeedSource { user: "me".into(), ..at(url) }
}

/// What was sent to sign in with, of each request.
fn sent(seen: &Seen) -> Vec<bool> {
    seen.lock().unwrap().iter().map(|r| r.iter().any(|l| l.starts_with("Authorization:"))).collect()
}

/// Issue #543: a feed that asks for a sign-in says so, and is read with the one given; the
/// password is sent only once it's asked for, and hashed where the server takes that.
#[test]
fn a_feed_is_signed_in_to() {
    let (base, seen) = serve();
    let get = |path: &str, password| {
        seen.lock().unwrap().clear();
        fetch(&signed_in(&format!("{base}{path}")), password, "", "")
    };
    assert_eq!(get("/private", None), FeedRead::SignIn { refused: false });
    assert_eq!(get("/private", Some("no")), FeedRead::SignIn { refused: true });
    for path in ["/private", "/hashed", "/to-private"] {
        assert!(matches!(get(path, Some("pw")), FeedRead::Read { .. }), "{path}");
    }
    assert!(matches!(get("/feed", Some("pw")), FeedRead::Read { .. }));
    assert_eq!(sent(&seen), [false], "one that doesn't ask isn't told");
    // With no user name there's nothing to sign in with.
    assert_eq!(fetch(&at(&format!("{base}/private")), Some("pw"), "", ""), FeedRead::SignIn { refused: false });
}

/// A redirect to another server leaves the password behind, on this computer (refused before it's
/// asked) and anywhere else ([`crate::http::errand`]'s own tests).
#[test]
fn a_password_stays_with_its_server() {
    let (base, seen) = serve();
    failed(fetch(&signed_in(&format!("{base}/away-private")), Some("pw"), "", ""));
    assert_eq!(sent(&seen), [false]);
    // On the user's own network another name of the server's is another server too.
    seen.lock().unwrap().clear();
    let port = base.rsplit(':').next().unwrap();
    let there = FeedSource { page: format!("http://localhost:{port}/"), ..signed_in(&format!("{base}/feed")) };
    let dir = folder("feed-stays");
    let e = download(&there, Some("pw"), &format!("http://localhost:{port}/private.mp3"), &dir.join("a.mp3"), &Arc::default(), &mut |_, _| {})
        .unwrap_err();
    assert!(e.to_string().contains("wants a sign-in"), "{e}");
    assert_eq!(sent(&seen), [false]);
}

/// Led to another server that wants a sign-in: said so, for the password isn't for that one.
#[test]
fn a_sign_in_elsewhere_is_said_to_be() {
    let ((base, _), (other, seen)) = (serve(), serve());
    let e = failed(fetch(&signed_in(&format!("{base}/to?{other}/private")), Some("pw"), "", ""));
    assert!(e.contains("another server that wants a sign-in"), "{e}");
    assert_eq!(sent(&seen), [false]);
}

/// A download is stopped while its server says nothing, at once and with nothing left of it.
#[test]
fn a_download_stops_when_nothing_comes() {
    let (base, _) = serve();
    let (dir, stop) = (folder("feed-stuck"), Arc::new(AtomicBool::new(false)));
    let (sets, started) = (stop.clone(), Instant::now());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        sets.store(true, Ordering::Relaxed);
    });
    let e = download(&at(&format!("{base}/feed")), None, &format!("{base}/stuck"), &dir.join("a.mp3"), &stop, &mut |_, _| {}).unwrap_err();
    assert!(e.to_string().contains("stopped") && started.elapsed() < Duration::from_secs(5), "{e} {:?}", started.elapsed());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Issue #543: a page's address gives the feeds the page links to, from the one answer. A feed
/// found there on another server is the page's choice, so it's reached on the internet alone.
#[test]
fn a_page_says_which_feeds_it_has() {
    let (base, seen) = serve();
    let FeedRead::Page { found } = fetch(&at(&format!("{base}/page")), None, "", "") else { panic!("no page") };
    assert_eq!(found.iter().map(|f| f.url.as_str()).collect::<Vec<_>>(), [format!("{base}/feed")]);
    assert_eq!(seen.lock().unwrap().len(), 1, "read once, and nothing it links to");
    let found_on = |page: &str| FeedSource { page: page.into(), ..at(&format!("{base}/feed")) };
    assert!(matches!(fetch(&found_on(&format!("{base}/page")), None, "", ""), FeedRead::Read { .. }));
    let e = failed(fetch(&found_on("https://news.example/"), None, "", ""));
    assert!(e.contains("only addresses on the internet"), "{e}");
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mailcraft-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Issue #543: a podcast's file goes where the user said, whole or not at all.
#[test]
fn a_file_is_downloaded_whole_or_not_at_all() {
    let (base, _) = serve();
    let dir = folder("feed-files");
    let path = dir.join("a.mp3");
    let get = |file: &str, go_on: bool| {
        download(&signed_in(&format!("{base}/feed")), Some("pw"), &format!("{base}{file}"), &path, &Arc::new(AtomicBool::new(!go_on)), &mut |_, _| {})
    };
    let there = || std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
    for (file, go_on, said) in [("/gone", true, "isn't there"), ("/busy", true, "HTTP 503"), ("/short", true, "closed"), ("/sound", false, "stopped")]
    {
        let e = get(file, go_on).unwrap_err().to_string();
        assert!(e.contains(said), "{file}: {e}");
        assert!(there().is_empty(), "{file}: {:?}", there());
    }
    get("/sound", true).unwrap();
    assert_eq!((there(), std::fs::read(&path).unwrap()), (vec!["a.mp3".to_string()], b"sound".to_vec()));
    // Signed in to as the feed is, on its own server; another file of the name isn't written over
    // before this one is whole, nor one being written beside it.
    std::fs::write(dir.join("a.mp3.part"), "another's").unwrap();
    get("/short", true).unwrap_err();
    assert_eq!(std::fs::read(&path).unwrap(), b"sound");
    get("/private.mp3", true).unwrap();
    assert_eq!(std::fs::read(dir.join("a.mp3.part")).unwrap(), b"another's");
    // A feed on the internet can't have a file fetched from the user's network.
    let e =
        download(&at("https://news.example/feed"), None, &format!("{base}/sound"), &path, &Arc::default(), &mut |_, _| {}).unwrap_err().to_string();
    assert!(e.contains("only addresses on the internet"), "{e}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Through the pool: a password kept is the one used, one forgotten isn't, and a download says
/// how it went.
#[test]
fn the_pool_keeps_a_feeds_password_and_downloads_its_files() {
    let (base, _) = serve();
    let creds = Arc::new(crate::worker::MemoryCredentials::default());
    let mut pool = crate::worker::Pool::new(mailcraft_store::Store::memory(), creds);
    let feed = signed_in(&format!("{base}/private"));
    let mut read = |password: Option<&str>| {
        if let Some(p) = password {
            pool.submit(Job::FeedPassword { feed: feed.clone(), password: mailcraft_model::Secret(p.into()), remember: Some(false) });
        }
        pool.submit(Job::FetchFeed { account: "feeds".into(), feed: feed.clone(), etag: String::new(), modified: String::new(), asked: 1 });
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end {
            if let Some(Event::FeedFetched { read, .. }) = pool.wait(Duration::from_millis(200)) {
                return read;
            }
        }
        panic!("not answered");
    };
    assert_eq!(read(None), FeedRead::SignIn { refused: false });
    assert!(matches!(read(Some("pw")), FeedRead::Read { .. }));
    assert_eq!(read(Some("")), FeedRead::SignIn { refused: false });
    let path = folder("feed-pool").join("a.mp3");
    pool.submit(Job::FetchFeedFile { download: 7, feed, url: format!("{base}/sound"), path: path.to_string_lossy().into_owned() });
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if let Some(Event::FeedFile { download: 7, end: Some(end), .. }) = pool.wait(Duration::from_millis(200)) {
            assert_eq!(end, Ok(()));
            break;
        }
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"sound");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// A password is for the server it was given for, whatever keeps it: the same feed at another
/// address (another port here, as a page led it there) has none to send.
#[test]
fn a_password_kept_is_for_one_origin() {
    let ((base, _), (other, seen)) = (serve(), serve());
    let creds = Arc::new(crate::worker::MemoryCredentials::default());
    let mut pool = crate::worker::Pool::new(mailcraft_store::Store::memory(), creds);
    let feed = signed_in(&format!("{base}/private"));
    pool.submit(Job::FeedPassword { feed: feed.clone(), password: mailcraft_model::Secret("pw".into()), remember: None });
    let mut read = |feed: &FeedSource| {
        pool.submit(Job::FetchFeed { account: "feeds".into(), feed: feed.clone(), etag: String::new(), modified: String::new(), asked: 1 });
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end {
            if let Some(Event::FeedFetched { read, .. }) = pool.wait(Duration::from_millis(200)) {
                return read;
            }
        }
        panic!("not answered");
    };
    assert_eq!(read(&FeedSource { url: format!("{other}/private"), ..feed.clone() }), FeedRead::SignIn { refused: false });
    assert_eq!(sent(&seen), [false]);
    assert!(matches!(read(&feed), FeedRead::Read { .. }), "it's still there for its own");
}

/// MailCraft closing (its process may end with nothing dropped): a download stops, and what came
/// of it goes.
#[test]
fn closing_leaves_nothing_of_a_download() {
    let (base, _) = serve();
    let dir = folder("feed-closing");
    let there = || std::fs::read_dir(&dir).unwrap().count();
    let mut pool = crate::worker::Pool::new(mailcraft_store::Store::memory(), Arc::new(crate::worker::MemoryCredentials::default()));
    let path = dir.join("a.mp3").to_string_lossy().into_owned();
    pool.submit(Job::FetchFeedFile { download: 1, feed: at(&format!("{base}/feed")), url: format!("{base}/stuck"), path });
    crate::waiting::eventually("the download to begin", || there() == 1);
    pool.shutdown();
    assert_eq!(there(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A file is marked as from the internet by the time it has its name, not once MailCraft hears
/// that it has: a picture that is one isn't, as an attachment.
#[cfg(windows)]
#[test]
fn a_file_downloaded_is_marked_as_from_the_internet() {
    let (base, _) = serve();
    let dir = folder("feed-marked");
    for (name, marked) in [("a.mp3", true), ("a.txt", false)] {
        let path = dir.join(name);
        download(&at(&format!("{base}/feed")), None, &format!("{base}/sound"), &path, &Arc::default(), &mut |_, _| {}).unwrap();
        let zone = std::fs::read_to_string(format!("{}:Zone.Identifier", path.display()));
        assert_eq!(zone.is_ok_and(|z| z.contains("ZoneId=3")), marked, "{name}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The same on a Mac, where whatever comes from elsewhere has the mark.
#[cfg(target_os = "macos")]
#[test]
fn a_file_downloaded_is_marked_for_gatekeeper() {
    let (base, _) = serve();
    let dir = folder("feed-quarantined");
    let path = dir.join("a.mp3");
    download(&at(&format!("{base}/feed")), None, &format!("{base}/sound"), &path, &Arc::default(), &mut |_, _| {}).unwrap();
    let mark = std::process::Command::new("/usr/bin/xattr").args(["-p", "com.apple.quarantine"]).arg(&path).output().unwrap();
    assert!(String::from_utf8_lossy(&mark.stdout).contains(";MailCraft;"), "{mark:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Many feeds at once are each answered, whatever became of the ones before.
#[test]
fn the_pool_answers_every_feed() {
    let (base, _) = serve();
    let store = mailcraft_store::Store::memory();
    let mut pool = crate::worker::Pool::new(store, Arc::new(crate::worker::MemoryCredentials::default()));
    for i in 0..30 {
        let url = format!("{base}{}", if i % 3 == 0 { "/gone" } else { "/feed" });
        pool.submit(Job::FetchFeed {
            account: "feeds".into(),
            feed: FeedSource { id: i.to_string(), url, ..Default::default() },
            etag: String::new(),
            modified: String::new(),
            asked: 1,
        });
    }
    let (mut ok, mut no) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    let end = Instant::now() + Duration::from_secs(60);
    while ok.len() + no.len() < 30 && Instant::now() < end {
        match pool.wait(Duration::from_millis(200)) {
            Some(Event::FeedFetched { feed, read: FeedRead::Read { .. }, .. }) => ok.insert(feed),
            Some(Event::FeedFetched { feed, .. }) => no.insert(feed),
            _ => continue,
        };
    }
    assert_eq!((ok.len(), no.len()), (20, 10));
}
