//! How an account's servers are signed in to (issue #123): chosen as it's added or changed, kept
//! with it, and refused where there's nothing to choose.

use super::*;
use mailcraft_model::SignInMethod;

/// NTLM for the incoming server and no sign-in for the outgoing one, as a company's own Exchange
/// may want: kept with the account (in its settings file, never "automatic"), a change
/// reconnecting with it, and left as it was when not given.
#[test]
fn sign_in_methods_are_chosen_kept_and_reconnected_with() {
    let mut s = sample_session("sign-in-methods");
    let add = json!({"email": "riley@corp.example", "password": "pw", "username": "CORP\\riley", "imapHost": "mail.corp.example",
        "smtpHost": "mail.corp.example", "signIn": "ntlm", "smtpSignIn": "none"});
    let id = s.run("account.add", &add).unwrap()["account"].as_str().unwrap().to_string();
    let methods = |s: &Session| s.account(&id).map(|a| (a.config.sign_in, a.config.smtp_sign_in));
    assert_eq!(methods(&s), Some((SignInMethod::Ntlm, SignInMethod::None)));
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { account, .. }] if account.sign_in == SignInMethod::Ntlm));
    let file_path = s.store.as_ref().unwrap().root().join("accounts.json");
    let saved = || std::fs::read_to_string(&file_path).unwrap();
    let file = saved();
    assert!(file.contains("\"ntlm\"") && file.contains("\"none\""), "{file}");
    // Changed: the account reconnects with it.
    s.run("account.update", &json!({"account": id, "smtpSignIn": "password"})).unwrap();
    assert_eq!(methods(&s), Some((SignInMethod::Ntlm, SignInMethod::Password)));
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { account, .. }] if account.smtp_sign_in == SignInMethod::Password));
    // Not given: as it was.
    s.run("account.update", &json!({"account": id, "name": "Riley"})).unwrap();
    assert_eq!(methods(&s), Some((SignInMethod::Ntlm, SignInMethod::Password)));
    // Unknown, or no sign-in for the incoming server: refused, nothing changed.
    for bad in [json!({"account": id, "signIn": "kerberos"}), json!({"account": id, "signIn": "none"}), json!({"account": id, "smtpSignIn": 3})] {
        let refused = s.run("account.update", &bad);
        assert!(refused.is_err() || bad["smtpSignIn"] == json!(3), "{bad}");
        assert_eq!(methods(&s), Some((SignInMethod::Ntlm, SignInMethod::Password)), "{bad}");
    }
    // Back to automatic: nothing written for it.
    s.run("account.update", &json!({"account": id, "signIn": "automatic", "smtpSignIn": "automatic"})).unwrap();
    assert_eq!(methods(&s), Some((SignInMethod::Automatic, SignInMethod::Automatic)));
    assert!(!saved().contains("sign_in"), "{}", saved());
}

/// Accounts that don't sign in to IMAP, POP or SMTP with a password have no method to choose: an
/// Exchange server through EWS (NTLM already, by itself), JMAP, one signing in with Microsoft.
#[test]
fn only_password_accounts_choose_how_they_sign_in() {
    let mut s = sample_session("sign-in-methods-not");
    s.oauth_available = vec!["microsoft".into()];
    for add in [
        json!({"email": "riley@contoso.example", "password": "pw", "ews": "mail.contoso.example", "signIn": "ntlm"}),
        json!({"email": "riley@jmap.example", "password": "pw", "jmap": "https://jmap.example/session", "smtpSignIn": "none"}),
        json!({"email": "riley@contoso.onmicrosoft.com", "oauth": "microsoft", "signIn": "password"}),
    ] {
        let e = s.run("account.add", &add).unwrap_err();
        assert!(e.to_string().contains("choose how"), "{add}: {e}");
    }
    // Automatic is what every account has: given, it's no choice.
    let ews = json!({"email": "riley@contoso.example", "password": "pw", "ews": "mail.contoso.example", "signIn": "automatic"});
    assert!(s.run("account.add", &ews).is_ok());
}

/// Issue #260: a portable copy asked for a password can keep it on this computer. The choice goes
/// out ahead of the start with the password, so the keychain has it when the password comes; one
/// found kept there is ticked when asked again; removing the account forgets it. An installed
/// copy keeps every password in the keychain and has nothing to choose.
#[test]
fn a_portable_copy_keeps_a_password_on_this_computer_when_asked() {
    let mut s = sample_session("remember-portable");
    s.portable = true;
    let add = json!({"email": "zoe@example.org", "password": "pw", "imapHost": "mail.example.org", "smtpHost": "mail.example.org"});
    let id = s.run("account.add", &add).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    s.run("account.setPassword", &json!({"account": id, "password": "pw", "remember": true})).unwrap();
    assert!(
        matches!(s.take_jobs().as_slice(), [Job::Remember { account, on: true }, Job::Start { password: Some(p), .. }] if account.id == id && p.0 == "pw")
    );
    assert!(s.remembered.contains(&id));
    // Unticked when asked again: memory only, and what this computer kept forgotten.
    s.run("account.setPassword", &json!({"account": id, "password": "pw2", "remember": false})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Remember { on: false, .. }, Job::Start { .. }]));
    assert!(!s.remembered.contains(&id));
    // Not said: as it was.
    s.run("account.setPassword", &json!({"account": id, "password": "pw3"})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { .. }]));
    // Found kept at a start: ticked; for an account that's gone, nothing.
    s.apply(Event::Remembered { account: id.clone() });
    s.apply(Event::Remembered { account: "a99".into() });
    assert_eq!(s.remembered.iter().collect::<Vec<_>>(), [&id]);
    s.run("account.remove", &json!({"account": id})).unwrap();
    assert!(s.remembered.is_empty(), "forgotten with the account");
    // A password for an account that's gone is refused, and nothing is chosen.
    assert!(s.run("account.setPassword", &json!({"account": id, "password": "pw", "remember": true})).is_err());
    assert!(s.remembered.is_empty() && s.take_jobs().iter().all(|j| !matches!(j, Job::Remember { .. })));

    // Installed: nothing to choose.
    let mut s = sample_session("remember-installed");
    let id = s.run("account.add", &add).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    s.run("account.setPassword", &json!({"account": id, "password": "pw", "remember": false})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { .. }]));
    assert!(s.remembered.is_empty());
}

/// Exchange Online through EWS, signing in with Microsoft: added with no password, it signs in
/// through the browser. A sign-in whose page ends elsewhere than this computer waits for the
/// address the user pastes, which goes to it once it reads as one.
#[test]
fn an_ews_account_signs_in_with_microsoft_and_a_pasted_address() {
    let mut s = sample_session("ews-oauth");
    s.oauth_available = vec!["microsoft".into()];
    let add = json!({"email": "riley@contoso.example", "ews": "outlook.office365.com", "oauth": "microsoft"});
    let id = s.run("account.add", &add).unwrap()["account"].as_str().unwrap().to_string();
    match s.take_jobs().as_slice() {
        [Job::SignIn { account }] => assert_eq!(
            (account.oauth.as_deref(), account.ews.as_deref()),
            (Some("microsoft"), Some("https://outlook.office365.com/EWS/Exchange.asmx"))
        ),
        other => panic!("{other:?}"),
    }
    let url = "https://login.example/authorize?state=s1";
    s.apply(Event::PasteSignIn { account: id.clone(), url: url.into() });
    assert_eq!(s.paste_sign_in, [(id.clone(), url.into())]);
    for junk in ["", "not an address", "https://login.example/nativeclient?state=s1"] {
        assert!(s.run("account.pasteSignIn", &json!({"account": id, "address": junk})).is_err(), "{junk}");
    }
    assert!(s.take_jobs().is_empty());
    let pasted = " https://login.example/nativeclient?code=c1&state=s1\n";
    s.run("account.pasteSignIn", &json!({"account": id, "address": pasted})).unwrap();
    match s.take_jobs().as_slice() {
        [Job::PastedSignIn { account, address }] => assert_eq!((account.as_str(), address.0.as_str()), (id.as_str(), pasted.trim())),
        other => panic!("{other:?}"),
    }
    assert!(s.paste_sign_in.is_empty());
}

/// Two accounts asking for the address in one go each have their prompt, in turn; one asking
/// again replaces its own, and the address pasted for one leaves the other's.
#[test]
fn every_account_waiting_for_its_sign_in_address_is_asked() {
    let mut s = sample_session("paste-sign-ins");
    let add = json!({"email": "riley@contoso.example", "ews": "outlook.office365.com", "oauth": "microsoft"});
    s.oauth_available = vec!["microsoft".into()];
    let id = s.run("account.add", &add).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::PasteSignIn { account: "sample".into(), url: "https://login.example/a?state=1".into() });
    s.apply(Event::PasteSignIn { account: id.clone(), url: "https://login.example/b?state=1".into() });
    s.apply(Event::PasteSignIn { account: "sample".into(), url: "https://login.example/a?state=2".into() });
    s.apply(Event::PasteSignIn { account: "gone".into(), url: "https://login.example/c".into() });
    assert_eq!(
        s.paste_sign_in,
        [(id.clone(), "https://login.example/b?state=1".into()), ("sample".into(), "https://login.example/a?state=2".into())]
    );
    s.run("account.pasteSignIn", &json!({"account": id, "address": "https://login.example/nativeclient?code=c1&state=1"})).unwrap();
    assert_eq!(s.paste_sign_in, [("sample".to_string(), "https://login.example/a?state=2".to_string())]);
}

/// Found in review: a sign-in that ended (not finished in time, its account removed…) left its
/// prompt queued, for a page nothing would finish. Its end drops it, and the other account's
/// stays; a page of a sign-in begun after is asked for.
#[test]
fn a_sign_in_ended_is_asked_for_no_more() {
    let mut s = sample_session("paste-sign-in-ended");
    let add = json!({"email": "riley@contoso.example", "ews": "outlook.office365.com", "oauth": "microsoft"});
    s.oauth_available = vec!["microsoft".into()];
    let id = s.run("account.add", &add).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::PasteSignIn { account: "sample".into(), url: "https://login.example/a?state=1".into() });
    s.apply(Event::PasteSignIn { account: id.clone(), url: "https://login.example/b?state=1".into() });
    s.apply(Event::SignInEnded { account: "sample".into() });
    assert_eq!(s.paste_sign_in, [(id.clone(), "https://login.example/b?state=1".to_string())]);
    assert!(s.sign_in_ended.contains("sample"));
    s.apply(Event::PasteSignIn { account: "sample".into(), url: "https://login.example/a?state=2".into() });
    assert!(s.sign_in_ended.is_empty());
    assert_eq!(s.paste_sign_in.len(), 2);
}
