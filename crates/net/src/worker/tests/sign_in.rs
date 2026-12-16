//! Browser sign-ins through a redirect of the provider's own: one that ends says and keeps
//! nothing after.

use super::*;
use mailcraft_model::job::Secret;

const REDIRECT: &str = "https://login.example/common/oauth2/nativeclient";

/// A pool whose accounts sign in with test provider `id`, its token endpoint at `token`.
fn pool_signing_in(id: &str, token: &str) -> (Pool, Arc<MemoryCredentials>, AccountConfig) {
    let p = crate::oauth::Provider { id: id.into(), redirect: Some(REDIRECT.into()), ..crate::oauth::tests::local(token) };
    crate::oauth::TEST_PROVIDERS.lock().unwrap().push(p);
    let creds = Arc::new(MemoryCredentials::default());
    let pool = Pool::new(crate::fake::store(id), creds.clone());
    let account = AccountConfig { id: "a1".into(), email: "zoe@x.example".into(), oauth: Some(id.into()), ..Default::default() };
    (pool, creds, account)
}

/// The address the sign-in page `url` ends on, with its code.
fn ended_on(url: &str) -> Secret {
    let state = url.split("state=").nth(1).and_then(|s| s.split('&').next()).unwrap_or_default();
    Secret(format!("{REDIRECT}?code=c&state={state}"))
}

/// Found in review: an account removed while its sign-in waited for the address kept that
/// sign-in waiting, and the address pasted afterwards signed in whatever account had the id by
/// then. The removal ends it: the address finds no sign-in, and nothing is traded or kept.
#[test]
fn a_sign_in_ends_with_its_account() {
    let (base, seen) = crate::http::tests::serve(vec![]);
    let (mut pool, creds, account) = pool_signing_in("removed-sign-in", &format!("{base}/token"));
    pool.submit(Job::SignIn { account: account.clone() });
    let said = until(&pool, "the page", |e| matches!(e, Event::PasteSignIn { .. }));
    let Some(Event::PasteSignIn { url, .. }) = said.last() else { panic!("{said:?}") };
    pool.submit(Job::Remove { account: "a1".into() });
    pool.submit(Job::PastedSignIn { account: "a1".into(), address: ended_on(url) });
    let said = until(&pool, "the address refused", |e| matches!(e, Event::Status { .. } | Event::SignedIn { .. }));
    assert!(
        matches!(said.last(), Some(Event::Status { status: SyncStatus::NeedsPassword { error }, .. }) if error.contains("no sign-in")),
        "{said:?}"
    );
    assert_eq!(Credentials::get(&*creds, &account), None);
    assert!(seen.join().unwrap().is_empty(), "a code traded");
}

/// Found in review: a sign-in begun again had the one it replaced say it ended ("begun
/// again") after the new page was asked for. Only the new one is heard from, and it signs in.
#[test]
fn a_sign_in_begun_again_silences_the_first() {
    let body = r#"{"access_token":"t1","refresh_token":"r1","expires_in":3600}"#;
    let token = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let (base, seen) = crate::http::tests::serve(vec![token.into_bytes()]);
    let (mut pool, creds, account) = pool_signing_in("restarted-sign-in", &format!("{base}/token"));
    pool.submit(Job::SignIn { account: account.clone() });
    until(&pool, "the first page", |e| matches!(e, Event::PasteSignIn { .. }));
    pool.submit(Job::SignIn { account: account.clone() });
    let mut said = until(&pool, "the second page", |e| matches!(e, Event::PasteSignIn { .. }));
    let Some(Event::PasteSignIn { url, .. }) = said.last() else { panic!("{said:?}") };
    pool.submit(Job::PastedSignIn { account: "a1".into(), address: ended_on(url) });
    said.extend(until(&pool, "signed in", |e| matches!(e, Event::SignedIn { .. } | Event::Status { .. })));
    assert!(matches!(said.last(), Some(Event::SignedIn { .. })), "{said:?}");
    assert!(!said.iter().any(|e| matches!(e, Event::Status { .. })), "the first sign-in heard from: {said:?}");
    assert_eq!(Credentials::get(&*creds, &account).as_deref(), Some("r1"));
    assert_eq!(seen.join().unwrap().len(), 1);
}
