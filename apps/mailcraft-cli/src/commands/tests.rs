//! Commands against servers on this computer.

use std::io::{Read, Write};

use super::*;

/// A server on this computer that answers every request with `body`: its address.
fn serve(kind: &'static str, body: String) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut c in listener.incoming().flatten() {
            let (mut asked, mut buf) = (Vec::new(), [0; 1024]);
            while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                match c.read(&mut buf) {
                    Ok(n) if n > 0 => asked.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    at
}

/// A page signed in to names a feed on another server: the feed is read there, and the page's
/// password, which the app may keep in the keychain, is left for it to forget.
#[test]
fn a_password_forgotten_on_the_way_is_left_for_the_app() {
    let item = "<item><guid>a</guid><title>One</title></item>";
    let feed = serve("application/rss+xml", format!("<rss version=\"2.0\"><channel><title>News</title>{item}</channel></rss>"));
    let link = format!("<link rel=\"alternate\" type=\"application/rss+xml\" href=\"{feed}/rss\">");
    let site = serve("text/html", format!("<!DOCTYPE html><html><head>{link}</head><body></body></html>"));
    let store = Store::memory();
    let mut s = Session::open(Some(store.clone()), crate::clock());
    let id = s.run("feed.add", &json!({"url": format!("{site}/")})).unwrap()["feed"].clone();
    s.take_jobs();
    s.run("feed.signIn", &json!({"feed": id, "user": "robin", "password": "pw"})).unwrap();
    let jobs = s.take_jobs();
    fetch_links(&mut s, &store, jobs);
    let f = &s.feeds()[0];
    assert_eq!((f.url.clone(), f.user.as_str(), &f.error), (format!("{feed}/rss"), "", &None));
    s.take_jobs();
    s.forget_feed_passwords_left();
    let left: Vec<_> =
        s.take_jobs().into_iter().filter_map(|j| if let Job::FeedPassword { feed, .. } = j { Some((feed.url, feed.user)) } else { None }).collect();
    assert_eq!(left, [(format!("{site}/"), "robin".to_string())]);
}
