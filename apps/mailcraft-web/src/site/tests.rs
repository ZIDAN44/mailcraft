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
