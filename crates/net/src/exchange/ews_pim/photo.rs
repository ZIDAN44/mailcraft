//! A contact's picture. Exchange keeps it as a file attached to the contact (`ContactPicture.jpg`,
//! flagged `IsContactPhoto`), which the contact's `HasPicture` says is there: read into the card's
//! `PHOTO`, and made again as that file when the contact is written (a changed contact is made
//! again whole, which would drop its picture otherwise).

use std::collections::HashMap;

use mailcraft_model::vcard::Card;

use super::*;

/// Pictures asked for in one `GetAttachment`: they're up to [`MAX_PHOTO`] each, in base64.
const PICTURES_AT_ONCE: usize = 8;
/// Pictures read in one pass at most.
const MAX_PICTURES: usize = 2000;
/// Bytes of pictures read in one pass at most (as the server says their sizes): the others are
/// read at the next passes, their cards saying meanwhile that they have one on the server.
const MAX_PICTURE_BYTES: usize = 64 << 20;
const MAX_PHOTO: usize = crate::ews::MAX_PHOTO;
/// The line a card is given when its contact has a picture on the server that isn't in it.
pub(super) use mailcraft_model::pim::PICTURE_ON_SERVER as ON_SERVER;

/// Whether contact `it` (as `GetItem` gave it) has a picture on the server.
pub(super) fn has_picture(it: &El) -> bool {
    it.child("Attachments").is_some_and(|files| files.children("FileAttachment").any(is_photo))
}

/// How many bytes `b64` (base64, its padding at the end, line breaks anywhere) decodes to.
fn decoded_len(b64: &str) -> usize {
    let len = b64.bytes().filter(|b| !b.is_ascii_whitespace()).count();
    let padding = b64.bytes().rev().filter(|b| !b.is_ascii_whitespace()).take_while(|b| *b == b'=').count().min(2);
    (len / 4 * 3).saturating_sub(padding)
}

/// The id of the attachment holding the picture of a contact as `GetItem` gave it, and its size,
/// when it has one of a size that is read.
fn picture_id(it: &El) -> Option<(String, usize)> {
    let files = it.child("Attachments")?;
    let file = files.children("FileAttachment").find(|f| is_photo(f))?;
    let size = file.text_of("Size").and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
    if size > MAX_PHOTO {
        log::info!("a contact's picture of {size} bytes isn't read");
        return None;
    }
    file.child("AttachmentId").and_then(|a| a.attr("Id")).map(|id| (id.to_string(), size))
}

/// The kind of picture `data` is, by how it starts: what `Card::set_photo` and Exchange's file
/// name take. `None` for what isn't a picture of a kind a card keeps.
pub(super) fn kind_of(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0xFF, 0xD8]) {
        Some("jpeg")
    } else if data.starts_with(b"\x89PNG") {
        Some("png")
    } else if data.starts_with(b"GIF8") {
        Some("gif")
    } else if data.get(..4) == Some(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else {
        None
    }
}

/// The pictures of `items` (contacts as listed, with their attachments), by contact id: those
/// the server has, asked for a few at a time. `known` holds the contacts whose picture is
/// already at hand (not changed since it was read) and which aren't asked for again. A picture
/// the server won't give is left out (the contact has none here); a connection lost is an error.
pub(super) fn read_pictures(c: &Client, items: &[El], known: &HashMap<String, Vec<u8>>) -> Result<HashMap<String, Vec<u8>>> {
    let mut bytes = 0usize;
    let wanted: Vec<(String, String)> = items
        .iter()
        .filter_map(|it| {
            let id = it.child("ItemId")?.attr("Id")?;
            if known.contains_key(id) {
                return None;
            }
            let (attachment, size) = picture_id(it)?;
            Some((id.to_string(), attachment, size))
        })
        .take(MAX_PICTURES)
        .take_while(|(_, _, size)| {
            bytes = bytes.saturating_add(*size);
            bytes <= MAX_PICTURE_BYTES
        })
        .map(|(id, attachment, _)| (id, attachment))
        .collect();
    let mut found = HashMap::new();
    for chunk in wanted.chunks(PICTURES_AT_ONCE) {
        let ids: String = chunk.iter().map(|(_, a)| format!("<t:AttachmentId Id=\"{}\"/>", esc(a))).collect();
        let doc = match c.call(&format!("<m:GetAttachment><m:AttachmentShape/><m:AttachmentIds>{ids}</m:AttachmentIds></m:GetAttachment>")) {
            Ok(doc) => doc,
            Err(e @ (NetError::Protocol(_) | NetError::No(_) | NetError::Bad(_))) => {
                log::info!("contacts' pictures not read: {e}");
                continue;
            }
            Err(e) => return Err(e),
        };
        // One answer for each, in the order asked.
        for ((uid, _), m) in chunk.iter().zip(crate::ews::into_messages(doc)) {
            if m.attr("ResponseClass") == Some("Error") {
                log::info!("a contact's picture: {}", m.text_of("ResponseCode").unwrap_or("refused"));
                continue;
            }
            let Some(content) = m.find("Content").map(|c| c.text.trim()).filter(|t| !t.is_empty()) else { continue };
            // Base64 is four characters for three bytes: one too big isn't decoded at all.
            if decoded_len(content) > MAX_PHOTO {
                continue;
            }
            if let Some(bytes) = crate::ews::unb64(content).filter(|b| b.len() <= MAX_PHOTO && kind_of(b).is_some()) {
                found.insert(uid.clone(), bytes);
            }
        }
    }
    Ok(found)
}

/// The picture a card keeps, when it's one Exchange holds as a contact's picture.
pub(super) fn card_picture(card: &Card) -> Option<(&'static str, Vec<u8>)> {
    let data = mailcraft_mime::vcard_photo(&card.extra)?;
    Some((kind_of(&data)?, data))
}

/// A picture a contact has on the server that its card hasn't ([`ON_SERVER`]): its file as the
/// server has it, put back as it is when the contact is made again.
pub(super) struct Kept {
    name: String,
    media: String,
    /// In base64, as the server gave it.
    content: String,
}

/// The picture contact `id` has on the server ([`Kept`]), `None` when the server says it has
/// none, or hasn't the contact any more. One the server won't give is an error, its file not found
/// too (changed meanwhile): the contact isn't made again without it.
pub(super) fn server_picture(c: &Client, id: &str) -> Result<Option<Kept>> {
    let item = match c.call_one(&format!(
        "<m:GetItem><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties><t:FieldURI FieldURI=\"item:Attachments\"/>\
         </t:AdditionalProperties></m:ItemShape><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:GetItem>",
        esc(id)
    )) {
        Ok(item) => item,
        Err(e) if crate::ews::gone(&e) => return Ok(None),
        Err(e) => return Err(e),
    };
    let Some(file) = item.find("Attachments").and_then(|a| a.children("FileAttachment").find(|f| is_photo(f))) else { return Ok(None) };
    let attachment = file.child("AttachmentId").and_then(|a| a.attr("Id")).ok_or_else(|| NetError::Protocol("a picture without its id".into()))?;
    let m = c
        .call_one(&format!(
            "<m:GetAttachment><m:AttachmentShape/><m:AttachmentIds><t:AttachmentId Id=\"{}\"/></m:AttachmentIds></m:GetAttachment>",
            esc(attachment)
        ))
        // Not found isn't "no picture": the contact has one, changed since it was listed.
        .map_err(|e| if crate::ews::gone(&e) { NetError::Protocol(format!("the picture changed while it was read: {e}")) } else { e })?;
    let content =
        m.find("Content").map(|t| t.text.trim()).filter(|t| !t.is_empty()).ok_or_else(|| NetError::Protocol("a picture without content".into()))?;
    let name = m.text_of("Name").or(file.text_of("Name")).unwrap_or("ContactPicture.jpg").to_string();
    let media = m.text_of("ContentType").or(file.text_of("ContentType")).unwrap_or("image/jpeg").to_string();
    Ok(Some(Kept { name, media, content: content.to_string() }))
}

/// Whether a file attached to a contact is its picture.
fn is_photo(f: &El) -> bool {
    f.text_of("IsContactPhoto").is_some_and(|v| v.trim() == "true")
}

/// A contact's picture attached to it, as Outlook does: the file `ContactPicture`, flagged as its
/// photo. Its new change key.
pub(super) fn attach_picture(c: &Client, ids: (&str, &str), kind: &str, data: &[u8]) -> Result<String> {
    let (ext, media) = if kind == "jpeg" { ("jpg", "image/jpeg".to_string()) } else { (kind, format!("image/{kind}")) };
    attach(c, ids, &format!("ContactPicture.{ext}"), &media, &mailcraft_model::base64::encode(data))
}

/// A picture the card couldn't have ([`Kept`]) attached again as it was. Its new change key.
pub(super) fn attach_kept(c: &Client, ids: (&str, &str), kept: &Kept) -> Result<String> {
    attach(c, ids, &kept.name, &kept.media, &kept.content)
}

/// A file attached to contact `id` as its photo, its content in base64. Its new change key.
fn attach(c: &Client, (id, key): (&str, &str), name: &str, media: &str, content: &str) -> Result<String> {
    let m = c.call_one(&format!(
        "<m:CreateAttachment><m:ParentItemId Id=\"{}\" ChangeKey=\"{}\"/><m:Attachments><t:FileAttachment>\
         <t:Name>{}</t:Name><t:ContentType>{}</t:ContentType><t:IsContactPhoto>true</t:IsContactPhoto>\
         <t:Content>{}</t:Content></t:FileAttachment></m:Attachments></m:CreateAttachment>",
        esc(id),
        esc(key),
        esc(name),
        esc(media),
        esc(content)
    ))?;
    Ok(m.find("AttachmentId").and_then(|a| a.attr("RootItemChangeKey")).unwrap_or(key).to_string())
}
