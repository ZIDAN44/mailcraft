//! A read from an address the user gave whose answers are someone else's (a news feed, and the
//! files its items come with): where it may lead, how long it may take, and the sign-in it takes
//! there, which goes nowhere else.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::digest;
use super::*;

/// Where an errand may go, and until when.
pub struct Errand<'a> {
    /// The address the user gave. Its server may be on their own network, for that's theirs to
    /// give; any other, a redirect's too, is reached on the internet alone ([`send_public`]).
    pub given: &'a str,
    /// Over by then, the handshake included, however slowly the server sends.
    pub end: Instant,
    /// Given up once it's set, whatever the server is doing.
    pub stop: Option<Arc<AtomicBool>>,
    /// The sign-in the server at an address asks for.
    pub sign_in: SignIn<'a>,
}

/// A user name and password for the server at `at`: that one alone, by its scheme, name and
/// port; or by its name once it moves from plain HTTP to HTTPS.
pub struct SignIn<'a> {
    pub at: &'a str,
    pub given: Option<(&'a str, &'a str)>,
}

/// What a server said of signing in, when it refused for that (HTTP 401).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Refused {
    #[default]
    No,
    /// It wants a user name and password, and none was given.
    Wanted,
    /// It didn't take those given.
    Wrong,
    /// It wants something else.
    Other,
    /// It isn't the server they're for: a redirect led to another.
    Elsewhere,
}

/// The connection an errand's request is sent on.
pub enum Line {
    Plain(stream::Until<TcpStream>),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, stream::Until<TcpStream>>>),
}

impl Read for Line {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Line::Plain(s) => s.read(buf),
            Line::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Line {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Line::Plain(s) => s.write(buf),
            Line::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Line::Plain(s) => s.flush(),
            Line::Tls(s) => s.flush(),
        }
    }
}

impl SignIn<'_> {
    /// Whether it's for `url`'s server.
    fn is_for(&self, url: &Url) -> bool {
        Url::parse(self.at).is_ok_and(|at| {
            let same = (at.https, at.port) == (url.https, url.port);
            let secured = (at.https, at.port, url.https, url.port) == (false, 80, true, 443);
            at.host == url.host && (same || secured)
        })
    }

    /// The `Authorization` that answers what `resp` asks for, or why there's none. The password
    /// itself (Basic) goes only where the server takes no hash of it (Digest).
    fn answer(&self, resp: &Response, req: &Request, url: &Url) -> std::result::Result<String, Refused> {
        if !self.is_for(url) {
            return Err(Refused::Elsewhere);
        }
        let digest = digest::challenge(&resp.headers);
        let mut asked =
            resp.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("WWW-Authenticate")).flat_map(|(_, v)| digest::challenges(v)).peekable();
        // A server that doesn't say how takes the usual way.
        let basic = asked.peek().is_none() || asked.any(|(scheme, _)| scheme == "basic");
        if digest.is_none() && !basic {
            return Err(Refused::Other);
        }
        let (user, password) = self.given.ok_or(Refused::Wanted)?;
        Ok(match digest {
            Some(mut c) => c.authorization(user, password, &req.method, &url.path),
            None => format!("Basic {}", mailcraft_model::base64::encode(format!("{user}:{password}").as_bytes())),
        })
    }
}

impl Errand<'_> {
    /// `req` sent by `once`, on to where redirects lead. With the answer, the address it came
    /// from in the end, and what was said of signing in.
    pub fn run(&self, req: &Request, mut once: impl FnMut(&mut Line, &Request, &Url) -> Result<Response>) -> Result<(Response, String, Refused)> {
        let given = Url::parse(self.given)?.host;
        let connect = |url: &Url| -> Result<Line> {
            let sock = stream::Until { s: tcp_to(url, url.host != given)?, end: self.end, stop: self.stop.clone() };
            Ok(if url.https { Line::Tls(Box::new(stream::tls_until(sock, &url.host)?)) } else { Line::Plain(sock) })
        };
        let (mut from, mut refused) = (String::new(), Refused::No);
        let resp = follow(req, |req, url| {
            from = format!("{}{}", url.origin(), url.path);
            refused = Refused::No;
            let resp = once(&mut connect(url)?, req, url)?;
            if resp.status != 401 {
                return Ok(resp);
            }
            match self.sign_in.answer(&resp, req, url) {
                Err(why) => {
                    refused = why;
                    Ok(resp)
                }
                Ok(signed) => {
                    let resp = once(&mut connect(url)?, &req.clone().header("Authorization", &signed), url)?;
                    if resp.status == 401 {
                        refused = Refused::Wrong;
                    }
                    Ok(resp)
                }
            }
        })?;
        Ok((resp, from, refused))
    }

    /// [`Self::run`], the whole answer read.
    pub fn send(&self, req: &Request) -> Result<(Response, String, Refused)> {
        self.run(req, exchange)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_is_for_one_server() {
        let is_for = |at: &str, url: &str| SignIn { at, given: None }.is_for(&Url::parse(url).unwrap());
        for (at, url, yes) in [
            ("https://a.example/feed", "https://a.example/other", true),
            ("https://a.example/feed", "https://A.example:443/", true),
            ("http://a.example/feed", "https://a.example/feed", true),
            ("http://a.example:8080/feed", "https://a.example/feed", false),
            ("http://a.example/feed", "https://a.example:8443/feed", false),
            ("https://a.example/feed", "http://a.example/feed", false),
            ("https://a.example/feed", "https://a.example:8443/feed", false),
            ("https://a.example/feed", "https://cdn.a.example/feed", false),
            ("https://a.example/feed", "https://b.example/feed", false),
            ("nothing", "https://a.example/feed", false),
        ] {
            assert_eq!(is_for(at, url), yes, "{url} for {at}");
        }
    }

    #[test]
    fn a_password_is_hashed_where_the_server_takes_that() {
        let url = Url::parse("https://a.example/feed?x=1").unwrap();
        let req = Request::get("https://a.example/feed?x=1", 1);
        let asks =
            |h: &[&str]| Response { status: 401, headers: h.iter().map(|h| ("WWW-Authenticate".to_string(), h.to_string())).collect(), body: vec![] };
        let given = SignIn { at: "https://a.example/", given: Some(("me", "pw")) };
        let said = |h: &[&str]| given.answer(&asks(h), &req, &url);
        assert_eq!(said(&["Basic realm=\"x\""]).as_deref(), Ok("Basic bWU6cHc="));
        assert_eq!(said(&[]).as_deref(), Ok("Basic bWU6cHc="));
        let digest = said(&["Basic realm=\"x\"", "Digest realm=\"x\", nonce=\"n\", qop=\"auth\""]).unwrap();
        assert!(digest.starts_with("Digest username=\"me\"") && digest.contains("uri=\"/feed?x=1\"") && !digest.contains("bWU6cHc="), "{digest}");
        assert_eq!(said(&["Bearer"]), Err(Refused::Other));
        let none = SignIn { at: "https://a.example/", given: None };
        assert_eq!(none.answer(&asks(&["Basic"]), &req, &url), Err(Refused::Wanted));
        assert_eq!(none.answer(&asks(&["Bearer"]), &req, &url), Err(Refused::Other), "nothing to ask the user for");
    }
}
