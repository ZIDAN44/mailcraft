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

/// A keychain asking the user before it writes (macOS), till `answered`; an answer that doesn't
/// come in time is `unanswered`.
struct Asking {
    kept: MemoryCredentials,
    asks: Mutex<mpsc::Sender<()>>,
    answered: Mutex<mpsc::Receiver<()>>,
    unanswered: AtomicBool,
}

impl Asking {
    fn ask(&self) {
        let _ = self.asks.lock().unwrap().send(());
        if self.answered.lock().unwrap().recv_timeout(Duration::from_secs(5)).is_err() {
            self.unanswered.store(true, Ordering::Relaxed);
        }
    }
}

impl Credentials for Asking {
    fn get(&self, account: &AccountConfig) -> Option<String> {
        self.kept.get(account)
    }
    fn set(&self, account: &AccountConfig, password: &str) -> std::result::Result<(), String> {
        self.ask();
        self.kept.set(account, password)
    }
    fn delete(&self, account: &AccountConfig) {
        self.kept.delete(account);
    }
    fn get_smtp(&self, account: &AccountConfig) -> Option<String> {
        self.kept.get_smtp(account)
    }
    fn set_smtp(&self, account: &AccountConfig, password: &str) -> std::result::Result<(), String> {
        self.kept.set_smtp(account, password)
    }
    fn delete_smtp(&self, account: &AccountConfig) {
        self.kept.delete_smtp(account);
    }
    fn get_secret(&self, account: &AccountConfig, what: &str) -> Option<String> {
        self.kept.get_secret(account, what)
    }
    fn set_secret(&self, account: &AccountConfig, what: &str, secret: &str) -> std::result::Result<(), String> {
        self.ask();
        self.kept.set_secret(account, what, secret)
    }
    fn delete_secret(&self, account: &AccountConfig, what: &str) {
        self.kept.delete_secret(account, what);
    }
}

/// Found in review: a sign-in (or the directory's permission) ended, by its account removed or
/// a sign-in begun again, as the keychain asked the user before keeping its token waited on the
/// window's thread for the answer. It waits for nothing, and the token, kept after it ended, is
/// taken out again, and nothing is said of it.
#[test]
fn a_sign_in_ended_as_the_keychain_asks_waits_for_no_answer() {
    let body = r#"{"access_token":"t1","refresh_token":"r1","expires_in":3600}"#;
    let token = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    for (directory, removed) in [(false, false), (false, true), (true, false), (true, true)] {
        let (base, _seen) = crate::http::tests::serve(vec![token.clone().into_bytes()]);
        let id = format!("asking-sign-in-{directory}-{removed}");
        let p = crate::oauth::Provider { id: id.clone(), redirect: Some(REDIRECT.into()), ..crate::oauth::tests::local(&format!("{base}/token")) };
        crate::oauth::TEST_PROVIDERS.lock().unwrap().push(p);
        let ((asks, asked), (answer, answered)) = (mpsc::channel(), mpsc::channel());
        let creds = Arc::new(Asking {
            kept: MemoryCredentials::default(),
            asks: Mutex::new(asks),
            answered: Mutex::new(answered),
            unanswered: AtomicBool::new(false),
        });
        let mut pool = Pool::new(crate::fake::store(&id), creds.clone());
        let graph = directory.then(|| "http://127.0.0.1:9/v1.0".to_string());
        let account = AccountConfig { id: "a1".into(), email: "zoe@x.example".into(), oauth: Some(id), graph, ..Default::default() };
        let job = || if directory { Job::AllowDirectory { account: account.clone() } } else { Job::SignIn { account: account.clone() } };
        pool.submit(job());
        let said = until(&pool, "the page", |e| matches!(e, Event::PasteSignIn { .. }));
        let Some(Event::PasteSignIn { url, .. }) = said.last() else { panic!("{said:?}") };
        pool.submit(Job::PastedSignIn { account: "a1".into(), address: ended_on(url) });
        asked.recv_timeout(Duration::from_secs(60)).unwrap();
        pool.submit(if removed { Job::Remove { account: "a1".into() } } else { job() });
        answer.send(()).unwrap();
        assert!(!creds.unanswered.load(Ordering::Relaxed), "the window waited for the keychain ({directory}, {removed})");
        // Once what it wrote is out again.
        pool.sink_of("a1").while_on(|| ());
        assert_eq!(creds.get(&account), None, "{directory}, {removed}");
        assert_eq!(creds.get_secret(&account, DIRECTORY_SECRET), None, "{directory}, {removed}");
        let said: Vec<Event> = std::iter::from_fn(|| pool.wait(Duration::ZERO)).collect();
        assert!(!said.iter().any(|e| matches!(e, Event::SignedIn { .. } | Event::DirectoryAllowed { .. })), "{said:?}");
    }
}

/// Found in review: a sign-in (or the directory's permission) that ended left its prompt for
/// the address queued, or open, for a page nothing would finish. Each end is said: begun again,
/// before the new page; its account removed; finished.
#[test]
fn a_sign_in_says_it_ended() {
    let body = r#"{"access_token":"t1","refresh_token":"r1","expires_in":3600}"#;
    let token = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    for directory in [false, true] {
        let (base, _seen) = crate::http::tests::serve(vec![token.clone().into_bytes()]);
        let (mut pool, _creds, mut account) = pool_signing_in(&format!("ended-sign-in-{directory}"), &format!("{base}/token"));
        account.graph = directory.then(|| "http://127.0.0.1:9/v1.0".to_string());
        let job = || if directory { Job::AllowDirectory { account: account.clone() } } else { Job::SignIn { account: account.clone() } };
        let ended = |e: &Event| matches!(e, Event::SignInEnded { account } if account == "a1");
        pool.submit(job());
        until(&pool, "the first page", |e| matches!(e, Event::PasteSignIn { .. }));
        pool.submit(job());
        let said = until(&pool, "the second page", |e| matches!(e, Event::PasteSignIn { .. }));
        assert!(said.iter().any(ended), "{said:?}");
        pool.submit(Job::Remove { account: "a1".into() });
        until(&pool, "the second's end", ended);
        pool.submit(job());
        let said = until(&pool, "the third page", |e| matches!(e, Event::PasteSignIn { .. }));
        let Some(Event::PasteSignIn { url, .. }) = said.last() else { panic!("{said:?}") };
        pool.submit(Job::PastedSignIn { account: "a1".into(), address: ended_on(url) });
        let done = |e: &Event| matches!(e, Event::SignedIn { .. } | Event::Status { .. } | Event::DirectoryAllowed { .. });
        let said = until(&pool, "finished", done);
        assert!(matches!(said.last(), Some(Event::SignedIn { .. } | Event::DirectoryAllowed { error: None, .. })), "{said:?}");
        assert!(said.iter().any(ended), "{directory}: {said:?}");
    }
}
