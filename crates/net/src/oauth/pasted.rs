//! Sign-in through a redirect registered for the client that isn't a listener on this
//! computer: nothing answers where the browser lands, so the user copies that address back,
//! and its code becomes tokens with the same redirect and PKCE verifier.

use mailcraft_model::{SignInAddress, sign_in_address};

use super::*;

/// A sign-in begun: the page to sign in on, and what trading its code needs.
pub struct Pending {
    pub url: String,
    redirect: String,
    state: String,
    verifier: String,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pending(<redacted>)")
    }
}

/// Begin a sign-in coming back to `redirect`.
fn begin(p: &Provider, redirect: &str, login_hint: &str) -> Result<Pending> {
    let state = b64url(&random(16)?);
    let (verifier, challenge) = pkce()?;
    let url = authorize_url(p, redirect, &state, &challenge, login_hint);
    Ok(Pending { url, redirect: redirect.to_string(), state, verifier })
}

/// Trade the code in the address the user pasted for tokens. A refusal says the provider's
/// reason; an address from another sign-in (its `state` not this one's), code or refusal, is
/// refused.
fn finish(p: &Provider, pending: &Pending, pasted: &str) -> Result<Signed> {
    match sign_in_address(pasted).map_err(NetError::Auth)? {
        SignInAddress::Refused { state, .. } | SignInAddress::Code { state, .. } if state != pending.state => {
            Err(NetError::Auth("that address is from another sign-in: sign in again, and paste the address it ends on".into()))
        }
        SignInAddress::Refused { error, description, .. } => {
            let why = if description.is_empty() { error } else { format!("{error}: {description}") };
            Ok(Signed::Refused(NetError::Auth(format!("{} didn't sign you in ({why})", p.name))))
        }
        SignInAddress::Code { code, .. } => token_request(
            p,
            vec![
                ("grant_type", "authorization_code".into()),
                ("code", code),
                ("redirect_uri", pending.redirect.clone()),
                ("code_verifier", pending.verifier.clone()),
            ],
            identity_scope(p),
        )
        .map(Signed::In),
    }
}

/// Sign in through the browser. Back through the listener here ([`authorize`], `open` showing
/// the page), or, for a provider with a redirect of its own, through the address the user
/// pastes: `paste` shows the page's link and returns that address, or why there's none. Either
/// way a refusal with Microsoft To Do's permission is asked again without it.
pub fn sign_in(
    p: &Provider,
    login_hint: &str,
    open: &mut dyn FnMut(&str) -> std::result::Result<(), String>,
    paste: &mut dyn FnMut(&str) -> std::result::Result<String, String>,
    timeout: Duration,
) -> Result<Tokens> {
    let Some(redirect) = &p.redirect else { return authorize(p, login_hint, open, timeout) };
    without_to_do_when_refused(p, |p, _| {
        let pending = begin(p, redirect, login_hint)?;
        let pasted = paste(&pending.url).map_err(NetError::Auth)?;
        finish(p, &pending, &pasted)
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::local;
    use super::*;

    const REDIRECT: &str = "https://login.example/common/oauth2/nativeclient";

    fn json(status: &str, body: &str) -> Vec<u8> {
        format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
    }

    fn param(url: &str, k: &str) -> String {
        query_params(url).into_iter().find(|(n, _)| n == k).map(|(_, v)| v).unwrap_or_default()
    }

    /// The page names the redirect; the pasted address's code is traded with that redirect and
    /// the verifier of the challenge the page carried.
    #[test]
    fn a_pasted_address_signs_in() {
        let (base, seen) = crate::http::tests::serve(vec![json("200 OK", r#"{"access_token":"t1","refresh_token":"r1","expires_in":3600}"#)]);
        let p = Provider { redirect: Some(REDIRECT.into()), ..local(&format!("{base}/token")) };
        let mut opened = Vec::new();
        let mut page = String::new();
        let mut paste = |url: &str| -> std::result::Result<String, String> {
            page = url.to_string();
            Ok(format!("  {REDIRECT}?code=the%2Bcode&state={}&session_state=x\n", param(url, "state")))
        };
        let t = sign_in(
            &p,
            "zoe@x.example",
            &mut |u: &str| {
                opened.push(u.to_string());
                Ok(())
            },
            &mut paste,
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!((t.access.as_str(), t.refresh.as_deref()), ("t1", Some("r1")));
        assert!(opened.is_empty(), "no listener, nothing opened by itself: {opened:?}");
        assert_eq!(param(&page, "redirect_uri"), REDIRECT);
        let seen = seen.join().unwrap();
        let sent = query_params(&format!("?{}", seen[0].rsplit("\r\n").next().unwrap()));
        let sent = |k: &str| sent.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        assert_eq!((sent("code").as_str(), sent("redirect_uri").as_str()), ("the+code", REDIRECT));
        let challenge = b64url(ring::digest::digest(&ring::digest::SHA256, sent("code_verifier").as_bytes()).as_ref());
        assert_eq!(param(&page, "code_challenge"), challenge);
    }

    /// A refusal shows the provider's reason; an address from another sign-in (a code or a
    /// refusal), junk, or none given isn't traded at all.
    #[test]
    fn a_pasted_refusal_or_wrong_address_trades_nothing() {
        let (base, seen) = crate::http::tests::serve(vec![]);
        let p = Provider { redirect: Some(REDIRECT.into()), ..local(&format!("{base}/token")) };
        let answers: [(&dyn Fn(&str) -> std::result::Result<String, String>, &str); 6] = [
            (
                &|u| Ok(format!("{REDIRECT}?error=access_denied&error_description=AADSTS65004%3a+declined&state={}", param(u, "state"))),
                "access_denied: AADSTS65004: declined",
            ),
            (&|_| Ok(format!("{REDIRECT}?code=c&state=someone-elses")), "another sign-in"),
            (&|_| Ok(format!("{REDIRECT}?error=access_denied&state=someone-elses")), "another sign-in"),
            (&|_| Ok(format!("{REDIRECT}?error=access_denied")), "another sign-in"),
            (&|_| Ok("not an address".into()), "no sign-in code"),
            (&|_| Err("the sign-in wasn't finished in time".into()), "in time"),
        ];
        for (answer, said) in answers {
            let e = sign_in(&p, "", &mut |_| Ok(()), &mut |u| answer(u), Duration::from_secs(10)).unwrap_err();
            assert!(matches!(&e, NetError::Auth(m) if m.contains(said)), "{e}");
        }
        assert!(seen.join().unwrap().is_empty());
    }

    /// Through the pool: the sign-in asks for the address with its page, takes the one pasted
    /// for its account, and keeps the refresh token. An address with no sign-in waiting for it
    /// is said to be so.
    #[test]
    fn the_pool_waits_for_the_pasted_address() {
        use mailcraft_model::job::Secret;
        use mailcraft_model::{AccountConfig, Event, Job, SyncStatus};

        let (base, seen) = crate::http::tests::serve(vec![json("200 OK", r#"{"access_token":"t1","refresh_token":"r1","expires_in":3600}"#)]);
        let p = Provider { id: "pasted-test".into(), redirect: Some(REDIRECT.into()), ..local(&format!("{base}/token")) };
        crate::oauth::TEST_PROVIDERS.lock().unwrap().push(p);
        let creds = std::sync::Arc::new(crate::worker::MemoryCredentials::default());
        let mut pool = crate::worker::Pool::new(crate::fake::store("pasted-sign-in"), creds.clone());
        let account = AccountConfig { id: "a1".into(), email: "zoe@x.example".into(), oauth: Some("pasted-test".into()), ..Default::default() };
        pool.submit(Job::PastedSignIn { account: "a1".into(), address: Secret(format!("{REDIRECT}?code=c&state=s")) });
        let said = crate::waiting::until(&pool, "nothing waiting", |e| matches!(e, Event::Status { .. }));
        assert!(said.iter().any(|e| matches!(e, Event::Status { status: SyncStatus::NeedsPassword { error }, .. } if error.contains("no sign-in"))));
        pool.submit(Job::SignIn { account: account.clone() });
        let said = crate::waiting::until(&pool, "the page", |e| matches!(e, Event::PasteSignIn { .. }));
        let Some(Event::PasteSignIn { account: who, url }) = said.last() else { panic!("{said:?}") };
        assert_eq!(who, "a1");
        let address = format!("{REDIRECT}?code=c&state={}", param(url, "state"));
        pool.submit(Job::PastedSignIn { account: "a1".into(), address: Secret(address) });
        crate::waiting::until(&pool, "signed in", |e| matches!(e, Event::SignedIn { .. }));
        assert_eq!(crate::worker::Credentials::get(&*creds, &account).as_deref(), Some("r1"));
        assert_eq!(seen.join().unwrap().len(), 1);
    }

    /// Refused with Microsoft To Do's permission, as a sign-in back to this computer is, the
    /// sign-in asks again without it for another address, and signs in with that one.
    #[test]
    fn a_pasted_refusal_with_to_do_asks_again_without_it() {
        use mailcraft_model::job::Secret;
        use mailcraft_model::{AccountConfig, Event, Job};

        let (base, seen) = crate::http::tests::serve(vec![json("200 OK", r#"{"access_token":"t1","refresh_token":"r1","expires_in":3600}"#)]);
        let p = Provider {
            id: "pasted-to-do".into(),
            scope: format!("mail {TASKS_PERMISSION}"),
            redirect: Some(REDIRECT.into()),
            ..local(&format!("{base}/token"))
        };
        crate::oauth::TEST_PROVIDERS.lock().unwrap().push(p);
        let creds = std::sync::Arc::new(crate::worker::MemoryCredentials::default());
        let mut pool = crate::worker::Pool::new(crate::fake::store("pasted-to-do"), creds.clone());
        let account = AccountConfig { id: "a1".into(), email: "zoe@x.example".into(), oauth: Some("pasted-to-do".into()), ..Default::default() };
        pool.submit(Job::SignIn { account: account.clone() });
        let mut answers = [format!("{REDIRECT}?error=consent_required&state="), format!("{REDIRECT}?code=c&state=")].into_iter();
        let mut scopes = Vec::new();
        let said = loop {
            let said = crate::waiting::until(&pool, "a page or the end", |e| {
                matches!(e, Event::PasteSignIn { .. } | Event::SignedIn { .. } | Event::Status { .. })
            });
            let Some(Event::PasteSignIn { url, .. }) = said.last() else { break said };
            scopes.push(param(url, "scope"));
            let Some(answer) = answers.next() else { panic!("asked a third time") };
            pool.submit(Job::PastedSignIn { account: "a1".into(), address: Secret(format!("{answer}{}", param(url, "state"))) });
        };
        assert!(matches!(said.last(), Some(Event::SignedIn { .. })), "{said:?}");
        assert!(scopes.len() == 2 && scopes[0].contains(TASKS_PERMISSION) && !scopes[1].contains(TASKS_PERMISSION), "{scopes:?}");
        assert_eq!(crate::worker::Credentials::get(&*creds, &account).as_deref(), Some("r1"));
        let seen = seen.join().unwrap();
        assert!(seen.len() == 1 && !seen[0].contains("Tasks.ReadWrite"), "{seen:?}");
    }
}
