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
    // The name as shown, sent back unchanged (the contact form always sends it), keeps its parts.
    if let Some(n) = p::str(v, "name")
        && n.trim() != c.display()
    {
        c.name = n.trim().chars().take(300).collect();
        c.given.clear();
        c.family.clear();
        c.name_rest.clear();
    }
    use mailcraft_model::vcard::{PostalAddress, Typed};
    // A list of values, each a string or {"value", "kind"} (a phone's kind: work, home, cell,
    // fax, pager, or none).
    let typed = |k: &str| -> Option<Vec<Typed>> {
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
                        t.value = t.value.chars().take(300).collect();
                        t.kind = t.kind.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(20).collect();
                        t
                    })
                    .collect(),
            ),
            Value::String(_) => list(k).map(|l| l.into_iter().map(|value| Typed { value, kind: String::new() }).collect()),
            _ => None,
        }
    };
    // As many as a card read holds (vcard::parse keeps 50 emails and numbers, 20 addresses): a
    // card from a server, saved, keeps them all.
    if let Some(e) = typed("emails") {
        // Given as text (the contact form's), an address keeps the kind it had.
        let bare = matches!(v.get("emails"), Some(Value::String(_)))
            || v.get("emails").and_then(Value::as_array).is_some_and(|a| a.iter().all(Value::is_string));
        let had = std::mem::take(&mut c.emails);
        c.emails = e
            .into_iter()
            .take(50)
            .map(|mut t| {
                if bare && let Some(old) = had.iter().find(|o| o.value == t.value) {
                    t.kind.clone_from(&old.kind);
                }
                t
            })
            .collect();
    }
    if let Some(ph) = typed("phones") {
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
    if let Some(b) = p::str(v, "birthday") {
        c.birthday = if b.trim().is_empty() {
            String::new()
        } else {
            mailcraft_model::vcard::birthday_of(b).ok_or_else(|| CmdError::Params(format!("`{b}` is not a date (YYYY-MM-DD)")))?
        };
    }
    for (k, field) in [("org", &mut c.org), ("title", &mut c.title), ("note", &mut c.note)] {
        if let Some(x) = p::str(v, k) {
            *field = x.chars().take(10_000).collect();
        }
    }
    Ok(c)
}
