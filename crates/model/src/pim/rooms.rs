//! Meeting rooms and equipment an account's server lists (issue #293), to invite as a meeting's
//! guests: the server answers for them, and their free/busy times are asked for as a person's.

use serde::{Deserialize, Serialize};

/// The most rooms kept of one server's list.
pub const ROOMS_MAX: usize = 500;

/// A room or piece of equipment the server lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    /// Its address, invited as a guest.
    pub email: String,
    /// Its name ("Harbour room"); empty when the server gives none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// `ROOM` or `RESOURCE` (equipment), as its invitation names it (`CUTYPE`, RFC 5545 §3.2.3).
    pub cutype: String,
}

impl Room {
    /// Its name, or its address when it has none.
    pub fn shown(&self) -> &str {
        if self.name.trim().is_empty() { &self.email } else { &self.name }
    }
}

/// `rooms` as they're kept: each address once, its name without line breaks or controls, by
/// name, at most [`ROOMS_MAX`].
pub fn tidy(rooms: Vec<Room>) -> Vec<Room> {
    let mut out: Vec<Room> = Vec::new();
    for mut r in rooms {
        r.email = r.email.trim().to_string();
        if !crate::addr::is_valid_email(&r.email) || out.iter().any(|o| o.email.eq_ignore_ascii_case(&r.email)) {
            continue;
        }
        r.name = r
            .name
            .split(|c: char| c.is_whitespace() || c.is_control())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(256)
            .collect();
        out.push(r);
        if out.len() >= ROOMS_MAX {
            break;
        }
    }
    out.sort_by(|a, b| a.shown().to_lowercase().cmp(&b.shown().to_lowercase()).then_with(|| a.email.cmp(&b.email)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(email: &str, name: &str) -> Room {
        Room { email: email.into(), name: name.into(), cutype: "ROOM".into() }
    }

    /// Each address once, a junk one left out, names cleaned, in their names' order.
    #[test]
    fn a_list_is_tidied() {
        let got = tidy(vec![
            room("loft@x.test", "Loft"),
            room(" Harbour@x.test ", "Harbour\nroom"),
            room("harbour@x.test", "Again"),
            room("no address", "Bad"),
        ]);
        let names: Vec<(&str, &str)> = got.iter().map(|r| (r.email.as_str(), r.name.as_str())).collect();
        assert_eq!(names, [("Harbour@x.test", "Harbour room"), ("loft@x.test", "Loft")]);
        assert_eq!(room("a@x.test", " ").shown(), "a@x.test");
    }
}
