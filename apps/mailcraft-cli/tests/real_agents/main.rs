//! An AI agent's commands on mail of a folder the window doesn't show, through real servers and
//! the tests' own Exchange and Microsoft 365 ones, on this computer (never a real account), run by
//! hand:
//!
//! ```text
//! bash .claude/skills/mailcraft-issues/reference/setup/dovecot.sh
//! bash .claude/skills/mailcraft-issues/reference/setup/grommunio.sh <password>
//! MAILCRAFT_FAKE_COUNT=9 cargo test -p mailcraft-net serve_ews_for_the_app -- --ignored     (left running)
//! MAILCRAFT_FAKE_COUNT=9 cargo test -p mailcraft-net serve_graph_for_the_app -- --ignored   (left running)
//! MAILCRAFT_REAL_AGENTS_IMAP="127.0.0.1:31143 agents pw" \
//! MAILCRAFT_REAL_AGENTS_GROMMUNIO="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//! MAILCRAFT_REAL_AGENTS_EWS='http://127.0.0.1:8085/EWS/Exchange.asmx CONTOSO\riley pw' \
//! MAILCRAFT_REAL_AGENTS_GRAPH="http://127.0.0.1:8086/v1.0 riley@contoso.example test-token" \
//!   cargo test -p mailcraft-cli --test real_agents -- --ignored --nocapture
//! ```
//!
//! Each command is run as an agent's once allowed (`agent_keys_ready`, then `run_for_agent`) with
//! the Inbox open; another MailCraft with a data folder of its own then says what the server holds.
//! The servers the tests make serve each run a mailbox that must be new: start them again. In Git
//! Bash, `export MSYS2_ENV_CONV_EXCL='*'` first, or the user name's `\` becomes a `/`.

#[path = "../support/servers.rs"]
mod servers;

use mailcraft_engine::model::{Event, FolderRole, SyncStatus};
use serde_json::{Value, json};
use servers::{App, Imap, base64, http_as};

/// The folder the window doesn't show, with "Message 1" to "Message 9" in it.
const ELSEWHERE: &str = "Afgehandeld";
const MESSAGES: usize = 9;

/// The settings in `name`: an address, a user and a password.
fn settings(name: &str) -> Option<[String; 3]> {
    let Ok(v) = std::env::var(name) else {
        eprintln!("{name} isn't set: skipped");
        return None;
    };
    let mut parts = v.split_whitespace().map(str::to_string);
    Some([(); 3].map(|()| parts.next().unwrap_or_else(|| panic!("{name}: \"<address> <user> <password>\""))))
}

fn raw(n: usize) -> Vec<u8> {
    format!(
        "From: Zoe Park <zoe@contoso.example>\r\nTo: riley@contoso.example\r\nSubject: Message {n}\r\nDate: Mon, 30 Nov 2026 09:0{n}:00 +0000\r\n\
         Message-ID: <old{n}@x>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nOld body {n}.\r\n"
    )
    .into_bytes()
}

/// A MailCraft with `account` added, every folder of it listed.
fn opened(tag: &str, password: &str, account: &Value) -> (App, String) {
    let mut app = App::open(tag, password);
    app.watch = |e| {
        if let Event::Status { status, .. } = e
            && !status.is_online()
        {
            eprintln!("{e:?}");
        }
    };
    let id = app.add(account.clone());
    app.pump(20, "the account's first sync", |_, e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    // Each folder listed when opened.
    let folders: Vec<String> = app.s.account(&id).unwrap().folders.iter().filter(|f| f.selectable).map(|f| f.path.clone()).collect();
    for f in folders {
        app.s.run("folder.open", &json!({"account": id, "folder": f})).unwrap();
        app.settle(1);
    }
    (app, id)
}

/// The messages of folder `folder` with their subject, whether they're read and flagged, and
/// their categories.
fn held(app: &mut App, id: &str, folder: &str) -> Vec<(String, bool, bool, usize)> {
    let mut all: Vec<_> = app
        .s
        .folder_state(id, folder)
        .messages
        .iter()
        .filter(|m| m.subject.starts_with("Message ") && !m.flags.deleted)
        .map(|m| (m.subject.clone(), m.flags.seen, m.flags.flagged, m.flags.keywords.len()))
        .collect();
    all.sort();
    all
}

fn by_role(app: &App, id: &str, role: FolderRole) -> String {
    app.s.account(id).and_then(|a| a.folder(role)).map(|f| f.path.clone()).unwrap_or_else(|| panic!("no {role:?}"))
}

/// Every command that takes `keys` of any folder, each on a message of its own in [`ELSEWHERE`],
/// and what the server holds after.
fn story(what: &str, password: &str, account: &Value) {
    let (mut app, id) = opened(&format!("agents-{what}"), password, account);
    let inbox = by_role(&app, &id, FolderRole::Inbox);
    app.s.run("options.agents", &json!({"on": true})).unwrap();
    app.s.run("category.create", &json!({"name": "Clients"})).unwrap();
    app.s.run("folder.open", &json!({"account": id, "folder": inbox})).unwrap();
    app.settle(1);
    let put_in = held(&mut app, &id, ELSEWHERE);
    assert_eq!(put_in.len(), MESSAGES, "{what}: put in");
    let view = app.s.view.clone();
    let mut run = |command: &str, n: usize, more: Value| {
        let mut params = more;
        params["keys"] = json!([app.key(&id, ELSEWHERE, &format!("Message {n}")).to_id()]);
        app.s.agent_keys_ready(command, &params).unwrap_or_else(|e| panic!("{what}: {command}: {e}"));
        app.s.run_for_agent(command, &params).unwrap_or_else(|e| panic!("{what}: {command}: {e}"));
        assert_eq!(app.s.view, view, "{what}: {command} left the window where it was");
        app.settle(2);
    };
    run("mail.markUnread", 1, json!({}));
    run("mail.markRead", 2, json!({}));
    run("mail.toggleRead", 9, json!({}));
    run("mail.flag", 3, json!({"on": true}));
    run("mail.categorize", 3, json!({"category": "Clients"}));
    run("mail.copy", 4, json!({"folder": inbox}));
    run("mail.move", 5, json!({"folder": inbox}));
    run("mail.archive", 6, json!({}));
    run("mail.junk", 7, json!({}));
    run("mail.delete", 8, json!({}));
    app.settle(5);

    let (mut other, theirs) = opened(&format!("agents-{what}-after"), password, account);
    let left = held(&mut other, &theirs, ELSEWHERE);
    eprintln!("{what}: {ELSEWHERE} {left:?}");
    let names =
        |all: &[(String, bool, bool, usize)]| all.iter().map(|m| m.0.trim_start_matches("Message ").to_string()).collect::<Vec<_>>().join(" ");
    assert_eq!(names(&left), "1 2 3 4 9", "{what}: left in the folder");
    assert!(!left[0].1 && left[1].1 && left[4].1 != put_in[8].1, "{what}: read or not: {left:?}");
    assert!(left[2].2 && left[2].3 == 1, "{what}: flagged, in a category: {left:?}");
    assert!(!left[4].2 && left[4].3 == 0 && left[3].1 == put_in[3].1, "{what}: the others as they were: {left:?}");
    for (role, there) in [(FolderRole::Inbox, "4 5"), (FolderRole::Archive, "6"), (FolderRole::Junk, "7"), (FolderRole::Trash, "8")] {
        let folder = by_role(&other, &theirs, role);
        assert_eq!(names(&held(&mut other, &theirs, &folder)), there, "{what}: {folder}");
    }
}

#[test]
#[ignore = "needs a Dovecot"]
fn real_agents_keys_elsewhere_over_imap() {
    let Some([server, user, password]) = settings("MAILCRAFT_REAL_AGENTS_IMAP") else { return };
    let user = format!("{user}{}", std::process::id());
    let mut c = Imap::connect(&server, &user, &password);
    for folder in [ELSEWHERE, "Archive", "Junk"] {
        c.try_cmd(&format!("CREATE {folder}"));
    }
    for n in 1..=MESSAGES {
        c.append(ELSEWHERE, "", &raw(n));
    }
    let (host, port) = server.rsplit_once(':').unwrap();
    let port: u16 = port.parse().unwrap();
    let account = json!({"email": format!("{user}@test.example"), "username": user, "password": password, "imapHost": host, "imapPort": port,
                         "imapSecurity": "none", "smtpHost": host, "smtpPort": port, "smtpSecurity": "none"});
    story("imap", &password, &account);
}

/// On grommunio: the folder and its messages made over EWS first.
#[test]
#[ignore = "needs a grommunio"]
fn real_agents_keys_elsewhere_on_grommunio() {
    let Some([url, user, password]) = settings("MAILCRAFT_REAL_AGENTS_GROMMUNIO") else { return };
    let ask = |body: String| {
        let doc = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><soap:Envelope xmlns:soap=\"http://schemas.xmlsoap.org/soap/envelope/\" \
             xmlns:t=\"http://schemas.microsoft.com/exchange/services/2006/types\" xmlns:m=\"http://schemas.microsoft.com/exchange/services/2006/messages\">\
             <soap:Header><t:RequestServerVersion Version=\"Exchange2013\"/></soap:Header><soap:Body>{body}</soap:Body></soap:Envelope>"
        );
        let r = http_as("POST", &url, &format!("{user}:{password}"), "text/xml; charset=utf-8", doc.as_bytes()).text();
        assert!(r.contains("ResponseClass=\"Success\""), "refused: {r}");
        r
    };
    let made = ask(format!(
        "<m:CreateFolder><m:ParentFolderId><t:DistinguishedFolderId Id=\"msgfolderroot\"/></m:ParentFolderId>\
         <m:Folders><t:Folder><t:FolderClass>IPF.Note</t:FolderClass><t:DisplayName>{ELSEWHERE}</t:DisplayName></t:Folder></m:Folders></m:CreateFolder>"
    ));
    let folder = servers::between(&made, "FolderId Id=\"", "\"").unwrap();
    for n in 1..=MESSAGES {
        ask(format!(
            "<m:CreateItem MessageDisposition=\"SaveOnly\"><m:SavedItemFolderId><t:FolderId Id=\"{folder}\"/></m:SavedItemFolderId>\
             <m:Items><t:Message><t:MimeContent CharacterSet=\"UTF-8\">{}</t:MimeContent><t:IsRead>false</t:IsRead></t:Message></m:Items></m:CreateItem>",
            base64(&raw(n))
        ));
    }
    story("grommunio", &password, &json!({"email": user, "username": user, "password": password, "ews": url}));
}

#[test]
#[ignore = "needs the tests' Exchange server"]
fn real_agents_keys_elsewhere_on_exchange() {
    let Some([url, user, password]) = settings("MAILCRAFT_REAL_AGENTS_EWS") else { return };
    story("ews", &password, &json!({"email": "riley@contoso.example", "username": user, "password": password, "ews": url}));
}

#[test]
#[ignore = "needs the tests' Microsoft 365 server"]
fn real_agents_keys_elsewhere_on_microsoft_365() {
    let Some([url, user, token]) = settings("MAILCRAFT_REAL_AGENTS_GRAPH") else { return };
    story("graph", &token, &json!({"email": user, "password": token, "graph": url}));
}
