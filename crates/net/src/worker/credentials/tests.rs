use std::sync::Arc;

use mailcraft_store::Store;

use super::super::{Auth, Pool, SyncOptions, Worker};
use super::*;

/// Found in review: the password just given was kept for signing in only when the account's lock
/// on it could be had whole, unlike everywhere else it's taken: after a thread panicked holding
/// it, the account signed in with no password, and nothing said why.
#[test]
fn a_password_given_is_kept_after_a_thread_panicked_holding_the_lock() {
    let store = Store::memory();
    let pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let acc = AccountConfig { id: "a1".into(), ..Default::default() };
    let mut w = Worker::new(acc, Auth::shared(""), store, pool.sink.clone(), SyncOptions::default());
    w.creds = Some(Arc::new(MemoryCredentials::default()));
    w.keychain = Some(Some("pw".into()));
    let held = w.auth.clone();
    let _ = std::thread::spawn(move || {
        let _held = held.lock();
        panic!("a thread panicking with the lock held");
    })
    .join();
    assert!(w.auth.is_poisoned());
    assert!(w.settle_password());
    assert_eq!(w.auth.lock().unwrap_or_else(std::sync::PoisonError::into_inner).secret, "pw");
}

/// A store where keeping a sign-in is chosen, as a portable copy's (issue #260): what was asked
/// of it, in order.
#[derive(Default)]
struct Choosing {
    asked: Mutex<Vec<String>>,
    remembered: Mutex<HashMap<String, bool>>,
    kept: MemoryCredentials,
}

impl Choosing {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Credentials for Choosing {
    fn get(&self, account: &AccountConfig) -> Option<String> {
        self.asked.lock().unwrap().push("get".into());
        self.kept.get(account)
    }
    fn set(&self, account: &AccountConfig, password: &str) -> std::result::Result<(), String> {
        self.asked.lock().unwrap().push(format!("set {password}"));
        self.kept.set(account, password)
    }
    fn delete(&self, account: &AccountConfig) {
        self.kept.delete(account);
    }
    fn get_smtp(&self, _: &AccountConfig) -> Option<String> {
        None
    }
    fn set_smtp(&self, _: &AccountConfig, _: &str) -> std::result::Result<(), String> {
        Ok(())
    }
    fn delete_smtp(&self, _: &AccountConfig) {}
    fn remember(&self, account: &AccountConfig, on: bool) {
        self.asked.lock().unwrap().push(format!("remember {on}"));
        self.remembered.lock().unwrap().insert(account.id.clone(), on);
    }
    fn remembered(&self, account: &AccountConfig) -> Option<bool> {
        Some(self.remembered.lock().unwrap().get(&account.id).copied().unwrap_or(false))
    }
}

/// Everything the pool says within a moment.
fn said(pool: &Pool) -> Vec<mailcraft_model::Event> {
    std::iter::from_fn(|| pool.wait(std::time::Duration::from_millis(50))).collect()
}

/// Issue #260: the choice to keep a sign-in reaches the store before the password it's for, and
/// one found kept is said, so the box asking for it again starts ticked; one held for the run
/// alone says nothing.
#[test]
fn keeping_a_sign_in_is_chosen_before_it_is_given() {
    let store = Store::memory();
    let creds = Arc::new(Choosing::default());
    let mut pool = Pool::new(store.clone(), creds.clone());
    // Working offline, the start is kept on this thread, where the order can be read.
    pool.submit(mailcraft_model::Job::WorkOffline { on: true });
    let acc = AccountConfig { id: "a1".into(), ..Default::default() };
    pool.submit(mailcraft_model::Job::Remember { account: acc.clone(), on: true });
    pool.submit(mailcraft_model::Job::Start { account: acc.clone(), password: Some(mailcraft_model::job::Secret("pw".into())) });
    assert_eq!(creds.asked(), ["remember true", "set pw"]);
    let _ = said(&pool);

    // At the next start, read from where it was kept: said.
    let start = |pool: &Pool| {
        let mut w = Worker::new(acc.clone(), Auth::shared(""), store.clone(), pool.sink.clone(), SyncOptions::default());
        w.creds = Some(creds.clone());
        w.keychain = Some(None);
        assert!(w.settle_password());
        assert_eq!(w.auth.lock().unwrap().secret, "pw");
    };
    start(&pool);
    let events = said(&pool);
    assert!(events.iter().any(|e| matches!(e, mailcraft_model::Event::Remembered { account } if account == "a1")), "{events:?}");

    // Held for the run alone: nothing said.
    pool.submit(mailcraft_model::Job::Remember { account: acc.clone(), on: false });
    start(&pool);
    let events = said(&pool);
    assert!(!events.iter().any(|e| matches!(e, mailcraft_model::Event::Remembered { .. })), "{events:?}");
}
