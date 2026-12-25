//! The app id a Start menu shortcut carries (issue #467), read from the `.lnk` file itself:
//! Windows' own way of asking (its property store) needs `unsafe`. The format is Microsoft's
//! published one ([MS-SHLLINK], and [MS-PROPSTORE] for the block the id is in). A file that
//! isn't as they say has no id.

use std::io::Read;
use std::path::Path;

/// The most of a shortcut read; one is a few kilobytes.
const MAX: u64 = 1 << 20;
/// The header's size, which every shortcut starts with.
const HEADER: usize = 0x4C;
/// `System.AppUserModel`'s property set, as its bytes are in the file, and the id's number in it.
const APP_USER_MODEL: [u8; 16] = [0x55, 0x28, 0x4C, 0x9F, 0x79, 0x9F, 0x39, 0x4B, 0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3];
const ID: u32 = 5;
/// The extra block that holds properties.
const PROPERTY_STORE: u32 = 0xA000_0009;
/// A text value's type (`VT_LPWSTR`).
const TEXT: u16 = 0x1F;

/// The app id the shortcut at `path` carries; `None` for one without, or that can't be read.
pub fn app_id(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX).read_to_end(&mut bytes).ok()?;
    app_id_in(&bytes)
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The first `size` bytes of `b` (a size its own first four bytes gave), past the first `skip`,
/// and what follows them.
fn sized(b: &[u8], skip: usize) -> Option<(&[u8], &[u8])> {
    let size = usize::try_from(u32_at(b, 0)?).ok()?;
    Some((b.get(skip..size)?, b.get(size..)?))
}

fn app_id_in(b: &[u8]) -> Option<String> {
    if u32_at(b, 0)? != u32::try_from(HEADER).ok()? {
        return None;
    }
    let flags = u32_at(b, 0x14)?;
    let has = |bit: u32| flags & (1 << bit) != 0;
    let mut rest = b.get(HEADER..)?;
    // What it points to: a list of ids, then where the file is.
    if has(0) {
        rest = rest.get(2 + usize::from(u16_at(rest, 0)?)..)?;
    }
    if has(1) {
        rest = sized(rest, 4)?.1;
    }
    // Its texts (name, relative path, working folder, arguments, icon), each with its length.
    let width = if has(7) { 2 } else { 1 };
    for _ in (2..=6).filter(|bit| has(*bit)) {
        rest = rest.get(2 + usize::from(u16_at(rest, 0)?) * width..)?;
    }
    // The extra blocks, the properties among them; one shorter than its own head ends them.
    while u32_at(rest, 0)? >= 8 {
        let (block, after) = sized(rest, 4)?;
        if u32_at(block, 0)? == PROPERTY_STORE {
            return id_in_store(block.get(4..)?);
        }
        rest = after;
    }
    None
}

/// The app id among a property store's sets.
fn id_in_store(mut sets: &[u8]) -> Option<String> {
    // Each: its size, "1SPS", whose properties they are, then the values.
    while u32_at(sets, 0)? >= 24 {
        let (set, after) = sized(sets, 4)?;
        if set.starts_with(b"1SPS") && set.get(4..20)? == APP_USER_MODEL {
            let mut values = set.get(20..)?;
            // Each: its size, its number, a byte kept free, its type and its text's length.
            while u32_at(values, 0)? >= 17 {
                let (value, next) = sized(values, 4)?;
                if u32_at(value, 0)? == ID && u16_at(value, 5)? == TEXT {
                    let chars = usize::try_from(u32_at(value, 9)?).ok()?;
                    let text = value.get(13..13usize.checked_add(chars.checked_mul(2)?)?)?;
                    let units: Vec<u16> = text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0).collect();
                    return String::from_utf16(&units).ok();
                }
                values = next;
            }
        }
        sets = after;
    }
    None
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A shortcut as Windows Installer makes one: an id list, texts, a block to pass over, then
    /// the properties, with `id` for its app id (none: another property alone).
    pub(in crate::platform::toast) fn shortcut(id: Option<&str>) -> Vec<u8> {
        let sized = |body: Vec<u8>| [u32::try_from(body.len() + 4).unwrap().to_le_bytes().to_vec(), body].concat();
        let text = |number: u32, s: &str| {
            let units: Vec<u8> = s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            let chars = u32::try_from(units.len() / 2).unwrap().to_le_bytes();
            sized([&number.to_le_bytes()[..], &[0, 0x1F, 0, 0, 0], &chars, &units].concat())
        };
        let set = |whose: [u8; 16], value: Vec<u8>| sized([&b"1SPS"[..], &whose, &value, &[0; 4]].concat());
        let mut store = set([7; 16], text(ID, "someone else's fifth"));
        if let Some(id) = id {
            store.extend(set(APP_USER_MODEL, [text(9, "another"), text(ID, id)].concat()));
        }
        store.extend([0; 4]);
        let mut out = vec![0u8; HEADER];
        out[0] = 0x4C;
        // An id list, a description, a working folder, UTF-16.
        out[0x14] = 0b1001_0101;
        out.extend([3, 0, 9, 9, 9]);
        for s in ["MailCraft email", r"C:\Program Files\MailCraft"] {
            out.extend(u16::try_from(s.len()).unwrap().to_le_bytes());
            out.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        }
        out.extend(sized([&0xA000_0003u32.to_le_bytes()[..], &[1; 12]].concat()));
        out.extend(sized([&PROPERTY_STORE.to_le_bytes()[..], &store].concat()));
        out.extend([0; 4]);
        out
    }

    #[test]
    fn a_shortcuts_app_id_is_read() {
        assert_eq!(app_id_in(&shortcut(Some("ai.storyteller.mailcraft"))).as_deref(), Some("ai.storyteller.mailcraft"));
        assert_eq!(app_id_in(&shortcut(None)), None);
        assert_eq!(app_id(Path::new(r"C:\no such\MailCraft.lnk")), None);
    }

    /// Cut short anywhere, or any byte of it another: no id or some text, never a panic.
    #[test]
    fn a_damaged_shortcut_is_harmless() {
        let whole = shortcut(Some("io.github.zidan44.MailCraft"));
        for n in 0..whole.len() {
            let _ = app_id_in(&whole[..n]);
            for v in [0, 1, 0x7F, 0xFF] {
                let mut b = whole.clone();
                b[n] = v;
                let _ = app_id_in(&b);
            }
        }
    }

    /// The Start menu's own shortcuts, as Windows says their ids are (run by hand:
    /// `MAILCRAFT_SHORTCUTS` a file of lines `path|id`).
    #[test]
    #[ignore = "needs a list of this computer's shortcuts in MAILCRAFT_SHORTCUTS"]
    fn real_shortcuts_ids_are_what_windows_says() {
        let list = std::fs::read_to_string(std::env::var("MAILCRAFT_SHORTCUTS").unwrap()).unwrap();
        let lines: Vec<(&str, &str)> = list.lines().filter_map(|l| l.trim_start_matches('\u{feff}').split_once('|')).collect();
        assert!(!lines.is_empty());
        for (path, id) in lines {
            assert_eq!(app_id(Path::new(path)).unwrap_or_default(), id, "{path}");
        }
    }
}
