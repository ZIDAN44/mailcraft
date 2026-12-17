//! EWS: SOAP requests on a kept connection, signed in with NTLM, Kerberos, Basic or an OAuth
//! token, and their answers.

use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use super::*;

impl Client {
    /// Connect and check the password (asks for the Inbox).
    pub fn connect(url: &str, user: &str, password: &str, email: &str) -> Result<Client> {
        Client::connect_as(url, user, password, email, None)
    }

    /// [`Client::connect`], naming itself `agent` to the server.
    pub fn connect_as(url: &str, user: &str, password: &str, email: &str, agent: Option<&str>) -> Result<Client> {
        Client::new(url, user, password, email)?.with_agent(agent).checked()
    }

    /// Connect with an OAuth access token (Exchange Online), and check it (asks for the Inbox).
    pub fn connect_with_token(url: &str, token: &str, email: &str, agent: Option<&str>) -> Result<Client> {
        Client::new(url, email, "", email)?.with_agent(agent).with_token(token).checked()
    }

    fn checked(self) -> Result<Client> {
        self.call_one("<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape><m:FolderIds><t:DistinguishedFolderId Id=\"inbox\"/></m:FolderIds></m:GetFolder>")?;
        Ok(self)
    }

    pub(super) fn send_on_conn(&self, req: &Request) -> Result<Response> {
        self.open_conn()?;
        let mut slot = self.conn.borrow_mut();
        let Some(conn) = slot.as_mut() else { return Err(NetError::Closed("no connection".into())) };
        let r = conn.send(req);
        if r.is_err() {
            *slot = None;
        }
        r
    }

    /// The connection requests go on, opened when there's none or it can't take another.
    fn open_conn(&self) -> Result<()> {
        let mut slot = self.conn.borrow_mut();
        if slot.as_ref().is_none_or(|c| !c.usable()) {
            *slot = Some(Conn::open(&self.url)?);
            *self.signed_in.borrow_mut() = false;
        }
        Ok(())
    }

    /// The connection's TLS channel binding, for a sign-in on it (issue #249); opened first,
    /// as the sign-in's first message already carries it with Kerberos.
    fn channel_binding(&self) -> Result<Option<Vec<u8>>> {
        self.open_conn()?;
        Ok(self.conn.borrow().as_ref().and_then(Conn::channel_binding))
    }

    /// The `WWW-Authenticate` schemes of a 401.
    pub(super) fn offered(resp: &Response) -> Vec<String> {
        resp.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("WWW-Authenticate")).map(|(_, v)| v.trim().to_string()).collect()
    }

    /// Send a request signed in the way the server wants.
    pub(crate) fn post(&self, body: Vec<u8>) -> Result<Response> {
        self.post_with(body, &[])
    }

    /// [`Client::post`] with these headers besides.
    pub(super) fn post_with(&self, body: Vec<u8>, extra: &[(&str, String)]) -> Result<Response> {
        let mut base = Request::post(&self.url, "text/xml; charset=utf-8", body, MAX_ANSWER).header("Accept", "text/xml");
        for (name, value) in extra {
            base = base.header(name, value);
        }
        if let Some(agent) = &self.user_agent {
            base = base.header("User-Agent", agent);
        }
        if let Some(mailbox) = self.route.borrow().as_ref() {
            base = base.header("X-AnchorMailbox", mailbox).header("X-PublicFolderMailbox", mailbox);
        } else if let Some(mailbox) = self.anchor.borrow().as_ref() {
            base = base.header("X-AnchorMailbox", mailbox);
        }
        let gate = Gate::of(&self.url);
        let mut again = false;
        let mut splits = 0;
        for attempt in 0..4 + SPLIT_TRIES {
            // An NTLM answer refused by another of the server's machines than the one that gave
            // its challenge: what the proxy in front of them did, said so (issue #372).
            let mut split = None;
            // The tries a split sign-in took aren't counted against the other ways in, which
            // have the four rounds they had before: the ways from Kerberos to NTLM and back
            // don't count their tries, and a fifth round would send another NTLM answer.
            let tries = attempt.saturating_sub(splits);
            if tries >= 4 {
                break;
            }
            let scheme = *self.scheme.borrow();
            let was_signed_in = *self.signed_in.borrow();
            // A connection signs in with no other request to the server out or begun meanwhile,
            // from any connection of this program's ([`Gate`]).
            let signing_in = matches!(scheme, Scheme::Kerberos | Scheme::Ntlm(_)) && !was_signed_in;
            let (_signing, _out) = if signing_in { (Some(gate.sign_in()), None) } else { (None, Some(gate.request())) };
            let resp = match scheme {
                Scheme::Kerberos if !was_signed_in => match self.kerberos(&base) {
                    Ok(resp) => resp,
                    // No Kerberos server to be found (or none answering): NTLM inside Negotiate,
                    // as before, which a server that also takes NTLM accepts.
                    Err(NetError::No(m) | NetError::Closed(m)) => {
                        log::info!("Kerberos: {m}; trying NTLM in Negotiate");
                        *self.scheme.borrow_mut() = Scheme::Ntlm("Negotiate");
                        continue;
                    }
                    Err(e) => return Err(e),
                },
                Scheme::Bearer => self.send_on_conn(&base.clone().header("Authorization", &format!("Bearer {}", self.password)))?,
                Scheme::Basic => {
                    let token = base64::encode(format!("{}:{}", self.user, self.password).as_bytes());
                    self.send_on_conn(&base.clone().header("Authorization", &format!("Basic {token}")))?
                }
                Scheme::Ntlm(name) if !*self.signed_in.borrow() => {
                    let first =
                        self.send_on_conn(&base.clone().header("Authorization", &format!("{name} {}", base64::encode(&crate::ntlm::negotiate()))))?;
                    if first.status != 401 {
                        first
                    } else {
                        let offered = Client::offered(&first);
                        let token = offered.iter().find_map(|v| scheme_token(v, name).filter(|t| !t.is_empty()));
                        let Some(token) = token else {
                            // NTLM named but not done (a front that takes only Kerberos lists it
                            // anyway): Kerberos, when Negotiate is offered too.
                            if name == "NTLM" && offered.iter().any(|v| scheme_token(v, "Negotiate").is_some()) {
                                *self.scheme.borrow_mut() = Scheme::Kerberos;
                                continue;
                            }
                            return Err(NetError::Auth("the server didn't answer the sign-in".into()));
                        };
                        // The connection closed with the challenge (a proxy that closes them after
                        // so many requests): the answer on a new one was refused, and taken for a
                        // wrong password. The sign-in starts again there.
                        if tries < 3 && !self.conn.borrow().as_ref().is_some_and(Conn::usable) {
                            continue;
                        }
                        let challenge = unb64(token).ok_or_else(|| NetError::Protocol("bad NTLM challenge".into()))?;
                        // The channel the challenge came on, which the answer goes on too.
                        let binding = self.channel_binding()?.map(|b| crate::stream::binding::ntlm_hash(&b));
                        let answer = crate::ntlm::answer(&challenge, &self.user, &self.password, binding.as_ref())?;
                        let resp = self.send_on_conn(&base.clone().header("Authorization", &format!("{name} {}", base64::encode(&answer))))?;
                        if resp.status != 401 {
                            *self.signed_in.borrow_mut() = true;
                        } else {
                            let anchored = base.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("X-AnchorMailbox"));
                            log::warn!("{}", refusal_note(&first, &resp, anchored));
                            split = split_sign_in(&first, &resp);
                        }
                        resp
                    }
                }
                Scheme::Ntlm(_) | Scheme::Kerberos | Scheme::Unknown => self.send_on_conn(&base)?,
            };
            if signing_in && *self.signed_in.borrow() {
                gate.took(&self.user, &self.password);
            }
            if resp.status != 401 {
                return Ok(resp);
            }
            // A token refused is renewed by the account, never offered another way.
            if scheme == Scheme::Bearer {
                return Err(NetError::Auth("Exchange refused the sign-in token".into()));
            }
            // The proxy passed the answer to another machine than its challenge's, which can't
            // check it: not the password's fault, and asking for it again wouldn't help. Signed in
            // again on a new connection, which a proxy balancing each request may keep on one
            // machine this time; then said to be the proxy's doing, and left until the user asks
            // again (a refusal, not a connection lost: not tried again by itself). Twice at most:
            // a proxy sharing its connections to the server between its users may pass an answer
            // to a machine holding another challenge, where it counts against the password.
            if let Some(split) = split {
                if splits < SPLIT_TRIES {
                    splits += 1;
                    *self.conn.borrow_mut() = None;
                    *self.signed_in.borrow_mut() = false;
                    continue;
                }
                return Err(NetError::Split(split));
            }
            // Not signed in: learn how, once.
            let offered = Client::offered(&resp);
            let starts = |p: &str| offered.iter().any(|v| scheme_token(v, p).is_some());
            let next = if starts("NTLM") {
                Scheme::Ntlm("NTLM")
            } else if starts("Negotiate") {
                // Negotiate alone: Kerberos first (a server that takes only Kerberos refuses
                // NTLM in it), NTLM in it when there's no Kerberos server to ask.
                if matches!(scheme, Scheme::Ntlm("Negotiate")) { scheme } else { Scheme::Kerberos }
            } else if starts("Basic") {
                Scheme::Basic
            } else {
                return Err(NetError::Auth("the server offers no sign-in MailCraft knows".into()));
            };
            // A server that asks again on a connection already signed in (its sign-in held per
            // request, not per connection), or on the new connection opened in place of one
            // the server closed (NTLM signs in a connection, and this one never was): signed
            // in again, once. Taken for a refused password, that was asked for anew.
            if scheme == next && was_signed_in && tries < 3 {
                *self.signed_in.borrow_mut() = false;
                continue;
            }
            // A sign-in refused with the password the server took before, in this run: its
            // answer went down another of the server's connections than its challenge's (a proxy
            // that closed its connection to the server between them, or took it for another
            // program's request). Signed in again once, on a new connection; a password changed
            // on the server since is refused again, and said so.
            if signing_in && scheme == next && !again && tries < 3 && gate.took_before(&self.user, &self.password) {
                again = true;
                *self.conn.borrow_mut() = None;
                continue;
            }
            if scheme == next || tries >= 3 {
                return Err(NetError::Auth("the server refused the user name or password".into()));
            }
            *self.scheme.borrow_mut() = next;
            *self.signed_in.borrow_mut() = false;
        }
        Err(NetError::Auth("the server refused the user name or password".into()))
    }

    /// Run one operation; the answer's elements (a SOAP fault is an error). It goes to the
    /// account's own mailbox, or where [`Client::in_folder`] sends it.
    pub fn call(&self, body: &str) -> Result<El> {
        self.call_raw(envelope(body))
    }

    /// An operation of Exchange 2013 and later, in the user's own mailbox: the answer's elements.
    pub(crate) fn call_2013(&self, body: &str) -> Result<El> {
        self.call_raw(envelope_as("Exchange2013", body))
    }

    fn call_raw(&self, envelope: String) -> Result<El> {
        self.call_raw_with(envelope, &[]).map(|(doc, _)| doc)
    }

    /// [`Client::call_raw`] with these headers besides: the answer's elements, and its headers.
    pub(super) fn call_raw_with(&self, envelope: String, extra: &[(&str, String)]) -> Result<(El, Vec<(String, String)>)> {
        let resp = self.post_with(envelope.into_bytes(), extra)?;
        let text = String::from_utf8_lossy(&resp.body);
        let doc = parse(&text);
        if let Some(fault) = doc.find("Fault") {
            let why = fault.find("faultstring").map(|f| f.text.clone()).unwrap_or_else(|| "the server refused the request".into());
            return Err(NetError::Protocol(why));
        }
        if !resp.ok() {
            return Err(NetError::Protocol(format!("Exchange answered HTTP {}", resp.status)));
        }
        Ok((doc, resp.headers))
    }

    /// Run an operation on one thing: its single response message, checked.
    pub(crate) fn call_one(&self, body: &str) -> Result<El> {
        let m = into_messages(self.call(body)?).into_iter().next().ok_or_else(|| NetError::Protocol("an empty answer".into()))?;
        check_message(&m)?;
        Ok(m)
    }

    /// Run an operation on many things: every response message checked.
    pub(crate) fn call_all(&self, body: &str) -> Result<()> {
        let doc = self.call(body)?;
        for m in messages(&doc) {
            check_message(m)?;
        }
        Ok(())
    }
}

/// The gates of the servers EWS is reached at, by origin ([`Gate`]).
static GATES: Mutex<BTreeMap<String, Arc<Gate>>> = Mutex::new(BTreeMap::new());

/// Most sign-ins a [`Gate`] remembers the server took.
const TOOK_MAX: usize = 16;

/// What the requests to one server go through: one sign-in at a time, and no request begun
/// while one is under way. NTLM signs in a connection in two requests, the second on the
/// connection the first was answered on; a proxy that passes each request on over whichever of
/// its own connections to the server is free (Envoy, by default) sent one connection's answer
/// down another's when a request of the account's other connection came between them, and the
/// server refused it (issue #342): taken for a wrong password, the account was asked for it
/// again and again. With nothing begun between them, the proxy's connection freed last, the one
/// the challenge came on, takes the answer too.
///
/// A sign-in also waits for the requests already out to be answered (up to [`OUT_WAIT`]): one
/// begun before it and answered between its challenge and its answer freed its server connection
/// last, and the proxy handed the answer to that one (issue #372: a connection syncing while
/// another signed in, refused on every try).
#[derive(Default)]
struct Gate {
    state: Mutex<Traffic>,
    /// Told when a sign-in or a request ends.
    changed: Condvar,
    /// The sign-ins the server took in this run: a fingerprint of each user name and password
    /// (the password itself isn't kept here), the latest last.
    took: Mutex<Vec<u64>>,
}

/// What's going on at a [`Gate`].
#[derive(Default)]
struct Traffic {
    /// A connection of this program's is signing in to the server.
    signing_in: bool,
    /// Sign-ins waiting for their turn: no request begins meanwhile, so they get it.
    waiting: usize,
    /// Requests out, not answered yet.
    out: usize,
}

/// Longest a sign-in waits for the requests already out to be answered: one the server takes
/// long over doesn't hold it up for good.
const OUT_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// A sign-in under way at a [`Gate`]; it ends when dropped.
struct SigningIn<'a>(&'a Gate);

impl Drop for SigningIn<'_> {
    fn drop(&mut self) {
        self.0.traffic().signing_in = false;
        self.0.changed.notify_all();
    }
}

/// A request out at a [`Gate`]; answered when dropped.
struct Out<'a>(&'a Gate);

impl Drop for Out<'_> {
    fn drop(&mut self) {
        let mut t = self.0.traffic();
        t.out = t.out.saturating_sub(1);
        drop(t);
        self.0.changed.notify_all();
    }
}

impl Gate {
    /// The gate of the server at `url` (by its origin).
    fn of(url: &str) -> Arc<Gate> {
        let origin = http::Url::parse(url).map(|u| u.origin()).unwrap_or_else(|_| url.to_ascii_lowercase());
        GATES.lock().unwrap_or_else(PoisonError::into_inner).entry(origin).or_default().clone()
    }

    fn traffic(&self) -> MutexGuard<'_, Traffic> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A request begins, once no sign-in is under way or waiting; it's out until dropped.
    fn request(&self) -> Out<'_> {
        let mut t = self.traffic();
        while t.signing_in || t.waiting > 0 {
            t = self.changed.wait(t).unwrap_or_else(PoisonError::into_inner);
        }
        t.out = t.out.saturating_add(1);
        Out(self)
    }

    /// A sign-in begins, once no other is under way and the requests out are answered (or
    /// [`OUT_WAIT`] has gone by).
    fn sign_in(&self) -> SigningIn<'_> {
        let mut t = self.traffic();
        t.waiting = t.waiting.saturating_add(1);
        while t.signing_in {
            t = self.changed.wait(t).unwrap_or_else(PoisonError::into_inner);
        }
        // Its turn: no other sign-in begins now, nor any request.
        t.signing_in = true;
        let until = std::time::Instant::now().checked_add(OUT_WAIT);
        while t.out > 0 {
            let left = until.map_or(std::time::Duration::ZERO, |u| u.saturating_duration_since(std::time::Instant::now()));
            if left.is_zero() {
                break;
            }
            t = self.changed.wait_timeout(t, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        t.waiting = t.waiting.saturating_sub(1);
        SigningIn(self)
    }

    fn fingerprint(user: &str, password: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (user, password).hash(&mut h);
        h.finish()
    }

    /// The server took `user`'s sign-in with `password`.
    fn took(&self, user: &str, password: &str) {
        let f = Gate::fingerprint(user, password);
        let mut took = self.took.lock().unwrap_or_else(PoisonError::into_inner);
        took.retain(|t| *t != f);
        if took.len() >= TOOK_MAX {
            took.remove(0);
        }
        took.push(f);
    }

    /// Whether the server took `user`'s sign-in with `password` before, in this run.
    fn took_before(&self, user: &str, password: &str) -> bool {
        self.took.lock().unwrap_or_else(PoisonError::into_inner).contains(&Gate::fingerprint(user, password))
    }
}

/// How many times a sign-in the proxy split between two of the server's machines
/// ([`split_sign_in`]) is done again before it's said to be the proxy's doing.
const SPLIT_TRIES: usize = 2;

/// Whether an NTLM answer was refused by another of Exchange's machines than the one that gave
/// its challenge, as each names itself (`X-FEServer`): a proxy that passed the sign-in's two
/// halves to different machines, which no answer gets through (issue #372). What to say of it.
pub(super) fn split_sign_in(challenge: &Response, refusal: &Response) -> Option<String> {
    let named = |r: &Response| {
        let n = r.header("X-FEServer")?.trim();
        (!n.is_empty()).then(|| n.chars().filter(|c| !c.is_control()).take(64).collect::<String>())
    };
    let (from, to) = (named(challenge)?, named(refusal)?);
    (!from.eq_ignore_ascii_case(&to)).then(|| {
        format!(
            "the proxy in front of Exchange passed the sign-in's challenge from {from} and its answer to {to}, another server, which can't check it: the proxy must keep each connection's requests on one server"
        )
    })
}

/// What the log says of an NTLM answer refused after the server's challenge (issue #372): which
/// of the server's machines sent each, where it says (Exchange's `X-FEServer`, else `Server`), so
/// a proxy that passes a sign-in's two halves to different machines shows; and whether the request
/// named the mailbox (`X-AnchorMailbox`), which a proxy may route by.
pub(super) fn refusal_note(challenge: &Response, refusal: &Response, anchored: bool) -> String {
    let by = |r: &Response| {
        let named = r.header("X-FEServer").or_else(|| r.header("Server")).unwrap_or("").trim();
        let named: String = named.chars().filter(|c| !c.is_control()).take(64).collect();
        if named.is_empty() { "a server that doesn't say".to_string() } else { named }
    };
    let (from, to) = (by(challenge), by(refusal));
    let same = if from == to { "the same" } else { "another" };
    let anchored = if anchored { "named" } else { "not named" };
    format!("NTLM: the answer to the challenge from {from} was refused by {to} ({same}); the mailbox {anchored} for a proxy to route by")
}

/// What a `WWW-Authenticate` value gives for the sign-in scheme `scheme`: its token (`NTLM <token>`,
/// `""` when it names the scheme alone), the scheme's name taken in any case (RFC 9110 11.1) and
/// whole (`NTLMfoo` isn't NTLM); `None` for another scheme.
pub(super) fn scheme_token<'a>(value: &'a str, scheme: &str) -> Option<&'a str> {
    let v = value.trim();
    let end = v.find(|c: char| c.is_ascii_whitespace() || c == ',').unwrap_or(v.len());
    let (name, rest) = v.split_at(end);
    // A token goes up to the next challenge in the same value, if any.
    name.eq_ignore_ascii_case(scheme).then(|| rest.split(',').next().unwrap_or("").trim())
}

/// [`messages`], moved out of the answer rather than copied (a message's source can be most of
/// it).
pub(crate) fn into_messages(doc: El) -> Vec<El> {
    fn body(el: El) -> Option<El> {
        for k in el.kids {
            if k.name == "Body" {
                return Some(k);
            }
            if let Some(b) = body(k) {
                return Some(b);
            }
        }
        None
    }
    fn walk(el: El, out: &mut Vec<El>) {
        for k in el.kids {
            if k.name == "ResponseMessages" {
                out.extend(k.kids);
            } else {
                walk(k, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(b) = body(doc) {
        walk(b, &mut out);
    }
    out
}

/// How a refusal for something that isn't on the server begins (EWS's and Graph's).
pub(crate) const GONE: &str = "not on the server any more";

/// Whether a refusal says the thing isn't on the server any more ([`GONE`]): a delete or an
/// answer then has nothing left to do. Any other (access denied, the server busy) didn't happen.
pub(crate) fn gone(e: &NetError) -> bool {
    matches!(e, NetError::No(m) if m.starts_with(GONE))
}

/// The code of a refusal for want of rights, kept in what it says ([`check_message`]).
pub(crate) const DENIED: &str = "ErrorAccessDenied";

/// Whether a refusal was for want of rights ([`DENIED`]): a colleague's calendar shared for its
/// subject and place, not its items, is refused so (issue #140).
pub(crate) fn denied(e: &NetError) -> bool {
    matches!(e, NetError::No(m) if m.contains(DENIED))
}

/// How a refusal begins for an id the server can't read as one (EWS's and Graph's): malformed,
/// or the other transport's. It names nothing there, and never will.
pub(crate) const NO_SUCH_ID: &str = "not an id of this server's";
/// How both servers' codes for such an id begin (`ErrorInvalidIdMalformed`, `ErrorInvalidIdEmpty`
/// and the like).
pub(crate) const INVALID_ID: &str = "ErrorInvalidId";

/// Whether a refusal says the id can't be one of the server's ([`NO_SUCH_ID`]): asking again
/// would be refused the same, where any other refusal but [`gone`] (rights, the server busy)
/// may be taken later.
pub(crate) fn no_such_id(e: &NetError) -> bool {
    matches!(e, NetError::No(m) if m.starts_with(NO_SUCH_ID))
}

/// The code of a refusal to set a field on an item (one the server keeps for itself there, as a
/// changed occurrence's rule), kept in what it says with the field the server names
/// ([`check_message`]): sent again, it's refused again (issue #312).
pub(crate) const PROPERTY_REFUSED: &str = "ErrorInvalidPropertySet";

/// Whether a refusal was of a field that can't be set on that item ([`PROPERTY_REFUSED`]).
pub(crate) fn property_refused(e: &NetError) -> bool {
    matches!(e, NetError::No(m) if m.contains(PROPERTY_REFUSED))
}

/// What a `…ResponseMessage` said.
pub(crate) fn check_message(m: &El) -> Result<()> {
    match m.attr("ResponseClass") {
        Some("Error") => {
            let code = m.text_of("ResponseCode").unwrap_or("");
            let text = m.text_of("MessageText").unwrap_or(code);
            Err(match code {
                "ErrorItemNotFound" | "ErrorFolderNotFound" => NetError::No(format!("{GONE} ({text})")),
                _ if code.starts_with(INVALID_ID) => NetError::No(format!("{NO_SUCH_ID} ({text})")),
                // Refused for want of rights: said as the server says it, its code kept ([`denied`]).
                DENIED if !text.contains(DENIED) => NetError::No(format!("{text} ({DENIED})")),
                // A field that can't be set: which one, as the server names it (its answer's
                // `MessageXml`), and the code ([`property_refused`]). "Set action is invalid for
                // property." alone said nothing of which (issue #312).
                PROPERTY_REFUSED => {
                    let field = m.find("MessageXml").and_then(|x| x.find("FieldURI")).and_then(|f| f.attr("FieldURI"));
                    let field: String = field.unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || *c == ':').take(80).collect();
                    let text = text.trim();
                    NetError::No(if field.is_empty() { format!("{text} ({code})") } else { format!("{text} ({field}, {code})") })
                }
                // Any other (the server busy) is refused as it says.
                _ => NetError::No(text.to_string()),
            })
        }
        _ => Ok(()),
    }
}

/// The `…ResponseMessage` elements of an answer.
pub(crate) fn messages(doc: &El) -> Vec<&El> {
    let mut out = Vec::new();
    if let Some(body) = doc.find("Body") {
        let mut all = Vec::new();
        body.all("ResponseMessages", &mut all);
        for rm in all {
            out.extend(rm.kids.iter());
        }
    }
    out
}

impl Client {
    /// Sign the connection in with Kerberos (Negotiate) and send `base` on it: the server's
    /// answer to the signed request. A token the server sends back (mutual authentication, or a
    /// step more) is taken; one it can't use doesn't undo the sign-in it accepted.
    fn kerberos(&self, base: &Request) -> Result<Response> {
        let host = http::Url::parse(&self.url)?.host;
        let binding = self.channel_binding()?;
        let (mut n, token) = crate::kerberos::Negotiation::start(&self.user, &self.email, &self.password, &host, binding.as_deref())?;
        let mut token = token;
        for _ in 0..3 {
            let resp = self.send_on_conn(&base.clone().header("Authorization", &format!("Negotiate {}", base64::encode(&token))))?;
            let back = Client::offered(&resp).iter().find_map(|v| scheme_token(v, "Negotiate").filter(|t| !t.is_empty())).and_then(unb64);
            if resp.status != 401 {
                if let Some(b) = back
                    && let Err(e) = n.step(&b)
                {
                    log::info!("Kerberos: the server's last token: {e}");
                }
                *self.signed_in.borrow_mut() = true;
                return Ok(resp);
            }
            // Another step, or refused (a 401 with nothing to go on).
            let Some(b) = back else { return Ok(resp) };
            let (next, done) = n.step(&b)?;
            if done && next.is_empty() {
                return Ok(resp);
            }
            token = next;
        }
        Err(NetError::Auth("Kerberos: the server didn't finish signing in".into()))
    }
}
