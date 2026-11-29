//! EWS: SOAP requests on a kept connection, signed in with NTLM or Basic, and their answers.

use super::*;

impl Client {
    /// Connect and check the password (asks for the Inbox).
    pub fn connect(url: &str, user: &str, password: &str, email: &str) -> Result<Client> {
        Client::connect_as(url, user, password, email, None)
    }

    /// [`Client::connect`], naming itself `agent` to the server.
    pub fn connect_as(url: &str, user: &str, password: &str, email: &str, agent: Option<&str>) -> Result<Client> {
        let c = Client::new(url, user, password, email)?.with_agent(agent);
        c.call("<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape><m:FolderIds><t:DistinguishedFolderId Id=\"inbox\"/></m:FolderIds></m:GetFolder>")?;
        Ok(c)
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
        for attempt in 0..4 {
            let scheme = *self.scheme.borrow();
            let was_signed_in = *self.signed_in.borrow();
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
                        let challenge = unb64(token).ok_or_else(|| NetError::Protocol("bad NTLM challenge".into()))?;
                        // The channel the challenge came on, which the answer goes on too.
                        let binding = self.channel_binding()?.map(|b| crate::stream::binding::ntlm_hash(&b));
                        let answer = crate::ntlm::answer(&challenge, &self.user, &self.password, binding.as_ref())?;
                        let resp = self.send_on_conn(&base.clone().header("Authorization", &format!("{name} {}", base64::encode(&answer))))?;
                        if resp.status != 401 {
                            *self.signed_in.borrow_mut() = true;
                        }
                        resp
                    }
                }
                Scheme::Ntlm(_) | Scheme::Kerberos | Scheme::Unknown => self.send_on_conn(&base)?,
            };
            if resp.status != 401 {
                return Ok(resp);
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
            if scheme == next && was_signed_in && attempt < 3 {
                *self.signed_in.borrow_mut() = false;
                continue;
            }
            if scheme == next || attempt >= 3 {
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
