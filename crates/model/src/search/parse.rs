//! Reading what's typed in the search box into a [`Query`].

use super::grouping;
use super::*;

pub(super) fn split_tokens(input: &str) -> Vec<String> {
    split_tokens_with(input, field_waiting)
}

/// The query's tokens: split at whitespace outside quotes, a bare `field:` (as `waiting` knows
/// fields) joined to the value after it.
pub(crate) fn split_tokens_with(input: &str, waiting: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in input.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                // Whitespace after a bare `field:` is skipped, joining the value to the field.
                if !cur.is_empty() && !waiting(&cur) {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Field prefixes the parser recognises.
const FIELDS: &[&str] = &[
    "from",
    "to",
    "cc",
    "subject",
    "body",
    "attachment",
    "attachments",
    "has",
    "hasattachment",
    "hasattachments",
    "is",
    "isread",
    "isflagged",
    "keyword",
    "category",
    "label",
    "tag",
    "larger",
    "smaller",
    "received",
    "sent",
    "date",
    "after",
    "before",
];

/// True for a bare `field:` (optionally negated, or opening a group: `(from:`) still missing its
/// value.
fn field_waiting(tok: &str) -> bool {
    let name = tok.trim_start_matches(['(', '-']);
    name.strip_suffix(':').is_some_and(|k| FIELDS.iter().any(|f| f.eq_ignore_ascii_case(k)))
}

fn yes_no(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" => Some(true),
        "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

/// `larger:2 MB` as one word: a unit after a space belongs to the size before it (it was a
/// size of 2 bytes and the word "mb"). In a group too: `(larger:10 KB)`, the unit carrying the
/// brackets that close groups open (`grouping::pieces` takes them off).
fn size_units_joined(tokens: Vec<String>) -> Vec<String> {
    let bare_size = |tok: &str| {
        let t = tok.trim_start_matches(['(', '-']).to_ascii_lowercase();
        let v = t.strip_prefix("larger:").or_else(|| t.strip_prefix("smaller:"));
        v.is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.'))
    };
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    // Groups open, so a `)` counts only while one is.
    let mut open = 0usize;
    for t in tokens {
        let body = t.trim_start_matches(['(', '-']);
        open = open.saturating_add(t.get(..t.len() - body.len()).unwrap_or_default().matches('(').count()).min(grouping::MAX_DEPTH);
        let closes = (t.len() - t.trim_end_matches(')').len()).min(open);
        open -= closes;
        let unit = t.get(..t.len() - closes).is_some_and(|u| matches!(u.to_ascii_lowercase().as_str(), "b" | "k" | "kb" | "m" | "mb" | "g" | "gb"));
        match out.last_mut() {
            Some(prev) if unit && bare_size(prev) => prev.push_str(&t),
            _ => out.push(t),
        }
    }
    out
}

/// A size: `100KB`, `1.5MB`, `2 GB`, `300` (bytes); KB is 1024 bytes, as mail clients count.
fn size(value: &str) -> Option<u64> {
    let v = value.trim().trim_matches('"').trim().to_ascii_lowercase();
    let at = v.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(v.len());
    let (num, unit) = v.split_at(at);
    let n: f64 = num.parse().ok().filter(|n: &f64| n.is_finite() && *n >= 0.0)?;
    let scale: f64 = match unit.trim() {
        "" | "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1024.0 * 1024.0,
        "g" | "gb" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    let bytes = (n * scale).round();
    // Past a terabyte it's no mail size: held there (an `as` cast of a huge float saturates).
    Some(bytes.min(1024f64.powi(4)) as u64)
}

/// A field that may hold a list: `from:ana,jun` is any of them (the first [`MAX_LIST`]).
fn list_term(field: Field, value: &str, problems: &mut Vec<Problem>) -> Option<Term> {
    // Split at commas outside quotes: `"park, zoe",ann` is two.
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in value.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                parts.last_mut().map(|p| p.push(c)).unwrap_or_default();
            }
            ',' if !quoted => parts.push(String::new()),
            c => parts.last_mut().map(|p| p.push(c)).unwrap_or_default(),
        }
    }
    if parts.len() < 2 {
        return text_term(field, value);
    }
    if parts.len() > MAX_LIST {
        too_long(problems);
    }
    let any: Vec<Term> = parts.iter().take(MAX_LIST).filter_map(|v| text_term(field.clone(), v.trim())).collect();
    match any.len() {
        // Commas alone: looked for as they are.
        0 => text_term(field, value),
        1 => any.into_iter().next(),
        _ => Some(Term::AnyOf(any)),
    }
}

/// Terms were left out: said once.
fn too_long(problems: &mut Vec<Problem>) {
    if !problems.contains(&Problem::TooLong) {
        problems.push(Problem::TooLong);
    }
}

/// A field's value read by `read`, or, when it isn't one, the problem said (the term is left out).
fn value_term<T>(read: Option<T>, tok: &str, problems: &mut Vec<Problem>, term: impl FnOnce(T) -> Term) -> Option<Term> {
    if read.is_none() {
        problems.push(Problem::Value(tok.chars().take(100).collect()));
    }
    read.map(term)
}

fn text_term(field: Field, value: &str) -> Option<Term> {
    if let Some(inner) = value.strip_prefix('"') {
        let phrase = inner.strip_suffix('"').unwrap_or(inner).trim().to_lowercase();
        return (!phrase.is_empty()).then_some(Term::Phrase(field, phrase));
    }
    // A word that folds to nothing (a combining mark alone) would be a prefix of every word.
    let w: Vec<String> = words(value).filter(|w| !fold_word(w).is_empty()).collect();
    if w.is_empty() {
        // Punctuation-only input (`@`, `.`) is still a substring to look for.
        let v = value.trim().to_lowercase();
        return (!v.is_empty()).then_some(Term::Phrase(field, v));
    }
    Some(Term::Words(field, w))
}

/// A date term, or the problem with it: a date that isn't one is left out, never looked for as
/// words (`received:2024` became two words, and matched nearly everything). A value that isn't
/// meant as a date (`before: launch`, `after:party`) is still the words typed, as it was before
/// these were fields, with the problem said all the same.
fn date_term(spec: Option<DateSpec>, value: &str, tok: &str, problems: &mut Vec<Problem>) -> Option<Term> {
    match spec {
        Some(s) => Some(Term::Date(s)),
        None => {
            problems.push(Problem::Date(tok.chars().take(100).collect()));
            // Apart: UAX #29 reads `before:launch` as one word, which no text holds.
            let (key, _) = tok.split_once(':').unwrap_or((tok, ""));
            if dates::looks_like_date(value) { None } else { text_term(Field::Any, &format!("{key} {value}")) }
        }
    }
}

impl Query {
    pub fn parse(input: &str) -> Query {
        let mut problems = Vec::new();
        let tokens = size_units_joined(split_tokens(input));
        let too_many = tokens.len() > MAX_TERMS;
        let pieces = grouping::pieces(tokens.into_iter().take(MAX_TERMS));
        let clauses = grouping::build(pieces, &mut |tok| term_of(tok, &mut problems));
        // Said after what the terms taken said.
        if too_many {
            too_long(&mut problems);
        }
        Query { clauses, problems }
    }

    /// The query typed, with each `category:` (`keyword:`, `label:`, `tag:`) value put through
    /// `keyword_of` and written `keyword:<what it gives>`, for a server, which knows keywords, not
    /// category names (`category:"To do"` → `keyword:$label4`). Unchanged when nothing is.
    pub fn with_keywords(input: &str, keyword_of: impl Fn(&str) -> Option<String>) -> String {
        let tokens = split_tokens(input);
        let mut changed = false;
        // Groups open, so a `)` closes only those (`grouping::pieces`).
        let mut depth = 0usize;
        let out: Vec<String> = tokens
            .into_iter()
            .map(|tok| {
                // A group's brackets around it (`(category:x`, `category:x)`) stay as they are,
                // peeled as `grouping::pieces` peels them: no deeper than it reads groups, one
                // past that part of the word.
                let mut rest = tok.as_str();
                while depth < grouping::MAX_DEPTH
                    && let Some(r) = rest.strip_prefix('(').or_else(|| rest.strip_prefix("-("))
                {
                    rest = r;
                    depth += 1;
                }
                let brackets = tok.get(..tok.len() - rest.len()).unwrap_or_default();
                let (neg, inner) = match rest.strip_prefix('-') {
                    Some(r) if !r.is_empty() => ("-", r),
                    _ => ("", rest),
                };
                let mut body = inner;
                // One after an open quote (`category:"Work)`) is inside it, as `pieces` reads it.
                while depth > 0
                    && body.matches('"').count() % 2 == 0
                    && let Some(b) = body.strip_suffix(')')
                {
                    body = b;
                    depth -= 1;
                }
                let closes = inner.get(body.len()..).unwrap_or_default();
                let resolved = body
                    .split_once(':')
                    .filter(|(k, v)| !v.is_empty() && matches!(k.to_ascii_lowercase().as_str(), "keyword" | "category" | "label" | "tag"))
                    .and_then(|(_, v)| keyword_of(v.trim_matches('"')))
                    .filter(|k| crate::is_keyword(k))
                    .map(|k| format!("{brackets}{neg}keyword:{k}{closes}"));
                match resolved {
                    Some(r) if r != tok => {
                        changed = true;
                        r
                    }
                    _ => tok,
                }
            })
            .collect();
        if changed { out.join(" ") } else { input.to_string() }
    }
}

/// One term as typed (`-from:ana`, `is:unread`, a word), or nothing when it was left out (a
/// date that isn't one, said in `problems`).
fn term_of(tok: String, problems: &mut Vec<Problem>) -> Option<Clause> {
    let (negated, tok) = match tok.strip_prefix('-') {
        Some(rest) if !rest.is_empty() => (true, rest.to_string()),
        _ => (false, tok),
    };
    let term = match tok.split_once(':') {
        Some((k, v)) if !v.is_empty() && !k.starts_with('"') => match k.to_ascii_lowercase().as_str() {
            "from" => list_term(Field::From, v, problems),
            "to" | "cc" => list_term(Field::To, v, problems),
            "larger" => value_term(size(v), &tok, problems, |b| Term::Size(true, b)),
            "smaller" => value_term(size(v), &tok, problems, |b| Term::Size(false, b)),
            "subject" => text_term(Field::Subject, v),
            "body" => text_term(Field::Body, v),
            "attachment" | "attachments" => list_term(Field::Attachment, v, problems),
            "received" => date_term(dates::period(v), v, &tok, problems),
            "sent" | "date" => date_term(dates::period(v).map(|s| DateSpec { sent: true, ..s }), v, &tok, problems),
            "after" => date_term(dates::after(v), v, &tok, problems),
            "before" => date_term(dates::before(v), v, &tok, problems),
            "has" if v.eq_ignore_ascii_case("attachment") || v.eq_ignore_ascii_case("attachments") => Some(Term::HasAttachment(true)),
            "hasattachment" | "hasattachments" => value_term(yes_no(v), &tok, problems, Term::HasAttachment),
            "is" => match v.to_ascii_lowercase().as_str() {
                "unread" => Some(Term::Unread(true)),
                "read" => Some(Term::Unread(false)),
                "flagged" => Some(Term::Flagged(true)),
                "unflagged" => Some(Term::Flagged(false)),
                "pinned" => Some(Term::Keyword(crate::PINNED.to_string())),
                "complete" | "completed" => Some(Term::Complete),
                "important" => Some(Term::Important),
                "categorized" | "categorised" => Some(Term::Categorized(Vec::new())),
                "awaiting" | "awaitingreply" | "unanswered" => Some(Term::Awaiting),
                _ => text_term(Field::Any, &tok),
            },
            "isread" => value_term(yes_no(v), &tok, problems, |b| Term::Unread(!b)),
            "isflagged" => value_term(yes_no(v), &tok, problems, Term::Flagged),
            "keyword" | "category" | "label" | "tag" => Some(Term::Keyword(v.trim_matches('"').to_string())),
            _ => text_term(Field::Any, &tok),
        },
        _ => text_term(Field::Any, &tok),
    };
    term.map(|term| Clause { term, negated })
}
