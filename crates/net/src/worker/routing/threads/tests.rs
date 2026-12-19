//! A browser sign-in begun again while the page of one before it is still open: whichever page is
//! finished signs the account in, and the other's end says nothing of it.

use std::io::{Read as _, Write as _};

use super::*;
use crate::waiting::until;

/// What the token endpoint answers each code with, and the provider `id` signing in through it.
fn provider(id: &str, codes: usize, change: impl FnOnce(&mut crate::oauth::Provider)) {
    let body = r#"{"access_token":"t1","refresh_token":"r1","expires_in":3600}"#;
    let answer = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let (base, _) = crate::http::tests::serve(vec![answer.into_bytes(); codes]);
    let mut p = crate::oauth::tests::local(&format!("{base}/token"));
    p.id = id.into();
    change(&mut p);
    crate::oauth::TEST_PROVIDERS.lock().unwrap().push(p);
}

fn account(provider: &str) -> AccountConfig {
    AccountConfig { id: "a1".into(), email: "zoe@x.example".into(), oauth: Some(provider.into()), ..Default::default() }
}

fn pool(name: &str) -> Pool {
    Pool::new(crate::fake::store(name), Arc::new(MemoryCredentials::default()))
}

/// The page `job`'s sign-in opens.
fn page(pool: &mut Pool, job: Job) -> String {
    pool.submit(job);
    match until(pool, "the page", |e| matches!(e, Event::OpenUrl { .. })).pop() {
        Some(Event::OpenUrl { url }) => url,
        other => panic!("{other:?}"),
    }
}

/// The browser comes back from `page` with `answer` (`code=…`, or `error=…`), and has been told.
fn land(page: &str, answer: &str) {
    let get = |k: &str| crate::oauth::unpct(page.split(&format!("{k}=")).nth(1).and_then(|v| v.split('&').next()).unwrap_or_default());
    let host = get("redirect_uri").trim_start_matches("http://").trim_end_matches('/').to_string();
    let mut c = std::net::TcpStream::connect(&host).unwrap();
    write!(c, "GET /?{answer}&state={} HTTP/1.1\r\nHost: {host}\r\n\r\n", get("state")).unwrap();
    let mut told = String::new();
    c.read_to_string(&mut told).unwrap();
}

/// What's said in the next second and a half: enough for a page that has landed.
fn said_next(pool: &Pool) -> Vec<Event> {
    let end = Instant::now() + Duration::from_millis(1500);
    let mut said = Vec::new();
    while Instant::now() < end {
        said.extend(pool.wait(Duration::from_millis(50)));
    }
    said
}

fn signed_in(e: &Event) -> bool {
    matches!(e, Event::SignedIn { .. })
}

fn asked_again(e: &Event) -> bool {
    matches!(e, Event::Status { status: SyncStatus::NeedsPassword { .. }, .. })
}

/// Found reviewing #510: a sign-in begun again and finished, the page before it cancelled (or
/// out of time) said the account, signed in and at work, needed signing in again.
#[test]
fn an_older_page_refused_says_nothing_of_an_account_signed_in_since() {
    provider("twice-newer", 1, |_| {});
    let mut pool = pool("sign-in-twice-newer");
    let sign_in = || Job::SignIn { account: account("twice-newer") };
    let (older, newer) = (page(&mut pool, sign_in()), page(&mut pool, sign_in()));
    land(&newer, "code=c");
    until(&pool, "signed in", signed_in);
    land(&older, "error=access_denied");
    let said = said_next(&pool);
    assert!(!said.iter().any(asked_again), "{said:?}");
}

/// The page finished may be the one before: it signs the account in as well, and the newer one
/// left open says nothing after it.
#[test]
fn the_older_page_signs_in_too() {
    provider("twice-older", 1, |_| {});
    let mut pool = pool("sign-in-twice-older");
    let sign_in = || Job::SignIn { account: account("twice-older") };
    let (older, newer) = (page(&mut pool, sign_in()), page(&mut pool, sign_in()));
    land(&older, "code=c");
    until(&pool, "signed in", signed_in);
    land(&newer, "error=access_denied");
    let said = said_next(&pool);
    assert!(!said.iter().any(asked_again), "{said:?}");
}

/// While the newer page waits, the older one's end isn't the sign-in's; the newer one refused is
/// said, and so is one begun after the account had signed in.
#[test]
fn the_newest_page_refused_is_said() {
    provider("twice-refused", 1, |_| {});
    let mut pool = pool("sign-in-twice-refused");
    let sign_in = || Job::SignIn { account: account("twice-refused") };
    let (older, newer) = (page(&mut pool, sign_in()), page(&mut pool, sign_in()));
    land(&older, "error=access_denied");
    let said = said_next(&pool);
    assert!(!said.iter().any(asked_again), "the newer still waits: {said:?}");
    land(&newer, "error=access_denied");
    until(&pool, "the refusal", asked_again);
    let again = page(&mut pool, sign_in());
    land(&again, "code=c");
    until(&pool, "signed in", signed_in);
    let later = page(&mut pool, sign_in());
    land(&later, "error=access_denied");
    until(&pool, "the later refusal", asked_again);
}

/// An older page refused with Microsoft To Do's permission opens no other page (#476) once the
/// account is signed in.
#[test]
fn an_older_page_refused_opens_no_other() {
    provider("twice-to-do", 1, |p| p.scope = "mail https://graph.microsoft.com/Tasks.ReadWrite".into());
    let mut pool = pool("sign-in-twice-to-do");
    let sign_in = || Job::SignIn { account: account("twice-to-do") };
    let (older, newer) = (page(&mut pool, sign_in()), page(&mut pool, sign_in()));
    land(&newer, "code=c");
    until(&pool, "signed in", signed_in);
    land(&older, "error=consent_required");
    let said = said_next(&pool);
    assert!(!said.iter().any(|e| matches!(e, Event::OpenUrl { .. }) || asked_again(e)), "{said:?}");
}

/// The directory's permission, asked for twice, the same: given on one page, the other's end
/// doesn't say the directory can't be searched.
#[test]
fn a_directory_page_left_open_says_nothing_once_its_allowed() {
    provider("twice-directory", 1, |_| {});
    let mut pool = pool("directory-twice");
    let ask = || Job::AllowDirectory { account: AccountConfig { graph: Some("http://127.0.0.1:9/v1.0".into()), ..account("twice-directory") } };
    let (older, newer) = (page(&mut pool, ask()), page(&mut pool, ask()));
    land(&newer, "code=c");
    until(&pool, "allowed", |e| matches!(e, Event::DirectoryAllowed { error: None, .. }));
    land(&older, "error=access_denied");
    let said = said_next(&pool);
    assert!(!said.iter().any(|e| matches!(e, Event::DirectoryAllowed { .. })), "{said:?}");
}
