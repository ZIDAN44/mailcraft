//! Issue #342: an on-premises Exchange signed in with NTLM behind a proxy that passes each request
//! on over any of its kept connections to the server (Envoy, by default), run by hand against a
//! test server on this computer, never a real account: the skill's EWS NTLM server (pyspnego,
//! IIS's sign-in on each connection) passing what's signed in to grommunio, behind Envoy
//! (`setup/ews-ntlm-envoy.sh`).
//!
//! ```text
//! SSL_CERT_FILE=<the test authority, PEM> \
//!   MAILCRAFT_REAL_EWS_PROXY="https://127.0.0.1:38543/EWS/Exchange.asmx <password> CORP\\ann=ann@gro.test [CORP\\bob=bob@gro.test]" \
//!   cargo test -p mailcraft-net real_ews_ntlm_behind -- --ignored --nocapture --test-threads 1
//! ```
//!
//! With a second user, a second account of the same server's runs beside the first, and each is
//! asked for the other's photo. One at a time: the server's log is read for each.
//!
//! The wrong password's test wants an Envoy holding no connection signed in (the setup just run):
//! with Envoy's default pool, one kept signed in from a test before takes its first request,
//! which goes unsigned, as that user's, and it's never refused.

use std::time::{Duration, Instant};

use mailcraft_model::job::Secret;
use mailcraft_model::{AccountConfig, Event, Job, SyncStatus};

use crate::worker::{MemoryCredentials, Pool};

/// The server, the password, and each account's sign-in name and address from the environment,
/// or `None` (the test is skipped).
fn server() -> Option<(String, String, Vec<(String, String)>)> {
    let v = std::env::var("MAILCRAFT_REAL_EWS_PROXY").ok()?;
    let mut p = v.split_whitespace().map(str::to_string);
    let (url, password) = (p.next()?, p.next()?);
    let users: Vec<(String, String)> = p.filter_map(|u| u.split_once('=').map(|(n, e)| (n.to_string(), e.to_string()))).collect();
    (!users.is_empty()).then_some((url, password, users))
}

/// Each account at work as the app has it, for a minute and a half: its two connections (messages
/// opened and the automatic replies looked at meanwhile), its calendars, the folders' watch and a
/// colleague's photo. Never asked for its password, every part signed in, and each account's
/// mail its own.
#[test]
#[ignore = "needs the EWS NTLM server behind Envoy in MAILCRAFT_REAL_EWS_PROXY"]
fn real_ews_ntlm_behind_a_pooling_proxy() {
    let Some((url, password, users)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS_PROXY not set: skipped");
        return;
    };
    let ids: Vec<String> = (1..=users.len()).map(|n| format!("p{n}")).collect();
    let store = crate::fake::store("real-ews-proxy");
    let mut pool = Pool::new(store.clone(), std::sync::Arc::new(MemoryCredentials::default()));
    for (id, (user, email)) in ids.iter().zip(&users) {
        // The folders looked at every 20 seconds: the watch is made and read within the run.
        crate::worker::POLL_FOR.lock().unwrap().push((id.clone(), Duration::from_secs(20)));
        let account = AccountConfig { id: id.clone(), email: email.clone(), username: user.clone(), ews: Some(url.clone()), ..Default::default() };
        pool.submit(Job::Start { account, password: Some(Secret(password.clone())) });
    }
    // Whom each asks the photo of: the next account's address (its own, alone).
    let colleague = |i: usize| users[(i + 1) % users.len()].1.clone();
    let n = users.len();
    let (mut online, mut calendars, mut photo, mut asked) = (vec![false; n], vec![false; n], vec![None; n], vec![false; n]);
    let (mut opened, mut next) = (Instant::now(), 0usize);
    let at = |account: &str| ids.iter().position(|id| id == account);
    let end = Instant::now() + Duration::from_secs(90);
    while Instant::now() < end {
        match pool.wait(Duration::from_millis(100)) {
            Some(Event::Status { account, status: SyncStatus::NeedsPassword { error } }) => panic!("{account} asked for its password: {error}"),
            Some(Event::Status { account, status: SyncStatus::Online { .. } }) => at(&account).into_iter().for_each(|i| online[i] = true),
            Some(Event::DavSynced { account, .. }) => at(&account).into_iter().for_each(|i| calendars[i] = true),
            Some(Event::Photo { account, email, error, .. }) => {
                if let Some(i) = at(&account).filter(|i| colleague(*i) == email) {
                    photo[i] = Some(error);
                }
            }
            Some(Event::Notice { account, message }) => eprintln!("{account}: {message}"),
            _ => {}
        }
        for i in 0..n {
            if online[i] && !asked[i] {
                asked[i] = true;
                pool.submit(Job::FetchPhoto { account: ids[i].clone(), email: colleague(i) });
            }
        }
        if online.iter().all(|o| *o) && opened.elapsed() > Duration::from_secs(2) {
            opened = Instant::now();
            for id in &ids {
                let listed = store.load_folder(id, "INBOX").map(|f| f.messages).unwrap_or_default();
                if let Some(m) = listed.get(next % listed.len().max(1)) {
                    pool.submit(Job::FetchBody { key: m.key.clone() });
                }
                pool.submit(Job::GetVacation { account: id.clone() });
            }
            next += 1;
        }
    }
    for (i, id) in ids.iter().enumerate() {
        assert!(online[i], "{id} never online");
        assert!(calendars[i], "{id}'s calendars never read");
        let photo = photo[i].clone().unwrap_or_else(|| panic!("{id}'s photo never answered"));
        assert!(photo.as_deref().is_none_or(|e| !e.contains("sign-in")), "{id}'s photo: {photo:?}");
        let subjects: Vec<String> = store.load_folder(id, "INBOX").unwrap().messages.iter().map(|m| m.subject.clone()).collect();
        eprintln!("{id}: {} messages in the Inbox", subjects.len());
        // Only the first account's Inbox has the test's notes (setup/ews-ntlm-envoy.sh).
        if i > 0 {
            assert!(!subjects.iter().any(|s| s.starts_with("Reel notes")), "{id} was given another's mail: {subjects:?}");
        }
    }
    assert!(!store.load_folder("p1", "INBOX").unwrap().messages.is_empty(), "the Inbox's messages listed");
}

/// A password that is really wrong is said so, once, behind the same proxy: the account asks for
/// it and tries no more.
#[test]
#[ignore = "needs the EWS NTLM server behind Envoy in MAILCRAFT_REAL_EWS_PROXY"]
fn real_ews_ntlm_behind_a_proxy_wrong_password() {
    let Some((url, _, users)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS_PROXY not set: skipped");
        return;
    };
    let (user, email) = users[0].clone();
    let mut pool = Pool::new(crate::fake::store("real-ews-proxy-wrong"), std::sync::Arc::new(MemoryCredentials::default()));
    let account = AccountConfig { id: "w1".into(), email, username: user, ews: Some(url), ..Default::default() };
    pool.submit(Job::Start { account, password: Some(Secret("not the password".into())) });
    let mut asked = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if let Some(Event::Status { status: SyncStatus::NeedsPassword { error }, .. }) = pool.wait(Duration::from_millis(100)) {
            asked.push(error);
        }
    }
    assert_eq!(asked, ["the server refused the user name or password"], "asked once");
}

/// Connections of one account signing in while the others are at work, as the account's two
/// connections and a second copy of it do: every request answered, none taken for a refused
/// password.
#[test]
#[ignore = "needs the EWS NTLM server behind Envoy in MAILCRAFT_REAL_EWS_PROXY"]
fn real_ews_ntlm_behind_a_proxy_connections_side_by_side() {
    let Some((url, password, users)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS_PROXY not set: skipped");
        return;
    };
    let (user, email) = users[0].clone();
    let get = "<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape><m:FolderIds>\
               <t:DistinguishedFolderId Id=\"inbox\"/></m:FolderIds></m:GetFolder>";
    let workers: Vec<_> = (0..6)
        .map(|_| {
            let (url, user, password, email) = (url.clone(), user.clone(), password.clone(), email.clone());
            std::thread::spawn(move || {
                let mut failed = Vec::new();
                let end = Instant::now() + Duration::from_secs(8);
                // A new connection signed in each round, as one made again after the server
                // closed the last.
                while Instant::now() < end {
                    match crate::ews::Client::connect(&url, &user, &password, &email) {
                        Ok(c) => failed.extend((0..3).filter_map(|_| c.call(get).err()).map(|e| e.to_string())),
                        Err(e) => failed.push(e.to_string()),
                    }
                }
                failed
            })
        })
        .collect();
    let failed: Vec<String> = workers.into_iter().flat_map(|w| w.join().unwrap()).collect();
    assert!(failed.is_empty(), "{} failed: {:?}", failed.len(), failed.iter().take(5).collect::<Vec<_>>());
}

/// Issue #372: behind an Envoy that passes each request to two NTLM servers in turn
/// (`SERVERS=2 setup/ews-ntlm-envoy.sh`, no grommunio), every sign-in's answer goes to the
/// other server than its challenge's. The account isn't asked for its password, which is right:
/// it says the proxy splits the sign-in.
///
/// ```text
/// SSL_CERT_FILE=<the test authority, PEM> \
///   MAILCRAFT_REAL_EWS_SPLIT="https://127.0.0.1:38543/EWS/Exchange.asmx CORP\\riley pw" \
///   cargo test -p mailcraft-net real_ews_ntlm_behind_a_proxy_that_splits -- --ignored --nocapture
/// ```
#[test]
#[ignore = "needs the EWS NTLM servers behind Envoy, split, in MAILCRAFT_REAL_EWS_SPLIT"]
fn real_ews_ntlm_behind_a_proxy_that_splits_the_sign_in() {
    let Some((url, user, password)) = std::env::var("MAILCRAFT_REAL_EWS_SPLIT").ok().and_then(|v| {
        let mut p = v.split_whitespace().map(str::to_string);
        Some((p.next()?, p.next()?, p.next()?))
    }) else {
        eprintln!("MAILCRAFT_REAL_EWS_SPLIT not set: skipped");
        return;
    };
    let mut pool = Pool::new(crate::fake::store("real-ews-split"), std::sync::Arc::new(MemoryCredentials::default()));
    let account = AccountConfig { id: "s1".into(), email: "riley@contoso.test".into(), username: user, ews: Some(url), ..Default::default() };
    pool.submit(Job::Start { account, password: Some(Secret(password)) });
    let (mut said, mut asked) = (None, Vec::new());
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end && said.is_none() {
        match pool.wait(Duration::from_millis(100)) {
            Some(Event::Status { status: SyncStatus::NeedsPassword { error }, .. }) => asked.push(error),
            Some(Event::Status { status: SyncStatus::Error { error, .. }, .. }) => said = Some(error),
            _ => {}
        }
    }
    eprintln!("said: {said:?}");
    assert!(asked.is_empty(), "asked for the password: {asked:?}");
    assert!(said.is_some_and(|e| e.contains("the proxy in front of Exchange") && e.contains("EX01") && e.contains("EX02")));
}
