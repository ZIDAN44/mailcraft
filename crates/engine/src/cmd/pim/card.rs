//! A contact as a command's params give it (the contact form's fields).

use super::*;

/// A card from command params, starting from `c`.
pub(crate) fn card_from(v: &Value, mut c: mailcraft_model::vcard::Card) -> Result<mailcraft_model::vcard::Card, CmdError> {
    let list = |k: &str| -> Option<Vec<String>> {
        match v.get(k)? {
            Value::String(s) => Some(s.split([',', ';', '\n']).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()),
            Value::Array(a) => Some(a.iter().filter_map(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()),
            _ => None,
        }
    };
    // Long enough for whatever another client wrote: a value cut short would be changed.
    let short = |x: &str| -> String { x.trim().chars().take(1000).collect() };
    // The parts of the name, any of them given (the contact form gives them all, issue #324).
    let parts = ["given", "middle", "family", "prefix", "suffix"].map(|k| p::str(v, k).map(short));
    let made_of_parts = composed(&c);
    // The name as shown, sent back unchanged (the contact form always sends it), keeps its parts;
    // changed alone, it has none.
    let renamed = p::str(v, "name").is_some_and(|n| n.trim() != c.display());
    if let Some(n) = p::str(v, "name").filter(|_| renamed) {
        c.name = short(n);
        if parts.iter().all(Option::is_none) {
            c.given.clear();
            c.family.clear();
            c.name_rest.clear();
        }
    }
    if parts.iter().any(Option::is_some) {
        let [given, middle, family, prefix, suffix] = parts;
        let (middle, prefix, suffix) =
            (middle.unwrap_or_else(|| c.middle()), prefix.unwrap_or_else(|| c.prefix()), suffix.unwrap_or_else(|| c.suffix()));
        if let Some(g) = given {
            c.given = g;
        }
        if let Some(f) = family {
            c.family = f;
        }
        c.set_name_parts(&middle, &prefix, &suffix);
        // The name shown follows its parts while it was what they made (Outlook's Full Name).
        if !renamed && !c.name.trim().is_empty() && c.name.trim() == made_of_parts {
            c.name = composed(&c);
        }
    }
    use mailcraft_model::vcard::{PostalAddress, Typed};
    // A list of values, each a string or {"value", "kind"} (a phone's kind: work, home, cell,
    // fax, pager, or none), each at most `longest` characters.
    let typed = |k: &str, longest: usize| -> Option<Vec<Typed>> {
        match v.get(k)? {
            Value::Array(a) => Some(
                a.iter()
                    .filter_map(|x| match x {
                        Value::String(s) => Some(Typed { value: s.trim().to_string(), kind: String::new() }),
                        Value::Object(_) => Some(Typed {
                            value: p::str(x, "value").or_else(|| p::str(x, "number")).unwrap_or_default().trim().to_string(),
                            kind: p::str(x, "kind").unwrap_or_default().trim().to_ascii_lowercase(),
                        }),
                        _ => None,
                    })
                    .filter(|t| !t.value.is_empty())
                    .map(|mut t| {
                        t.value = t.value.chars().take(longest).collect();
                        t.kind = t.kind.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(20).collect();
                        t
                    })
                    .collect(),
            ),
            Value::String(_) => list(k).map(|l| l.into_iter().map(|value| Typed { value, kind: String::new() }).collect()),
            _ => None,
        }
    };
    // Given as text (the contact form's), a value keeps the kind it had.
    let bare =
        |k: &str| matches!(v.get(k), Some(Value::String(_))) || v.get(k).and_then(Value::as_array).is_some_and(|a| a.iter().all(Value::is_string));
    let kinds_kept = |list: Vec<Typed>, had: &[Typed], bare: bool| -> Vec<Typed> {
        list.into_iter()
            .map(|mut t| {
                if bare && let Some(old) = had.iter().find(|o| o.value == t.value) {
                    t.kind.clone_from(&old.kind);
                }
                t
            })
            .collect()
    };
    // As many as a card read holds (vcard::parse keeps 50 emails and numbers, 20 addresses): a
    // card from a server, saved, keeps them all.
    if let Some(e) = typed("emails", 300) {
        c.emails = kinds_kept(e.into_iter().take(50).collect(), &c.emails, bare("emails"));
    }
    if let Some(ph) = typed("phones", 300) {
        c.phones = ph.into_iter().take(50).collect();
    }
    if let Some(list) = v.get("addresses").and_then(Value::as_array) {
        let field = |a: &Value, k: &str| p::str(a, k).unwrap_or_default().trim().chars().take(2000).collect::<String>();
        c.addresses = list
            .iter()
            .filter(|a| a.is_object())
            .map(|a| PostalAddress {
                kind: field(a, "kind").to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect(),
                street: field(a, "street"),
                city: field(a, "city"),
                region: field(a, "region"),
                postcode: field(a, "postcode"),
                country: field(a, "country"),
            })
            .filter(|a| !a.is_empty())
            .take(20)
            .collect();
    }
    let day = |k: &str| -> Result<Option<String>, CmdError> {
        let Some(b) = p::str(v, k) else { return Ok(None) };
        if b.trim().is_empty() {
            return Ok(Some(String::new()));
        }
        mailcraft_model::vcard::birthday_of(b).map(Some).ok_or_else(|| CmdError::Params(format!("`{b}` is not a date (YYYY-MM-DD)")))
    };
    if let Some(b) = day("birthday")? {
        c.birthday = b;
    }
    if let Some(b) = day("anniversary")? {
        c.set_anniversary(&b);
    }
    for (k, field) in [("org", &mut c.org), ("department", &mut c.department), ("title", &mut c.title), ("note", &mut c.note)] {
        if let Some(x) = p::str(v, k) {
            *field = x.chars().take(10_000).collect();
        }
    }
    if let Some(x) = p::str(v, "nickname") {
        c.set_nickname(&short(x));
    }
    if let Some(x) = p::str(v, "profession") {
        c.set_role(&short(x));
    }
    if let Some(l) = list("categories") {
        c.set_categories(&l);
    }
    if let Some(pages) = typed("webPages", 4000) {
        let pages = kinds_kept(pages, &c.urls(), bare("webPages"));
        c.set_urls(&pages);
    }
    if let Some(ims) = typed("ims", 1000) {
        let ims = kinds_kept(ims, &c.ims(), bare("ims"));
        c.set_ims(&ims);
    }
    if let Some(x) = p::str(v, "photo") {
        c.set_photo(photo_of(x)?.as_ref().map(|(kind, bytes)| (*kind, bytes.as_slice())));
        // Chosen or taken away here: the picture the server had isn't kept.
        c.extra.retain(|l| l != mailcraft_model::pim::PICTURE_ON_SERVER);
    }
    Ok(c)
}

/// A picture given for a contact where it isn't kept (a Microsoft 365 account's contacts, issue
/// #307): refused, rather than shown until the next sync takes it away.
pub(super) fn picture_kept(s: &Session, account: Option<&str>, uid: Option<&str>, v: &Value) -> Result<(), CmdError> {
    if p::str(v, "photo").is_some_and(|x| !x.trim().is_empty()) && !s.keeps_contact_picture(account, uid) {
        return Err(CmdError::Disabled("a picture isn't kept in a Microsoft 365 account's contacts".into()));
    }
    Ok(())
}

/// The most a contact's picture may be (as large as a card's picture is read).
const MAX_PHOTO: usize = 512 * 1024;

/// A contact's picture as `contact.create` and `contact.update` take it: a `data:` URI of a PNG,
/// JPEG, GIF or WebP picture in base64, its kind and bytes; `None` for "" (taken away).
fn photo_of(x: &str) -> Result<Option<(&'static str, Vec<u8>)>, CmdError> {
    let x = x.trim();
    if x.is_empty() {
        return Ok(None);
    }
    let refused =
        || CmdError::Params("`photo` is a picture as a data: URI (PNG, JPEG, GIF or WebP in base64, at most 512 KB), or \"\" to take it away".into());
    let (head, data) = x.split_once(',').ok_or_else(refused)?;
    let head = head.to_ascii_lowercase();
    let kind = ["png", "jpeg", "gif", "webp"].into_iter().find(|k| head == format!("data:image/{k};base64")).ok_or_else(refused)?;
    // Larger than a picture's text could be: not decoded at all.
    if data.len() > MAX_PHOTO.saturating_mul(2) {
        return Err(refused());
    }
    let bytes = mailcraft_mime::decode_base64(data).filter(|b| !b.is_empty() && b.len() <= MAX_PHOTO).ok_or_else(refused)?;
    Ok(Some((kind, bytes)))
}

/// The name its parts make, as Outlook's Full Name: prefix, given, middle and family names,
/// suffix.
fn composed(c: &mailcraft_model::vcard::Card) -> String {
    [c.prefix(), c.given.trim().to_string(), c.middle(), c.family.trim().to_string(), c.suffix()]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
