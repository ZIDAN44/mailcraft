//! What AI agents' tools take on a big mailbox, and on the messages that take the longest to read
//! (issue #255): on the window's own thread, a frame it doesn't draw, and on the agents' lane.
//! Ignored tests, run by hand:
//!
//! ```text
//! cargo test -p mailcraft-engine --release --lib bench::agents -- --ignored --nocapture --test-threads 1
//! ```
//!
//! The made-up mailbox of the search tests ([`crate::sample::big`], 50,000 messages), before it's
//! indexed and after; one made before in the folder `MC_SCRATCH` names is used again.

use std::time::Instant;

use serde_json::{Value, json};

use crate::Session;
use crate::agents::AgentReading;
use crate::model::MessageKey;
use crate::model::dates::Clock;
use crate::sample::big;
use crate::store::Store;

const NOW: i64 = 1_800_000_000;

/// `tool` asked as an agent asks it: how long the session's own thread was held (as it began, and
/// for its answer), and how long it was read for elsewhere.
fn read(s: &mut Session, what: &str, tool: &str, args: Value) -> Value {
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let begun = s.agent_read_begin(tool, &args);
    let mut here = ms(t);
    let mut aside = 0.0;
    let r = match begun {
        AgentReading::Read(r) => r,
        AgentReading::Work(work) => {
            let t = Instant::now();
            let worked = std::thread::scope(|l| l.spawn(|| work.run(&|| true)).join()).unwrap();
            aside = ms(t);
            let t = Instant::now();
            let r = s.agent_read_end(worked);
            here = here.max(ms(t));
            r
        }
    };
    let r = r.unwrap_or_else(|e| json!({"error": e}));
    let counts: Vec<String> = ["found", "textsRead", "textsNotRead"].iter().filter_map(|k| r.get(k).map(|v| format!("{k} {v}"))).collect();
    println!("{what}: the window {here:.1} ms, aside {aside:.1} ms; {} ({} characters)", counts.join(", "), r.to_string().len());
    r
}

/// The mailbox's store, made unless it was before.
fn mailbox() -> Store {
    let store = match std::env::var("MC_SCRATCH") {
        Ok(dir) => {
            let dir = std::path::PathBuf::from(dir);
            Store::open_packed(dir.join("root"), dir.join("files")).unwrap()
        }
        Err(_) => Store::memory(),
    };
    if store.load_folders(big::ACCOUNT).unwrap().is_empty() {
        big::generate(&store, NOW, big::Shape::default()).unwrap();
    }
    store
}

fn searches(s: &mut Session, when: &str) {
    println!("-- {when}");
    let phrase = format!("\"{}\"", big::PHRASE);
    for (what, q) in [
        ("a rare word", big::RARE),
        ("a common phrase", phrase.as_str()),
        ("a far word", big::FAR),
        ("no such word", "zzzzqqq"),
        ("is:unread", "is:unread"),
    ] {
        read(s, what, "search_mail", json!({"query": q}));
        read(s, &format!("{what}, the second page"), "search_mail", json!({"query": q, "offset": 50}));
    }
    read(s, "from one folder", "search_mail", json!({"query": big::RARE, "account": big::ACCOUNT, "folder": "Folder 07"}));
}

/// Messages that take long to read: a big file, HTML of many tables, deep HTML, a long text.
fn heavy() -> Vec<(&'static str, String)> {
    let html = |body: String| format!("Subject: Heavy\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{body}");
    let file = "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVphYmNkZWZnaGlqa2xtbm9wcXJzdHV2d3h5ejAxMjM0\r\n".repeat(34 * 1024 * 1024 / 78);
    vec![
        (
            "a 25 MB file",
            format!(
                "Subject: File\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nhi\r\n--b\r\nContent-Type: application/zip; name=\"a.zip\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{file}--b--\r\n"
            ),
        ),
        (
            "2 MB of table rows",
            html(format!(
                "<table>{}</table>",
                "<tr><td style=\"padding:4px;color:#333\"><b>Item</b></td><td><a href=\"https://shop.example/1\">Link</a></td></tr>".repeat(18_000)
            )),
        ),
        ("2 MB of styled paragraphs", html("<p style=\"font-size:14px;font-family:Arial\">Some <i>words</i> here</p>".repeat(27_000))),
        ("nested tables", html(format!("{}x{}", "<table><tr><td>".repeat(400), "</td></tr></table>".repeat(400)).repeat(100))),
        ("2 MB of plain text", format!("Subject: Long\r\n\r\n{}", "words in a line of text\r\n".repeat(80_000))),
    ]
}

#[test]
#[ignore = "a measurement"]
fn searching() {
    let store = mailbox();
    let open = || Session::open(Some(store.clone()), Clock::new(NOW, 0));
    if crate::store::search::Reader::open(&store, big::ACCOUNT).unwrap().is_none() {
        searches(&mut open(), "not indexed");
        big::index(&store, big::ACCOUNT).unwrap();
    }
    let mut s = open();
    searches(&mut s, "indexed");
    println!("-- other tools");
    read(&mut s, "list_messages, first", "list_messages", json!({"limit": 200}));
    s.folder_state(big::ACCOUNT, "INBOX");
    read(&mut s, "list_messages", "list_messages", json!({"limit": 200}));
    read(&mut s, "find_people", "find_people", json!({"query": "a"}));
    let from = s.folder_state(big::ACCOUNT, "INBOX").messages.first().map(|m| m.from.email.clone()).unwrap();
    let r = read(&mut s, "everything_with", "everything_with", json!({"email": from}));
    println!("   ({} messages)", r["messages"]);
}

#[test]
#[ignore = "a measurement"]
fn heavy_messages() {
    let store = Store::memory();
    big::generate(&store, NOW, big::Shape { folders: 2, messages: 100, inbox: 50 }).unwrap();
    let mut s = Session::open(Some(store.clone()), Clock::new(NOW, 0));
    let keys: Vec<String> = s.folder_state(big::ACCOUNT, "INBOX").messages.iter().take(20).map(|m| m.key.to_id()).collect();
    for (what, raw) in heavy() {
        for k in &keys {
            store.write_body(&MessageKey::from_id(k).unwrap(), raw.as_bytes()).unwrap();
        }
        read(&mut s, &format!("one message: {what}"), "read_message", json!({"key": keys[0]}));
        read(&mut s, &format!("twenty messages: {what}"), "read_messages", json!({"keys": keys}));
    }
}
