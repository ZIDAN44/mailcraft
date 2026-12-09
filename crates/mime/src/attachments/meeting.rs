//! Whether a message is a meeting's mail (iMIP, RFC 6047 §2.4): the method of the calendar it
//! carries, for the list to mark an invitation as Outlook does (issue #424).

use mail_parser::{Encoding, MessagePart};
use mailcraft_model::Meeting;

/// The most parts looked at (a message of thousands of parts is hostile, not a meeting's).
const PARTS_MAX: usize = 64;
/// The most of a calendar read for its `METHOD` line when its type doesn't say it.
const READ_MAX: usize = 16 * 1024;

/// What meeting's mail `m` is: its first `text/calendar` part's (or `.ics` file's) method, as
/// its type says (`method=REQUEST`) or else as the calendar says (`METHOD:REQUEST`).
pub(crate) fn meeting_of(m: &mail_parser::Message<'_>) -> Meeting {
    m.root().parts().take(PARTS_MAX).find_map(method_of).map_or(Meeting::None, |method| Meeting::of_method(&method))
}

fn method_of(p: MessagePart<'_>) -> Option<String> {
    let ct = p.content_type();
    let calendar = ct.is_some_and(|c| c.ctype().eq_ignore_ascii_case("text") && c.subtype().is_some_and(|s| s.eq_ignore_ascii_case("calendar")))
        || p.attachment_name().is_some_and(|n| n.to_ascii_lowercase().ends_with(".ics"));
    if !calendar {
        return None;
    }
    if let Some(method) = ct.and_then(|c| c.attribute("method")).filter(|m| !m.trim().is_empty()) {
        return Some(method.to_string());
    }
    let method = head(p).lines().find_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.trim().eq_ignore_ascii_case("METHOD").then(|| value.trim().to_string())
    });
    Some(method.unwrap_or_default())
}

/// The start of a calendar part, at most [`READ_MAX`] bytes of it, its transfer encoding undone
/// for that much alone: a calendar of megabytes isn't decoded whole for a line near its top. Its
/// `METHOD` line is ASCII in any charset that writes it so; a UTF-16 one's NULs are dropped.
pub(crate) fn head(p: MessagePart<'_>) -> String {
    let raw = p.raw_body();
    let bytes: Vec<u8> = match p.encoding() {
        Encoding::Base64 => {
            // Whole groups of four, past the line breaks: three bytes each.
            let mut chars: Vec<u8> = raw.iter().copied().filter(|b| !b.is_ascii_whitespace()).take(READ_MAX / 3 * 4).collect();
            chars.truncate(chars.len() / 4 * 4);
            encodify::base64::LENIENT.decode(&chars).unwrap_or_default()
        }
        _ => raw.get(..READ_MAX).unwrap_or(raw).to_vec(),
    };
    String::from_utf8_lossy(&bytes).replace('\0', "")
}
