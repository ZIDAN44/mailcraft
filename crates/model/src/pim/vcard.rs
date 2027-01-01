//! vCard (RFC 6350; 3.0 files read too): the people in an address book.
//!
//! The fields MailCraft shows and edits are read into a [`Card`]; every other property is kept
//! as written so editing a card from a server loses nothing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

mod details;
mod encoding;
mod reading;
#[cfg(test)]
mod tests;
mod writing;

pub use reading::parse;
pub use writing::{property_lines, write};

/// A typed value (an address or number with its kind: `work`, `home`, `cell`…).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Typed {
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
}

/// A postal address with its kind (`work`, `home`, or empty for another), as vCard's `ADR`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostalAddress {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// Street and number (lines kept with `\n`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub street: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub city: String,
    /// State or province.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub region: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub postcode: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub country: String,
}

impl PostalAddress {
    pub fn is_empty(&self) -> bool {
        [&self.street, &self.city, &self.region, &self.postcode, &self.country].iter().all(|x| x.trim().is_empty())
    }

    /// On one line: street, postcode and city, region, country.
    pub fn one_line(&self) -> String {
        let town = format!("{} {}", self.postcode.trim(), self.city.trim()).trim().to_string();
        [self.street.replace('\n', ", ").trim().to_string(), town, self.region.trim().to_string(), self.country.trim().to_string()]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Placeholder year Exchange stores for a birthday entered as day and month only.
const NO_YEAR: &str = "1604";

/// A birthday as written (`YYYY-MM-DD`, or `--MM-DD` without the year), from vCard's `BDAY`
/// (`19900401`, `1990-04-01`, `--0401`, a date and time) or from Exchange, whose placeholder
/// year means "no year": `None` when it isn't a date.
pub fn birthday_of(v: &str) -> Option<String> {
    let v = v.trim();
    let v = v.split('T').next().unwrap_or(v);
    let digits: String = v.chars().filter(char::is_ascii_digit).collect();
    let (year, rest) = if v.starts_with("--") { (None, digits.as_str()) } else { (Some(digits.get(..4)?), digits.get(4..)?) };
    let year = year.filter(|y| *y != NO_YEAR);
    let month: u32 = rest.get(..2)?.parse().ok()?;
    let day: u32 = rest.get(2..4)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(match year {
        Some(y) => format!("{y}-{month:02}-{day:02}"),
        None => format!("--{month:02}-{day:02}"),
    })
}

/// The `YYYY-MM-DD` to send to Exchange: a day-and-month birthday gets the placeholder year.
pub fn birthday_for_exchange(v: &str) -> Option<String> {
    let b = birthday_of(v)?;
    Some(match b.strip_prefix("--") {
        Some(day) => format!("{NO_YEAR}-{day}"),
        None => b,
    })
}

/// A person or organisation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub uid: String,
    /// The name as shown (`FN`).
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub given: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub family: String,
    /// The rest of `N` as written (additional names; prefixes; suffixes: `Marie;Dr.;Jr.`),
    /// written back after the family and given names.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name_rest: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emails: Vec<Typed>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phones: Vec<Typed>,
    /// The company, `ORG`'s first part.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub org: String,
    /// The department: `ORG`'s units after the company, one after another (`Story, Animation`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub department: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Postal addresses: work, home, other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<PostalAddress>,
    /// `YYYY-MM-DD` (or `--MM-DD`); empty when not known.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub birthday: String,
    /// Other properties, as written (unfolded content lines).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<String>,
    /// The addresses' and numbers' lines as written (`item1.TEL;TYPE=WORK,FAX;PREF=1:…`), by
    /// property and value (`TEL:+1 555 0100`): written back so, with all their types, their
    /// preference and their group, while they're of the kind read from them. The lines of the
    /// name, the organization, the job title, the note and the birthday by property alone
    /// (`ORG`): written back as they were while they still say what the card does.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub as_written: BTreeMap<String, String>,
    /// `3.0` for a card read as vCard 3.0, written back so: the lines kept as written are 3.0's
    /// (a photo's `ENCODING=b`, `TYPE=pref`), which a 4.0 card can't hold. Else 4.0.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
}

impl Card {
    /// The name to show: `FN`, else the parts of `N`, else the first address.
    pub fn display(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_string();
        }
        let n = format!("{} {}", self.given.trim(), self.family.trim()).trim().to_string();
        if !n.is_empty() {
            return n;
        }
        self.emails.first().map(|e| e.value.clone()).unwrap_or_default()
    }

    /// The name a list sorted by last name files someone under (issue #244): the family name
    /// and then the given one, from `N`; else the name shown read as "Given Family" (its last
    /// word first) or "Family, Given" (as it is). A company's card (its name is its company's)
    /// and an address alone are filed as they are.
    pub fn last_name_first(&self) -> String {
        let family = self.family.trim();
        if !family.is_empty() {
            return format!("{family} {}", self.given.trim()).trim_end().to_string();
        }
        let shown = self.display();
        let org = self.org.trim();
        if (self.name.trim().is_empty() && self.given.trim().is_empty()) || (!org.is_empty() && shown.eq_ignore_ascii_case(org)) {
            return shown;
        }
        if let Some((family, given)) = shown.split_once(',') {
            return format!("{} {}", family.trim(), given.trim()).trim().to_string();
        }
        match shown.rsplit_once(char::is_whitespace) {
            Some((given, family)) => format!("{} {}", family.trim(), given.trim()),
            None => shown,
        }
    }

    /// Whether the card matches a search (name, organisation and department or any address,
    /// case-insensitive).
    pub fn matches(&self, q: &str) -> bool {
        self.matches_search(&CardSearch::new(q))
    }

    /// [`Card::matches`], the search made ready once for many cards.
    pub fn matches_search(&self, q: &CardSearch) -> bool {
        let lower = q.lower.as_str();
        lower.is_empty()
            || self.display().to_lowercase().contains(lower)
            || self.org.to_lowercase().contains(lower)
            || self.department.to_lowercase().contains(lower)
            || self.emails.iter().any(|e| e.value.to_lowercase().contains(lower))
            || self.phones.iter().any(|p| p.value.replace(' ', "").contains(q.digits.as_str()))
    }

    /// Whether the card matches a search of the address book as People does it: as
    /// [`Card::matches_search`], or by its job title or what its notes say (issue #615).
    /// Not for picking who a message goes to: a few letters are in many a note.
    pub fn matches_with_notes(&self, q: &CardSearch) -> bool {
        self.matches_search(q) || [&self.title, &self.note].iter().any(|x| x.to_lowercase().contains(q.lower.as_str()))
    }
}

/// A search of the address book, made ready once: lower-cased and trimmed, and without its
/// spaces for phone numbers.
pub struct CardSearch {
    lower: String,
    digits: String,
}

impl CardSearch {
    pub fn new(q: &str) -> CardSearch {
        let lower = q.trim().to_lowercase();
        let digits = lower.replace(' ', "");
        CardSearch { lower, digits }
    }
}
