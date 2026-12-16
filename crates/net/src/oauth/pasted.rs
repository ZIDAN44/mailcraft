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
/// reason; an address from another sign-in (its `state` not this one's) is refused.
fn finish(p: &Provider, pending: &Pending, pasted: &str) -> Result<Tokens> {
    match sign_in_address(pasted).map_err(NetError::Auth)? {
        SignInAddress::Refused { error, description } => {
            let why = if description.is_empty() { error } else { format!("{error}: {description}") };
            Err(NetError::Auth(format!("{} didn't sign you in ({why})", p.name)))
        }
        SignInAddress::Code { state, .. } if state != pending.state => {
            Err(NetError::Auth("that address is from another sign-in: sign in again, and paste the address it ends on".into()))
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
        ),
    }
}

/// Sign in through the browser. Back through the listener here ([`authorize`], `open` showing
/// the page), or, for a provider with a redirect of its own, through the address the user
/// pastes: `paste` shows the page's link and returns that address, or why there's none.
pub fn sign_in(
    p: &Provider,
    login_hint: &str,
    open: &mut dyn FnMut(&str) -> std::result::Result<(), String>,
    paste: &mut dyn FnMut(&str) -> std::result::Result<String, String>,
    timeout: Duration,
) -> Result<Tokens> {
    let Some(redirect) = &p.redirect else { return authorize(p, login_hint, open, timeout) };
    let pending = begin(p, redirect, login_hint)?;
    let pasted = paste(&pending.url).map_err(NetError::Auth)?;
    finish(p, &pending, &pasted)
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

    /// A refusal shows the provider's reason; an address from another sign-in, junk, or none
    /// given isn't traded at all.
    #[test]
    fn a_pasted_refusal_or_wrong_address_trades_nothing() {
        let (base, seen) = crate::http::tests::serve(vec![]);
        let p = Provider { redirect: Some(REDIRECT.into()), ..local(&format!("{base}/token")) };
        let answers: [(&dyn Fn(&str) -> std::result::Result<String, String>, &str); 4] = [
            (&|_| Ok(format!("{REDIRECT}?error=access_denied&error_description=AADSTS65004%3a+declined")), "access_denied: AADSTS65004: declined"),
            (&|_| Ok(format!("{REDIRECT}?code=c&state=someone-elses")), "another sign-in"),
            (&|_| Ok("not an address".into()), "no sign-in code"),
            (&|_| Err("the sign-in wasn't finished in time".into()), "in time"),
        ];
        for (answer, said) in answers {
            let e = sign_in(&p, "", &mut |_| Ok(()), &mut |u| answer(u), Duration::from_secs(10)).unwrap_err();
            assert!(matches!(&e, NetError::Auth(m) if m.contains(said)), "{e}");
        }
        assert!(seen.join().unwrap().is_empty());
    }
}
