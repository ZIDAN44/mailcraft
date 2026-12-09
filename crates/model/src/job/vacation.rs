//! Automatic replies, as the server keeps them.

use serde::{Deserialize, Serialize};

/// Automatic replies (out of office): sent once per sender while on, between the dates when
/// set. Kept on the server, so they work while this computer is off.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vacation {
    pub enabled: bool,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub text: String,
    /// First and last day (`YYYY-MM-DD`), when limited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// The moments they start and stop, to the second (UTC, `YYYY-MM-DDTHH:MM:SSZ`, [`moment`]),
    /// when limited: what Exchange and JMAP keep (Outlook schedules from a day and a time, issue
    /// #330), and what's written when set. `from` and `until` are then the days they fall on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    /// Exchange and JMAP (issue #330): the server keeps a reply formatted (HTML: bold, links, a
    /// picture) that `text` shows only the words of. Saved with its words unchanged, it's kept as
    /// the server has it; changed, it's written as the text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub formatted: bool,
    /// Exchange: the reply to people outside the organisation, when it isn't the same as `text`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external: Option<String>,
    /// Exchange: who outside the organisation gets a reply: `all` (the default, empty), `known`
    /// (the user's contacts only) or `none`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub outside: String,
    /// IMAP (Sieve, issue #243): these are the replies another program's filters send (its
    /// script's name), not MailCraft's: shown as they are, and changed in that program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_by: Option<String>,
    /// IMAP (Sieve, issue #243): another program made its filters (this script) the ones that
    /// run, in place of MailCraft's: MailCraft's replies and rules on the server don't run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead: Option<String>,
    /// IMAP (Sieve, issue #330): another program's filters that run with MailCraft's (this
    /// script) send a reply of their own as well, turned on there since. The server sends one at
    /// a time: Pigeonhole then stops the script, sending neither and running no rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also: Option<String>,
}

impl Vacation {
    /// The reply to people outside the organisation.
    pub fn external_text(&self) -> &str {
        self.external.as_deref().unwrap_or(&self.text)
    }
}

/// A moment as [`Vacation::starts`] keeps it (`YYYY-MM-DDTHH:MM:SSZ`), in Unix seconds; `None`
/// for anything else.
pub fn moment(s: &str) -> Option<i64> {
    let s = s.trim();
    let b = s.as_bytes();
    if !s.get(..10).is_some_and(is_day)
        || b.len() != 20
        || b.get(10) != Some(&b'T')
        || b.get(13) != Some(&b':')
        || b.get(16) != Some(&b':')
        || b.get(19) != Some(&b'Z')
    {
        return None;
    }
    let num = |a: usize, z: usize| s.get(a..z).filter(|x| x.bytes().all(|c| c.is_ascii_digit())).and_then(|x| x.parse::<i64>().ok());
    let (y, mo, d, h, m, sec) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if h > 23 || m > 59 || sec > 59 {
        return None;
    }
    let days = crate::dates::days_from_civil(y, u32::try_from(mo).ok()?, u32::try_from(d).ok()?);
    Some(days * 86_400 + h * 3600 + m * 60 + sec)
}

/// A `YYYY-MM-DD` date that is a real day.
pub fn is_day(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return false;
    }
    let num = |a: usize, z: usize| s.get(a..z).filter(|x| x.bytes().all(|c| c.is_ascii_digit())).and_then(|x| x.parse::<u32>().ok());
    match (num(0, 4), num(5, 7), num(8, 10)) {
        (Some(y), Some(m), Some(d)) => y >= 1970 && (1..=crate::dates::month_len(i64::from(y), m)).contains(&i64::from(d)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days() {
        for ok in ["2026-10-15", "2024-02-29", "2000-02-29"] {
            assert!(is_day(ok), "{ok}");
        }
        for bad in ["2026-02-29", "1900-02-29", "2026-13-01", "2026-1-01", "26-10-15", "2026-10-15T00", "", "2026-10-00", "abcd-ef-gh"] {
            assert!(!is_day(bad), "{bad}");
        }
    }

    #[test]
    fn moments() {
        assert_eq!(moment("2026-12-04T14:00:00Z"), Some(1_796_392_800));
        assert_eq!(moment("1970-01-01T00:00:00Z"), Some(0));
        for bad in
            ["2026-12-04T14:00:00", "2026-12-04T24:00:00Z", "2026-12-04T14:00:60Z", "2026-02-30T14:00:00Z", "2026-12-04 14:00:00Z", "", "2026-12-04"]
        {
            assert_eq!(moment(bad), None, "{bad}");
        }
        assert_eq!(moment("2026-12-04T14:00:00Z").map(crate::dates::utc_stamp).as_deref(), Some("2026-12-04T14:00:00Z"));
    }
}
