//! The tags of a message's HTML where a browser reads them, which is where the text converter's
//! parser does (html5ever's): one read otherwise here hid what's nested after it from the limits.

use std::ops::Range;

use mailcraft_model::work::scanned;

/// Elements whose text isn't tags, up to their own end tag (`plaintext` has none).
const RAW: [&str; 9] = ["script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes", "plaintext"];

/// A tag of a message's HTML.
pub(super) struct Tag<'a> {
    /// Lowercase.
    pub(super) name: &'a str,
    /// It ends an element.
    pub(super) end: bool,
    /// What follows is text, up to its own end tag ([`RAW`]).
    pub(super) text: bool,
    /// It's in a drawing (`<svg>`, `<math>`), or is one.
    pub(super) drawn: bool,
    /// It'd be text that follows, had it not been written as ended in a drawing.
    pub(super) ended: bool,
}

/// The tags of `html` in order, outside comments and the text of elements that hold no tags
/// ([`RAW`]), each with where it is; and its comments, and a tag left open at its end, as `None`.
/// Linear in `html`.
pub(super) fn pieces(html: &str, mut each: impl FnMut(Option<Tag<'_>>, Range<usize>) -> bool) {
    let b = html.as_bytes();
    let mut at = 0;
    let mut raw: Option<&'static str> = None;
    let mut script = Script::default();
    let mut drawings = 0usize;
    while let Some(lt) = b.get(at..).and_then(|r| scanned(r, r.iter().position(|&c| c == b'<'))).map(|p| p + at) {
        let next = b.get(lt + 1).copied().unwrap_or_default();
        if raw.is_none() && (matches!(next, b'!' | b'?') || next == b'/' && b.get(lt + 2).is_some_and(|c| !c.is_ascii_alphabetic())) {
            let end = comment_end(b, lt).unwrap_or(b.len());
            if !each(None, lt..end) {
                return;
            }
            at = end;
            continue;
        }
        let end = next == b'/';
        let start = lt + 1 + usize::from(end);
        // Not a tag (`<` and no letter), or, inside a raw text element, not its own end tag: on
        // from the next byte, before its end is looked for. Looked for first, a megabyte of
        // `<<<<` was read from each `<` to the end of the message, and took minutes.
        let named = b.get(start).is_some_and(u8::is_ascii_alphabetic);
        let mut ends_raw = |r: &str| end && b.get(start..).is_some_and(|s| is_name(s, r)) && (r != "script" || script.ends(b, lt));
        if !named || raw.is_some_and(|r| r == "plaintext" || !ends_raw(r)) {
            at = lt + 1;
            continue;
        }
        let name_len = b.get(start..).map_or(0, |r| r.iter().take_while(|c| !ends_name(**c)).count());
        // (Cut where letters are: what ends a name is one of them.)
        let name = html.get(start..start + name_len).unwrap_or_default().to_ascii_lowercase();
        // The tag's end, past quoted values (a `>` in one doesn't end it), as a browser finds it.
        // One left open is none.
        let Some(after) = crate::html::tag_end(b, lt + 1).map(|close| (close + 1).min(b.len())) else {
            each(None, lt..b.len());
            return;
        };
        let drawing = matches!(name.as_str(), "svg" | "math");
        let drawn = drawing || drawings > 0;
        raw = RAW.into_iter().find(|r| !end && *r == name);
        let ended = drawn && !end && (drawing || raw.is_some()) && written_ended(html.get(lt..after).unwrap_or_default());
        raw = raw.filter(|_| !ended);
        if drawing && end {
            drawings = drawings.saturating_sub(1);
        } else if drawing && !ended {
            drawings += 1;
        }
        script = Script { at: after, ..Script::default() };
        if !each(Some(Tag { name: &name, end, text: raw.is_some(), drawn, ended: ended && !drawing }), lt..after) {
            return;
        }
        at = after;
    }
}

/// Whether `tag` is written as ended (`<path/>`).
fn written_ended(tag: &str) -> bool {
    tag.ends_with("/>") && crate::html::attributes(tag).1.last().is_none_or(|a| a.quoted || a.value.end + 1 < tag.len())
}

/// What ends a tag's name: a space, `/` or `>`.
fn ends_name(c: u8) -> bool {
    matches!(c, b'\t' | b'\n' | b'\r' | 0x0C | b' ' | b'/' | b'>')
}

/// Whether `rest` starts with the tag name `name`, whatever its case, all of it.
pub(super) fn is_name(rest: &[u8], name: &str) -> bool {
    rest.get(..name.len()).is_some_and(|n| n.eq_ignore_ascii_case(name.as_bytes())) && rest.get(name.len()).is_some_and(|c| ends_name(*c))
}

/// Where the comment at `lt` ends, past its end; or what's read as one: a declaration, `<?…>`,
/// `</ …>`. `None` when it's left open.
fn comment_end(b: &[u8], lt: usize) -> Option<usize> {
    let rest = b.get(lt..)?;
    if !rest.starts_with(b"<!--") {
        return scanned(rest, rest.iter().position(|&c| c == b'>')).map(|e| lt + e + 1);
    }
    // `<!-->` and `<!--->` are empty ones.
    if rest.get(4) == Some(&b'>') {
        return Some(lt + 5);
    }
    if rest.get(4..6) == Some(b"->") {
        return Some(lt + 6);
    }
    let text = rest.get(4..)?;
    let end = text.windows(3).enumerate().find_map(|(i, w)| match w {
        b"-->" => Some(i + 3),
        b"--!" if text.get(i + 3) == Some(&b'>') => Some(i + 4),
        _ => None,
    });
    scanned(text, end).map(|e| lt + 4 + e)
}

/// How far a script was read: one in a comment of its own (`<!-- <script>`) isn't ended by the
/// next `</script>`, which ends that.
#[derive(Clone, Copy, Default)]
struct Script {
    at: usize,
    in_comment: bool,
    in_script: bool,
}

impl Script {
    /// Whether the end tag at `lt` ends the script.
    fn ends(&mut self, b: &[u8], lt: usize) -> bool {
        while self.at < lt {
            let rest = b.get(self.at..).unwrap_or_default();
            if !self.in_comment && rest.starts_with(b"<!--") {
                // (Its own dashes may end it: `<!-->`.)
                self.in_comment = true;
                self.at += 2;
            } else if self.in_comment && rest.starts_with(b"-->") {
                (self.in_comment, self.in_script) = (false, false);
                self.at += 3;
            } else {
                self.in_script |= self.in_comment && rest.first() == Some(&b'<') && is_name(rest.get(1..).unwrap_or_default(), "script");
                self.at += 1;
            }
        }
        let ends = !self.in_script;
        self.in_script = false;
        self.at = self.at.max(lt + 1);
        ends
    }
}

#[cfg(test)]
mod tests;
