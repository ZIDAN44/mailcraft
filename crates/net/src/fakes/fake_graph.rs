//! An in-memory Microsoft Graph mail API on localhost, for tests: mail folders (well-known
//! names, children, paging), messages (list, get, patch, move, delete, `$value`, made from
//! MIME), `sendMail`, mailbox settings and JSON batches, with a bearer token.

use std::io::{BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::http;

pub const TOKEN: &str = "test-token";
const ROOT: &str = "root";
/// A shared mailbox's root (its top-level folders' parent), not the account's own one: its
/// mail lives under its root as the account's own does under theirs. Each mailbox's is its own,
/// this followed by its number ([`SharedMailBox::root`]).
const SHARED_ROOT: &str = "shared-root";

/// The account these tests sign in with (`id`, `me@contoso.example`), on the fake at `base`.
pub fn account(id: &str, base: &str) -> mailcraft_model::AccountConfig {
    mailcraft_model::AccountConfig { id: id.into(), email: "me@contoso.example".into(), graph: Some(base.into()), ..Default::default() }
}

#[derive(Clone, Debug)]
pub struct Fo {
    pub id: String,
    pub name: String,
    pub parent: String,
    /// The well-known name (`inbox`, `sentitems`…).
    pub known: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Msg {
    pub id: String,
    pub folder: String,
    pub raw: Vec<u8>,
    pub read: bool,
    pub flagged: bool,
    /// Its follow-up marked complete (`flagStatus` `complete`).
    pub complete: bool,
    /// Its categories, by name.
    pub categories: Vec<String>,
    /// When its flag is due (`flag.dueDateTime`, in UTC), as written.
    pub due: Option<String>,
    /// Its single-value extended properties (a flag's reminder), by id as written.
    pub props: Vec<(String, String)>,
    pub draft: bool,
    pub received: String,
}

/// One shared mailbox's mail, as the fake has it. Its requests under `/users/{address}/…` are
/// answered as the account's own under `/me/…` are, once its folders, messages and sent list
/// are put in the account's place ([`Data::as_mailbox`]).
#[derive(Default)]
pub struct SharedMailBox {
    pub address: String,
    pub folders: Vec<Fo>,
    pub messages: Vec<Msg>,
    /// MIME sources handed to its `sendMail`.
    pub sent: Vec<Vec<u8>>,
    /// Its number among the shared mailboxes, in its ids: no two mailboxes' ids are the same,
    /// as no two real ones' are.
    number: usize,
    next: u32,
}

impl SharedMailBox {
    /// In it, a folder (in no other, `known` its well-known name): its id.
    pub fn folder(&mut self, name: &str, parent: Option<&str>, known: Option<&str>) -> String {
        let id = self.id("SF");
        let parent = parent.map_or_else(|| self.root(), str::to_string);
        self.folders.push(Fo { id: id.clone(), name: name.into(), parent, known: known.map(str::to_string) });
        id
    }

    /// Its root: its top-level folders' parent.
    fn root(&self) -> String {
        format!("{SHARED_ROOT}-{}", self.number)
    }

    /// In it, a message filed: its id.
    pub fn deliver(&mut self, folder: &str, raw: &[u8], read: bool, received: &str) -> String {
        let id = self.id("SM");
        self.messages.push(Msg {
            id: id.clone(),
            folder: folder.into(),
            raw: raw.to_vec(),
            read,
            flagged: false,
            complete: false,
            categories: Vec::new(),
            due: None,
            props: Vec::new(),
            draft: false,
            received: received.into(),
        });
        id
    }

    fn id(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{}-{}", self.number, self.next)
    }
}

#[derive(Default)]
pub struct Data {
    pub folders: Vec<Fo>,
    pub messages: Vec<Msg>,
    /// The user's own list of categories: each one's name and colour (`preset0`).
    pub master: Vec<(String, String)>,
    /// Another computer's copy of the next message put here, beside it: when it was made.
    pub twin: Option<String>,
    /// The twin's computer takes its own out too, as this one's is.
    pub both_go: bool,
    /// MIME sources handed to `sendMail`.
    pub sent: Vec<Vec<u8>>,
    /// The shared mailboxes the account has opened ([`Data::shared`]). Their mail answers only
    /// requests addressed to them (`/users/{address}/…`), as the account's own do those under
    /// `/me/…`.
    pub shared: Vec<SharedMailBox>,
    pub replies: Value,
    /// The mailbox's own `workingHours`; Graph's first ones (Monday to Friday, 08:00 to 17:00,
    /// UTC) while null.
    pub own_hours: Value,
    /// Calendars (id, name), events (with a `calendar` field) and contacts, as Graph has them.
    pub calendars: Vec<(String, String)>,
    /// Calendars' `hexColor`s (issue #337), by id; empty for one the user never gave a colour.
    pub colors: Vec<(String, String)>,
    pub events: Vec<Value>,
    pub contacts: Vec<Value>,
    /// Microsoft To Do task lists (id, name) and their tasks (each with a `list` field).
    pub task_lists: Vec<(String, String)>,
    /// The lists To Do makes itself, by their `wellknownListName` (`defaultList`,
    /// `flaggedEmails`): (list id, that name). Any other is `none`.
    pub well_known_lists: Vec<(String, String)>,
    pub tasks: Vec<Value>,
    /// Microsoft refuses the To Do endpoints because the token lacks `Tasks.ReadWrite`.
    pub tasks_forbidden: bool,
    /// Calendar discovery fails before To Do writes can be acknowledged.
    pub calendars_forbidden: bool,
    /// Every request, as `METHOD path`.
    pub calls: Vec<String>,
    /// The signed-in Microsoft account has no mailbox.
    pub no_mailbox: bool,
    /// File a sent message's copy in Sent Items a moment after `sendMail`, as Graph does.
    pub file_late: bool,
    /// Other people whose calendars are shared with this account: (address, may edit). Their
    /// events have `calendar` = `user:<address>`.
    pub others: Vec<(String, bool)>,
    /// Messages whose source can't be had (the server fails on it).
    pub unreadable: Vec<String>,
    /// A listing's first page has this many entries with no id, which MailCraft can't keep: its
    /// list comes that many short of the part asked for (a real mailbox's 16,000 came 15,991).
    pub short_first_page: usize,
    /// A message's change (its read state, flag…) fails on the server.
    pub unchangeable: bool,
    /// So many changes to messages are answered 412, as when the message is being changed there
    /// too.
    pub patch_conflicts: u32,
    /// A file's `contentId` asked of the attachments by its type's cast
    /// (`microsoft.graph.fileAttachment/contentId`) is refused as well as asked plainly.
    pub no_cast_select: bool,
    /// A received message's subject isn't changed, answered with this status: 403 without a
    /// permission an administrator grants (Mail-Advanced.ReadWrite, from 31 December 2026), 400
    /// as Microsoft's reference has it ("updatable only if isDraft = true").
    pub subject_refused: Option<u16>,
    /// The shared mailboxes' requests fail on the server (a moment it's down).
    pub shared_down: bool,
    /// Only the listing of the shared mailboxes' folders fails (their well-known folders are
    /// found).
    pub shared_lists_down: bool,
    /// People's free/busy times (issue #140): (address, a `scheduleItem` as Graph gives it, in
    /// UTC). Anyone asked about who has none here and isn't in [`Data::others`] or the
    /// directory isn't found.
    pub schedules: Vec<(String, Value)>,
    /// Someone's `workingHours`, as `getSchedule` gives it (issue #185).
    pub working_hours: Vec<(String, Value)>,
    /// The bodies of the `getSchedule` requests, in order.
    pub schedule_asks: Vec<Value>,
    /// Per-batch concurrency cap: entries past this index get a 429 with Retry-After.
    pub at_once: Option<usize>,
    /// A `$batch` asking for this message fails whole (the server down for a moment).
    pub batch_down: Option<String>,
    /// Within a `$batch`, what's asked of this message is refused (403).
    pub refused_in_batch: Option<String>,
    /// Number of upcoming top-level requests to refuse with 429.
    pub throttle: u32,
    /// The one bearer token taken, when not [`TOKEN`] (a test renews it as tokens expire).
    pub token: Option<String>,
    /// Once a request whose target holds the first is answered, the token taken becomes the
    /// second: one running out, or revoked, in the middle of a sync.
    pub token_after: Option<(String, String)>,
    /// The first request whose target holds a text, held unanswered until the test lets it go,
    /// its token looked at after ([`crate::fake::Hold::on`]).
    pub hold_on: Option<crate::fake::Hold>,
    /// The organisation's directory (issue #9): (name, address), searched through `/users` and
    /// `/me/people`.
    pub directory: Vec<(String, String)>,
    /// The token the directory takes (its own permissions), when the mail's isn't enough; the
    /// mail's endpoints refuse it, as a token for other permissions is refused.
    pub directory_token: Option<String>,
    /// `/users` refuses the search (a guest, a tenant hiding its users): `/me/people` is asked.
    pub users_forbidden: bool,
    /// A series' occurrences, as `/me/events/{id}/instances` lists them: (series id, its
    /// occurrences' `{id, start}`, and `originalStart` when given). One of `"type": "exception"`
    /// (changed on its own) is among its master's `exceptionOccurrences` too.
    pub instances: Vec<(String, Vec<Value>)>,
    /// A series' occurrences it has lost (deleted), as its master names them when asked for it
    /// by its id (`cancelledOccurrences`): (series id, `OID.<series>.<day>`).
    pub cancelled: Vec<(String, String)>,
    /// Meetings answered on the server (`accept`, `tentativelyAccept` or `decline`, the event's
    /// or occurrence's id, the request's body).
    pub answered: Vec<(String, String, Value)>,
    /// Reminders answered (issue #40): (`dismissReminder` or `snoozeReminder`, the event's or
    /// occurrence's id, the request's body).
    pub reminders: Vec<(String, String, Value)>,
    /// What the client did that the fake checks it never does, each answered 400: the test
    /// fails on any left here when the server is dropped (see [`Server`]'s `Drop`).
    pub violations: Vec<String>,
    /// Each listing of a folder's messages answered this much later (a big mailbox's full sync,
    /// issue #460), a delta round's pages too.
    pub mail_slow: Option<std::time::Duration>,
    /// Delta queries ([`delta`]): what each round saw, by its token; the pages of rounds being
    /// read. The next delta link asked is answered 410 Gone (Graph forgot it), once; every delta
    /// query is refused (a server without them).
    delta_seen: Vec<delta::Seen>,
    delta_pages: Vec<(Vec<Value>, String)>,
    pub delta_gone: bool,
    /// The status that forgotten link is answered with, when not 410 (another 40X, as
    /// Microsoft's documentation allows).
    pub delta_gone_status: Option<u16>,
    pub delta_refused: bool,
    /// A To Do task's repeat, sent to one already there, fails on the server.
    pub todo_repeats_down: bool,
    /// The mailbox's sticky notes; `None`: it gives none (404).
    pub notes: Option<Vec<Value>>,
    /// Notes its folder doesn't list yet, and those it won't delete now.
    pub notes_unlisted: Vec<String>,
    pub notes_kept: Vec<String>,
    /// What a file put in a note is refused with; 0: it's taken.
    pub notes_take_no_files: u16,
    /// The next note is made, and the answer that says so lost.
    pub notes_answer_lost: bool,
    /// The bearer token and headers of the request being answered.
    bearer: String,
    headers: Vec<(String, String)>,
    /// Set per request from its `Prefer` header, and per `$batch` entry from the entry's own;
    /// without `IdType="ImmutableId"` message ids are returned in the other (prefixed) form.
    /// Only a batch entry gets them so: any other request for mail without it is refused.
    asked_immutable: bool,
    /// Set per request: it asked for the messages' single-value extended properties.
    asked_props: bool,
    /// The mailbox whose request is being answered (`None` for the account's own): a sent
    /// `sendMail` filed later keeps it, so its copy lands in that mailbox's Sent Items.
    now_mailbox: Option<String>,
    late: Vec<(std::time::Instant, Vec<u8>, Option<String>)>,
    next: u32,
}

impl Data {
    fn id(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{}", self.next)
    }

    pub fn folder(&mut self, name: &str, parent: Option<&str>, known: Option<&str>) -> String {
        let id = self.id("F");
        self.folders.push(Fo { id: id.clone(), name: name.into(), parent: parent.unwrap_or(ROOT).into(), known: known.map(str::to_string) });
        id
    }

    pub fn deliver(&mut self, folder: &str, raw: &[u8], read: bool, received: &str) -> String {
        let id = self.id("M");
        self.messages.push(Msg {
            id: id.clone(),
            folder: folder.into(),
            raw: raw.to_vec(),
            read,
            flagged: false,
            complete: false,
            categories: Vec::new(),
            due: None,
            props: Vec::new(),
            draft: false,
            received: received.into(),
        });
        id
    }

    pub fn message(&self, id: &str) -> Option<&Msg> {
        let id = plain_id(id);
        self.messages.iter().find(|m| m.id == id)
    }

    /// A shared mailbox the account opens (`address`, not one it has): the entry to give folders
    /// and messages to.
    pub fn shared(&mut self, address: &str) -> &mut SharedMailBox {
        let i = match self.shared.iter().position(|s| s.address.eq_ignore_ascii_case(address)) {
            Some(i) => i,
            None => {
                let number = self.shared.len() + 1;
                self.shared.push(SharedMailBox { address: address.trim().to_string(), number, ..Default::default() });
                self.shared.len() - 1
            }
        };
        &mut self.shared[i]
    }

    pub fn by_name(&self, name: &str) -> Option<&Fo> {
        self.folders.iter().find(|f| f.name == name)
    }

    fn resolve(&self, id: &str) -> Option<String> {
        self.folders.iter().find(|f| f.id == id || f.known.as_deref() == Some(id)).map(|f| f.id.clone())
    }

    fn folder_json(&self, f: &Fo) -> Value {
        let inside: Vec<&Msg> = self.messages.iter().filter(|m| m.folder == f.id).collect();
        json!({
            "id": f.id, "displayName": f.name, "parentFolderId": f.parent,
            "childFolderCount": self.folders.iter().filter(|c| c.parent == f.id).count(),
            "totalItemCount": inside.len(), "unreadItemCount": inside.iter().filter(|m| !m.read).count(),
        })
    }

    fn message_json(&self, m: &Msg) -> Value {
        let mut v = self.message_fields(m);
        // Named back as Graph does: its own case.
        if self.asked_props && !m.props.is_empty() {
            v["singleValueExtendedProperties"] =
                json!(m.props.iter().map(|(id, value)| json!({"id": id.to_lowercase(), "value": value})).collect::<Vec<_>>());
        }
        v
    }

    fn message_fields(&self, m: &Msg) -> Value {
        let p = mailcraft_mime::parse(&m.raw);
        let addr = |a: &mailcraft_model::EmailAddress| json!({"emailAddress": {"name": a.name, "address": a.email}});
        json!({
            "id": if self.asked_immutable { m.id.clone() } else { format!("{REGULAR}{}", m.id) }, "parentFolderId": m.folder, "isRead": m.read, "isDraft": m.draft,
            "flag": {
                "flagStatus": if m.flagged { "flagged" } else if m.complete { "complete" } else { "notFlagged" },
                "dueDateTime": m.due.as_ref().map(|d| json!({"dateTime": d, "timeZone": "UTC"})),
            },
            "categories": m.categories,
            "subject": p.as_ref().map(|p| p.subject.clone()),
            "from": p.as_ref().map(|p| addr(&p.from)),
            "toRecipients": p.as_ref().map(|p| p.to.iter().map(addr).collect::<Vec<_>>()),
            "ccRecipients": [],
            "receivedDateTime": m.received,
            "createdDateTime": m.received,
            "bodyPreview": p.as_ref().map(|p| p.text.chars().take(60).collect::<String>()),
            "hasAttachments": p.as_ref().is_some_and(|p| !p.attachments.is_empty()),
            "internetMessageId": p.as_ref().map(|p| format!("<{}>", p.message_id)),
        })
    }

    /// One request: (status, body, content type).
    fn route(&mut self, method: &str, target: &str, body: &[u8], base: &str) -> Answer {
        self.calls.push(format!("{method} {target}"));
        let now = std::time::Instant::now();
        // A copy kept for a shared mailbox's sendMail is filed in that mailbox's Sent Items,
        // the account's own in its; so each carries whose it is. Filed even while that
        // mailbox's requests fail ([`Data::shared_down`]): the server took the mail.
        let down = (std::mem::take(&mut self.shared_down), std::mem::take(&mut self.shared_lists_down));
        for (_at, raw, mailbox) in self.late.extract_if(.., |(at, _, _)| *at <= now).collect::<Vec<_>>() {
            let file = |d: &mut Data| {
                let sent = d.resolve("sentitems").unwrap_or_default();
                d.deliver(&sent, &raw, true, "2030-01-01T00:00:00Z");
            };
            match mailbox {
                Some(who) => drop(self.as_mailbox_owned(&who, file)),
                None => file(self),
            }
        }
        (self.shared_down, self.shared_lists_down) = down;
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let input: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
        // Extended properties come only when asked for, by their ids (as Graph has them).
        let expand = crate::oauth::unpct(query);
        self.asked_props = expand.contains("$expand=singleValueExtendedProperties($filter=id eq '");
        // As Graph answers a Microsoft account with no mailbox (one made with a Gmail address).
        if self.no_mailbox && matches!(parts.as_slice(), ["me", "mailFolders" | "messages" | "sendMail" | "mailboxSettings", ..]) {
            return error(404, "MailboxNotEnabledForRESTAPI", "The mailbox is either inactive, soft-deleted, or is hosted on-premise.");
        }
        let directory = matches!(parts.as_slice(), ["users"] | ["me", "people"]);
        if let Some(dt) = self.directory_token.clone() {
            // Each token is good for its own permissions only.
            if directory != (self.bearer == dt) {
                return forbidden();
            }
        }
        if directory {
            return self.directory_answer(&parts, query);
        }
        match (method, parts.as_slice()) {
            ("POST", ["$batch"]) => self.batch(&input, base),
            (_, ["me", "mailFolders", "notes", "messages"]) => self.notes_folder(method, &input, path, query, base),
            (_, ["me", "messages", id, ..]) if id.starts_with("SN") => self.on_note(method, &parts, &input),
            (_, ["me", "mailFolders", ..]) => self.on_mail_folders(method, &parts, &input, path, query, base),
            (_, ["me", "messages", ..]) => self.on_messages(method, &parts, &input, body, query),
            ("POST", ["me", "sendMail"]) => self.send_mail(body),
            (_, ["me", "outlook", "masterCategories"]) => self.on_master_categories(method, &input),
            (_, ["me", "mailboxSettings", ..]) => self.on_mailbox_settings(method, &parts, &input),
            // A shared mailbox's: answered as the account's own are, its `/users/{who}/…`
            // written `/me/…` where the handlers read it, with its mail put in its place.
            (_, ["users", who, "mailFolders", ..]) => {
                self.as_mailbox(who, &parts, |d, mine| d.on_mail_folders(method, mine, &input, path, query, base))
            }
            (_, ["users", who, "messages", ..]) => self.as_mailbox(who, &parts, |d, mine| d.on_messages(method, mine, &input, body, query)),
            ("POST", ["users", who, "sendMail"]) => self.as_mailbox(who, &parts, |d, _| d.send_mail(body)),
            ("GET" | "POST" | "PATCH" | "DELETE", ["users", who, ..]) => self.on_others(method, who, &parts, &input),
            ("POST", ["me", "calendar", "getSchedule"]) => self.schedule(&input),
            (_, ["me", "calendars" | "events" | "contacts" | "todo", ..]) => self.on_pim(method, &parts, &input, (path, query, base)),
            _ => not_found(),
        }
    }

    /// Run `f` as a request in a shared mailbox ([`Data::shared`]): its folders, messages and
    /// sent list put in the account's place, its request's `users/{who}/…` written `/me/…`
    /// where the handlers read it, all taken back out after (nothing of its mail answered to
    /// the account's own request, and the account's own not to one of its).
    fn as_mailbox(&mut self, who: &str, parts: &[&str], f: impl FnOnce(&mut Data, &[&str]) -> Answer) -> Answer {
        let who = crate::oauth::unpct(who);
        let Some(i) = self.shared.iter().position(|s| s.address.eq_ignore_ascii_case(&who)) else { return not_found() };
        let listing = matches!(parts.get(2..), Some(["mailFolders"])) || parts.last() == Some(&"childFolders");
        if self.shared_down || self.shared_lists_down && listing {
            return error(503, "ServiceUnavailable", "the mailbox is down a moment");
        }
        let own = (std::mem::take(&mut self.folders), std::mem::take(&mut self.messages), std::mem::take(&mut self.sent));
        std::mem::swap(&mut self.folders, &mut self.shared[i].folders);
        std::mem::swap(&mut self.messages, &mut self.shared[i].messages);
        std::mem::swap(&mut self.sent, &mut self.shared[i].sent);
        self.now_mailbox = Some(self.shared[i].address.clone());
        let mine: Vec<&str> = std::iter::once("me").chain(parts[2..].iter().copied()).collect();
        let r = f(self, &mine);
        self.now_mailbox = None;
        std::mem::swap(&mut self.folders, &mut self.shared[i].folders);
        std::mem::swap(&mut self.messages, &mut self.shared[i].messages);
        std::mem::swap(&mut self.sent, &mut self.shared[i].sent);
        self.folders = own.0;
        self.messages = own.1;
        self.sent = own.2;
        r
    }

    /// A request run as a shared mailbox, its mail put in the account's place for it and taken
    /// back out after, without an answer ([`Data::as_mailbox`], which one needs).
    fn as_mailbox_owned(&mut self, who: &str, f: impl FnOnce(&mut Data)) -> Answer {
        self.as_mailbox(who, &["_", "_"], |d, _| {
            f(d);
            (202, Vec::new(), "text/plain")
        })
    }

    /// A request breaking what the fake checks of the client: kept for the test to fail on, and
    /// answered 400 with why (not asserted here: that would kill the server, not fail the test).
    fn refuse(&mut self, why: String) -> Answer {
        let refused = error(400, "BadRequest", &format!("the fake refuses it: {why}"));
        self.violations.push(why);
        refused
    }

    /// A listing two items a page, with `@odata.nextLink` for the rest.
    fn page(&self, list: Vec<Value>, path: &str, query: &str, base: &str) -> Answer {
        let skip: usize = query.split('&').find_map(|kv| kv.strip_prefix("$skip=")).and_then(|s| s.parse().ok()).unwrap_or(0);
        let page: Vec<Value> = list.iter().skip(skip).take(2).cloned().collect();
        let mut v = json!({ "value": page });
        if skip + 2 < list.len() {
            let rest: String = query.split('&').filter(|kv| !kv.starts_with("$skip=")).collect::<Vec<_>>().join("&");
            v["@odata.nextLink"] = json!(format!("{base}{path}?{rest}&$skip={}", skip + 2));
        }
        ok(v)
    }
}

/// An answer: (status, body, content type).
type Answer = (u16, Vec<u8>, &'static str);

fn ok(v: Value) -> Answer {
    answer(200, &v)
}

/// An answer in JSON.
fn answer(status: u16, v: &Value) -> Answer {
    (status, v.to_string().into_bytes(), "application/json")
}

/// An error as Graph answers one: its code and its message, each left out when empty.
fn error(status: u16, code: &str, message: &str) -> Answer {
    let mut e = serde_json::Map::new();
    if !code.is_empty() {
        e.insert("code".into(), json!(code));
    }
    if !message.is_empty() {
        e.insert("message".into(), json!(message));
    }
    answer(status, &json!({ "error": e }))
}

fn not_found() -> Answer {
    error(404, "ErrorItemNotFound", "Not found.")
}

fn forbidden() -> Answer {
    error(403, "Authorization_RequestDenied", "Insufficient privileges to complete the operation.")
}

/// A query's parameter, as given (still percent-encoded).
fn param(query: &str, k: &str) -> Option<String> {
    query.split('&').find_map(|kv| kv.strip_prefix(&format!("{k}=")).map(str::to_string))
}

/// Whether a message meets a KQL (Graph's `$search`) or AQS (EWS's `QueryString`) query, as
/// far as MailCraft writes them: words and `"phrases"`, `from:` `to:` `subject:` `body:`, `NOT`;
/// a word as a part of what's searched, case aside.
pub(crate) fn words_match(query: &str, raw: &[u8]) -> bool {
    let p = mailcraft_mime::parse(raw);
    let field = |f: &str| -> String {
        let Some(p) = &p else { return String::new() };
        let addr = |a: &mailcraft_model::EmailAddress| format!("{} {}", a.name, a.email);
        match f {
            "from" => addr(&p.from),
            "to" => p.to.iter().map(addr).collect::<Vec<_>>().join(" "),
            "subject" => p.subject.clone(),
            "body" => p.text.clone(),
            _ => format!("{} {} {}", addr(&p.from), p.subject, p.text),
        }
        .to_lowercase()
    };
    // Tokens, a quoted part kept whole.
    let mut tokens: Vec<String> = Vec::new();
    let (mut cur, mut quoted) = (String::new(), false);
    for c in query.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    let mut not = false;
    for t in tokens {
        if t == "NOT" {
            not = true;
            continue;
        }
        let (f, w) = match t.split_once(':') {
            Some((f, w)) if ["from", "to", "subject", "body"].contains(&f) => (f, w),
            _ => ("", t.as_str()),
        };
        if field(f).contains(&w.to_lowercase()) == not {
            return false;
        }
        not = false;
    }
    true
}

/// A MIME source as Graph takes it, in base64; nothing when it isn't base64.
fn unbase64(body: &[u8]) -> Vec<u8> {
    crate::ews::unb64(&String::from_utf8_lossy(body)).unwrap_or_default()
}

pub struct Server {
    /// The API address (`…/v1.0`).
    pub base: String,
    pub data: Arc<Mutex<Data>>,
}

impl Drop for Server {
    /// A test whose client broke what the fake checks fails, even where it took the refusal.
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let left = self.data.lock().map(|d| d.violations.clone()).unwrap_or_default();
        assert!(left.is_empty(), "the client broke what the fake checks: {left:?}");
    }
}

/// Prefix that turns a stored id into its non-immutable spelling.
const REGULAR: &str = "AAMk-";

/// Strip [`REGULAR`] if present.
fn plain_id(id: &str) -> &str {
    id.strip_prefix(REGULAR).unwrap_or(id)
}

/// An answer; the connection is closed after it.
fn respond(s: &mut impl Write, status: u16, body: &[u8], kind: &str) {
    let mut headers = vec![("Content-Type", kind.to_string())];
    if status == 429 {
        headers.push(("Retry-After", "1".into()));
    }
    headers.push(("Connection", "close".into()));
    http::respond(s, &format!("{status} X"), &headers, body);
}

/// Whether a `Prefer` header's value asks for ids in their immutable form, among its other
/// preferences.
fn asks_immutable(prefer: &str) -> bool {
    prefer.split(',').any(|part| part.trim() == "IdType=\"ImmutableId\"")
}

/// Start the server; it runs until the test process ends.
pub fn serve(data: Data) -> Server {
    serve_at(data, "127.0.0.1:0")
}

/// [`serve`], at an address of its own.
fn serve_at(data: Data, at: &str) -> Server {
    let l = TcpListener::bind(at).unwrap();
    let base = format!("http://127.0.0.1:{}/v1.0", l.local_addr().unwrap().port());
    let data = Arc::new(Mutex::new(data));
    let (shared, b) = (data.clone(), base.clone());
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut s) = conn else { continue };
            let Some(r) = s.try_clone().ok().and_then(|c| http::read_request(&mut BufReader::new(c))) else { continue };
            let held = shared.lock().unwrap().hold_on.take_if(|h| h.holds(&r.target));
            if let Some(held) = held {
                held.wait();
            }
            let slow = shared.lock().unwrap().mail_slow.filter(|_| r.target.contains("/messages?") || r.target.contains("/messages/delta?"));
            if let Some(slow) = slow {
                std::thread::sleep(slow);
            }
            let (bearer, directory_bearer) = {
                let d = shared.lock().unwrap();
                (format!("Bearer {}", d.token.clone().unwrap_or_else(|| TOKEN.into())), d.directory_token.clone().map(|t| format!("Bearer {t}")))
            };
            let used = r.headers_named("authorization").find(|v| *v == bearer || directory_bearer.as_deref() == Some(*v));
            let Some(used) = used.map(|v| v.trim_start_matches("Bearer ").to_string()) else {
                let (status, out, kind) = error(401, "InvalidAuthenticationToken", "");
                respond(&mut s, status, &out, kind);
                continue;
            };
            let immutable = r.headers_named("prefer").any(asks_immutable);
            let directory = r.target.starts_with("/v1.0/users?") || r.target.starts_with("/v1.0/me/people?");
            let todo = r.target.split('?').next().unwrap_or_default().contains("/todo/");
            if !immutable && !directory && !todo {
                let (status, out, kind) =
                    shared.lock().unwrap().refuse(format!("ids not asked for in their immutable form: {} {}", r.method, r.target));
                respond(&mut s, status, &out, kind);
                continue;
            }
            let (method, body, headers) = (r.method, r.body, r.headers);
            let target = r.target.strip_prefix("/v1.0").unwrap_or(&r.target).to_string();
            let (status, out, kind) = {
                let mut d = shared.lock().unwrap();
                if d.throttle > 0 {
                    d.throttle -= 1;
                    error(429, "TooManyRequests", "")
                } else {
                    d.asked_immutable = immutable;
                    d.bearer = used;
                    d.headers = headers;
                    let answer = d.route(&method, &target, &body, &b);
                    if let Some((_, next)) = d.token_after.take_if(|(after, _)| target.contains(after.as_str())) {
                        d.token = Some(next);
                    }
                    answer
                }
            };
            respond(&mut s, status, &out, kind);
        }
    });
    Server { base, data }
}

mod calendars;
mod delta;
mod directory;
mod mail;
mod notes;
#[cfg(test)]
mod tests;
mod todo;
