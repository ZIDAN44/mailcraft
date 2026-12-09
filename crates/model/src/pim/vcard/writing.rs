//! Writing cards: a [`Card`] as vCard text, its lines as they were read where they still say the same.

use super::reading::{address_key, after_components, name_of, note_of, nth_key, org_of, separators, split_line, text_of, written_again, written_key};
use super::*;

pub(super) fn esc(v: &str) -> String {
    v.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace(['\n', '\r'], "\\n")
}

/// Fold a content line at 75 octets, on character boundaries; a character it may not hold
/// ([`crate::ical::allowed`]) is left out.
fn fold(line: &str, out: &mut String) {
    let mut width = 0;
    for c in line.chars().filter(|c| crate::ical::allowed(*c)) {
        let n = c.len_utf8();
        if width + n > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += n;
    }
    out.push_str("\r\n");
}

/// A field's line: as it was read while it still says what the card does (`same` reads it), else
/// with what it says now (`value`, as written), its group and parameters kept but `SORT-AS`,
/// which sorted the old value.
fn one_line(c: &Card, prop: &str, value: &str, same: impl Fn(&str) -> bool) -> String {
    let Some((line, (head, was))) = c.as_written.get(prop).and_then(|l| Some((l, split_line(l)?))) else {
        return format!("{prop}:{value}");
    };
    if same(was) {
        return line.replace(['\r', '\n'], "");
    }
    let sorted = |p: &&str| p.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case("SORT-AS"));
    format!("{}:{value}", head.split(';').filter(|p| !sorted(p)).collect::<Vec<_>>().join(";")).replace(['\r', '\n'], "")
}

/// A card as vCard text: 3.0 for one read so, else 4.0, its values in that version's encoding.
pub fn write(c: &Card) -> String {
    let version = if c.version == "3.0" { "VERSION:3.0" } else { "VERSION:4.0" };
    let mut lines: Vec<String> = vec!["BEGIN:VCARD".into(), version.into(), "PRODID:-//MailCraft//MailCraft//EN".into()];
    lines.push(format!("UID:{}", c.uid.replace(['\r', '\n'], "")));
    let shown = c.display();
    lines.push(one_line(c, "FN", &esc(&shown), |v| text_of(v) == shown));
    // Five components: the rest as written, made up to three.
    let rest = c.name_rest.replace(['\r', '\n'], "");
    let pad = ";".repeat(2usize.saturating_sub(separators(&rest).len()));
    let n = format!("{};{};{rest}{pad}", esc(&c.family), esc(&c.given));
    lines.push(one_line(c, "N", &n, |v| name_of(v) == (c.family.clone(), c.given.clone(), c.name_rest.clone())));
    lines.extend(property_lines(c).into_iter().map(|l| super::encoding::fitting(l, c.version == "3.0")));
    lines.push("END:VCARD".into());
    let mut out = String::new();
    for l in lines {
        fold(&l, &mut out);
    }
    out
}

/// A card's properties past its uid and names, as unfolded content lines: its addresses, phones,
/// organization, title, note, postal addresses, birthday and the rest, those it has.
pub fn property_lines(c: &Card) -> Vec<String> {
    let mut lines = Vec::new();
    // The `i`th of a list, the line kept for the same `nth` of its value.
    let typed = |prop: &str, list: &[Typed], i: usize, t: &Typed| {
        let kind = t.kind.replace(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-', "");
        let nth = list.get(..i).unwrap_or_default().iter().filter(|x| x.value == t.value).count();
        if let Some(line) = c.as_written.get(&nth_key(&written_key(prop, &t.value), nth)).and_then(|l| written_again(l, &kind)) {
            line
        } else if kind.is_empty() {
            format!("{prop}:{}", t.value.replace(['\r', '\n'], ""))
        } else {
            format!("{prop};TYPE={kind}:{}", t.value.replace(['\r', '\n'], ""))
        }
    };
    lines.extend(c.emails.iter().enumerate().map(|(i, e)| typed("EMAIL", &c.emails, i, e)));
    lines.extend(c.phones.iter().enumerate().map(|(i, p)| typed("TEL", &c.phones, i, p)));
    if !c.org.is_empty() || !c.department.is_empty() {
        // The units as written while the department is what was read from them (two, say).
        let was = c.as_written.get("ORG").and_then(|l| split_line(l)).map(|(_, v)| v).filter(|v| org_of(v).1 == c.department);
        let units = match was {
            Some(v) => after_components(v, 1).unwrap_or_default().replace(['\r', '\n'], ""),
            None => esc(&c.department),
        };
        let value = if units.is_empty() { esc(&c.org) } else { format!("{};{units}", esc(&c.org)) };
        lines.push(one_line(c, "ORG", &value, |v| org_of(v) == (c.org.clone(), c.department.clone())));
    }
    if !c.title.is_empty() {
        lines.push(one_line(c, "TITLE", &esc(&c.title), |v| text_of(v) == c.title));
    }
    if !c.note.is_empty() {
        lines.push(one_line(c, "NOTE", &esc(&c.note), |v| note_of(v) == c.note));
    }
    for (i, a) in c.addresses.iter().enumerate().filter(|(_, a)| !a.is_empty()) {
        let kind = a.kind.replace(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-', "");
        // As written while it says the same (its box and the rest of its street apart, its
        // label and its place on the map), with its new kind as its type.
        let nth = c.addresses.get(..i).unwrap_or_default().iter().filter(|b| address_key(b) == address_key(a)).count();
        if let Some(line) = c.as_written.get(&nth_key(&address_key(a), nth)).and_then(|l| written_again(l, &kind)) {
            lines.push(line);
            continue;
        }
        let head = if kind.is_empty() { "ADR".to_string() } else { format!("ADR;TYPE={kind}") };
        lines.push(format!("{head}:;;{};{};{};{};{}", esc(&a.street), esc(&a.city), esc(&a.region), esc(&a.postcode), esc(&a.country)));
    }
    if let Some(b) = birthday_of(&c.birthday) {
        let value = match b.strip_prefix("--") {
            Some(md) => format!("--{}", md.replace('-', "")),
            None => b.replace('-', ""),
        };
        lines.push(one_line(c, "BDAY", &value, |v| birthday_of(v).as_deref() == Some(b.as_str())));
    }
    // Without the characters a line can't hold (line breaks too), as they'll be written; one
    // that would then begin or end a card when read back (`END:VCARD` and a control
    // character, kept as no end) is left out.
    let line = |x: &String| x.chars().filter(|ch| crate::ical::allowed(*ch)).collect::<String>();
    lines.extend(c.extra.iter().map(line).filter(|x| !begins_or_ends_a_card(x)));
    lines
}

/// Whether a line is read as a card's `BEGIN` or `END`.
fn begins_or_ends_a_card(line: &str) -> bool {
    let Some((head, value)) = split_line(line) else { return false };
    let name = head.split(';').next().unwrap_or("").rsplit('.').next().unwrap_or("").trim();
    (name.eq_ignore_ascii_case("BEGIN") || name.eq_ignore_ascii_case("END")) && value.trim().eq_ignore_ascii_case("VCARD")
}
