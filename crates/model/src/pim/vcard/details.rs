//! The details Outlook's contact form has past a card's fields (issue #324): the parts of a
//! name, a nickname, a profession, an anniversary, categories, web pages and IM addresses.
//!
//! They're read from and written into the lines kept as written ([`Card::extra`], the rest of
//! `N` in [`Card::name_rest`]), so what another client wrote with them (their parameters, a
//! group, a second one) stays as it was until it's changed here, and every other way a card
//! travels (a data file, a backup) carries them as it carries the rest.

use super::reading::{after_components, components, kind, params_of, separators, split_line, written_again};
use super::writing::esc;
use super::*;

/// The most of a list (web pages, IM addresses, categories) a card is given.
const MAX_LIST: usize = 50;

/// The kept lines of a property (or of one of its other names, `X-ANNIVERSARY`): where each is,
/// its head and its value.
fn kept<'a>(extra: &'a [String], names: &'a [&str]) -> impl Iterator<Item = (usize, &'a str, &'a str)> + 'a {
    extra.iter().enumerate().filter_map(move |(i, l)| {
        let (head, value) = split_line(l)?;
        let name = head.split(';').next().unwrap_or("").rsplit('.').next().unwrap_or("").trim();
        names.iter().any(|n| name.eq_ignore_ascii_case(n)).then_some((i, head, value))
    })
}

/// A text value without its escapes (`\,` `\;` `\\` `\n`).
fn unescaped(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        match (c, c == '\\') {
            (_, true) => match it.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            },
            (c, false) => out.push(c),
        }
    }
    out
}

/// A list value's items (`NICKNAME:Zo,Zee`), split at their unescaped commas.
fn items(v: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in v.chars() {
        match c {
            _ if escaped => {
                escaped = false;
                out.last_mut().into_iter().for_each(|s| {
                    s.push('\\');
                    s.push(c);
                });
            }
            '\\' => escaped = true,
            ',' => out.push(String::new()),
            c => out.last_mut().into_iter().for_each(|s| s.push(c)),
        }
    }
    out.iter().map(|s| unescaped(s).trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Leave out the line at `i`, should there be one.
fn drop_line(extra: &mut Vec<String>, i: usize) {
    if i < extra.len() {
        extra.remove(i);
    }
}

/// A head without a parameter (`VALUE`, which said what the old value was).
fn head_without(head: &str, param: &str) -> String {
    head.split(';').filter(|p| !p.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(param))).collect::<Vec<_>>().join(";")
}

/// The first line of a property set to say `value` (as written), its head kept but its `VALUE`;
/// left out when `value` is empty; a new one at the end.
fn set_first(extra: &mut Vec<String>, names: &[&str], value: &str) {
    let first = kept(extra, names).next().map(|(i, head, _)| (i, head_without(head, "VALUE")));
    let name = names.first().copied().unwrap_or_default();
    let value = value.replace(['\r', '\n'], "");
    match first {
        Some((i, _)) if value.is_empty() => {
            drop_line(extra, i);
        }
        Some((i, head)) => {
            if let Some(line) = extra.get_mut(i) {
                *line = format!("{head}:{value}");
            }
        }
        None if !value.is_empty() => extra.push(format!("{name}:{value}")),
        None => {}
    }
}

/// A list's items written as one value, each escaped.
fn list_value(items: &[String]) -> String {
    items.iter().map(|x| x.trim()).filter(|x| !x.is_empty()).map(esc).collect::<Vec<_>>().join(",")
}

/// A date as `BDAY` writes it (`19850412`, `--0412`).
fn date_value(day: &str) -> String {
    match day.strip_prefix("--") {
        Some(md) => format!("--{}", md.replace('-', "")),
        None => day.replace('-', ""),
    }
}

impl Card {
    /// The parts of `N` after the family and given names, as shown: additional names,
    /// prefixes, suffixes.
    fn name_parts(&self) -> [String; 3] {
        let parts = components(&self.name_rest);
        [0, 1, 2].map(|i| parts.get(i).map(|x| x.trim().to_string()).unwrap_or_default())
    }

    /// The middle name: `N`'s additional names (`Marie,Anne`, as written).
    pub fn middle(&self) -> String {
        self.name_parts()[0].clone()
    }

    /// The title before the name: `N`'s honorific prefixes (`Dr.`).
    pub fn prefix(&self) -> String {
        self.name_parts()[1].clone()
    }

    /// What follows the name: `N`'s honorific suffixes (`PhD`, `Jr.`).
    pub fn suffix(&self) -> String {
        self.name_parts()[2].clone()
    }

    /// Set the middle name, prefix and suffix; each unchanged stays as written, and what `N`
    /// had past them (a later vCard's) is kept.
    pub fn set_name_parts(&mut self, middle: &str, prefix: &str, suffix: &str) {
        let now = [middle.trim(), prefix.trim(), suffix.trim()];
        let shown = self.name_parts();
        if shown.iter().zip(now).all(|(a, b)| a == b) {
            return;
        }
        let rest = self.name_rest.replace(['\r', '\n'], "");
        let mut cuts = vec![0];
        cuts.extend(separators(&rest).into_iter().map(|at| at + 1));
        let written = |i: usize| -> &str {
            let from = cuts.get(i).copied();
            let to = cuts.get(i + 1).map(|c| c.saturating_sub(1)).unwrap_or(rest.len());
            from.and_then(|f| rest.get(f..to)).unwrap_or_default()
        };
        let mut parts: Vec<String> = (0..3)
            .map(|i| {
                if shown.get(i).map(String::as_str) == now.get(i).copied() {
                    written(i).to_string()
                } else {
                    esc(now.get(i).copied().unwrap_or_default())
                }
            })
            .collect();
        if let Some(more) = after_components(&rest, 3) {
            parts.push(more.to_string());
        }
        let joined = parts.join(";");
        self.name_rest = if joined.chars().all(|c| c == ';') { String::new() } else { joined };
    }

    /// The nickname (`NICKNAME`'s names, one after another).
    pub fn nickname(&self) -> String {
        kept(&self.extra, &["NICKNAME"]).next().map(|(_, _, v)| items(v).join(", ")).unwrap_or_default()
    }

    /// Set the nickname (names apart by commas, as shown).
    pub fn set_nickname(&mut self, v: &str) {
        if self.nickname() != v.trim() {
            let names: Vec<String> = v.split(',').map(str::to_string).collect();
            set_first(&mut self.extra, &["NICKNAME"], &list_value(&names));
        }
    }

    /// The profession: `ROLE` (what someone does, apart from their job title).
    pub fn role(&self) -> String {
        kept(&self.extra, &["ROLE"]).next().map(|(_, _, v)| unescaped(v).trim().to_string()).unwrap_or_default()
    }

    pub fn set_role(&mut self, v: &str) {
        if self.role() != v.trim() {
            set_first(&mut self.extra, &["ROLE"], &esc(v.trim()));
        }
    }

    /// The anniversary, `YYYY-MM-DD` (or `--MM-DD`), from `ANNIVERSARY` (or 3.0's
    /// `X-ANNIVERSARY`); empty when it isn't a day.
    pub fn anniversary(&self) -> String {
        kept(&self.extra, &["ANNIVERSARY", "X-ANNIVERSARY"]).find_map(|(_, _, v)| birthday_of(v)).unwrap_or_default()
    }

    /// Set the anniversary: a day as [`birthday_of`] reads one, or empty for none.
    pub fn set_anniversary(&mut self, day: &str) {
        let day = birthday_of(day).unwrap_or_default();
        if self.anniversary() != day {
            set_first(&mut self.extra, &["ANNIVERSARY", "X-ANNIVERSARY"], &date_value(&day));
        }
    }

    /// The categories, from every `CATEGORIES` line.
    pub fn categories(&self) -> Vec<String> {
        kept(&self.extra, &["CATEGORIES"]).flat_map(|(_, _, v)| items(v)).collect()
    }

    /// Set the categories: in the first `CATEGORIES` line, the others left out.
    pub fn set_categories(&mut self, list: &[String]) {
        let list: Vec<String> = list.iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).take(MAX_LIST).collect();
        if self.categories() == list {
            return;
        }
        let others: Vec<usize> = kept(&self.extra, &["CATEGORIES"]).skip(1).map(|(i, _, _)| i).collect();
        for i in others.into_iter().rev() {
            drop_line(&mut self.extra, i);
        }
        set_first(&mut self.extra, &["CATEGORIES"], &list_value(&list));
    }

    /// The web pages (`URL`), each with its kind (`work`, `home`, or none).
    pub fn urls(&self) -> Vec<Typed> {
        typed_lines(&self.extra, "URL")
    }

    pub fn set_urls(&mut self, list: &[Typed]) {
        set_typed_lines(&mut self.extra, "URL", list);
    }

    /// The IM addresses (`IMPP`: `xmpp:zoe@chat.example`), each with its kind.
    pub fn ims(&self) -> Vec<Typed> {
        typed_lines(&self.extra, "IMPP")
    }

    pub fn set_ims(&mut self, list: &[Typed]) {
        set_typed_lines(&mut self.extra, "IMPP", list);
    }

    /// The card's picture set to `data`, a picture of `kind` (`png`, `jpeg`), or taken away
    /// (`None`; issue #307). The card then has that one `PHOTO`, any it had (inline or at a web
    /// address) gone, written in its own version's form: 4.0's `data:` URI (its comma escaped,
    /// as a 4.0 value's are), 3.0's `ENCODING=b`, 2.1's `ENCODING=BASE64`. The kind isn't
    /// checked here: the command does that.
    pub fn set_photo(&mut self, photo: Option<(&str, &[u8])>) {
        let olds: Vec<usize> = kept(&self.extra, &["PHOTO"]).map(|(i, _, _)| i).collect();
        for i in olds.into_iter().rev() {
            drop_line(&mut self.extra, i);
        }
        let Some((kind, data)) = photo else { return };
        let kind: String = kind.trim().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.')).collect();
        let b64 = crate::base64::encode(data);
        let line = match self.version.trim() {
            "3.0" => format!("PHOTO;ENCODING=b;TYPE={}:{b64}", kind.to_ascii_uppercase()),
            v if v.starts_with('2') => format!("PHOTO;ENCODING=BASE64;TYPE={}:{b64}", kind.to_ascii_uppercase()),
            // The comma escaped, as every 4.0 value's (RFC 6350 erratum 3845): unescaped, a
            // server reading the value as a list (Radicale's vobject) keeps only `data:image/…`.
            _ => format!("PHOTO:data:image/{};base64\\,{b64}", kind.to_ascii_lowercase()),
        };
        self.extra.push(line);
    }
}

/// A property's lines as values with their kinds.
fn typed_lines(extra: &[String], prop: &str) -> Vec<Typed> {
    kept(extra, &[prop]).map(|(_, head, v)| Typed { value: unescaped(v).trim().to_string(), kind: kind(&params_of(head)) }).collect()
}

/// Set a property's lines to a list: one with a value read before is its line as written (with
/// its new kind as its type), a new one is made, one gone is left out. They go where the first
/// was.
fn set_typed_lines(extra: &mut Vec<String>, prop: &str, list: &[Typed]) {
    let list: Vec<Typed> = list
        .iter()
        .map(|t| Typed {
            value: t.value.trim().replace(['\r', '\n'], ""),
            kind: t.kind.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>().to_ascii_lowercase(),
        })
        .filter(|t| !t.value.is_empty())
        .take(MAX_LIST)
        .collect();
    if typed_lines(extra, prop) == list {
        return;
    }
    let old: Vec<(usize, String, Typed)> = kept(extra, &[prop])
        .map(|(i, head, v)| {
            (i, extra.get(i).cloned().unwrap_or_default(), Typed { value: unescaped(v).trim().to_string(), kind: kind(&params_of(head)) })
        })
        .collect();
    let mut taken = vec![false; old.len()];
    let lines: Vec<String> = list
        .iter()
        .map(|t| {
            let same = old.iter().enumerate().position(|(j, (_, _, o))| o.value == t.value && !taken.get(j).copied().unwrap_or(true));
            let again = same.and_then(|j| {
                if let Some(x) = taken.get_mut(j) {
                    *x = true;
                }
                written_again(&old.get(j)?.1, &t.kind)
            });
            again.unwrap_or_else(|| if t.kind.is_empty() { format!("{prop}:{}", t.value) } else { format!("{prop};TYPE={}:{}", t.kind, t.value) })
        })
        .collect();
    let at = old.first().map_or(extra.len(), |(i, _, _)| *i);
    for (i, _, _) in old.iter().rev() {
        drop_line(extra, *i);
    }
    let at = at.min(extra.len());
    extra.splice(at..at, lines);
}
