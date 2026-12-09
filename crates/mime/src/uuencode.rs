//! Files written into a message's text with uuencode (found with issue #260): an old mail
//! program, a news reader or a script puts a file between a `begin 644 name` line and an `end`
//! line, each line between them one length character and up to 60 characters of 6-bit groups.
//! It came before MIME and has no header to find it by, so it's found in the text parts
//! themselves: listed as an attachment ([`files`]), and its lines taken out of the text shown
//! ([`without`]).
//!
//! Only a block that is one from its `begin` to its `end` counts: a line between them that
//! isn't uuencode (a character outside its range, a length past 45 bytes) leaves the whole
//! block as text, so a message that merely says "begin 644 …" stays as it was written.

use std::borrow::Cow;
use std::ops::Range;

/// Most files read from one text.
const MAX_FILES: usize = 64;
/// Most bytes one line holds (uuencode writes 45).
const LINE_MAX: usize = 45;
/// Longest name kept from a `begin` line, in bytes.
const NAME_MAX: usize = 1024;

/// A file written into the text: the name its `begin` line gives, and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UuFile {
    pub name: String,
    pub data: Vec<u8>,
}

/// The files written into `text` with uuencode, in order, each with the bytes of `text` its
/// lines take (its `begin` line to its `end` line, with their line ends). At most [`MAX_FILES`].
pub(crate) fn blocks(text: &str) -> Vec<(Range<usize>, UuFile)> {
    let mut out = Vec::new();
    // Most text has no `begin` at all: nothing else is looked at.
    if !text.contains("begin ") {
        return out;
    }
    let lines: Vec<(usize, &str)> = lines(text).collect();
    let mut i = 0;
    while i < lines.len() && out.len() < MAX_FILES {
        let Some(&(start, line)) = lines.get(i) else { break };
        let Some(name) = begin_name(line) else {
            i += 1;
            continue;
        };
        match block_after(&lines, i + 1) {
            Some((data, end_line)) => {
                let end = lines.get(end_line + 1).map_or(text.len(), |&(at, _)| at);
                out.push((start..end, UuFile { name: name.to_string(), data }));
                i = end_line + 1;
            }
            None => i += 1,
        }
    }
    out
}

/// The files written into `text` with uuencode ([`blocks`]).
pub fn files(text: &str) -> Vec<UuFile> {
    blocks(text).into_iter().map(|(_, f)| f).collect()
}

/// Whether `text` has a file written into it with uuencode.
pub(crate) fn has_file(text: &str) -> bool {
    text.contains("begin ") && !blocks(text).is_empty()
}

/// `text` without the lines of the files written into it ([`blocks`]): what's shown of it.
pub(crate) fn without(text: &str) -> Cow<'_, str> {
    let found = blocks(text);
    if found.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (r, _) in found {
        out.push_str(text.get(from..r.start).unwrap_or_default());
        from = r.end;
    }
    out.push_str(text.get(from..).unwrap_or_default());
    Cow::Owned(out)
}

/// Each line of `text` with the byte it starts at, its line end (`\n` or `\r\n`) left off.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    text.split_inclusive('\n').map(move |l| {
        let start = at;
        at += l.len();
        (start, l.trim_end_matches('\n').trim_end_matches('\r'))
    })
}

/// The name a `begin` line gives: `begin`, a space, the file's mode (three or four octal
/// digits), a space and the name (spaces around it dropped, a path's folders left to the name's
/// own cleaning). `None` when the line isn't one.
fn begin_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("begin ")?;
    let (mode, name) = rest.split_once(' ')?;
    let octal = (3..=4).contains(&mode.len()) && mode.bytes().all(|b| (b'0'..=b'7').contains(&b));
    let name = name.trim();
    (octal && !name.is_empty() && name.len() <= NAME_MAX).then_some(name)
}

/// The bytes of a block whose data lines start at line `first`, and the line its `end` is on:
/// data lines, then (most often) a line of no bytes, then `end`. `None` when a line on the way
/// isn't uuencode, or `end` never comes.
fn block_after(lines: &[(usize, &str)], first: usize) -> Option<(Vec<u8>, usize)> {
    let mut data = Vec::new();
    let mut i = first;
    let mut lines_read = 0usize;
    let mut closed = false;
    while let Some(&(_, line)) = lines.get(i) {
        if line == "end" {
            // `begin` straight before `end` says nothing of a file: it's text.
            return (lines_read > 0 || closed).then_some((data, i));
        }
        if closed {
            // After the line of no bytes, only `end`.
            return None;
        }
        match decode_line(line, &mut data)? {
            0 => closed = true,
            _ => lines_read += 1,
        }
        i += 1;
    }
    None
}

/// The value of a uuencode character: `` ` `` and the space are 0, then `!` to `_`.
fn value(b: u8) -> Option<u8> {
    // `then`, not `then_some`: a byte under the range is never taken from.
    (0x20..=0x60).contains(&b).then(|| (b - 0x20) & 0x3F)
}

/// One data line decoded onto `out`: how many bytes it holds (0 for the line that ends the
/// data, which a mail program may have left empty, its space taken off as trailing). Characters
/// it's short of (trailing spaces taken off on the way) count as 0, as uudecode reads them; a
/// line with a character outside uuencode's, or more bytes than a line holds, isn't one.
fn decode_line(line: &str, out: &mut Vec<u8>) -> Option<usize> {
    let bytes = line.as_bytes();
    let Some((&first, rest)) = bytes.split_first() else { return Some(0) };
    let n = usize::from(value(first)?);
    if n > LINE_MAX {
        return None;
    }
    let groups = n.div_ceil(3);
    // Some encoders add a check character after the groups; more than that isn't uuencode.
    if rest.len() > groups * 4 + 1 || rest.iter().any(|&b| value(b).is_none()) {
        return None;
    }
    let char_at = |i: usize| rest.get(i).copied().and_then(value).unwrap_or(0);
    let mut left = n;
    for g in 0..groups {
        let [a, b, c, d] = [char_at(g * 4), char_at(g * 4 + 1), char_at(g * 4 + 2), char_at(g * 4 + 3)];
        let three = [(a << 2) | (b >> 4), (b << 4) | (c >> 2), (c << 6) | d];
        let take = left.min(3);
        out.extend(three.get(..take).unwrap_or_default());
        left -= take;
    }
    Some(n)
}

#[cfg(test)]
mod tests;
