//! Every message downloaded ahead (#448), through a real server on this computer (never a real
//! account): more than one sync takes, a few past the size limit, one arriving meanwhile, and
//! MailCraft closed in the middle. Run by hand, one server at a time:
//!
//! ```text
//! MAILCRAFT_REAL_OFFLINE="imap 127.0.0.1:31143 kim pw" \
//!   cargo test -p mailcraft-cli --test real_folding real_every_message -- --ignored --nocapture
//! ```
//!
//! The kind (`imap`, or `jmap=<session address>` or `ews=<address>` for the account's own), the
//! server's IMAP address (the mail is put there over it), a user and its password. The user's
//! Inbox is emptied first. `servers.md` in the issues skill has Dovecot, Stalwart (with
//! `jmap-rewrite.py`) and grommunio.

use std::sync::Mutex;
use std::time::Instant;

use mailcraft_engine::model::{Event, SyncProgress, SyncStatus};
use serde_json::json;

use super::servers::{App, Imap};

/// More than a sync takes (a thousand), by enough for a second batch.
const SMALL: usize = 1250;

fn message(n: usize, size: usize) -> Vec<u8> {
    format!(
        "From: Ana <ana@x.example>\r\nTo: kim@test.example\r\nSubject: Offline {n}\r\nDate: {} Nov 2020 {:02}:{:02}:{:02} +0000\r\n\
         Message-ID: <offline-{n}.{}@x.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThis is number {n}.\r\n{}\r\n",
        1 + n / 86_400,
        n / 3600 % 24,
        n / 60 % 60,
        n % 60,
        std::process::id(),
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\r\n".repeat(size / 66)
    )
    .into_bytes()
}

/// How far the Inbox's sync had come, as Activity says it (#454): the latest said.
static PROGRESS: Mutex<Option<SyncProgress>> = Mutex::new(None);

/// Each event as it comes, so a sync that ends between two looks still has its progress seen.
fn watch(e: &Event) {
    if let Event::Status { status: SyncStatus::Syncing { folder, progress: Some(p), .. }, .. } = e
        && folder == "INBOX"
    {
        assert!(p.downloaded <= p.ahead && p.ahead <= p.listed, "{p:?}");
        *PROGRESS.lock().unwrap() = Some(*p);
    }
}

/// How many of the Inbox's messages are listed and how many downloaded, each downloaded one
/// checked to be the message its row says.
fn here(app: &App, id: &str) -> (usize, usize) {
    let store = mailcraft_engine::store::Store::open(&app.dir).unwrap();
    let f = store.load_folder(id, "INBOX").unwrap();
    let mut downloaded = 0;
    for m in &f.messages {
        let Some(raw) = store.read_body(&m.key) else { continue };
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains(&format!("Subject: {}\r\n", m.subject)), "{:?} opens another message", m.subject);
        downloaded += 1;
    }
    (f.messages.len(), downloaded)
}

#[test]
#[ignore = "needs a real server in MAILCRAFT_REAL_OFFLINE"]
fn real_every_message_comes_offline() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_OFFLINE") else {
        eprintln!("MAILCRAFT_REAL_OFFLINE isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [kind, imap, user, password] = p[..] else { panic!("kind, IMAP address, user, password: {v:?}") };
    let mut server = Imap::connect(imap, user, password);
    server.cmd("SELECT INBOX");
    server.try_cmd("STORE 1:* +FLAGS.SILENT (\\Deleted)");
    server.cmd("EXPUNGE");
    let began = Instant::now();
    for n in 1..=SMALL {
        server.append("INBOX", "\\Seen", &message(n, 0));
    }
    // Two past the 2 MB limit, the newest.
    for n in SMALL + 1..=SMALL + 2 {
        server.append("INBOX", "\\Seen", &message(n, 3 << 20));
    }
    eprintln!("{} messages put there in {:?}", SMALL + 2, began.elapsed());

    let mut app = App::open("offline-all", password);
    let email = if user.contains('@') { user.to_string() } else { format!("{user}@test.example") };
    app.s.run("account.keepMail", &json!({"messages": 0, "offline": "all"})).unwrap();
    app.s.run("account.offlineSizeLimit", &json!({"mb": 2})).unwrap();
    let more = json!({"email": email, "username": user, "password": password});
    let id = match kind.split_once('=') {
        Some((api, at)) => app.add(json!({"email": email, "username": user, "password": password, api: at})),
        None => app.add_plain(imap, &format!("{}:1", imap.rsplit_once(':').unwrap().0), more),
    };
    // Closed with the first batch part way, opened again: it goes on, nothing mixed up.
    let began = Instant::now();
    let mut first = None;
    while here(&app, &id).1 < 150 {
        assert!(began.elapsed().as_secs() < 300, "the first hundreds: {:?}", here(&app, &id));
        app.settle(1);
        first = first.or((here(&app, &id).0 > 0).then(|| began.elapsed()));
    }
    eprintln!("the list shown after {first:?}, {:?} when closed, {:?}", here(&app, &id), began.elapsed());
    app.close();
    app.reopen();
    app.watch = watch;
    app.s.run("account.keepMail", &json!({"messages": 0, "offline": "all"})).unwrap();
    app.s.run("account.offlineSizeLimit", &json!({"mb": 2})).unwrap();
    server.append("INBOX", "", &message(SMALL + 3, 0));
    let mut said = Instant::now();
    while here(&app, &id) != (SMALL + 3, SMALL + 1) {
        assert!(began.elapsed().as_secs() < 900, "all of them: {:?}", here(&app, &id));
        if said.elapsed().as_secs() >= 10 {
            said = Instant::now();
            eprintln!("{:?} after {:?}", here(&app, &id), began.elapsed());
        }
        app.settle(2);
    }
    eprintln!("every message here after {:?}, the two past the limit left", began.elapsed());
    let p = PROGRESS.lock().unwrap().expect("how far the Inbox's sync had come, said as it went");
    eprintln!("the last progress seen: {p:?}");
    assert!(p.total >= 1000 && p.downloaded > 150, "{p:?}");
}
