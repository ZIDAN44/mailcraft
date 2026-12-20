//! Issue #450: an account shown by a name of its own.

use mailcraft_model::dates::Clock;
use serde_json::json;

use super::*;

const NOW: i64 = 1_792_000_000;

fn two_accounts(store: &Store) -> Session {
    let config = |id: &str, email: &str| AccountConfig { id: id.into(), name: "Zoe Park".into(), email: email.into(), ..Default::default() };
    store.save_accounts(&[config("a1", "zoe.park@studio.example"), config("a2", "zoe@soundlab.example")]).unwrap();
    Session::open(Some(store.clone()), Clock::new(NOW, 0))
}

/// Named, an account is shown by its name, kept for the next start; the other accounts, its
/// sender's name and how it connects are as they were. Named nothing, it's its address again.
#[test]
fn an_account_is_shown_by_the_name_given_to_it() {
    let store = Store::memory();
    let mut s = two_accounts(&store);
    let before = s.account("a2").unwrap().config.clone();
    assert_eq!(s.account("a2").unwrap().shown_name(), "zoe@soundlab.example");
    let done = s.run("account.rename", &json!({"account": "a2", "name": "  Band\nmail\u{7} "})).unwrap();
    assert_eq!(done["name"], "Band mail");
    let a = s.account("a2").unwrap();
    assert_eq!((a.shown_name(), a.config.name.as_str(), a.config.email.as_str()), ("Band mail", "Zoe Park", "zoe@soundlab.example"));
    assert!(a.config.same_connection(&before), "nothing of how it connects");
    assert_eq!(s.account("a1").unwrap().shown_name(), "zoe.park@studio.example");
    let mut s = Session::open(Some(store.clone()), Clock::new(NOW, 0));
    assert_eq!(s.account("a2").unwrap().shown_name(), "Band mail", "kept");
    s.run("account.rename", &json!({"account": "a2", "name": "x".repeat(300)})).unwrap();
    assert_eq!(s.account("a2").unwrap().shown_name().chars().count(), 100);
    s.run("account.rename", &json!({"account": "a2", "name": " "})).unwrap();
    assert_eq!(s.account("a2").unwrap().shown_name(), "zoe@soundlab.example");
    s.run("account.rename", &json!({"account": "a2", "name": "Band"})).unwrap();
    s.run("account.rename", &json!({"account": "a2"})).unwrap();
    assert_eq!(s.account("a2").unwrap().shown_name(), "zoe@soundlab.example", "no name given: its address");
    assert!(s.run("account.rename", &json!({"account": "nobody", "name": "X"})).is_err());
}
