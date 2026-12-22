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
                kept.lock().unwrap().push(lines);
                let ok = |more: &str, body: &str| format!("HTTP/1.1 200 OK\r\n{more}Content-Length: {}\r\n\r\n{body}", body.len());
                let to = |place: &str| format!("HTTP/1.1 302 Found\r\nSet-Cookie: who=you\r\nLocation: {place}\r\nContent-Length: 0\r\n\r\n");
                let answer = match path.as_str() {
                    "/feed" if cached => "HTTP/1.1 304 Not Modified\r\n\r\n".to_string(),
                    "/feed" => ok("Set-Cookie: who=you\r\nETag: \"v1\"\r\nLast-Modified: Wed, 28 Oct 2026 10:00:00 GMT\r\n", RSS),
                    "/cut" => ok("ETag: \"v1\"\r\n", RSS.split("</channel>").next().unwrap()),
                    "/moved" => to("/feed"),
                    "/old/feed" => to("/new/feed"),
                    "/new/feed" => ok("", &RSS.replace("/ferry", "ferry")),
                    "/round" => to("/round"),
                    "/elsewhere" => to(&format!("http://localhost:{port}/feed")),
                    "/file" => to("file:///etc/passwd"),
                    "/page" => ok("Content-Type: text/html\r\n", "<!doctype html><title>Harbour</title>"),
                    "/json" => ok("", "{}"),
                    "/huge" => format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n<rss>", MAX_FEED_BYTES + 1),
                    "/endless" => "HTTP/1.1 200 OK\r\n\r\n<rss><channel><title>".to_string(),
                    "/private" => "HTTP/1.1 401 No\r\nWWW-Authenticate: Basic\r\nContent-Length: 0\r\n\r\n".to_string(),
                    "/busy" => "HTTP/1.1 503 Later\r\nContent-Length: 0\r\n\r\n".to_string(),
                    _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string(),
                };
                let _ = conn.write_all(answer.as_bytes());
                // A little at a time, for as long as anyone listens.
                while path == "/endless" && conn.write_all(b"x").is_ok() {
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), seen)
}

fn read(url: &str) -> (Feed, String, String) {
    match fetch(url, "", "") {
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
    assert_eq!(fetch(&url, &etag, &modified), FeedRead::Unchanged);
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
    let _ = fetch(&format!("{base}/feed"), "\"v2\"\r\nX-Evil: 1", "");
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
    let e = failed(fetch(&format!("{base}/elsewhere"), "", ""));
    assert!(e.contains("only addresses on the internet"), "{e}");
    assert_eq!(seen.lock().unwrap().len(), 1, "never asked");
    failed(fetch(&format!("{base}/file"), "", ""));
    assert!(failed(fetch(&format!("{base}/round"), "", "")).contains("too many redirects"));
}

#[test]
fn what_is_wrong_with_a_feed_is_said() {
    let (base, _) = serve();
    for (path, said) in [
        ("/gone", "no feed at that address"),
        ("/private", "wants a sign-in"),
        ("/busy", "busy"),
        ("/page", "a web page, not a feed"),
        ("/json", "doesn't give an RSS or Atom feed"),
        ("/huge", "larger"),
    ] {
        let e = failed(fetch(&format!("{base}{path}"), "", ""));
        assert!(e.contains(said), "{path}: {e}");
    }
    failed(fetch("feed://news.example/", "", ""));
}

/// A server that sends a byte now and then holds a feed no longer than its limit.
#[test]
fn a_feed_that_never_ends_is_given_up() {
    let (base, _) = serve();
    let start = Instant::now();
    let e = fetch_within(&format!("{base}/endless"), "", "", Duration::from_millis(400)).unwrap_err().to_string();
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
    let e = fetch_within(&format!("https://127.0.0.1:{port}/feed"), "", "", Duration::from_millis(400)).unwrap_err().to_string();
    assert!(e.contains("too long"), "{e}");
    assert!(start.elapsed() < Duration::from_secs(20));
}

/// A feed that moved has its links under where it is now.
#[test]
fn a_moved_feeds_links_are_under_its_new_place() {
    let (base, _) = serve();
    assert_eq!(read(&format!("{base}/old/feed")).0.items[0].link, format!("{base}/new/ferry"));
}

/// Many feeds at once are each answered, whatever became of the ones before.
#[test]
fn the_pool_answers_every_feed() {
    let (base, _) = serve();
    let store = mailcraft_store::Store::memory();
    let mut pool = crate::worker::Pool::new(store, Arc::new(crate::worker::MemoryCredentials::default()));
    for i in 0..30 {
        let url = format!("{base}{}", if i % 3 == 0 { "/gone" } else { "/feed" });
        pool.submit(Job::FetchFeed { account: "feeds".into(), feed: i.to_string(), url, etag: String::new(), modified: String::new() });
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
