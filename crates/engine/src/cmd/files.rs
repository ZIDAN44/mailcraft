//! Commands: what the system hands MailCraft as its mail app (`mailto:` links, and `.eml`,
//! `.ics` and `.vcf` files opened with it).

use mailcraft_model::Job;

use super::*;

/// Largest message file read (`.eml`).
const MAX_MESSAGE: u64 = 64 << 20;
/// Largest calendar or contacts file read (`.ics`, `.vcf`).
const MAX_PIM: u64 = 16 << 20;
/// How an Outlook message file (a compound file) begins.
const OUTLOOK_FILE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("mail.mailto", "Write to a mailto: link", "Another app › mailto: link", |s, v| {
            let link = p::req_str(v, "url")?;
            let m = mailcraft_model::mailto::parse(link).ok_or_else(|| CmdError::Params("not a mailto: link".into()))?;
            s.mailto_compose(&m)
        })
        .agents_begin(Begins::Given)
        .params(r#"{"url": "mailto:…" (RFC 6068: to, cc, bcc, subject and body; nothing is attached)}"#),
        CommandSpec::new("file.open", "Open a mail file", "Another app › Open with MailCraft", open_mail_file)
            .params(r#"{"path": string (.eml and .msg show the message; .ics adds its events to the calendar, .vcf its people to the contacts), "account"?: string, "calendar"?: string (id or name: where the events go, else the default calendar), "only"?: [int] (those events alone, by their place in it from 0, a series counted once)}"#)
            // It reads a file on this computer: asked about every time, naming it (found in the
            // sixteenth review: one that read a file could be let run without asking).
            .asks(),
        CommandSpec::new("file.addToFolder", "Add message files to a folder", "Folder pane (files dropped on a folder)", add_to_folder)
            .on_shown_folder()
            .params(r#"{"paths": [string] (.eml and Outlook .msg files), "folder"?: string (the folder open), "account"?: string}"#)
            // It reads a file on this computer: asked about every time, naming it (found in the
            // sixteenth review: one that read a file could be let run without asking).
            .asks(),
    ]
}

/// Whether a file is a message file by its name: what a folder takes when it's dropped there.
pub fn is_message_file(path: &str) -> bool {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "eml" | "msg")
}

/// Whether MailCraft opens a file itself, by its name: a message, calendar or contacts file
/// (`file.open`). Others the Finder sends it are attached to a new message (issue #96).
pub fn is_mail_file(path: &str) -> bool {
    Kind::by_name(path).is_some()
}

/// Message files put into a folder (issue #38): the open one unless another is named. The files
/// are read and filed by the network layer ([`Job::FileMessages`]); the folder shows them once
/// it's read again, and [`Session::filed`] says how many went in.
fn add_to_folder(s: &mut Session, v: &Value) -> CmdResult {
    let paths: Vec<String> = v
        .get("paths")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .take(mailcraft_model::job::MESSAGE_FILES_MAX)
                .collect()
        })
        .unwrap_or_default();
    if paths.is_empty() {
        return Err(CmdError::Params("`paths` names no files".into()));
    }
    let (account, folder) = match (p::str(v, "account"), p::str(v, "folder")) {
        (a, Some(f)) => (a.map(str::to_string).or_else(|| s.account_for("file.addToFolder").map(|x| x.config.id.clone())), f.to_string()),
        (None, None) => match &s.view {
            View::Folder { account, folder } => (Some(account.clone()), folder.clone()),
            _ => return Err(CmdError::Params("open a folder to add them to".into())),
        },
        (Some(_), None) => return Err(CmdError::Params("`folder` is required with `account`".into())),
    };
    let account = account.ok_or_else(|| CmdError::Disabled("add an account first".into()))?;
    let Some(a) = s.account(&account) else { return Err(CmdError::Params(format!("no account `{account}`"))) };
    if !a.folders.iter().any(|f| f.path == folder && f.selectable) {
        return Err(CmdError::Params(format!("no folder `{folder}` to add them to")));
    }
    s.feeds_hold_only_theirs(&account)?;
    let n = paths.len();
    s.jobs.push(Job::FileMessages { account: account.clone(), folder: folder.clone(), paths });
    Ok(json!({"account": account, "folder": folder, "files": n}))
}

/// How much of a file tells what it is ([`Kind::of`]).
const HEAD: u64 = 64;

/// What a file opened with MailCraft holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Calendar,
    Contacts,
    Message,
    /// An Outlook message file (`.msg`), read by the network layer.
    Outlook,
}

impl Kind {
    /// What `path` holds, from its first bytes (`head`): by its extension, else by its first line.
    fn of(path: &str, head: &[u8]) -> Kind {
        // An Outlook message file says so itself, whatever it was renamed to.
        if head.starts_with(&OUTLOOK_FILE) {
            return Kind::Outlook;
        }
        Kind::by_name(path).unwrap_or_else(|| Kind::sniff(head))
    }

    /// What `path` holds by its extension, if that tells.
    fn by_name(path: &str) -> Option<Kind> {
        let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "ics" | "ical" | "icalendar" | "ifb" => Some(Kind::Calendar),
            "vcf" | "vcard" => Some(Kind::Contacts),
            // Apple Mail's own message file is a message with a line before it.
            "eml" | "emlx" => Some(Kind::Message),
            "msg" => Some(Kind::Outlook),
            _ => None,
        }
    }

    /// A file with no telling extension: calendars and cards say what they are on their first
    /// line (after a byte-order mark and blank space, if any); anything else is taken for a
    /// message.
    fn sniff(head: &[u8]) -> Kind {
        let opening = String::from_utf8_lossy(head.get(..HEAD as usize).unwrap_or(head));
        let opening = opening.trim_start_matches('\u{feff}').trim_start();
        let opens_with = |tag: &str| opening.get(..tag.len()).is_some_and(|h| h.eq_ignore_ascii_case(tag));
        if opens_with("BEGIN:VCALENDAR") {
            Kind::Calendar
        } else if opens_with("BEGIN:VCARD") {
            Kind::Contacts
        } else {
            Kind::Message
        }
    }

    /// The most of such a file read (an Outlook one is read by the network layer, as a message).
    fn max(self) -> u64 {
        match self {
            Kind::Calendar | Kind::Contacts => MAX_PIM,
            Kind::Message | Kind::Outlook => MAX_MESSAGE,
        }
    }
}

/// What the calendar file at `path` holds, to ask where it goes before it's opened: `None` for
/// one of another kind, or one that can't be read (opening it says why).
pub fn calendar_file(s: &Session, path: &str) -> Option<mailcraft_model::ical::ICalendar> {
    use std::io::Read;
    let path = path.trim();
    if path.is_empty() || plain_file_size(path).ok()? > MAX_PIM {
        return None;
    }
    let mut file = open_file(path).ok()?;
    let mut head = Vec::new();
    (&mut file).take(HEAD).read_to_end(&mut head).ok()?;
    if Kind::of(path, &head) != Kind::Calendar {
        return None;
    }
    let bytes = read_more(path, file, head, MAX_PIM, || CmdError::Params(String::new())).ok()?;
    Some(mailcraft_model::ical::parse(&String::from_utf8_lossy(&bytes), i64::from(s.clock.offset)))
}

/// Open `path`: a message is answered with what to show (as `attachment.preview` answers); a
/// calendar's events and tasks and a contacts file's people are added to the account on screen.
fn open_mail_file(s: &mut Session, v: &Value) -> CmdResult {
    use std::io::Read;
    let given = p::req_str(v, "path")?;
    let path = given.trim();
    if path.is_empty() {
        return Err(CmdError::Params("`path` is required".into()));
    }
    let name = mailcraft_model::file_name(path).to_string();
    // Opened once: its first bytes say what it is, and the rest is read up to that kind's cap.
    let size = plain_file_size(path)?;
    let mut file = open_file(path)?;
    let mut head = Vec::new();
    (&mut file).take(HEAD).read_to_end(&mut head).map_err(|e| CmdError::Failed(format!("{path}: {e}")))?;
    let kind = Kind::of(path, &head);
    let too_big = || CmdError::Params(format!("{path} is too big"));
    // An Outlook message file is made a standard message by the network layer, and shown when
    // it comes ([`Session::message_file_read`]).
    if kind == Kind::Outlook {
        s.jobs.push(Job::ReadMessageFile { path: path.to_string() });
        return Ok(json!({"kind": "reading", "name": name}));
    }
    if size > kind.max() {
        return Err(too_big());
    }
    let bytes = read_more(path, file, head, kind.max(), too_big)?;
    match kind {
        Kind::Calendar => {
            let cal = mailcraft_model::ical::parse(&String::from_utf8_lossy(&bytes), i64::from(s.clock.offset));
            let only = match v.get("only") {
                None | Some(Value::Null) => None,
                Some(Value::Array(a)) if a.iter().all(Value::is_u64) => {
                    Some(a.iter().filter_map(Value::as_u64).filter_map(|n| usize::try_from(n).ok()).collect::<std::collections::HashSet<usize>>())
                }
                Some(_) => return Err(CmdError::Params("`only`: the events' numbers, from 0".into())),
            };
            let mut r = s.add_calendar_file(p::str(v, "account"), p::str(v, "calendar"), only.as_ref(), cal)?;
            r["name"] = json!(name);
            Ok(r)
        }
        Kind::Contacts => {
            let (mut added, mut skipped) = (0usize, 0usize);
            for c in mailcraft_model::vcard::parse(&String::from_utf8_lossy(&bytes)) {
                match s.create_card(None, c) {
                    Ok(_) => added += 1,
                    Err(e @ CmdError::Disabled(_)) => return Err(e),
                    Err(_) => skipped += 1,
                }
            }
            Ok(json!({"kind": "contacts", "name": name, "added": added, "skipped": skipped}))
        }
        // (An Outlook one went to the network layer above.)
        Kind::Message | Kind::Outlook => s.open_message_file(&name, &bytes),
    }
}

/// What to show of a message file: as `attachment.preview` answers.
pub(crate) fn message_preview(s: &mut Session, name: &str, bytes: &[u8]) -> CmdResult {
    let unreadable = || CmdError::Failed(format!("{name} can't be read as a message"));
    let m = mailcraft_mime::parse(bytes).ok_or_else(unreadable)?;
    // Nothing a message has: a file of something else, which parsing takes for a body.
    if m.subject.is_empty() && m.from.email.is_empty() && m.to.is_empty() && m.cc.is_empty() && m.date == 0 {
        return Err(unreadable());
    }
    // What's attached is what a message is inspected for; the pictures its text shows aren't.
    let attachments: Vec<&str> = m.attachments.iter().filter(|a| !(a.inline && a.mime.starts_with("image/"))).map(|a| a.name.as_str()).collect();
    let warning = s.sender_warning(&m.from);
    Ok(json!({
        "kind": "message", "name": name, "subject": m.subject, "from": m.from.to_string(),
        "to": mailcraft_model::addr::format_list(&m.to), "cc": mailcraft_model::addr::format_list(&m.cc),
        "date": m.date, "text": shown_text(&m), "attachments": attachments, "warning": warning,
    }))
}

/// A message's words as plain text: formatted mail without the marks its plain form has (`**`),
/// and beside a link's words, when they say something else, where it really goes.
fn shown_text(m: &mailcraft_mime::Parsed) -> String {
    if m.rich.is_empty() {
        return m.text.clone();
    }
    let mut out = String::new();
    for (i, line) in m.rich.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let mut words = String::new();
        for (n, span) in line.iter().enumerate() {
            out.push_str(&span.text);
            words.push_str(&span.text);
            // A link in several spans (a word of it bold) says where it goes once, at its end.
            if span.link.is_none() || line.get(n + 1).is_some_and(|next| next.link == span.link) {
                if span.link.is_none() {
                    words.clear();
                }
                continue;
            }
            if let Some(link) = span.link.as_deref().filter(|l| *l != words.trim()) {
                out.push_str(" <");
                out.push_str(link);
                out.push('>');
            }
            words.clear();
        }
    }
    out
}
