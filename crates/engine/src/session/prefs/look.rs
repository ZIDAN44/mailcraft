//! The interface's look kept in the settings: its accent colour and its text size, and what
//! Favorites gathers.

use super::{FolderRole, Prefs};

/// The accent colours offered by name (issue #8), each `(name, #rrggbb)`: MailCraft's teal
/// first. Any other colour can be given as `#rrggbb`.
pub const ACCENTS: [(&str, &str); 8] = [
    ("teal", "#0e7c86"),
    ("blue", "#2563c9"),
    ("indigo", "#4f52b8"),
    ("violet", "#7a4cc2"),
    ("rose", "#b8326a"),
    ("red", "#b83a2c"),
    ("orange", "#b35a14"),
    ("green", "#2a7d3a"),
];

/// The interface's own text size, in percent.
pub const NORMAL_TEXT: u16 = 100;
/// The text sizes File › Options › General offers, in percent.
pub const TEXT_SIZES: [u16; 8] = [80, 90, NORMAL_TEXT, 110, 125, 150, 175, 200];
/// The least and most text size kept, in percent: the keys go no further.
pub const TEXT_SIZE_RANGE: std::ops::RangeInclusive<u16> = 80..=200;

/// The next text size up or down from `percent`, by tens, within [`TEXT_SIZE_RANGE`].
pub fn text_size_step(percent: u16, up: bool) -> u16 {
    let next = if up { (percent / 10).saturating_add(1).saturating_mul(10) } else { percent.saturating_sub(1) / 10 * 10 };
    next.clamp(*TEXT_SIZE_RANGE.start(), *TEXT_SIZE_RANGE.end())
}

pub(super) fn normal_text() -> u16 {
    NORMAL_TEXT
}

pub(super) fn is_normal_text(percent: &u16) -> bool {
    *percent == NORMAL_TEXT
}

/// The text size read from disk: within [`TEXT_SIZE_RANGE`], else the interface's own.
pub(super) fn checked_text_size<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let read = <Option<serde_json::Value> as serde::Deserialize>::deserialize(d)?;
    Ok(read.and_then(|v| v.as_u64()).and_then(|v| u16::try_from(v).ok()).filter(|v| TEXT_SIZE_RANGE.contains(v)).unwrap_or(NORMAL_TEXT))
}

/// An accent as it's kept: a name from [`ACCENTS`] or `#rrggbb` (lower case); `""` for
/// MailCraft's own. `None` when it's neither.
pub fn accent_code(given: &str) -> Option<String> {
    let g = given.trim().to_ascii_lowercase();
    if g.is_empty() || g == "teal" || g == "default" {
        return Some(String::new());
    }
    if ACCENTS.iter().any(|(n, _)| *n == g) {
        return Some(g);
    }
    let hex = g.strip_prefix('#').unwrap_or(&g);
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{hex}"))
}

/// The colour an accent code stands for (`None`: MailCraft's own).
pub fn accent_rgb(code: &str) -> Option<[u8; 3]> {
    let hex = ACCENTS.iter().find(|(n, _)| *n == code).map_or(code, |(_, h)| h);
    let hex = hex.strip_prefix('#')?;
    let byte = |i: usize| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
    Some([byte(0)?, byte(2)?, byte(4)?])
}

impl Prefs {
    /// Whether Favorites has every account's folder of this role together (All Inboxes, All
    /// Sent…), with several accounts; none for a role that has no such row.
    pub(crate) fn all_of_mut(&mut self, role: FolderRole) -> Option<&mut bool> {
        match role {
            FolderRole::Inbox => Some(&mut self.all_inboxes),
            FolderRole::Sent => Some(&mut self.all_sent),
            FolderRole::Trash => Some(&mut self.all_deleted),
            FolderRole::Junk => Some(&mut self.all_junk),
            _ => None,
        }
    }
}
