//! The address a browser sign-in ended on, pasted back by the user when its redirect isn't a
//! listener on this computer (OAuth 2.0, RFC 6749 §4.1.2): its code, or why it was refused.

/// The most of a pasted address read.
const PASTED_MAX: usize = 16 * 1024;
/// The most of a provider's reason for a refusal kept.
const REASON_MAX: usize = 400;

/// What a pasted sign-in address says.
#[derive(Clone, PartialEq, Eq)]
pub enum SignInAddress {
    /// Signed in: the code to trade for tokens, and the `state` the sign-in was asked with.
    Code { code: String, state: String },
    /// Refused or cancelled: the provider's `error` and its `error_description`, and the
    /// `state` it came back with (empty when there's none).
    Refused { error: String, description: String, state: String },
}

impl std::fmt::Debug for SignInAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SignInAddress::Code { .. } => f.write_str("Code(<redacted>)"),
            SignInAddress::Refused { error, description, .. } => write!(f, "Refused({error:?}, {description:?})"),
        }
    }
}

/// Read a pasted address (`https://…?code=…&state=…`, or `?error=…&error_description=…`):
/// its query, else its fragment. `Err` says what's wrong with it, in words for the user.
pub fn sign_in_address(pasted: &str) -> Result<SignInAddress, String> {
    let pasted = pasted.trim();
    if pasted.is_empty() {
        return Err("paste the address the browser shows after you sign in".into());
    }
    if pasted.len() > PASTED_MAX {
        return Err("that is too long to be the address the sign-in ended on".into());
    }
    let (before, fragment) = pasted.split_once('#').unwrap_or((pasted, ""));
    let query = before.split_once('?').map_or("", |(_, q)| q);
    let from =
        |part: &str| -> Vec<(String, String)> { part.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect() };
    let (q, f) = (from(query), from(fragment));
    let get = |k: &str| q.iter().chain(&f).find(|(n, v)| n == k && !v.is_empty()).map(|(_, v)| v.clone());
    if let Some(error) = get("error") {
        let description = get("error_description").unwrap_or_default();
        let state = get("state").unwrap_or_default();
        return Ok(SignInAddress::Refused { error: clean(&error), description: clean(&description), state });
    }
    match (get("code"), get("state")) {
        (Some(code), Some(state)) => Ok(SignInAddress::Code { code, state }),
        (Some(_), None) => Err("the address has a sign-in code but no state: copy the whole address".into()),
        _ => Err("the address has no sign-in code: copy the whole address the browser shows after you sign in".into()),
    }
}

/// A query value: `+` is a space (HTML forms' encoding), then `%XX` undone.
fn decode(s: &str) -> String {
    crate::mailto::percent_decode(&s.replace('+', " "))
}

/// A provider's text, shown to the user: one line, without control characters, cut short.
fn clean(s: &str) -> String {
    let one_line: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut out = one_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.len() > REASON_MAX {
        let cut = (0..=REASON_MAX).rev().find(|i| out.is_char_boundary(*i)).unwrap_or(0);
        out.truncate(cut);
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(code: &str, state: &str) -> Result<SignInAddress, String> {
        Ok(SignInAddress::Code { code: code.into(), state: state.into() })
    }

    #[test]
    fn a_code_and_its_state() {
        let a = "https://login.example/common/oauth2/nativeclient?code=0.AXo%2Bb-c_d&state=s1&session_state=x";
        assert_eq!(sign_in_address(a), code("0.AXo+b-c_d", "s1"));
        // Pasted with spaces or a line break around it, or the parameters in the fragment.
        assert_eq!(sign_in_address(&format!("  {a}\r\n")), code("0.AXo+b-c_d", "s1"));
        assert_eq!(sign_in_address("https://app.example/done#state=s2&code=c2"), code("c2", "s2"));
        // The query wins over a fragment, which isn't sent to a server but may be pasted along.
        assert_eq!(sign_in_address("https://app.example/?code=c&state=s#code=other"), code("c", "s"));
    }

    #[test]
    fn a_refusal_and_its_reason() {
        let a = "https://login.example/nativeclient?error=access_denied&error_description=AADSTS65004%3a+User+declined+%0d%0aconsent.&state=s";
        assert_eq!(
            sign_in_address(a),
            Ok(SignInAddress::Refused {
                error: "access_denied".into(),
                description: "AADSTS65004: User declined consent.".into(),
                state: "s".into()
            })
        );
        let long = format!("https://x.example/?error=e&error_description={}", "%C3%A9".repeat(1000));
        let Ok(SignInAddress::Refused { description, .. }) = sign_in_address(&long) else { panic!("{long}") };
        assert!(description.len() <= REASON_MAX + '…'.len_utf8() && description.ends_with('…'), "{description}");
    }

    #[test]
    fn junk_is_refused_without_a_panic() {
        for junk in [
            "",
            "   ",
            "hello",
            "https://login.example/nativeclient",
            "https://login.example/nativeclient?",
            "?&&==&",
            "?code=&state=",
            "?state=s",
            "%",
            "#",
            "?code=c",
            "é?ü=%ff%fe&code",
        ] {
            assert!(sign_in_address(junk).is_err(), "{junk:?}");
        }
        assert!(sign_in_address(&format!("?code=c&state=s{}", "a".repeat(PASTED_MAX))).is_err());
        // Bad escapes are kept as they are, and bad UTF-8 is replaced: still a code.
        assert_eq!(sign_in_address("?code=%zz%ff&state=%"), code("%zz\u{fffd}", "%"));
    }

    #[test]
    fn the_code_never_shows_in_a_log() {
        let a = sign_in_address("?code=secret-code&state=s");
        assert!(!format!("{a:?}").contains("secret-code"));
    }
}
