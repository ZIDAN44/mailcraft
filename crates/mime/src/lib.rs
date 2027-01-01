//! MailCraft MIME handling.
//!
//! * [`summary_from_header`] turns a header block (what sync downloads for every message) into
//!   the message-list [`Summary`].
//! * [`parse`] turns a full message into what the reading pane shows: text (HTML converted to
//!   plain text, so no remote content is ever loaded), the attachment list, and the header
//!   fields needed for replies.
//! * [`build`] serialises a [`Draft`] to RFC 5322 bytes; [`reply`] and [`forward`] prepare drafts
//!   from a message.
//!
//! Parsing uses `mail-parser`, which never panics on malformed input; HTML conversion is
//! additionally fenced with `catch_unwind` and size caps, since mail is hostile input.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod clipboard;
pub use clipboard::windows_clipboard_html;
mod css;
pub mod feed;
mod header;
pub use header::{field_span, header_end, header_field, header_fields, report_type, without_line_end, written_message_id};
pub mod layout;
pub use attachments::office;
pub use rich::markup;
pub mod rich;
pub use outgoing::reply::{QuoteWords, ReplyMode, quoted_body, reply, reply_doc, reply_head_doc};

use mail_builder::MessageBuilder;
use mail_builder::headers::content_type::ContentType;
use mail_builder::mime::MimePart;
use mail_parser::{AddressList, Charset, Message, MessageParser, PartKind, TextList};
use mailcraft_model::thread::norm_id;
use mailcraft_model::{EmailAddress, Flags, MessageKey, Summary};
use serde::{Deserialize, Serialize};

mod attachments;
use attachments::{files, photos, tnef};
mod html;
mod outgoing;
mod parts;
pub mod smime;
pub use smime::pgp;
/// Outlook's RTF bodies for tests (`test-support`).
#[cfg(any(test, feature = "test-support"))]
pub use tnef::fixtures as tnef_fixtures;
mod tables;
pub use tables::{COLUMNS_MAX, Pasted, PastedTable, ROWS_MAX, TABLE_CELLS_MAX, TABLE_CODE_MAX, TableCells, TableChange, kept_table, pasted_tables};
mod trackers;
mod uuencode;
pub use attachments::{
    AttachmentInfo, AttachmentKind, HtmlRefs, MAX_WANTED, PendingFile, TEXT_FIRST, attachment_data, attachment_out, attachment_text,
    attachments_data, attachments_moved, attachments_out, craft_app_for, data_picture, draft_carries_files, index_doc, is_text_first, kind_of,
    part_name, quoted_pictures_given, text_first, text_preview_kind,
};
#[doc(hidden)]
pub use attachments::{IndexStats, index_doc_stats};
pub use attachments::{REACTIONS, is_reaction_text, reaction};
use attachments::{attached, fields, files_of, has_real_attachments, header_raw, reaction_of};
use files::attachment_name;
pub use files::disguises;
pub use files::{harmless_to_open, mime_from_name, runs_code, sanitize_filename, title_filename, title_filename_as, video_extension};
pub use html::SeenText;
use html::hidden::hidden_text_where;
pub use html::hidden::{HIDDEN_WORDS_MIN, hidden_text};
use html::*;
pub use html::*;
pub use outgoing::{
    COPY_HEADER, Draft, InlinePicture, OutAttachment, OutCalendar, REPORT_STATUS, SOURCE_HEADER, STATE_HEADER, SUBJECT_MAX, build, clean_subject,
    draft_state, follows_recipients, new_message_id, same_source, sending_options, with_date, with_subject,
};
use outgoing::{b_addr, b_list, fnv, forward_of};
pub use photos::without_location;
pub use tnef::{
    Tnef, TnefBody, TnefFile, byte_code_page, decode_code_page, decompress_rtf, known_code_page, read_tnef, rtf_body, rtf_wraps_html,
    unsupported_code_page, utf16_code_page,
};
pub use trackers::{SenderCheck, Trackers, clean_link, trackers, tracks_click};
pub use uuencode::{UuFile, files as uuencoded_files};

/// `bytes` read in the character set `charset` names (`iso-8859-1`, `shift_jis`), when it's one
/// known: for showing a source's text that isn't UTF-8 (View message source, issue #27).
pub fn decode_in(charset: &str, bytes: &[u8]) -> Option<String> {
    Charset::from_label(charset.trim().as_bytes()).map(|c| c.decode(bytes).into_owned())
}

/// Longest preview kept in a summary, in characters.
pub const PREVIEW_CHARS: usize = 200;
/// The most of an HTML body read for its preview, in characters.
const PREVIEW_HTML: usize = 64 * 1024;
/// HTML larger than this is cut before conversion (the rest is rarely more than markup).
pub(crate) const HTML_MAX: usize = 4 << 20;
/// What MailCraft writes from a message's HTML, cut at [`HTML_MAX`] first, is read up to this:
/// it's longer than what it's written from (`&` written `&amp;`, values quoted, elements closed,
/// VML made HTML), and cut at [`HTML_MAX`] again, a message under it lost its end (found in
/// review: a newsletter's "Unsubscribe" link). Its work stays a few times that of the message.
pub(crate) const WRITTEN_MAX: usize = HTML_MAX * 8;

/// `html` up to `max` characters.
pub(crate) fn capped(html: &str, max: usize) -> &str {
    match html.char_indices().nth(max) {
        Some((i, _)) => html.get(..i).unwrap_or(html),
        None => html,
    }
}

fn addrs(a: Option<AddressList<'_>>) -> Vec<EmailAddress> {
    a.map(|a| a.mailboxes().filter_map(|x| x.address().map(|e| EmailAddress::new(x.name().unwrap_or_default().trim(), e.trim()))).collect())
        .unwrap_or_default()
}

fn ids(v: Option<TextList<'_>>) -> Vec<String> {
    v.iter().flat_map(|l| l.iter()).map(norm_id).filter(|s| !s.is_empty()).collect()
}

/// Whether a part is HTML (not text standing in for it).
fn is_html(p: &mail_parser::MessagePart<'_>) -> bool {
    matches!(p.kind(), PartKind::Html)
}

/// Collapse whitespace and skip quoted lines and signatures, for the one-line preview.
pub fn preview(text: &str) -> String {
    let mut out = String::with_capacity(PREVIEW_CHARS + 8);
    let mut n = 0usize;
    for line in text.lines() {
        let t = line.trim();
        if t == "--" || t == "-- " {
            break;
        }
        if t.starts_with('>') || t.is_empty() {
            continue;
        }
        for w in t.split_whitespace() {
            if n > 0 {
                out.push(' ');
                n += 1;
            }
            for c in w.chars() {
                if n >= PREVIEW_CHARS {
                    out.push('…');
                    return out;
                }
                out.push(c);
                n += 1;
            }
        }
    }
    out
}

/// Build a summary from a message's header (or its whole source). `fallback_date` is the
/// server's INTERNALDATE, used when the `Date` header is missing or unparseable.
pub fn summary_from_header(raw: &[u8], key: MessageKey, flags: Flags, size: u32, fallback_date: i64) -> Summary {
    let raw = &*readable_headers(raw);
    let Some(m) = MessageParser::default().parse(raw) else {
        return Summary { key, flags, size, date: fallback_date, subject: String::new(), ..Default::default() };
    };
    summary_from_message(&m, key, flags, size, fallback_date)
}

fn summary_from_message(m: &Message<'_>, key: MessageKey, flags: Flags, size: u32, fallback_date: i64) -> Summary {
    let from = addrs(fields::from(m)).into_iter().next().or_else(|| addrs(m.sender()).into_iter().next()).unwrap_or_default();
    let date = fields::date(m).filter(|t| *t > 0).unwrap_or(fallback_date);
    let content_type_multipart_mixed = m
        .root_part()
        .content_type()
        .is_some_and(|c| c.ctype().eq_ignore_ascii_case("multipart") && c.subtype().is_some_and(|s| s.eq_ignore_ascii_case("mixed")));
    let has_attachments =
        has_real_attachments(m) || (files_of(m.root()).next().is_none() && content_type_multipart_mixed && m.text_body().len() == 0);
    // Mail in HTML only: its text as the reading pane's plain text makes it (mail-parser's own
    // runs one table cell into the next: "BANNERFirst block", issue #41), from its start.
    let html_only = m.text_body().next().is_some_and(|p| is_html(&p));
    let text = match m.body_html(0).filter(|_| html_only) {
        Some(h) => html::html_to_words(capped(&h, PREVIEW_HTML)),
        // Files written into it (uuencode) aren't its words.
        None => m.body_text(0).map(|t| uuencode::without(&t).into_owned()).unwrap_or_default(),
    };
    let mut s = Summary {
        key,
        message_id: m.message_id().map(norm_id).unwrap_or_default(),
        in_reply_to: ids(m.in_reply_to()).into_iter().next().unwrap_or_default(),
        references: ids(m.references()),
        subject: fields::subject(m),
        from,
        to: addrs(m.to()),
        cc: addrs(m.cc()),
        date,
        size,
        flags,
        has_attachments,
        preview: preview(&text),
        modseq: 0,
        bulk: is_bulk(m),
        list_id: list_id(m),
        smime: m.root_part().content_type().map_or(mailcraft_model::Smime::None, |c| {
            mailcraft_model::Smime::from_content_type(
                c.ctype(),
                c.subtype().unwrap_or_default(),
                c.attribute("protocol"),
                c.attribute("smime-type"),
                c.attribute("name"),
            )
        }),
        importance: importance(m),
        meeting: attachments::meeting_of(m),
        reaction: match reaction_of(m) {
            r if r.is_empty() && m.root_part().content_disposition().is_some_and(|d| d.ctype().eq_ignore_ascii_case("reaction")) => {
                mailcraft_model::summary::REACTION_TO_READ.to_string()
            }
            r => r,
        },
        forward_of: forward_of(m),
        ..Default::default()
    };
    if let Some(index) = thread_index(m) {
        s.set_thread_index(&index);
    }
    s
}

/// The conversation index a message's `Thread-Index` header holds (base64 of 22 + 5·k bytes,
/// k ≤ [`mailcraft_model::thread::MAX_INDEX_BLOCKS`]); a longer header isn't decoded.
fn thread_index(m: &Message<'_>) -> Option<Vec<u8>> {
    let raw = header_raw(m.root(), "Thread-Index")?;
    let longest = (22 + 5 * mailcraft_model::thread::MAX_INDEX_BLOCKS).div_ceil(3) * 4;
    let clean: String = raw.chars().filter(|c| !c.is_ascii_whitespace()).take(longest + 1).collect();
    if clean.is_empty() || clean.len() > longest {
        return None;
    }
    encodify::base64::LENIENT.decode(clean.as_bytes()).ok()
}

/// Base64 text as bytes, its spaces and line breaks passed over (`None` when it isn't base64):
/// a card's picture and files (`data:` URIs) as an export writes them into a data file.
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() {
        return Some(Vec::new());
    }
    encodify::base64::LENIENT.decode(&clean).ok()
}

/// The largest picture a card's `PHOTO` is read as.
const CARD_PHOTO_MAX: usize = 512 * 1024;

/// A card's own picture, from the lines it keeps besides its fields (`extra`), when its `PHOTO`
/// is in it (vCard 3's `ENCODING=b`, 2.1's bare `BASE64`, vCard 4's `data:` URI); `None` for one
/// at a web address, or none.
pub fn vcard_photo(extra: &[String]) -> Option<Vec<u8>> {
    for line in extra {
        let Some((head, value)) = line.split_once(':') else { continue };
        let mut parts = head.split(';');
        let name = parts.next().unwrap_or_default();
        // A group before the name (`item1.PHOTO`).
        let name = name.rsplit('.').next().unwrap_or(name);
        if !name.eq_ignore_ascii_case("PHOTO") || value.len() > CARD_PHOTO_MAX * 2 {
            continue;
        }
        let base64 = parts.any(|p| {
            let p = p.trim().to_ascii_lowercase().replace('"', "");
            matches!(p.as_str(), "encoding=b" | "encoding=base64" | "base64")
        });
        let data = if base64 {
            value.to_string()
        } else {
            // A 4.0 value's escapes undone (`base64\,`, as RFC 6350 erratum 3845 writes it, and
            // `\;`, as Radicale writes it back).
            let value = value.trim().replace("\\,", ",").replace("\\;", ";");
            match value.split_once(',') {
                Some((kind, data)) if kind.to_ascii_lowercase().starts_with("data:image/") && kind.to_ascii_lowercase().ends_with(";base64") => {
                    data.to_string()
                }
                _ => continue,
            }
        };
        if let Some(bytes) = decode_base64(&data).filter(|b| !b.is_empty() && b.len() <= CARD_PHOTO_MAX) {
            return Some(bytes);
        }
    }
    None
}

/// How important the sender marked a message: 1 high, -1 low, 0 normal. `Importance` (RFC 2156),
/// else the de-facto `X-Priority` (1–2 high, 4–5 low), else `Priority` (urgent, non-urgent).
pub(crate) fn importance(m: &Message<'_>) -> i8 {
    let h = |name: &str| header_raw(m.root(), name).map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default();
    match h("Importance").as_str() {
        "high" => return 1,
        "low" => return -1,
        "normal" => return 0,
        _ => {}
    }
    match h("X-Priority").chars().find(char::is_ascii_digit) {
        Some('1' | '2') => return 1,
        Some('4' | '5') => return -1,
        Some(_) => return 0,
        None => {}
    }
    match h("Priority").as_str() {
        "urgent" => 1,
        "non-urgent" => -1,
        _ => 0,
    }
}

/// The list a message came through, as its `List-Id` says (RFC 2919), on one line: at most
/// [`LIST_ID_MAX`] characters of it (a hostile header's length aside).
fn list_id(m: &Message<'_>) -> String {
    let v = header_raw(m.root(), "List-Id").unwrap_or_default();
    v.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LIST_ID_MAX).collect()
}

/// The most of a `List-Id` kept (RFC 2919's list id is at most 255 characters, a name before it).
const LIST_ID_MAX: usize = 400;

/// Mail sent in bulk: lists, newsletters, notifications (RFC 2369 `List-*`, RFC 2919 `List-Id`,
/// RFC 3834 `Auto-Submitted`, the de-facto `Precedence: bulk|list|junk`, and no-reply senders).
fn is_bulk(m: &Message<'_>) -> bool {
    let has = |name: &str| header_raw(m.root(), name).is_some_and(|v| !v.trim().is_empty());
    let precedence = header_raw(m.root(), "Precedence").map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default();
    let auto = header_raw(m.root(), "Auto-Submitted").map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default();
    let from = fields::from(m).and_then(|a| a.first()).and_then(|a| a.address()).unwrap_or_default().to_ascii_lowercase();
    has("List-Id")
        || has("List-Unsubscribe")
        || matches!(precedence.as_str(), "bulk" | "list" | "junk")
        || (!auto.is_empty() && auto != "no")
        || from.starts_with("noreply@")
        || from.starts_with("no-reply@")
        || from.starts_with("donotreply@")
}

/// A message ready for the reading pane.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parsed {
    pub subject: String,
    pub from: EmailAddress,
    pub reply_to: Vec<EmailAddress>,
    pub to: Vec<EmailAddress>,
    pub cc: Vec<EmailAddress>,
    /// A sent or draft copy's Bcc.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bcc: Vec<EmailAddress>,
    pub date: i64,
    pub message_id: String,
    #[serde(default)]
    pub in_reply_to: String,
    pub references: Vec<String>,
    /// The body as plain text (from the text part, or converted from HTML).
    pub text: String,
    /// Whether the original had an HTML body (shown converted).
    pub had_html: bool,
    /// The HTML body, formatted (empty for plain-text mail).
    #[serde(default)]
    pub rich: RichText,
    /// The HTML body's columns, for mail laid out with tables (empty otherwise: `rich` flows).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layout: Vec<layout::Block>,
    /// Every picture the HTML body shows (`cid:` and web addresses).
    #[serde(default)]
    pub images: Vec<String>,
    pub attachments: Vec<AttachmentInfo>,
    /// Text the HTML body hides from its reader, when there's a lot of it ([`hidden_text`]), and
    /// how many words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hidden_text: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hidden_words: usize,
    /// Tracking pictures and links that report clicks, in the HTML body.
    #[serde(default, skip_serializing_if = "Trackers::is_empty")]
    pub trackers: Trackers,
    /// `List-Unsubscribe` target, when the sender offers one.
    pub unsubscribe: Option<String>,
    /// Sent in bulk (a list, a newsletter, an automatic message), as [`Summary::bulk`] says,
    /// from this message's own header: whatever account it came through.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bulk: bool,
    /// What the mail server that took it found out about who sent it.
    pub sender_check: SenderCheck,
    /// A reaction to the message it answers (RFC 9078): its emoji, as [`Summary::reaction`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reaction: String,
}

/// A run of text in a rich (HTML) message, with its formatting.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strike: bool,
    /// Code or preformatted text (shown in a monospace font).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub code: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A picture (`src`: `cid:…` for one in the message, `https:` for one on the web); the text
    /// is its description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Part of a heading (`1` for `<h1>` … `6`), shown larger.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub heading: u8,
    /// The text's colour and its background (a highlight), as the message set them (`style`,
    /// `<font color>`, `<style>` rules). The reader adjusts them so the text stays readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<[u8; 3]>,
    /// A picture's size as the message sets it (issue #10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_size: Option<ImageSize>,
    /// How big it is, in pixels, as the message sets it (`font-size`, `<font size>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u16>,
    /// The typeface it's in, as the message sets it (`font-family`, `<font face>`): its first,
    /// none for a generic one or MailCraft's own (issue #323: shown and printed in it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Raised or lowered, smaller (`<sup>`, `<sub>`).
    #[serde(default, skip_serializing_if = "Rise::is_normal")]
    pub rise: Rise,
    /// Its line is justified (`text-align: justify`, #607): wrapped, each row but the last is as
    /// wide as the room there is. The same for every span of a line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub justify: bool,
}

/// Text set above or below its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rise {
    #[default]
    Normal,
    Sup,
    Sub,
}

impl Rise {
    fn is_normal(&self) -> bool {
        *self == Rise::Normal
    }
}

/// Whether a number is 0, for a field left out of what's kept when it is.
fn is_zero<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// Lines of a rich message, each a list of spans.
pub type RichText = Vec<Vec<Span>>;

/// Parse a full message for display. `None` only for input that isn't a message at all.
pub fn parse(raw: &[u8]) -> Option<Parsed> {
    let raw = &*readable_headers(raw);
    let m = MessageParser::default().parse(raw)?;
    // mail-parser lists text parts among the HTML bodies too (converted); only real HTML counts.
    let real_html = m.html_body().any(|p| is_html(&p));
    // A `winmail.dat` gives its files, and its rich body when the message has no HTML (issue #18).
    let (attached, tnef_body) = attached(&m);
    let (html, standing_in) = html_bodies(&m, real_html, &tnef_body);
    // Read once as desktop Outlook reads it (issue #47): the copy a newsletter gives Outlook, in
    // tables, rather than the columns of floats it gives the others, and its VML made HTML. Cut
    // at the cap first: what's written from it is read up to a multiple of it ([`WRITTEN_MAX`]).
    let copy = html.as_ref().map(|h| outlook_copy(capped(h, HTML_MAX)));
    // Its trackers as it's read: a pixel in Outlook's copy, drawn in VML, counts.
    let tracking = copy.as_ref().map(|c| trackers(&c.html)).unwrap_or_default();
    let mut hidden = None;
    // Made ready: style sheet rules as inline styles, so cells keep their colours and titles
    // their size; what's hidden from Outlook hidden; and the HTML its text is read from. As it
    // came, without Outlook's copy, when that's too big to read.
    let ready = html.as_ref().zip(copy.as_ref()).map(|(h, c)| layout::ready(capped(h, HTML_MAX), c));
    let (rich, images, layout) = match (&html, &copy, &ready) {
        (Some(raw), Some(c), Some(r)) => {
            // Text kept from the reader, read before what's hidden from Outlook is: in a message
            // that gives Outlook a copy of its own, that's the copy everyone else is shown. The
            // copy for the others, which Outlook's replaces here, is read as it came.
            let own = c.own && r.copy;
            hidden = hidden_text_where(&r.styled, !own);
            if c.theirs && r.copy {
                let theirs = hidden_text_where(&layout::inline_css(raw), !own);
                if theirs.as_ref().map(|(_, n)| *n) > hidden.as_ref().map(|(_, n)| *n) {
                    hidden = theirs;
                }
            }
            let h = r.shown.as_str();
            let layout = layout::html_layout_within(h, WRITTEN_MAX);
            // Pictures behind boxes are shown, or held back, like the others.
            let mut images = html_images(h);
            for src in layout::background_pictures(&layout) {
                if !images.contains(&src) && images.len() < 200 {
                    images.push(src);
                }
            }
            // Flowing text at the size it sets; a layout has its own ([`layout::Block`]).
            let sized = if layout.is_empty() { layout::sized_html(h) } else { None };
            let (text, faces) = sized.as_ref().map_or((h, &[][..]), |(s, f)| (s.as_str(), f.as_slice()));
            (html::html_to_rich_within(&html::link_color::mark_links(text), WRITTEN_MAX, r.hidden, faces), images, layout)
        }
        _ => (Vec::new(), Vec::new(), Vec::new()),
    };
    let (text, had_html) = shown_text(&m, real_html, &tnef_body, html.as_deref(), standing_in.as_deref(), ready.as_ref());
    Some(Parsed {
        text,
        had_html,
        rich,
        layout,
        images,
        hidden_words: hidden.as_ref().map_or(0, |(_, n)| *n),
        hidden_text: hidden.map(|(t, _)| t).unwrap_or_default(),
        trackers: tracking,
        ..headers_of(&m, attached)
    })
}

/// A message for an AI agent to read: its header and files as [`parse`] gives them, without its
/// text, rich text, layout, pictures and trackers; and its text as its reader sees it.
pub fn parse_seen(raw: &[u8]) -> Option<(Parsed, SeenText)> {
    let raw = &*readable_headers(raw);
    let m = MessageParser::default().parse(raw)?;
    let real_html = m.html_body().any(|p| is_html(&p));
    let (attached, tnef_body) = attached(&m);
    let (html, standing_in) = html_bodies(&m, real_html, &tnef_body);
    let seen = html::seen_text(&m, real_html, &tnef_body, html.as_deref(), standing_in.as_deref());
    Some((Parsed { had_html: html.is_some(), ..headers_of(&m, attached) }, seen))
}

/// What a message's header says, and its files; the rest empty.
fn headers_of(m: &Message<'_>, attached: Vec<attachments::Attached<'_>>) -> Parsed {
    // A mailing list's way out: its web page when it gives one (issue #272: opened as a link,
    // asking there), else the first it gives (a mail address).
    let ways: Vec<String> = m
        .list_unsubscribe()
        .map(|a| a.mailboxes().filter_map(|x| x.address()).map(|t| t.trim_matches(['<', '>']).to_string()).collect())
        .unwrap_or_default();
    let unsubscribe = ways
        .iter()
        .find(|w| w.to_ascii_lowercase().starts_with("https://") || w.to_ascii_lowercase().starts_with("http://"))
        .or(ways.first())
        .cloned();
    Parsed {
        subject: fields::subject(m),
        from: addrs(fields::from(m)).into_iter().next().unwrap_or_default(),
        reply_to: addrs(m.reply_to()),
        to: addrs(m.to()),
        cc: addrs(m.cc()),
        bcc: addrs(m.bcc()),
        date: fields::date(m).unwrap_or(0),
        message_id: m.message_id().map(norm_id).unwrap_or_default(),
        in_reply_to: ids(m.in_reply_to()).into_iter().next().unwrap_or_default(),
        references: ids(m.references()),
        attachments: attached.into_iter().map(|a| a.info).collect(),
        unsubscribe,
        bulk: is_bulk(m),
        sender_check: fields::checked_sender(m),
        reaction: reaction_of(m),
        ..Parsed::default()
    }
}

/// A message's words for search: its text (HTML as text) and its files' names, as one text
/// ([`index_doc`], which never decodes the files themselves).
pub fn search_text(raw: &[u8]) -> String {
    index_doc(raw).joined()
}

/// The summary for a fully downloaded message (preview from the real body, HTML included).
pub fn summary_from_full(raw: &[u8], key: MessageKey, flags: Flags, size: u32, fallback_date: i64) -> Summary {
    let mut s = summary_from_header(raw, key, flags, size, fallback_date);
    if s.preview.is_empty()
        && let Some(text) = text_only(raw)
    {
        s.preview = preview(&text);
    }
    s
}

/// [`Parsed::text`] alone, read as [`parse`] reads it: its HTML body made ready as it's shown,
/// without the rich text, layout, pictures, trackers, hidden text and files read with it.
fn text_only(raw: &[u8]) -> Option<String> {
    let raw = &*readable_headers(raw);
    let m = MessageParser::default().parse(raw)?;
    let real_html = m.html_body().any(|p| is_html(&p));
    let tnef_body = attachments::tnef_body(&m);
    let (html, standing_in) = html_bodies(&m, real_html, &tnef_body);
    let ready = html.as_ref().map(|h| layout::ready(capped(h, HTML_MAX), &outlook_copy(capped(h, HTML_MAX))));
    Some(shown_text(&m, real_html, &tnef_body, html.as_deref(), standing_in.as_deref(), ready.as_ref()).0)
}

/// The HTML body as written, for a message that has one: its own, or the one Outlook wrapped in
/// a `winmail.dat` (issue #18).
pub fn html_body(raw: &[u8]) -> Option<String> {
    let m = MessageParser::default().parse(raw)?;
    if !m.html_body().any(|p| is_html(&p)) {
        return match attached(&m).1 {
            TnefBody::Html(h) => Some(h),
            _ => None,
        };
    }
    html_whole(&m).map(|h| h.into_owned())
}

#[cfg(test)]
mod tests;
