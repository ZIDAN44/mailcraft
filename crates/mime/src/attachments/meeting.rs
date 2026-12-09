//! Whether a message is a meeting's mail (iMIP, RFC 6047 §2.4): the method of the calendar it
//! carries, for the list to mark an invitation as Outlook does (issue #424).

use mail_parser::{MessagePart, PartKind};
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
    let text = match p.kind() {
        PartKind::Text => p.text().map(|t| t.to_string()).unwrap_or_default(),
        _ => String::from_utf8_lossy(&crate::parts::contents(p)).into_owned(),
    };
    let end = text.char_indices().map(|(i, _)| i).take_while(|i| *i <= READ_MAX).last().unwrap_or(0);
    let head = if text.len() <= READ_MAX { text.as_str() } else { text.get(..end).unwrap_or_default() };
    let method = head.lines().find_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.trim().eq_ignore_ascii_case("METHOD").then(|| value.trim().to_string())
    });
    Some(method.unwrap_or_default())
}
