//! A signed-in JMAP session: the session fetched and checked, the batches of method calls
//! sent to it, and the calls MailCraft makes (mailboxes, messages, sending, the account's
//! identities, quota and automatic replies).

use super::*;

/// A signed-in JMAP session.
pub struct Client<H> {
    pub(super) http: H,
    /// The `Authorization` header's value; empty, none is sent ([`Client::connect_as`]).
    pub(super) auth: String,
    /// Who the session says is signed in (its `username`; empty when it doesn't say).
    pub(super) username: String,
    pub(super) api: String,
    pub(super) download: String,
    pub(super) upload: String,
    /// The push template (RFC 8620 §7.3), when the server offers one.
    pub(super) events: Option<String>,
    pub(super) account: String,
    pub(super) submission: bool,
    pub(super) quota: bool,
    pub(super) vacation: bool,
    pub(super) max_get: usize,
    max_set: usize,
}

fn str_at<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v.get(key).and_then(Value::as_str).ok_or_else(|| Error::Protocol(format!("the JMAP session has no `{key}`")))
}

fn json_body(resp: &Response) -> Result<Value> {
    serde_json::from_slice(&resp.body).map_err(|e| Error::Protocol(format!("JMAP: {e}")))
}

/// Turn an HTTP failure into the error the caller knows how to handle.
fn check(resp: &Response) -> Result<()> {
    match resp.status {
        200..=299 => Ok(()),
        401 | 403 => Err(Error::Auth("the server refused the user name or password".into())),
        // Busy or down: reconnect with back-off.
        429 | 500..=599 => Err(Error::Closed(format!("HTTP {}", resp.status))),
        s => {
            // RFC 7807 problem details, when there are any.
            let detail = serde_json::from_slice::<Value>(&resp.body)
                .ok()
                .and_then(|v| v.get("detail").or_else(|| v.get("type")).and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default();
            Err(Error::Bad(format!("HTTP {s} {detail}").trim().to_string()))
        }
    }
}

/// `{accountId}`-style template variables (RFC 6570 level 1), percent-encoded.
pub(super) fn expand(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), &pct(v));
    }
    out
}

impl<H: Http> Client<H> {
    /// Fetch the session and check it offers mail. `bearer` signs in with an OAuth access token.
    pub async fn connect(http: H, url: &str, user: &str, secret: &str, bearer: bool) -> Result<Client<H>> {
        let auth = if bearer {
            format!("Bearer {secret}")
        } else {
            format!("Basic {}", mailcraft_model::base64::encode(format!("{user}:{secret}").as_bytes()))
        };
        Self::connect_as(http, url, auth).await
    }

    /// [`Client::connect`] with the `Authorization` header's value `auth`: empty, none is sent,
    /// the HTTP client carrying the sign-in instead (the browser's cookies for a site that signs
    /// people in itself, issue #457).
    pub async fn connect_as(http: H, url: &str, auth: String) -> Result<Client<H>> {
        let session = session_url(url);
        let resp = http.send(Request::get(&session, 1 << 20).authorized(&auth).header("Accept", "application/json")).await?;
        check(&resp)?;
        let v = json_body(&resp)?;
        let caps = v.get("capabilities").cloned().unwrap_or(Value::Null);
        if caps.get(MAIL).is_none() {
            return Err(Error::Protocol("this JMAP server doesn't offer mail".into()));
        }
        let account = v
            .get("primaryAccounts")
            .and_then(|p| p.get(MAIL))
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Protocol("no mail account in the JMAP session".into()))?;
        let base = Url::parse(&session)?;
        let resolve = |key: &str| -> Result<String> {
            let u = base.join(str_at(&v, key)?)?;
            // Never from HTTPS down to plain HTTP (the password goes with every request).
            if base.https && !u.https {
                return Err(Error::Tls(format!("the JMAP {key} isn't https")));
            }
            Ok(u.full())
        };
        let limit = |key, cap| {
            caps.get(CORE).and_then(|c| c.get(key)).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).unwrap_or(500).clamp(1, cap)
        };
        // The sign-in goes with every request to these: only to the site of the address the
        // session was asked at, whatever the session names.
        let bound = |key: &str, url: String| -> Result<String> {
            let host = Url::parse(&url)?.host;
            if auth.is_empty() || bound_to(&base.host, &host, key == "downloadUrl") {
                return Ok(url);
            }
            Err(Error::Protocol(format!("the JMAP server names {host} for its {key}, another site's: MailCraft won't send the password there")))
        };
        let events = v.get("eventSourceUrl").and_then(Value::as_str).and_then(|t| template_url(&base, t).ok());
        Ok(Client {
            api: bound("apiUrl", resolve("apiUrl")?)?,
            // Templates keep their braces: resolve only the part before them.
            download: bound("downloadUrl", template_url(&base, str_at(&v, "downloadUrl")?)?)?,
            upload: bound("uploadUrl", template_url(&base, str_at(&v, "uploadUrl")?)?)?,
            // Push is worth no password: on another site, changes are asked for instead.
            events: events.and_then(|e| bound("eventSourceUrl", e).ok()),
            account: account.to_string(),
            submission: caps.get(SUBMISSION).is_some(),
            quota: caps.get(QUOTA).is_some(),
            vacation: caps.get(VACATION).is_some(),
            max_get: limit("maxObjectsInGet", 1000),
            max_set: limit("maxObjectsInSet", 500),
            username: v.get("username").and_then(Value::as_str).map(|u| u.chars().take(320).collect()).unwrap_or_default(),
            auth,
            http,
        })
    }

    /// The `Authorization` header value every request carries (empty: none).
    pub fn authorization(&self) -> &str {
        &self.auth
    }

    /// Who the session says is signed in (empty when it doesn't say).
    pub fn username(&self) -> &str {
        &self.username
    }

    /// The HTTP client the session's requests go through.
    pub fn http(&self) -> &H {
        &self.http
    }

    /// Carry a new OAuth access token from now on (the old one ran out).
    pub fn set_bearer(&mut self, token: &str) {
        self.auth = format!("Bearer {token}");
    }

    /// The push address (RFC 8620 §7.3) for every type of change, when the server pushes.
    pub fn events_url(&self) -> Option<String> {
        self.events.as_ref().map(|t| expand(t, &[("types", "*"), ("closeafter", "no"), ("ping", "30")]))
    }

    /// Run a batch of method calls; the results in order. A method error fails the batch.
    async fn call(&self, using: &[&str], calls: Vec<(&str, Value)>) -> Result<Vec<Value>> {
        let method_calls: Vec<Value> = calls.iter().enumerate().map(|(i, (name, args))| json!([name, args, format!("c{i}")])).collect();
        let body = json!({ "using": using, "methodCalls": method_calls });
        let bytes = serde_json::to_vec(&body).map_err(|e| Error::Protocol(e.to_string()))?;
        let resp = self
            .http
            .send(Request::post(&self.api, "application/json", bytes, MAX_JSON).authorized(&self.auth).header("Accept", "application/json"))
            .await?;
        check(&resp)?;
        let v = json_body(&resp)?;
        let responses = v.get("methodResponses").and_then(Value::as_array).ok_or_else(|| Error::Protocol("JMAP: no methodResponses".into()))?;
        let mut out = Vec::with_capacity(calls.len());
        for i in 0..calls.len() {
            let id = format!("c{i}");
            let r = responses
                .iter()
                .filter_map(Value::as_array)
                .find(|r| r.get(2).and_then(Value::as_str) == Some(id.as_str()))
                .ok_or_else(|| Error::Protocol(format!("JMAP: no answer to {}", calls.get(i).map_or("", |c| c.0))))?;
            let name = r.first().and_then(Value::as_str).unwrap_or_default();
            let args = r.get(1).cloned().unwrap_or(Value::Null);
            if name == "error" {
                let kind = args.get("type").and_then(Value::as_str).unwrap_or("error");
                let desc = args.get("description").and_then(Value::as_str).unwrap_or_default();
                return Err(Error::No(format!("{kind} {desc}").trim().to_string()));
            }
            out.push(args);
        }
        Ok(out)
    }

    async fn mail(&self, calls: Vec<(&str, Value)>) -> Result<Vec<Value>> {
        self.call(&[CORE, MAIL], calls).await
    }

    /// Every mailbox: all at once, or a page of the server's `maxObjectsInGet` at a time where
    /// it refuses to give so many (Stalwart past 500 of them, #580: the account couldn't sync).
    pub async fn mailboxes(&self) -> Result<Vec<Mailbox>> {
        match self.mail(vec![("Mailbox/get", json!({"accountId": self.account, "ids": null}))]).await {
            Err(Error::No(why)) if why.starts_with("requestTooLarge") => self.mailboxes_paged().await,
            r => Ok(list(r?.first(), "list").iter().filter_map(Mailbox::from_json).collect()),
        }
    }

    /// Every mailbox, a page at a time. One made or deleted in between moves the others along:
    /// each is taken once, and the pages are read again when they changed.
    async fn mailboxes_paged(&self) -> Result<Vec<Mailbox>> {
        const MOST: usize = 100_000;
        const TRIES: usize = 3;
        for tried in 1..=TRIES {
            let (mut found, mut have, mut seen) = (Vec::new(), HashSet::new(), 0usize);
            let (mut first, mut moved) = (None, false);
            while seen < MOST {
                let r = self
                    .mail(vec![
                        ("Mailbox/query", json!({"accountId": self.account, "position": seen, "limit": self.max_get, "calculateTotal": true})),
                        ("Mailbox/get", json!({"accountId": self.account, "#ids": {"resultOf": "c0", "name": "Mailbox/query", "path": "/ids"}})),
                    ])
                    .await?;
                let given = list(r.first(), "ids").len();
                let total = r.first().and_then(|q| q.get("total")).and_then(Value::as_u64);
                // Their number may stay as it was, one deleted and one made: the state doesn't.
                let state = r.first().and_then(|q| q.get("queryState")).and_then(Value::as_str).map(str::to_string);
                let now = (total, state);
                moved |= *first.get_or_insert_with(|| now.clone()) != now;
                let had = have.len();
                found.extend(list(r.get(1), "list").iter().filter_map(Mailbox::from_json).filter(|m| have.insert(m.id.clone())));
                seen += given;
                // (Nothing new: the end, or a server that gives its first page for each.)
                if have.len() == had || total.is_some_and(|t| u64::try_from(seen).unwrap_or(u64::MAX) >= t) {
                    break;
                }
            }
            // Short of what the server counts, a folder missing would be taken for deleted.
            let short = first.and_then(|(total, _)| total).is_some_and(|t| u64::try_from(have.len()).unwrap_or(u64::MAX) < t);
            if !moved && !short {
                return Ok(found);
            }
            log::debug!("the mailboxes changed while they were listed ({tried} of {TRIES})");
        }
        Err(Error::Protocol("the mailboxes kept changing while they were listed".into()))
    }

    /// The newest `limit` ids in a mailbox with their keywords, and its (total, unread) counts.
    /// A page of the server's `maxObjectsInGet` at a time (by position): asked at once, a folder
    /// kept no more than that however many it was to keep.
    pub(super) async fn newest(&self, mailbox: &str, limit: usize) -> Result<(Vec<(String, Flags)>, Option<(u32, u32)>)> {
        let limit = limit.clamp(1, 100_000);
        let (mut ids, mut counts, mut seen, mut total) = (Vec::new(), None, 0usize, None);
        for page in 0..1000 {
            if seen >= limit {
                break;
            }
            let want = (limit - seen).min(self.max_get);
            let mut calls = vec![
                (
                    "Email/query",
                    json!({"accountId": self.account, "filter": {"inMailbox": mailbox}, "sort": [{"property": "receivedAt", "isAscending": false}],
                           "position": seen, "limit": want, "calculateTotal": page == 0}),
                ),
                (
                    "Email/get",
                    json!({"accountId": self.account, "#ids": {"resultOf": "c0", "name": "Email/query", "path": "/ids"}, "properties": ["id", "keywords"]}),
                ),
            ];
            if page == 0 {
                calls.push(("Mailbox/get", json!({"accountId": self.account, "ids": [mailbox], "properties": ["totalEmails", "unreadEmails"]})));
            }
            let r = self.mail(calls).await?;
            let order: Vec<&str> = list(r.first(), "ids").iter().filter_map(Value::as_str).collect();
            let got: HashMap<&str, Flags> =
                list(r.get(1), "list").iter().filter_map(|e| Some((e.get("id")?.as_str()?, keywords(e.get("keywords"))))).collect();
            ids.extend(order.iter().filter_map(|id| got.get(id).map(|f| (id.to_string(), f.clone()))));
            if page == 0 {
                counts = list(r.get(2), "list").first().map(|m| (count(m, "totalEmails"), count(m, "unreadEmails")));
                total = r.first().and_then(|q| q.get("total")).and_then(Value::as_u64).and_then(|t| usize::try_from(t).ok());
            }
            seen += order.len();
            // The end: nothing more, all there is, or (with no total) a short page.
            if order.is_empty() || total.map_or(order.len() < want, |t| seen >= t) {
                break;
            }
        }
        Ok((ids, counts))
    }

    /// How many messages to ask for in one `Email/get`.
    fn get_chunk(&self) -> usize {
        self.max_get.clamp(1, GET_CHUNK)
    }

    /// Headers and details of messages, for the list.
    pub(super) async fn headers(&self, ids: &[String]) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        for chunk in ids.chunks(self.get_chunk()) {
            let r = self
                .mail(vec![(
                    "Email/get",
                    json!({"accountId": self.account, "ids": chunk, "properties": ["id", "keywords", "size", "receivedAt", "preview", "hasAttachment", "headers"]}),
                )])
                .await?;
            out.extend(list(r.first(), "list").iter().cloned());
        }
        Ok(out)
    }

    /// The blob ids of messages' sources, a page of the server's `maxObjectsInGet` at a time (a
    /// thousand downloaded ahead at once were refused by a server taking fewer).
    pub(super) async fn blobs(&self, ids: &[String]) -> Result<HashMap<String, String>> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(self.get_chunk()) {
            let r = self.mail(vec![("Email/get", json!({"accountId": self.account, "ids": chunk, "properties": ["id", "blobId"]}))]).await?;
            out.extend(
                list(r.first(), "list").iter().filter_map(|e| Some((e.get("id")?.as_str()?.to_string(), e.get("blobId")?.as_str()?.to_string()))),
            );
        }
        Ok(out)
    }

    pub async fn download(&self, blob: &str) -> Result<Vec<u8>> {
        let url = expand(&self.download, &[("accountId", &self.account), ("blobId", blob), ("type", "message/rfc822"), ("name", "message.eml")]);
        let resp = self.http.send(Request::get(&url, MAX_BLOB).authorized(&self.auth)).await?;
        check(&resp)?;
        Ok(resp.body)
    }

    pub async fn upload(&self, raw: &[u8]) -> Result<String> {
        let url = expand(&self.upload, &[("accountId", &self.account)]);
        let resp = self.http.send(Request::post(&url, "message/rfc822", raw.to_vec(), 1 << 20).authorized(&self.auth)).await?;
        check(&resp)?;
        let v = json_body(&resp)?;
        Ok(str_at(&v, "blobId")?.to_string())
    }

    /// Add a message to a mailbox from its source.
    pub async fn import(&self, raw: &[u8], mailbox: &str, keywords: &[&str]) -> Result<String> {
        let blob = self.upload(raw).await?;
        let kw: Map<String, Value> = keywords.iter().map(|k| (k.to_string(), Value::Bool(true))).collect();
        let r = self
            .mail(vec![(
                "Email/import",
                json!({"accountId": self.account, "emails": {"m": {"blobId": blob, "mailboxIds": {mailbox: true}, "keywords": kw}}}),
            )])
            .await?;
        set_error(r.first(), "notCreated")?;
        r.first()
            .and_then(|v| v.get("created"))
            .and_then(|c| c.get("m"))
            .and_then(|m| m.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| Error::Protocol("JMAP: the import made no message".into()))
    }

    /// [`Client::import`] unless the mailbox has a message of this Message-ID (`most` of it, for a
    /// second message of one), also one that came
    /// there as this one was put: it's made only while nothing changed since the mailbox was
    /// asked (`ifInState`, RFC 8621 §4.8). What was made; `None` when there was one.
    pub(super) async fn import_once(
        &self,
        raw: &[u8],
        mailbox: &str,
        keywords: &[&str],
        (message_id, most): (&str, usize),
    ) -> Result<Option<crate::Made>> {
        let blob = self.upload(raw).await?;
        let kw: Map<String, Value> = keywords.iter().map(|k| (k.to_string(), Value::Bool(true))).collect();
        let filter = json!({"header": ["Message-ID", message_id]});
        let mut args = json!({"accountId": self.account, "emails": {"m": {"blobId": blob, "mailboxIds": {mailbox: true}, "keywords": kw}}});
        for tried in 0..IMPORT_TRIES {
            // What comes after this state is refused below.
            let (state, there) = self.newest_of(mailbox, message_id).await?;
            if there.len() >= most {
                return Ok(None);
            }
            // An older one, where the server can search for it: what it found is read, as it
            // finds the words anywhere in the field.
            let found = match self.search(mailbox, &filter, 16).await {
                Ok(found) => found,
                Err(Error::No(_) | Error::Bad(_)) => Vec::new(),
                Err(e) => return Err(e),
            };
            if !found.is_empty() {
                let got = self.mail(vec![("Email/get", json!({"accountId": self.account, "ids": found, "properties": ["id", "messageId"]}))]).await?;
                if list(got.first(), "list").iter().filter(|e| is_of(e, message_id)).count() >= most {
                    return Ok(None);
                }
            }
            // Mail that never stops coming: put at last whatever came meanwhile.
            if let Some(state) = state.filter(|_| tried + 1 < IMPORT_TRIES) {
                args["ifInState"] = state;
            } else if let Some(a) = args.as_object_mut() {
                a.remove("ifInState");
            }
            match self.mail(vec![("Email/import", args.clone())]).await {
                Err(Error::No(why)) if why.starts_with("stateMismatch") => {}
                Err(e) => return Err(e),
                Ok(r) => {
                    let first = r.first();
                    // A server that keeps one message of each in the whole account (§4.8) says
                    // which it has: that's a copy only in this mailbox. Elsewhere it's the
                    // message being copied, and a rule's move waits for a copy of it.
                    if let Some(has) = first.and_then(|v| v.pointer("/notCreated/m/existingId")).and_then(Value::as_str)
                        && self.emails(&[has.to_string()], &["id", "mailboxIds"]).await?.iter().any(|e| is_in(e, mailbox))
                    {
                        return Ok(None);
                    }
                    set_error(first, "notCreated")?;
                    let made = |k: &str| first.and_then(|v| v.pointer(&format!("/created/m/{k}"))).and_then(Value::as_str).map(str::to_string);
                    let id = made("id").ok_or_else(|| Error::Protocol("JMAP: the import made no message".into()))?;
                    // The one uploaded, where a blob is named by what's in it: another's may be the same.
                    let own = made("blobId").filter(|b| Some(b.as_str()) != args.pointer("/emails/m/blobId").and_then(Value::as_str));
                    return Ok(Some(crate::Made { id, blob: own.unwrap_or_default() }));
                }
            }
        }
        Err(Error::No("other mail kept coming as it was put".into()))
    }

    /// Stalwart takes two of the same moment in spite of the state: the later one, by its blob
    /// and id, is taken out by whoever made it (`made`), and only that one, in this mailbox alone.
    /// Its id may have changed since (Stalwart's, as the two are put in one conversation): its
    /// blob is its own there. Whether one is there then: two that order them differently (the
    /// other over IMAP) may each take its own out.
    pub(super) async fn keep_first(&self, mailbox: &str, message_id: &str, made: &crate::Made) -> Result<bool> {
        let (_, there) = self.newest_of(mailbox, message_id).await?;
        let text = |e: &Value, k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let mut found: Vec<(String, String)> = there.iter().map(|e| (text(e, "blobId"), text(e, "id"))).collect();
        found.sort();
        let by_blob = || {
            let mut its = found.iter().filter(|(blob, _)| !blob.is_empty() && *blob == made.blob);
            its.next().filter(|_| its.next().is_none())
        };
        let Some(mine) = found.iter().find(|(_, id)| *id == made.id).or_else(by_blob) else { return Ok(true) };
        let alone = |e: &Value| e.get("mailboxIds").and_then(Value::as_object).is_some_and(|m| m.len() == 1);
        if found.first() != Some(mine) && there.iter().any(|e| text(e, "id") == mine.1 && alone(e)) {
            // Refused, it's there still.
            let _ = self.destroy_email(mine.1.clone()).await;
            return Ok(self.newest_of(mailbox, message_id).await.is_ok_and(|(_, there)| !there.is_empty()));
        }
        Ok(true)
    }

    /// The state of the account's mail, and those of a mailbox's newest messages with this
    /// Message-ID. They're read themselves: Stalwart finds nothing by a Message-ID, and doesn't
    /// say so.
    async fn newest_of(&self, mailbox: &str, message_id: &str) -> Result<(Option<Value>, Vec<Value>)> {
        let read = self
            .mail(vec![
                ("Email/get", json!({"accountId": self.account, "ids": [], "properties": ["id"]})),
                (
                    "Email/query",
                    json!({"accountId": self.account, "filter": {"inMailbox": mailbox}, "sort": [{"property": "receivedAt", "isAscending": false}],
                           "limit": self.max_get.min(NEWEST_READ)}),
                ),
                (
                    "Email/get",
                    json!({"accountId": self.account, "#ids": {"resultOf": "c1", "name": "Email/query", "path": "/ids"}, "properties": ["id", "blobId", "messageId", "mailboxIds"]}),
                ),
            ])
            .await?;
        let state = read.first().and_then(|v| v.get("state")).cloned();
        Ok((state, list(read.get(2), "list").iter().filter(|e| is_of(e, message_id)).cloned().collect()))
    }

    /// Add a message from its source as another one is (issue #392): in its mailboxes, with its
    /// keywords and when it came (`receivedAt`, RFC 8621 §4.8). Its id; with a server that keeps
    /// one message of each (`alreadyExists`), the one it has.
    pub(super) async fn import_as(&self, raw: &[u8], like: &Value) -> Result<String> {
        let blob = self.upload(raw).await?;
        let mut email = Map::new();
        email.insert("blobId".into(), Value::String(blob));
        for k in ["mailboxIds", "keywords", "receivedAt"] {
            if let Some(v) = like.get(k).filter(|v| !v.is_null()) {
                email.insert(k.into(), v.clone());
            }
        }
        let r = self.mail(vec![("Email/import", json!({"accountId": self.account, "emails": {"m": email}}))]).await?;
        let first = r.first();
        if let Some(id) = first.and_then(|v| v.get("notCreated")).and_then(|n| n.get("m")).and_then(|e| e.get("existingId")).and_then(Value::as_str) {
            return Ok(id.to_string());
        }
        set_error(first, "notCreated")?;
        first
            .and_then(|v| v.get("created"))
            .and_then(|c| c.get("m"))
            .and_then(|m| m.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| Error::Protocol("JMAP: the import made no message".into()))
    }

    /// These messages' `properties` (`Email/get`); those the server hasn't left out.
    pub(super) async fn emails(&self, ids: &[String], properties: &[&str]) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        for chunk in ids.chunks(self.get_chunk()) {
            let r = self.mail(vec![("Email/get", json!({"accountId": self.account, "ids": chunk, "properties": properties}))]).await?;
            out.extend(list(r.first(), "list").iter().cloned());
        }
        Ok(out)
    }

    /// Patch messages (`Email/set`) within the server's limit.
    pub(super) async fn update_emails(&self, update: Map<String, Value>) -> Result<()> {
        let mut update = update.into_iter().peekable();
        let mut refused = Ok(());
        while update.peek().is_some() {
            let batch: Map<String, Value> = update.by_ref().take(self.max_set).collect();
            let r = self.mail(vec![("Email/set", json!({"accountId": self.account, "update": batch}))]).await?;
            if refused.is_ok() {
                refused = set_error(r.first(), "notUpdated");
            }
        }
        refused
    }

    /// Remove one message during replacement, reporting any refusal.
    pub(super) async fn destroy_email(&self, id: String) -> Result<()> {
        let r = self.destroy_batch(&[id]).await?;
        set_error(r.first(), "notDestroyed")
    }

    /// Remove messages in batches, including when a lost reply leaves part of a deletion done.
    pub(super) async fn destroy_emails(&self, ids: &[String]) -> Result<()> {
        let mut refused = Ok(());
        for batch in ids.chunks(self.max_set) {
            let mut r = self.destroy_batch(batch).await?;
            if refused.is_ok() {
                // A message already gone counts as removed when replaying a delete.
                if let Some(errors) = r.first_mut().and_then(|v| v.get_mut("notDestroyed")).and_then(Value::as_object_mut) {
                    errors.retain(|_, e| e.get("type").and_then(Value::as_str) != Some("notFound"));
                }
                refused = set_error(r.first(), "notDestroyed");
            }
        }
        refused
    }

    async fn destroy_batch(&self, ids: &[String]) -> Result<Vec<Value>> {
        self.mail(vec![("Email/set", json!({"accountId": self.account, "destroy": ids}))]).await
    }

    pub(super) async fn set_mailboxes(&self, args: Value) -> Result<Value> {
        let mut a = args;
        if let Some(o) = a.as_object_mut() {
            o.insert("accountId".into(), Value::String(self.account.clone()));
        }
        let r = self.mail(vec![("Mailbox/set", a)]).await?;
        for k in ["notCreated", "notUpdated", "notDestroyed"] {
            set_error(r.first(), k)?;
        }
        Ok(r.into_iter().next().unwrap_or(Value::Null))
    }

    /// Send a message already stored on the server, from the identity for `from`.
    pub(super) async fn submit(&self, email: &str, from: &str, recipients: &[String]) -> Result<()> {
        if !self.submission {
            return Err(Error::Send("this JMAP server doesn't send mail".into()));
        }
        let using = [CORE, MAIL, SUBMISSION];
        let r = self.call(&using, vec![("Identity/get", json!({"accountId": self.account, "ids": null}))]).await?;
        let identities = list(r.first(), "list");
        let found = identities
            .iter()
            .find(|i| i.get("email").and_then(Value::as_str).is_some_and(|e| e.eq_ignore_ascii_case(from)))
            .or_else(|| identities.first())
            .and_then(|i| i.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string);
        // None yet (Stalwart makes none for a new account): one made for the address, as RFC 8621
        // §6 lets a client; a server that won't says why.
        let identity = match found {
            Some(id) => id,
            None => {
                let r = self.call(&using, vec![("Identity/set", json!({"accountId": self.account, "create": {"i": {"email": from}}}))]).await?;
                set_error(r.first(), "notCreated")
                    .map_err(|e| Error::Send(format!("the JMAP account has no identity to send from, and none could be made: {e}")))?;
                r.first()
                    .and_then(|v| v.get("created")?.get("i")?.get("id")?.as_str())
                    .map(str::to_string)
                    .ok_or_else(|| Error::Send("the JMAP account has no identity to send from".into()))?
            }
        };
        let identity = identity.as_str();
        let rcpt: Vec<Value> = recipients.iter().map(|r| json!({"email": r})).collect();
        let r = self
            .call(
                &using,
                vec![(
                    "EmailSubmission/set",
                    json!({"accountId": self.account, "create": {"s": {"identityId": identity, "emailId": email, "envelope": {"mailFrom": {"email": from}, "rcptTo": rcpt}}}}),
                )],
            )
            .await?;
        set_error(r.first(), "notCreated").map_err(|e| Error::Send(e.to_string()))
    }

    /// The addresses the account's mail is sent from, as the server keeps them (RFC 8621 §6:
    /// its identities), each with its name and where replies to it go; none for a server
    /// that doesn't send mail. At most a hundred, each held to what an address is.
    pub async fn identities(&self) -> Result<Vec<mailcraft_model::Identity>> {
        if !self.submission {
            return Ok(Vec::new());
        }
        let r = self.call(&[CORE, MAIL, SUBMISSION], vec![("Identity/get", json!({"accountId": self.account, "ids": null}))]).await?;
        let text = |v: Option<&Value>, most: usize| v.and_then(Value::as_str).unwrap_or_default().trim().chars().take(most).collect::<String>();
        let found = list(r.first(), "list").iter().take(100).map(|i| {
            let reply_to = i.get("replyTo").and_then(Value::as_array).and_then(|l| l.first()).and_then(|a| a.get("email"));
            mailcraft_model::Identity {
                email: text(i.get("email"), 254),
                name: text(i.get("name"), 200),
                reply_to: text(reply_to, 254),
                ..Default::default()
            }
        });
        Ok(found.filter(|i| mailcraft_model::addr::is_valid_email(&i.email)).collect())
    }

    /// Space used and the limit in bytes for the whole account (RFC 9425); `None` without quotas.
    pub async fn quota(&self) -> Result<Option<(u64, u64)>> {
        if !self.quota {
            return Ok(None);
        }
        let r = self.call(&[CORE, QUOTA], vec![("Quota/get", json!({"accountId": self.account, "ids": null}))]).await?;
        let octets = list(r.first(), "list")
            .iter()
            .filter(|q| q.get("resourceType").and_then(Value::as_str) == Some("octets"))
            .filter(|q| q.get("scope").and_then(Value::as_str).is_none_or(|s| s == "account"))
            .find_map(|q| Some((q.get("used")?.as_u64()?, q.get("hardLimit").and_then(Value::as_u64).unwrap_or(0))));
        Ok(octets)
    }

    /// The automatic replies (RFC 8621 §8); an error when the server offers none.
    pub async fn vacation(&self) -> Result<mailcraft_model::job::Vacation> {
        if !self.vacation {
            return Err(Error::No("this server doesn't offer automatic replies".into()));
        }
        Ok(vacation_of(&self.vacation_response().await?))
    }

    /// The server's `VacationResponse` singleton, as it has it.
    async fn vacation_response(&self) -> Result<Value> {
        let r = self.call(&[CORE, VACATION], vec![("VacationResponse/get", json!({"accountId": self.account, "ids": ["singleton"]}))]).await?;
        Ok(list(r.first(), "list").first().cloned().unwrap_or(Value::Null))
    }

    pub async fn set_vacation(&self, v: &mailcraft_model::job::Vacation) -> Result<()> {
        if !self.vacation {
            return Err(Error::No("this server doesn't offer automatic replies".into()));
        }
        // To the second when the moments are known (issue #330), else whole days: from the start
        // of the first to the end of the last.
        let bound = |exact: &Option<String>, day: &Option<String>, at: &str| match exact.as_deref().and_then(mailcraft_model::job::moment) {
            Some(t) => Some(mailcraft_model::dates::utc_stamp(t)),
            None => day.as_deref().filter(|d| mailcraft_model::job::is_day(d)).map(|d| format!("{d}T{at}Z")),
        };
        let mut patch = json!({
            "isEnabled": v.enabled,
            "subject": if v.subject.trim().is_empty() { Value::Null } else { Value::String(v.subject.clone()) },
            "fromDate": bound(&v.starts, &v.from, "00:00:00"),
            "toDate": bound(&v.ends, &v.until, "23:59:59"),
        });
        // Its words changed: the text alone, so a formatted copy of the old words isn't sent
        // instead. Unchanged, the server's are left as they are, formatting and all (issue #330).
        let now = vacation_of(&self.vacation_response().await?);
        if now.text.trim() != v.text.trim() {
            patch["textBody"] = json!(v.text);
            patch["htmlBody"] = Value::Null;
        }
        let r =
            self.call(&[CORE, VACATION], vec![("VacationResponse/set", json!({"accountId": self.account, "update": {"singleton": patch}}))]).await?;
        set_error(r.first(), "notUpdated")
    }

    /// Destroy every message in a mailbox, in batches. A server that goes on listing those gone
    /// isn't asked again and again.
    pub(super) async fn empty(&self, mailbox: &str) -> Result<()> {
        let mut before = Vec::new();
        for _ in 0..1000 {
            let r = self
                .mail(vec![("Email/query", json!({"accountId": self.account, "filter": {"inMailbox": mailbox}, "limit": self.max_get.min(500)}))])
                .await?;
            let ids: Vec<String> = list(r.first(), "ids").iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
            if ids.is_empty() {
                return Ok(());
            }
            if ids == before {
                break;
            }
            self.destroy_emails(&ids).await?;
            before = ids;
        }
        Err(Error::No("the folder didn't empty".into()))
    }

    /// Mark every message in a mailbox read, a page at a time (issue #197).
    pub(super) async fn mark_read(&self, mailbox: &str) -> Result<()> {
        let filter = json!({"operator": "AND", "conditions": [{"inMailbox": mailbox}, {"notKeyword": "$seen"}]});
        for _ in 0..1000 {
            let r = self.mail(vec![("Email/query", json!({"accountId": self.account, "filter": filter, "limit": self.max_get.min(500)}))]).await?;
            let ids: Vec<&str> = list(r.first(), "ids").iter().filter_map(Value::as_str).collect();
            if ids.is_empty() {
                return Ok(());
            }
            let update = ids.into_iter().map(|id| (id.to_string(), json!({"keywords/$seen": true}))).collect();
            self.update_emails(update).await?;
        }
        Err(Error::No("the folder's mail didn't all get marked read".into()))
    }
}

/// Whether a message read has this Message-ID.
fn is_of(email: &Value, message_id: &str) -> bool {
    list(Some(email), "messageId").iter().any(|i| i.as_str() == Some(message_id))
}

/// Whether a message read is in this mailbox.
fn is_in(email: &Value, mailbox: &str) -> bool {
    email.get("mailboxIds").and_then(|m| m.get(mailbox)).and_then(Value::as_bool) == Some(true)
}

/// How often a message to be put once is tried, as other mail comes meanwhile.
const IMPORT_TRIES: usize = 8;
/// The newest messages of a folder read for one put there meanwhile.
const NEWEST_READ: usize = 100;

/// Sites whose JMAP servers hand out downloads from a site of their own: (the session's, its
/// downloads').
const DOWNLOAD_SITES: [(&str, &str); 1] = [("fastmail.com", "fastmailusercontent.com")];

/// Whether an endpoint at `host` is the session's (asked at `session`): on its site, or for a
/// `download`, its provider's download site.
pub(super) fn bound_to(session: &str, host: &str, download: bool) -> bool {
    use mailcraft_model::site::same_site;
    same_site(session, host) || (download && DOWNLOAD_SITES.iter().any(|(s, d)| same_site(session, s) && same_site(host, d)))
}

/// A download or upload template resolved against the session URL, braces intact.
pub(super) fn template_url(base: &Url, t: &str) -> Result<String> {
    let cut = t.find('{').unwrap_or(t.len());
    let (head, rest) = t.split_at(cut);
    let u = base.join(head)?;
    if base.https && !u.https {
        return Err(Error::Tls("a JMAP address isn't https".into()));
    }
    Ok(format!("{}{rest}", u.full()))
}

impl<H: Http> Client<H> {
    /// The newest `limit` ids in a mailbox that `filter` matches.
    pub(super) async fn search(&self, mailbox: &str, filter: &Value, limit: usize) -> Result<Vec<String>> {
        let filter = json!({"operator": "AND", "conditions": [{"inMailbox": mailbox}, filter]});
        let r = self
            .mail(vec![(
                "Email/query",
                json!({"accountId": self.account, "filter": filter, "sort": [{"property": "receivedAt", "isAscending": false}], "limit": limit.min(FOUND_MAX)}),
            )])
            .await?;
        Ok(list(r.first(), "ids").iter().filter_map(Value::as_str).map(str::to_string).take(limit).collect())
    }

    /// Of these messages, those still in a mailbox, with their keywords.
    pub(super) async fn still_in(&self, mailbox: &str, ids: &[String]) -> Result<Vec<(String, Flags)>> {
        let mut out = Vec::new();
        for chunk in ids.chunks(self.get_chunk()) {
            let r = self
                .mail(vec![("Email/get", json!({"accountId": self.account, "ids": chunk, "properties": ["id", "keywords", "mailboxIds"]}))])
                .await?;
            out.extend(
                list(r.first(), "list")
                    .iter()
                    .filter(|e| e.get("mailboxIds").and_then(|m| m.get(mailbox)) == Some(&Value::Bool(true)))
                    .filter_map(|e| Some((e.get("id")?.as_str()?.to_string(), keywords(e.get("keywords"))))),
            );
        }
        Ok(out)
    }
}

/// The automatic replies a `VacationResponse` holds: its moments to the second (issue #330), its
/// text (the words of its HTML when it has no text), and whether it's formatted.
fn vacation_of(v: &Value) -> mailcraft_model::job::Vacation {
    let at = |k: &str| v.get(k).and_then(Value::as_str).and_then(crate::utc_date);
    let (start, end) = (at("fromDate"), at("toDate"));
    let day = |t: i64| mailcraft_model::dates::day_string(t.div_euclid(86_400));
    let html = v.get("htmlBody").and_then(Value::as_str).filter(|h| !h.trim().is_empty());
    // An empty text beside the HTML is none (the reply showed blank).
    let text = match v.get("textBody").and_then(Value::as_str).filter(|t| !t.trim().is_empty() || html.is_none()) {
        Some(t) => t.to_string(),
        None => html.map(|h| mailcraft_mime::html_to_text(h).trim().to_string()).unwrap_or_default(),
    };
    mailcraft_model::job::Vacation {
        enabled: v.get("isEnabled").and_then(Value::as_bool).unwrap_or(false),
        subject: v.get("subject").and_then(Value::as_str).unwrap_or_default().to_string(),
        text,
        from: start.map(day),
        until: end.map(day),
        starts: start.map(mailcraft_model::dates::utc_stamp),
        ends: end.map(mailcraft_model::dates::utc_stamp),
        formatted: html.is_some(),
        ..Default::default()
    }
}
