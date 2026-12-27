//! EWS: a message item's fields, those asked for with it, and its list entry made of them.

use super::*;

/// The read, flag and draft state, asked for with every item, the day a flag is due
/// (`PidLidTaskDueDate`) and its reminder (`PidLidReminderSet`, `PidLidReminderSignalTime`,
/// `PidLidReminderTime`): [`follow_up`].
pub(super) const FLAG_FIELDS: &str = "<t:FieldURI FieldURI=\"message:IsRead\"/><t:FieldURI FieldURI=\"item:Categories\"/>\
<t:ExtendedFieldURI PropertyTag=\"0x1090\" PropertyType=\"Integer\"/>\
<t:ExtendedFieldURI PropertyTag=\"0x0E07\" PropertyType=\"Integer\"/>\
<t:ExtendedFieldURI PropertySetId=\"00062003-0000-0000-C000-000000000046\" PropertyId=\"33029\" PropertyType=\"SystemTime\"/>\
<t:ExtendedFieldURI PropertySetId=\"00062008-0000-0000-C000-000000000046\" PropertyId=\"34051\" PropertyType=\"Boolean\"/>\
<t:ExtendedFieldURI PropertySetId=\"00062008-0000-0000-C000-000000000046\" PropertyId=\"34144\" PropertyType=\"SystemTime\"/>\
<t:ExtendedFieldURI PropertySetId=\"00062008-0000-0000-C000-000000000046\" PropertyId=\"34050\" PropertyType=\"SystemTime\"/>";
pub(super) const HEADER_FIELDS: &str = "<t:FieldURI FieldURI=\"item:Subject\"/><t:FieldURI FieldURI=\"message:From\"/>\
<t:FieldURI FieldURI=\"message:ToRecipients\"/><t:FieldURI FieldURI=\"message:CcRecipients\"/>\
<t:FieldURI FieldURI=\"message:ReplyTo\"/><t:FieldURI FieldURI=\"item:DateTimeReceived\"/>\
<t:FieldURI FieldURI=\"item:DateTimeSent\"/><t:FieldURI FieldURI=\"message:InternetMessageId\"/>\
<t:FieldURI FieldURI=\"item:InReplyTo\"/><t:FieldURI FieldURI=\"message:References\"/>\
<t:FieldURI FieldURI=\"item:HasAttachments\"/><t:FieldURI FieldURI=\"item:Size\"/>";

/// An extended property's value.
pub(super) fn extended(it: &El, tag: &str) -> Option<i64> {
    it.children("ExtendedProperty")
        .find(|p| p.child("ExtendedFieldURI").and_then(|u| u.attr("PropertyTag")).is_some_and(|t| t.eq_ignore_ascii_case(tag)))
        .and_then(|p| p.text_of("Value"))
        .and_then(|v| v.trim().parse().ok())
}

pub(super) fn flags(it: &El) -> Flags {
    let status = extended(it, "0x1090");
    let mut f = Flags {
        seen: it.text_of("IsRead").is_some_and(|v| v == "true"),
        flagged: status == Some(2),
        draft: extended(it, "0x0E07").is_some_and(|f| f & 8 != 0),
        // Marked complete in Outlook: done, not flagged.
        keywords: if status == Some(1) { vec![mailcraft_model::FOLLOW_UP_COMPLETE.to_string()] } else { Vec::new() },
        follow_up_due: follow_up::due_day(it),
        reminder: follow_up::reminder(it),
        ..Default::default()
    };
    crate::exchange::categories::put_on(&mut f, crate::exchange::categories::names_of(it));
    f
}

/// A mailbox element as an address (an Exchange-internal address keeps the name only).
pub(super) fn address(m: &El) -> Option<String> {
    let name = m.text_of("Name").unwrap_or("").replace('"', "");
    let email = m.text_of("EmailAddress").filter(|_| m.text_of("RoutingType").is_none_or(|r| r.eq_ignore_ascii_case("SMTP"))).unwrap_or("");
    if email.contains('@') {
        Some(if name.is_empty() { email.to_string() } else { format!("\"{name}\" <{email}>") })
    } else if name.is_empty() {
        None
    } else {
        Some(format!("\"{name}\" <>"))
    }
}

pub(super) fn addresses(it: &El, name: &str) -> String {
    it.child(name).map(|l| l.children("Mailbox").filter_map(address).collect::<Vec<_>>().join(", ")).unwrap_or_default()
}

/// A header block for the list, from an item's details (its date is the received one).
pub(super) fn header_block(it: &El) -> Vec<u8> {
    let mut h = String::new();
    let clean = |s: &str| s.replace(['\r', '\n'], " ");
    if let Some(f) = it.child("From").and_then(|f| f.child("Mailbox")).and_then(address) {
        h.push_str(&format!("From: {}\r\n", clean(&f)));
    }
    for (field, name) in [("ToRecipients", "To"), ("CcRecipients", "Cc"), ("ReplyTo", "Reply-To")] {
        let list = addresses(it, field);
        if !list.is_empty() {
            h.push_str(&format!("{name}: {}\r\n", clean(&list)));
        }
    }
    if let Some(s) = it.text_of("Subject") {
        h.push_str(&format!("Subject: {}\r\n", mime_word(&clean(s))));
    }
    if let Some(id) = it.text_of("InternetMessageId") {
        h.push_str(&format!("Message-ID: {}\r\n", clean(id)));
    }
    // What it answers: a reply joins its conversation by these. They weren't asked for, and an
    // Exchange account's replies threaded by nothing, its own from Sent Items not at all (#148).
    for (field, name) in [("InReplyTo", "In-Reply-To"), ("References", "References")] {
        if let Some(v) = it.text_of(field).filter(|v| !v.trim().is_empty()) {
            let v: String = clean(v).chars().take(16 * 1024).collect();
            h.push_str(&format!("{name}: {v}\r\n"));
        }
    }
    h.push_str("\r\n");
    h.into_bytes()
}

/// A subject as an RFC 2047 word when it isn't ASCII.
pub(super) fn mime_word(s: &str) -> String {
    if s.is_ascii() { s.to_string() } else { format!("=?UTF-8?B?{}?=", base64::encode(s.as_bytes())) }
}

/// An item's list entry from its details.
pub(super) fn item_summary(it: &El, key: MessageKey) -> Summary {
    let received = it.text_of("DateTimeReceived").and_then(jmap::utc_date).unwrap_or(0);
    let size = it.text_of("Size").and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
    let mut s = mime::summary_from_header(&header_block(it), key, flags(it), size, received);
    s.has_attachments = it.text_of("HasAttachments").is_some_and(|v| v == "true");
    s.meeting = meeting_of(it);
    s
}

/// What meeting's mail an item is, as Exchange keeps it (issue #424): an invitation, a
/// cancellation or a guest's answer each has an element of its own.
fn meeting_of(it: &El) -> mailcraft_model::Meeting {
    use mailcraft_model::Meeting;
    match it.name.as_str() {
        "MeetingRequest" => Meeting::Request,
        "MeetingCancellation" => Meeting::Cancel,
        "MeetingResponse" => Meeting::Reply,
        _ => Meeting::None,
    }
}

impl Client {
    /// A folder's messages of this Message-ID (without its angle brackets), each with when it was
    /// made, before its id.
    pub(crate) fn of_message_id(&self, folder: &str, message_id: &str) -> Result<Vec<(String, String)>> {
        let m = self.in_folder(folder, || {
            self.call_one(&format!(
                "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
                 <t:FieldURI FieldURI=\"message:InternetMessageId\"/><t:FieldURI FieldURI=\"item:DateTimeCreated\"/></t:AdditionalProperties></m:ItemShape>\
                 <m:IndexedPageItemView MaxEntriesReturned=\"16\" Offset=\"0\" BasePoint=\"Beginning\"/><m:Restriction><t:IsEqualTo>\
                 <t:FieldURI FieldURI=\"message:InternetMessageId\"/><t:FieldURIOrConstant><t:Constant Value=\"{}\"/></t:FieldURIOrConstant>\
                 </t:IsEqualTo></m:Restriction><m:ParentFolderIds><t:FolderId Id=\"{}\"/></m:ParentFolderIds></m:FindItem>",
                esc(&format!("<{message_id}>")),
                esc(folder)
            ))
        })?;
        let Some(items) = m.find("Items") else { return Ok(Vec::new()) };
        let is = |it: &&El| it.text_of("InternetMessageId").is_some_and(|i| i.trim().trim_matches(['<', '>']) == message_id);
        let one = |it: &El| Some((it.text_of("DateTimeCreated").unwrap_or_default().to_string(), it.child("ItemId")?.attr("Id")?.to_string()));
        Ok(items.kids.iter().filter(is).filter_map(one).collect())
    }

    /// Take a copy out of `folder`; the server can still get it back.
    pub(crate) fn remove_item(&self, folder: &str, id: &str) -> Result<()> {
        let body = format!("<m:DeleteItem DeleteType=\"SoftDelete\"><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>", esc(id));
        self.in_folder(folder, || self.call_one(&body)).map(drop)
    }
}
