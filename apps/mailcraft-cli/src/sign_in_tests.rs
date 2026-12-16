//! Commands for an account that signs in through the browser: what goes to the workers, and
//! what the wait for the address its page ends on takes to end. On events written here, with no
//! provider and no network.

use std::collections::VecDeque;

use super::*;

/// Workers that hand out the events written for them, keeping every job submitted.
struct Scripted {
    events: VecDeque<Event>,
    jobs: Vec<Job>,
}

impl Scripted {
    fn with(events: Vec<Event>) -> Scripted {
        Scripted { events: events.into(), jobs: Vec::new() }
    }
}

impl Workers for Scripted {
    fn submit(&mut self, job: Job) {
        // As the pool does: the address pasted reaches the sign-in waiting for it, which ends.
        if let Job::PastedSignIn { account, .. } = &job {
            self.events.push_back(Event::SignedIn { account: account.clone(), user: None });
        }
        self.jobs.push(job);
    }
    fn wait(&mut self, timeout: Duration) -> Option<Event> {
        if self.events.is_empty() {
            std::thread::sleep(timeout);
        }
        self.events.pop_front()
    }
}

/// A session on a data folder of its own, with an account that signs in through the browser and
/// looks for mail only when asked (issue #104).
fn account(name: &str) -> (std::path::PathBuf, Store, Session, String) {
    let root = std::env::temp_dir().join(format!("mailcraft-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = open_store(&root, &root.join("files")).unwrap();
    let mut s = session(&store, &root, Default::default());
    s.oauth_available = vec!["nowhere".into()];
    let add = json!({
        "email": "zoe@contoso.example",
        "oauth": "nowhere",
        "imapHost": "imap.contoso.example",
        "smtpHost": "smtp.contoso.example",
        "deferSignIn": true,
    });
    let id = s.run("account.add", &add).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    if let Some(a) = s.accounts.iter_mut().find(|a| a.config.id == id) {
        a.config.check_by_hand = true;
    }
    (root, store, s, id)
}

/// A line source giving `typed`, its end held open after them.
fn typed(typed: &[&str]) -> (Lines, mpsc::Sender<String>) {
    let (tx, rx) = mpsc::channel();
    for line in typed {
        let _ = tx.send((*line).to_string());
    }
    (Box::new(move || Ok(rx)), tx)
}

/// The account is signed in and its worker started before the command goes on. The start is the
/// command's own asking, although the account looks for mail only when asked; what the user
/// chose stays as it is.
#[test]
fn nothing_follows_before_the_account_is_started() {
    let (root, store, mut s, id) = account("signed-in");
    let mut w = Scripted::with(vec![Event::SignedIn { account: id.clone(), user: None }]);
    let config = s.account(&id).unwrap().config.clone();
    start_on(&mut s, &mut w, config, None, typed(&[]).0).unwrap();
    match w.jobs.as_slice() {
        [Job::SignIn { account: signing }, Job::Start { account: started, password: None }] => {
            assert_eq!((signing.id.as_str(), started.id.as_str()), (id.as_str(), id.as_str()));
            assert!(!started.check_by_hand, "started by the command");
        }
        other => panic!("{other:?}"),
    }
    assert!(s.account(&id).unwrap().config.check_by_hand, "the account's own setting");
    drop((s, store));
    let _ = std::fs::remove_dir_all(&root);
}

/// A sign-in that ends without an address (its time ran out, or it was refused) ends the wait
/// for one.
#[test]
fn a_sign_in_that_ends_ends_the_wait_for_the_address() {
    let (root, store, mut s, id) = account("pasting");
    let page = Event::PasteSignIn { account: id.clone(), url: "https://login.example/authorize?x".into() };
    let over = SyncStatus::NeedsPassword { error: "the sign-in wasn't finished in time".into() };
    let mut w = Scripted::with(vec![page, Event::Status { account: id.clone(), status: over }]);
    let config = s.account(&id).unwrap().config.clone();
    let (lines, typing) = typed(&[]);
    let began = Instant::now();
    let e = start_on(&mut s, &mut w, config, None, lines).unwrap_err();
    assert!(e.contains("wasn't finished in time"), "{e}");
    assert!(began.elapsed() < Duration::from_secs(30), "{:?}", began.elapsed());
    drop((typing, s, store));
    let _ = std::fs::remove_dir_all(&root);
}

/// `send` waits for the sign-in before the message goes, and says what the sign-in says: a
/// message sent to an account with no worker yet is kept in the Outbox instead.
#[test]
fn send_waits_for_the_sign_in() {
    let (root, store, mut s, id) = account("send-oauth");
    let args =
        Args { rest: ["send", "--to", "ann@contoso.example", "--subject", "Plans", "--body", "See you"].iter().map(|a| a.to_string()).collect() };
    let e = commands::send(&mut s, &store, &args).unwrap_err();
    assert!(e.contains("isn't set up in this copy"), "{e}");
    assert!(!e.contains("Outbox"), "{e}");
    assert!(store.outbox(&id).is_empty(), "nothing waiting to go");
    drop((s, store));
    let _ = std::fs::remove_dir_all(&root);
}

/// The address pasted goes to the sign-in waiting for it, which then starts the account; one
/// that doesn't read as an address is said and asked for again.
#[test]
fn the_address_pasted_finishes_the_sign_in() {
    let (root, store, mut s, id) = account("pasted");
    let mut w = Scripted::with(vec![Event::PasteSignIn { account: id.clone(), url: "https://login.example/authorize?state=s1".into() }]);
    let config = s.account(&id).unwrap().config.clone();
    let address = "https://login.example/nativeclient?code=c1&state=s1";
    let (lines, typing) = typed(&["not an address", &format!(" {address}\n")]);
    start_on(&mut s, &mut w, config, None, lines).unwrap();
    match w.jobs.as_slice() {
        [Job::SignIn { .. }, Job::PastedSignIn { account, address: pasted }, Job::Start { account: started, .. }] => {
            assert_eq!((account.as_str(), pasted.0.as_str()), (id.as_str(), address));
            assert!(!started.check_by_hand);
        }
        other => panic!("{other:?}"),
    }
    drop((typing, s, store));
    let _ = std::fs::remove_dir_all(&root);
}
