//! Reading cards: their content lines unfolded and decoded, into [`Card`]s.

use super::*;

/// The longest input read: as much as a file opened is (an address book exported with its pictures and files reads
/// back whole).
pub(super) const MAX_INPUT: usize = 16 << 20;

/// A component of a structured value (`N`, `ORG`): split on unescaped `;`, unescaped.
pub(super) fn components(v: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut it = v.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n' | 'N') => out.last_mut().into_iter().for_each(|s| s.push('\n')),
                Some(o) => out.last_mut().into_iter().for_each(|s| s.push(o)),
                None => {}
            },
            ';' => out.push(String::new()),
            c => out.last_mut().into_iter().for_each(|s| s.push(c)),
        }
    }
    out
}

/// Where a structured value's components are parted: its unescaped `;`s.
pub(super) fn separators(v: &str) -> Vec<usize> {
    let mut at = Vec::new();
    let mut escaped = false;
    for (i, c) in v.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            ';' => at.push(i),
            _ => {}
        }
    }
    at
}

/// What follows the first `n` components of a structured value, as written (`None` when it has
/// no more).
pub(super) fn after_components(v: &str, n: usize) -> Option<&str> {
    let i = *separators(v).get(n.checked_sub(1)?)?;
    v.get(i + 1..)
}

/// A content line's head and value, split at its first colon outside quotes.
pub(super) fn split_line(raw: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let colon = raw.char_indices().find(|(_, c)| {
        if *c == '"' {
            quoted = !quoted;
        }
        *c == ':' && !quoted
    });
    crate::work::steps(colon.map_or(raw.len(), |(at, _)| at + 1));
    let colon = colon?;
    Some((raw.get(..colon.0).unwrap_or(""), raw.get(colon.0 + 1..).unwrap_or("")))
}

/// A head's parameters, keys upper-cased (a bare one, 3.0's `WORK`, with an empty value).
pub(super) fn params_of(head: &str) -> Vec<(String, String)> {
    head.split(';')
        .skip(1)
        .map(|p| p.split_once('=').map_or((p.trim().to_ascii_uppercase(), String::new()), |(k, v)| (k.trim().to_ascii_uppercase(), v.to_string())))
        .collect()
}

/// Where an address's or number's line as written is kept ([`Card::as_written`]).
pub(super) fn written_key(prop: &str, value: &str) -> String {
    format!("{prop}:{value}")
}

/// Whether a line can go into the card written back as it is: not 2.1's quoted-printable or
/// character set, nor 3.0's bare `WORK`.
fn fits(params: &[(String, String)]) -> bool {
    params.iter().all(|(k, v)| !v.is_empty() && k != "ENCODING" && k != "CHARSET")
}

/// Keep an address's or number's line as written under `key`, when it [`fits`].
fn keep_written(c: &mut Card, key: &str, raw: &str, params: &[(String, String)]) {
    if fits(params) {
        c.as_written.insert(key.to_string(), raw.to_string());
    }
}

/// Where the `nth` line of one value is kept, counted from 0: of two with one value (a number
/// both work and home, with a preference each), each its own.
pub(super) fn nth_key(key: &str, nth: usize) -> String {
    if nth == 0 { key.to_string() } else { format!("{key}\u{1f}{nth}") }
}

/// Where a postal address's line as written is kept: by what it says, its kind aside.
pub(super) fn address_key(a: &PostalAddress) -> String {
    written_key("ADR", &[&a.street, &a.city, &a.region, &a.postcode, &a.country].map(|x| x.as_str()).join("\u{1f}"))
}

/// `N`'s family and given names, and the rest as written (additional names; prefixes;
/// suffixes), empty when there's none.
pub(super) fn name_of(value: &str) -> (String, String, String) {
    let n = components(value);
    let rest = after_components(value, 2).unwrap_or("");
    let rest = if rest.chars().all(|ch| ch == ';') { String::new() } else { rest.to_string() };
    (n.first().cloned().unwrap_or_default(), n.get(1).cloned().unwrap_or_default(), rest)
}

/// `ORG`'s company, and the units after it, one after another.
pub(super) fn org_of(value: &str) -> (String, String) {
    let parts = components(value);
    let company = parts.first().map(|x| x.trim().to_string()).unwrap_or_default();
    (company, parts.iter().skip(1).map(|x| x.trim()).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "))
}

/// A text value (`FN`, `TITLE`): its parts, should it have any, one after another.
pub(super) fn text_of(value: &str) -> String {
    components(value).join(" ").trim().to_string()
}

/// A note: as written, but for its escapes.
pub(super) fn note_of(value: &str) -> String {
    components(value).join(";")
}

/// A postal address from `ADR`, its kind aside: the box, the extended address and the street
/// as the street's lines.
pub(super) fn address_of(value: &str) -> PostalAddress {
    let a = components(value);
    let part = |i: usize| a.get(i).map(|x| x.trim().to_string()).unwrap_or_default();
    let street = [part(0), part(1), part(2)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
    PostalAddress { kind: String::new(), street, city: part(3), region: part(4), postcode: part(5), country: part(6) }
}

/// The properties read into one field each: the first of each; another (a title in a second
/// language) is kept as written, with the rest.
const ONE_EACH: [&str; 6] = ["FN", "N", "ORG", "TITLE", "NOTE", "BDAY"];

/// An address's or number's line as it goes back: as written while it's of the kind read from
/// it, else with its group and other parameters and the new kind as its type.
pub(super) fn written_again(line: &str, kind_now: &str) -> Option<String> {
    let (head, value) = split_line(line)?;
    if kind(&params_of(head)) == kind_now {
        return Some(line.replace(['\r', '\n'], ""));
    }
    let mut parts = head.split(';');
    let mut out = parts.next().unwrap_or("").to_string();
    for p in parts.filter(|p| p.split_once('=').is_some_and(|(k, _)| !k.trim().eq_ignore_ascii_case("TYPE"))) {
        out.push(';');
        out.push_str(p);
    }
    if !kind_now.is_empty() {
        out.push_str(";TYPE=");
        out.push_str(kind_now);
    }
    Some(format!("{out}:{value}").replace(['\r', '\n'], ""))
}

/// The kind from `TYPE` parameters (`TYPE=work`, `TYPE=WORK,VOICE`, 3.0's bare `WORK`).
pub(super) fn kind(params: &[(String, String)]) -> String {
    let mut kinds: Vec<String> = Vec::new();
    for (k, v) in params {
        if k == "TYPE" {
            // Each value apart from its quotes: some are quoted alone (`"voice,work",PREF`).
            kinds.extend(v.split(',').map(|x| x.trim().trim_matches('"').trim().to_ascii_lowercase()));
        } else if v.is_empty() {
            kinds.push(k.to_ascii_lowercase());
        }
    }
    kinds.retain(|k| !matches!(k.as_str(), "internet" | "voice" | "pref" | "x400"));
    kinds.into_iter().next().unwrap_or_default()
}

/// Whether a property's head (`NOTE;ENCODING=QUOTED-PRINTABLE`, 2.1's bare
/// `NOTE;QUOTED-PRINTABLE`) says its value is quoted-printable.
pub(super) fn quoted_printable_line(line: &str) -> bool {
    let head = line.split(':').next().unwrap_or("");
    head.split(';').skip(1).any(|p| {
        let v = p.split_once('=').map_or(p, |(k, v)| if k.trim().eq_ignore_ascii_case("ENCODING") { v } else { "" });
        v.trim().trim_matches('"').eq_ignore_ascii_case("QUOTED-PRINTABLE")
    })
}

/// The longest property head read: past it a line's head is taken as settled.
const MAX_HEAD: usize = 4096;

/// A line's (quoted-printable, head still open) after it grew: its head is read again only
/// while it has no colon and is short, so each line costs at most [`MAX_HEAD`] bytes.
fn reread_head(line: &str, qp: bool, open: bool) -> (bool, bool) {
    if !open {
        return (qp, false);
    }
    let mut end = line.len().min(MAX_HEAD);
    while !line.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    let head = line.get(..end).unwrap_or_default();
    crate::work::steps(head.len());
    (quoted_printable_line(head), !head.contains(':') && line.len() < MAX_HEAD)
}

/// Upper-cased value of `CHARSET=` in a property head; empty means UTF-8.
pub(super) fn charset_of(head: &str) -> String {
    head.split(';')
        .skip(1)
        .find_map(|p| p.split_once('=').filter(|(k, _)| k.trim().eq_ignore_ascii_case("CHARSET")))
        .map(|(_, v)| v.trim().trim_matches('"').to_ascii_uppercase())
        .unwrap_or_default()
}

/// A quoted-printable value as text: `=XX` bytes read in its character set (UTF-8, or the
/// single-byte Western sets older phones and address books wrote).
pub(super) fn quoted_printable(v: &str, charset: String) -> String {
    let mut bytes = Vec::with_capacity(v.len());
    let b = v.as_bytes();
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let hex = |j: usize| b.get(j).and_then(|h| (*h as char).to_digit(16));
        match (c, hex(i + 1), hex(i + 2)) {
            (b'=', Some(hi), Some(lo)) => {
                bytes.push(u8::try_from(hi * 16 + lo).unwrap_or(b'?'));
                i += 3;
            }
            _ => {
                bytes.push(c);
                i += 1;
            }
        }
    }
    let single_byte = charset.starts_with("ISO-8859")
        || charset.starts_with("WINDOWS-125")
        || charset.starts_with("CP125")
        || charset == "LATIN1"
        || charset == "US-ASCII";
    match String::from_utf8(bytes) {
        Ok(s) if !single_byte => s,
        Ok(s) if s.is_ascii() => s,
        Ok(s) => s.bytes().map(western).collect(),
        Err(e) => e.into_bytes().into_iter().map(western).collect(),
    }
}

/// A byte of Windows-1252 (a superset of Latin-1 for text) as a character.
fn western(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—',
        '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => HIGH.get(usize::from(b - 0x80)).copied().unwrap_or('?'),
        _ => char::from(b),
    }
}

/// Read every card in a text (one `.vcf` can hold many).
pub fn parse(text: &str) -> Vec<Card> {
    // At a character's start (a cut inside one would read the whole text).
    let mut end = MAX_INPUT.min(text.len());
    while !text.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    let text = text.get(..end).unwrap_or_default();
    let mut unfolded: Vec<String> = Vec::new();
    // Whether the last line's head says quoted-printable, and whether that head is still open
    // (no colon yet, and short enough to be one): kept beside the line, so a line growing by
    // continuations isn't rescanned at each one (16 MiB of `=` lines would take minutes).
    let (mut qp, mut head_open) = (false, false);
    for l in text.split('\n') {
        crate::work::steps(l.len() + 1);
        let l = l.strip_suffix('\r').unwrap_or(l);
        match (l.strip_prefix(' ').or_else(|| l.strip_prefix('\t')), unfolded.last_mut()) {
            // 2.1's quoted-printable values break lines with a trailing `=`, the next line as it is.
            (_, Some(prev)) if prev.ends_with('=') && qp => {
                prev.pop();
                prev.push_str(l);
                (qp, head_open) = reread_head(prev, qp, head_open);
            }
            (Some(rest), Some(prev)) => {
                prev.push_str(rest);
                (qp, head_open) = reread_head(prev, qp, head_open);
            }
            _ => {
                (qp, head_open) = reread_head(l, false, true);
                unfolded.push(l.to_string());
            }
        }
    }
    let mut cards = Vec::new();
    let mut cur: Option<Card> = None;
    // Those of [`ONE_EACH`] read into the card's fields.
    let mut read: Vec<&str> = Vec::new();
    for raw in unfolded {
        let Some((head, value)) = split_line(&raw) else { continue };
        let decoded;
        let value = if quoted_printable_line(head) {
            decoded = quoted_printable(value, charset_of(head));
            decoded.as_str()
        } else {
            value
        };
        // Properties may carry a group prefix (`item1.EMAIL`).
        let name = head.split(';').next().unwrap_or("").rsplit('.').next().unwrap_or("").trim().to_ascii_uppercase();
        let params = params_of(head);
        match name.as_str() {
            "BEGIN" if value.trim().eq_ignore_ascii_case("VCARD") => {
                cur = Some(Card::default());
                read.clear();
            }
            "END" if value.trim().eq_ignore_ascii_case("VCARD") => {
                if let Some(c) = cur.take()
                    && cards.len() < 50_000
                {
                    cards.push(c);
                }
            }
            _ => {
                let Some(c) = cur.as_mut() else { continue };
                // One that says nothing (`TITLE:`) is kept with the rest: as a field, it would
                // be left out.
                let blank = match name.as_str() {
                    "FN" | "TITLE" => text_of(value).is_empty(),
                    "NOTE" | "EMAIL" | "TEL" => value.trim().is_empty(),
                    "ORG" => org_of(value) == Default::default(),
                    _ => false,
                };
                let one = ONE_EACH.iter().find(|p| **p == name).filter(|p| !read.contains(p) && !blank);
                let first = one.is_some();
                match name.as_str() {
                    "VERSION" if value.trim() == "3.0" => c.version = "3.0".into(),
                    "VERSION" | "PRODID" | "REV" => {}
                    "UID" => c.uid = crate::ical::stored_uid(value),
                    "FN" if first => c.name = text_of(value),
                    "N" if first => (c.family, c.given, c.name_rest) = name_of(value),
                    "EMAIL" if c.emails.len() < 50 && !blank => {
                        let t = Typed { value: value.trim().to_string(), kind: kind(&params) };
                        let nth = c.emails.iter().filter(|e| e.value == t.value).count();
                        keep_written(c, &nth_key(&written_key("EMAIL", &t.value), nth), &raw, &params);
                        c.emails.push(t);
                    }
                    "TEL" if c.phones.len() < 50 && !blank => {
                        let v = value.trim();
                        let t = Typed { value: v.strip_prefix("tel:").unwrap_or(v).to_string(), kind: kind(&params) };
                        let nth = c.phones.iter().filter(|p| p.value == t.value).count();
                        keep_written(c, &nth_key(&written_key("TEL", &t.value), nth), &raw, &params);
                        c.phones.push(t);
                    }
                    "ORG" if first => (c.org, c.department) = org_of(value),
                    "TITLE" if first => c.title = text_of(value),
                    "NOTE" if first => c.note = note_of(value),
                    // One with nothing but its parameters (a label alone) is kept with the rest.
                    "ADR" if c.addresses.len() < 20 && !address_of(value).is_empty() => {
                        let a = PostalAddress { kind: kind(&params), ..address_of(value) };
                        let nth = c.addresses.iter().filter(|b| address_key(b) == address_key(&a)).count();
                        keep_written(c, &nth_key(&address_key(&a), nth), &raw, &params);
                        c.addresses.push(a);
                    }
                    "BDAY" if first && birthday_of(value).is_some() => c.birthday = birthday_of(value).unwrap_or_default(),
                    // And those past what the fields hold (a 51st number, a second title).
                    _ => {
                        if c.extra.len() < 200 {
                            c.extra.push(raw.clone());
                        }
                        continue;
                    }
                }
                if let Some(p) = one {
                    read.push(*p);
                    if fits(&params) {
                        c.as_written.insert((*p).to_string(), raw.clone());
                    }
                }
            }
        }
    }
    cards
}
