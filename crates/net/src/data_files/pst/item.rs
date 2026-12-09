//! An item as read from the file: its properties, recipients and attachments.

use mailcraft_model::thread;

use super::props::{Val, clean_name, code_page, is_address, one_off_address, read, val};
use super::*;

/// A mail item, as read.
#[derive(Default)]
pub(super) struct Item {
    pub(super) class: String,
    pub(super) subject: String,
    pub(super) from: EmailAddress,
    pub(super) to: Vec<EmailAddress>,
    pub(super) cc: Vec<EmailAddress>,
    pub(super) bcc: Vec<EmailAddress>,
    pub(super) date: i64,
    /// When it was delivered (`PidTagMessageDeliveryTime`), 0 when the item doesn't say.
    pub(super) received: i64,
    pub(super) body: String,
    pub(super) html: Option<String>,
    pub(super) message_id: String,
    pub(super) in_reply_to: String,
    pub(super) references: Vec<String>,
    pub(super) headers: String,
    /// High (1) or low (-1), for an item with no headers of its own.
    pub(super) importance: i8,
    /// Outlook's conversation index and topic, and the sensitivity (1 personal, 2 private, 3
    /// confidential): headers for an item whose own header lacks them.
    pub(super) thread_index: Vec<u8>,
    pub(super) thread_topic: String,
    pub(super) sensitivity: u8,
    pub(super) flags: Flags,
    /// The local day it's flagged to be followed up by, when it's flagged for one (or was, its
    /// follow-up marked complete).
    pub(super) due: Option<i64>,
    /// The day its follow-up was marked complete, when it was and the file says when.
    pub(super) done: Option<i64>,
    /// When its flag reminds (Unix seconds), when it's flagged with a reminder set.
    pub(super) reminder: Option<i64>,
    pub(super) files: Vec<File>,
    /// A contact's picture: its type and bytes.
    pub(super) photo: Option<(String, Vec<u8>)>,
    /// A contact's, contact group's, appointment's, meeting request's or journal entry's own
    /// properties.
    pub(super) extra: Option<crate::pst_pim::Extra>,
    /// Text of the item's, or of a message attached to it, is in a code page MailCraft can't read
    /// and lost all but its ASCII.
    pub(super) charset_unsupported: bool,
    /// Recipients of a header-less item left out for having no address anywhere.
    pub(super) recipients_without_address: usize,
    /// The item's only body is Rich Text that couldn't be read: it came in with none.
    pub(super) body_not_converted: bool,
    /// The item's attachments that didn't come in, by reason (a link has no file to bring).
    pub(super) left_out: BTreeMap<SkipReason, usize>,
}

pub(super) enum File {
    Data { name: String, mime: String, cid: String, data: Vec<u8> },
    Message(Box<Item>),
}

/// What one of an item's attachments gives.
pub(super) enum Got {
    File(File),
    /// A contact's picture (its type and bytes), which goes on its card.
    Photo(String, Vec<u8>),
    /// A link to a file elsewhere, not read yet: the walk of the item's attachments reads its
    /// file within what the item still has room for (`embedded.rs`), or names it ([`Link::named`]).
    Linked(Link),
    /// A link to a file that isn't here (or isn't read: a web reference, or one past what the
    /// item has room for), kept as a short text file naming it, and counted as a link.
    Link(File),
    /// Not part of the message, or nothing in it: not counted.
    Nothing,
    /// Left out, for this reason.
    Left(SkipReason),
}

/// An item's files as its attachments are read, and those left out.
#[derive(Default)]
pub(super) struct Files {
    pub(super) files: Vec<File>,
    pub(super) photo: Option<(String, Vec<u8>)>,
    pub(super) left_out: BTreeMap<SkipReason, usize>,
}

impl Files {
    pub(super) fn add(&mut self, got: Got) {
        match got {
            Got::File(f) => self.files.push(f),
            // A second picture is Outlook's old copy of the first.
            Got::Photo(mime, data) => {
                if self.photo.is_none() {
                    self.photo = Some((mime, data));
                }
            }
            Got::Nothing => {}
            // Not read here: only the walk of an item's attachments, which keeps their room, reads.
            Got::Linked(link) => self.add(link.named()),
            Got::Link(f) => {
                self.files.push(f);
                self.add(Got::Left(SkipReason::AttachmentLink));
            }
            Got::Left(reason) => {
                let n = self.left_out.entry(reason).or_default();
                *n = n.saturating_add(1);
            }
        }
    }
}

pub(super) fn item(m: &Message, files: Vec<File>, named: &crate::pst_pim::Named) -> Item {
    let props = m.properties();
    // 8-bit strings are in the message's code page.
    let cp = message_code_page(m);
    let p = |id: u16| props.get(id).map(|v| val(v, cp));
    let table = m.recipient_table().map(|t| rows(t)).unwrap_or_default();
    let recipients: Vec<_> = table.iter().map(|row| move |id: u16| row.get(&id).map(|v| val(v, cp))).collect();
    let mut it = item_of(&p, &recipients, files, named);
    if mime::unsupported_code_page(cp) {
        let lost = |v: &PropertyValue| matches!(v, PropertyValue::String8(s) if read(s.buffer(), cp, false).1);
        it.charset_unsupported |= props.iter().any(|(_, v)| lost(v)) || table.iter().any(|row| row.values().any(lost));
    }
    it
}

/// The code page a message's 8-bit strings are in (PidTagMessageCodepage; 0 when not said).
pub(super) fn message_code_page(m: &Message) -> u32 {
    code_page(m.properties().get(0x3FFD))
}

/// A message's class (PidTagMessageClass; empty when not said), its 8-bit text in `code_page`.
pub(super) fn message_class(m: &Message, code_page: u32) -> String {
    m.properties().get(0x001A).map(|v| val(v, code_page)).and_then(Val::into_text).unwrap_or_default()
}

/// An item from a message read outside a data file ([`Loose`]), its attached messages items too,
/// down to [`MAX_NESTING`] levels (those past it are left out). Its files' bytes are moved in.
pub(super) fn loose_item(m: Loose<'_>, named: &crate::pst_pim::Named, depth: usize) -> Item {
    fn find<'a>(list: &[(u16, Val<'a>)], id: u16) -> Option<Val<'a>> {
        list.iter().find(|(i, _)| *i == id).map(|(_, v)| v.clone())
    }
    let Loose { props, recipients, files } = m;
    let files: Vec<File> = files
        .into_iter()
        .filter_map(|f| match f {
            LooseFile::Data { name, mime, cid, data } => Some(File::Data { name, mime, cid, data }),
            LooseFile::Message(inner) if depth + 1 < MAX_NESTING => Some(File::Message(Box::new(loose_item(*inner, named, depth + 1)))),
            LooseFile::Message(_) => None,
        })
        .collect();
    let rows: Vec<_> = recipients.iter().map(|r| move |id: u16| find(r, id)).collect();
    item_of(&|id| find(&props, id), &rows, files, named)
}

/// An item from its properties (`p`) and its recipients' (one getter per recipient).
pub(super) fn item_of<'a>(
    p: &dyn Fn(u16) -> Option<Val<'a>>,
    recipients: &[impl Fn(u16) -> Option<Val<'a>>],
    files: Vec<File>,
    named: &crate::pst_pim::Named,
) -> Item {
    let s = |id: u16| p(id).and_then(Val::into_text).unwrap_or_default();
    let charset_unsupported = files.iter().any(|f| matches!(f, File::Message(m) if m.charset_unsupported));
    let mut it = Item { class: s(0x001A), files, charset_unsupported, ..Default::default() };
    let class = Class::of(&it.class);
    if class.has_pim_properties() {
        it.extra = Some(crate::pst_pim::extract(p, named));
    }
    // A subject may start with a prefix marker (0x01, length); control characters in the rest
    // are spaces.
    it.subject = {
        let raw = s(0x0037);
        let skip = if raw.starts_with('\u{1}') { 2 } else { 0 };
        raw.chars().skip(skip).map(|c| if c.is_control() { ' ' } else { c }).collect()
    };
    // Names and addresses go into header lines: an address only when it is one, a name with
    // no line breaks.
    let email = |ids: &[u16]| ids.iter().map(|id| s(*id).trim().to_string()).find(|e| is_address(e)).unwrap_or_default();
    let name = |ids: &[u16]| ids.iter().map(|id| clean_name(&s(*id))).find(|n| !n.is_empty()).unwrap_or_default();
    // An Exchange sender may have only a directory path for an address and its address for a
    // name (Outlook.com's offline copies): the name is the address then.
    let names = [0x0C1A, 0x0042];
    it.from = match email(&[0x5D01, 0x0C1F, 0x5D02, 0x0065]) {
        e if e.is_empty() => {
            let (n, e) = (name(&names), email(&names));
            EmailAddress::new(if n == e { String::new() } else { n }, e)
        }
        e => EmailAddress::new(name(&names), e),
    };
    it.date = [0x0E06, 0x0039, 0x3007].iter().find_map(|id| p(*id).and_then(|v| v.time())).unwrap_or(0);
    it.received = p(0x0E06).and_then(|v| v.time()).unwrap_or(0);
    bodies_into(&mut it, p, class, named);
    it.message_id = message_ids(&s(0x1035)).into_iter().next().unwrap_or_default();
    it.in_reply_to = message_ids(&s(0x1042)).into_iter().next().unwrap_or_default();
    it.references = message_ids(&s(0x1039));
    it.headers = s(0x007D);
    // PidTagImportance: 0 low, 1 normal, 2 high.
    it.importance = match p(0x0017) {
        Some(Val::Int(0)) => -1,
        Some(Val::Int(2)) => 1,
        _ => 0,
    };
    // A conversation index is a 22-byte header and 5-byte blocks (MS-OXOMSG 2.2.1.3): kept
    // whole blocks only, at most as many as threading reads (one with more it reads as none).
    if let Some(Val::Bin(b)) = p(0x0071)
        && b.len() >= 22
    {
        let blocks = ((b.len() - 22) / 5).min(thread::MAX_INDEX_BLOCKS);
        it.thread_index = b.get(..22 + blocks * 5).unwrap_or_default().to_vec();
    }
    it.thread_topic = s(0x0070);
    it.sensitivity = match p(0x0036) {
        Some(Val::Int(n @ 1..=3)) => u8::try_from(n).unwrap_or(0),
        _ => 0,
    };
    flags_into(&mut it, p, named);
    recipients_into(&mut it, recipients);
    it
}

/// Its text: the plain text, the HTML (in its code page), or else the RTF's; a sharing
/// invitation's lines before them.
fn bodies_into<'a>(it: &mut Item, p: &dyn Fn(u16) -> Option<Val<'a>>, class: Class, named: &crate::pst_pim::Named) {
    it.body = p(0x1000).and_then(Val::into_text).unwrap_or_default();
    it.html = p(0x1013).and_then(|v| match v {
        Val::Bin(b) => {
            // PidTagInternetCodepage.
            let page = match p(0x3FDE) {
                Some(Val::Int(n)) => u32::try_from(n).unwrap_or(0),
                _ => 0,
            };
            let (html, lost) = read(b, page, true);
            it.charset_unsupported |= lost;
            Some(html)
        }
        other => other.into_text(),
    });
    if it.html.as_deref().is_none_or(|h| h.trim().is_empty())
        && let Some(Val::Bin(rtf)) = p(0x1009)
    {
        // PidTagRtfInSync: false when the plain text was changed after the RTF.
        let in_sync = !matches!(p(0x0E1F), Some(Val::Bool(false)));
        rtf_into(it, rtf, in_sync);
    }
    // A sharing invitation says what it shares, whatever its own text says.
    if class == Class::Sharing {
        crate::pst_pim::put_before(&crate::pst_pim::sharing_lines(p, named), &mut it.body, &mut it.html);
    }
}

/// Its flags as the list shows them (read, a draft, flagged or done, answered, forwarded), its
/// categories as keywords, its follow-up's days and its pin.
fn flags_into<'a>(it: &mut Item, p: &dyn Fn(u16) -> Option<Val<'a>>, named: &crate::pst_pim::Named) {
    let flags = match p(0x0E07) {
        Some(Val::Int(n)) => n,
        _ => 0,
    };
    let follow_up = matches!(p(0x1090), Some(Val::Int(2)));
    // Its follow-up marked complete (followupComplete): no longer flagged, but done.
    let complete = matches!(p(0x1090), Some(Val::Int(1)));
    // The last thing done to it (PidTagLastVerbExecuted): reply, reply to all, forward; or,
    // without one, its forwarded icon (PidTagIconIndex).
    let verb = match p(0x1081) {
        Some(Val::Int(n)) => n,
        _ => 0,
    };
    let replied = verb == 0x0066 || verb == 0x0067;
    let forwarded = verb == 0x0068 || (verb == 0 && matches!(p(0x1080), Some(Val::Int(0x0106))));
    // MSGFLAG_READ, MSGFLAG_UNSENT.
    it.flags = Flags { seen: flags & 0x1 != 0, draft: flags & 0x8 != 0, flagged: follow_up, answered: replied, forwarded, ..Default::default() };
    if complete {
        it.flags.keywords.push(mailcraft_model::FOLLOW_UP_COMPLETE.to_string());
    }
    // Its categories, as the keywords MailCraft keeps them as (a name that would make one of
    // the system's, `$Junk` say, is left out).
    if let Some(Val::Texts(names)) = named.keywords().and_then(p) {
        let keywords = names.iter().filter(|n| !n.trim().is_empty()).map(|n| mailcraft_model::keyword_for(n));
        for k in keywords.filter(|k| !mailcraft_model::organize::keywords::is_system_keyword(k)) {
            if it.flags.keywords.len() < MAX_KEYWORDS && !it.flags.keywords.contains(&k) {
                it.flags.keywords.push(k);
            }
        }
    }
    // The day it's due (PidLidTaskDueDate, else PidLidTaskStartDate), when it's flagged or done.
    if follow_up || complete {
        it.due = named.flag_days().into_iter().flatten().find_map(|id| p(id).and_then(|v| due_day(&v)));
    }
    // The day it was done: PidLidTaskDateCompleted (a day's midnight), else
    // PidTagFlagCompleteTime (a moment: its day in UTC).
    if complete {
        it.done = named.flag_done().and_then(p).and_then(|v| due_day(&v)).or_else(|| p(0x1091).and_then(|v| moment_day(&v)));
    }
    // When it reminds, when it's flagged with a reminder set (gap 9), on a day a follow-up may
    // have.
    let (set, times) = named.flag_reminder();
    if follow_up && matches!(set.and_then(p), Some(Val::Bool(true))) {
        it.reminder = times
            .into_iter()
            .flatten()
            .find_map(|id| p(id).and_then(|v| v.time()))
            .filter(|at| mailcraft_model::organize::FOLLOW_UP_DAYS.contains(&at.div_euclid(86_400)));
    }
    // Pinned in MailCraft before it went into the file (`pst_pim::PINNED`): Outlook keeps no pin.
    if matches!(named.pinned().and_then(p), Some(Val::Bool(true))) {
        it.flags.set_keyword(mailcraft_model::PINNED, true);
    }
}

/// Its recipients, as To, Cc and Bcc; a meeting's organizer and each guest's answer go to its
/// calendar properties.
fn recipients_into<'a>(it: &mut Item, recipients: &[impl Fn(u16) -> Option<Val<'a>>]) {
    let headers = super::rebuild::usable_headers(&it.headers);
    for row in recipients {
        let get = |id: u16| row(id).and_then(Val::into_text).unwrap_or_default();
        // The SMTP address, the address, the one in the recipient's one-off entry id, or its
        // name when that's an address (an Exchange recipient's, with a directory path for an
        // address and no SMTP one).
        let one_off = || match row(0x0FFF) {
            Some(Val::Bin(b)) => one_off_address(b),
            _ => None,
        };
        let found =
            [get(0x39FE), get(0x3003)].into_iter().map(|e| e.trim().to_string()).find(|e| is_address(e)).map(|e| (String::new(), e)).or_else(one_off);
        let by_name = || Some(get(0x3001).trim().to_string()).filter(|e| is_address(e)).map(|e| (String::new(), e));
        let named = found.is_none();
        // Left out without an address: counted for a header-less item only, as a header item's
        // own To and Cc still carry the address.
        let Some((one_off_name, address)) = found.or_else(by_name) else {
            if !headers {
                it.recipients_without_address = it.recipients_without_address.saturating_add(1);
            }
            continue;
        };
        // A name that was the address is no name beside it.
        let name = if named { String::new() } else { clean_name(&get(0x3001)) };
        let a = EmailAddress::new(if name.is_empty() { one_off_name } else { name }, address);
        // A meeting's organizer (PidTagRecipientFlags' recipOrganizer) is its organizer, not one
        // of its guests; each guest's answer is its PidTagRecipientTrackStatus (MS-OXOCAL 2.2.4.10).
        if let Some(x) = it.extra.as_mut() {
            if matches!(row(0x5FFD), Some(Val::Int(f)) if f & 0x2 != 0) {
                x.organizer.get_or_insert(a);
                continue;
            }
            if let Some(Val::Int(t)) = row(0x5FFF)
                && x.answers.len() < MAX_ANSWERS
            {
                x.answers.push((a.email.to_ascii_lowercase(), t));
            }
        }
        match row(0x0C15) {
            Some(Val::Int(2)) => it.cc.push(a),
            Some(Val::Int(3)) => it.bcc.push(a),
            _ => it.to.push(a),
        }
    }
}

/// A flag's due day from its time (100 ns since 1601, at the day's midnight as Outlook keeps
/// it, the export too): the local day it falls on, the nearest midnight's, as days since 1970.
/// None out of [`FOLLOW_UP_DAYS`](mailcraft_model::organize::FOLLOW_UP_DAYS) (Outlook's
/// 4501-01-01, "no date", among them).
pub(super) fn due_day(v: &Val<'_>) -> Option<i64> {
    let Val::Time(t) = v else { return None };
    let seconds = t.checked_div(10_000_000)?.checked_sub(crate::data_files::outlook::EPOCH_1601)?;
    let day = seconds.checked_add(43_200)?.div_euclid(86_400);
    mailcraft_model::organize::FOLLOW_UP_DAYS.contains(&day).then_some(day)
}

/// The day of a moment (100 ns since 1601, UTC), as days since 1970: None out of
/// [`FOLLOW_UP_DAYS`](mailcraft_model::organize::FOLLOW_UP_DAYS).
pub(super) fn moment_day(v: &Val<'_>) -> Option<i64> {
    let Val::Time(t) = v else { return None };
    let day = t.checked_div(10_000_000)?.checked_sub(crate::data_files::outlook::EPOCH_1601)?.div_euclid(86_400);
    mailcraft_model::organize::FOLLOW_UP_DAYS.contains(&day).then_some(day)
}

/// A body kept as compressed RTF (`PidTagRtfCompressed`) and no HTML: the HTML it wraps, or,
/// when the item has no text, its own formatting or its text. Its pictures are then inline, as
/// the HTML names their `cid:`. A plain body is kept over RTF of its own, whose simple HTML
/// leaves out tables, pictures and objects the text still has, and over RTF that isn't `in_sync`
/// with it (the text is newer).
fn rtf_into(it: &mut Item, compressed: &[u8], in_sync: bool) {
    let plain = !it.body.trim().is_empty();
    if plain && !in_sync {
        return;
    }
    let rtf = mime::decompress_rtf(compressed);
    if plain && !rtf.as_deref().is_some_and(mime::rtf_wraps_html) {
        return;
    }
    match rtf.map(|rtf| mime::rtf_body(&rtf)) {
        Some(mime::TnefBody::Html(h)) => it.html = Some(h),
        Some(mime::TnefBody::Text(t)) if !plain && !t.trim().is_empty() => it.body = t,
        _ if plain => {}
        _ => {
            log::info!("a Rich Text body could not be read");
            it.body_not_converted = true;
        }
    }
}

/// The message ids in a References or In-Reply-To value as the file keeps it: every `<…>` when
/// there is one (`<a><b>`, `<a>,<b>`, `<a> , <b>`), else the words between spaces and commas;
/// without their brackets, each at most [`MAX_ID`] bytes; the last
/// [`MAX_REFERENCES`](thread::MAX_REFERENCES), as threading keeps them.
pub(super) fn message_ids(s: &str) -> Vec<String> {
    let words: Vec<&str> = if s.contains('<') {
        s.split('<').skip(1).filter_map(|w| w.split_once('>').map(|(id, _)| id)).collect()
    } else {
        s.split(|c: char| c.is_whitespace() || c == ',').collect()
    };
    let cap = |mut id: String| {
        let end = (0..=MAX_ID.min(id.len())).rev().find(|i| id.is_char_boundary(*i)).unwrap_or(0);
        id.truncate(end);
        id
    };
    let mut ids: Vec<String> = words.into_iter().map(|w| cap(thread::norm_id(w))).filter(|id| !id.is_empty()).collect();
    ids.drain(..ids.len().saturating_sub(thread::MAX_REFERENCES));
    ids
}

/// An attachment's file; its 8-bit strings are in `code_page` (the message's), `class` is the
/// message's class, and `top` whether the message is the item (not one attached to it). `None`
/// when it holds a message, which the caller reads with the file's own message type, so that the
/// message's attachments can be read in turn (see `embedded`).
pub(super) fn attachment(a: &Attachment, code_page: u32, class: &str, top: bool) -> Option<Got> {
    let props = a.properties();
    let p = |id: u16| props.get(id).map(|v| val(v, code_page));
    let s = |id: u16| p(id).and_then(Val::into_text).unwrap_or_default();
    if let Some(AttachmentData::Binary(b)) = a.data()
        && let Some(photo) = photo(&p, class, b.buffer())
    {
        return Some(photo);
    }
    if hidden(&p, class, top) {
        return Some(Got::Nothing);
    }
    Some(match a.data() {
        Some(AttachmentData::Binary(b)) => {
            if b.buffer().len() > MAX_ATTACHMENT {
                log::info!("an attachment of {} bytes was left out", b.buffer().len());
                return Some(Got::Left(SkipReason::AttachmentTooBig));
            }
            Got::File(File::Data { name: name_of(&s), mime: s(0x370E), cid: s(0x3712), data: b.buffer().to_vec() })
        }
        Some(AttachmentData::Message(_)) => return None,
        None if link(&p) => link_of(&p, class),
        None => Got::Nothing,
    })
}

/// A contact's picture (PidTagAttachmentContactPhoto), from its attachment's properties (`p`)
/// and bytes, in an item of class `class`; `None` for any other attachment. One past the cap is
/// counted as too big (it is hidden, so it would otherwise go unsaid).
pub(super) fn photo<'a>(p: &dyn Fn(u16) -> Option<Val<'a>>, class: &str, data: &[u8]) -> Option<Got> {
    if Class::of(class) != Class::Contact || !matches!(p(0x7FFF), Some(Val::Bool(true))) {
        return None;
    }
    if data.len() > MAX_ATTACHMENT {
        log::info!("a contact's picture of {} bytes was left out", data.len());
        return Some(Got::Left(SkipReason::AttachmentTooBig));
    }
    let s = |id: u16| p(id).and_then(Val::into_text).unwrap_or_default();
    let mime = mime_or_from_name(s(0x370E), &name_of(&s));
    Some(Got::Photo(mime, data.to_vec()))
}

/// An attachment the reader couldn't read (`e`), from its row in the item's attachment table,
/// read only then: a backstop for what the reader fails on. An attached message the reader fails
/// on is counted as one.
pub(super) fn unread_attachment(e: &io::Error, table: &Table, row: &Row, code_page: u32, class: &str, top: bool) -> Got {
    let values = row_values(table, row);
    from_row(e, &|id| values.get(&id).map(|v| val(v, code_page)), class, top)
}

/// [`unread_attachment`] from the row's values (`p`), in a message of class `class` (the item
/// itself when `top`).
pub(super) fn from_row<'a>(e: &io::Error, p: &dyn Fn(u16) -> Option<Val<'a>>, class: &str, top: bool) -> Got {
    // PidTagAttachMethod: 1 by value, 5 an attached message; a row may not say.
    let method = match p(0x3705) {
        Some(Val::Int(m)) => Some(m),
        _ => None,
    };
    if hidden(p, class, top) {
        Got::Nothing
    } else if link(p) {
        link_of(p, class)
    } else if method == Some(5) {
        log::info!("an attached message could not be read: {e}");
        Got::Left(SkipReason::AttachedMessageUnreadable)
    } else {
        log::info!("an attachment could not be read: {e}");
        Got::Left(SkipReason::AttachmentUnreadable)
    }
}

/// A contact's hidden attachment other than its picture isn't part of what comes in, unless it
/// has a `Content-ID`; nor is a recurring series' changed occurrence in a message, a hidden
/// attached message (PidTagAttachmentFlags afException, or any hidden attached message of a
/// meeting or an appointment): calendar bookkeeping, not a file of the mail. An appointment's
/// changed occurrence is read when the appointment is the item (`top`), as an attached message
/// (its class is [`EXCEPTION`]): it is that occurrence, and the item goes to the calendar (an
/// appointment isn't mail); an appointment attached to a message keeps them hidden.
/// A message's other hidden files are: Outlook hides some files a message carries, and leaving
/// them out lost them.
fn hidden<'a>(p: &dyn Fn(u16) -> Option<Val<'a>>, class: &str, top: bool) -> bool {
    let class = Class::of(class);
    let occurrence = matches!(p(0x7FFD), Some(Val::Int(f)) if f & 0x2 != 0)
        || (matches!(class, Class::Meeting | Class::Appointment) && matches!(p(0x3705), Some(Val::Int(5))));
    let exception = occurrence && !(top && class == Class::Appointment);
    matches!(p(0x7FFE), Some(Val::Bool(true)))
        && p(0x3712).and_then(Val::into_text).is_none_or(|c| c.is_empty())
        && (class == Class::Contact || exception)
}

/// The class of an appointment's changed occurrence, an attached message of it (MS-OXOCAL
/// 2.2.10.1.1), lower case.
pub(super) const EXCEPTION: &str = "ipm.ole.class.{00061055-0000-0000-c000-000000000046}";

/// What an Outlook item is, by its class (PidTagMessageClass, read by its start, in any case):
/// the one place classes are told apart. Each is mail, a contact, calendar item, task, note or
/// journal entry ([`Class::is_pim`]), or neither; some have their calendar properties read
/// ([`Class::has_pim_properties`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    Contact,
    ContactGroup,
    Appointment,
    Task,
    StickyNote,
    Journal,
    /// A meeting request, cancellation or answer (`IPM.Schedule.Meeting…`).
    Meeting,
    /// Another `IPM.Schedule…` message.
    Schedule,
    /// A task request or its answer (`IPM.TaskRequest…`): mail, but a task where tasks are kept.
    TaskRequest,
    /// An appointment's changed occurrence ([`EXCEPTION`]).
    Exception,
    /// A sharing invitation (`IPM.Sharing…`).
    Sharing,
    /// A message, a report, a post (an RSS feed's among them), a document or a recall; an item
    /// with no class.
    Mail,
    Other,
}

impl Class {
    pub(super) fn of(class: &str) -> Class {
        // A task request before a task, a meeting before the rest of the schedule's.
        const STARTS: [(&str, Class); 17] = [
            ("ipm.contact", Class::Contact),
            ("ipm.distlist", Class::ContactGroup),
            ("ipm.appointment", Class::Appointment),
            ("ipm.taskrequest", Class::TaskRequest),
            ("ipm.task", Class::Task),
            ("ipm.stickynote", Class::StickyNote),
            ("ipm.activity", Class::Journal),
            ("ipm.schedule.meeting", Class::Meeting),
            ("ipm.schedule", Class::Schedule),
            (EXCEPTION, Class::Exception),
            ("ipm.sharing", Class::Sharing),
            ("ipm.note", Class::Mail),
            ("report.", Class::Mail),
            ("ipm.post", Class::Mail),
            ("ipm.document", Class::Mail),
            ("ipm.outlook.recall", Class::Mail),
            ("ipm.recall", Class::Mail),
        ];
        if class.is_empty() {
            return Class::Mail;
        }
        STARTS.iter().find(|(start, _)| class.get(..start.len()).is_some_and(|c| c.eq_ignore_ascii_case(start))).map_or(Class::Other, |(_, c)| *c)
    }

    /// A contact, contact group, calendar item, task, note or journal entry: it goes to the
    /// address book, calendar, tasks or notes wherever it's found.
    pub(super) fn is_pim(self) -> bool {
        matches!(self, Class::Contact | Class::ContactGroup | Class::Appointment | Class::Task | Class::StickyNote | Class::Journal)
    }

    /// Mail: meeting messages and task requests too (appointments, contacts and tasks in a mail
    /// folder aren't).
    pub(super) fn is_mail(self) -> bool {
        matches!(self, Class::Mail | Class::Meeting | Class::Schedule | Class::TaskRequest | Class::Sharing)
    }

    /// Whether its calendar and contact properties are read: those of what [`Class::is_pim`] is, a
    /// meeting message's (its invitation), a changed occurrence's and a task request's (a task
    /// in a folder of tasks).
    pub(super) fn has_pim_properties(self) -> bool {
        self.is_pim() || matches!(self, Class::Meeting | Class::Exception | Class::TaskRequest)
    }
}

/// By reference, by reference resolved, by reference only, or by web reference
/// (PidTagAttachMethod 2, 3, 4, 7): a path or an address, not the file.
pub(super) fn link<'a>(p: &dyn Fn(u16) -> Option<Val<'a>>) -> bool {
    matches!(p(0x3705), Some(Val::Int(2 | 3 | 4 | 7)))
}

/// The longest link kept, in characters (Windows' longest path); and the longest name of a
/// link's file.
const MAX_LINK: usize = 32_767;
const MAX_LINK_NAME: usize = 255;

/// A link to a file elsewhere (an attachment by reference, or by web reference), as read from its
/// attachment: the path or address, and what its file is called.
pub(super) struct Link {
    pub(super) path: String,
    pub(super) name: String,
    mime: String,
    cid: String,
    /// A web reference: an address in a data file is never fetched.
    pub(super) web: bool,
    /// The most bytes its file may have to come in (a contact's, calendar item's, task's or
    /// note's files are kept smaller than a message's).
    pub(super) cap: usize,
}

impl Link {
    /// Its file, read (`data`).
    pub(super) fn file(self, data: Vec<u8>) -> Got {
        let mime = mime_or_from_name(self.mime, &self.name);
        Got::File(File::Data { name: self.name, mime, cid: self.cid, data })
    }

    /// A short text file naming its path or address, counted as a link.
    pub(super) fn named(self) -> Got {
        Got::Link(File::Data {
            name: format!("{} (link).txt", self.name),
            mime: "text/plain".into(),
            cid: String::new(),
            data: format!("{}\r\n", self.path).into_bytes(),
        })
    }

    /// Its file when `read` reads it (`read(path, cap)`: at most `room` bytes, and its own cap);
    /// else it is named. A web reference is never read.
    pub(super) fn resolve(self, room: usize, read: &dyn Fn(&str, usize) -> Option<Vec<u8>>) -> Got {
        let cap = room.min(self.cap);
        match (!self.web).then(|| read(&self.path, cap)).flatten().filter(|d| d.len() <= cap) {
            Some(data) => self.file(data),
            None => self.named(),
        }
    }
}

/// A link attachment (`p`, its properties) in a message of class `class`: the path its
/// PidTagAttachLongPathname (else PidTagAttachPathname) names, and its file's name, for the walk
/// of the item's attachments to read or name; when it names nothing, it is counted as a link.
pub(super) fn link_of<'a>(p: &dyn Fn(u16) -> Option<Val<'a>>, class: &str) -> Got {
    let s = |id: u16| p(id).and_then(Val::into_text).unwrap_or_default();
    let path: String = [s(0x370D), s(0x3708)].into_iter().map(|t| t.trim().to_string()).find(|t| !t.is_empty()).unwrap_or_default();
    let path: String = path.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_LINK).collect();
    if path.is_empty() {
        return Got::Left(SkipReason::AttachmentLink);
    }
    let web = matches!(p(0x3705), Some(Val::Int(7)));
    let given = given_name(&s);
    // The file's own name, else the path's last part.
    let leaf = Some(mailcraft_model::file_name(&path)).filter(|l| !l.trim().is_empty()).map(str::to_string);
    let name = given.or(leaf).unwrap_or_else(|| "attachment".into());
    let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_LINK_NAME).collect();
    let cap = if super::lanes::is_pim(class) { super::out::MAX_PIM_FILE } else { MAX_ATTACHMENT };
    Got::Linked(Link { path, name, mime: s(0x370E), cid: s(0x3712), web, cap })
}

/// A link attachment (`p`, its properties, in a mail item) resolved at once: its file when `read`
/// reads it (within [`MAX_ATTACHMENT`]), else named. For a test's, and the fuzz target's, one
/// file.
pub(super) fn linked<'a>(p: &dyn Fn(u16) -> Option<Val<'a>>, read: &dyn Fn(&str, usize) -> Option<Vec<u8>>) -> Got {
    match link_of(p, "") {
        Got::Linked(link) => link.resolve(MAX_ATTACHMENT, read),
        got => got,
    }
}

/// Links whose read took [`SLOW_LINK`] or more, in one import, after which it reads no more: a
/// drive that is gone (a network drive's, a disc's) answers each read only when it times out.
const MAX_SLOW_LINKS: usize = 4;
const SLOW_LINK: Duration = Duration::from_secs(2);

/// An import's reads of links' files: they stop once [`MAX_SLOW_LINKS`] have been slow.
#[derive(Default)]
pub(super) struct LinkReads {
    slow: std::sync::atomic::AtomicUsize,
}

impl LinkReads {
    /// [`read_linked`], unless reads have stopped.
    pub(super) fn read(&self, path: &str, cap: usize) -> Option<Vec<u8>> {
        self.read_with(path, cap, &read_linked, SLOW_LINK)
    }

    /// `read`, timed: one taking `slow` or more counts towards stopping.
    pub(super) fn read_with(&self, path: &str, cap: usize, read: &dyn Fn(&str, usize) -> Option<Vec<u8>>, slow: Duration) -> Option<Vec<u8>> {
        if self.slow.load(Ordering::Relaxed) >= MAX_SLOW_LINKS {
            return None;
        }
        let began = Instant::now();
        let got = read(path, cap);
        if began.elapsed() >= slow && self.slow.fetch_add(1, Ordering::Relaxed).saturating_add(1) == MAX_SLOW_LINKS {
            log::info!("links' files are read no more in this import: {MAX_SLOW_LINKS} reads were slow");
        }
        got
    }
}

/// The file at `path` on this computer, when it is one MailCraft may read for an import, of at
/// most `cap` bytes (a bigger one isn't opened): a path on a local drive (`C:\…`, or `/…`
/// elsewhere; never a network path, `\\server\…` or `//…`, whose read would reach another
/// computer, nor a device's), with no `.` or `..` in it, that goes through no link or junction
/// (which could lead to another computer) and names a file itself; on Unix, never under `/proc`,
/// `/sys` or `/dev`, whose files tell of the system (a process's environment).
/// A drive letter the user mapped to a network share is read as a local drive is: it is the
/// user's own share, not one a data file names, and it can't be told apart without a system call
/// MailCraft has no safe wrapper for.
pub(super) fn read_linked(path: &str, cap: usize) -> Option<Vec<u8>> {
    if !local_path(path) {
        return None;
    }
    let p = Path::new(path);
    if !plain_path(p) {
        return None;
    }
    let meta = std::fs::symlink_metadata(p).ok()?;
    let cap = u64::try_from(cap).ok()?;
    if !meta.is_file() || meta.len() > cap {
        return None;
    }
    let file = std::fs::File::open(p).ok()?;
    // What was opened is still a file within the cap.
    let opened = file.metadata().ok()?;
    if !opened.is_file() || opened.len() > cap {
        return None;
    }
    let mut data = Vec::new();
    io::Read::read_to_end(&mut io::Read::take(file, cap.saturating_add(1)), &mut data).ok()?;
    (u64::try_from(data.len()).ok()? <= cap).then_some(data)
}

/// Whether `p` (an absolute path) has only plain parts: no `.` or `..`, no folder on the way that
/// is a link or junction, and, on Unix, isn't under `/proc`, `/sys` or `/dev`.
fn plain_path(p: &Path) -> bool {
    use std::path::Component;
    if p.components().any(|c| matches!(c, Component::CurDir | Component::ParentDir)) {
        return false;
    }
    if !cfg!(windows) && ["/proc", "/sys", "/dev"].iter().any(|d| p.starts_with(d)) {
        return false;
    }
    // Every folder on the way, from the drive's top down (the drive's top itself is where any
    // path on it goes; the file is its caller's to check).
    let mut folders: Vec<&Path> = p.ancestors().skip(1).collect();
    folders.pop();
    folders.iter().rev().all(|f| std::fs::symlink_metadata(f).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()))
}

/// Whether `path` is an absolute path on one of this computer's drives, as this system writes
/// one: `X:\…` (or `X:/…`) on Windows, `/…` elsewhere; never two slashes at its start (a network
/// or device path), and no NUL. And the Craft apps' own check of a path a document names says
/// it's a local file (`craft-docpath`): no device name (`NUL`, `COM1`), on Windows no alternate
/// data stream (`plan.pdf:hidden`), nothing that climbs above its drive.
pub(super) fn local_path(path: &str) -> bool {
    if path.contains('\0') || path.starts_with("\\\\") || path.starts_with("//") || path.starts_with("\\/") || path.starts_with("/\\") {
        return false;
    }
    let b = path.as_bytes();
    let absolute = if cfg!(windows) { matches!(b, [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic()) } else { b.first() == Some(&b'/') };
    absolute && craft_docpath::resolve_absolute(path, None).is_ok()
}

/// A file's name as its attachment's properties (`s`, text) give it: its long name, its short
/// one, then its display name, the first that isn't blank. A data file's, and a `.msg` file's.
pub(crate) fn given_name(s: &dyn Fn(u16) -> String) -> Option<String> {
    [0x3707, 0x3704, 0x3001].into_iter().map(s).find(|n| !n.trim().is_empty())
}

/// A file's name ([`given_name`]), or "attachment" when it gives none.
pub(super) fn name_of(s: &dyn Fn(u16) -> String) -> String {
    given_name(s).unwrap_or_else(|| "attachment".into())
}

/// A file's type: the one its attachment states, else the one its name says.
fn mime_or_from_name(stated: String, name: &str) -> String {
    if stated.is_empty() { mime::mime_from_name(name).to_string() } else { stated }
}

/// A table's rows as property maps.
fn rows(table: &Table) -> Vec<HashMap<u16, PropertyValue>> {
    table.rows_matrix().map(|row| row_values(table, row)).collect()
}

/// One row's values by property id (none when the row can't be read).
fn row_values(table: &Table, row: &Row) -> HashMap<u16, PropertyValue> {
    let mut map = HashMap::new();
    for (i, column) in table.columns().iter().enumerate() {
        if let Some(value) = table.value(row, i) {
            map.insert(column.prop_id(), value);
        }
    }
    map
}
