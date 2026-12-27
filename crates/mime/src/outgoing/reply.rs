//! A reply or forward of a received message: its subject, recipients and threading, and the
//! original quoted under the text the way Outlook lays it out, its labels and date in the language
//! the reply is written in.

use mailcraft_model::EmailAddress;
use mailcraft_model::dates::{Clock, full_time};
use serde::{Deserialize, Serialize};

use crate::{Draft, Parsed, layout, rich};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReplyMode {
    Reply,
    ReplyAll,
    Forward,
}

fn prefixed(prefix: &str, subject: &str) -> String {
    let base = mailcraft_model::thread::without_prefixes(subject);
    let already = subject.trim().to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase());
    if already { subject.trim().to_string() } else { format!("{prefix} {base}") }
}

/// The words over the original in a reply or forward, in the language it's written in (Outlook
/// writes them in the user's: `Von:`, `Gesendet:`… in German). The window gives them; English
/// here, for the CLI and tests. What reads a quote back knows every language's
/// ([`mailcraft_model::messages::quoted`]).
#[derive(Clone, Debug)]
pub struct QuoteWords {
    pub from: String,
    pub sent: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    /// The Sent line's date as the language writes it, from MailCraft's own ([`full_time`]:
    /// `Wed 2026-10-14 12:00`).
    pub date: fn(&str) -> String,
    /// The one line over the original (`On {date}, {name} wrote:`), when a reply has that in
    /// place of the others (issue #575).
    pub wrote: String,
    /// The original goes under that one line.
    pub one_line: bool,
    /// The original is quoted: a line at its left ([`crate::rich::cited`], issue #572).
    pub quoted: bool,
}

/// [`QuoteWords::wrote`] in English.
pub const WROTE: &str = "On {date}, {name} wrote:";

fn same(s: &str) -> String {
    s.to_string()
}

impl Default for QuoteWords {
    fn default() -> Self {
        let s = |x: &str| x.to_string();
        QuoteWords {
            from: s("From:"),
            sent: s("Sent:"),
            to: s("To:"),
            cc: s("Cc:"),
            subject: s("Subject:"),
            date: same,
            wrote: s(WROTE),
            one_line: false,
            quoted: false,
        }
    }
}

/// A label as written: on one line (a translation with a line break in it would split the
/// header), English's where nothing is left of it.
fn label<'a>(given: &'a str, english: &'a str) -> &'a str {
    let one = given.lines().next().unwrap_or("").trim();
    if one.is_empty() { english } else { one }
}

/// A letter of a script written from the right (Hebrew, Arabic and their neighbours).
fn right_to_left(c: char) -> bool {
    matches!(u32::from(c), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}

/// The original under a reply or forward, the way Outlook lays it out: a rule, then who sent it
/// to whom and when (labels in bold, in `words`' language), or the one line asked for, then
/// (`body`) the original with its own formatting.
fn quoted_original(p: &Parsed, clock: &Clock, words: &QuoteWords, body: bool) -> (String, rich::Styles) {
    let sent = (words.date)(&full_time(p.date, clock));
    // The rule: an empty paragraph drawn as a line.
    let mut text = String::new();
    let mut styles = rich::Styles::plain("");
    if let Some(first) = styles.paras.first_mut() {
        first.rule = true;
    }
    if words.one_line {
        let name = if p.from.name.trim().is_empty() { &p.from.email } else { &p.from.name };
        let line = format!("\n{}", label(&words.wrote, WROTE).replace("{date}", &sent).replace("{name}", name.trim()));
        rich::append(&mut text, &mut styles, &line, &rich::Styles::plain(&line));
    } else {
        labelled(p, sent, words, &mut text, &mut styles);
    }
    if body {
        let (orig, mut ost) = quoted_body(p);
        ost.set_quoted(words.quoted);
        rich::append(&mut text, &mut styles, "\n\n", &rich::Styles::plain("\n\n"));
        rich::append(&mut text, &mut styles, &orig, &ost);
    }
    (text, styles)
}

/// Who sent it to whom and when, a line each, its label in bold.
fn labelled(p: &Parsed, sent: String, words: &QuoteWords, text: &mut String, styles: &mut rich::Styles) {
    let mut lines: Vec<(&str, String)> = vec![(label(&words.from, "From:"), p.from.to_string()), (label(&words.sent, "Sent:"), sent)];
    if !p.to.is_empty() {
        lines.push((label(&words.to, "To:"), mailcraft_model::addr::format_list(&p.to)));
    }
    if !p.cc.is_empty() {
        lines.push((label(&words.cc, "Cc:"), mailcraft_model::addr::format_list(&p.cc)));
    }
    lines.push((label(&words.subject, "Subject:"), p.subject.clone()));
    let bold = rich::Style { bold: true, ..Default::default() };
    for (label, value) in lines {
        // A line with its label in Hebrew or Arabic reads from the right: a left-to-right mark
        // after its value keeps an address's closing `>` (a subject's `)`) at the value's end,
        // where it was turned round and put at the line's far left (`<Zoe <zoe@x.example`).
        let end = if label.chars().any(right_to_left) && !value.is_empty() { "\u{200e}" } else { "" };
        let line = format!("\n{label} {value}{end}");
        let mut st = rich::Styles::plain(&line);
        st.restyle(&line, 1..1 + label.chars().count(), |_| bold.clone());
        rich::append(text, styles, &line, &st);
    }
}

/// A message's body as text and styles to edit, with its own formatting. Mail laid out in tables
/// goes as its cells one after another: its text drawn as a table (`rich`) would come out as lines
/// of `│` and `├──` to edit.
pub fn quoted_body(p: &Parsed) -> (String, rich::Styles) {
    if !p.layout.is_empty() {
        layout::flatten(&p.layout)
    } else if p.had_html && !p.rich.is_empty() {
        rich::from_rich(&p.rich)
    } else {
        (p.text.clone(), rich::Styles::plain(&p.text))
    }
}

/// A reply or forward of `p`, as plain text. `me` are the user's own addresses, left out of
/// Reply All; `words` are the labels over the original.
pub fn reply(p: &Parsed, mode: ReplyMode, me: &[String], clock: &Clock, words: &QuoteWords, signature: &str) -> Draft {
    let (mut d, styles) = reply_doc(p, mode, me, clock, words, signature);
    d.body = rich::to_text(&d.body, &styles);
    d
}

/// A reply or forward of `p` to edit: the draft (its body the editable text) and the text's
/// styles. `signature` goes above the original as it's given, its `-- ` line and all.
pub fn reply_doc(p: &Parsed, mode: ReplyMode, me: &[String], clock: &Clock, words: &QuoteWords, signature: &str) -> (Draft, rich::Styles) {
    reply_doc_with(p, mode, me, clock, words, signature, true)
}

/// [`reply_doc`] without the original's body: who sent it to whom and when end the text, the
/// original going after it as it came (its own HTML, shown as the reading pane shows it).
pub fn reply_head_doc(p: &Parsed, mode: ReplyMode, me: &[String], clock: &Clock, words: &QuoteWords, signature: &str) -> (Draft, rich::Styles) {
    reply_doc_with(p, mode, me, clock, words, signature, false)
}

fn reply_doc_with(
    p: &Parsed,
    mode: ReplyMode,
    me: &[String],
    clock: &Clock,
    words: &QuoteWords,
    signature: &str,
    with_body: bool,
) -> (Draft, rich::Styles) {
    let mine = |a: &EmailAddress| me.iter().any(|m| m.eq_ignore_ascii_case(a.email.trim()));
    let sig = if signature.trim().is_empty() { String::new() } else { format!("\n\n{}", signature.trim_end()) };
    // The cursor's line, the signature, a blank line, then the original under its rule.
    let mut body = sig;
    let mut styles = rich::Styles::plain(&body);
    rich::append(&mut body, &mut styles, "\n\n", &rich::Styles::plain("\n\n"));
    let (orig, ost) = quoted_original(p, clock, words, with_body);
    rich::append(&mut body, &mut styles, &orig, &ost);
    let mut d = Draft::default();
    match mode {
        ReplyMode::Forward => {
            d.subject = prefixed("Fwd:", &p.subject);
        }
        ReplyMode::Reply | ReplyMode::ReplyAll => {
            d.subject = prefixed("Re:", &p.subject);
            let primary = if p.reply_to.is_empty() { vec![p.from.clone()] } else { p.reply_to.clone() };
            // Replying to your own sent message goes back to its recipients.
            d.to = if primary.iter().all(&mine) && !p.to.is_empty() { p.to.clone() } else { primary };
            if mode == ReplyMode::ReplyAll {
                let mut cc: Vec<EmailAddress> = Vec::new();
                for a in p.to.iter().chain(&p.cc) {
                    let dup = d.to.iter().chain(&cc).any(|x| x.email.eq_ignore_ascii_case(&a.email));
                    if !mine(a) && !dup {
                        cc.push(a.clone());
                    }
                }
                d.cc = cc;
            }
            if !p.message_id.is_empty() {
                d.in_reply_to = p.message_id.clone();
                d.references = p.references.clone();
                // A parent with no References: what it answers leads them (RFC 5322 §3.6.4).
                if d.references.is_empty() && !p.in_reply_to.is_empty() {
                    d.references.push(p.in_reply_to.clone());
                }
                d.references.push(p.message_id.clone());
                // RFC 5322 §3.6.4 allows trimming; keep the first and the last 20.
                if d.references.len() > 21 {
                    let tail = d.references.split_off(d.references.len() - 20);
                    d.references.truncate(1);
                    d.references.extend(tail);
                }
            }
        }
    }
    d.body = body;
    (d, styles)
}
