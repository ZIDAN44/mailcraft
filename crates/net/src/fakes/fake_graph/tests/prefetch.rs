//! Persistent HTTP/1.1 connections, concurrent Graph `$value` prefetch and batched data-file writes.

use std::io::BufReader;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use mailcraft_store::Store;

use super::*;

/// Serve HTTP/1.1 keep-alive connections concurrently, counting accepted sockets and delegating
/// each request to `handle`. Each accepted connection runs in its own thread until the client
/// closes it or `handle` returns `None` (which closes the connection without replying).
fn serve_keep_alive(
    handle: impl Fn(&crate::fakes::http::Request) -> Option<(u16, Vec<u8>, &'static str, bool)> + Send + Sync + 'static,
) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}/v1.0", listener.local_addr().unwrap().port());
    let accepted = Arc::new(AtomicUsize::new(0));
    let accepted_bg = accepted.clone();
    let handle = Arc::new(handle);
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut stream) = conn else { continue };
            accepted_bg.fetch_add(1, Ordering::SeqCst);
            let handle = handle.clone();
            std::thread::spawn(move || {
                let Ok(reader_stream) = stream.try_clone() else { return };
                let mut reader = BufReader::new(reader_stream);
                while let Some(req) = crate::fakes::http::read_request(&mut reader) {
                    let Some((status, body, kind, keep)) = handle(&req) else {
                        break;
                    };
                    let conn_hdr = if keep { "keep-alive" } else { "close" };
                    crate::fakes::http::respond(
                        &mut stream,
                        &format!("{status} OK"),
                        &[("Content-Type", kind.to_string()), ("Connection", conn_hdr.to_string())],
                        &body,
                    );
                    if !keep {
                        break;
                    }
                }
            });
        }
    });
    (base, accepted)
}

#[test]
fn keep_alive_reuses_one_connection() {
    let (base, accepted) = serve_keep_alive(|req| {
        if req.target.contains("/mailFolders/inbox") {
            return Some((200, br#"{"id":"F1"}"#.to_vec(), "application/json", true));
        }
        let body = format!("Subject: {}\r\n\r\nhello\r\n", req.target).into_bytes();
        Some((200, body, "text/plain", true))
    });
    let c = crate::graph::Client::connect(&base, TOKEN).unwrap();
    for i in 1..=5 {
        let got = c.download(&format!("M{i}")).unwrap();
        assert!(String::from_utf8_lossy(&got).contains(&format!("M{i}")));
    }
    assert_eq!(accepted.load(Ordering::SeqCst), 1, "all 6 requests should reuse one kept-alive connection");
}

#[test]
fn keep_alive_retries_get_when_server_closes_idle_connection() {
    let seen = Arc::new(AtomicUsize::new(0));
    let seen_bg = seen.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}/v1.0", listener.local_addr().unwrap().port());
    let accepted = Arc::new(AtomicUsize::new(0));
    let accepted_bg = accepted.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut stream) = conn else { continue };
            let n = accepted_bg.fetch_add(1, Ordering::SeqCst) + 1;
            let Ok(reader_stream) = stream.try_clone() else { continue };
            let mut reader = BufReader::new(reader_stream);
            if let Some(_req) = crate::fakes::http::read_request(&mut reader) {
                seen_bg.fetch_add(1, Ordering::SeqCst);
                if n == 1 {
                    // Claim keep-alive, then drop the socket immediately to simulate an idle close.
                    let body = br#"{"id":"F1"}"#;
                    crate::fakes::http::respond(
                        &mut stream,
                        "200 OK",
                        &[("Content-Type", "application/json".into()), ("Connection", "keep-alive".into())],
                        body,
                    );
                    drop(reader);
                    drop(stream);
                } else {
                    let body = b"Subject: OK\r\n\r\nretried\r\n";
                    crate::fakes::http::respond(
                        &mut stream,
                        "200 OK",
                        &[("Content-Type", "text/plain".into()), ("Connection", "keep-alive".into())],
                        body,
                    );
                }
            }
        }
    });
    let c = crate::graph::Client::connect(&base, TOKEN).unwrap();
    let got = c.download("M1").unwrap();
    assert_eq!(got, b"Subject: OK\r\n\r\nretried\r\n");
    assert_eq!(accepted.load(Ordering::SeqCst), 2, "GET should reconnect once after stale close");
}

#[test]
fn keep_alive_does_not_retry_post_on_closed_connection() {
    let (base, accepted) = serve_keep_alive(|req| {
        if req.target.contains("/mailFolders/inbox") {
            return Some((200, br#"{"id":"F1"}"#.to_vec(), "application/json", true));
        }
        // Drop the socket without replying on POST (sendMail): must not retry blindly.
        None
    });
    let c = crate::graph::Client::connect(&base, TOKEN).unwrap();
    let err = c.send_mime(b"From: a@x.example\r\nTo: b@x.example\r\nSubject: Hi\r\n\r\nbody\r\n").unwrap_err();
    assert!(matches!(err, crate::NetError::Closed(_) | crate::NetError::Io(_)), "{err:?}");
    assert_eq!(accepted.load(Ordering::SeqCst), 1, "POST must never retry on a dropped connection");
}

#[test]
fn concurrent_prefetch_downloads_in_parallel_over_keep_alive() {
    let count = 12usize;
    let msgs: Vec<(String, Vec<u8>)> = (1..=count).map(|i| (format!("M{i}"), mail(&format!("Note {i}"), &format!("body-{i}")))).collect();
    let msgs = Arc::new(msgs);
    let state = Arc::new((Mutex::new((0usize, 0usize)), Condvar::new()));
    let state_bg = state.clone();
    let msgs_bg = msgs.clone();
    let msg_json = |idx: usize, id: &str| {
        json!({
            "id": id,
            "subject": format!("Note {}", idx + 1),
            "from": {"emailAddress": {"name": "Zoe", "address": "zoe@x.example"}},
            "toRecipients": [{"emailAddress": {"name": "Me", "address": "me@x.example"}}],
            "internetMessageId": format!("<m{}@x.example>", idx + 1),
            "receivedDateTime": format!("2024-05-{:02}T09:00:00Z", idx + 1),
            "importance": "normal",
            "hasAttachments": false,
            "bodyPreview": "hi",
            "isRead": false,
            "flag": {"flagStatus": "notFlagged"},
            "isDraft": false,
        })
    };
    let (base, accepted) = serve_keep_alive(move |req| {
        // No delta queries here (#460): the folder is listed, as a server without them is.
        if req.target.contains("/messages/delta") {
            return Some((501, br#"{"error":{"code":"NotImplemented","message":"no delta"}}"#.to_vec(), "application/json", true));
        }
        if req.target == "/v1.0/$batch" {
            let v: Value = serde_json::from_slice(&req.body).unwrap_or_default();
            let resps: Vec<Value> = v["requests"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| {
                    let id = r["id"].as_str().unwrap_or("");
                    let url = r["url"].as_str().unwrap_or("");
                    if url.contains("/mailFolders/inbox") {
                        json!({"id": id, "status": 200, "body": {"id": "F1"}})
                    } else if let Some(rest) = url.strip_prefix("/me/messages/") {
                        let mid = rest.split('?').next().unwrap_or("");
                        match msgs_bg.iter().position(|(m, _)| m == mid) {
                            Some(idx) => json!({"id": id, "status": 200, "body": msg_json(idx, mid)}),
                            None => json!({"id": id, "status": 404, "body": {}}),
                        }
                    } else {
                        json!({"id": id, "status": 404, "body": {}})
                    }
                })
                .collect();
            return Some((200, serde_json::to_vec(&json!({"responses": resps})).unwrap(), "application/json", true));
        }
        if req.target.contains("/mailFolders/inbox") {
            return Some((200, br#"{"id":"F1"}"#.to_vec(), "application/json", true));
        }
        if req.target.starts_with("/v1.0/me/mailFolders?") {
            let body = serde_json::to_vec(&json!({
                "value": [{"id": "F1", "displayName": "Inbox", "parentFolderId": "root", "childFolderCount": 0, "totalItemCount": count, "unreadItemCount": count}]
            }))
            .unwrap();
            return Some((200, body, "application/json", true));
        }
        if req.target.starts_with("/v1.0/me/mailFolders/") && req.target.contains("/messages?") {
            let list: Vec<Value> = msgs_bg.iter().enumerate().map(|(idx, (id, _))| msg_json(idx, id)).collect();
            return Some((200, serde_json::to_vec(&json!({"value": list})).unwrap(), "application/json", true));
        }
        if req.target.starts_with("/v1.0/me/mailFolders/F1?") {
            let body = serde_json::to_vec(&json!({"totalItemCount": count, "unreadItemCount": count})).unwrap();
            return Some((200, body, "application/json", true));
        }
        if req.target.ends_with("/$value") {
            let id = req.target.trim_start_matches("/v1.0/me/messages/").trim_end_matches("/$value");
            let (lock, cv) = &*state_bg;
            {
                let mut g = lock.lock().unwrap();
                g.0 += 1;
                g.1 = g.1.max(g.0);
                cv.notify_all();
                let deadline = Instant::now() + Duration::from_millis(250);
                while g.1 < 2 {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    g = cv.wait_timeout(g, left).unwrap().0;
                }
            }
            let body = msgs_bg.iter().find(|(m, _)| m == id).map(|(_, b)| b.clone()).unwrap_or_default();
            {
                let mut g = lock.lock().unwrap();
                g.0 = g.0.saturating_sub(1);
            }
            return Some((200, body, "text/plain", true));
        }
        Some((404, b"{}".to_vec(), "application/json", true))
    });

    let c = crate::graph::Client::connect(&base, TOKEN).unwrap();
    let store = crate::fake::store("graph-concurrent-prefetch");
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: count, prefetch: count, ..Default::default() };
    let report = crate::graph::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!(report.fetched, count);
    let fs = store.load_folder("a1", "INBOX").unwrap();
    assert_eq!(fs.messages.len(), count);
    for m in &fs.messages {
        assert!(store.read_body(&m.key).is_some(), "missing body for {}", m.subject);
    }
    let peak = state.0.lock().unwrap().1;
    assert!(peak >= 2, "expected concurrent downloads, observed peak in-flight = {peak}");
    assert!(peak <= 3, "expected concurrency capped at 3 lanes, observed peak = {peak}");
    let conns = accepted.load(Ordering::SeqCst);
    assert!(conns <= 4, "expected at most 1 main + 3 lane keep-alive connections, got {conns}");
}

#[test]
fn batched_prefetch_commits_in_batches_on_packed_store() {
    let count = 20usize;
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    for i in 1..=count {
        d.deliver(&inbox, &mail(&format!("Batch {i}"), &format!("b{i}")), false, &format!("2024-05-{i:02}T09:00:00Z"));
    }
    let server = serve(d);
    let root = crate::data_files::scratch::scratch("graph-batched-prefetch");
    let files = root.join("files");
    let store = Store::open_packed(&root, &files).unwrap();
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let before = store.commit_times();
    let opts = crate::sync::SyncOptions { window: count, prefetch: count, ..Default::default() };
    let report = crate::graph::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts).unwrap();
    let after = store.commit_times();
    assert_eq!(report.fetched, count);
    let fs = store.load_folder("a1", "INBOX").unwrap();
    assert_eq!(fs.messages.len(), count);
    for m in &fs.messages {
        assert!(store.read_body(&m.key).is_some(), "missing cached body for {}", m.subject);
    }
    let commits = after.plain.since(&before.plain).count + after.sealed.since(&before.sealed).count;
    assert!(commits < 10, "expected batched redb commits for {count} messages, got {commits}");
}

#[test]
fn concurrent_prefetch_stops_early_on_auth_error() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    for i in 1..=12 {
        d.deliver(&inbox, &mail(&format!("Auth {i}"), &format!("a{i}")), false, &format!("2024-05-{i:02}T09:00:00Z"));
    }
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let store = crate::fake::store("graph-prefetch-auth");
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    server.data.lock().unwrap().token_after = Some(("/messages?".into(), "expired-now".into()));
    let opts = crate::sync::SyncOptions { window: 12, prefetch: 12, ..Default::default() };
    let err = crate::graph::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts).unwrap_err();
    assert!(matches!(err, crate::NetError::Auth(_)), "{err:?}");
}

#[test]
fn concurrent_prefetch_tolerates_isolated_unreadable_messages() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    let mut ids = Vec::new();
    for i in 1..=10 {
        ids.push(d.deliver(&inbox, &mail(&format!("Item {i}"), &format!("u{i}")), false, &format!("2024-05-{i:02}T09:00:00Z")));
    }
    d.unreadable.push(ids[2].clone());
    d.unreadable.push(ids[7].clone());
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let store = crate::fake::store("graph-prefetch-unreadable");
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: 10, prefetch: 10, ..Default::default() };
    let report = crate::graph::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!(report.fetched, 8);
}
