//! A message's subject changed here (issue #392), through real servers on this computer (never a
//! real account), run by hand:
//!
//! ```text
//! bash .claude/skills/mailcraft-issues/reference/setup/dovecot.sh
//! ST_IMAP=23143 ST_SMTP=23025 bash .claude/skills/mailcraft-issues/reference/setup/stalwart.sh <password>
//! bash .claude/skills/mailcraft-issues/reference/setup/stalwart-v013.sh <password>
//! bash .claude/skills/mailcraft-issues/reference/setup/grommunio.sh <password>
//! MAILCRAFT_REAL_SUBJECT="127.0.0.1:31143 kim pw" \
//! MAILCRAFT_REAL_SUBJECT_STALWART="127.0.0.1:23143 ann@st.test <password>" \
//! MAILCRAFT_REAL_SUBJECT_JMAP="http://127.0.0.1:23082 ann=ann@st.test <password> 127.0.0.1:23145" \
//! MAILCRAFT_REAL_SUBJECT_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//!   cargo test -p mailcraft-cli --test real_mail_together subject -- --ignored --nocapture --test-threads 1
//! ```
//!
//! An IMAP account on Dovecot and on Stalwart, a JMAP account on Stalwart and an Exchange one on
//! grommunio. Stalwart 1.x's JMAP session names `https://<its host name>/` alone, which can't be
//! reached here: the JMAP run is on Stalwart v0.13 (`stalwart-v013.sh`: HTTP on 23082 and IMAP
//! on 23145; `http.url = 'http://127.0.0.1:23082'` through its settings API, plain-text sign-in
//! allowed, domain `st.test` and user `ann` with the address `ann@st.test`, who signs in as
//! `ann`).
//!
//! The message is put in and looked at on the server's side: over IMAP (Stalwart's own for the
//! JMAP account), and over EWS itself for Exchange (grommunio's IMAP takes no sign-in in plain
//! text). Its subject changed here is the server's: one copy, read and flagged as it was, the day
//! it came kept (IMAP and JMAP put a copy in its place; Exchange changes it where it is). The
//! message stays selected here, listed once; Undo puts the old subject back the same way.

use std::time::{Duration, Instant};

use super::servers::{App, Imap, base64, between, http_as, unescape};
use mailcraft_engine::Session;
use mailcraft_engine::model::{FolderRole, Job, MessageKey};
use serde_json::json;

/// A message to `user` called `subject`, with a Message-ID of its own (Stalwart throws away one
/// it has had).
fn message(subject: &str) -> Vec<u8> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!(
        "From: Ana <ana@x.example>\r\nTo: kim@test.example\r\nSubject: {subject}\r\nDate: Mon, 30 Nov 2026 09:00:00 +0000\r\n\
         Message-ID: <subject-{nanos}@x.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThe figures.\r\n"
    )
    .into_bytes()
}

/// A message as the server holds it: its subject, its flags (as IMAP names them) and when it
/// came.
#[derive(Debug)]
struct Seen {
    subject: String,
    flags: Vec<String>,
    came: String,
}

/// The server's side of the mailbox.
enum Side {
    Imap(Imap),
    /// An Exchange server's EWS address, and `user:password`.
    Ews(String, String),
}

/// The flags a message is put in with, and keeps.
const FLAGS: &str = "\\Seen \\Flagged";

impl Side {
    /// `raw` put in the Inbox, read and flagged (and, over IMAP, in category `$label1`).
    fn put(&mut self, raw: &[u8]) {
        match self {
            Side::Imap(c) => c.append("INBOX", &format!("{FLAGS} $label1"), raw),
            Side::Ews(url, auth) => {
                let r = ews(
                    url,
                    auth,
                    &format!(
                        "<m:CreateItem MessageDisposition=\"SaveOnly\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"inbox\"/></m:SavedItemFolderId>\
                         <m:Items><t:Message><t:MimeContent CharacterSet=\"UTF-8\">{}</t:MimeContent>\
                         <t:Flag><t:FlagStatus>Flagged</t:FlagStatus></t:Flag><t:IsRead>true</t:IsRead></t:Message></m:Items></m:CreateItem>",
                        base64(raw)
                    ),
                );
                assert!(r.contains("ResponseClass=\"Success\""), "not put in: {r}");
            }
        }
    }

    /// The Inbox's messages with `tag` in their subject.
    fn held(&mut self, tag: &str) -> Vec<Seen> {
        let all: Vec<Seen> = match self {
            Side::Imap(c) => c
                .messages("INBOX")
                .into_iter()
                .map(|m| Seen { came: between(&m.line, "INTERNALDATE \"", "\"").unwrap_or_default(), subject: m.subject, flags: m.flags })
                .collect(),
            Side::Ews(url, auth) => {
                let r = ews(
                    url,
                    auth,
                    "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
                     <t:FieldURI FieldURI=\"item:Subject\"/><t:FieldURI FieldURI=\"message:IsRead\"/><t:FieldURI FieldURI=\"item:Flag\"/>\
                     <t:FieldURI FieldURI=\"item:DateTimeReceived\"/></t:AdditionalProperties></m:ItemShape>\
                     <m:ParentFolderIds><t:DistinguishedFolderId Id=\"inbox\"/></m:ParentFolderIds></m:FindItem>",
                );
                r.split("<t:Message>")
                    .skip(1)
                    .map(|m| {
                        let mut flags = Vec::new();
                        if between(m, "<t:IsRead>", "<").as_deref() == Some("true") {
                            flags.push("\\Seen".to_string());
                        }
                        if between(m, "<t:FlagStatus>", "<").as_deref() == Some("Flagged") {
                            flags.push("\\Flagged".to_string());
                        }
                        Seen {
                            subject: unescape(&between(m, "<t:Subject>", "</t:Subject>").unwrap_or_default()),
                            flags,
                            came: between(m, "<t:DateTimeReceived>", "<").unwrap_or_default(),
                        }
                    })
                    .collect()
            }
        };
        all.into_iter().filter(|m| m.subject.contains(tag)).collect()
    }
}

/// An EWS call: `body` in its envelope, the answer as text.
fn ews(url: &str, auth: &str, body: &str) -> String {
    let doc = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><soap:Envelope xmlns:soap=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         xmlns:t=\"http://schemas.microsoft.com/exchange/services/2006/types\" xmlns:m=\"http://schemas.microsoft.com/exchange/services/2006/messages\">\
         <soap:Header><t:RequestServerVersion Version=\"Exchange2013\"/></soap:Header><soap:Body>{body}</soap:Body></soap:Envelope>"
    );
    String::from_utf8_lossy(&http_as("POST", url, auth, "text/xml; charset=utf-8", doc.as_bytes()).body).into_owned()
}

/// Wait until the server holds exactly one message with `tag` in its subject, and it's `subject`.
fn on_server(side: &mut Side, app: &mut App, tag: &str, subject: &str) -> Seen {
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        let mut now = side.held(tag);
        if now.len() == 1 && now[0].subject == subject {
            return now.remove(0);
        }
        assert!(Instant::now() < end, "the server holds {:?}, not {subject:?} alone", now.iter().map(|m| &m.subject).collect::<Vec<_>>());
        app.settle(1);
    }
}

/// The account's Inbox here, by its role (a JMAP or Exchange server names it its own way).
fn inbox(s: &Session, id: &str) -> Option<String> {
    s.account(id).and_then(|a| a.folder(FolderRole::Inbox)).map(|f| f.path.clone())
}

/// The messages listed here with `tag` in their subject.
fn listed(app: &mut App, id: &str, folder: &str, tag: &str) -> Vec<(MessageKey, String)> {
    app.s.folder_state(id, folder).messages.iter().filter(|m| m.subject.contains(tag)).map(|m| (m.key.clone(), m.subject.clone())).collect()
}

/// Flags `FLAGS` all among `seen`'s.
fn kept(seen: &Seen, what: &str, when: &str) {
    for f in FLAGS.split_whitespace() {
        assert!(seen.flags.iter().any(|x| x.eq_ignore_ascii_case(f)), "{what}: {f} kept {when}: {:?}", seen.flags);
    }
}

/// The subject of a message changed here and put back with Undo, on the account `id` (signed
/// in) whose mailbox `side` reaches on the server.
fn edit_and_undo(mut app: App, id: &str, mut side: Side, what: &str) {
    let tag = format!("{}-{}", std::process::id(), what.replace(' ', "-"));
    let was = format!("Quarterly figures {tag}");
    let new = format!("[Filed] Quarterly figures {tag}");
    side.put(&message(&was));
    let first = on_server(&mut side, &mut app, &tag, &was);
    kept(&first, what, "as put in");

    // Here, selected.
    let end = Instant::now() + Duration::from_secs(120);
    let folder = loop {
        if let Some(f) = inbox(&app.s, id)
            && !listed(&mut app, id, &f, &tag).is_empty()
        {
            break f;
        }
        assert!(Instant::now() < end, "{was:?} didn't come");
        if let Some(f) = inbox(&app.s, id) {
            app.pool.submit(Job::SyncFolder { account: id.to_string(), folder: f });
        }
        app.settle(2);
    };
    app.s.run("folder.open", &json!({"account": id, "folder": folder})).unwrap();
    let key = app.key(id, &folder, &was);
    app.s.run("list.select", &json!({"key": key.to_id()})).unwrap();

    // Changed: shown at once, then the server's.
    app.s.run("mail.editSubject", &json!({"key": key.to_id(), "subject": new})).unwrap();
    assert_eq!(app.subject(&key), new, "shown at once");
    let after = on_server(&mut side, &mut app, &tag, &new);
    kept(&after, what, "by the change");
    assert_eq!(after.came, first.came, "{what}: the day it came kept");

    // Here: listed once, and still the one selected.
    app.pool.submit(Job::SyncFolder { account: id.to_string(), folder: folder.clone() });
    app.settle(3);
    let rows = listed(&mut app, id, &folder, &tag);
    assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), [new.as_str()], "{what}: listed once");
    let selected: Vec<String> = app.s.selection.iter().map(|k| app.subject(k)).collect();
    assert_eq!(selected, std::slice::from_ref(&new), "{what}: still selected");

    // Undo: the old one back on the server, one copy still.
    app.s.run("edit.undo", &json!({})).unwrap();
    let back = on_server(&mut side, &mut app, &tag, &was);
    kept(&back, what, "by Undo");
    assert_eq!(back.came, first.came, "{what}: the day it came kept by Undo");
    app.pool.submit(Job::SyncFolder { account: id.to_string(), folder: folder.clone() });
    app.settle(3);
    let rows = listed(&mut app, id, &folder, &tag);
    assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), [was.as_str()], "{what}: listed once after Undo");
    eprintln!("{what}: changed on the server, one copy, kept as it was; Undo put it back");
}

/// `var` split into its `n` words, or `None` (the test is skipped).
fn words(var: &str, n: usize) -> Option<Vec<String>> {
    let Ok(v) = std::env::var(var) else {
        eprintln!("{var} isn't set: skipped");
        return None;
    };
    let w: Vec<String> = v.split_whitespace().map(str::to_string).collect();
    assert_eq!(w.len(), n, "{var}: {n} words");
    Some(w)
}

/// An IMAP account (`imap user password`): the subject's change in a copy put in the message's
/// place.
fn imap_account(var: &str, what: &str) {
    let Some(w) = words(var, 3) else { return };
    let [imap, user, password] = [&w[0], &w[1], &w[2]];
    let side = Side::Imap(Imap::connect(imap, user, password));
    let mut app = App::open(&format!("subject-{}", what.replace(' ', "-")), password);
    let smtp = format!("{}:1", imap.rsplit_once(':').map_or("127.0.0.1", |p| p.0));
    let email = if user.contains('@') { user.clone() } else { format!("{user}@test.example") };
    let id = app.add_plain(imap, &smtp, json!({"email": email, "username": user, "password": password}));
    edit_and_undo(app, &id, side, what);
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_SUBJECT"]
fn real_imap_subject_on_dovecot() {
    imap_account("MAILCRAFT_REAL_SUBJECT", "IMAP on Dovecot");
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_SUBJECT_STALWART"]
fn real_imap_subject_on_stalwart() {
    imap_account("MAILCRAFT_REAL_SUBJECT_STALWART", "IMAP on Stalwart");
}

/// A JMAP account (`base login[=address] password imap`): a copy imported in its place.
#[test]
#[ignore = "needs a real JMAP server in MAILCRAFT_REAL_SUBJECT_JMAP"]
fn real_jmap_subject() {
    let Some(w) = words("MAILCRAFT_REAL_SUBJECT_JMAP", 4) else { return };
    let [base, user, password, imap] = [&w[0], &w[1], &w[2], &w[3]];
    // `login=address`, or the address alone when it's the sign-in.
    let (login, email) = user.split_once('=').unwrap_or((user, user));
    let side = Side::Imap(Imap::connect(imap, login, password));
    let mut app = App::open("subject-jmap", password);
    let id = app.add(json!({"email": email, "username": login, "password": password, "jmap": format!("{base}/jmap/session")}));
    edit_and_undo(app, &id, side, "JMAP on Stalwart");
}

/// An Exchange account (`url user password`): changed where it is.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_SUBJECT_EWS"]
fn real_ews_subject() {
    let Some(w) = words("MAILCRAFT_REAL_SUBJECT_EWS", 3) else { return };
    let [url, user, password] = [&w[0], &w[1], &w[2]];
    let side = Side::Ews(url.clone(), format!("{user}:{password}"));
    let mut app = App::open("subject-ews", password);
    let id = app.add(json!({"email": user, "username": user, "password": password, "ews": url}));
    edit_and_undo(app, &id, side, "Exchange on grommunio");
}
