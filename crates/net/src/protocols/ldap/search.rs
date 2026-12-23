//! What's asked of a directory about people, and who its answers name.

use mailcraft_model::{DirectoryPerson, LdapFilter};

use super::{ber, op, plain};

/// Most people one search returns, as Exchange's directory does, and when all are asked for.
pub const PEOPLE_MAX: usize = 100;
pub const PEOPLE_ALL: usize = 1_000;
/// The most pages read of one search: some people in them may have no address to show.
pub const PAGES_MAX: usize = 20;
/// A page's place in a search, at its longest.
const PLACE_MAX: usize = 8 * 1024;
/// The most addresses of other servers read from one answer.
pub const NAMED_MAX: usize = 64;
/// The paging control's name (RFC 2696).
const PAGED: &[u8] = b"1.2.840.113556.1.4.319";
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
const FIELDS: [&str; 13] = [
    "displayName",
    "cn",
    "givenName",
    "sn",
    "mail",
    "title",
    "department",
    "ou",
    "telephoneNumber",
    "mobile",
    "physicalDeliveryOfficeName",
    "company",
    "o",
];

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

/// The people looked for.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// Where.
    pub base: &'a str,
    /// Named or addressed as this starts, all of it or each of its words ("Lee, Morgan" finds
    /// Morgan Lee); `None`: anyone at all.
    pub query: Option<&'a str>,
    /// Only those the user's own filter takes.
    pub filter: Option<&'a LdapFilter>,
    /// As many as are shown, not only the first.
    pub all: bool,
}

impl Wanted<'_> {
    pub fn most(&self) -> usize {
        if self.all { PEOPLE_ALL } else { PEOPLE_MAX }
    }

    /// The search for them; `None` when `query` has no word.
    pub fn request(&self) -> Option<Vec<u8>> {
        // With an address, and the user's own condition beside what was typed, never inside it.
        let mut parts = vec![present("mail")];
        parts.extend(self.filter.map(encoded));
        let mut most = 1;
        if let Some(query) = self.query {
            parts.push(named(query)?);
            most = i32::try_from(self.most()).unwrap_or(i32::MAX);
        }
        Some(request(self.base, true, most, ber::group(0xa0, &parts), &FIELDS))
    }
}

/// A filter as it's sent (RFC 4511 §4.5.1.7). How deep it nests was capped as it was read.
fn encoded(filter: &LdapFilter) -> Vec<u8> {
    let each = |all: &[LdapFilter]| all.iter().map(encoded).collect::<Vec<_>>();
    let compared = |tag: u8, field: &str, value: &[u8]| ber::group(tag, &[octets(field), ber::element(ber::OCTETS, value)]);
    match filter {
        LdapFilter::And(all) => ber::group(0xa0, &each(all)),
        LdapFilter::Or(all) => ber::group(0xa1, &each(all)),
        LdapFilter::Not(one) => ber::group(0xa2, &[encoded(one)]),
        LdapFilter::Equal(field, value) => compared(0xa3, field, value),
        LdapFilter::Parts(field, start, middle, end) => {
            let start = start.iter().map(|v| ber::element(0x80, v));
            let middle = middle.iter().map(|v| ber::element(0x81, v));
            let end = end.iter().map(|v| ber::element(0x82, v));
            ber::group(0xa4, &[octets(field), ber::group(ber::SEQUENCE, &start.chain(middle).chain(end).collect::<Vec<_>>())])
        }
        LdapFilter::AtLeast(field, value) => compared(0xa5, field, value),
        LdapFilter::AtMost(field, value) => compared(0xa6, field, value),
        LdapFilter::Present(field) => present(field),
        LdapFilter::Like(field, value) => compared(0xa8, field, value),
        LdapFilter::Rule { field, rule, dn, value } => {
            let named = |tag: u8, s: &str| if s.is_empty() { Vec::new() } else { ber::element(tag, s.as_bytes()) };
            let dn = if *dn { ber::element(0x84, &[0xff]) } else { Vec::new() };
            ber::group(0xa9, &[named(0x81, rule), named(0x82, field), ber::element(0x83, value), dn])
        }
    }
}

/// What asks for one page, from `place` on (empty: the first).
pub fn page(place: &[u8]) -> Vec<u8> {
    let size = ber::number(ber::INTEGER, i32::try_from(PEOPLE_MAX).unwrap_or(i32::MAX));
    let value = ber::group(ber::SEQUENCE, &[size, ber::element(ber::OCTETS, place)]);
    ber::group(0xa0, &[ber::group(ber::SEQUENCE, &[ber::element(ber::OCTETS, PAGED), ber::element(ber::OCTETS, &value)])])
}

/// Where the next page starts, from what came beside a page's end; empty: that was the last.
pub fn next_page(controls: &[u8]) -> Vec<u8> {
    let mut all = ber::Reader::new(controls);
    while let Some(control) = all.take(ber::SEQUENCE) {
        let mut control = ber::Reader::new(control);
        if control.take(ber::OCTETS) != Some(PAGED) {
            continue;
        }
        // Whether it has to be understood may come before its value.
        let value = std::iter::from_fn(|| control.next()).find(|(tag, _)| *tag == ber::OCTETS).map(|(_, v)| v).unwrap_or_default();
        let mut value = ber::Reader::new(ber::Reader::new(value).take(ber::SEQUENCE).unwrap_or_default());
        return value.number(ber::INTEGER).and_then(|_| value.take(ber::OCTETS)).filter(|p| p.len() <= PLACE_MAX).unwrap_or_default().to_vec();
    }
    Vec::new()
}

/// The other servers' addresses in an answer, beside the `had` read before.
pub fn addresses(contents: &[u8], had: usize) -> Vec<String> {
    let mut r = ber::Reader::new(contents);
    std::iter::from_fn(|| r.take(ber::OCTETS)).take(NAMED_MAX.saturating_sub(had)).map(|a| plain(a, 1024)).collect()
}

/// The filter's part for people named or addressed as `query` starts.
fn named(query: &str) -> Option<Vec<u8>> {
    let text: String = query.chars().map(|c| if c.is_control() { ' ' } else { c }).take(QUERY_MAX).collect();
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '"')).filter(|w| !w.is_empty()).take(WORDS).collect();
    Some(match words.as_slice() {
        [] => return None,
        [one] => starts(one),
        several => {
            let each: Vec<Vec<u8>> = several.iter().map(|w| starts(w)).collect();
            ber::group(0xa1, &[starts(text.trim()), ber::group(0xa0, &each)])
        }
    })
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
pub struct Found {
    people: Vec<DirectoryPerson>,
    addresses: std::collections::HashSet<String>,
    most: usize,
}

impl Found {
    pub fn up_to(most: usize) -> Found {
        Found { people: Vec::new(), addresses: std::collections::HashSet::new(), most }
    }

    pub fn full(&self) -> bool {
        self.people.len() >= self.most
    }

    /// Add an entry's person, if it has an address; `false`, and not read, when there's no room
    /// for it.
    pub fn take(&mut self, entry: &[u8]) -> bool {
        if self.full() {
            return false;
        }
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
        let company = Some(first("company")).filter(|c| !c.is_empty()).unwrap_or_else(|| first("o"));
        let person = DirectoryPerson {
            name,
            email: String::new(),
            title: first("title"),
            department,
            phone: first("telephonenumber"),
            mobile: first("mobile"),
            office: first("physicaldeliveryofficename"),
            company,
        };
        let addresses = fields.iter().filter(|(n, _)| n == "mail").flat_map(|(_, v)| v);
        let addresses = addresses.filter(|v| v.len() <= ADDRESS_MAX).filter_map(|v| std::str::from_utf8(v).ok()).map(str::trim);
        for email in addresses.filter(|a| is_address(a)).take(ADDRESSES) {
            if self.full() {
                break;
            }
            if self.addresses.insert(email.to_lowercase()) {
                self.people.push(DirectoryPerson { email: email.to_string(), ..person.clone() });
            }
        }
        true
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
