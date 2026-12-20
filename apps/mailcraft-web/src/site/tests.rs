//! Issue #457: the site's account, who signed in, and where the site's sign-in goes.

use serde_json::json;

use super::*;

fn site(auth: SiteAuth) -> SiteAccount {
    SiteAccount { jmap: "https://mail.example.org/.well-known/jmap".into(), user: Some("https://sso.example.org/whoami".into()), auth }
}

fn ana() -> Who {
    Who { email: "ana@example.org".into(), name: "Ana Lima".into() }
}

/// The site's sign-in goes to the page's origin and to the profile's addresses' alone.
#[test]
fn the_sites_sign_in_goes_where_the_profile_says() {
    let o = origins(&site(SiteAuth::Bearer("https://sso.example.org/token".into())), "https://mail.example.org");
    assert_eq!(&*o, ["https://mail.example.org".to_string(), "https://sso.example.org".to_string()]);
    let o = origins(&SiteAccount { user: None, ..site(SiteAuth::Session) }, "https://web.example.org");
    assert_eq!(&*o, ["https://web.example.org".to_string(), "https://mail.example.org".to_string()]);
}

#[test]
fn who_signed_in_is_read_from_the_sites_answer() {
    assert_eq!(who_from(&json!({"email": " ana@example.org ", "name": "Ana Lima\u{7}"})), Some(ana()));
    let idp = who_from(&json!({"preferred_username": "ana@example.org"})).unwrap();
    assert_eq!((idp.email.as_str(), idp.name.as_str()), ("ana@example.org", ""));
    assert_eq!(who_from(&json!({"email": "not an address", "preferred_username": "ana"})), None);
    assert_eq!(who_named("ana@example.org").map(|w| w.email), Some("ana@example.org".into()));
    assert_eq!(who_named("ana"), None);
}

#[test]
fn a_token_is_taken_only_as_a_header_carries_it() {
    assert_eq!(token_from(&json!({"access_token": "eyJ.a-b_c~d", "expires_in": 300})).as_deref(), Some("eyJ.a-b_c~d"));
    assert_eq!(token_from(&json!({"token": "t1"})).as_deref(), Some("t1"));
    for bad in [json!({"access_token": "a b"}), json!({"access_token": "a\r\nX-Evil: 1"}), json!({"access_token": ""}), json!({"id_token": "t"})] {
        assert_eq!(token_from(&bad), None, "{bad}");
    }
}

/// Someone signed in finds their account: added once, the same one at every visit after; one of
/// another address on the same server (someone else, earlier, on this browser) isn't theirs.
#[test]
fn the_account_is_added_once_and_found_after() {
    let s = site(SiteAuth::Session);
    let Preset::New(mut added) = preset([], &s, &ana()) else { panic!("added") };
    assert_eq!((added.email.as_str(), added.name.as_str(), added.jmap.as_deref()), ("ana@example.org", "Ana Lima", Some(s.jmap.as_str())));
    added.id = "a2".into();
    let other = AccountConfig { id: "a1".into(), email: "ben@example.org".into(), jmap: Some(s.jmap.clone()), ..Default::default() };
    let again = Who { email: "ANA@example.org".into(), ..ana() };
    assert_eq!(preset([&other, &added], &s, &again), Preset::Kept("a2".into()));
    added.jmap = Some("https://MAIL.example.org/.well-known/jmap/".into());
    assert_eq!(preset([&other, &added], &s, &ana()), Preset::Kept("a2".into()), "the same address written another way");
    let sign_in = SiteSignIn::new(&s, &ana(), Rc::from([]));
    assert!(sign_in.is_for(&added) && !sign_in.is_for(&other));
}

/// The accounts of a browser people share: kept in `store` as each session keeps them.
fn opened(store: &mailcraft_engine::store::Store) -> Session {
    Session::open(Some(store.clone()), mailcraft_engine::model::dates::Clock::new(1_792_000_000, 0))
}

/// What went from `store` since the last look, by account id.
fn gone_from(store: &mailcraft_engine::store::Store) -> Vec<String> {
    store.take_changes().into_iter().filter(|(_, v)| v.is_none()).filter_map(|(p, _)| Some(p.split_once('/')?.0.to_string())).collect()
}

fn ids(session: &Session) -> Vec<String> {
    session.accounts.iter().map(|a| format!("{} {}", a.config.id, a.config.email)).collect()
}

fn ben() -> Who {
    Who { email: "ben@example.org".into(), name: "Ben".into() }
}

/// On a browser people share, the site's account of whoever signed in before goes, with what it
/// kept, when someone else signs in (comment on issue #457): it asked for their password, and what
/// of their mail had come down could be read. An account added by hand stays, on the site's own
/// server too (a team's mailbox), and so does one on another server.
#[test]
fn someone_elses_site_account_goes_with_what_it_kept() {
    let s = site(SiteAuth::Session);
    let store = mailcraft_engine::store::Store::memory();
    store.track_changes();
    let mut session = opened(&store);
    set_up(&mut session, &store, &s, &ben());
    for (email, jmap) in [("team@example.org", s.jmap.as_str()), ("ben@other.example", "https://jmap.other.example/session")] {
        session.run("account.add", &json!({"email": email, "password": "pw", "jmap": jmap})).unwrap();
    }
    assert_eq!(ids(&session), ["a1 ben@example.org", "a2 team@example.org", "a3 ben@other.example"]);
    store.save_folders("a1", &[mailcraft_engine::model::Folder { account: "a1".into(), path: "INBOX".into(), ..Default::default() }]).unwrap();
    store.take_changes();

    // Ana signs in next on the same browser.
    let mut session = opened(&store);
    set_up(&mut session, &store, &s, &ana());
    assert_eq!(ids(&session), ["a2 team@example.org", "a3 ben@other.example", "a4 ana@example.org"]);
    let gone = gone_from(&store);
    assert!(gone.iter().any(|a| a == "a1") && gone.iter().all(|a| a == "a1"), "{gone:?}");
    // At her next visit, nothing changes.
    let mut session = opened(&store);
    set_up(&mut session, &store, &s, &ana());
    assert_eq!(ids(&session), ["a2 team@example.org", "a3 ben@other.example", "a4 ana@example.org"]);
}

/// The site's accounts added before the site's list of them was kept are told from those added
/// by hand on its server as the site made them (issue #457): its user name its address, and no
/// days of keeping POP mail, which adding one by hand always sets.
#[test]
fn a_site_account_from_before_its_list_still_goes() {
    let s = site(SiteAuth::Session);
    let store = mailcraft_engine::store::Store::memory();
    let mut session = opened(&store);
    let Preset::New(earlier) = preset([], &s, &ben()) else { panic!("added") };
    session.add_account(*earlier, None).unwrap();
    session.run("account.add", &json!({"email": "team@example.org", "password": "pw", "jmap": s.jmap})).unwrap();
    let mut session = opened(&store);
    assert_eq!(added_by_site(&session, &s, None), ["a1".to_string()]);
    set_up(&mut session, &store, &s, &ana());
    assert_eq!(ids(&session), ["a2 team@example.org", "a3 ana@example.org"]);
    assert_eq!(store.load_doc::<Option<Vec<String>>>(ADDED).unwrap(), Some(vec!["a3".to_string()]));
}
