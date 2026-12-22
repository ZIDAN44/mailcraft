//! What's asked of a directory about people, and who its answers name.

use mailcraft_model::DirectoryPerson;

use super::{ber, op, plain};

/// Most people one search returns, as Exchange's directory does.
pub const PEOPLE_MAX: usize = 100;
/// How long the server may look, in seconds: less than it's waited for.
const SECONDS: i32 = 10;
/// The longest search sent, in characters, and the most words of it.
const QUERY_MAX: usize = 256;
const WORDS: usize = 5;
/// The longest name, job title or department, in characters, and address, in bytes.
const FIELD_MAX: usize = 256;
const ADDRESS_MAX: usize = 320;
/// The most of one entry's fields looked at, and of one field's values.
const FIELDS_MAX: usize = 64;
const VALUES_MAX: usize = 32;
/// The most addresses one person is listed under.
const ADDRESSES: usize = 5;

/// Where someone's names and address are (RFC 4519, RFC 4524, RFC 2798).
const NAMED: [&str; 5] = ["cn", "sn", "givenName", "displayName", "mail"];
/// What's asked for of each person.
const WANTED: [&str; 8] = ["displayName", "cn", "givenName", "sn", "mail", "title", "department", "ou"];

fn octets(s: &str) -> Vec<u8> {
    ber::element(ber::OCTETS, s.as_bytes())
}

/// A filter's part that `field` is there.
fn present(field: &str) -> Vec<u8> {
    ber::element(0x87, field.as_bytes())
}

/// A filter's part that any of the names or the address starts with `text`. It goes as a value,
/// whose every character stands for itself: a `*` or a bracket typed is only that.
fn starts(text: &str) -> Vec<u8> {
    let each = NAMED.map(|field| ber::group(0xa4, &[octets(field), ber::group(ber::SEQUENCE, &[ber::element(0x80, text.as_bytes())])]));
    ber::group(0xa1, &each)
}

/// A search: `everything` under `base` or only `base` itself, for `fields`.
fn request(base: &str, everything: bool, most: i32, filter: Vec<u8>, fields: &[&str]) -> Vec<u8> {
    let fields: Vec<Vec<u8>> = fields.iter().map(|f| octets(f)).collect();
    ber::group(
        op::SEARCH,
        &[
            octets(base),
            ber::number(ber::ENUMERATED, if everything { 2 } else { 0 }),
            // Aliases aren't followed.
            ber::number(ber::ENUMERATED, 0),
            ber::number(ber::INTEGER, most),
            ber::number(ber::INTEGER, SECONDS),
            ber::element(ber::BOOLEAN, &[0]),
            filter,
            ber::group(ber::SEQUENCE, &fields),
        ],
    )
}

/// The search for people named or addressed as `query` starts, all of it or each of its words
/// ("Lee, Morgan" finds Morgan Lee); `None` when it has no word. With no `query`: for anyone.
pub fn people(base: &str, query: Option<&str>) -> Option<Vec<u8>> {
    let Some(query) = query else { return Some(request(base, true, 1, present("mail"), &WANTED)) };
    let text: String = query.chars().map(|c| if c.is_control() { ' ' } else { c }).take(QUERY_MAX).collect();
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '"')).filter(|w| !w.is_empty()).take(WORDS).collect();
    let named = match words.as_slice() {
        [] => return None,
        [one] => starts(one),
        several => {
            let each: Vec<Vec<u8>> = several.iter().map(|w| starts(w)).collect();
            ber::group(0xa1, &[starts(text.trim()), ber::group(0xa0, &each)])
        }
    };
    let most = i32::try_from(PEOPLE_MAX).unwrap_or(i32::MAX);
    Some(request(base, true, most, ber::group(0xa0, &[present("mail"), named]), &WANTED))
}

/// What the server says of itself (its root entry), for where its entries are.
pub fn root() -> Vec<u8> {
    request("", false, 1, present("objectClass"), &["defaultNamingContext", "namingContexts"])
}

/// One entry's fields, each with its name in lower case and its values. An entry that can't be
/// read has none.
fn fields(entry: &[u8]) -> Vec<(String, Vec<&[u8]>)> {
    let mut r = ber::Reader::new(entry);
    let Some(list) = r.take(ber::OCTETS).and_then(|_name| r.take(ber::SEQUENCE)) else { return Vec::new() };
    let mut list = ber::Reader::new(list);
    let mut out = Vec::new();
    while let Some(field) = list.take(ber::SEQUENCE).filter(|_| out.len() < FIELDS_MAX) {
        let mut field = ber::Reader::new(field);
        let Some(name) = field.take(ber::OCTETS) else { continue };
        // A set of values.
        let mut set = ber::Reader::new(field.take(0x31).unwrap_or_default());
        let values: Vec<&[u8]> = std::iter::from_fn(|| set.take(ber::OCTETS)).take(VALUES_MAX).collect();
        // Without its options (`cn;lang-de`).
        let name = plain(name, FIELD_MAX).to_ascii_lowercase();
        out.push((name.split(';').next().unwrap_or_default().to_string(), values));
    }
    out
}

/// The people an answer names, each address once.
#[derive(Default)]
pub struct Found {
    people: Vec<DirectoryPerson>,
    addresses: std::collections::HashSet<String>,
}

impl Found {
    /// Add an entry's person, if it has an address; whether there's room for more.
    pub fn take(&mut self, entry: &[u8]) -> bool {
        let fields = fields(entry);
        let first = |name: &str| -> String {
            let values = fields.iter().filter(|(n, _)| n == name).flat_map(|(_, v)| v);
            values.map(|v| plain(v, FIELD_MAX)).find(|v| !v.is_empty()).unwrap_or_default()
        };
        let name = [first("displayname"), first("cn"), format!("{} {}", first("givenname"), first("sn")).trim().to_string()]
            .into_iter()
            .find(|n| !n.is_empty())
            .unwrap_or_default();
        let department = Some(first("department")).filter(|d| !d.is_empty()).unwrap_or_else(|| first("ou"));
        let title = first("title");
        let addresses = fields.iter().filter(|(n, _)| n == "mail").flat_map(|(_, v)| v);
        let addresses = addresses.filter(|v| v.len() <= ADDRESS_MAX).filter_map(|v| std::str::from_utf8(v).ok()).map(str::trim);
        for email in addresses.filter(|a| is_address(a)).take(ADDRESSES) {
            if self.people.len() >= PEOPLE_MAX {
                break;
            }
            if self.addresses.insert(email.to_lowercase()) {
                let (name, title, department) = (name.clone(), title.clone(), department.clone());
                self.people.push(DirectoryPerson { name, email: email.to_string(), title, department });
            }
        }
        self.people.len() < PEOPLE_MAX
    }

    pub fn people(self) -> Vec<DirectoryPerson> {
        self.people
    }
}

/// Whether a `mail` value is one plain address, with nothing that would make it more in a
/// message's header.
fn is_address(a: &str) -> bool {
    let odd = |c: char| {
        c.is_whitespace() || c.is_control() || mailcraft_mime::disguises(c) || matches!(c, '<' | '>' | ',' | ';' | ':' | '\\' | '"' | '(' | ')')
    };
    a.split_once('@').is_some_and(|(who, at)| !who.is_empty() && !at.is_empty() && !at.contains('@')) && !a.contains(odd)
}

/// Where a server says its entries are.
#[derive(Default)]
pub struct Bases {
    default: Option<String>,
    all: Vec<String>,
}

impl Bases {
    pub fn take(&mut self, entry: &[u8]) {
        for (name, values) in fields(entry) {
            let mut values = values.into_iter().map(|v| plain(v, 1024));
            match name.as_str() {
                "defaultnamingcontext" => self.default = values.next().filter(|v| !v.is_empty()),
                "namingcontexts" => self.all.extend(values),
                _ => {}
            }
        }
    }

    /// The one people are most likely under: the server's default, or its first that isn't its own
    /// settings.
    pub fn best(self) -> Option<String> {
        let own = |b: &String| ["cn=config", "cn=schema", "cn=monitor", "cn=changelog"].iter().any(|s| b.to_ascii_lowercase().starts_with(s));
        self.default.or_else(|| self.all.into_iter().find(|b| !own(b)))
    }
}
