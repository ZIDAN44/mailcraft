//! What AI agents asked, and what came of it (issue #255), kept from one start to the next (issue
//! #553): it's looked at afterwards, when something in the mailbox looks wrong. A section for each
//! time MailCraft was open, and for the times agents read with it closed (`mailcraft-cli mcp`), in
//! [`DOC`] in the data folder. The params are there with their secrets covered (the caller's
//! doing) and without the text written in them ([`params_kept`]); nothing agents were answered is.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Its file in the data folder.
pub const DOC: &str = "agents-record.json";
/// The largest it's read at.
pub const DOC_MAX: u64 = 16 << 20;
/// How long an action is kept, in seconds: 30 days.
const KEPT_FOR: i64 = 30 * 86_400;
/// The most kept in all. Past it, what only read goes first, then what didn't run: an agent
/// asking on and on can't push out what it ran.
const KEPT: usize = 2_000;
/// The most characters kept of a tool's or command's name, of its params, and of why it failed:
/// all three are the agent's own words, or quote them.
const NAME_KEPT: usize = 80;
const PARAMS_KEPT: usize = 1_000;
const WHY_KEPT: usize = 200;
/// The params that are text written for someone: how long it is is kept, not what it says. One
/// sent encrypted would lie here in clear. And a file's bytes (`data`).
const WRITTEN: [&str; 11] = ["body", "html", "text", "note", "notes", "description", "message", "signature", "details", "code", "data"];
/// The longest value kept of any other param.
const VALUE_KEPT: usize = 200;

/// What came of an agent's request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Read; nothing changed.
    Read,
    /// The user allowed the command, and it ran.
    Allowed,
    /// The command ran without the user being asked, as they let it.
    Unasked,
    /// The user didn't allow it.
    Denied,
    /// It failed: why, as the engine said.
    Failed(String),
}

impl Outcome {
    /// For the log, which people send to others: never why it failed (it can quote mail).
    fn logged(&self) -> &'static str {
        match self {
            Outcome::Read => "read, nothing changed",
            Outcome::Allowed => "ran, allowed by the user",
            Outcome::Unasked => "ran without asking",
            Outcome::Denied => "not allowed by the user",
            Outcome::Failed(_) => "failed",
        }
    }
}

/// One thing an agent asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub at: i64,
    /// The name the agent gives itself; empty when it gave none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
    /// The tool, or the command's id.
    pub what: String,
    /// Its params, as JSON; empty when it had none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub params: String,
    pub outcome: Outcome,
}

/// The actions of one time MailCraft was open, or of the times it was closed between two.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// When MailCraft started, or the first action with it closed.
    pub started: i64,
    /// Agents read the data folder themselves, MailCraft closed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    pub lines: Vec<Line>,
}

/// The record, oldest first. Each section has a line: with nothing done by an agent, there's none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub sections: Vec<Section>,
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", text.get(..at).unwrap_or_default()),
        None => text.to_string(),
    }
}

/// An address without what it may hold that's written or secret: a web address' server alone (a
/// private calendar's or feed's has its key in the path or after it), a `mailto:` link's people
/// alone (it can have a whole message). `None`: not an address.
fn address_kept(text: &str) -> Option<String> {
    if let Some((scheme, rest)) = text.split_once("://") {
        let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
        let (server, more) = rest.split_at(end);
        return Some(format!("{scheme}://{server}{}", if more.len() > 1 { "/…" } else { more }));
    }
    let link = text.trim_start();
    let mailto = link.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("mailto:"));
    mailto.then(|| link.split_once('?').map_or_else(|| link.to_string(), |(people, _)| format!("{people}?…")))
}

/// `params` as the record has them, as JSON: the text written in them, and what's long or has
/// lines, by its length alone, and addresses by whose they are ([`address_kept`]). Empty with
/// none.
pub fn params_kept(params: &Value) -> String {
    fn kept(name: &str, value: &Value) -> Value {
        match value {
            Value::String(s) => {
                let long = s.contains('\n') || s.chars().nth(VALUE_KEPT).is_some();
                if long || (WRITTEN.contains(&name) && !s.is_empty()) {
                    let n = s.chars().count();
                    if n == 1 { "(1 character)".into() } else { format!("({n} characters)").into() }
                } else {
                    address_kept(s).map_or_else(|| value.clone(), Value::from)
                }
            }
            Value::Array(items) if name == "data" && items.len() == 1 => "(1 byte)".into(),
            Value::Array(items) if name == "data" => format!("({} bytes)", items.len()).into(),
            Value::Array(items) => items.iter().map(|v| kept(name, v)).collect(),
            Value::Object(fields) => fields.iter().map(|(name, v)| (name.clone(), kept(name, v))).collect(),
            other => other.clone(),
        }
    }
    match params {
        Value::Null => String::new(),
        Value::Object(o) if o.is_empty() => String::new(),
        p => serde_json::to_string(&kept("", p)).unwrap_or_default(),
    }
}

impl Record {
    /// Note what an agent asked in the section `started` (with MailCraft `closed`, the last one
    /// when that's of such times too), and a line in the log. `known`: `what` is one of
    /// MailCraft's tools or commands, not the agent's own words, which the log doesn't have.
    pub fn note(&mut self, (started, closed): (i64, bool), mut line: Line, known: bool) {
        log::info!("AI agents: {}: {}", if known { line.what.as_str() } else { "(no such command)" }, line.outcome.logged());
        line.agent = cut(&line.agent, NAME_KEPT);
        line.what = cut(&line.what, NAME_KEPT);
        line.params = cut(&line.params, PARAMS_KEPT);
        if let Outcome::Failed(why) = &mut line.outcome {
            *why = cut(why, WHY_KEPT);
        }
        let now = line.at;
        match self.sections.last_mut().filter(|s| s.closed == closed && (closed || s.started == started)) {
            Some(s) => s.lines.push(line),
            None => self.sections.push(Section { started, closed, lines: vec![line] }),
        }
        self.trim(now);
    }

    /// How many actions it has.
    pub fn count(&self) -> usize {
        self.sections.iter().map(|s| s.lines.len()).sum()
    }

    /// Leave out what's older than [`KEPT_FOR`] at `now`, and past [`KEPT`] the oldest that only
    /// read, then the oldest that didn't run, then the oldest of the rest.
    pub fn trim(&mut self, now: i64) {
        let since = now.saturating_sub(KEPT_FOR);
        self.sections.iter_mut().for_each(|s| s.lines.retain(|l| l.at >= since));
        let mut over = self.count().saturating_sub(KEPT);
        // A read that failed is a failure as a command's is: which of the two isn't kept.
        let rank = |o: &Outcome| match o {
            Outcome::Read => 0,
            Outcome::Failed(_) | Outcome::Denied => 1,
            Outcome::Allowed | Outcome::Unasked => 2,
        };
        for round in 0..3 {
            for s in &mut self.sections {
                s.lines.retain(|l| {
                    let goes = over > 0 && rank(&l.outcome) == round;
                    over -= usize::from(goes);
                    !goes
                });
            }
        }
        self.sections.retain(|s| !s.lines.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(at: i64, what: &str, outcome: Outcome) -> Line {
        Line { at, agent: String::new(), what: what.into(), params: String::new(), outcome }
    }
    fn names(r: &Record) -> Vec<Vec<&str>> {
        r.sections.iter().map(|s| s.lines.iter().map(|l| l.what.as_str()).collect()).collect()
    }

    /// A section for each start, one for the times between when it was closed; none for a start
    /// no agent did anything in; and all of it back as it was written.
    #[test]
    fn a_section_for_each_time_mailcraft_was_open() {
        let mut r = Record::default();
        r.note((100, false), line(110, "inspect", Outcome::Read), true);
        r.note((100, false), line(120, "mail.sync", Outcome::Allowed), true);
        r.note((200, true), line(200, "list_messages", Outcome::Read), true);
        r.note((210, true), line(210, "search_mail", Outcome::Read), true);
        r.note((300, false), line(310, "mail.delete", Outcome::Denied), true);
        r.note((400, false), line(410, "mail.flag", Outcome::Failed("no".into())), true);
        assert_eq!(names(&r), [vec!["inspect", "mail.sync"], vec!["list_messages", "search_mail"], vec!["mail.delete"], vec!["mail.flag"]]);
        assert_eq!(r.sections.iter().map(|s| (s.started, s.closed)).collect::<Vec<_>>(), [(100, false), (200, true), (300, false), (400, false)]);
        let back: Record = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }

    /// Old actions go, and their sections with them; an agent reading on and on pushes out what
    /// was read, never what ran.
    #[test]
    fn it_stays_small_and_keeps_what_ran() {
        let mut r = Record::default();
        r.note((0, false), line(1, "mail.sync", Outcome::Allowed), true);
        let day = 86_400;
        r.note((31 * day, false), line(31 * day, "mail.delete", Outcome::Allowed), true);
        assert_eq!(names(&r), [vec!["mail.delete"]]);
        for n in 0..3_000 {
            r.note((32 * day, false), line(32 * day + n, "list_messages", Outcome::Read), true);
        }
        assert_eq!(r.count(), KEPT);
        assert_eq!(names(&r)[0], ["mail.delete"]);
        // Nor does one whose reads all fail, or whose commands aren't allowed.
        for n in 0..3_000 {
            let outcome = if n % 2 == 0 { Outcome::Failed("no".into()) } else { Outcome::Denied };
            r.note((32 * day, false), line(32 * day + 3_000 + n, "read_message", outcome), true);
        }
        assert_eq!((r.count(), names(&r)[0].clone()), (KEPT, vec!["mail.delete"]));
        // All of them run: the oldest go.
        for n in 0..3_000 {
            r.note((32 * day, false), line(33 * day + n, "mail.flag", Outcome::Unasked), true);
        }
        assert_eq!(names(&r), [vec!["mail.flag"; KEPT]]);
        assert_eq!(r.sections[0].lines.last().unwrap().at, 33 * day + 2_999);
    }

    /// Whom and what a command was about is kept; what was written, or is long, by its length.
    #[test]
    fn what_was_written_isnt_kept() {
        let given = serde_json::json!({"to": "zoe@example.org", "body": "meet at nine", "rule": {"notes": ["ab"], "value": "a\nb"}, "query": "é".repeat(300), "keys": ["a"]});
        let kept: Value = serde_json::from_str(&params_kept(&given)).unwrap();
        let want = serde_json::json!({"to": "zoe@example.org", "body": "(12 characters)", "rule": {"notes": ["(2 characters)"], "value": "(3 characters)"}, "query": "(300 characters)", "keys": ["a"]});
        assert_eq!(kept, want);
        assert_eq!((params_kept(&serde_json::json!({})), params_kept(&Value::Null)), (String::new(), String::new()));
    }

    /// Nor is what an address holds: a `mailto:` link's message, a private calendar's key; nor a
    /// file's bytes.
    #[test]
    fn addresses_are_kept_by_whose_they_are() {
        let of = |v: Value| serde_json::from_str::<Value>(&params_kept(&v)).unwrap();
        for (given, want) in [
            ("mailto:a@b.example?body=meet%20at%20nine", "mailto:a@b.example?…"),
            ("MAILTO:a@b.example", "MAILTO:a@b.example"),
            ("https://calendar.example/private-1234/basic.ics", "https://calendar.example/…"),
            ("webcal://calendar.example?key=1234", "webcal://calendar.example/…"),
            ("https://calendar.example/", "https://calendar.example/"),
            ("INBOX/Work", "INBOX/Work"),
        ] {
            assert_eq!(of(serde_json::json!({"url": given})), serde_json::json!({"url": want}));
        }
        assert_eq!(of(serde_json::json!({"name": "a.txt", "data": [115, 101]})), serde_json::json!({"name": "a.txt", "data": "(2 bytes)"}));
        assert_eq!(of(serde_json::json!({"data": [115], "body": "s"})), serde_json::json!({"data": "(1 byte)", "body": "(1 character)"}));
        assert_eq!(of(serde_json::json!({"data": "c2U="})), serde_json::json!({"data": "(4 characters)"}));
    }

    #[test]
    fn an_agents_words_are_cut() {
        let mut r = Record::default();
        let long = "é".repeat(5_000);
        r.note((0, false), Line { at: 1, agent: long.clone(), what: long.clone(), params: long.clone(), outcome: Outcome::Failed(long) }, false);
        let l = &r.sections[0].lines[0];
        assert_eq!((l.agent.chars().count(), l.what.chars().count(), l.params.chars().count()), (NAME_KEPT + 1, NAME_KEPT + 1, PARAMS_KEPT + 1));
        assert!(matches!(&l.outcome, Outcome::Failed(w) if w.chars().count() == WHY_KEPT + 1));
    }
}
