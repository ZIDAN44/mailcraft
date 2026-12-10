//! What MailCraft reads of mail-parser's parts: the files a message carries, a part's bytes, and
//! its header fields as written.

use std::borrow::Cow;

use mail_parser::{Charset, DecodeProblems, Encoding, MessagePart, MessageRef, PartKind, PartRole};

/// The parts of `m` (not those of the messages attached to it) the attachment bar lists, in the
/// order they come: mail-parser's attachments (RFC 8621), and also a picture, sound or video the
/// body shows in both its text and HTML versions, which RFC 8621 leaves out of the attachments
/// but which the reading pane finds its `cid:` pictures among, and a part in no list at all, so
/// nothing a message carries goes unseen.
pub(crate) fn files_of<'m>(m: MessageRef<'m>) -> impl Iterator<Item = MessagePart<'m>> {
    m.parts().filter(|p| p.is_attachment() || matches!(p.role(), PartRole::MediaBody | PartRole::Dropped))
}

/// A part's bytes as the reading pane takes them: a text part's text (read in its charset, as
/// UTF-8), any other's bytes with the transfer encoding undone (an attached message's source),
/// and nothing for a multipart.
pub(crate) fn contents<'m>(p: MessagePart<'m>) -> Cow<'m, [u8]> {
    match p.kind() {
        PartKind::Text | PartKind::Html => {
            let charset = p.content_type().and_then(|c| c.attribute("charset")).and_then(|c| Charset::from_label(c.as_bytes())).unwrap_or_default();
            match text_bytes(p) {
                Cow::Borrowed(b) => match charset.decode(b) {
                    Cow::Borrowed(t) => Cow::Borrowed(t.as_bytes()),
                    Cow::Owned(t) => Cow::Owned(t.into_bytes()),
                },
                Cow::Owned(b) => Cow::Owned(charset.decode_owned(b).into_bytes()),
            }
        }
        PartKind::Multipart => Cow::Borrowed(&[]),
        PartKind::Binary | PartKind::InlineBinary => base64_before_footer(p).map_or_else(|| p.decoded(), Cow::Owned),
        PartKind::Message(_) => p.decoded(),
    }
}

/// A base64 part's bytes when words follow its base64: what follows isn't the part's (a footer
/// a mail gateway writes into the message's last part, "Scanned by …"). mail-parser decoded on
/// past it, and the footer's letters came out at the end of the file (#260). Base64 ends at its
/// padding (RFC 2045: "=" is used only at the end of the data), and a program writes it in
/// lines of one width, the last one shorter: a line after that one is another piece only when
/// it ends in padding too (a program that writes it in padded pieces, one after another), so a
/// word alone on its line after a file with no padding (one in three files has none) isn't read
/// as base64. `None` for any other part, which mail-parser decodes as it is: nothing but base64,
/// words from its start (text sent as base64 by mistake, which mail-parser's reading, or its
/// source, shows best), or more lines of the file's width after the words (a damaged line in
/// the file, which mail-parser's reading passes over).
pub(crate) fn base64_before_footer(p: MessagePart<'_>) -> Option<Vec<u8>> {
    if p.encoding() != Encoding::Base64 {
        return None;
    }
    let lines = || p.raw_body().split(|&b| b == b'\n').map(<[u8]>::trim_ascii).filter(|l| !l.is_empty());
    // Words, with their spaces and stops, aren't base64.
    let base64_line = |line: &[u8]| line.iter().all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
    // Found before the lines are gathered: most parts have none.
    let footer = lines().position(|l| !base64_line(l))?;
    let lines: Vec<&[u8]> = lines().collect();
    let (data, after) = lines.split_at(footer);
    // A program's lines are longer than this (they hold 12 bytes and more), unless the file is
    // tiny; a word or two from the start is text sent as base64 by mistake.
    let width = data.first().map(|l| l.len()).filter(|&w| w >= 16)?;
    if after.iter().any(|l| l.len() == width && base64_line(l)) {
        return None;
    }
    let mut out = Vec::new();
    let mut rest = data;
    while let Some(first) = rest.first() {
        // A piece: lines as long as its first, up to a shorter one or its padding.
        let w = first.len();
        let mut n = 0;
        for (i, l) in rest.iter().enumerate() {
            if i > 0 && l.len() > w {
                break;
            }
            n = i + 1;
            if l.len() < w || l.contains(&b'=') {
                break;
            }
        }
        let (mut piece, mut next) = rest.split_at(n);
        // Whole, its padding only at its end.
        let whole = |chars: &[u8]| {
            chars.len().is_multiple_of(4)
                && chars.iter().position(|&b| b == b'=').is_none_or(|i| i + 2 >= chars.len() && chars.iter().skip(i).all(|&b| b == b'='))
        };
        // Its shorter last line not whole with the rest (a word after a file whose lines are all
        // as long): the piece ends before it, and so does the file.
        if !whole(&piece.concat())
            && let Some((_, full)) = piece.split_last().filter(|(_, full)| !full.is_empty() && whole(&full.concat()))
        {
            piece = full;
            next = &[];
        }
        let chars = piece.concat();
        // After the first, a piece is padded.
        if !whole(&chars) || (!out.is_empty() && !chars.ends_with(b"=")) {
            break;
        }
        let Ok(bytes) = encodify::base64::LENIENT.decode(&chars) else { break };
        out.extend_from_slice(&bytes);
        rest = next;
    }
    (!out.is_empty()).then_some(out)
}

/// A text part's bytes, the transfer encoding undone. One whose base64 can't be read is its
/// source as it came: text sent as base64 by mistake stays readable (mail-parser decodes what
/// it can of it, passing over what isn't base64, which turns such text into noise).
fn text_bytes(p: MessagePart<'_>) -> Cow<'_, [u8]> {
    if p.encoding() != Encoding::Base64 {
        return p.decoded();
    }
    // A footer after its base64 isn't the text's, nor a sign it was never base64.
    if let Some(bytes) = base64_before_footer(p) {
        return Cow::Owned(bytes);
    }
    match p.decoded_checked() {
        (_, problems) if problems.contains(DecodeProblems::MALFORMED_TRANSFER_ENCODING) => Cow::Borrowed(p.raw_body()),
        (bytes, _) => bytes,
    }
}

/// A text file's bytes as they were sent, only the transfer encoding undone: [`contents`] gives
/// a `text/*` part as text, read in its charset or, with none, as UTF-8 with any other byte
/// replaced, so a file in Latin-1 or Windows-1252 would be saved changed. `None` for other
/// parts, whose bytes are already these.
pub(crate) fn sent_bytes(p: MessagePart<'_>) -> Option<Vec<u8>> {
    p.is_text().then(|| text_bytes(p).into_owned())
}

/// The value of a message's last `name` header field as written (folding and all), when it is
/// UTF-8.
pub(crate) fn header_raw<'m>(m: MessageRef<'m>, name: &str) -> Option<&'m str> {
    m.headers().get(name).and_then(|h| std::str::from_utf8(h.raw_value()).ok())
}

/// The value of a message's first (topmost) `name` header field as written, when it is UTF-8:
/// the one the receiving server added, where a lower one may be the sender's own.
pub(crate) fn header_top<'m>(m: MessageRef<'m>, name: &str) -> Option<&'m str> {
    m.headers().all(name).next().and_then(|h| std::str::from_utf8(h.raw_value()).ok())
}

/// The value of the first `name` header field above the topmost `Received`, when it is UTF-8:
/// one the receiving server wrote after taking the message. Everything under that `Received`
/// came with the message, so a sender could have written it; nothing above it. A message with no
/// `Received` at all gives `None`: no server took it (a file opened, one put in a folder), so
/// nothing says a server wrote the field.
pub(crate) fn header_above_received<'m>(m: MessageRef<'m>, name: &str) -> Option<&'m str> {
    let mut found = None;
    for h in m.headers().iter() {
        let n = h.raw_name().trim();
        if n.eq_ignore_ascii_case("Received") {
            return found.and_then(|v| std::str::from_utf8(v).ok());
        }
        if found.is_none() && n.eq_ignore_ascii_case(name) {
            found = Some(h.raw_value());
        }
    }
    None
}
